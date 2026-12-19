//! Telegram peerColor holds a palette identifier, not an RGB value.
//! A collectible instead embeds its own colors.
use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PaintStops {
    pub sample: [u32; 3],
    pub bg: [u32; 2],
    pub ring: [u32; 2],
}
impl PaintStops {
    pub fn plain(c: u32) -> Self {
        Self {
            sample: [c; 3],
            bg: [c; 2],
            ring: [c; 2],
        }
    }
    pub fn base(id: i32, dark: bool) -> Option<Self> {
        let colors = if dark {
            [
                0xff817e, 0xffb461, 0xbba2ff, 0x65d394, 0x51d2ca, 0x78b9ff, 0xf595c3,
            ]
        } else {
            [
                0xcf4741, 0xd67d23, 0x9059c8, 0x389856, 0x139b9f, 0x387dd2, 0xd44d8d,
            ]
        };
        colors.get(id as usize).map(|&c| Self::plain(c))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pigment {
    pub id: i32,
    pub day: PaintStops,
    pub night: PaintStops,
    pub hidden: bool,
    pub channel: i32,
    pub group: i32,
}
impl Pigment {
    pub fn stops(&self, dark: bool) -> PaintStops {
        if dark { self.night } else { self.day }
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GiftColors {
    pub id: i64,
    pub day: PaintStops,
    pub night: PaintStops,
}
#[derive(Default, Clone, Debug, Eq, PartialEq)]
pub struct PeerInk {
    pub id: Option<i32>,
    pub pattern: Option<i64>,
    pub gift: Option<Arc<GiftColors>>,
}
impl PeerInk {
    pub fn empty(&self) -> bool {
        self.id.is_none() && self.pattern.is_none() && self.gift.is_none()
    }
}
#[derive(Default, Clone, Debug, Eq, PartialEq)]
pub struct PeerPaint {
    pub name: PeerInk,
    pub profile: PeerInk,
}
impl PeerPaint {
    pub fn shared(self) -> Option<Arc<Self>> {
        (!self.name.empty() || !self.profile.empty()).then(|| Arc::new(self))
    }
    pub fn get(&self, profile: bool) -> &PeerInk {
        if profile { &self.profile } else { &self.name }
    }
    pub fn set(&mut self, profile: bool, next: PeerInk) {
        if profile {
            self.profile = next
        } else {
            self.name = next
        }
    }
}
impl Chat {
    pub fn update_emoji_status(&mut self, value: Option<StatusEmoji>) {
        if value.as_ref().is_some_and(|v| v.gift.is_some())
            && let Some(paint) = &mut self.paint
        {
            Arc::make_mut(paint).profile = PeerInk::default();
            if paint.name.empty() {
                self.paint = None
            }
        }
        self.emoji_status = value;
    }
    pub fn ink(&self, profile: bool) -> Option<&PeerInk> {
        self.paint
            .as_ref()
            .map(|v| v.get(profile))
            .filter(|v| !v.empty())
    }
}
#[derive(Default, Debug, Clone)]
pub struct AccentBook {
    pub names: Vec<Pigment>,
    pub profiles: Vec<Pigment>,
    pub patterns: Vec<i64>,
}
impl AccentBook {
    pub fn list(&self, profile: bool) -> &[Pigment] {
        if profile { &self.profiles } else { &self.names }
    }
    pub fn get(&self, profile: bool, id: i32) -> Option<&Pigment> {
        self.list(profile).iter().find(|v| v.id == id)
    }
    pub fn resolve(&self, profile: bool, ink: &PeerInk, dark: bool) -> Option<PaintStops> {
        if let Some(gift) = ink.gift.as_ref() {
            return Some(if dark { gift.night } else { gift.day });
        }
        let id = ink.id?;
        self.get(profile, id)
            .map(|v| v.stops(dark))
            .or_else(|| PaintStops::base(id, dark))
    }
}

#[derive(Clone, Debug)]
pub struct AccentAccess {
    pub chat: ChatId,
    pub kind: Kind,
    pub premium: bool,
    pub level: i32,
    pub profile_min: i32,
    pub message_icon_min: i32,
    pub current: PeerPaint,
    pub collectible: bool,
}
impl AccentAccess {
    pub fn required(
        &self,
        book: &AccentBook,
        profile: bool,
        ink: &PeerInk,
    ) -> Result<i32, &'static str> {
        if self.kind == Kind::Group && !profile {
            return Err("Для группы можно менять только профиль");
        }
        if profile && self.collectible {
            return Err("Фон профиля задан коллекционным статусом");
        }
        let original = self.current.get(profile);
        if ink.gift.is_some() {
            return Err("Коллекционная палитра доступна для просмотра");
        }
        if original.gift.is_some() {
            return Err("Здесь нельзя менять палитру коллекционного подарка");
        }
        if let Some(doc) = ink.pattern
            && (doc == 0 || (original.pattern != Some(doc) && !book.patterns.contains(&doc)))
        {
            return Err("Узор больше недоступен");
        }
        let mut need = 0;
        if let Some(id) = ink.id {
            let color = book
                .get(profile, id)
                .filter(|v| !v.hidden || original.id == Some(id))
                .ok_or("Цвет больше недоступен")?;
            need = match self.kind {
                Kind::Group => color.group,
                Kind::Channel => color.channel,
                _ => 0,
            };
        }
        if profile && !ink.empty() {
            need = need.max(self.profile_min)
        }
        if !profile && ink.pattern.is_some() {
            need = need.max(self.message_icon_min)
        }
        Ok(need)
    }
    pub fn check(&self, book: &AccentBook, profile: bool, next: &PeerInk) -> Result<(), String> {
        match self.kind {
            Kind::Saved if !self.premium => {
                return Err("Для изменения нужен Telegram Premium".into());
            }
            Kind::Saved | Kind::Channel | Kind::Group => {}
            _ => return Err("Нет доступа к оформлению".into()),
        }
        let need = self.required(book, profile, next)?;
        if self.kind != Kind::Saved && self.level < need {
            return Err(format!(
                "Нужен уровень {need} · текущий уровень {}",
                self.level
            ));
        }
        if self.current.get(profile) == next {
            return Err("Выберите другой цвет или узор".into());
        }
        Ok(())
    }
}
#[derive(Debug, Clone)]
pub struct AccentChange {
    pub chat: ChatId,
    pub profile: bool,
    pub old: PeerInk,
    pub next: PeerInk,
}
impl AccentChange {
    pub fn valid(&self, owner: &AccentAccess, book: &AccentBook) -> Result<(), String> {
        if owner.chat != self.chat || owner.current.get(self.profile) != &self.old {
            return Err("Оформление уже изменилось. Откройте палитру заново".into());
        }
        owner.check(book, self.profile, &self.next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn setup() -> (AccentBook, AccentAccess) {
        let p = Pigment {
            id: 17,
            day: PaintStops::plain(0x789abc),
            night: PaintStops::plain(0x123456),
            hidden: false,
            channel: 3,
            group: 8,
        };
        (
            AccentBook {
                names: vec![p.clone()],
                profiles: vec![p],
                patterns: vec![37],
            },
            AccentAccess {
                chat: -101,
                kind: Kind::Channel,
                premium: false,
                level: 3,
                profile_min: 7,
                message_icon_min: 4,
                current: Default::default(),
                collectible: false,
            },
        )
    }
    #[test]
    fn accent_permissions_check_boost_requirements_and_current_subscription() {
        let (book, mut owner) = setup();
        let mut next = PeerInk {
            id: Some(17),
            ..Default::default()
        };
        assert!(owner.check(&book, false, &next).is_ok());
        assert!(owner.check(&book, true, &next).is_err());
        next.pattern = Some(37);
        assert!(owner.check(&book, false, &next).is_err());
        owner.level = 7;
        assert!(owner.check(&book, false, &next).is_ok());
        assert!(owner.check(&book, true, &next).is_ok());
        owner.kind = Kind::Group;
        assert!(owner.check(&book, true, &next).is_err());
        owner.level = 8;
        assert!(owner.check(&book, true, &next).is_ok());
        assert!(owner.check(&book, false, &next).is_err());
        owner.kind = Kind::Saved;
        assert!(owner.check(&book, false, &next).is_err());
        owner.premium = true;
        assert!(owner.check(&book, false, &next).is_ok());
        owner.collectible = true;
        assert!(owner.check(&book, true, &next).is_err());
        assert!(owner.check(&book, false, &next).is_ok());
        next.pattern = Some(38);
        assert!(owner.check(&book, false, &next).is_err());
    }
    #[test]
    fn stale_palette_never_overwrites_another_device_or_another_peer() {
        let (mut book, mut owner) = setup();
        let change = AccentChange {
            chat: owner.chat,
            profile: false,
            old: PeerInk::default(),
            next: PeerInk {
                id: Some(17),
                ..Default::default()
            },
        };
        owner.current.profile.id = Some(3);
        assert!(change.valid(&owner, &book).is_ok());
        owner.current.name.pattern = Some(81);
        assert!(change.valid(&owner, &book).is_err());
        owner.current.name.pattern = None;
        owner.chat -= 1;
        assert!(change.valid(&owner, &book).is_err());
        owner.chat += 1;
        book.names[0].hidden = true;
        assert!(change.valid(&owner, &book).is_err());
        assert_eq!(
            book.resolve(false, &change.next, true).unwrap().sample[0],
            0x123456
        );
        owner.current.name = change.next.clone();
        owner.level = 0;
        assert!(owner.check(&book, false, &PeerInk::default()).is_ok());
    }
}
