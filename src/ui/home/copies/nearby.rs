//! Recover the surrounding live page by time only after an explicit click.
//! The copy's text and id never enter the network request. Keep the old page,
//! composer, topic and selection intact until a complete usable reply arrives.
use super::destination::Destination;
use super::*;
use crate::telegram::Origin;

const LIMIT: Duration = Duration::from_secs(15);
pub(super) struct Pending {
    chat: ChatId,
    id: MsgId,
    ticket: Ticket,
    origin: Origin,
    started: Instant,
}

impl Browser {
    pub(in crate::ui::home) fn wants_nearby(&self, ticket: Ticket) -> bool {
        self.nearby.as_ref().is_some_and(|p| p.ticket == ticket)
    }
    pub(super) fn fetch_nearby(
        &mut self,
        d: &mut Desk,
        ctx: &Context,
        v: &CopyText,
        origin: Origin,
    ) {
        let ticket = d.request(Request::Locate(v.chat, origin));
        self.nearby = Some(Pending {
            chat: v.chat,
            id: v.id,
            ticket,
            origin,
            started: Instant::now(),
        });
        ctx.request_repaint_after(LIMIT);
    }
}
impl Desk {
    pub(super) fn nearby_destination(
        &self,
        v: &CopyText,
        topic: Option<MsgId>,
    ) -> Option<Destination> {
        if self.active != Some(v.chat)
            || self.viewport.jump.is_some()
            || self.viewport.locating.is_some()
            || self.ranking.return_chat.is_some()
            || self.details_visible
            || self.travel.pending.is_some()
        {
            return None;
        }
        let h = self.histories.get(&v.chat)?;
        if h.get(v.id).is_some() || h.visible().loading || h.recovery.is_some() {
            return None;
        }
        if let Some(top) = topic {
            if !self
                .threads
                .current
                .as_ref()
                .is_some_and(|t| t.chat == v.chat && t.top == top && t.post.is_none())
                || !h
                    .lookback
                    .as_ref()
                    .is_some_and(|l| l.thread && l.anchor == top)
            {
                return None;
            }
        } else if h.lookback.as_ref().is_some_and(|l| !l.thread)
            && (h.end || h.loaded_span().is_some_and(|(lo, _)| v.id >= lo))
        {
            return Some(Destination::Tail);
        }
        let start = i32::try_from(v.time).ok().filter(|start| *start > 0)?;
        Some(Destination::Nearby(topic.map_or(
            Origin::Date(start),
            |top| Origin::TopicDate { top, start },
        )))
    }
    fn nearby_current(&self, p: &Pending, prefs: &Prefs) -> bool {
        matches!(self.sheet,Sheet::Copies(Some(chat),Some(id)) if (chat,id)==(p.chat,p.id))
            && self
                .local
                .copies
                .iter()
                .find(|v| (v.chat, v.id) == (p.chat, p.id))
                .and_then(|v| self.copy_destination(v, prefs))
                == Some(Destination::Nearby(p.origin))
    }
    pub(in crate::ui::home) fn cancel_nearby(&mut self) {
        if let Some(p) = self.copy_browser.nearby.take() {
            self.cancel_read(p.ticket);
        }
    }
    pub(super) fn check_nearby(&mut self, prefs: &Prefs) {
        let Some(p) = self.copy_browser.nearby.as_ref() else {
            return;
        };
        if !self.nearby_current(p, prefs) {
            self.cancel_nearby();
        } else if p.started.elapsed() >= LIMIT {
            self.cancel_nearby();
            self.notify("История не загрузилась. Повторите переход по дате");
        }
    }
    pub(super) fn reveal_nearby(&mut self, chat: ChatId, top: Option<MsgId>, id: MsgId) {
        self.selected.clear();
        self.viewport = Viewport::default();
        self.viewport.reveal_after_open(chat, top, id);
        self.update_read = None;
        self.last_update = 0;
    }
    pub(in crate::ui::home) fn nearby_ready(
        &mut self,
        chat: ChatId,
        origin: Origin,
        ticket: Ticket,
        result: Result<Reply, String>,
        prefs: &Prefs,
        ctx: &Context,
    ) {
        if !self.copy_browser.wants_nearby(ticket) {
            return;
        }
        let Some(p) = self.copy_browser.nearby.take() else {
            return;
        };
        if (p.chat, p.origin) != (chat, origin) || !self.nearby_current(&p, prefs) {
            return;
        }
        let top = origin.topic();
        let window = match result {
            Ok(Reply::Around {
                mut messages,
                older_end,
                newer_end,
            }) if p.started.elapsed() < LIMIT => {
                messages.retain(|m| m.chat == chat);
                self.histories.get(&chat).and_then(|h| {
                    h.window_for_copy(
                        p.id,
                        top,
                        messages,
                        older_end,
                        newer_end,
                        chrono::Utc::now().timestamp(),
                    )
                })
            }
            _ => None,
        };
        let Some(window) = window else {
            self.notify("Соседние сообщения недоступны. Копия осталась здесь");
            return;
        };
        self.remember_position();
        self.cancel_location();
        if top.is_some() {
            self.cancel_thread_pages();
        }
        let Some(h) = self.histories.get_mut(&chat) else {
            return;
        };
        h.lookback = Some(window);
        self.sheet = Sheet::None;
        self.reveal_nearby(chat, top, p.id);
        ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn msg(id: i32, thread: Option<MsgId>) -> Message {
        Message {
            id,
            chat: 101,
            sender: 101,
            author: "Алиса".into(),
            text: format!("Встреча {id}"),
            time: 1_700_000_000 + id as i64,
            thread,
            ..Default::default()
        }
    }
    fn ready() -> (Desk, Prefs, Context, Origin, Ticket) {
        let p = Prefs::default();
        let mut d = Desk::demo(&Options::parse(["--demo".into()].into_iter()));
        let ctx = Context::default();
        d.active = Some(101);
        let mut h = History::default();
        h.page(
            (501..=550).map(|id| msg(id, None)).collect(),
            false,
            1_700_000_600,
        );
        d.histories.insert(101, h);
        d.viewport = Viewport::default();
        d.draft.text = "Обсудить завтра".to_owned();
        d.queue.clear();
        d.local.copies.enabled = true;
        let v = CopyText::from_message(&msg(421, None), &d.chats[&101], 1_700_000_900).unwrap();
        assert!(d.local.copies.record(v.clone()));
        d.sheet = Sheet::Copies(Some(101), Some(421));
        let Some(Destination::Nearby(origin)) = d.copy_destination(&v, &p) else {
            panic!("expected a time lookup")
        };
        let mut browser = Browser::default();
        browser.fetch_nearby(&mut d, &ctx, &v, origin);
        let ticket = browser.nearby.as_ref().unwrap().ticket;
        d.copy_browser = browser;
        (d, p, ctx, origin, ticket)
    }
    fn page() -> Result<Reply, String> {
        Ok(Reply::Around {
            messages: vec![msg(420, None), msg(422, None)],
            older_end: false,
            newer_end: false,
        })
    }

    #[test]
    fn neighboring_page_uses_time_and_keeps_local_id_out_of_chat_history_and_requests() {
        let (mut d, p, ctx, origin, ticket) = ready();
        assert_eq!(d.queue.len(), 1);
        assert!(matches!(
            d.queue.front(),
            Some((_, Request::Locate(101, Origin::Date(1_700_000_421))))
        ));
        d.nearby_ready(101, origin, ticket, page(), &p, &ctx);
        let h = &d.histories[&101];
        let window = h.lookback.as_ref().unwrap();
        assert!(matches!(window.anchor, 420 | 422));
        assert_eq!(window.history.len(), 2);
        assert!(h.get(421).is_none() && h.get(535).is_some());
        assert_eq!(d.draft.text, "Обсудить завтра");
        assert!(!d.sheet.open() && d.viewport.jump.is_none());
        assert_eq!(d.local.copies.iter().count(), 1);
    }
    #[test]
    fn a_late_context_reply_cannot_open_a_closed_filtered_or_replaced_copy() {
        for reason in 0..10 {
            let (mut d, mut p, ctx, origin, ticket) = ready();
            match reason {
                0 => d.sheet = Sheet::None,
                1 => d.sheet = Sheet::Copies(Some(101), Some(422)),
                2 => d.obscured = true,
                3 => p.streamer = true,
                4 => d.chats.get_mut(&101).unwrap().protected = true,
                5 => d.local.copies.enabled = false,
                6 => {
                    d.local.hidden.insert((101, 421));
                }
                7 => d.active = Some(102),
                8 => {
                    d.local.copies.erase(Some(101), Some(421));
                }
                _ => d.copy_browser.nearby.as_mut().unwrap().started -= LIMIT,
            }
            d.nearby_ready(101, origin, ticket, page(), &p, &ctx);
            assert!(d.histories[&101].lookback.is_none());
            assert!(!d.copy_browser.wants_nearby(ticket));
            assert_eq!(d.draft.text, "Обсудить завтра");
        }
    }
    #[test]
    fn unavailable_context_stays_in_card_and_does_not_replace_primary_history() {
        for result in [
            Err("отключено".to_owned()),
            Ok(Reply::Done),
            Ok(Reply::Around {
                messages: vec![msg(421, None)],
                older_end: true,
                newer_end: true,
            }),
            Ok(Reply::Around {
                messages: vec![msg(501, None), msg(502, None)],
                older_end: false,
                newer_end: true,
            }),
            Ok(Reply::Around {
                messages: vec![Message {
                    chat: 103,
                    ..msg(420, None)
                }],
                older_end: true,
                newer_end: true,
            }),
        ] {
            let (mut d, p, ctx, origin, ticket) = ready();
            d.nearby_ready(101, origin, ticket, result, &p, &ctx);
            assert!(d.histories[&101].lookback.is_none());
            assert_eq!(d.histories[&101].len(), 50);
            assert!(matches!(d.sheet, Sheet::Copies(Some(101), Some(421))));
        }
    }
    #[test]
    fn context_respects_both_ends_and_the_active_topic() {
        let h = History::default();
        for (target, lo, hi, ok) in [
            (403, false, false, false),
            (403, true, false, true),
            (417, false, false, true),
            (440, false, true, true),
            (440, false, false, false),
        ] {
            let w = h.window_for_copy(
                target,
                Some(84),
                vec![msg(410, Some(84)), msg(420, Some(84)), msg(411, Some(41))],
                lo,
                hi,
                1_700_000_600,
            );
            assert_eq!(w.is_some(), ok);
            if let Some(w) = w {
                assert_eq!(w.anchor, 84);
                assert!(w.thread && w.history.get(411).is_none());
                assert_eq!(
                    w.history.loaded_span(),
                    Some((target.min(410), target.max(420)))
                );
                assert!(w.history.get(target).is_none());
            }
        }
    }
}
