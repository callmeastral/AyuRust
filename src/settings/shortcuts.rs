//! Keyboard shortcuts are scoped to the active desktop window. Only
//! explicit changes go to preferences; record no input history.
use eframe::egui::{self, Context, Key, Modifiers};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};

const CTRL: u8 = 1;
const ALT: u8 = 2;
const SHIFT: u8 = 4;
const CS: u8 = CTRL | SHIFT;
const AS: u8 = ALT | SHIFT;

#[derive(Debug, PartialEq, Eq, Clone, Copy, Hash)]
pub struct Chord {
    flags: u8,
    key: Key,
}
impl Chord {
    const fn new(flags: u8, key: Key) -> Self {
        Self { flags, key }
    }
    pub fn from_input(mods: Modifiers, key: Key) -> Self {
        let flags = u8::from(mods.ctrl || mods.command)
            | (u8::from(mods.alt) << 1)
            | (u8::from(mods.shift) << 2);
        Self { flags, key }
    }
    fn encode(self) -> String {
        format!("{}:{}", self.flags, self.key.name())
    }
    fn parse(raw: &str) -> Option<Self> {
        let (mode, key) = raw.split_once(':')?;
        let parsed = Self::new(mode.parse().ok()?, Key::from_name(key)?);
        (parsed.encode() == raw).then_some(parsed)
    }
    pub fn label(self) -> String {
        let mut text = String::with_capacity(24);
        for (bit, name) in [(CTRL, "Ctrl+"), (ALT, "Alt+"), (SHIFT, "Shift+")] {
            if self.flags & bit != 0 {
                text.push_str(name)
            }
        }
        text.push_str(match self.key {
            Key::Space => "Пробел",
            Key::ArrowUp => "↑",
            Key::ArrowDown => "↓",
            Key::ArrowLeft => "←",
            Key::ArrowRight => "→",
            key => key.symbol_or_name(),
        });
        text
    }
    pub fn verify(self, action: Hotkey) -> Result<(), &'static str> {
        use Key::*;
        let k = self.key;
        let f = self.flags;
        if f > 7 || f & 3 == 3 {
            return Err("Ctrl+Alt может вводить символы через AltGr. Выберите другое сочетание.");
        }
        let name = k.name().as_bytes();
        let function = k
            .name()
            .strip_prefix('F')
            .and_then(|s| s.parse::<u8>().ok())
            .is_some_and(|n| (1..=24).contains(&n));
        let letter = name.len() == 1 && name[0].is_ascii_uppercase();
        if !function && f & 3 == 0 {
            return Err(
                "Добавьте Ctrl или Alt. Функциональные клавиши можно использовать отдельно.",
            );
        }
        if (f == CTRL && matches!(k, A | B | C | I | O | U | V | X | Y | Z))
            || (f == CS && matches!(k, M | N | P | Q | V | X | Z))
            || (f == CTRL && k == K && action != Hotkey::FindDialogs)
        {
            return Err("Сочетание используется редактором сообщений.");
        }
        if f == CTRL && k == L {
            return Err("Ctrl+L оставлено для блокировки окна.");
        }
        if matches!(f, ALT | AS) && matches!(k, F4 | Tab | Space | Escape | Enter)
            || f == CTRL && matches!(k, W | Escape)
            || f == CS && k == Escape
        {
            return Err("Сочетание занято системной командой.");
        }
        let saved = f == CTRL && k == Num0;
        if name.len() == 1 && name[0].is_ascii_digit() && !saved {
            return Err("Цифры оставлены для папок и аккаунтов.");
        }
        if matches!(k, F3 | F10) {
            return Err("Эта клавиша используется для поиска или системного меню.");
        }
        let navigation =
            matches!(k, ArrowUp | ArrowDown | ArrowLeft | ArrowRight) && matches!(f, ALT | AS);
        if !(function
            || letter
            || saved
            || navigation
            || matches!(
                k,
                Comma | Slash | Period | Semicolon | OpenBracket | CloseBracket | Backslash
            )
            || matches!(k, Space | Tab) && matches!(f, CTRL | CS))
        {
            return Err("Используйте букву с Ctrl или Alt либо функциональную клавишу.");
        }
        Ok(())
    }
}

