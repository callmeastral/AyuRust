//! Explicit message translation. Bind each RPC to one version of the
//! source. Closing the reader retires the ticket before any late response.
use super::*;
use crate::telegram::Translation;
use std::hash::{Hash, Hasher};

mod detect;
mod languages;
mod live;
pub(super) use live::Automatic;
mod panel;
mod sample;
use languages::{Language, find};
pub(super) use sample::benchmark_pair;

#[derive(Default)]
pub(super) struct Reader {
    key: Option<(ChatId, MsgId, u64)>,
    pub(super) pending: Option<Ticket>,
    language: Option<Language>,
    entities: Vec<Entity>,
    error: String,
    choosing: bool,
    focus: bool,
    query: String,
    cursor: usize,
    hidden: bool,
    copied: Option<Instant>,
}

pub(super) fn eligible(m: &Message) -> bool {
    m.id > 0
        && m.can_export()
        && !m.service
        && !m.text.trim().is_empty()
        && m.meta.schedule.is_none()
        && !m.failed
}

pub(super) fn inline_allowed(m: &Message) -> bool {
    eligible(m) && m.meta.album.is_none() && !m.media.spoiler && !spoiler(m)
}
pub(super) fn stamp(m: &Message) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    m.text.hash(&mut h);
    m.entities.hash(&mut h);
    m.edit_time.hash(&mut h);
    h.finish()
}
fn spoiler(m: &Message) -> bool {
    m.entities
        .iter()
        .any(|v| matches!(v.kind, EntityType::Spoiler))
}

impl Desk {
    fn source(&self, chat: ChatId, id: MsgId, prefs: &Prefs) -> Option<&Message> {
        if self.obscured || self.checking_out || prefs.streamer || self.active != Some(chat) {
            return None;
        }
        let c = self.chats.get(&chat)?;
        if c.protected {
            return None;
        }
        let m = self.histories.get(&chat)?.get(id)?;
        (eligible(m) && self.local.accepts(m, c.kind, prefs)).then_some(m)
    }
    pub(super) fn stop_translation(&mut self) {
        if let Some(t) = self.tools.reader.pending.take() {
            self.cancel_read(t)
        }
        self.tools.reader = Reader::default();
        self.tools.translation.clear();
    }
    pub(super) fn open_translation(&mut self, chat: ChatId, id: MsgId, prefs: &Prefs) {
        self.stop_translation();
        let Some(m) = self.source(chat, id, prefs) else {
            return;
        };
        let key = (chat, id, stamp(m));
        let hidden = spoiler(m);
        let language = find(&self.local.translation_language);
        self.sheet = Sheet::Translation(chat, id);
        self.tools.reader = Reader {
            key: Some(key),
            language: Some(language),
            hidden,
            ..Default::default()
        };
        if !hidden {
            self.request_translation(language, prefs)
        }
    }
    pub(super) fn translation_tick(&mut self, prefs: &Prefs) {
        let Some((chat, id, h)) = self.tools.reader.key else {
            return;
        };
        if !matches!(self.sheet,Sheet::Translation(c,n) if c==chat&&n==id) {
            self.stop_translation();
            return;
        }
        let Some(m) = self.source(chat, id, prefs) else {
            self.stop_translation();
            self.sheet = Sheet::None;
            return;
        };
        if stamp(m) != h {
            let key = (chat, id, stamp(m));
            let hidden = spoiler(m);
            self.stop_translation();
            self.tools.reader = Reader {
                key: Some(key),
                hidden,
                language: Some(find(&self.local.translation_language)),
                error: "Текст изменился. Запросите перевод заново.".into(),
                ..Default::default()
            };
        }
    }
    fn request_translation(&mut self, target: Language, prefs: &Prefs) {
        self.translation_tick(prefs);
        let Some((chat, id, _)) = self.tools.reader.key else {
            return;
        };
        if self.tools.reader.hidden {
            return;
        }
        if let Some(t) = self.tools.reader.pending.take() {
            self.cancel_read(t)
        }
        let ticket = self.request(Request::Translate {
            automatic: false,
            chat,
            ids: vec![id],
            lang: target.0.into(),
        });
        let r = &mut self.tools.reader;
        r.pending = Some(ticket);
        r.error.clear();
        r.entities.clear();
        r.language = Some(target);
        r.copied = None;
        r.choosing = false;
        self.tools.translation.clear();
        if self.local.translation_language != target.0 {
            self.local.translation_language = target.0.into();
            self.changed()
        }
    }
    pub(super) fn translation_result(
        &mut self,
        ticket: Ticket,
        reply: Result<Reply, String>,
        prefs: &Prefs,
    ) {
        self.translation_tick(prefs);
        let t = &mut self.tools;
        if t.reader.pending != Some(ticket) {
            return;
        }
        t.reader.pending = None;
        match reply {
            Ok(Reply::Translated(mut out)) if out.len() == 1 && !out[0].text.trim().is_empty() => {
                let item = out.remove(0);
                t.translation = item.text;
                t.reader.entities = item.entities;
            }
            Ok(_) => t.reader.error = "Нет перевода для этого сообщения".into(),
            Err(e) => t.reader.error = e,
        }
    }
    fn show_in_chat(&mut self, prefs: &Prefs) {
        self.translation_tick(prefs);
        let Some((chat, id, _)) = self.tools.reader.key else {
            return;
        };
        let Some(lang) = self.tools.reader.language else {
            return;
        };
        if self.tools.translation.is_empty() {
            return;
        }
        if let Some(m) = self.histories.get(&chat).and_then(|h| h.get(id)) {
            let result = Translation {
                text: std::mem::take(&mut self.tools.translation),
                entities: std::mem::take(&mut self.tools.reader.entities),
            };
            self.viewport.put_translation(m, lang.0, result);
        }
        self.stop_translation();
        self.sheet = Sheet::None;
    }
    pub(super) fn translation_back(&mut self) -> bool {
        std::mem::take(&mut self.tools.reader.choosing)
    }
}

#[cfg(test)]
mod tests;
