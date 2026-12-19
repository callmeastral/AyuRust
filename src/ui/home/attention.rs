use super::*;

mod buttons;
pub(super) use buttons::symbol;

const WAIT: Duration = Duration::from_millis(180);
#[derive(Default)]
pub(super) struct Inbox {
    // A message can be queued or awaiting a reply, never both.
    visible: HashMap<(ChatId, MsgId), Option<Ticket>>,
    due: Option<Instant>,
    retry: Option<Instant>,
    failures: u32,
    navigating: Option<(Ticket, AlertTarget)>,
    last: HashMap<AlertKind, (AlertTarget, MsgId)>,
    clear: HashSet<AlertTarget>,
}
impl Inbox {
    pub(super) fn saw(&mut self, ctx: &Context, chat: ChatId, id: MsgId) {
        if chat == 0
            || id <= 0
            || self.visible.contains_key(&(chat, id))
            || self.visible.len() >= 512
        {
            return;
        }
        self.visible.insert((chat, id), None);
        self.due.get_or_insert_with(|| Instant::now() + WAIT);
        ctx.request_repaint_after(WAIT);
    }
    fn due(&mut self, ctx: &Context) -> Option<(ChatId, Vec<MsgId>)> {
        let now = Instant::now();
        let due = self.due?.max(self.retry.unwrap_or(now));
        if due > now {
            ctx.request_repaint_after(due - now);
            return None;
        }
        self.due = None;
        let chat = self
            .visible
            .iter()
            .find(|(_, t)| t.is_none())
            .map(|(&(c, _), _)| c)?;
        let ids = self
            .visible
            .iter()
            .filter_map(|(&(c, id), t)| (chat == c && t.is_none()).then_some(id))
            .take(100)
            .collect();
        Some((chat, ids))
    }
}

