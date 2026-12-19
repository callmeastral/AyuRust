//! Previous plain-text versions of a loaded message. Opt-in per profile,
//! bounded independently of the deleted-text store.
use super::*;
use std::collections::VecDeque;

const PER_MESSAGE: usize = 20;
const MAX_VERSIONS: usize = 256;
const BYTES: usize = 1024 * 1024;
#[derive(Serialize, Deserialize, Clone)]
pub(crate) struct Revision {
    pub chat: ChatId,
    pub id: MsgId,
    pub sender: ChatId,
    pub body: String,
    pub time: i64,
    pub edited: bool,
    pub changed: i64,
}

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
pub(crate) struct Revisions {
    pub enabled: bool,
    items: Arc<VecDeque<Arc<Revision>>>,
    #[serde(skip)]
    bytes: usize,
}
impl Revisions {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
    pub fn has(&self, chat: ChatId, id: MsgId) -> bool {
        self.for_message(chat, id).next().is_some()
    }
    pub fn for_message(&self, chat: ChatId, id: MsgId) -> impl Iterator<Item = &Revision> {
        self.items
            .iter()
            .rev()
            .map(Arc::as_ref)
            .filter(move |r| r.chat == chat && r.id == id)
    }
    pub fn restore(&mut self) {
        self.bytes = self.items.iter().map(|r| r.body.len()).sum();
        self.trim();
    }
    fn trim(&mut self) {
        while self.items.len() > MAX_VERSIONS || self.bytes > BYTES {
            let Some(first) = Arc::make_mut(&mut self.items).pop_front() else {
                self.bytes = 0;
                break;
            };
            self.bytes = self.bytes.saturating_sub(first.body.len());
        }
    }
    pub fn forget_private(&mut self, ids: &[MsgId]) -> bool {
        if ids.is_empty() {
            return false;
        }
        let keep = |r: &Arc<Revision>| r.chat <= -1_000_000_000_000 || !ids.contains(&r.id);
        if self.items.iter().all(keep) {
            return false;
        }
        Arc::make_mut(&mut self.items).retain(keep);
        self.restore();
        true
    }
    pub fn forget(&mut self, chat: Option<ChatId>, ids: &[MsgId]) -> bool {
        let keep = |r: &Arc<Revision>| {
            chat.is_some_and(|c| c != r.chat) || !ids.is_empty() && !ids.contains(&r.id)
        };
        if self.items.iter().all(keep) {
            return false;
        }
        Arc::make_mut(&mut self.items).retain(keep);
        self.restore();
        true
    }
    pub fn eligible(m: &Message, c: &Chat) -> bool {
        CopyText::allowed(m, c)
    }
    pub fn record(&mut self, old: &Message, new: &Message, c: &Chat) -> bool {
        let Some(changed) = new.edit_time else {
            return false;
        };
        if !self.enabled
            || !Self::eligible(old, c)
            || !Self::eligible(new, c)
            || old.id != new.id
            || old.sender != new.sender
            || new.time != old.time
            || old.text == new.text
            || old.edit_time.unwrap_or(old.time) > changed
        {
            return false;
        }
        let (chat, id) = (old.chat, old.id);
        if self
            .for_message(chat, id)
            .next()
            .is_some_and(|v| v.changed > changed || (v.changed == changed && v.body == old.text))
        {
            return false;
        }
        if self.for_message(chat, id).count() >= PER_MESSAGE
            && let Some(i) = self.items.iter().position(|r| r.chat == chat && r.id == id)
            && let Some(first) = Arc::make_mut(&mut self.items).remove(i)
        {
            self.bytes = self.bytes.saturating_sub(first.body.len());
        }
        self.bytes += old.text.len();
        Arc::make_mut(&mut self.items).push_back(Arc::new(Revision {
            chat,
            id,
            sender: old.sender,
            body: old.text.clone(),
            time: old.edit_time.unwrap_or(old.time),
            edited: old.edit_time.is_some(),
            changed,
        }));
        self.trim();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn item(chat: ChatId, id: i32, number: i64) -> Message {
        Message {
            chat,
            id,
            sender: 101,
            time: 1200,
            edit_time: (number > 0).then_some(1200 + number),
            text: format!("Версия {number}"),
            ..Default::default()
        }
    }
    fn room(id: ChatId) -> Chat {
        Chat {
            id,
            ..Default::default()
        }
    }
    #[test]
    fn edit_store_limits_deduplicates_and_serializes_per_profile() {
        let mut log = Revisions::default();
        let c = room(101);
        assert!(!log.record(&item(101, 1, 0), &item(101, 1, 1), &c));
        log.enabled = true;
        for n in 0..25 {
            let old = item(101, 1, n);
            let next = item(101, 1, n + 1);
            assert!(log.record(&old, &next, &c));
            assert!(!log.record(&old, &next, &c));
            assert!(!log.record(&next, &old, &c));
        }
        assert_eq!(log.for_message(101, 1).count(), PER_MESSAGE);
        assert_eq!(log.for_message(101, 1).last().unwrap().body, "Версия 5");
        for id in 2..=300 {
            assert!(log.record(&item(101, id, 0), &item(101, id, 1), &c))
        }
        assert_eq!(log.items.len(), MAX_VERSIONS);
        let mut snapshot: Revisions =
            serde_json::from_slice(&serde_json::to_vec(&log).unwrap()).unwrap();
        snapshot.restore();
        assert_eq!(snapshot.bytes, log.bytes);
        assert!(snapshot.forget(Some(101), &[300]));
        assert!(!snapshot.has(101, 300) && log.has(101, 300));
        assert!(snapshot.forget(None, &[]) && snapshot.is_empty());
        for id in 301..=400 {
            let m = Message {
                text: "A".repeat(14000),
                ..item(101, id, 0)
            };
            assert!(log.record(&m, &item(101, id, 1), &c));
        }
        assert!(log.bytes <= BYTES && log.items.len() <= 75);
    }
    #[test]
    fn restrictions_apply_on_both_sides_of_an_edit_and_deletion_scope_is_preserved() {
        let mut log = Revisions {
            enabled: true,
            ..Default::default()
        };
        let c = room(101);
        let a = item(101, 10, 0);
        let b = item(101, 10, 1);
        for blocked in [
            Message {
                expires: Some(9000),
                ..b.clone()
            },
            Message {
                protected: true,
                ..b.clone()
            },
            Message {
                outgoing: true,
                ..b.clone()
            },
            Message {
                sender: 2,
                ..b.clone()
            },
            Message {
                time: 800,
                ..b.clone()
            },
            Message {
                service: true,
                ..b.clone()
            },
            Message {
                id: 13,
                ..b.clone()
            },
            Message {
                text: a.text.clone(),
                ..b.clone()
            },
        ] {
            assert!(!log.record(&a, &blocked, &c));
        }
        assert!(!log.record(
            &Message {
                protected: true,
                ..a.clone()
            },
            &b,
            &c
        ));
        for chat in [101, -202, -1_000_000_000_202] {
            assert!(log.record(&item(chat, 10, 0), &item(chat, 10, 1), &room(chat)));
        }
        assert!(log.forget_private(&[10]));
        assert_eq!(log.items.len(), 1);
        assert!(log.has(-1_000_000_000_202, 10));
    }
}
