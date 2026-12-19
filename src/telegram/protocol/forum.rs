use super::*;

pub const TOPIC_COLORS: [u32; 6] = [0x6fb9f0, 0xffd67e, 0xcb86db, 0x8eee98, 0xff93b2, 0xfb6f5f];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TopicChange {
    pub chat: ChatId,
    pub id: MsgId,
    pub action: TopicAction,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TopicAction {
    Create {
        name: String,
        color: u32,
        emoji: Option<i64>,
        random: i64,
    },
    Edit {
        before: String,
        name: String,
        previous: Option<i64>,
        emoji: Option<i64>,
    },
    Close(bool),
    Pin(bool),
    Hide(bool),
}

pub fn topic_title(value: &str) -> Result<&str, &'static str> {
    let title = value.trim();
    if title.is_empty() {
        Err("Введите название темы")
    } else if title.chars().count() > 128 {
        Err("В названии может быть до 128 символов")
    } else if title
        .chars()
        .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
    {
        Err("Используйте одну строку без управляющих символов")
    } else {
        Ok(title)
    }
}

impl TopicChange {
    pub fn validate(&self, current: Option<&Topic>) -> Result<(), &'static str> {
        use TopicAction::*;
        if self.chat == 0 {
            return Err("Нет группы");
        }
        if let Create {
            name,
            color,
            emoji,
            random,
        } = &self.action
        {
            if self.id != 0
                || current.is_some()
                || *random == 0
                || !TOPIC_COLORS.contains(color)
                || *emoji == Some(0)
            {
                return Err("Проверьте параметры новой темы");
            }
            topic_title(name)?;
            return Ok(());
        }
        let Some(t) = current.filter(|t| t.id == self.id && t.id > 0) else {
            return Err("Тема больше недоступна");
        };
        match &self.action {
            Hide(_) if t.id != 1 => Err("Скрыть можно только общую тему"),
            Edit { before, .. } if t.title != *before => {
                Err("Название темы изменилось. Откройте её заново")
            }
            Edit {
                name,
                previous,
                emoji,
                ..
            } => {
                let name = topic_title(name)?;
                if previous != emoji {
                    if t.id == 1 || *emoji == Some(0) {
                        return Err("Для этой темы нельзя выбрать такой значок");
                    }
                    if t.emoji != *previous {
                        return Err("Значок темы изменился. Откройте её заново");
                    }
                } else if t.title == name {
                    return Err("Измените название или значок темы");
                }
                Ok(())
            }
            Pin(on) if *on == t.pinned => Err("Состояние закрепления уже изменилось"),
            Close(on) if *on == t.closed => Err("Состояние темы уже изменилось"),
            Hide(on) if *on == t.hidden => Err("Видимость темы уже изменилась"),
            _ => Ok(()),
        }
    }
    pub fn label(&self) -> &'static str {
        use TopicAction::*;
        match self.action {
            Create { .. } => "Создать тему",
            Edit {
                previous, emoji, ..
            } if previous == emoji => "Переименовать",
            Edit {
                ref before,
                ref name,
                ..
            } if before == name.trim() => "Изменить значок",
            Edit { .. } => "Изменить тему",
            Close(true) => "Закрыть тему",
            Close(false) => "Открыть тему",
            Hide(true) => "Скрыть общую тему",
            Hide(false) => "Показать общую тему",
            Pin(true) => "Закрепить тему",
            Pin(false) => "Открепить тему",
        }
    }
    pub fn apply(&self, t: &mut Topic) {
        if self.id != t.id {
            return;
        }
        use TopicAction::*;
        match &self.action {
            Edit {
                name,
                previous,
                emoji,
                ..
            } => {
                t.title = name.trim().to_owned();
                if previous != emoji {
                    t.emoji = *emoji;
                }
            }
            Close(on) => t.closed = *on,
            Pin(on) => t.pinned = *on,
            Hide(on) => t.hidden = *on,
            Create { .. } => {}
        }
    }
}

#[derive(Clone, Debug)]
pub enum TopicNotice {
    Created(Topic),
    Edited {
        top: MsgId,
        title: Option<String>,
        emoji: Option<i64>,
        closed: Option<bool>,
        hidden: Option<bool>,
    },
    Pinned(MsgId, bool),
    Order(Option<Vec<MsgId>>),
    Deleted(MsgId),
}

impl TopicNotice {
    pub fn top(&self) -> Option<MsgId> {
        match self {
            Self::Created(t) => Some(t.id),
            Self::Edited { top, .. } | Self::Pinned(top, _) | Self::Deleted(top) => Some(*top),
            Self::Order(_) => None,
        }
    }
}

impl TopicChange {
    pub fn notice(&self) -> Option<TopicNotice> {
        use TopicAction::*;
        let top = self.id;
        let mut title = None;
        let mut closed = None;
        let mut hidden = None;
        let mut icon = None;
        match &self.action {
            Create { .. } => return None,
            Edit {
                before,
                name,
                previous,
                emoji,
            } => {
                if before != name.trim() {
                    title = Some(name.trim().to_owned());
                }
                if previous != emoji {
                    icon = Some(emoji.unwrap_or(0));
                }
            }
            Close(v) => closed = Some(*v),
            Hide(v) => hidden = Some(*v),
            Pin(v) => return Some(TopicNotice::Pinned(top, *v)),
        }
        Some(TopicNotice::Edited {
            top,
            title,
            closed,
            hidden,
            emoji: icon,
        })
    }
}
