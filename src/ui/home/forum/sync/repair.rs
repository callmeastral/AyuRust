//! Repair the sidebar without using locally retained text. Many messages can
//! disappear together, so only scan each loaded history window once and batch
//! the subsequent requests to Telegram.
use super::*;

use crate::telegram::TOPIC_SUMMARY_LIMIT as BATCH;
const LOOK_BACK: usize = 4096;
const DEBOUNCE: Duration = Duration::from_millis(150);

#[derive(Default)]
pub(super) struct Repair {
    pub(super) dirty: HashSet<MsgId>,
    due: Option<Instant>,
    reading: Option<(ChatId, Ticket)>,
}

impl Repair {
    fn next(&mut self, topics: &[Topic]) -> Vec<MsgId> {
        let tops: Vec<_> = topics
            .iter()
            .map(|v| v.id)
            .filter(|top| self.dirty.remove(top))
            .take(BATCH)
            .collect();
        if tops.len() < BATCH {
            self.dirty.clear();
        }
        self.due = (!self.dirty.is_empty()).then(|| Instant::now() + DEBOUNCE);
        tops
    }
    fn ask(&mut self, top: MsgId) {
        self.dirty.insert(top);
        self.due.get_or_insert_with(|| Instant::now() + DEBOUNCE);
    }

    /// An update can arrive before the initial page. When the page finally
    /// arrives, history may already have discarded those messages.
    pub(super) fn remove(
        &mut self,
        topics: &mut [Topic],
        ids: &HashSet<MsgId>,
        history: Option<&History>,
        delayed: bool,
    ) {
        let mut lost = HashMap::new();
        let mut unread = HashMap::<MsgId, Vec<MsgId>>::new();
        if !delayed && let Some(h) = history {
            for id in ids {
                if let Some(m) = h.get(*id)
                    && m.id > 0
                    && !m.outgoing
                    && m.meta.pending.is_none()
                    && m.id != m.forum_topic()
                {
                    unread.entry(m.forum_topic()).or_default().push(*id);
                }
            }
        }
        for (index, topic) in topics.iter_mut().enumerate() {
            if topic.id > 1 && ids.contains(&topic.id) {
                continue;
            }
            if topic.unread > 0
                && let Some(seen) = unread.get(&topic.id)
            {
                let n = seen
                    .iter()
                    .filter(|&&id| id > topic.read && id <= topic.last)
                    .count();
                if n > 0 {
                    topic.unread = topic.unread.saturating_sub(n as i32).max(0);
                    self.ask(topic.id);
                }
            }
            if ids.contains(&topic.last)
                || delayed && history.is_some_and(|h| h.deleted.contains(&topic.last))
            {
                self.ask(topic.id);
                lost.insert(topic.id, (index, topic.last));
                topic.preview = None;
                topic.last = 0;
                topic.date = 0;
            }
        }
        if lost.is_empty() {
            return;
        }
        let Some(h) = history else { return };
        let now = chrono::Utc::now().timestamp();
        let mut needed = HashMap::new();
        // A topic history and the main chat may contain different subsets of
        // the same messages. Keep the newest eligible candidate across both.
        for window in std::iter::once(h).chain(h.lookback.as_ref().map(|l| &l.history)) {
            needed.clone_from(&lost);
            for m in window.iter().rev().take(LOOK_BACK) {
                let top = m.forum_topic();
                let Some(&(index, previous)) = needed.get(&top) else {
                    continue;
                };
                if m.id <= 0
                    || m.id >= previous
                    || m.failed
                    || m.meta.pending.is_some()
                    || ids.contains(&m.id)
                    || h.deleted.contains(&m.id)
                    || m.expires.is_some_and(|when| when <= now)
                {
                    continue;
                }
                if m.id > topics[index].last {
                    let t = &mut topics[index];
                    t.last = m.id;
                    t.date = m.time.clamp(0, i64::from(i32::MAX)) as i32;
                    t.preview = crate::telegram::TopicPreview::from_message(m);
                }
                needed.remove(&top);
                if needed.is_empty() {
                    break;
                }
            }
        }
    }
}

impl Desk {
    pub(in crate::ui::home) fn stop_topic_repairs(&mut self) {
        let old = std::mem::take(&mut self.forum.sync.repair);
        if let Some((_, ticket)) = old.reading {
            self.cancel_read(ticket);
        }
    }

