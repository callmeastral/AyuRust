use super::*;
mod demo;
mod panel;
#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    #[default]
    All,
    Missed,
    Video,
    Outgoing,
}
#[derive(Default)]
pub(super) struct Journal {
    active: bool,
    source: Option<ChatId>,
    tab: Tab,
    entries: Vec<CallEntry>,
    peers: HashMap<ChatId, Chat>,
    indexed: HashMap<ChatId, String>,
    removed: HashSet<MsgId>,
    seen: HashSet<(ChatId, MsgId)>,
    shown: Vec<usize>,
    expires: Option<i64>,
    query: String,
    scroll: Scroll,
    pending: Option<Ticket>,
    next: MsgId,
    error: String,
    dirty: bool,
}
impl Journal {
    fn spec(&self) -> CallQuery {
        CallQuery {
            peer: self.source,
            missed: self.tab == Tab::Missed,
            before: self.next,
        }
    }
    pub(super) fn remove(&mut self, ids: &[MsgId]) {
        if !self.active {
            return;
        }
        self.removed.extend(ids.iter().copied());
        self.entries.retain(|v| !self.removed.contains(&v.id));
        self.dirty = true;
    }
    fn push(&mut self, entry: CallEntry) {
        if !self.removed.contains(&entry.id) && self.seen.insert((entry.chat, entry.id)) {
            self.entries.push(entry);
            self.expires = self.expires.into_iter().chain(entry.expires).min();
            self.dirty = true;
        }
    }
    fn reindex(&mut self, now: i64) {
        if self.expires.is_some_and(|t| t <= now) {
            self.entries.retain(|r| r.live(now));
            self.expires = self.entries.iter().filter_map(|v| v.expires).min();
            self.dirty = true;
        }
        if !self.dirty {
            return;
        }
        let query = self.query.trim().trim_start_matches('@').to_lowercase();
        self.shown.clear();
        self.shown
            .extend(self.entries.iter().enumerate().filter_map(|(i, v)| {
                let pass = match self.tab {
                    Tab::All => true,
                    Tab::Missed => v.call.missed(),
                    Tab::Outgoing => v.call.outgoing,
                    Tab::Video => v.call.video,
                };
                (pass
                    && (query.is_empty()
                        || self
                            .indexed
                            .get(&v.chat)
                            .is_some_and(|s| s.contains(&query))))
                .then_some(i)
            }));
        self.dirty = false;
    }
}
impl Desk {
    pub(super) fn open_calls(&mut self, source: Option<ChatId>, missed: bool) {
        if self.obscured
            || source.is_some_and(|peer| {
                peer <= 0 || peer == self.me || self.local.ignored.contains(&peer)
            })
        {
            return;
        }
        self.close_calls();
        self.calls.active = true;
        self.calls.source = source;
        self.calls.tab = if missed { Tab::Missed } else { Tab::All };
        self.sheet = Sheet::Calls;
        self.more_calls()
    }
    fn load_calls(&mut self, peer: Option<ChatId>, tab: Tab) {
        if self.calls.source == peer && self.calls.tab == tab {
            return;
        }
        if self.calls.source == peer && self.calls.tab != Tab::Missed && tab != Tab::Missed {
            self.calls.tab = tab;
            self.calls.dirty = true;
            self.calls.scroll.jump(0.);
        } else {
            let query = if peer == self.calls.source {
                std::mem::take(&mut self.calls.query)
            } else {
                String::new()
            };
            self.open_calls(peer, tab == Tab::Missed);
            self.calls.query = query;
            self.calls.tab = tab;
        }
    }
    fn more_calls(&mut self) {
        if !self.calls.active || self.calls.pending.is_some() {
            return;
        }
        self.calls.error.clear();
        self.calls.pending = Some(self.request(Request::Calls(self.calls.spec())));
    }
    pub(super) fn close_calls(&mut self) {
        if !self.calls.active {
            return;
        }
        if let Some(t) = self.calls.pending.take() {
            self.cancel_read(t)
        }
        self.calls = Default::default()
    }
    fn index_call_peer(&mut self, peer: Chat) {
        let alias = self.local.aliases.get(&peer.id).map_or("", String::as_str);
        self.calls.indexed.insert(
            peer.id,
            format!("{} {} {}", alias, peer.title, peer.username).to_lowercase(),
        );
        self.calls.peers.insert(peer.id, peer);
        self.calls.dirty = true;
    }
    fn call_allowed(&self, entry: CallEntry, prefs: &Prefs) -> bool {
        if self.local.ignored.contains(&entry.chat)
            || self.local.hidden.contains(&(entry.chat, entry.id))
            || self
                .histories
                .get(&entry.chat)
                .is_some_and(|h| h.deleted.contains(&entry.id))
        {
            return false;
        }
        if !entry.call.outgoing
            && prefs.filters_enabled
            && prefs.filter_private
            && !self.local.keywords.is_empty()
        {
            let label = entry.call.label().to_lowercase();
            if self
                .local
                .keywords
                .iter()
                .any(|k| !k.trim().is_empty() && label.contains(k.trim().to_lowercase().as_str()))
            {
                return false;
            }
        }
        true
    }
    pub(super) fn calls_ready(
        &mut self,
        q: CallQuery,
        ticket: Ticket,
        result: Result<Reply, String>,
        prefs: &Prefs,
    ) {
        if self.calls.pending != Some(ticket) {
            return;
        }
        self.calls.pending = None;
        if self.obscured
            || prefs.streamer
            || !matches!(self.sheet, Sheet::Calls)
            || q != self.calls.spec()
        {
            self.close_calls();
            return;
        }
        let page = match result {
            Ok(Reply::Calls(page)) => page,
            err => {
                self.calls.error = err
                    .err()
                    .unwrap_or_else(|| "Не удалось получить журнал".into());
                return;
            }
        };
        let now = chrono::Utc::now().timestamp();
        for row in page.records {
            if !q.accepts(row, now)
                || !self.call_allowed(row, prefs)
                || self.calls.removed.contains(&row.id)
            {
                continue;
            }
            if !self.calls.peers.contains_key(&row.chat) {
                let Some(peer) = self
                    .chats
                    .get(&row.chat)
                    .or_else(|| page.peers.get(&row.chat))
                    .filter(|p| p.kind == Kind::User)
                    .cloned()
                else {
                    continue;
                };
                self.index_call_peer(peer);
            }
            self.calls.push(row);
        }
        self.calls.next = if page.next > 0 && (q.before == 0 || page.next < q.before) {
            page.next
        } else {
            0
        };
    }
    pub(super) fn call_arrived(&mut self, m: &Message, call: CallInfo, prefs: &Prefs) {
        if !self.calls.active
            || self.obscured
            || prefs.streamer
            || !matches!(self.sheet, Sheet::Calls)
        {
            return;
        }
        let row = CallEntry {
            chat: m.chat,
            id: m.id,
            time: m.time,
            expires: m.expires,
            call,
        };
        let q = CallQuery {
            before: 0,
            ..self.calls.spec()
        };
        if !q.accepts(row, chrono::Utc::now().timestamp())
            || !self.call_allowed(row, prefs)
            || self.calls.seen.contains(&(m.chat, m.id))
        {
            return;
        }
        if !self.calls.peers.contains_key(&row.chat) {
            let peer = self.chats.get(&m.chat).cloned().unwrap_or_else(|| {
                Chat {
                    id: m.chat,
                    kind: Kind::User,
                    title: if !m.outgoing && !m.author.is_empty() {
                        m.author.to_string()
                    } else {
                        "Контакт".into()
                    },
                    ..Default::default()
                }
                .indexed()
            });
            self.index_call_peer(peer);
        }
        self.calls.push(row);
        self.calls
            .entries
            .sort_unstable_by_key(|v| std::cmp::Reverse((v.time, v.id)));
        if self.calls.scroll.offset() > 1.
            && self.calls.tab != Tab::Video
            && self.calls.tab != Tab::Outgoing
            && self.calls.query.trim().is_empty()
        {
            self.calls.scroll.shift_anchor(panel::HEIGHT as f64);
        }
    }
    fn visit_call(&mut self, entry: CallEntry, prefs: &Prefs) {
        if prefs.streamer
            || self.obscured
            || !self.call_allowed(entry, prefs)
            || !entry.live(chrono::Utc::now().timestamp())
        {
            return;
        }
        let Some(chat) = self.calls.peers.get(&entry.chat).cloned() else {
            return;
        };
        self.close_calls();
        if self.offline() {
            let h = self.histories.entry(entry.chat).or_default();
            if h.get(entry.id).is_none() {
                h.upsert(Message {
                    chat: entry.chat,
                    sender: if entry.call.outgoing {
                        self.me
                    } else {
                        entry.chat
                    },
                    time: entry.time,
                    id: entry.id,
                    outgoing: entry.call.outgoing,
                    service: true,
                    text: entry.call.label(),
                    ..Default::default()
                });
            }
        }
        self.open_person(chat);
        self.jump(entry.chat, entry.id);
    }
}

