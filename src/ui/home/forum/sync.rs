use super::*;
use crate::telegram::TopicNotice;
mod repair;

type Key = (ChatId, MsgId);
#[derive(Clone, Copy, Default)]
struct Gate {
    closed: bool,
    hidden: bool,
    deleted: bool,
}
impl Gate {
    fn blocked(self) -> bool {
        self.closed || self.hidden || self.deleted
    }
}
#[derive(Default)]
pub(super) struct Sync {
    repair: repair::Repair,
    restricted: HashMap<Key, Gate>,
    reading: HashMap<Key, Ticket>,
    // Updates received after the current page request must also win against that page.
    deferred: Vec<TopicNotice>,
    arrivals: Vec<Arrival>,
    reads: HashMap<MsgId, MsgId>,
    deleted: HashSet<MsgId>,
}
struct Arrival {
    top: MsgId,
    id: MsgId,
    date: i32,
    new: bool,
    incoming: bool,
    preview: Option<Box<crate::telegram::TopicPreview>>,
}
impl Arrival {
    fn apply(&self, topics: &mut [Topic]) {
        let Some(i) = topics.iter().position(|t| t.id == self.top) else {
            return;
        };
        let v = &mut topics[i];
        if self.id < v.last || self.id > v.last && !self.new {
            return;
        }
        let bumped = self.new && self.id > v.last;
        if bumped && self.incoming && self.id > v.read {
            v.unread = v.unread.saturating_add(1);
        }
        v.last = self.id;
        v.date = self.date;
        v.preview = self.preview.clone();
        if bumped && !v.pinned {
            let first = topics[..i].partition_point(|t| t.pinned);
            topics[first..=i].rotate_right(1);
        }
    }
}
impl Topic {
    pub(in crate::ui::home) fn read_through(&mut self, through: MsgId, history: Option<&History>) {
        let top = self.id;
        if through >= self.last {
            self.unread = 0;
        } else if through > self.read
            && self.unread > 0
            && let Some(h) = history
        {
            // Message ids advance for the whole group. Only count
            // incoming messages in this exact topic, once each.
            let source = h
                .lookback
                .as_deref()
                .filter(|l| l.thread && l.anchor == top)
                .map_or(h, |l| &l.history);
            let count = source
                .after(self.read)
                .take_while(|m| m.id > 0 && m.id <= through)
                .filter(|m| {
                    !m.outgoing && m.id != top && m.forum_topic() == top && m.meta.pending.is_none()
                })
                .take(self.unread as usize)
                .count();
            self.unread -= count as i32;
        }
        self.read = self.read.max(through);
    }
}

impl Control {
    pub fn blocked(&self, chat: ChatId, id: MsgId) -> bool {
        self.sync.restricted.contains_key(&(chat, id))
    }
    pub fn removed(&self, chat: ChatId, id: MsgId) -> bool {
        self.sync
            .restricted
            .get(&(chat, id))
            .is_some_and(|g| g.deleted)
    }
    fn gate(&mut self, key: Key, gate: Gate) {
        if gate.blocked() {
            self.sync.restricted.insert(key, gate);
        } else {
            self.sync.restricted.remove(&key);
        }
    }
    pub fn observe(&mut self, chat: ChatId, t: &Topic) {
        if !self.removed(chat, t.id) {
            self.finder.observe(chat, t);
            self.gate(
                (chat, t.id),
                Gate {
                    closed: t.closed,
                    hidden: t.hidden,
                    ..Default::default()
                },
            );
        }
    }
    pub fn start_page(&mut self) {
        self.sync.deferred.clear();
        self.sync.arrivals.clear();
        self.sync.reads.clear();
        self.sync.deleted.clear();
    }
    pub(in crate::ui::home) fn pending_read(&mut self, top: MsgId, through: MsgId) {
        if self.sync.reads.len() < 1024 {
            let v = self.sync.reads.entry(top).or_default();
            *v = (*v).max(through);
        }
    }
    pub fn apply_page(
        &mut self,
        chat: ChatId,
        query: &str,
        topics: &mut Vec<Topic>,
        history: Option<&History>,
    ) {
        for change in self.sync.deferred.drain(..) {
            patch(topics, &change, query);
        }
        topics.retain(|t| {
            !self.removed(chat, t.id) && (t.id == 1 || !self.sync.deleted.contains(&t.id))
        });
        for delta in self.sync.arrivals.drain(..) {
            if !self.sync.deleted.contains(&delta.id) {
                delta.apply(topics);
            }
        }
        self.sync
            .repair
            .remove(topics, &self.sync.deleted, history, true);
        for t in topics.iter_mut().rev() {
            if let Some(read) = self.sync.reads.get(&t.id) {
                t.read_through(*read, history);
            }
            self.observe(chat, t);
        }
    }
}

