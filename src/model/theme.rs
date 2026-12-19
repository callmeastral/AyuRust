use super::*;
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub enum SharedKey {
    #[default]
    Plain,
    Emoji(String),
    Gift(String),
}
impl SharedKey {
    pub fn editable(&self) -> bool {
        !matches!(self, Self::Gift(_))
    }
    pub fn name(&self) -> &str {
        match self {
            Self::Plain => "Стандартная",
            Self::Emoji(s) => s,
            Self::Gift(_) => "Тема подарка",
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct SharedColors {
    pub accent: u32,
    pub outgoing: Vec<u32>,
    pub paper: Vec<u32>,
    pub rotation: i32,
    pub intensity: i32,
}
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct SharedTheme {
    pub key: SharedKey,
    pub title: String,
    pub day: Option<SharedColors>,
    pub night: Option<SharedColors>,
}
impl SharedTheme {
    pub fn colors(&self, dark: bool) -> Option<&SharedColors> {
        if dark {
            self.night.as_ref().or(self.day.as_ref())
        } else {
            self.day.as_ref().or(self.night.as_ref())
        }
    }
}
#[derive(Clone, Debug, Default)]
pub struct ThemePage {
    pub chat: ChatId,
    pub current: SharedKey,
    pub allowed: bool,
    pub wall: RoomPaper,
    pub themes: Arc<Vec<SharedTheme>>,
    pub gift: Option<Box<SharedTheme>>,
}
impl ThemePage {
    pub fn get(&self, key: &SharedKey) -> Option<&SharedTheme> {
        self.gift
            .as_deref()
            .into_iter()
            .chain(self.themes.iter())
            .find(|theme| &theme.key == key)
    }
    pub fn change(&self, next: SharedKey) -> Option<ThemeChange> {
        if !self.allowed
            || next == self.current
            || !next.editable()
            || (next != SharedKey::Plain && self.get(&next).is_none())
        {
            return None;
        }
        Some(ThemeChange {
            chat: self.chat,
            old: self.current.clone(),
            next,
        })
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemeChange {
    pub chat: ChatId,
    pub old: SharedKey,
    pub next: SharedKey,
}
impl ThemeChange {
    pub fn valid(&self, page: &ThemePage) -> bool {
        self.chat == page.chat && page.change(self.next.clone()).as_ref() == Some(self)
    }
}
