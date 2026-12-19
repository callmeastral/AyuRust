use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Serialize, Deserialize)]
pub enum Shortcut {
    Contacts,
    Saved,
    Favorites,
    Archive,
    Calls,
    Unread,
    Bots,
    Search,
    NewGroup,
    NewChannel,
    Profile,
}

impl Shortcut {
    pub const ALL: [(Self, bool); 11] = [
        (Self::Contacts, true),
        (Self::Saved, true),
        (Self::Favorites, true),
        (Self::Archive, true),
        (Self::Calls, true),
        (Self::Unread, false),
        (Self::Bots, false),
        (Self::Search, false),
        (Self::NewGroup, false),
        (Self::NewChannel, false),
        (Self::Profile, false),
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Contacts => "Контакты",
            Self::Saved => "Избранное",
            Self::Favorites => "Важные чаты",
            Self::Archive => "Архив",
            Self::Calls => "Журнал звонков",
            Self::Unread => "Непрочитанные",
            Self::Bots => "Боты",
            Self::Search => "Поиск в Telegram",
            Self::NewGroup => "Новая группа",
            Self::NewChannel => "Новый канал",
            Self::Profile => "Мой профиль",
        }
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize, Debug)]
#[serde(default)]
pub struct Buttons {
    pub rail: bool,
    pub shortcuts: Vec<(Shortcut, bool)>,
    pub theme: bool,
    pub streamer: bool,
    pub tray_streamer: bool,
    pub microphone: bool,
    pub commands: bool,
    pub inline: bool,
    pub attach_popup: bool,
    pub reaction_menu: Visibility,
    pub activity: Visibility,
    pub moderator: Visibility,
    pub translate: Visibility,
    pub shot: Visibility,
    pub author: Visibility,
    pub save: Visibility,
}

impl Default for Buttons {
    fn default() -> Self {
        Self {
            rail: true,
            shortcuts: Shortcut::ALL.to_vec(),
            theme: true,
            streamer: true,
            tray_streamer: true,
            microphone: true,
            commands: true,
            inline: true,
            attach_popup: true,
            reaction_menu: Visibility::Always,
            activity: Visibility::Always,
            moderator: Visibility::Always,
            translate: Visibility::Always,
            shot: Visibility::Always,
            author: Visibility::Always,
            save: Visibility::Always,
        }
    }
}
impl Buttons {
    pub(super) fn normalize(&mut self) {
        // Preserve the order chosen by the user when upgrading an older list.
        let mut seen = Vec::with_capacity(Shortcut::ALL.len());
        self.shortcuts.retain(|&(item, _)| {
            if seen.contains(&item) {
                return false;
            }
            seen.push(item);
            true
        });
        self.shortcuts.extend(
            Shortcut::ALL
                .into_iter()
                .filter(|(item, _)| !seen.contains(item)),
        );
    }
    pub fn move_to(&mut self, from: usize, to: usize) {
        if from != to && from < self.shortcuts.len() && to < self.shortcuts.len() {
            let item = self.shortcuts.remove(from);
            self.shortcuts.insert(to, item);
        }
    }
    pub fn shown(&self, streamer: bool) -> impl Iterator<Item = Shortcut> + '_ {
        self.shortcuts.iter().filter_map(move |&(key, on)| {
            (on && (!streamer
                || !matches!(
                    key,
                    Shortcut::Profile
                        | Shortcut::Calls
                        | Shortcut::NewGroup
                        | Shortcut::NewChannel
                        | Shortcut::Search
                )))
            .then_some(key)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn new_shortcuts_preserve_visibility_order_and_streaming() {
        use Shortcut::*;
        let mut prefs:Prefs=serde_json::from_str(r#"{"buttons":{"shortcuts":[["Profile",true],["Saved",false],["Saved",true],["NewGroup",true]]}}"#).unwrap();
        prefs.normalize();
        let b = &mut prefs.buttons;
        assert!(b.microphone && b.rail && b.commands);
        assert_eq!(b.shortcuts.len(), Shortcut::ALL.len());
        assert_eq!(b.shown(false).next(), Some(Profile));
        assert!(!b.shown(false).any(|s| s == Saved));
        assert!(
            b.shown(true)
                .all(|s| !matches!(s, Profile | NewGroup | Saved))
        );
        b.move_to(2, 0);
        b.move_to(0, usize::MAX);
        assert_eq!(b.shown(false).next(), Some(NewGroup));
        let round_trip: Buttons = serde_json::from_slice(&serde_json::to_vec(b).unwrap()).unwrap();
        assert_eq!(round_trip, *b);
    }
}
