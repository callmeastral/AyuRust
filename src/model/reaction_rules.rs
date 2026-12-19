use super::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Allowed {
    Off,
    All { custom: bool },
    List(Vec<ReactionKey>),
}
impl Allowed {
    pub fn description(&self) -> String {
        match self {
            Self::Off => "Выкл.".into(),
            Self::All { custom: true } => "Все, включая наборы".into(),
            Self::All { custom: false } => "Все стандартные".into(),
            Self::List(v) => format!("Выбрано {}", v.len()),
        }
    }
    pub fn keys(&self) -> &[ReactionKey] {
        match self {
            Self::List(keys) => keys,
            _ => &[],
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReactionRules {
    pub allowed: Allowed,
    pub unique: usize,
}
#[derive(Debug, Clone)]
pub struct ReactionConfig {
    pub chat: ChatId,
    pub title: String,
    pub current: ReactionRules,
    pub options: Vec<ReactionItem>,
    pub choices_max: usize,
    pub unique_max: usize,
    pub channel: bool,
}
#[derive(Debug, Clone)]
pub struct ReactionSave {
    pub chat: ChatId,
    pub title: String,
    pub before: ReactionRules,
    pub next: ReactionRules,
}
impl ReactionConfig {
    pub fn save(&self, next: ReactionRules) -> ReactionSave {
        ReactionSave {
            chat: self.chat,
            title: self.title.clone(),
            before: self.current.clone(),
            next,
        }
    }
    pub fn validate(&self, next: &ReactionRules) -> Result<(), &'static str> {
        if next.unique != self.current.unique
            && (next.unique == 0
                || next.unique > self.unique_max
                || next.unique > i32::MAX as usize)
        {
            return Err("Лимит реакций вне допустимого диапазона");
        }
        if matches!(next.allowed, Allowed::Off) && next.unique != self.current.unique {
            return Err("При отключении реакций лимит не меняется");
        }
        if next.allowed == self.current.allowed {
            return Ok(());
        }
        match &next.allowed {
            Allowed::List(items) => {
                if items.is_empty() {
                    return Err("Выберите хотя бы одну реакцию");
                }
                if items.len() > self.choices_max {
                    return Err("Слишком много выбранных реакций");
                }
                let mut seen = HashSet::new();
                for key in items {
                    if !key.ordinary() || !seen.insert(key) {
                        return Err("Проверьте выбранные реакции");
                    }
                    if !self.current.allowed.keys().contains(key)
                        && !self.options.iter().any(|v| v.key == *key)
                    {
                        return Err("Список реакций изменился. Обновите данные");
                    }
                }
            }
            Allowed::All { .. }
                if self.channel && !matches!(self.current.allowed, Allowed::All { .. }) =>
            {
                return Err("Для канала выберите реакции из списка");
            }
            _ => (),
        }
        Ok(())
    }
    pub fn check(&self, save: &ReactionSave) -> Result<(), &'static str> {
        if save.chat != self.chat || save.title != self.title || save.before != self.current {
            return Err("Настройки чата уже изменены. Обновите данные");
        }
        self.validate(&save.next)
    }
    pub fn permitted(&self) -> Vec<ReactionItem> {
        match &self.current.allowed {
            Allowed::Off => Vec::new(),
            Allowed::All { .. } => self.options.clone(),
            Allowed::List(keys) => keys
                .iter()
                .filter_map(|k| self.options.iter().find(|v| v.key == *k).cloned())
                .collect(),
        }
    }
}