#[cfg(test)]
impl Journal {
    pub(super) fn shown_calls(&self) -> Vec<CallEntry> {
        self.shown.iter().map(|&i| self.entries[i]).collect()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn entry(id: i32) -> CallEntry {
        CallEntry {
            chat: 101,
            id,
            time: 1100,
            expires: Some(1200),
            call: CallInfo::default(),
        }
    }
    #[test]
    fn journal_discards_revoked_calls_even_if_an_older_page_arrives_later() {
        let mut j = Journal {
            active: true,
            ..Default::default()
        };
        let mut keep = entry(45);
        keep.expires = None;
        j.push(keep);
        j.push(entry(46));
        j.remove(&[47, 48, 49]);
        j.push(entry(49));
        j.push(keep);
        j.reindex(1150);
        assert_eq!(j.shown.len(), 2);
        j.reindex(1200);
        assert_eq!(j.shown_calls(), vec![keep]);
        assert!(j.expires.is_none());
        j.remove(&[45]);
        j.reindex(1210);
        assert!(j.shown.is_empty());
    }
    #[test]
    fn journal_ignores_stale_results_and_drops_its_index_on_close() {
        let options = Options::parse(["--demo".to_owned()].into_iter());
        let mut d = Desk::demo(&options);
        let prefs = Prefs::default();
        d.open_calls(None, false);
        let q = d.calls.spec();
        let old = d.calls.pending.unwrap();
        d.load_calls(None, Tab::Missed);
        let new = d.calls.pending.unwrap();
        assert_ne!(old, new);
        let late = d.demo_calls(q);
        d.calls_ready(q, old, Ok(Reply::Calls(Box::new(late))), &prefs);
        assert!(d.calls.entries.is_empty());
        assert_eq!(d.calls.pending, Some(new));
        d.close_calls();
        assert!(d.calls.peers.is_empty() && d.calls.pending.is_none());
        assert!(!d.queue.iter().any(|(id, _)| *id == old || *id == new));
    }
}
