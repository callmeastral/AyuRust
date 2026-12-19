//! A keyboard choice is tied to the exact result shown under the highlight.
//! A page replacement or a fresh query must never redirect Enter to another result.
use super::*;
use crate::telegram::GifKey;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Item {
    Emoji(usize),
    Pack(i64),
    Media(GifKey),
}
#[derive(Default)]
pub(super) struct Keys {
    pub(super) focus: bool,
    field: Option<Id>,
    selected: Option<(usize, Item)>,
    movement: Option<Key>,
    activate: Option<bool>,
}

impl Keys {
    pub(super) fn bind(&mut self, input: &Response) {
        self.field = Some(input.id);
        if std::mem::take(&mut self.focus) {
            input.request_focus();
        }
        if input.changed() || input.clicked() {
            self.clear();
        }
    }
    pub(super) fn clear(&mut self) {
        self.selected = None;
        self.movement = None;
        self.activate = None;
    }
    pub(super) fn wants_page(&self, items: &[StickerItem], cols: usize) -> bool {
        matches!(self.movement, Some(Key::ArrowDown | Key::PageDown))
            && self.selected.is_some_and(|(i, key)| {
                i + cols >= items.len() && items.get(i).is_some_and(|v| key == Item::Media(v.key()))
            })
    }
    pub(super) fn index(&self) -> Option<usize> {
        self.selected.map(|(at, _)| at)
    }
    pub(super) fn read(&mut self, ctx: &Context, emoji: bool, current: bool) {
        self.activate = None;
        self.movement = None;
        if !self.field.is_some_and(|id| ctx.memory(|m| m.has_focus(id))) {
            self.clear();
            return;
        }
        ctx.input_mut(|i| {
            if !i.focused || i.pointer.any_down() || i.pointer.any_released() {
                self.clear();
                return;
            }
            let editing = i.events.iter().any(|e| {
                matches!(
                    e,
                    Event::Text(_)
                        | Event::Paste(_)
                        | Event::Cut
                        | Event::Ime(_)
                        | Event::Key {
                            key: Key::Backspace | Key::Delete,
                            pressed: true,
                            ..
                        }
                )
            });
            let selected = self.selected.is_some();
            i.events.retain(|event| {
                let Event::Key {
                    key,
                    modifiers,
                    pressed: true,
                    repeat,
                    ..
                } = event
                else {
                    return true;
                };
                if *key == Key::Enter && *repeat {
                    return false;
                }
                if editing {
                    return true;
                }
                let plain = modifiers.is_none();
                match key {
                    Key::ArrowUp | Key::ArrowDown | Key::PageUp | Key::PageDown if plain => {
                        if current {
                            self.movement = Some(*key);
                        }
                        false
                    }
                    Key::ArrowLeft | Key::ArrowRight | Key::Home | Key::End
                        if plain && selected =>
                    {
                        if current {
                            self.movement = Some(*key);
                        }
                        false
                    }
                    Key::Enter if current && (plain || *modifiers == Modifiers::SHIFT) => {
                        if selected || emoji {
                            self.activate = Some(modifiers.shift);
                        } else {
                            self.movement = Some(Key::Home);
                        }
                        false
                    }
                    _ => true,
                }
            });
        });
    }
    pub(super) fn prepare_tone_matrix(&mut self) {
        if self.movement == Some(Key::ArrowDown) && self.index() == Some(0) {
            self.movement = Some(Key::ArrowRight);
        }
    }
    pub(super) fn choose(
        &mut self,
        len: usize,
        cols: usize,
        page: usize,
        key: impl Fn(usize) -> Item,
    ) -> Option<(usize, bool)> {
        if len == 0
            || self
                .selected
                .is_some_and(|(i, id)| i >= len || key(i) != id)
        {
            self.clear();
            return None;
        }
        if let Some(movement) = self.movement.take() {
            let last = len - 1;
            let page = page.max(1) * cols;
            let i = match (self.index(), movement) {
                (_, Key::Home) => 0,
                (_, Key::End) => last,
                (None, Key::ArrowUp | Key::PageUp) => last,
                (None, _) => 0,
                (Some(i), Key::ArrowUp) => i.saturating_sub(cols),
                (Some(i), Key::ArrowDown) => (i + cols).min(last),
                (Some(i), Key::PageUp) => i.saturating_sub(page),
                (Some(i), Key::PageDown) => (i + page).min(last),
                (Some(i), Key::ArrowLeft) => i.saturating_sub(1),
                (Some(i), _) => (i + 1).min(last),
            };
            self.selected = Some((i, key(i)));
            self.activate = None;
            return None;
        }
        self.activate
            .take()
            .map(|review| (self.index().unwrap_or(0), review))
    }
    pub(super) fn reveal(
        &self,
        scroll: &mut Scroll,
        cols: usize,
        h: f32,
        view: Rect,
        smooth: bool,
    ) {
        if let Some(i) = self.index() {
            scroll.reveal_row(i / cols, h.into(), view.height().into(), smooth);
        }
    }
    pub(super) fn paint(&self, p: &Painter, i: usize, r: Rect, t: Theme) {
        if self.index() == Some(i) {
            p.rect_stroke(
                r.shrink(1.),
                10,
                Stroke::new(1.75, t.accent),
                StrokeKind::Inside,
            );
        }
    }
}
impl Picker {
    #[cfg(test)]
    pub(in crate::ui::home) fn highlighted(&self) -> Option<usize> {
        self.keys.index()
    }
}
impl Desk {
    pub(in crate::ui::home) fn shortcut_picker(&mut self, key: Hotkey, prefs: &Prefs) {
        let tab = match key {
            Hotkey::QuickEmoji => Tab::Emoji,
            Hotkey::QuickSticker => Tab::Stickers,
            Hotkey::QuickGif => Tab::Gifs,
            _ => return,
        };
        if self.obscured
            || self.sheet.open()
            || !self.selected.is_empty()
            || self.ranking.return_chat.is_some()
            || self.active.is_none_or(|id| !self.thread_writable(id))
            || self.virtual_width < 740. && self.side != Side::None
        {
            return;
        }
        if !prefs.show_emojis {
            self.notify("Сначала включите панель эмодзи в настройках");
            return;
        }
        if tab != Tab::Emoji && (prefs.streamer || self.draft.edit.is_some()) {
            return;
        }
        if self.emoji_open && self.picker.tab == tab && !self.picker.hover.automatic() {
            self.emoji_open = false;
            self.focus_composer = true;
            return;
        }
        self.focus_composer = false;
        self.focus_search = false;
        self.picker.tab = tab;
        self.show_picker(prefs);
        self.picker.keys.focus = true;
    }
}
