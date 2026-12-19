//! Group and channel voice chats. These commands never join or open a device.
use super::*;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoomInfo {
    pub id: i64,
    pub version: i32,
    pub title: String,
    pub scheduled: Option<i32>,
    pub subscribed: bool,
    pub count: usize,
    pub listeners_hidden: bool,
    pub recording: bool,
    pub rtmp: bool,
    pub messages: bool,
    pub messages_free: bool,
    pub change_messages: bool,
    pub cameras: usize,
    pub can_start_video: bool,
    pub join_muted: bool,
}
impl RoomInfo {
    pub(crate) fn access(&self) -> crate::voip::room::comments::Access {
        crate::voip::room::comments::Access {
            version: self.version,
            enabled: self.messages,
            free: self.messages_free,
        }
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoomMember {
    pub peer: ChatId,
    pub source: i32,
    pub muted: bool,
    pub can_unmute: bool,
    pub mine: bool,
    pub hand: bool,
    pub video: bool,
    pub presenting: bool,
    pub camera: Option<crate::voip::room::Track>,
    pub screen: Option<crate::voip::room::Track>,
    pub muted_here: bool,
    pub volume: u16,
}
#[derive(Clone, Debug)]
pub struct Guest {
    pub person: Chat,
    pub state: RoomMember,
}

#[derive(Clone, Debug, Default)]
pub struct RoomPage {
    pub chat: ChatId,
    pub broadcast: bool,
    pub manage: bool,
    pub public: bool,
    pub info: Option<RoomInfo>,
    pub guests: Vec<Guest>,
    pub next: String,
}
impl RoomPage {
    pub fn id(&self) -> Option<i64> {
        self.info.as_ref().map(|v| v.id)
    }
    pub fn merge(&mut self, old: &str, mut page: Self) -> bool {
        if self.chat != page.chat
            || self.id().is_none()
            || self.id() != page.id()
            || old.is_empty()
            || old != self.next
            || self.info.as_ref().map(|v| v.version) != page.info.as_ref().map(|v| v.version)
        {
            return false;
        }
        let mut seen = self
            .guests
            .iter()
            .map(|v| v.state.peer)
            .collect::<std::collections::HashSet<_>>();
        let n = self.guests.len();
        self.guests.extend(
            page.guests
                .drain(..)
                .filter(|g| seen.insert(g.state.peer))
                .take(4096usize.saturating_sub(n)),
        );
        self.next = if self.guests.len() == n || self.guests.len() >= 4096 || page.next == old {
            String::new()
        } else {
            page.next
        };
        true
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RoomAction {
    Inspect,
    Identities,
    More { offset: String, version: i32 },
    Create { title: String, at: Option<i32> },
    Subscribe { at: i32, enabled: bool },
    Start { at: i32 },
    Rename { from: String, to: String },
    Comments { enabled: bool },
    End { scheduled: Option<i32> },
    Invite,
}
#[derive(Clone, Debug)]
pub struct RoomCmd {
    pub chat: ChatId,
    pub id: Option<i64>,
    pub action: RoomAction,
}

pub fn valid_room_title(title: &str) -> bool {
    title.trim() == title
        && title.encode_utf16().count() <= 64
        && !title.chars().any(char::is_control)
}
pub fn valid_room_time(at: i32, now: i64) -> bool {
    let seconds = i64::from(at).saturating_sub(now);
    (10..=8 * 24 * 3600).contains(&seconds)
}
impl RoomCmd {
    pub fn read(&self) -> bool {
        matches!(
            self.action,
            RoomAction::Inspect
                | RoomAction::Identities
                | RoomAction::More { .. }
                | RoomAction::Invite
        )
    }
    pub fn valid(&self, p: &RoomPage, now: i64) -> bool {
        if self.chat != p.chat || self.chat >= 0 {
            return false;
        }
        use RoomAction::*;
        if matches!(self.action, Inspect) {
            return true;
        }
        if self.id != p.id() {
            return false;
        }
        if let Create { title, at } = &self.action {
            return p.manage
                && p.info.is_none()
                && valid_room_title(title)
                && at.is_none_or(|t| valid_room_time(t, now));
        }
        let Some(info) = &p.info else {
            return false;
        };
        if info.id == 0 {
            return false;
        }
        match &self.action {
            Inspect | Create { .. } => false,
            More { offset, version } => {
                !offset.is_empty()
                    && offset == &p.next
                    && offset.len() <= 1024
                    && info.version == *version
            }
            Subscribe { at, enabled } => Some(*at) == info.scheduled && *enabled != info.subscribed,
            Start { at } => p.manage && Some(*at) == info.scheduled,
            Rename { from, to } => {
                p.manage && from == &info.title && from != to && valid_room_title(to)
            }
            End { scheduled } => p.manage && scheduled == &info.scheduled,
            Comments { enabled } => {
                info.change_messages && info.scheduled.is_none() && *enabled != info.messages
            }
            Invite => p.public,
            Identities => info.scheduled.is_none(),
        }
    }
}
#[derive(Clone, Debug)]
pub enum RoomChange {
    End,
    Info(RoomInfo),
    Refresh,
    Guests {
        version: i32,
        versioned: bool,
        changes: Vec<(RoomMember, bool, bool)>,
    },
}
#[derive(Clone, Debug)]
pub struct RoomPulse {
    pub chat: Option<ChatId>,
    pub id: i64,
    pub change: RoomChange,
}

#[cfg(test)]
mod tests {
    use super::*;
    use RoomAction::*;
    #[test]
    fn a_stale_admin_window_cannot_replace_cancel_or_rename_a_different_call() {
        let mut p = RoomPage {
            chat: -21,
            manage: true,
            ..Default::default()
        };
        let cmd = |id, action| RoomCmd {
            chat: -21,
            id,
            action,
        };
        let create = cmd(
            None,
            Create {
                title: "Утром".into(),
                at: Some(500),
            },
        );
        assert!(create.valid(&p, 100));
        p.info = Some(RoomInfo {
            id: 42,
            version: 7,
            title: "Утром".into(),
            scheduled: Some(500),
            ..Default::default()
        });
        assert!(!create.valid(&p, 100));
        let start = cmd(Some(42), Start { at: 500 });
        let sub = cmd(
            Some(42),
            Subscribe {
                at: 500,
                enabled: true,
            },
        );
        let end = cmd(
            Some(42),
            End {
                scheduled: Some(500),
            },
        );
        let rename = cmd(
            Some(42),
            Rename {
                from: "Утром".into(),
                to: "Вечером".into(),
            },
        );
        assert!(
            [&start, &end, &sub, &rename]
                .iter()
                .all(|v| v.valid(&p, 100))
        );
        p.manage = false;
        assert!(sub.valid(&p, 100));
        assert!([&start, &end, &rename].iter().all(|v| !v.valid(&p, 100)));
        assert!(!cmd(Some(42), Invite).valid(&p, 100));
        p.manage = true;
        let v = p.info.as_mut().unwrap();
        v.scheduled = None;
        v.title = "Поменялось".into();
        assert!(
            [&start, &end, &sub, &rename]
                .iter()
                .all(|v| !v.valid(&p, 100))
        );
        let stop = cmd(Some(42), End { scheduled: None });
        assert!(stop.valid(&p, 100));
        p.info.as_mut().unwrap().id = 43;
        assert!(!stop.valid(&p, 100));
    }
    #[test]
    fn schedule_and_text_bounds_are_enforced_even_after_the_review() {
        for (diff, ok) in [(9, false), (10, true), (691200, true), (691201, false)] {
            assert_eq!(valid_room_time(350 + diff, 350), ok);
        }
        assert!(valid_room_title(""));
        assert!(valid_room_title(&"🎤".repeat(32)));
        assert!(!valid_room_title(&"🎤".repeat(33)));
        assert!(!valid_room_title("a\nb"));
    }
    #[test]
    fn participant_pages_require_a_consistent_cursor_version_and_call() {
        let guest = |peer| Guest {
            state: RoomMember {
                peer,
                ..Default::default()
            },
            person: Chat {
                id: peer,
                ..Default::default()
            },
        };
        let mut p = RoomPage {
            chat: -25,
            guests: vec![guest(5)],
            next: "next".into(),
            info: Some(RoomInfo {
                id: 23,
                version: 3,
                ..Default::default()
            }),
            ..Default::default()
        };
        let mut q = p.clone();
        q.guests.push(guest(6));
        q.info.as_mut().unwrap().version = 4;
        assert!(!p.merge("next", q.clone()));
        q.info.as_mut().unwrap().version = 3;
        assert!(!p.merge("old", q.clone()));
        assert!(p.merge("next", q));
        assert_eq!(p.guests.len(), 2);
        assert!(p.next.is_empty());
    }
}
