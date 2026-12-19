//! Updates can overtake history requests. Keep changes with just those
//! requests which were already in flight, and forget them on completion.
use super::*;
use std::sync::Arc;

type Replacement = Option<Arc<Message>>;
const PER_REQUEST: usize = 1024;
#[derive(Default)]
pub(super) struct InFlight {
    changes: HashMap<Ticket, HashMap<(ChatId, MsgId), Replacement>>,
    stale: HashSet<Ticket>,
}

fn reads(r: &Request, peer: Option<ChatId>) -> bool {
    let target = match r {
        Request::Around { chat, .. }
        | Request::Locate(chat, _)
        | Request::History { chat, .. }
        | Request::CatchUp { chat, .. }
        | Request::InWindow { chat, .. }
        | Request::ThreadWindow { chat, .. }
        | Request::ThreadPage { chat, .. }
        | Request::Pinned(chat)
        | Request::Vote { chat, .. }
        | Request::PollEdit { chat, .. }
        | Request::RefreshPoll { chat, .. }
        | Request::DeliveryDetails(chat, _) => *chat,
        Request::Find(spec) => spec.chat,
        Request::Directory { people: false, .. } => return true,
        _ => return false,
    };
    peer.map_or(target > -1_000_000_000_000, |id| target == id)
}
impl InFlight {
    pub(super) fn cancel(&mut self, ticket: Ticket) {
        self.changes.remove(&ticket);
        self.stale.remove(&ticket);
    }
    pub(super) fn edited(&mut self, pending: &HashMap<Ticket, Request>, m: &Message) {
        let mut copy = None;
        for (&ticket, req) in pending {
            if !reads(req, Some(m.chat)) {
                continue;
            }
            if self.stale.contains(&ticket) {
                continue;
            }
            let updates = self.changes.entry(ticket).or_default();
            if let Some(prior) = updates.get(&(m.chat, m.id))
                && prior.as_ref().is_none_or(|v| v.edit_time > m.edit_time)
            {
                continue;
            }
            if updates.len() >= PER_REQUEST {
                self.stale.insert(ticket);
                self.changes.remove(&ticket);
                continue;
            }
            updates.insert(
                (m.chat, m.id),
                Some(Arc::clone(copy.get_or_insert_with(|| Arc::new(m.clone())))),
            );
        }
    }
    pub(super) fn deleted(
        &mut self,
        pending: &HashMap<Ticket, Request>,
        chat: Option<ChatId>,
        ids: &[MsgId],
    ) {
        for (&ticket, req) in pending {
            if !reads(req, chat) {
                continue;
            }
            if self.stale.contains(&ticket) {
                continue;
            }
            let updates = self.changes.entry(ticket).or_default();
            if updates.len().saturating_add(ids.len()) > PER_REQUEST {
                self.stale.insert(ticket);
                self.changes.remove(&ticket);
                continue;
            }
            if chat.is_none() {
                let removed = ids.iter().copied().collect::<HashSet<_>>();
                updates.retain(|&(peer, msg), _| {
                    peer <= -1_000_000_000_000 || !removed.contains(&msg)
                });
            }
            for &id in ids {
                updates.insert((chat.unwrap_or(0), id), None);
            }
        }
    }
    pub(super) fn expire(&mut self, now: i64) {
        for entries in self.changes.values_mut() {
            for value in entries.values_mut() {
                if value
                    .as_ref()
                    .is_some_and(|m| m.expires.is_some_and(|d| d <= now))
                {
                    *value = None;
                }
            }
        }
    }
    pub(super) fn apply(&mut self, ticket: Ticket, result: &mut Result<Reply, String>) {
        if self.stale.remove(&ticket) {
            *result = Err("Во время загрузки история изменилась. Повторите запрос".into());
            return;
        }
        let Some(changes) = self.changes.remove(&ticket) else {
            return;
        };
        let Ok(reply) = result else {
            return;
        };
        let substitute = |m: &mut Message| {
            if m.chat > -1_000_000_000_000 && changes.contains_key(&(0, m.id)) {
                return false;
            }
            match changes.get(&(m.chat, m.id)) {
                Some(Some(edit)) => {
                    if edit.edit_time >= m.edit_time {
                        m.clone_from(edit.as_ref());
                    }
                    true
                }
                Some(None) => false,
                None => true,
            }
        };
        match reply {
            Reply::Around { messages, .. } | Reply::History { messages, .. } => {
                for m in messages {
                    if !substitute(m) {
                        // Let History::page advance its cursor even if a whole
                        // page disappeared between request and response.
                        *m = Message {
                            chat: m.chat,
                            id: m.id,
                            expires: Some(0),
                            ..Default::default()
                        };
                    }
                }
            }
            Reply::Found { rows, .. } | Reply::Messages(rows) => rows.retain_mut(substitute),
            Reply::Directory { rows, .. } => {
                rows.retain_mut(|row| row.message.as_deref_mut().is_none_or(substitute))
            }
            _ => (),
        }
    }
}