macro_rules! commands{
    ($($name:ident,$group:literal,$title:literal,$mods:expr,$key:ident;)+)=>{
        #[derive(Clone,Copy,Debug,Hash,Eq,PartialEq,Ord,PartialOrd)]
        pub enum Hotkey{$($name,)+}
        impl Hotkey{
            pub const ALL:&'static [Self]=&[$(Self::$name,)+];
            pub fn group(self)->&'static str{match self{$(Self::$name=>$group,)+}}
            pub fn title(self)->&'static str{match self{$(Self::$name=>$title,)+}}
            fn code(self)->&'static str{match self{$(Self::$name=>stringify!($name),)+}}
            pub const fn default_chord(self)->Chord{match self{$(Self::$name=>Chord::new($mods,Key::$key),)+}}
        }
    }
}
commands! {
    Smooth,"Интерфейс","Smooth Scroll",CS,J;
    Avatars,"Интерфейс","Только аватары в списке чатов",CS,E;
    Theme,"Интерфейс","Сменить тему",CS,L;
    Streamer,"Интерфейс","Режим стримера",CS,S;
    Settings,"Интерфейс","Настройки",CTRL,Comma;
    Profiles,"Интерфейс","Аккаунты",CS,A;
    Shortcuts,"Интерфейс","Горячие клавиши",CTRL,Slash;
    FindDialogs,"Поиск","Поиск по чатам",CTRL,K;
    Global,"Поиск","Общий поиск",CS,F;
    FindChat,"Поиск","Поиск в чате",CTRL,F;
    Calendar,"Поиск","Перейти к дате",CTRL,G;
    DeletedCopies,"Поиск","Удалённые сообщения",CS,U;
    Inline,"Поиск","Поиск через бота",CTRL,Space;
    Contact,"Переписка","Новый диалог",CTRL,N;
    QuickEmoji,"Переписка","Панель эмодзи",CTRL,E;
    QuickSticker,"Переписка","Панель стикеров",CTRL,S;
    QuickGif,"Переписка","Панель GIF",CS,G;
    Translate,"Переписка","Перевод чата",CS,T;
    Link,"Переписка","Превью ссылки",CS,K;
    Outbox,"Переписка","Исходящие",CS,O;
    Transfers,"Переписка","Загрузки",CS,D;
    Info,"Переписка","Сведения о чате",CS,H;
    Saved,"Переходы","Избранное",CTRL,Num0;
    Prev,"Переходы","Предыдущий чат",ALT,ArrowUp;
    Next,"Переходы","Следующий чат",ALT,ArrowDown;
    UnreadPrev,"Переходы","Выше к непрочитанным",AS,ArrowUp;
    UnreadNext,"Переходы","Ниже к непрочитанным",AS,ArrowDown;
    Back,"Переходы","К месту чтения",ALT,ArrowLeft;
    Forward,"Переходы","Вперёд по истории",ALT,ArrowRight;
    FolderNext,"Переходы","Следующая папка",CTRL,Tab;
    FolderPrev,"Переходы","Предыдущая папка",CS,Tab;
}
type Raw = BTreeMap<String, String>;

#[derive(Clone, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Raw", into = "Raw")]
pub struct Hotkeys {
    changes: BTreeMap<Hotkey, Option<Chord>>,
}
impl From<Hotkeys> for Raw {
    fn from(map: Hotkeys) -> Self {
        map.changes
            .into_iter()
            .map(|(action, value)| {
                (
                    action.code().to_owned(),
                    value.map(Chord::encode).unwrap_or_default(),
                )
            })
            .collect()
    }
}
impl From<Raw> for Hotkeys {
    fn from(raw: Raw) -> Self {
        let mut out = Self::default();
        for &action in Hotkey::ALL {
            let Some(value) = raw.get(action.code()) else {
                continue;
            };
            if value.is_empty() {
                out.set(action, None)
            } else if let Some(c) = Chord::parse(value)
                && c.verify(action).is_ok()
            {
                out.set(action, Some(c))
            }
        }
        // Profiles created before this command can already use its default.
        // Keep every saved binding and leave just the new action unassigned.
        for action in [
            Hotkey::Avatars,
            Hotkey::QuickEmoji,
            Hotkey::QuickSticker,
            Hotkey::QuickGif,
            Hotkey::DeletedCopies,
        ] {
            if !raw.contains_key(action.code())
                && out
                    .changes
                    .values()
                    .any(|&v| v == Some(action.default_chord()))
            {
                out.set(action, None);
            }
        }
        let mut used = HashSet::new();
        if Hotkey::ALL
            .iter()
            .filter_map(|&a| out.get(a))
            .any(|key| !used.insert(key))
        {
            return Self::default();
        }
        out
    }
}

