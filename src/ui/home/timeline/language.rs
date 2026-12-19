//! Translations belong to the current viewport only. They never replace
//! message bodies in History, search, replies, drafts, or forwarding.
use super::super::translation::{inline_allowed, stamp};
use super::*;
use crate::telegram::Translation;
const LIMIT: usize = 192;

pub(super) struct Layer {
    fingerprint: u64,
    order: u64,
    automatic: bool,
    pub(super) target: &'static str,
    pub(super) original: bool,
    pub(super) body: Box<Message>,
}
impl Viewport {
    fn refresh_layer(&mut self, id: MsgId) {
        if self.drag.is_some_and(|(n, _, _)| n == id) {
            self.selection = None;
            self.drag = None;
        }
        self.cache.remove(&id);
        self.measured.remove(&id);
    }
    pub(in crate::ui::home) fn put_translation(
        &mut self,
        m: &Message,
        target: &'static str,
        result: Translation,
    ) {
        self.store_translation(m, target, result, false)
    }
    pub(in crate::ui::home) fn store_translation(
        &mut self,
        m: &Message,
        target: &'static str,
        mut result: Translation,
        automatic: bool,
    ) {
        if automatic && self.words.get(&m.id).is_some_and(|layer| !layer.automatic) {
            return;
        }
        if !inline_allowed(m)
            || result.text.trim().is_empty()
            || result
                .entities
                .iter()
                .any(|e| matches!(e.kind, EntityType::Spoiler))
        {
            return;
        }
        if self.words.len() >= LIMIT
            && !self.words.contains_key(&m.id)
            && let Some((&old, _)) = self.words.iter().min_by_key(|(_, v)| v.order)
        {
            self.words.remove(&old);
            self.refresh_layer(old);
        }
        result.entities.retain(|e| {
            !matches!(
                e.kind,
                EntityType::Link(_)
                    | EntityType::AutoLink(_)
                    | EntityType::Mention(_)
                    | EntityType::CustomEmoji(_)
            )
        });
        let body = Message {
            outgoing: m.outgoing,
            text: result.text,
            entities: result.entities.into(),
            ..Default::default()
        };
        self.word_counter = self.word_counter.wrapping_add(1);
        self.words.insert(
            m.id,
            Layer {
                fingerprint: stamp(m),
                order: self.word_counter,
                automatic,
                target,
                original: false,
                body: Box::new(body),
            },
        );
        self.refresh_layer(m.id);
    }
    pub(in crate::ui::home) fn clear_automatic(&mut self) {
        let entries: Vec<_> = self
            .words
            .iter()
            .filter_map(|(&id, v)| v.automatic.then_some(id))
            .collect();
        for id in entries {
            self.words.remove(&id);
            self.refresh_layer(id)
        }
    }
    pub(in crate::ui::home) fn translation_shown(&self, id: MsgId) -> bool {
        self.words.contains_key(&id)
    }
    pub(in crate::ui::home) fn translation_span(&self, height: f64) -> (MsgId, MsgId) {
        let range = self.rows.visible(self.scroll.offset(), height, 1);
        (
            self.ids.get(range.start).copied().unwrap_or_default(),
            self.ids
                .get(range.end.saturating_sub(1))
                .copied()
                .unwrap_or_default(),
        )
    }
    pub(in crate::ui::home) fn translation_ids(
        &self,
        height: f64,
    ) -> impl Iterator<Item = MsgId> + '_ {
        self.rows
            .visible(self.scroll.offset(), height, 1)
            .filter(|&i| !self.local_row(i))
            .filter_map(|i| self.ids.get(i).copied())
    }
    pub(in crate::ui::home) fn clear_translations(&mut self) {
        if self.words.is_empty() {
            return;
        }
        for (id, _) in std::mem::take(&mut self.words) {
            self.refresh_layer(id);
        }
    }
    pub(super) fn check_layers(&mut self, h: &History, chat: &Chat, local: &Local, prefs: &Prefs) {
        if self.words.is_empty() {
            return;
        }
        if chat.protected || prefs.streamer {
            self.clear_translations();
            return;
        }
        let same_filter = self.index_key.is_some_and(|k| {
            k == (
                chat.id,
                chat.kind,
                prefs.filters_enabled,
                prefs.filter_private,
            )
        });
        if same_filter && self.revision == h.revision {
            return;
        }
        let valid = |m: &Message, layer: &Layer| {
            m.chat == chat.id
                && inline_allowed(m)
                && local.accepts(m, chat.kind, prefs)
                && stamp(m) == layer.fingerprint
        };
        // The prefix before the earliest structural change remains sorted.
        // Edits in it are listed individually by History. Appending a new row
        // doesn't warrant looking up and hashing every translated message.
        let mut expired = Vec::new();
        let (_, tail) = h.changes_since(self.revision);
        if same_filter
            && tail > 0
            && tail <= h.len()
            && h[tail - 1].id > 0
            && self.words.keys().all(|&id| id <= h[tail - 1].id)
        {
            for i in h.edits_since(self.revision).filter(|&i| i < tail) {
                let m = &h[i];
                if self.words.get(&m.id).is_some_and(|layer| !valid(m, layer)) {
                    expired.push(m.id)
                }
            }
        } else {
            expired.extend(self.words.iter().filter_map(|(&id, layer)| {
                h.get(id).is_none_or(|m| !valid(m, layer)).then_some(id)
            }));
        }
        for id in expired {
            self.words.remove(&id);
            self.refresh_layer(id);
        }
    }
    pub(in crate::ui::home) fn flip_translation(&mut self, id: MsgId) {
        if let Some(layer) = self.words.get_mut(&id) {
            layer.original = !layer.original;
            self.refresh_layer(id);
        }
    }
}

