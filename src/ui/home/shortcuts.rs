use super::*;
use crate::settings::{Chord, Hotkeys};

mod panel;

impl Desk {
    pub(super) fn run_hotkey(&mut self, key: Hotkey, ctx: &Context, prefs: &mut Prefs) {
        use Hotkey::*;
        match key {
            Smooth => {
                prefs.smooth = !prefs.smooth;
                if !prefs.smooth {
                    self.viewport.scroll.finish();
                    self.sidebar_scroll.finish();
                    self.forum.finish_scroll();
                    self.find.scroll.finish();
                    self.settings_scroll.finish();
                }
                self.notify(if prefs.smooth {
                    "Smooth Scroll включён"
                } else {
                    "Smooth Scroll выключен"
                });
            }
            Avatars => {
                prefs.avatars_only = !prefs.avatars_only;
                if self.dialog_search_focused(ctx) || !self.sidebar_search.is_empty() {
                    self.end_dialog_search(ctx);
                }
                if self.virtual_width < 740. {
                    self.notify(if prefs.avatars_only {
                        "Аватары появятся в широком окне"
                    } else {
                        "В широком окне появятся названия чатов"
                    });
                }
            }
            Theme => prefs.flip_dark(),
            Streamer => prefs.streamer = !prefs.streamer,
            Settings => self.settings(SettingsPage::Appearance),
            Profiles => self.open_profiles(),
            Shortcuts => self.sheet = Sheet::Shortcuts,
            FindDialogs => self.start_dialog_search(),
            Global => self.open_directory(false),
            FindChat => {
                if self.active.is_some() {
                    self.open_side(Side::Search)
                } else if self.forum.pane_chat().is_some() {
                    if !prefs.streamer {
                        self.start_topic_search();
                    }
                } else {
                    self.start_dialog_search()
                }
            }
            DeletedCopies => self.shortcut_copies(ctx, prefs),
            Calendar => {
                if let Some(id) = self.active {
                    self.open_calendar(id)
                }
            }
            Inline => {
                if let Some(id) = self.active {
                    self.open_inline(id, prefs)
                }
            }
            Contact => self.open_contacts(),
            QuickEmoji | QuickSticker | QuickGif => self.shortcut_picker(key, prefs),
            Translate => {
                if let Some(id) = self.active {
                    self.open_translation_settings(id, prefs)
                }
            }
            Link => self.open_link_options(prefs),
            Transfers => self.sheet = Sheet::Transfers,
            Outbox => self.sheet = Sheet::Outbox,
            Info => self.open_side(if self.side == Side::Info {
                Side::None
            } else {
                Side::Info
            }),
            Saved => {
                self.ranking.return_chat = None;
                self.select(self.me);
            }
            Prev | Next | UnreadPrev | UnreadNext => {
                let up = matches!(key, Prev | UnreadPrev);
                let unread = matches!(key, UnreadPrev | UnreadNext);
                if let Some(chat) = self.forum.pane_chat() {
                    self.browse_topics(chat, up, unread, ctx)
                } else {
                    self.browse_dialogs(up, unread, prefs.smooth)
                }
            }
            Back | Forward => self.move_in_history(key == Forward),
            FolderNext | FolderPrev => self.cycle_folder(key == FolderNext),
        }
        ctx.request_repaint()
    }
}

#[derive(Default)]
pub(super) struct Editor {
    query: String,
    capture: Option<Capture>,
    reset: bool,
    reveal: Option<Hotkey>,
    top: bool,
}

#[derive(Clone, Copy)]
struct Capture {
    action: Hotkey,
    // Outer None means the editor is listening. Inner None disables the command.
    proposed: Option<Option<Chord>>,
    apply: bool,
    clipboard: bool,
}

impl Editor {
    pub(super) fn open(&mut self, action: Hotkey) {
        self.capture = Some(Capture {
            action,
            proposed: None,
            apply: false,
            clipboard: false,
        });
        self.reset = false;
    }
    pub(super) fn clear(&mut self) {
        if self.capture.is_some()
            || self.reset
            || !self.query.is_empty()
            || self.reveal.is_some()
            || self.top
        {
            *self = Self::default();
        }
    }
    pub(super) fn back(&mut self) -> bool {
        if let Some(c) = self.capture.take() {
            self.reveal = Some(c.action);
        } else if !std::mem::take(&mut self.reset) {
            return false;
        }
        true
    }
    // Called before any text field is drawn, only while editing a command.
    pub(super) fn read(&mut self, ctx: &Context) {
        let Some(c) = &mut self.capture else { return };
        ctx.input_mut(|i| {
            if !i.focused {
                return;
            }
            i.events.retain(|event| match event {
                egui::Event::Key {
                    pressed: true,
                    repeat,
                    key,
                    modifiers,
                    ..
                } => {
                    if *key == Key::Escape {
                        return true;
                    }
                    if !*repeat {
                        c.clipboard = false;
                        match *key {
                            Key::Enter if modifiers.is_none() => c.apply = true,
                            Key::Backspace | Key::Delete if modifiers.is_none() => {
                                c.proposed = Some(None)
                            }
                            _ => c.proposed = Some(Some(Chord::from_input(*modifiers, *key))),
                        }
                    }
                    false
                }
                egui::Event::Text(_) => false,
                egui::Event::Copy
                | egui::Event::Paste(_)
                | egui::Event::PasteImage(_)
                | egui::Event::Cut => {
                    c.clipboard = true;
                    c.proposed = None;
                    false
                }
                _ => true,
            });
        })
    }
    pub(super) fn demo(&mut self, collision: bool) {
        self.open(Hotkey::Smooth);
        if collision && let Some(c) = self.capture.as_mut() {
            c.proposed = Some(Some(Hotkey::Theme.default_chord()))
        }
    }
}

const FIXED: &[(&str, &str)] = &[
    ("Результаты поиска", "↑ ↓ и Enter"),
    ("Все чаты", "Ctrl+1"),
    ("Папки", "Ctrl+2…9"),
    ("Профиль по номеру", "Ctrl+Shift+1…6"),
    ("Заблокировать окно", "Ctrl+L"),
    ("Поиск в настройках", "Ctrl+F"),
    ("Результаты в чате", "F3 / Shift+F3"),
    ("Прокрутка", "PgUp / PgDn"),
    ("Начало или конец", "Ctrl+Home / End"),
    ("Полужирный, курсив", "Ctrl+B / I"),
    ("Подчеркнуть", "Ctrl+U"),
    ("Зачеркнуть", "Ctrl+Shift+X"),
    ("Ссылка в выделении", "Ctrl+K"),
    ("Моноширинный", "Ctrl+Shift+M"),
    ("Спойлер", "Ctrl+Shift+P"),
    ("Цитата", "Ctrl+Shift+Q"),
    ("Снять оформление", "Ctrl+Shift+N"),
    ("Отмена и повтор", "Ctrl+Z / Y"),
    ("Вложение в редакторе", "Ctrl+O"),
    ("Выбор сообщения", "Ctrl + клик"),
    ("Выбор диапазона", "Shift + клик"),
    ("Копировать выбранное", "Ctrl+C"),
    ("Удаление с подтверждением", "Del"),
    ("Закрыть панель", "Esc"),
];

fn normalize(text: &str) -> String {
    text.to_lowercase()
        .replace(['+', ' ', '\t'], "")
        .replace('ё', "е")
}

fn label(chord: Option<Chord>) -> String {
    chord.map_or_else(|| "Не задано".to_owned(), Chord::label)
}