fn patch(topics: &mut Vec<Topic>, update: &TopicNotice, query: &str) {
    use TopicNotice::*;
    match update {
        Edited {
            top,
            title,
            emoji,
            closed,
            hidden,
        } => {
            let Some(i) = topics.iter().position(|t| t.id == *top) else {
                return;
            };
            let t = &mut topics[i];
            if let Some(v) = title {
                t.title.clone_from(v);
            }
            if let Some(id) = emoji {
                t.emoji = (*id != 0).then_some(*id);
            }
            if let Some(v) = closed {
                t.closed = *v;
            }
            if let Some(v) = hidden
                && *top == 1
            {
                t.hidden = *v;
            }
            if title.is_some()
                && !query.trim().is_empty()
                && !t
                    .title
                    .to_lowercase()
                    .contains(&query.trim().to_lowercase())
            {
                topics.remove(i);
            }
        }
        Created(t) => {
            if topics.iter().any(|v| v.id == t.id)
                || !t
                    .title
                    .to_lowercase()
                    .contains(&query.trim().to_lowercase())
            {
                return;
            }
            let slot = topics.partition_point(|v| v.pinned);
            topics.insert(slot, t.clone());
        }
        Pinned(id, on) => {
            if let Some(t) = topics.iter_mut().find(|t| t.id == *id) {
                t.pinned = *on;
                topics.sort_by_key(|t| !t.pinned);
            }
        }
        Order(Some(order)) => {
            let rank: HashMap<_, _> = order.iter().enumerate().map(|(i, &id)| (id, i)).collect();
            for t in topics.iter_mut() {
                t.pinned = rank.contains_key(&t.id);
            }
            topics.sort_by_key(|t| rank.get(&t.id).copied().unwrap_or(usize::MAX));
        }
        Order(None) => {}
        Deleted(top) => topics.retain(|t| t.id != *top),
    }
}

