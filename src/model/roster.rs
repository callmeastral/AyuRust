use super::*;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Staff {
    /// Telegram represents supergroups and broadcast channels as channels.
    pub modern: bool,
    pub admin: bool,
    pub owner: bool,
    pub ban: bool,
    pub promote: bool,
    pub topics: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Hash)]
pub enum MemberGroup {
    #[default]
    All,
    Admins,
    Bots,
    Restricted,
    Removed,
}
impl MemberGroup {
    pub fn title(self) -> &'static str {
        match self {
            Self::All => "Все участники",
            Self::Admins => "Администраторы",
            Self::Bots => "Боты",
            Self::Restricted => "Ограниченные",
            Self::Removed => "Исключённые",
        }
    }
    pub fn allowed(self, chat: &Chat) -> bool {
        if chat.left
            || !(chat.kind == Kind::Group || chat.kind == Kind::Channel && chat.staff.admin)
        {
            return false;
        }
        match self {
            Self::Restricted => chat.kind == Kind::Group && chat.staff.modern && chat.staff.admin,
            Self::Removed => chat.staff.modern && chat.staff.admin,
            _ => true,
        }
    }
    pub fn accepts(self, m: &Member) -> bool {
        match self {
            Self::All => m.role != Rank::Removed,
            Self::Admins => matches!(m.role, Rank::Admin | Rank::Owner),
            Self::Bots => m.person.kind == Kind::Bot && m.role != Rank::Removed,
            Self::Restricted => m.role == Rank::Restricted,
            Self::Removed => m.role == Rank::Removed,
        }
    }
    pub fn remote_query(self, modern: bool) -> bool {
        modern && matches!(self, Self::All | Self::Restricted | Self::Removed)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Rank {
    #[default]
    Member,
    Owner,
    Admin,
    Restricted,
    Removed,
}
impl Rank {
    pub fn label(self) -> &'static str {
        match self {
            Self::Member => "Участник",
            Self::Owner => "Владелец",
            Self::Admin => "Администратор",
            Self::Restricted => "Ограничен",
            Self::Removed => "Исключён",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Member {
    pub person: Chat,
    pub role: Rank,
    pub title: String,
    pub editable: bool,
    pub since: i32,
    pub until: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemberQuery {
    pub chat: ChatId,
    pub group: MemberGroup,
    pub search: String,
    pub offset: i32,
}

#[derive(Clone, Debug, Default)]
pub struct MemberPage {
    pub items: Vec<Member>,
    pub next: Option<i32>,
    pub count: usize,
}
