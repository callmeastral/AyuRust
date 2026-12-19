use super::*;
use eframe::egui::text::{CCursor, CCursorRange, CharIndex};

struct Entry<'a> {
    raw: &'a mut String,
    limit: usize,
    error: Option<&'static str>,
}

impl TextBuffer for Entry<'_> {
    fn is_mutable(&self) -> bool {
        true
    }
    fn as_str(&self) -> &str {
        self.raw
    }
    fn type_id(&self) -> std::any::TypeId {
        std::any::TypeId::of::<Entry<'static>>()
    }
    fn insert_text(&mut self, s: &str, at: CharIndex) -> usize {
        let mut normalized = Zeroizing::new(String::new());
        for c in s.chars() {
            if c.is_whitespace() || matches!(c, '-' | '–' | '‑' | '‒' | '—') {
                continue;
            }
            if !c.is_ascii_alphanumeric() {
                self.error = Some("Вставьте только код, без текста сообщения");
                return 0;
            }
            normalized.push(c);
            if normalized.len() > self.limit {
                self.error = Some("Проверьте длину кода");
                return 0;
            }
        }
        let index = self.byte_index_from_char_index(at).0;
        if normalized.len() == self.limit && self.raw.len() + normalized.len() > self.limit {
            self.raw.zeroize();
            self.raw.push_str(&normalized);
        } else if self.raw.len() + normalized.len() <= self.limit {
            self.raw.insert_str(index, &normalized);
        } else {
            self.error = Some("Проверьте длину кода");
            return 0;
        }
        normalized.len()
    }
    fn delete_char_range(&mut self, range: std::ops::Range<CharIndex>) {
        let start = self.byte_index_from_char_index(range.start).0;
        let end = self.byte_index_from_char_index(range.end).0;
        self.raw.replace_range(start..end, "");
    }
}

/// One keyboard target, including paste, selection and Backspace. Display only
/// circles over the entry, so the underlying text never reaches the painter.
pub(super) fn row(
    ui: &mut Ui,
    r: Rect,
    value: &mut String,
    n: usize,
    t: Theme,
    error: &mut String,
) -> Response {
    let id = ui.scope_id().with("verification");
    let mut entry = Entry {
        raw: value,
        limit: n,
        error: None,
    };
    let resp = {
        let mut u = child(ui, "verification-keys", r);
        u.set_opacity(0.);
        u.add_sized(
            r.size(),
            TextEdit::singleline(&mut entry)
                .password(true)
                .id(id)
                .font(normal(16.))
                .frame(Frame::NONE)
                .margin(0.)
                .desired_width(r.width()),
        )
    };
    if resp.changed() {
        error.clear();
    }
    if let Some(why) = entry.error {
        *error = why.into();
    }
    let len = entry.raw.len().min(n);
    let gap = if n > 7 { 6. } else { 10. };
    let w = ((r.width() - gap * (n - 1) as f32) / n as f32).min(65.);
    let start = r.center().x - (n as f32 * (w + gap) - gap) * 0.5;
    let mut state = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
    let mut cursor = state
        .cursor
        .char_range()
        .unwrap_or_else(|| CCursorRange::one(CCursor::new(len)));
    if let Some(point) = resp
        .interact_pointer_pos()
        .filter(|_| resp.clicked() && !resp.double_clicked())
    {
        let at = (((point.x - start + gap / 2.) / (w + gap)).round() as usize).min(len);
        cursor = CCursorRange::one(CCursor::new(at));
        state.cursor.set_char_range(Some(cursor));
    }
    if resp.double_clicked() {
        cursor = CCursorRange::select_all_str(entry.raw);
        state.cursor.set_char_range(Some(cursor));
    }
    let selected = cursor.as_sorted_char_range();
    let p = ui.painter();
    for i in 0..n {
        let cell = xy(start + (w + gap) * i as f32, r.top(), w, r.height());
        let marked = i >= selected.start.0 && i < selected.end.0;
        let active = resp.has_focus()
            && (marked || cursor.is_empty() && cursor.primary.index.0.min(n - 1) == i);
        let edge = if active {
            t.accent
        } else if !error.is_empty() {
            t.red
        } else {
            t.border
        };
        let fill = if marked { t.selected } else { t.surface };
        soft_rect(p, cell, 11, fill, edge);
        if i < len {
            p.circle_filled(cell.center(), 4.6, t.text);
        }
        if active && !marked && len < n {
            let c = cell.center() - vec2(if i < len { w * 0.31 } else { 0. }, 0.);
            p.vline(c.x, c.y - 10. ..=c.y + 10., Stroke::new(1.6, t.accent));
        }
    }
    state.clear_undoer();
    TextEdit::store_state(ui.ctx(), id, state);
    resp
}
