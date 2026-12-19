//! Some received messages never become part of a long-lived History.
//! A topic window is replaced when leaving the topic, and for an unopened
//! conversation only the last preview survives. Hold eligible text briefly
//! in RAM if retention is enabled. No browsing or persistence before deletion.
use super::*;
use std::collections::{HashMap, VecDeque};
use zeroize::Zeroize;

type Key = (ChatId, MsgId);
const COUNT: usize = 256;
const BYTES: usize = 512 * 1024;
const KEEP: Duration = Duration::from_secs(10 * 60);

struct Candidate {
    text: CopyText,
    edited: Option<i64>,
    expires: Instant,
}
impl Drop for Candidate {
    fn drop(&mut self) {
        self.text.body.zeroize();
        self.text.author.zeroize();
    }
}

// The queue contains one entry per key. Replacing a message removes its
// previous position, so edits cannot leave an unbounded list of deadlines.
#[derive(Default)]
pub(in crate::ui::home) struct Recent {
    items: HashMap<Key, Candidate>,
    queue: VecDeque<Key>,
    bytes: usize,
}

impl Recent {
    pub(in crate::ui::home) fn clear(&mut self) {
        self.items.clear();
        self.queue.clear();
        self.bytes = 0;
    }

    fn unlink(&mut self, key: Key) -> Option<Candidate> {
        let item = self.items.remove(&key)?;
        self.bytes -= item.text.bytes();
        Some(item)
    }

    fn remove(&mut self, key: Key) -> Option<Candidate> {
        let item = self.unlink(key)?;
        self.queue.retain(|&k| k != key);
        Some(item)
    }

    fn trim(&mut self, now: Instant) {
        while let Some(&key) = self.queue.front() {
            if self.items.len() <= COUNT && self.bytes <= BYTES && self.items[&key].expires > now {
                break;
            }
            self.queue.pop_front();
            self.unlink(key);
        }
    }

    fn put(&mut self, text: CopyText, edited: Option<i64>, now: Instant) {
        let key = (text.chat, text.id);
        if self.items.get(&key).is_some_and(|v| v.edited > edited) {
            return;
        }
        self.remove(key);
        self.bytes += text.bytes();
        self.items.insert(
            key,
            Candidate {
                text,
                edited,
                expires: now + KEEP,
            },
        );
        self.queue.push_back(key);
        self.trim(now);
    }

    pub(in crate::ui::home) fn forget(&mut self, removal: Removal) {
        match removal {
            Removal::One(c, i) => {
                self.remove((c, i));
            }
            Removal::Profile => self.clear(),
            Removal::Chat(chat) | Removal::Topic(chat, _) => {
                if self.items.is_empty() {
                    return;
                }
                let top = if let Removal::Topic(_, top) = removal {
                    Some(top)
                } else {
                    None
                };
                self.items.retain(|&(c, _), item| {
                    if c != chat || top.is_some() && item.text.topic != top {
                        return true;
                    }
                    self.bytes -= item.text.bytes();
                    false
                });
                self.queue.retain(|key| self.items.contains_key(key));
            }
        }
    }

    pub(in crate::ui::home) fn purge(&mut self, chat: ChatId, ids: &[MsgId]) {
        if self.items.is_empty() {
            return;
        }
        let before = self.items.len();
        for &id in ids {
            self.unlink((chat, id));
        }
        if self.items.len() != before {
            self.queue.retain(|key| self.items.contains_key(key));
        }
    }

    pub(in crate::ui::home) fn targets(&self, ids: &[MsgId]) -> impl Iterator<Item = ChatId> {
        self.items
            .keys()
            .filter_map(|&(chat, id)| ids.contains(&id).then_some(chat))
    }

    pub(super) fn take(&mut self, chat: ChatId, id: MsgId, now: Instant) -> Option<CopyText> {
        if self.items.is_empty() {
            return None;
        }
        let entry = self.remove((chat, id))?;
        (entry.expires > now).then(|| entry.text.clone())
    }
}

impl Desk {
    fn retention_active(&self, prefs: &Prefs) -> bool {
        self.local.copies.enabled && !self.obscured && !prefs.streamer && !self.storage_error
    }

    pub(super) fn retention_allowed(&self, chat: ChatId, prefs: &Prefs) -> bool {
        self.retention_active(prefs)
            && !self.timer_running(chat)
            && self.chats.get(&chat).is_some_and(|c| {
                !c.left
                    && !c.protected
                    && matches!(c.kind, Kind::User | Kind::Group | Kind::Channel)
            })
    }

    pub(in crate::ui::home) fn prune_recent(&mut self, prefs: &Prefs) {
        let changed = if self.retention_active(prefs) {
            self.copy_images.sync(&self.local.copies)
        } else {
            self.copy_images.clear()
        };
        if changed {
            self.viewport.invalidate();
        }
        if self.recent_text.items.is_empty() {
            return;
        }
        if !self.retention_active(prefs) {
            self.recent_text.clear();
            return;
        }
        self.recent_text.trim(Instant::now());
    }

    pub(super) fn valid_copy_author(&self, sender: ChatId) -> bool {
        sender != self.me && !self.chats.get(&sender).is_some_and(|a| a.kind == Kind::Bot)
    }

    fn stage_received(&mut self, message: &Message, prefs: &Prefs, now: Instant) {
        let key = (message.chat, message.id);
        let Some(c) = self.chats.get(&message.chat) else {
            return;
        };
        if self.valid_copy_author(message.sender)
            && self.local.accepts(message, c.kind, prefs)
            && let Some(text) = CopyText::capture(message, c, 0, self.local.copies.media)
        {
            self.recent_text.put(text, message.edit_time, now);
        } else {
            self.recent_text.remove(key);
        }
    }

    pub(in crate::ui::home) fn recent_update(
        &mut self,
        message: &Message,
        new: bool,
        prefs: &Prefs,
    ) {
        if !self.retention_active(prefs) {
            if !self.recent_text.items.is_empty() {
                self.recent_text.clear();
            }
            return;
        }
        let chat = message.chat;
        let key = (chat, message.id);
        // A lone edit never creates a candidate. An existing candidate must
        // track edits or be discarded when its text becomes ineligible.
        if !self.recent_text.items.contains_key(&key)
            && (!new || self.active == Some(chat) || self.histories.contains_key(&chat))
        {
            return;
        }
        if !self.retention_allowed(chat, prefs) {
            self.recent_text.forget(Removal::Chat(chat));
            return;
        }
        if self
            .histories
            .get(&chat)
            .is_some_and(|h| h.deleted.contains(&message.id))
        {
            self.recent_text.remove(key);
            return;
        }
        self.stage_received(message, prefs, Instant::now());
    }

    pub(in crate::ui::home) fn recent_window(
        &mut self,
        chat: ChatId,
        messages: &[Message],
        prefs: &Prefs,
    ) {
        if !self.retention_allowed(chat, prefs) {
            return;
        }
        let now = Instant::now();
        for m in messages {
            if m.chat == chat
                && !self
                    .histories
                    .get(&chat)
                    .is_some_and(|h| h.deleted.contains(&m.id) || h.position(m.id).is_some())
            {
                self.stage_received(m, prefs, now);
            }
        }
    }
}

#[cfg(test)]
mod tests;
