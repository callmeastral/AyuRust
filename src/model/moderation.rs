use super::*;

// Distinct flag sets prevent confusing an administrator grant (true means
// allowed) with a personal restriction (true means denied).
macro_rules! options {
    ($set:ident, $item:ident, $($key:ident => $caption:literal),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum $item {$($key),+}
        impl $item {
            pub const ALL:&'static [Self]=&[$(Self::$key),+];
            pub fn title(self)->&'static str {
                match self {$(Self::$key=>$caption),+}
            }
        }
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
        pub struct $set(u32);
        impl $set {
            pub fn empty(self)->bool{self.0==0}
            pub fn has(self,k:$item)->bool{self.0 & (1<<k as u32)!=0}
            pub fn set(&mut self,k:$item,on:bool){
                let bit=1<<k as u32;
                if on{self.0|=bit;}else{self.0&=!bit;}
            }
            pub fn with(mut self,flags:&[$item])->Self{
                for &key in flags{self.set(key,true);}
                self
            }
        }
    };
}

options! {Grants,Power,
    Info=>"Менять информацию",
    Post=>"Публиковать сообщения",
    Edit=>"Изменять чужие сообщения",
    Delete=>"Удалять сообщения",
    Ban=>"Блокировать участников",
    Invite=>"Приглашать участников",
    Pin=>"Закреплять сообщения",
    Call=>"Управлять трансляциями",
    Topics=>"Управлять темами",
    PublishStory=>"Публиковать истории",
    EditStory=>"Редактировать истории",
    DeleteStory=>"Удалять истории",
    Direct=>"Управлять личными сообщениями канала",
    Ranks=>"Менять подписи участников",
    Anonymous=>"Оставаться анонимным",
    AddAdmins=>"Назначать администраторов",
    Other=>"Базовые права администратора",
    Linked=>"Управлять связанными чатами",
    Welcome=>"Управлять приветствиями",
}
options! {Restrictions,Limit,
    Plain=>"Текстовые сообщения",
    Photos=>"Фотографии",
    Videos=>"Видео",
    Round=>"Видеосообщения",
    Audio=>"Музыка",
    Voice=>"Голосовые сообщения",
    Documents=>"Файлы",
    Stickers=>"Стикеры, GIF, игры и встроенные боты",
    Polls=>"Опросы",
    Links=>"Предпросмотр ссылок",
    Reactions=>"Реакции",
    Invite=>"Приглашение участников",
    Pin=>"Закрепление сообщений",
    Info=>"Изменение информации о группе",
    Topics=>"Создание и изменение тем",
    Rank=>"Изменение подписи",
    Gif=>"GIF",
    Games=>"Игры",
    Inline=>"Встроенные боты",
    Linked=>"Управление связанными чатами",
    View=>"Доступ к чату",
}