    pub(in crate::ui::home) fn repair_topic_rows(&mut self, ctx: &Context, prefs: &Prefs) {
        if self.obscured || prefs.streamer {
            if self.forum.sync.repair.reading.is_some() {
                self.stop_topic_repairs();
            }
            return;
        }
        if self.offline() || !self.connected {
            return;
        }
        let Some(chat) = self.forum.list_chat else {
            return;
        };
        let repair = &mut self.forum.sync.repair;
        if repair.reading.is_some() || repair.dirty.is_empty() || self.threads.loading.is_some() {
            return;
        }
        let wait = repair
            .due
            .unwrap_or_else(Instant::now)
            .saturating_duration_since(Instant::now());
        if !wait.is_zero() {
            ctx.request_repaint_after(wait);
            return;
        }
        let tops = repair.next(&self.threads.topics);
        if !tops.is_empty() {
            let ticket = self.request(Request::TopicSummaries(chat, tops));
            self.forum.sync.repair.reading = Some((chat, ticket));
        }
    }

    pub(in crate::ui::home) fn topic_rows_ready(
        &mut self,
        chat: ChatId,
        tops: &[MsgId],
        ticket: Ticket,
        result: Result<Reply, String>,
    ) {
        let repair = &mut self.forum.sync.repair;
        if repair.reading != Some((chat, ticket)) {
            return;
        }
        repair.reading = None;
        if self.forum.list_chat != Some(chat) || self.obscured {
            return;
        }
        let Ok(Reply::Forum { topics, .. }) = result else {
            return;
        };
        for incoming in topics {
            if !tops.contains(&incoming.id)
                || repair.dirty.contains(&incoming.id)
                || self.forum.sync.deleted.contains(&incoming.last)
                || self
                    .histories
                    .get(&chat)
                    .is_some_and(|h| h.deleted.contains(&incoming.last))
            {
                continue;
            }
            let Some(row) = self.threads.topics.iter_mut().find(|v| v.id == incoming.id) else {
                continue;
            };
            // A new message or a pending edit can beat the response. Do not
            // overwrite the title, permissions, pin, mute, edits or read cursor.
            if incoming.last < row.last {
                continue;
            }
            let same = incoming.last == row.last;
            if !same || row.preview.is_none() {
                row.preview = incoming.preview;
                row.date = incoming.date;
            }
            row.last = incoming.last;
            if incoming.read >= row.read {
                row.read = incoming.read;
                row.unread = incoming.unread.max(0);
                row.alerts = incoming.alerts;
            } else {
                row.unread = row.unread.min(incoming.unread.max(0));
            }
            if row.last > 0 && row.read >= row.last {
                row.unread = 0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const CHAT: ChatId = -201;
    fn msg(id: i32, top: i32) -> Message {
        Message {
            chat: CHAT,
            id,
            thread: Some(top),
            author: "Тест".into(),
            text: format!("Сообщение {id}"),
            time: i64::from(id + 1_700_000_000),
            ..Default::default()
        }
    }
    fn topic(id: i32, last: i32) -> Topic {
        Topic {
            id,
            title: format!("Тема {id}"),
            last,
            preview: crate::telegram::TopicPreview::from_message(&msg(last, id)),
            read: 90,
            unread: 4,
            ..Default::default()
        }
    }
    fn dialog() -> Desk {
        let mut d = Desk::demo(&Options::parse(["--demo".to_string()].into_iter()));
        d.forum.list_chat = Some(CHAT);
        d.threads.topics = vec![topic(1, 160), topic(41, 170), topic(84, 180)];
        d.histories.remove(&CHAT);
        d
    }
    fn batch(topics: Vec<Topic>) -> Result<Reply, String> {
        Ok(Reply::Forum { topics, next: None })
    }

    #[test]
    fn bulk_delete_deduplicates_unreads_and_selects_live_rows_in_the_same_thread() {
        let mut h = History::default();
        for (id, top) in [
            (85, 41),
            (103, 41),
            (106, 84),
            (107, 1),
            (150, 41),
            (160, 1),
            (170, 41),
            (180, 84),
        ] {
            h.upsert(msg(id, top));
        }
        h.upsert(Message {
            outgoing: true,
            ..msg(151, 41)
        });
        let mut delayed = msg(167, 41);
        delayed.expires = Some(1);
        h.upsert(delayed);
        assert!(h.show_around(
            149,
            vec![msg(149, 41), msg(150, 41), msg(170, 41)],
            true,
            true,
            0
        ));
        let mut rows = vec![topic(41, 170), topic(84, 180), topic(1, 160)];
        let mut repair = Repair::default();
        repair.remove(
            &mut rows,
            &HashSet::from([85, 150, 151, 170, 170, 180]),
            Some(&h),
            false,
        );
        assert_eq!((rows[0].last, rows[0].unread), (149, 2));
        assert_eq!(rows[0].preview.as_ref().unwrap().body, "Сообщение 149");
        assert_eq!((rows[1].last, rows[1].unread), (106, 3));
        assert_eq!((rows[2].last, rows[2].unread), (160, 4));
        assert_eq!(repair.dirty, HashSet::from([41, 84]));
    }

    #[test]
    fn deleted_previews_cannot_be_resurrected_by_a_delayed_page_or_summary_without_history() {
        let mut d = dialog();
        d.forum_deletions(CHAT, &[170]);
        let mut page = vec![topic(41, 170)];
        d.forum.apply_page(CHAT, "", &mut page, None);
        assert_eq!(page[0].last, 0);
        assert!(page[0].preview.is_none());
        let r = &mut d.forum.sync.repair;
        assert_eq!(r.next(&d.threads.topics), vec![41]);
        r.reading = Some((CHAT, 423));
        d.topic_rows_ready(CHAT, &[41], 423, batch(vec![topic(41, 170)]));
        assert_eq!(d.threads.topics[1].last, 0);
        assert!(d.threads.topics[1].preview.is_none());
        d.forum.sync.repair.reading = Some((CHAT, 424));
        d.topic_rows_ready(
            CHAT,
            &[41],
            424,
            batch(vec![topic(41, 143), topic(84, 998)]),
        );
        assert_eq!(d.threads.topics[1].last, 143);
        assert_eq!(d.threads.topics[2].last, 180);
    }

    #[test]
    fn a_server_summary_does_not_undo_a_new_message_edit_read_or_permission_change() {
        let mut d = dialog();
        let row = &mut d.threads.topics[1];
        row.title = "Новое название".into();
        row.pinned = true;
        row.closed = true;
        row.read = 170;
        row.unread = 0;
        row.preview.as_mut().unwrap().body = "Правка".into();
        for last in [150, 170] {
            d.forum.sync.repair.reading = Some((CHAT, 122));
            d.topic_rows_ready(CHAT, &[41], 122, batch(vec![topic(41, last)]));
            let row = &d.threads.topics[1];
            assert_eq!(row.last, 170);
            assert_eq!(row.read, 170);
            assert_eq!(row.unread, 0);
            assert!(row.pinned && row.closed);
            assert_eq!(row.title, "Новое название");
            assert_eq!(row.preview.as_ref().unwrap().body, "Правка");
        }
    }

    #[test]
    fn new_deletions_and_leaving_the_pane_win_over_an_older_response() {
        let mut d = dialog();
        d.forum.sync.repair.reading = Some((CHAT, 67));
        d.forum_deletions(CHAT, &[170]);
        d.topic_rows_ready(CHAT, &[41], 67, batch(vec![topic(41, 165)]));
        assert!(d.threads.topics[1].preview.is_none());
        assert!(d.forum.sync.repair.dirty.contains(&41));
        d.forum.sync.repair.reading = Some((CHAT, 68));
        d.stop_topic_repairs();
        d.topic_rows_ready(CHAT, &[41], 68, batch(vec![topic(41, 166)]));
        assert!(d.threads.topics[1].preview.is_none());
        assert!(d.forum.sync.repair.dirty.is_empty());
    }

    #[test]
    fn repeated_deletion_updates_only_subtract_loaded_unreads_once() {
        let mut d = dialog();
        let h = d.histories.entry(CHAT).or_default();
        h.upsert(msg(143, 41));
        h.upsert(msg(168, 41));
        h.upsert(msg(170, 41));
        let ctx = Context::default();
        for _ in 0..2 {
            d.event(
                Wire::Deleted(Some(CHAT), vec![168, 170, 170]),
                &ctx,
                &Prefs::default(),
            );
        }
        let row = &d.threads.topics[1];
        assert_eq!(row.last, 143);
        assert_eq!(row.unread, 2);
    }

    #[test]
    fn repair_batches_are_bounded_and_follow_the_display_order() {
        let rows: Vec<_> = (1..=127).map(|i| topic(i, 900 + i)).collect();
        let mut repair = Repair::default();
        for t in &rows {
            repair.ask(t.id);
            repair.ask(t.id);
        }
        repair.ask(999);
        let a = repair.next(&rows);
        let b = repair.next(&rows);
        let c = repair.next(&rows);
        assert_eq!((a.len(), b.len(), c.len()), (50, 50, 27));
        assert_eq!(
            a.into_iter().chain(b).chain(c).collect::<Vec<_>>(),
            (1..=127).collect::<Vec<_>>()
        );
        assert!(repair.dirty.is_empty());
        assert!(repair.due.is_none());
    }
}
