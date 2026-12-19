//! The optional right column reuses the popup's selection, scroll position,
//! document cache and send checks. Its bounds are recomputed after the chat
//! list and inspector, never from the OS window size.
use super::*;

const MIN_CHAT: f32 = 432.;
const MIN_COLUMN: f32 = 340.;
const MAX_COLUMN: f32 = 388.;

impl Desk {
    pub(in crate::ui::home) fn picker_popup(&self) -> bool {
        self.emoji_open && self.emoji_dock.is_none()
    }

    pub(in crate::ui::home) fn reserve_picker(&mut self, main: &mut Rect, prefs: &Prefs) {
        self.emoji_dock = None;
        self.picker.can_dock = self.side == Side::None
            && main.width() >= MIN_CHAT + MIN_COLUMN
            && main.height() >= 350.
            && !prefs.streamer
            && !self.obscured
            && !self.sheet.open()
            && self.selected.is_empty()
            && self.draft.edit.is_none();
        if !self.emoji_open || !self.picker.dock {
            return;
        }
        if !self.picker_current()
            || self.side != Side::None
            || prefs.streamer
            || self.draft.edit.is_some()
        {
            self.emoji_open = false;
            return;
        }
        // With less space keep the same tab and query in the floating panel.
        if !self.picker.can_dock {
            return;
        }
        let width = (main.width() - MIN_CHAT).min(MAX_COLUMN);
        let column = xy(main.right() - width, main.top(), width, main.height());
        main.max.x = column.left();
        self.emoji_dock = Some(column);
    }

    pub(in crate::ui::home) fn draw_picker_column(&mut self, ui: &mut Ui, t: Theme, prefs: &Prefs) {
        let Some(r) = self.emoji_dock else {
            return;
        };
        let mut column = child(ui, "picker-column", r);
        column.painter().rect_filled(r, 0, t.panel);
        column
            .painter()
            .vline(r.left(), r.y_range(), Stroke::new(1., t.border));
        // The conversation may have opened a dialog, switched topics,
        // selected messages or revoked posting rights during this frame.
        if !self.emoji_open
            || prefs.streamer
            || !self.picker_current()
            || self.draft.edit.is_some()
            || self.side != Side::None
        {
            self.emoji_open = false;
            ui.ctx().request_repaint();
            return;
        }
        let mut picker = std::mem::take(&mut self.picker);
        picker.render(self, &mut column, r, t, prefs);
        self.picker = picker;
    }

    fn picker_current(&self) -> bool {
        !self.sheet.open() && self.picker_target_current()
    }

    pub(super) fn picker_target_current(&self) -> bool {
        !self.obscured
            && self.selected.is_empty()
            && self.ranking.return_chat.is_none()
            && self.active.is_some_and(|chat| {
                self.thread_writable(chat)
                    && self.picker.target
                        == Some((chat, self.threads.current.as_ref().map(|v| v.top)))
            })
    }
}

impl Picker {
    #[cfg(test)]
    pub(in crate::ui::home) fn scrolled(&self) -> f64 {
        self.scroll.offset()
    }

    pub(super) fn column_toggle(&mut self, ui: &Ui, r: Rect, cy: f32, t: Theme) -> bool {
        if !self.can_dock {
            return false;
        }
        let (glyph, tip) = if self.dock {
            (Icon::UndockRight, "Вернуть к полю ввода")
        } else {
            (Icon::DockRight, "Закрепить справа от переписки")
        };
        if !icon_button(ui, "quick-dock", pos2(r.right() - 98., cy), glyph, tip, t).clicked() {
            return false;
        }
        self.hover.pin();
        self.keys.clear();
        self.dock = !self.dock;
        ui.ctx().request_repaint();
        true
    }
}