impl Restrictions {
    pub fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
    pub const MEDIA: &'static [Limit] = &[
        Limit::Photos,
        Limit::Videos,
        Limit::Round,
        Limit::Audio,
        Limit::Voice,
        Limit::Documents,
    ];
    pub const EXTRA: &'static [Limit] = &[Limit::Stickers, Limit::Gif, Limit::Games, Limit::Inline];
    pub fn mute(self) -> Self {
        self.with(Self::MEDIA)
            .with(Self::EXTRA)
            .with(&[Limit::Plain, Limit::Links, Limit::Polls])
    }
    pub fn muted(self) -> bool {
        self.mute() == self
    }
    pub fn change(&mut self, k: Limit, deny: bool) {
        self.set(k, deny);
        if k == Limit::Stickers {
            for &s in Self::EXTRA {
                self.set(s, deny);
            }
        }
        if k == Limit::Plain && deny {
            self.set(Limit::Links, true);
        }
        if k == Limit::Links && !deny {
            self.set(Limit::Plain, false);
        }
    }
}
impl Limit {
    pub fn visible(self, forum: bool) -> bool {
        !matches!(
            self,
            Self::Gif | Self::Games | Self::Inline | Self::Linked | Self::View
        ) && (self != Self::Topics || forum)
    }
}
impl Power {
    pub fn available(self, channel: bool, forum: bool) -> bool {
        match self {
            Self::Post | Self::Edit | Self::Direct => channel,
            Self::Topics => forum && !channel,
            Self::Pin | Self::Anonymous | Self::Ranks => !channel,
            Self::Linked | Self::Welcome | Self::Other => false,
            _ => true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Expiry {
    Existing,
    Minutes15,
    Hour,
    Day,
    Week,
    Month,
    Forever,
}
impl Expiry {
    pub const OPTIONS: &'static [Self] = &[
        Self::Minutes15,
        Self::Hour,
        Self::Day,
        Self::Week,
        Self::Month,
        Self::Forever,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Existing => "Без изменения срока",
            Self::Minutes15 => "15 минут",
            Self::Hour => "1 час",
            Self::Day => "1 день",
            Self::Week => "7 дней",
            Self::Month => "30 дней",
            Self::Forever => "Бессрочно",
        }
    }
    pub fn end(self, previous: i32, now: i64) -> Option<i32> {
        let seconds = match self {
            Self::Existing if previous == 0 || previous == i32::MAX => return Some(previous),
            Self::Existing => {
                // Telegram would turn a nearly expired restriction into an
                // indefinite one when its remaining lifetime drops below 30s.
                let left = i64::from(previous).checked_sub(now)?;
                return (60..=366 * 86400).contains(&left).then_some(previous);
            }
            Self::Minutes15 => 900,
            Self::Hour => 3600,
            Self::Day => 86400,
            Self::Week => 7 * 86400,
            Self::Month => 30 * 86400,
            Self::Forever => return Some(0),
        };
        i32::try_from(now.checked_add(seconds)?).ok()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MemberState {
    pub role: Rank,
    pub title: String,
    pub editable: bool,
    pub grants: Grants,
    pub denied: Restrictions,
    pub until: i32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemberAccess {
    pub chat: ChatId,
    pub user: ChatId,
    pub modern: bool,
    pub channel: bool,
    pub forum: bool,
    pub owner: bool,
    pub my: Grants,
    pub defaults: Restrictions,
    pub before: MemberState,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChangeRole {
    Promote { grants: Grants, title: String },
    Demote,
    Restrict { denied: Restrictions, term: Expiry },
    Remove(Expiry),
    Restore,
}
impl ChangeRole {
    pub fn label(&self, before: Rank) -> &'static str {
        match self {
            Self::Promote { .. } if before == Rank::Admin => "Изменить права администратора",
            Self::Promote { .. } => "Назначить администратором",
            Self::Demote => "Снять права администратора",
            Self::Restrict { .. } => "Изменить ограничения",
            Self::Remove(_) => "Исключить из чата",
            Self::Restore if before == Rank::Removed => "Разрешить возвращение",
            Self::Restore => "Снять ограничения",
        }
    }
}

impl MemberAccess {
    pub fn may_promote(&self) -> bool {
        (self.owner || self.modern && self.my.has(Power::AddAdmins))
            && (self.before.role == Rank::Member
                || self.before.role == Rank::Admin && (self.owner || self.before.editable))
    }
    pub fn may_ban(&self) -> bool {
        (self.owner || self.my.has(Power::Ban))
            && !matches!(self.before.role, Rank::Owner | Rank::Admin)
    }
    pub fn may_grant(&self, power: Power) -> bool {
        self.modern
            && self.may_promote()
            && power.available(self.channel, self.forum)
            && (self.owner || self.my.has(power))
    }
    pub fn check(&self, change: &ChangeRole, now: i64) -> Result<(), &'static str> {
        use ChangeRole::*;
        const NO: &str = "Действие недоступно для этой роли";
        if self.chat >= 0 || self.user <= 0 {
            return Err(NO);
        }
        let old = &self.before;
        match change {
            Promote { grants, title } if self.may_promote() => {
                if !self.modern {
                    return if old.role == Rank::Member && grants.empty() && title.is_empty() {
                        Ok(())
                    } else {
                        Err(NO)
                    };
                }
                if grants.empty() {
                    return Err("Выберите хотя бы одно право");
                }
                if Power::ALL
                    .iter()
                    .any(|&p| grants.has(p) != old.grants.has(p) && !self.may_grant(p))
                {
                    return Err("Недостаточно прав для этого изменения");
                }
                if title != &old.title
                    && (title.encode_utf16().count() > 16 || title.chars().any(char::is_control))
                {
                    return Err("Подпись должна быть не длиннее 16 символов");
                }
                if old.role == Rank::Admin && old.grants == *grants && old.title == *title {
                    return Err("Права не изменились");
                }
            }
            Demote if self.may_promote() && old.role == Rank::Admin => {}
            Restrict { denied, term }
                if self.may_ban() && self.modern && !self.channel && old.role != Rank::Removed =>
            {
                if denied.empty() || denied.has(Limit::View) {
                    return Err("Выберите, что нужно ограничить");
                }
                if Limit::ALL.iter().any(|&k| {
                    denied.has(k) != old.denied.has(k)
                        && (matches!(k, Limit::Linked)
                            || k == Limit::Topics && !self.forum
                            || self.defaults.has(k) && !denied.has(k))
                }) {
                    return Err("Проверьте общие ограничения группы");
                }
                if *term == Expiry::Existing && old.role != Rank::Restricted {
                    return Err("Выберите срок");
                }
                if *denied == old.denied && *term == Expiry::Existing {
                    return Err("Ограничения не изменились");
                }
                term.end(old.until, now)
                    .ok_or("Срок истекает. Выберите новый срок")?;
            }
            Remove(term) if self.may_ban() && old.role != Rank::Removed => {
                if *term == Expiry::Existing || (!self.modern && *term != Expiry::Forever) {
                    return Err(NO);
                }
                term.end(0, now).ok_or("Проверьте срок")?;
            }
            Restore
                if self.modern
                    && self.may_ban()
                    && matches!(old.role, Rank::Removed | Rank::Restricted) => {}
            _ => return Err(NO),
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub enum Moderation {
    Load {
        chat: ChatId,
        user: ChatId,
    },
    Apply {
        expected: Box<MemberAccess>,
        change: ChangeRole,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    fn member() -> MemberAccess {
        MemberAccess {
            chat: -1000000000123,
            user: 43,
            modern: true,
            channel: false,
            forum: false,
            owner: false,
            my: Grants::default().with(&[Power::AddAdmins, Power::Pin, Power::Ban]),
            defaults: Restrictions::default(),
            before: MemberState::default(),
        }
    }
    fn grant(power: Power) -> ChangeRole {
        ChangeRole::Promote {
            grants: Grants::default().with(&[power]),
            title: String::new(),
        }
    }
    #[test]
    fn restricted_grants_are_checked_per_actor_and_per_chat_kind() {
        let mut a = member();
        assert!(a.check(&grant(Power::Pin), 500).is_ok());
        assert!(a.check(&grant(Power::Delete), 500).is_err());
        a.my.set(Power::Delete, true);
        assert!(a.check(&grant(Power::Delete), 500).is_ok());
        assert!(a.check(&grant(Power::Post), 500).is_err());
        a.owner = true;
        assert!(a.check(&grant(Power::Post), 500).is_err());
        a.channel = true;
        assert!(a.check(&grant(Power::Post), 500).is_ok());
        assert!(a.check(&grant(Power::Pin), 500).is_err());
        a.before.role = Rank::Owner;
        assert!(!a.may_ban() && !a.may_promote());
        assert!(a.check(&ChangeRole::Demote, 500).is_err());
    }
    #[test]
    fn changing_a_nearly_expired_mute_never_extends_it_to_forever() {
        let mut a = member();
        a.before.role = Rank::Restricted;
        a.before.until = 1025;
        let change = ChangeRole::Restrict {
            denied: Restrictions::default().mute(),
            term: Expiry::Existing,
        };
        assert!(a.check(&change, 1000).is_err());
        assert!(a.check(&change, 800).is_ok());
        assert_eq!(Expiry::Existing.end(1025, 1000), None);
        assert_eq!(Expiry::Hour.end(0, 1000), Some(4600));
        assert_eq!(Expiry::Forever.end(0, 1000), Some(0));
        assert_eq!(Expiry::Month.end(0, i32::MAX as i64 - 5), None);
    }
    #[test]
    fn compound_restrictions_and_immutable_admin() {
        let mut a = member();
        let mut limits = Restrictions::default();
        limits.change(Limit::Stickers, true);
        assert!(Restrictions::EXTRA.iter().all(|&k| limits.has(k)));
        limits.change(Limit::Plain, true);
        assert!(limits.has(Limit::Links));
        limits.change(Limit::Links, false);
        assert!(!limits.has(Limit::Plain));
        let change = ChangeRole::Restrict {
            denied: limits,
            term: Expiry::Hour,
        };
        assert!(a.check(&change, 100).is_ok());
        a.before.role = Rank::Admin;
        assert!(a.check(&change, 100).is_err());
        assert!(a.check(&ChangeRole::Demote, 100).is_err());
        a.before.editable = true;
        assert!(a.check(&ChangeRole::Demote, 100).is_ok());
        assert!(a.check(&ChangeRole::Remove(Expiry::Day), 100).is_err());
        a.before.role = Rank::Member;
        a.modern = false;
        assert!(a.check(&change, 100).is_err());
        assert!(a.check(&ChangeRole::Remove(Expiry::Hour), 100).is_err());
        assert!(a.check(&ChangeRole::Remove(Expiry::Forever), 100).is_ok());
    }
}
