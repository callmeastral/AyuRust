//! Sidebar snippets can arrive without history, or before a filter changes.
//! Check them again at paint time, including when a delayed page arrives.
use super::*;

pub(super) struct Filter<'a> {
    pub local: &'a Local,
    pub prefs: &'a Prefs,
    pub history: Option<&'a History>,
    pub now: i64,
}
impl Filter<'_> {
    pub fn allows(
        &self,
        room: (ChatId, Kind),
        id: MsgId,
        source: PreviewSource,
        body: &str,
        expires: Option<i64>,
    ) -> bool {
        let (chat, kind) = room;
        let local = self.local;
        let prefs = self.prefs;
        if prefs.streamer
            || !prefs.show_previews
            || expires.is_some_and(|t| t <= self.now)
            || local.hidden.contains(&(chat, id))
            || local.ignored.contains(&source.sender)
            || self.history.is_some_and(|h| h.deleted.contains(&id))
        {
            return false;
        }
        let filter = !source.outgoing && local.filter_words(kind, prefs);
        if filter && !local.allowed_words(body) {
            return false;
        }
        if let Some(m) = self.history.and_then(|h| h.get(id)) {
            // The message may have changed independently of a cached summary.
            m.chat == chat
                && m.expires.is_none_or(|until| until > self.now)
                && local.accepts(m, kind, prefs)
                && (!m.media.spoiler && !m.entities.iter().any(|e| e.kind == EntityType::Spoiler)
                    || body == m.preview()
                    || body == m.body_preview())
        } else {
            // Filtering the prefix alone cannot decide whether the full text
            // contains a blocked word. Avoid loading a chat to find out.
            !filter || !source.shortened
        }
    }
}