impl Desk {
    pub(in crate::ui::home) fn inspect_alert_topic(&mut self, chat: ChatId, top: MsgId) {
        if self.forum.sync.reading.len() < 8 {
            self.inspect_topic(chat, top);
        }
    }
    pub(in crate::ui::home) fn inspect_topic(&mut self, chat: ChatId, top: MsgId) {
        let key = (chat, top);
        if self.offline()
            || top <= 0
            || self.forum.sync.reading.contains_key(&key)
            || !self.chats.get(&chat).is_some_and(|c| c.forum)
            || self.forum.removed(chat, top)
        {
            return;
        }
        let ticket = self.request(Request::TopicInfo(chat, top));
        self.forum.sync.reading.insert(key, ticket);
    }
    pub(in crate::ui::home) fn topic_info_ready(
        &mut self,
        chat: ChatId,
        top: MsgId,
        ticket: Ticket,
        result: Result<Reply, String>,
    ) {
        let key = (chat, top);
        if self.forum.sync.reading.get(&key) != Some(&ticket) {
            return;
        }
        self.forum.sync.reading.remove(&key);
        match result {
            Ok(Reply::TopicInfo(Some(t))) if t.id == top => {
                self.forum.observe(chat, &t);
                self.alerts.observe_topic(chat, top, t.notify, ticket);
                if let Some(current) = self
                    .threads
                    .current
                    .as_mut()
                    .filter(|v| v.post.is_none() && (v.chat, v.top) == key)
                {
                    current.title.clone_from(&t.title);
                    current.emoji = t.emoji;
                    current.color = t.color;
                    current.closed = t.closed || t.hidden;
                    current.read = current.read.max(t.read);
                }
                if self.forum.list_chat == Some(chat)
                    && let Some(v) = self.threads.topics.iter_mut().find(|v| v.id == top)
                {
                    let mut updated = t;
                    if updated.last < v.last
                        || updated.last == v.last && v.preview.is_some()
                        || self.forum.sync.deleted.contains(&updated.last)
                        || self
                            .histories
                            .get(&chat)
                            .is_some_and(|h| h.deleted.contains(&updated.last))
                    {
                        updated.last = v.last;
                        updated.date = v.date;
                        updated.preview = v.preview.take();
                        updated.unread = v.unread;
                    }
                    if updated.read < v.read && updated.last == v.last {
                        updated.unread = updated.unread.min(v.unread);
                    }
                    updated.read = updated.read.max(v.read);
                    if updated.read >= updated.last {
                        updated.unread = 0;
                    }
                    *v = updated;
                }
            }
            Ok(Reply::TopicInfo(None)) if top > 1 => {
                self.topic_notice(chat, TopicNotice::Deleted(top))
            }
            _ => {}
        }
    }
    pub(in crate::ui::home) fn topic_notice(&mut self, chat: ChatId, change: TopicNotice) {
        use TopicNotice::*;
        if chat == 0 || matches!(change, Deleted(1)) || change.top().is_some_and(|top| top <= 0) {
            return;
        }
        let list = self.forum.list_chat == Some(chat);
        self.forum.finder.notice(chat, &change);
        if list
            && let Created(t) = &change
            && !self.forum.removed(chat, t.id)
        {
            self.forum.finder.observe(chat, t);
        }
        let open = list
            && (self.forum.pane_chat() == Some(chat)
                || matches!(self.sheet,Sheet::Topics(id) if id==chat)
                || matches!(self.sheet, Sheet::Forward(..))
                    && self.forwarding.to == Some(chat)
                    && self.forwarding.choosing);
        if let Some(top) = change.top() {
            let key = (chat, top);
            if self.forum.removed(chat, top) {
                return;
            }
            if !matches!(change, Pinned(..))
                && let Some(ticket) = self.forum.sync.reading.remove(&key)
            {
                self.cancel_read(ticket);
            }
            let mut gate = self
                .forum
                .sync
                .restricted
                .get(&key)
                .copied()
                .unwrap_or_default();
            match &change {
                Edited { closed, hidden, .. } => {
                    if let Some(v) = closed {
                        gate.closed = *v;
                    }
                    if let Some(v) = hidden
                        && top == 1
                    {
                        gate.hidden = *v;
                    }
                }
                Deleted(_) => {
                    gate.deleted = true;
                    self.threads.forget_topic_places(chat, &[top]);
                    self.alerts.forget_topic(chat, top);
                }
                _ => {}
            }
            self.forum.gate(key, gate);
            if let Some(active) = self
                .threads
                .current
                .as_mut()
                .filter(|v| v.post.is_none() && (v.chat, v.top) == key)
            {
                if let Edited {
                    title: Some(title), ..
                } = &change
                {
                    active.title.clone_from(title);
                }
                if let Edited {
                    emoji: Some(id), ..
                } = &change
                {
                    active.emoji = (*id != 0).then_some(*id);
                }
                if matches!(change, Deleted(_)) {
                    active.title = "Тема удалена".into();
                    active.emoji = None;
                }
                active.closed = gate.blocked();
            }
            if gate.blocked()
                && self.active == Some(chat)
                && self.threads.current.as_ref().map_or(1, |v| v.top) == top
            {
                self.stop_typing();
                self.emoji_open = false;
            }
            if matches!(change, Deleted(_))
                && self.forum.form.as_ref().is_some_and(|f| {
                    f.chat == chat && f.topic.as_ref().is_some_and(|t| t.id == top)
                })
            {
                let pane = self.forum.form.take().is_some_and(|form| form.from_pane);
                if matches!(self.sheet,Sheet::TopicEditor(id) if id==chat) {
                    self.sheet = if pane {
                        Sheet::None
                    } else {
                        Sheet::Topics(chat)
                    };
                    self.notify("Эта тема уже удалена");
                }
            }
        }
        if list {
            if open
                && (matches!(change, Order(None))
                    || matches!(change,Pinned(id,true) if !self.threads.topics.iter().any(|v|v.id==id)))
                && self.threads.loading.is_none()
            {
                self.find_topics(chat, false);
            }
            patch(&mut self.threads.topics, &change, &self.threads.query);
            if self.threads.loading.is_some() {
                if self.forum.sync.deferred.len() >= 256 {
                    self.find_topics(chat, false);
                }
                self.forum.sync.deferred.push(change);
            }
        }
    }
    pub(in crate::ui::home) fn forum_deletions(&mut self, chat: ChatId, ids: &[MsgId]) {
        self.threads.forget_topic_places(chat, ids);
        if !self.chats.get(&chat).is_some_and(|c| c.forum) {
            return;
        }
        let visible = self
            .threads
            .current
            .as_ref()
            .filter(|v| v.chat == chat && v.post.is_none())
            .map(|v| v.top);
        let removed: HashSet<_> = ids.iter().copied().filter(|id| *id > 0).collect();
        if removed.is_empty() {
            return;
        }
        let mut deleted = Vec::new();
        if let Some(id) = visible.filter(|&v| v > 1 && removed.contains(&v)) {
            deleted.push(id);
        }
        if self.forum.list_chat == Some(chat) {
            if self.threads.loading.is_some() {
                if self.forum.sync.deleted.len().saturating_add(ids.len()) > 4096 {
                    self.find_topics(chat, false);
                }
                self.forum
                    .sync
                    .arrivals
                    .retain(|a| !removed.contains(&a.id));
            } else if self.forum.sync.deleted.len().saturating_add(removed.len()) > 4096 {
                self.forum.sync.deleted.clear();
            }
            // Even an unopened forum can have summary reads in flight. Keep a
            // bounded deletion set without depending on an existing History.
            self.forum
                .sync
                .deleted
                .extend(removed.iter().copied().take(4096));
            self.forum.sync.repair.remove(
                &mut self.threads.topics,
                &removed,
                self.histories.get(&chat),
                false,
            );
            let outdated: Vec<_> = self
                .forum
                .sync
                .reading
                .keys()
                .filter(|(peer, top)| *peer == chat && self.forum.sync.repair.dirty.contains(top))
                .copied()
                .collect();
            for key in outdated {
                if let Some(ticket) = self.forum.sync.reading.remove(&key) {
                    self.cancel_read(ticket);
                }
            }
            deleted.extend(
                self.threads
                    .topics
                    .iter()
                    .map(|t| t.id)
                    .filter(|&id| id > 1 && removed.contains(&id)),
            );
        }
        if let Some(t) = self
            .forum
            .form
            .as_ref()
            .filter(|f| f.chat == chat)
            .and_then(|f| f.topic.as_ref())
            && t.id > 1
            && ids.contains(&t.id)
        {
            deleted.push(t.id);
        }
        for id in deleted {
            self.topic_notice(chat, TopicNotice::Deleted(id));
        }
    }
    pub(in crate::ui::home) fn route_forum(&mut self, m: &mut Message, new: bool) {
        if !self.chats.get(&m.chat).is_some_and(|c| c.forum) {
            return;
        }
        let top = m.forum_topic();
        m.thread = Some(top);
        if self.forum.list_chat != Some(m.chat)
            || m.id <= 0
            || self.forum.sync.deleted.contains(&m.id)
            || self
                .histories
                .get(&m.chat)
                .is_some_and(|h| h.deleted.contains(&m.id))
        {
            return;
        }
        let delta = Arrival {
            top,
            id: m.id,
            new,
            incoming: !m.outgoing,
            date: m.time.clamp(0, i32::MAX as i64) as i32,
            preview: crate::telegram::TopicPreview::from_message(m),
        };
        delta.apply(&mut self.threads.topics);
        if self.threads.loading.is_some() {
            if self.forum.sync.arrivals.len() >= 256 {
                self.find_topics(m.chat, false);
            }
            self.forum.sync.arrivals.push(delta);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn update(top: i32, closed: Option<bool>, hidden: Option<bool>) -> TopicNotice {
        TopicNotice::Edited {
            top,
            closed,
            hidden,
            title: None,
            emoji: None,
        }
    }
    fn dialog() -> Desk {
        let mut d = Desk::demo(&Options::parse(["--demo".to_string()].into_iter()));
        d.select(-201);
        d
    }
    #[test]
    fn server_closure_blocks_send_and_preserves_plaintext_until_reopened() {
        let mut d = dialog();
        let t = Control::samples()[1].clone();
        d.show_thread(-201, None, -201, t);
        d.draft.text = "Буду к семи".into();
        d.topic_notice(-201, update(84, Some(true), None));
        d.topic_notice(
            -201,
            TopicNotice::Edited {
                top: 84,
                title: Some("Залы".into()),
                emoji: None,
                closed: None,
                hidden: None,
            },
        );
        d.topic_notice(-202, update(84, Some(false), None));
        d.send(&Prefs::default());
        assert_eq!(d.draft.text, "Буду к семи");
        assert!(
            !d.queue
                .iter()
                .any(|(_, r)| matches!(r, Request::Send { .. }))
        );
        assert_eq!(d.threads.current.as_ref().unwrap().title, "Залы");
        d.topic_notice(-201, update(84, Some(false), None));
        assert!(d.thread_writable(-201));
        d.forum_deletions(-201, &[21, 84, 93]);
        assert!(!d.thread_writable(-201));
        assert_eq!(d.draft.text, "Буду к семи");
        d.topic_notice(-201, update(84, Some(false), None));
        assert!(d.forum.removed(-201, 84));
        assert!(!d.thread_writable(-201));
        d.thread_back();
        assert!(d.thread_writable(-201));
    }
    #[test]
    fn general_is_not_writable_when_hidden_even_if_unlocked() {
        let mut d = dialog();
        assert!(d.thread_writable(-201));
        d.topic_notice(-201, update(1, Some(true), None));
        d.topic_notice(-201, update(1, None, Some(true)));
        d.topic_notice(-201, update(1, Some(false), None));
        assert!(!d.thread_writable(-201));
        d.topic_notice(-201, update(1, None, Some(false)));
        assert!(d.thread_writable(-201));
        d.topic_notice(-201, TopicNotice::Deleted(1));
        assert!(!d.forum.removed(-201, 1));
    }
    #[test]
    fn live_updates_beat_delayed_page_and_info_read() {
        let mut d = dialog();
        d.reset_topics(-201);
        d.forum.sync.reading.insert((-201, 84), 345);
        d.topic_notice(-201, update(84, Some(true), None));
        d.topic_notice(-201, TopicNotice::Deleted(41));
        d.topic_notice(-201, TopicNotice::Order(Some(vec![23, 1])));
        d.dispatch(&Context::default(), &Prefs::default(), None);
        d.topic_info_ready(
            -201,
            84,
            345,
            Ok(Reply::TopicInfo(Some(Control::samples()[1].clone()))),
        );
        let items = &d.threads.topics;
        assert_eq!(items.len(), 4);
        assert_eq!((items[0].id, items[1].id), (23, 1));
        assert!(items[0].pinned && items[1].pinned);
        assert!(items.iter().find(|v| v.id == 84).unwrap().closed);
        assert!(d.forum.blocked(-201, 84));
        assert!(d.forum.removed(-201, 41));
    }
    #[test]
    fn incoming_general_reply_is_not_a_topic_root() {
        let mut d = dialog();
        let mut m = Message {
            chat: -201,
            thread: Some(84),
            non_topic_reply: true,
            reply: Some(84),
            ..Default::default()
        };
        d.route_forum(&mut m, true);
        assert_eq!(m.thread, Some(1));
        assert!(!m.in_thread(84, |_| true));
        assert!(m.in_thread(1, |_| false));
        let mut active = Message {
            chat: -201,
            thread: Some(84),
            reply: Some(99),
            ..Default::default()
        };
        d.route_forum(&mut active, true);
        assert_eq!(active.thread, Some(84));
        let mut direct = Message {
            chat: 101,
            reply: Some(21),
            thread: Some(21),
            non_topic_reply: true,
            ..Default::default()
        };
        d.route_forum(&mut direct, true);
        assert_eq!(direct.thread, Some(21));
    }
}
