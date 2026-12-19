//! Keep a short-lived cursor by chat and message id. Neither the search text
//! nor a snapshot of the results is needed to return to the same row.
use super::*;

pub(super) const HEIGHT: f32 = 93.;
type Row = (ChatId, MsgId);
type Match<'a> = (&'a CopyText, usize);

#[derive(Default)]
pub(super) struct Navigation {
    pub(super) selected: Option<Row>,
    pub(super) offset: f32,
    last_index: Option<usize>,
    reveal: bool,
}

pub(super) fn read_key(ctx: &Context, field: Id) -> Option<Key> {
    if ctx.current_pass_index() != 0 || Popup::is_any_open(ctx) {
        return None;
    }
    let focus = ctx.memory(|m| m.focused());
    if focus.is_some_and(|id| id != field) {
        return None;
    }
    let editing = focus == Some(field);
    ctx.input_mut(|i| {
        if !i.focused || i.pointer.any_pressed() {
            return None;
        }
        let changing = i.events.iter().any(|e| {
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
        let mut pressed = None;
        i.events.retain(|event| {
            let Event::Key {
                key,
                pressed: true,
                repeat,
                modifiers,
                ..
            } = event
            else {
                return true;
            };
            if !modifiers.is_none()
                || !matches!(
                    *key,
                    Key::ArrowUp
                        | Key::ArrowDown
                        | Key::Home
                        | Key::End
                        | Key::PageDown
                        | Key::PageUp
                        | Key::Enter
                )
                || (editing && matches!(*key, Key::Home | Key::End))
            {
                return true;
            }
            if changing {
                // Do not let a paste and Enter open the previous search result.
                return *key != Key::Enter;
            }
            if !*repeat || *key != Key::Enter {
                pressed.get_or_insert(*key);
            }
            false
        });
        pressed
    })
}

impl Navigation {
    pub(super) fn select(&mut self, v: &CopyText, index: usize) {
        self.selected = Some((v.chat, v.id));
        self.last_index = Some(index);
        self.reveal = true;
    }
    pub(super) fn ordinal(&self, rows: &[Match<'_>]) -> Option<usize> {
        let idx = self.last_index?;
        let v = rows.get(idx)?.0;
        (self.selected == Some((v.chat, v.id))).then_some(idx + 1)
    }

    /// Manual scrolling should not leave an invisible Enter target. During a
    /// rescan keep the row id, even if it has not been visited yet.
    pub(super) fn scrolled(
        &mut self,
        rows: &[Match<'_>],
        offset: f32,
        viewport: f32,
        spacing: f32,
        pending: bool,
    ) {
        if !pending
            && (offset - self.offset).abs() > 0.1
            && !self.reveal
            && let Some(n) = self.ordinal(rows)
        {
            let y = (n - 1) as f32 * (HEIGHT + spacing) - offset;
            if y + HEIGHT <= 0. || y >= viewport {
                self.selected = None;
                self.last_index = None;
            }
        }
        self.offset = offset;
    }

    pub(super) fn navigate(
        &mut self,
        rows: &[Match<'_>],
        key: Option<Key>,
        viewport: f32,
        spacing: f32,
        pending: bool,
    ) -> Option<Row> {
        let count = rows.len();
        if count == 0 {
            return None;
        }
        let step = HEIGHT + spacing;
        let page = ((viewport + spacing) / step).floor().max(1.) as usize;
        let first = ((self.offset / step).round() as usize).min(count - 1);
        let selected = self
            .selected
            .and_then(|key| rows.iter().position(|(v, _)| (v.chat, v.id) == key));
        if key == Some(Key::Enter) {
            // Incomplete results can still reorder. A vanished or newly hidden
            // row must never make the same keystroke open a different message.
            if pending || self.selected.is_some() && selected.is_none() {
                return None;
            }
            let index = selected.unwrap_or(first);
            self.select(rows[index].0, index);
            return self.selected;
        }
        let index = match key {
            Some(Key::Home) => 0,
            Some(Key::End) => count - 1,
            Some(Key::ArrowDown) => selected.map_or(first, |i| (i + 1).min(count - 1)),
            Some(Key::ArrowUp) => selected.map_or_else(
                || if first == 0 { count - 1 } else { first },
                |i| i.saturating_sub(1),
            ),
            Some(Key::PageDown) => selected
                .map_or(first + page - 1, |i| i + page)
                .min(count - 1),
            Some(Key::PageUp) => selected.unwrap_or(first).saturating_sub(page),
            _ => {
                let index = selected?;
                if !self.reveal && self.last_index == Some(index) {
                    return None;
                }
                index
            }
        };
        self.select(rows[index].0, index);
        let top = index as f32 * step;
        self.offset = self
            .offset
            .clamp((top + HEIGHT - viewport).clamp(0., top), top);
        self.reveal = false;
        None
    }
}
