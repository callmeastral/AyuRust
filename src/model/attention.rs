//! Unread content is independent of the ordinary read-history cursor.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum AlertKind {
    Mention,
    Reaction,
    Vote,
}
impl AlertKind {
    pub const ALL: [Self; 3] = [Self::Mention, Self::Reaction, Self::Vote];

    pub fn label(self) -> &'static str {
        match self {
            Self::Mention => "Упоминания",
            Self::Reaction => "Реакции",
            Self::Vote => "Голоса в опросах",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Attention {
    pub mention: bool,
    pub reaction: bool,
    pub vote: bool,
    /// Incoming voice messages and video notes stay unread until playback.
    pub playback: bool,
}
impl Attention {
    pub fn has(self, kind: AlertKind) -> bool {
        match kind {
            AlertKind::Mention => self.mention,
            AlertKind::Reaction => self.reaction,
            AlertKind::Vote => self.vote,
        }
    }
    pub fn seen(&mut self, kind: AlertKind) {
        match kind {
            AlertKind::Mention => self.mention = false,
            AlertKind::Reaction => self.reaction = false,
            AlertKind::Vote => self.vote = false,
        }
    }
    pub fn visible(self) -> bool {
        !self.playback && (self.mention || self.reaction || self.vote)
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct AlertCounts([u32; 3]);
impl AlertCounts {
    pub fn new(mentions: i32, reactions: i32, votes: i32) -> Self {
        Self([mentions, reactions, votes].map(|v| v.max(0) as u32))
    }
    pub fn get(self, kind: AlertKind) -> u32 {
        self.0[kind as usize]
    }
    pub fn set(&mut self, kind: AlertKind, n: u32) {
        self.0[kind as usize] = n;
    }
    pub fn any(self) -> bool {
        self.0 != [0; 3]
    }
    pub fn transition(&mut self, old: Attention, new: Attention) {
        for kind in AlertKind::ALL {
            let at = &mut self.0[kind as usize];
            match (old.has(kind), new.has(kind)) {
                (true, false) => *at = at.saturating_sub(1),
                (false, true) => *at = at.saturating_add(1),
                _ => {}
            }
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub struct AlertTarget {
    pub chat: ChatId,
    pub top: Option<MsgId>,
    pub kind: AlertKind,
}