impl Hotkeys {
    pub fn get(&self, action: Hotkey) -> Option<Chord> {
        self.changes
            .get(&action)
            .copied()
            .unwrap_or_else(|| Some(action.default_chord()))
    }
    fn set(&mut self, action: Hotkey, chord: Option<Chord>) {
        if chord == Some(action.default_chord()) {
            self.changes.remove(&action);
        } else {
            self.changes.insert(action, chord);
        }
    }
    pub fn changed(&self, action: Hotkey) -> bool {
        self.changes.contains_key(&action)
    }
    pub fn count(&self) -> usize {
        self.changes.len()
    }
    /// The default label is already formatted. Most UI frames don't need to allocate.
    pub fn tip(&self, action: Hotkey, normal: &'static str) -> std::borrow::Cow<'static, str> {
        let Some(entry) = self.changes.get(&action) else {
            return normal.into();
        };
        let title = normal.split_once(" · ").map_or(normal, |v| v.0);
        match entry {
            Some(key) => format!("{title} · {}", key.label()).into(),
            None => title.into(),
        }
    }
    pub fn conflict(&self, action: Hotkey, chord: Option<Chord>) -> Option<Hotkey> {
        let c = chord?;
        Hotkey::ALL
            .iter()
            .copied()
            .find(|&other| other != action && self.get(other) == Some(c))
    }
    pub fn validate(
        &self,
        action: Hotkey,
        chord: Option<Chord>,
    ) -> Result<Option<Hotkey>, &'static str> {
        if let Some(c) = chord {
            c.verify(action)?
        }
        let other = self.conflict(action, chord);
        if let (Some(other), Some(previous)) = (other, self.get(action))
            && previous.verify(other).is_err()
        {
            return Err("Обмен невозможен. Сначала снимите занятое сочетание с другой команды.");
        }
        Ok(other)
    }
    pub fn assign(
        &mut self,
        action: Hotkey,
        chord: Option<Chord>,
        swap: bool,
    ) -> Result<(), &'static str> {
        if let Some(other) = self.validate(action, chord)? {
            if !swap {
                return Err("Сочетание уже занято. Подтвердите обмен.");
            }
            self.set(other, self.get(action));
        }
        self.set(action, chord);
        Ok(())
    }
    pub fn take(&self, ctx: &Context, only: Option<Hotkey>) -> Option<Hotkey> {
        ctx.input_mut(|i| {
            let mut found = None;
            let mut suppress_text = false;
            i.events.retain(|e| {
                if std::mem::take(&mut suppress_text) && matches!(e, egui::Event::Text(_)) {
                    return false;
                }
                let egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    repeat,
                    ..
                } = e
                else {
                    return true;
                };
                if found.is_some() {
                    return true;
                }
                let chord = Chord::from_input(*modifiers, *key);
                if chord.flags & 3 == 0
                    && !(chord.key.name().len() >= 2 && chord.key.name().starts_with('F'))
                {
                    return true;
                }
                let Some(action) = Hotkey::ALL
                    .iter()
                    .copied()
                    .find(|&a| only.is_none_or(|k| k == a) && self.get(a) == Some(chord))
                else {
                    return true;
                };
                if !*repeat
                    || matches!(
                        action,
                        Hotkey::Prev | Hotkey::Next | Hotkey::UnreadPrev | Hotkey::UnreadNext
                    )
                {
                    found = Some(action);
                }
                // On Windows winit can emit an extra character after Alt+letter.
                // Preserve unrelated text events in the same frame.
                suppress_text = modifiers.alt
                    && key.symbol_or_name().chars().count() == 1
                    && !matches!(
                        key,
                        Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown
                    );
                false
            });
            found
        })
    }
}

