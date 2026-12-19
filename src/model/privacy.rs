use super::{Chat, ChatId, Kind};
use std::collections::{BTreeSet, HashMap};

#[derive(Clone, Copy, Hash, Debug, Default, PartialEq, Eq)]
pub enum PrivacyKey {
    #[default]
    Phone,
    Lookup,
    LastSeen,
    Avatar,
    Bio,
    Forward,
    Calls,
    DirectCall,
    Invite,
    Voice,
    Birthday,
    Music,
}
impl PrivacyKey {
    pub const ALL: [Self; 12] = [
        Self::Phone,
        Self::Lookup,
        Self::LastSeen,
        Self::Avatar,
        Self::Bio,
        Self::Forward,
        Self::Calls,
        Self::DirectCall,
        Self::Invite,
        Self::Voice,
        Self::Birthday,
        Self::Music,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Phone => "Номер телефона",
            Self::Lookup => "Поиск по номеру",
            Self::LastSeen => "Время посещения",
            Self::Avatar => "Фотографии профиля",
            Self::Bio => "О себе",
            Self::Forward => "Пересылка сообщений",
            Self::Calls => "Звонки",
            Self::DirectCall => "P2P в звонках",
            Self::Invite => "Приглашения в группы",
            Self::Voice => "Голосовые и видеосообщения",
            Self::Birthday => "День рождения",
            Self::Music => "Музыка в профиле",
        }
    }
    pub fn question(self) -> &'static str {
        match self {
            Self::Phone => "Кто видит ваш номер телефона?",
            Self::Lookup => "Кто может найти вас по номеру телефона?",
            Self::LastSeen => "Кто видит точное время вашего последнего посещения?",
            Self::Avatar => "Кто видит ваши фотографии профиля?",
            Self::Bio => "Кто видит текст «О себе»?",
            Self::Forward => {
                "Кто может оставить ссылку на ваш профиль при пересылке ваших сообщений?"
            }
            Self::Calls => "Кто может звонить вам в Telegram?",
            Self::DirectCall => "С кем разрешено прямое соединение при звонке?",
            Self::Invite => "Кто может добавлять вас в группы и каналы?",
            Self::Voice => "Кто может отправлять вам голосовые и видеосообщения?",
            Self::Birthday => "Кто видит ваш день рождения?",
            Self::Music => "Кто видит музыку в вашем профиле?",
        }
    }
    pub fn choices(self) -> &'static [Audience] {
        if self == Self::Lookup {
            &[Audience::All, Audience::Contacts]
        } else {
            &[Audience::All, Audience::Contacts, Audience::Nobody]
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Audience {
    All,
    Contacts,
    #[default]
    Nobody,
}
impl Audience {
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "Все",
            Self::Contacts => "Мои контакты",
            Self::Nobody => "Никто",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, PartialOrd, Ord)]
pub enum Subject {
    User(ChatId),
    Group(i64),
}
impl Subject {
    pub fn from_chat(c: &Chat) -> Option<Self> {
        match c.kind {
            Kind::User | Kind::Bot if c.id > 0 => Some(Self::User(c.id)),
            Kind::Group if c.id < 0 => {
                let raw = -c.id;
                Some(Self::Group(if raw > 1_000_000_000_000 {
                    raw - 1_000_000_000_000
                } else {
                    raw
                }))
            }
            _ => None,
        }
    }
}

#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub struct Policy {
    pub audience: Audience,
    pub always: BTreeSet<Subject>,
    pub never: BTreeSet<Subject>,
    // Unusual or extended rules cannot be replaced by a simpler policy silently.
    pub special: Vec<&'static str>,
}
impl Policy {
    pub fn editable(&self, key: PrivacyKey) -> bool {
        self.special.is_empty()
            && self.always.is_disjoint(&self.never)
            && key.choices().contains(&self.audience)
    }
    pub fn set(&mut self, who: Subject, value: Option<bool>) {
        self.always.remove(&who);
        self.never.remove(&who);
        match value {
            Some(true) => {
                self.always.insert(who);
            }
            Some(false) => {
                self.never.insert(who);
            }
            None => (),
        }
    }
    pub fn exception(&self, who: Subject) -> Option<bool> {
        if self.always.contains(&who) {
            Some(true)
        } else if self.never.contains(&who) {
            Some(false)
        } else {
            None
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Ruleset {
    pub policy: Policy,
    pub people: HashMap<Subject, Chat>,
}
