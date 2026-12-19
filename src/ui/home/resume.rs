//! Snapshot positions on the UI thread. Only the existing private writer
//! persists changes. No decoder, renderer or audio callback writes to disk.
use super::*;
use crate::model::playback::{Content, Playback};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Sample {
    pub source: (ChatId, MsgId),
    pub document: i64,
    pub position: u32,
    pub duration: u32,
    pub paused: bool,
}

impl Desk {
    fn key_for(&self, m: &Message) -> Option<Content> {
        if !self.local.playback.enabled
            || self.obscured
            || self.checking_out
            || self.accounts.parked
            || self.storage_error
            || self.chats.get(&m.chat).is_none_or(|c| c.protected)
            || self.local.hidden.contains(&(m.chat, m.id))
            || self.local.ignored.contains(&m.sender)
        {
            return None;
        }
        Content::from_message(m)
    }
    pub(super) fn resume_at(&self, m: &Message) -> u32 {
        self.key_for(m)
            .and_then(|key| self.local.playback.start(key, Playback::today()))
            .unwrap_or(0)
    }
    pub(super) fn checkpoint(&mut self, force: bool) {
        if !self.local.playback.enabled || self.obscured || self.checking_out || self.storage_error
        {
            return;
        }
        let sample = self
            .movie
            .as_ref()
            .and_then(movies::Movie::sample)
            .or_else(|| self.cinema.as_ref().and_then(movies::Cinema::sample))
            .or_else(|| self.audio.sample());
        let Some(sample) = sample else {
            self.last_progress = None;
            return;
        };
        self.remember(sample, force);
    }
    fn remember(&mut self, sample: Sample, force: bool) {
        let (chat, id) = sample.source;
        if let Some(prev) = self.last_progress
            && prev.source == sample.source
            && prev.document == sample.document
            && prev.duration == sample.duration
            && prev.paused == sample.paused
        {
            let jump = prev.position.abs_diff(sample.position);
            if jump == 0
                || (!force
                    && jump < 5000
                    && !sample.paused
                    && prev.finished() == sample.finished()
                    && (sample.position >= 5000) == (prev.position >= 5000))
            {
                return;
            }
        }
        self.last_progress = Some(sample);
        let record = self.histories.get(&chat);
        if record.is_some_and(|h| h.deleted.contains(&id)) {
            return;
        }
        let Some(key) = record
            .and_then(|h| h.get(id))
            .or_else(|| self.audio.playing_track(chat, id))
            .and_then(|m| self.key_for(m))
            .filter(|key| key.document == sample.document)
        else {
            return;
        };
        let at = if sample.finished() {
            0
        } else {
            sample.position
        };
        if self.local.playback.record(key, at, Playback::today()) {
            self.changed();
        }
    }
    pub(super) fn forget_positions(&mut self, chat: ChatId, ids: Option<&[MsgId]>) {
        if self.local.playback.remove(chat, ids) {
            self.changed();
        }
    }
    pub(super) fn clean_positions(&mut self) {
        if self.local.playback.clean(Playback::today()) {
            self.changed();
        }
    }
    pub(super) fn seed_resume(&mut self, chat: ChatId, id: MsgId, position: u32) {
        if self.offline()
            && let Some(key) = self
                .histories
                .get(&chat)
                .and_then(|h| h.get(id))
                .and_then(Content::from_message)
        {
            self.local.playback.record(key, position, Playback::today());
        }
    }
    pub(super) fn playback_enabled(&mut self, enabled: bool) {
        self.local.playback.enabled = enabled;
        self.last_progress = None;
        if !enabled {
            self.local.playback.clear();
        }
        self.changed();
    }
}
impl Sample {
    fn finished(self) -> bool {
        self.duration > 0 && self.position >= self.duration.saturating_sub(10_000)
    }
}

#[cfg(test)]
mod tests;
