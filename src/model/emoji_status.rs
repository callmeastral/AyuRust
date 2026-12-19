use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Collectible {
    pub id: i64,
    pub title: String,
    pub backdrop: [u32; 4],
    pub pattern: i64,
}
#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub struct StatusEmoji {
    pub doc: i64,
    pub gift: Option<Arc<Collectible>>,
    pub until: Option<i32>,
}
impl StatusEmoji {
    pub fn visible(&self, now: i64) -> bool {
        self.doc != 0 && self.until.is_none_or(|t| i64::from(t) > now)
    }
    pub fn same(&self, other: &Self) -> bool {
        self.doc == other.doc
            && self.gift.as_ref().map(|g| g.id) == other.gift.as_ref().map(|g| g.id)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeerWarning {
    Scam,
    Fake,
}
impl PeerWarning {
    pub fn flags(scam: bool, fake: bool) -> Option<Self> {
        if scam {
            Some(Self::Scam)
        } else if fake {
            Some(Self::Fake)
        } else {
            None
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Scam => "SCAM",
            Self::Fake => "FAKE",
        }
    }
    pub fn message(self) -> &'static str {
        match self {
            Self::Scam => "Telegram пометил этот аккаунт как возможное мошенничество.",
            Self::Fake => "Telegram предупреждает, что этот аккаунт может выдавать себя за другой.",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum StatusGroup {
    #[default]
    Featured,
    Recent,
    Gifts,
}

impl StatusGroup {
    pub const ALL: [(Self, &'static str); 3] = [
        (Self::Featured, "Подборка"),
        (Self::Recent, "Недавние"),
        (Self::Gifts, "Подарки"),
    ];
}
pub const STATUS_TIMES: [(i64, &str); 6] = [
    (0, "Без срока"),
    (3600, "1 ч"),
    (14400, "4 ч"),
    (28800, "8 ч"),
    (86400, "Сутки"),
    (7 * 86400, "7 дн"),
];

impl StatusEmoji {
    pub fn with_timer(&self, option: usize, now: i64) -> Result<Self, &'static str> {
        let (delay, _) = *STATUS_TIMES.get(option).ok_or("Неизвестный срок статуса")?;
        let mut item = self.clone();
        item.until = if delay == 0 {
            None
        } else {
            Some(
                now.checked_add(delay)
                    .and_then(|time| i32::try_from(time).ok())
                    .ok_or("Недопустимый срок статуса")?,
            )
        };
        Ok(item)
    }
    pub fn validate(&self, now: i64) -> Result<(), &'static str> {
        if self.doc == 0 || self.gift.as_ref().is_some_and(|g| g.id == 0) {
            return Err("Неизвестный эмодзи");
        }
        if !self.visible(now) {
            return Err("Срок статуса уже истёк");
        }
        Ok(())
    }
    pub fn current(value: Option<&Self>, now: i64) -> Option<&Self> {
        value.filter(|v| v.visible(now))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn timer_is_relative_to_confirmation_and_old_expirations_are_removed() {
        let base = StatusEmoji {
            doc: 12,
            gift: None,
            until: Some(15),
        };
        assert!(!base.visible(15) && base.validate(15).is_err());
        assert_eq!(base.with_timer(0, 999).unwrap().until, None);
        for (i, (secs, _)) in STATUS_TIMES.iter().enumerate().skip(1) {
            let next = base.with_timer(i, 999).unwrap();
            assert!(next.same(&base));
            assert_eq!(next.until, Some((999 + secs) as i32));
            assert!(next.visible(999 + secs - 1) && !next.visible(999 + secs));
        }
        assert!(base.with_timer(10, 0).is_err() && base.with_timer(2, i32::MAX as i64).is_err());
        assert!(StatusEmoji::default().validate(0).is_err());
    }
}
