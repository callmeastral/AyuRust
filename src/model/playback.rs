//! Per-profile resume points. No media data, URLs, titles, captions or access
//! hashes. The surrounding Local snapshot is encrypted by the profile writer.
use super::*;

const CAP: usize = 128;
const EXPIRES: u32 = 30;
const START: u32 = 5_000;
const FINISH: u32 = 10_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Content {
    pub chat: ChatId,
    pub id: MsgId,
    pub document: i64,
    pub length: u32,
}
impl Content {
    pub fn from_message(m: &Message) -> Option<Self> {
        let seconds = m.media.seconds?;
        let minimum = match m.media.kind {
            MediaKind::Music => 600,
            MediaKind::Voice | MediaKind::Video => 60,
            _ => return None,
        };
        if seconds < minimum
            || m.id <= 0
            || m.chat == 0
            || m.media.object_id == 0
            || m.media.spoiler
            || !m.can_export()
        {
            return None;
        }
        Some(Self {
            chat: m.chat,
            id: m.id,
            document: m.media.object_id,
            length: seconds.checked_mul(1000)?,
        })
    }
    fn same_message(self, other: Self) -> bool {
        self.chat == other.chat && self.id == other.id
    }
    fn valid(self) -> bool {
        self.chat != 0 && self.id > 0 && self.document != 0 && self.length >= 60_000
    }
    fn inside(self, position: u32) -> bool {
        position >= START && position < self.length.saturating_sub(FINISH)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Mark {
    content: Content,
    position: u32,
    day: u32,
}
impl Mark {
    fn current(&self, today: u32) -> bool {
        self.day <= today
            && today - self.day < EXPIRES
            && self.content.valid()
            && self.content.inside(self.position)
    }
}

#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Playback {
    pub enabled: bool,
    marks: Vec<Mark>,
}
impl Playback {
    pub fn today() -> u32 {
        (chrono::Utc::now().timestamp().max(0) / 86400) as u32
    }
    pub fn count(&self) -> usize {
        self.marks.len()
    }
    pub fn clear(&mut self) {
        self.marks.clear();
    }
    pub fn clean(&mut self, today: u32) -> bool {
        let count = self.marks.len();
        if !self.enabled {
            self.clear();
        } else {
            let mut seen = HashSet::new();
            self.marks.retain(|mark| {
                seen.len() < CAP
                    && mark.current(today)
                    && seen.insert((mark.content.chat, mark.content.id))
            });
        }
        count != self.marks.len()
    }
    pub fn remove(&mut self, chat: ChatId, ids: Option<&[MsgId]>) -> bool {
        let count = self.count();
        self.marks
            .retain(|m| m.content.chat != chat || ids.is_some_and(|v| !v.contains(&m.content.id)));
        self.count() != count
    }
    pub fn remove_private(&mut self, ids: &[MsgId]) -> bool {
        let count = self.count();
        self.marks
            .retain(|v| v.content.chat <= -1_000_000_000_000 || !ids.contains(&v.content.id));
        self.count() != count
    }
    pub fn edit(&mut self, msg: &Message) -> bool {
        let key = Content::from_message(msg);
        let count = self.count();
        self.marks.retain(|m| {
            m.content.chat != msg.chat || m.content.id != msg.id || Some(m.content) == key
        });
        self.count() != count
    }
    pub fn start(&self, key: Content, today: u32) -> Option<u32> {
        if !self.enabled {
            return None;
        }
        self.marks
            .iter()
            .find(|v| v.content == key && v.current(today))
            .map(|v| v.position)
    }
    pub fn record(&mut self, key: Content, position: u32, today: u32) -> bool {
        if !self.enabled || !key.valid() {
            return false;
        }
        if !key.inside(position) {
            return self.remove(key.chat, Some(&[key.id]));
        }
        let new = Mark {
            content: key,
            position,
            day: today,
        };
        if self.marks.first() == Some(&new) {
            return false;
        }
        self.marks
            .retain(|v| !v.content.same_message(key) && v.current(today));
        self.marks.truncate(CAP - 1);
        self.marks.insert(0, new);
        true
    }
}

#[cfg(test)]
mod tests;