/// Match the modifiers stored on each event, even when Shift has been
/// released before the current frame. AltGr never falls through to Ctrl.
pub fn fixed(ctx: &Context, mods: Modifiers, key: Key) -> bool {
    let expected = Chord::from_input(mods, key);
    ctx.input_mut(|i|{
        let n=i.events.len();
        i.events.retain(|e|!matches!(e,egui::Event::Key{pressed:true,modifiers,key,..} if Chord::from_input(*modifiers,*key)==expected));
        i.events.len()!=n
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use Hotkey::*;
    #[test]
    fn avatars_preserve_an_older_binding_for_the_new_default() {
        let mut raw = Raw::new();
        raw.insert(Smooth.code().into(), Avatars.default_chord().encode());
        raw.insert(Settings.code().into(), String::new());
        let keys = Hotkeys::from(raw);
        assert_eq!(keys.get(Smooth), Some(Avatars.default_chord()));
        assert_eq!(keys.get(Avatars), None);
        assert_eq!(keys.get(Settings), None);
        assert_eq!(
            keys,
            serde_json::from_str(&serde_json::to_string(&keys).unwrap()).unwrap()
        );
    }
    #[test]
    fn saved_chords_win_over_each_new_search_and_media_default() {
        for action in [QuickEmoji, QuickSticker, QuickGif, DeletedCopies] {
            let mut raw = Raw::new();
            raw.insert(Smooth.code().to_owned(), action.default_chord().encode());
            let restored = Hotkeys::from(raw);
            assert_eq!(restored.get(Smooth), Some(action.default_chord()));
            assert_eq!(restored.get(action), None);
            assert_eq!(
                restored,
                serde_json::from_str(&serde_json::to_string(&restored).unwrap()).unwrap()
            );
        }
    }
    #[test]
    fn all_defaults_are_valid_disjoint_and_stable() {
        let mut codes = HashSet::new();
        let mut used = HashSet::new();
        for &a in Hotkey::ALL {
            let c = a.default_chord();
            assert!(codes.insert(a.code()));
            assert!(used.insert(c));
            assert_eq!(c.verify(a), Ok(()), "{a:?}");
            assert_eq!(Chord::parse(&c.encode()), Some(c));
        }
    }
    #[test]
    fn no_silent_replacement_or_clobber_of_editor_shortcuts() {
        let mut keys = Hotkeys::default();
        for key in [
            Chord::new(CTRL, Key::C),
            Chord::new(CTRL, Key::L),
            Chord::new(CTRL, Key::K),
            Chord::new(CTRL, Key::O),
            Chord::new(CS, Key::M),
            Chord::new(CS, Key::Num6),
            Chord::new(ALT, Key::F4),
            Chord::new(ALT | CTRL, Key::J),
            Chord::new(0, Key::F3),
            Chord::new(SHIFT, Key::F10),
            Chord::new(SHIFT, Key::Z),
            Chord::new(0, Key::A),
        ] {
            assert!(keys.assign(Smooth, Some(key), true).is_err(), "{key:?}");
        }
        assert!(
            keys.assign(Smooth, Some(Theme.default_chord()), false)
                .is_err()
        );
        assert!(
            keys.assign(FindDialogs, Some(Theme.default_chord()), true)
                .is_err()
        );
        assert_eq!(keys.count(), 0);
        keys.assign(Smooth, Some(Theme.default_chord()), true)
            .unwrap();
        assert_eq!(keys.get(Theme), Some(Smooth.default_chord()));
        assert_eq!(keys.get(Smooth), Some(Theme.default_chord()));
        assert_eq!(
            keys.tip(Theme, "Сменить тему · Ctrl+Shift+L"),
            "Сменить тему · Ctrl+Shift+J"
        );
        keys.assign(Smooth, Some(Smooth.default_chord()), true)
            .unwrap();
        assert_eq!(keys.count(), 0);
        keys.assign(Theme, None, false).unwrap();
        assert_eq!(
            keys.tip(Theme, "Сменить тему · Ctrl+Shift+L"),
            "Сменить тему"
        );
    }

    #[test]
    fn old_preferences_and_sparse_changes_round_trip() {
        let mut prefs: crate::settings::Prefs =
            serde_json::from_str(r#"{"smooth":false}"#).unwrap();
        assert!(!prefs.smooth);
        assert_eq!(prefs.hotkeys.count(), 0);
        prefs.hotkeys.assign(Theme, None, false).unwrap();
        prefs
            .hotkeys
            .assign(Smooth, Some(Chord::new(0, Key::F8)), false)
            .unwrap();
        prefs
            .hotkeys
            .assign(Back, Some(Forward.default_chord()), true)
            .unwrap();
        let data = serde_json::to_value(&prefs).unwrap();
        assert_eq!(data["hotkeys"]["Theme"], "");
        assert_eq!(data["hotkeys"]["Smooth"], "0:F8");
        assert_eq!(data["hotkeys"].as_object().unwrap().len(), 4);
        let read: crate::settings::Prefs = serde_json::from_value(data).unwrap();
        assert_eq!(read.hotkeys, prefs.hotkeys);
        let invalid: Hotkeys =
            serde_json::from_str(r#"{"Unknown":"1:J","Theme":"4:X","Smooth":"9:Q","Saved":"1:L"}"#)
                .unwrap();
        assert_eq!(invalid.count(), 0);
        let duplicate: Hotkeys = serde_json::from_str(r#"{"Smooth":"5:L"}"#).unwrap();
        assert_eq!(duplicate.count(), 0);
    }
}