#[cfg(test)]
impl Viewport {
    pub(in crate::ui::home) fn translated_row(&self) -> Option<(MsgId, bool, String)> {
        let (&id, v) = self.words.iter().next()?;
        Some((
            id,
            v.original,
            self.cache.get(&id)?.text.as_ref()?.text().to_owned(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn changing_a_message_or_removing_it_retires_the_overlay() {
        let mut d = Desk::demo(&Options::default());
        let p = Prefs::default();
        d.translation_scene("translation-inline", &p);
        let chat = d.active.unwrap();
        let v = &mut d.viewport;
        assert_eq!(v.words.len(), 1);
        let id = *v.words.keys().next().unwrap();
        let mut m = d.histories[&chat].get(id).unwrap().clone();
        assert!(m.text.contains("coffee"));
        assert!(v.words[&id].body.text.contains("кофейни"));
        v.drag = Some((id, 1, 6));
        v.selection = Some("text".to_owned());
        v.flip_translation(id);
        assert!(v.words[&id].original && v.drag.is_none() && v.selection.is_none());
        m.text.push('!');
        d.histories.get_mut(&chat).unwrap().upsert(m.clone());
        v.check_layers(&d.histories[&chat], &d.chats[&chat], &d.local, &p);
        assert!(v.words.is_empty());
        let sample = || Translation {
            text: "Проверка".into(),
            ..Default::default()
        };
        v.put_translation(&m, "ru", sample());
        assert_eq!(v.words.len(), 1);
        v.removed(&[id]);
        assert!(v.words.is_empty());
        v.put_translation(&m, "ru", sample());
        v.check_layers(
            &d.histories[&chat],
            &d.chats[&chat],
            &d.local,
            &Prefs {
                streamer: true,
                ..p
            },
        );
        assert!(v.words.is_empty());
    }

    #[test]
    fn validation_follows_sparse_edits_pages_filters_and_deletions() {
        let c = Chat {
            id: 19,
            ..Default::default()
        };
        let mut h = History::default();
        let mut local = Local::default();
        let p = Prefs::default();
        let msg = |id| Message {
            id,
            chat: c.id,
            text: format!("Original {id}"),
            ..Default::default()
        };
        for id in 11..=100 {
            h.upsert(msg(id));
        }
        let mut v = Viewport::default();
        v.sync(&h, &c, &local, &p, 425., 551.);
        for id in 11..=100 {
            v.put_translation(
                h.get(id).unwrap(),
                "es",
                Translation {
                    text: format!("Texto {id}"),
                    ..Default::default()
                },
            );
        }
        h.update(24, |m| m.text.push('!'));
        h.update(28, |m| m.views = Some(91));
        h.update(32, |m| m.protected = true);
        h.page((1..=10).map(msg).collect(), true, 0);
        h.upsert(msg(101));
        v.sync(&h, &c, &local, &p, 425., 551.);
        assert_eq!(v.words.len(), 88);
        assert!(
            !v.words.contains_key(&24) && !v.words.contains_key(&32) && v.words.contains_key(&28)
        );
        h.remove(&[42, 67]);
        h.update(99, |m| m.text.push('?'));
        v.sync(&h, &c, &local, &p, 425., 551.);
        assert_eq!(v.words.len(), 85);
        local.hidden.insert((19, 28));
        v.invalidate();
        v.sync(&h, &c, &local, &p, 425., 551.);
        assert_eq!(v.words.len(), 84);
        h.update(11, |m| m.text.push('0'));
        for id in 102..1200 {
            h.upsert(msg(id));
        }
        v.sync(&h, &c, &local, &p, 425., 551.);
        assert!(!v.words.contains_key(&11));
    }
    #[test]
    fn translations_have_an_eviction_limit_and_no_active_links() {
        let mut v = Viewport::default();
        let mut msg = Message {
            text: "yes".into(),
            ..Default::default()
        };
        let answer = || Translation {
            text: "да".into(),
            entities: vec![Entity {
                start: 0,
                end: 4,
                kind: EntityType::Link("https://example.org".into()),
            }],
        };
        for id in 1..=LIMIT as i32 + 1 {
            msg.id = id;
            v.put_translation(&msg, "ru", answer());
        }
        assert_eq!(v.words.len(), LIMIT);
        assert!(!v.words.contains_key(&1));
        assert!(v.words[&2].body.entities.is_empty());
        msg.id += 1;
        let mut hidden = answer();
        hidden.entities[0].kind = EntityType::Spoiler;
        v.put_translation(&msg, "ru", hidden);
        assert!(!v.words.contains_key(&msg.id));
    }
}
