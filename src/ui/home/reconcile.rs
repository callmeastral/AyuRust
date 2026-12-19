use super::*;

const BATCH: usize = 48;
#[derive(Default)]
pub(super) struct Pending {
    peers: HashSet<ChatId>,
    pins: HashSet<ChatId>,
    due: Option<Instant>,
    failures: u8,
    pub(super) next_full: Option<Instant>,
}
impl Pending {
    fn add(&mut self, chat: ChatId, pin: bool) {
        if chat == 0 {
            return;
        }
        if pin {
            self.pins.insert(chat);
        } else {
            self.peers.insert(chat);
        }
        self.due
            .get_or_insert_with(|| Instant::now() + Duration::from_millis(360));
    }
    pub(super) fn peer(&mut self, chat: ChatId) {
        self.add(chat, false);
    }
    pub(super) fn pin(&mut self, chat: ChatId) {
        self.add(chat, true);
    }
    fn take(&mut self) -> Vec<ChatId> {
        let ids = self.peers.iter().copied().take(BATCH).collect::<Vec<_>>();
        for id in &ids {
            self.peers.remove(id);
        }
        ids
    }
    pub(super) fn finish(&mut self, ids: &[ChatId], failed: bool) {
        if !failed {
            self.failures = 0;
            return;
        }
        self.failures = self.failures.saturating_add(1);
        if self.failures <= 3 {
            self.peers.extend(ids);
        }
        if !self.peers.is_empty() {
            self.due = Some(Instant::now() + Duration::from_secs(3u64 << self.failures.min(4)));
        }
    }
}
impl Desk {
    pub(super) fn reconcile(&mut self, ctx: &Context) {
        if self.offline() || self.checking_out {
            return;
        }
        let now = Instant::now();
        if self.connected
            && let Some(chat) = self.active
            && let Some((after, waiting, failed)) = self
                .histories
                .get(&chat)
                .and_then(|h| h.recovery.as_ref())
                .map(|r| (r.after, r.waiting, r.failed))
            && waiting.is_none()
            && !failed
        {
            self.update_read = None;
            let ticket = self.request(Request::CatchUp { chat, after });
            self.histories
                .get_mut(&chat)
                .unwrap()
                .recovery
                .as_mut()
                .unwrap()
                .waiting = Some(ticket);
        }
        let full = self
            .pending
            .values()
            .chain(self.queue.iter().map(|(_, r)| r))
            .any(|r| matches!(r, Request::Dialogs));
        let targeted = self
            .pending
            .values()
            .chain(self.queue.iter().map(|(_, r)| r))
            .any(|r| matches!(r, Request::RefreshPeers(_)));
        if self.refresh_requested && !full && !targeted {
            if let Some(due) = self.sync.next_full.filter(|d| *d > now) {
                ctx.request_repaint_after(due - now);
            } else {
                self.refresh_requested = false;
                self.sync.peers.clear();
                self.sync.next_full = Some(now + Duration::from_secs(5));
                self.request(Request::Dialogs);
                return;
            }
        }
        let Some(due) = self.sync.due else {
            return;
        };
        if due > now {
            ctx.request_repaint_after(due - now);
            return;
        }
        for chat in std::mem::take(&mut self.sync.pins) {
            if self.active == Some(chat) {
                self.request(Request::Pinned(chat));
            }
        }
        if self.sync.peers.is_empty() {
            self.sync.due = None;
            return;
        }
        if full || targeted {
            return;
        }
        let ids = self.sync.take();
        self.sync.due = (!self.sync.peers.is_empty()).then(|| now + Duration::from_millis(400));
        self.request(Request::RefreshPeers(ids));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn targeted_refresh_coalesces_and_chunks_with_bounded_retry() {
        let mut pending = Pending::default();
        for id in 1..=121 {
            pending.peer(id);
            pending.peer(id);
            pending.pin(id);
            pending.pin(id);
        }
        assert_eq!(pending.peers.len(), 121);
        assert_eq!(pending.pins.len(), 121);
        let mut ids = Vec::new();
        for size in [48, 48, 25] {
            let batch = pending.take();
            assert_eq!(batch.len(), size);
            ids.extend(batch);
        }
        ids.sort();
        assert_eq!(ids, (1..=121).collect::<Vec<_>>());
        for _ in 0..3 {
            pending.finish(&[3, 5], true);
            assert_eq!(pending.take().len(), 2);
        }
        pending.finish(&[3, 5], true);
        assert!(pending.take().is_empty());
        pending.finish(&[9], false);
        assert_eq!(pending.failures, 0);
    }
}
