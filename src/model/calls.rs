//! Call events are Telegram service messages. The journal is transient,
//! keyed by message IDs, and never keeps a second persistent history.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum CallEnd {
    #[default]
    Normal,
    Missed,
    Busy,
    Disconnected,
    Conference,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct CallInfo {
    pub video: bool,
    pub outgoing: bool,
    pub seconds: u32,
    pub end: CallEnd,
}
impl CallInfo {
    pub fn missed(self) -> bool {
        self.end == CallEnd::Missed && !self.outgoing
    }
    pub fn direction(self) -> &'static str {
        if self.missed() {
            "Пропущенный"
        } else if self.outgoing {
            "Исходящий"
        } else {
            "Входящий"
        }
    }
    pub fn detail(self) -> Option<&'static str> {
        match self.end {
            CallEnd::Normal => None,
            CallEnd::Missed if self.outgoing => Some("Нет ответа"),
            CallEnd::Missed => None,
            CallEnd::Busy => Some("Занято"),
            CallEnd::Disconnected => Some("Связь прервалась"),
            CallEnd::Conference => Some("Переход в конференцию"),
        }
    }
    pub fn label(self) -> String {
        let mut out = format!(
            "{} {}",
            self.direction(),
            if self.video {
                "видеозвонок"
            } else {
                "звонок"
            }
        );
        if let Some(reason) = self.detail() {
            out.push_str(" · ");
            out.push_str(reason)
        }
        if self.seconds != 0 {
            out.push_str(" · ");
            out.push_str(&self.duration())
        }
        out
    }
    pub fn duration(self) -> String {
        let n = self.seconds;
        if n >= 3600 {
            format!("{}:{:02}:{:02}", n / 3600, n / 60 % 60, n % 60)
        } else {
            format!("{}:{:02}", n / 60, n % 60)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallEntry {
    pub chat: ChatId,
    pub id: MsgId,
    pub time: i64,
    pub expires: Option<i64>,
    pub call: CallInfo,
}
impl CallEntry {
    pub fn live(self, now: i64) -> bool {
        self.id > 0 && self.chat > 0 && self.time > 0 && self.expires.is_none_or(|at| at > now)
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CallQuery {
    pub peer: Option<ChatId>,
    pub missed: bool,
    pub before: MsgId,
}
impl CallQuery {
    pub fn accepts(self, entry: CallEntry, now: i64) -> bool {
        entry.live(now)
            && self.peer.is_none_or(|id| id == entry.chat)
            && (self.before == 0 || entry.id < self.before)
            && (!self.missed || entry.call.missed())
    }
}
#[derive(Default, Debug)]
pub struct CallPage {
    pub peers: HashMap<ChatId, Chat>,
    pub records: Vec<CallEntry>,
    pub next: MsgId,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn answered_calls_and_unanswered_outgoing_calls_are_not_missed_incoming_calls() {
        let mut call = CallInfo {
            video: true,
            outgoing: true,
            end: CallEnd::Missed,
            ..Default::default()
        };
        assert_eq!(call.label(), "Исходящий видеозвонок · Нет ответа");
        assert!(!call.missed());
        call.outgoing = false;
        assert!(call.missed());
        call.end = CallEnd::Normal;
        call.seconds = 3662;
        assert_eq!(call.label(), "Входящий видеозвонок · 1:01:02");
        call.seconds = 9;
        assert_eq!(call.duration(), "0:09");
    }
}