impl Desk {
    pub(super) fn content_tick(&mut self, ctx: &Context) {
        if !self.connected && !self.offline() {
            return;
        }
        let Some((chat, ids)) = self.inbox.due(ctx) else {
            return;
        };
        let t = self.request(Request::ReadContents {
            chat,
            ids: ids.clone(),
        });
        for id in ids {
            self.inbox.visible.insert((chat, id), Some(t));
        }
        if self.inbox.visible.values().any(|v| v.is_none()) {
            self.inbox.due = Some(Instant::now() + WAIT);
            ctx.request_repaint_after(WAIT);
        }
    }
    pub(super) fn content_reply(
        &mut self,
        ticket: Ticket,
        chat: ChatId,
        ids: &[MsgId],
        ok: bool,
        ctx: &Context,
    ) {
        let mut confirmed = Vec::new();
        for &id in ids {
            if self.inbox.visible.get(&(chat, id)) != Some(&Some(ticket)) {
                continue;
            }
            if ok {
                self.inbox.visible.remove(&(chat, id));
                confirmed.push(id);
            } else {
                self.inbox.visible.insert((chat, id), None);
            }
        }
        if ok {
            self.inbox.failures = 0;
            self.inbox.retry = None;
            self.contents_read(Some(chat), &confirmed);
            ctx.request_repaint();
        } else {
            self.inbox.failures = (self.inbox.failures + 1).min(6);
            let delay = Duration::from_secs(1 << self.inbox.failures);
            self.inbox.retry = Some(Instant::now() + delay);
            self.inbox.due = self.inbox.retry;
            ctx.request_repaint_after(delay);
        }
    }
    pub(super) fn contents_read(&mut self, chat: Option<ChatId>, ids: &[MsgId]) {
        if ids.is_empty() {
            return;
        }
        // Basic groups and private chats share an ID space. Channel IDs
        // must only be matched inside the channel named by the update.
        if let Some(chat) = chat {
            for &id in ids {
                self.content_seen(chat, id);
            }
            if !self.offline() {
                self.sync.peer(chat);
            }
        } else {
            let mut found = Vec::new();
            for (&chat, h) in &self.histories {
                if chat <= -1_000_000_000_000 {
                    continue;
                }
                for &id in ids {
                    if h.get(id)
                        .is_some_and(|m| m.attention != Attention::default())
                    {
                        found.push((chat, id));
                    }
                }
            }
            for (chat, id) in found {
                self.content_seen(chat, id);
            }
        }
    }
    pub(super) fn discard_attention(&mut self, chat: ChatId, ids: &[MsgId]) {
        for &id in ids {
            self.inbox.visible.remove(&(chat, id));
            if let Some(m) = self.histories.get(&chat).and_then(|h| h.get(id))
                && m.attention != Attention::default()
            {
                self.attention_changed(chat, m.thread, m.attention, Attention::default());
            }
        }
    }
    fn content_seen(&mut self, chat: ChatId, id: MsgId) {
        self.inbox.visible.remove(&(chat, id));
        let Some(h) = self.histories.get_mut(&chat) else {
            return;
        };
        let Some(m) = h.get(id) else {
            return;
        };
        let old = m.attention;
        if old == Attention::default() {
            return;
        }
        let top = m.thread;
        h.update(id, |m| m.attention = Attention::default());
        if let Some(m) = h.get(id) {
            self.in_flight.edited(&self.pending, m);
        }
        self.attention_changed(chat, top, old, Attention::default());
    }
    pub(super) fn attention_changed(
        &mut self,
        chat: ChatId,
        top: Option<MsgId>,
        old: Attention,
        next: Attention,
    ) {
        if old == next {
            return;
        }
        if let Some(c) = self.chats.get_mut(&chat) {
            let prev = c.alerts.any();
            c.alerts.transition(old, next);
            if prev != c.alerts.any() {
                self.update_dialog(chat, false);
            }
        }
        if let Some(t) = self
            .threads
            .current
            .as_mut()
            .filter(|v| v.chat == chat && Some(v.top) == top)
        {
            t.alerts.transition(old, next);
        }
    }
    pub(super) fn unread_reaction(
        &mut self,
        chat: ChatId,
        id: MsgId,
        reactions: Vec<Reaction>,
        unread: Option<bool>,
        can_list: bool,
        tags: bool,
    ) {
        if let Some(h) = self.histories.get_mut(&chat)
            && let Some(m) = h.get(id)
        {
            let old = m.attention;
            let top = m.thread;
            let mut next = old;
            if let Some(value) = unread {
                next.reaction = value;
            }
            h.update(id, |m| {
                m.reactions = reactions.into();
                m.list_reactions = can_list;
                m.reactions_as_tags = tags;
                m.attention = next;
            });
            if let Some(m) = h.get(id) {
                self.in_flight.edited(&self.pending, m);
            }
            self.attention_changed(chat, top, old, next);
            if unread == Some(true) {
                self.inbox.visible.remove(&(chat, id));
            }
        }
        if unread.is_some() && !self.offline() {
            self.sync.peer(chat);
        }
    }
    pub(super) fn stop_alert_navigation(&mut self) {
        if let Some((ticket, _)) = self.inbox.navigating.take() {
            self.cancel_read(ticket);
        }
        self.inbox.last.clear();
    }
    fn alert_target(&self, kind: AlertKind) -> Option<AlertTarget> {
        Some(AlertTarget {
            chat: self.active?,
            top: self.threads.current.as_ref().map(|v| v.top),
            kind,
        })
    }
    pub(super) fn go_to_alert(&mut self, kind: AlertKind) {
        let Some(target) = self.alert_target(kind) else {
            return;
        };
        if self.sheet.open() || self.inbox.clear.contains(&target) {
            return;
        }
        if let Some((ticket, q)) = self.inbox.navigating {
            if q == target {
                return;
            }
            self.cancel_read(ticket);
        }
        let before = self
            .inbox
            .last
            .get(&kind)
            .filter(|(k, _)| *k == target)
            .map_or(0, |(_, id)| *id);
        let ticket = self.request(Request::UnreadAlerts { target, before });
        self.inbox.navigating = Some((ticket, target));
    }
    fn set_alert_count(&mut self, target: AlertTarget, n: u32) {
        if let Some(top) = target.top {
            if let Some(v) = self
                .threads
                .current
                .as_mut()
                .filter(|v| v.chat == target.chat && v.top == top)
            {
                v.alerts.set(target.kind, n);
            }
            return;
        }
        if let Some(chat) = self.chats.get_mut(&target.chat) {
            chat.alerts.set(target.kind, n);
            self.update_dialog(target.chat, false);
        }
    }
    pub(super) fn alert_page(
        &mut self,
        ticket: Ticket,
        target: AlertTarget,
        before: MsgId,
        result: Result<Reply, String>,
        prefs: &Prefs,
    ) {
        if self.inbox.navigating != Some((ticket, target)) {
            return;
        }
        self.inbox.navigating = None;
        if self.sheet.open() || prefs.streamer || self.alert_target(target.kind) != Some(target) {
            return;
        }
        let (ids, total) = match result {
            Ok(Reply::Alerts { ids, total }) => (ids, total),
            Err(e) => {
                self.notify(e);
                return;
            }
            _ => return,
        };
        if before == 0 {
            self.set_alert_count(target, total);
        }
        let h = self.histories.get(&target.chat);
        let pick = ids.iter().copied().find(|&id| {
            id > 0
                && (before == 0 || id < before)
                && !h.is_some_and(|v| v.deleted.contains(&id))
                && !self.inbox.visible.contains_key(&(target.chat, id))
        });
        let Some(id) = pick else {
            self.inbox.last.remove(&target.kind);
            if before > 0 {
                self.go_to_alert(target.kind);
            } else if total == 0 {
                self.notify("Все сообщения уже просмотрены");
            } else if ids.is_empty() {
                self.notify("Сообщение больше недоступно");
            }
            return;
        };
        self.inbox.last.insert(target.kind, (target, id));
        if let Some(top) = target.top {
            self.remember_position();
            self.thread_jump(target.chat, top, id);
        } else {
            self.follow_message(target.chat, id);
        }
    }
    pub(super) fn clear_alert_kind(&mut self, kind: AlertKind) {
        let Some(target) = self.alert_target(kind) else {
            return;
        };
        if !self.inbox.clear.insert(target) {
            return;
        }
        self.stop_alert_navigation();
        self.request(Request::ClearAlerts(target));
    }
    pub(super) fn alerts_cleared(&mut self, target: AlertTarget, result: Result<Reply, String>) {
        self.inbox.clear.remove(&target);
        if !self.offline() {
            self.sync.peer(target.chat);
        }
        if let Err(e) = result {
            self.notify(e);
            return;
        }
        if let Some(h) = self.histories.get_mut(&target.chat) {
            let ids = h
                .iter()
                .chain(
                    h.lookback
                        .as_ref()
                        .into_iter()
                        .flat_map(|v| v.history.iter()),
                )
                .filter(|m| {
                    m.attention.has(target.kind) && target.top.is_none_or(|id| m.thread == Some(id))
                })
                .map(|m| m.id)
                .collect::<HashSet<_>>();
            for id in ids {
                h.update(id, |m| m.attention.seen(target.kind));
                if let Some(m) = h.get(id) {
                    self.in_flight.edited(&self.pending, m);
                }
            }
        }
        if target.top.is_some()
            && let Some(topic) = self
                .threads
                .current
                .as_ref()
                .filter(|t| t.chat == target.chat && Some(t.top) == target.top)
            && let Some(chat) = self.chats.get_mut(&target.chat)
        {
            let count = chat
                .alerts
                .get(target.kind)
                .saturating_sub(topic.alerts.get(target.kind));
            chat.alerts.set(target.kind, count);
            self.update_dialog(target.chat, false);
        }
        self.set_alert_count(target, 0);
    }
    pub(super) fn demo_alerts(&self, target: AlertTarget, before: MsgId) -> Reply {
        let mut ids = Vec::new();
        let mut total = 0;
        if let Some(h) = self.histories.get(&target.chat) {
            for m in h.visible().iter().rev().filter(|m| {
                m.attention.has(target.kind) && target.top.is_none_or(|top| m.thread == Some(top))
            }) {
                total += 1;
                if ids.len() < 32 && (before == 0 || m.id < before) {
                    ids.push(m.id);
                }
            }
        }
        Reply::Alerts { ids, total }
    }
}

#[cfg(test)]
impl Inbox {
    pub(super) fn expedite(&mut self) {
        self.due = Some(Instant::now());
        self.retry = None;
    }
    pub(super) fn queued(&self, chat: ChatId, id: MsgId) -> bool {
        self.visible.contains_key(&(chat, id))
    }
}
