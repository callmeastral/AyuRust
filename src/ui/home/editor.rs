use super::*;
use EntityType as T;
use egui::text::{CCursor, CCursorRange, CharIndex, LayoutJob};
use std::ops::Range;

impl TextBuffer for Draft {
    fn is_mutable(&self) -> bool {
        true
    }
    fn as_str(&self) -> &str {
        &self.text
    }
    fn type_id(&self) -> std::any::TypeId {
        std::any::TypeId::of::<Self>()
    }
    fn insert_text(&mut self, text: &str, at: CharIndex) -> usize {
        let start = self.byte_index_from_char_index(at).0;
        self.edit_text(start..start, text);
        text.chars().count()
    }
    fn delete_char_range(&mut self, range: Range<CharIndex>) {
        let start = self.byte_index_from_char_index(range.start).0;
        let end = self.byte_index_from_char_index(range.end).0;
        self.edit_text(start..end, "");
    }
}

#[derive(Clone, Default)]
struct Snapshot {
    text: String,
    spans: Vec<Entity>,
    cursor: Option<CCursorRange>,
}
impl Snapshot {
    fn of(d: &Draft, cursor: Option<CCursorRange>) -> Self {
        Self {
            text: d.text.clone(),
            spans: d.entities.clone(),
            cursor,
        }
    }
    fn matches(&self, d: &Draft) -> bool {
        self.text == d.text && self.spans == d.entities
    }
}
#[derive(Default)]
pub(super) struct Editor {
    id: Option<Id>,
    current: Snapshot,
    past: VecDeque<Snapshot>,
    future: Vec<Snapshot>,
    typing: Option<Instant>,
    pub range: Option<Range<usize>>,
    url: String,
    link_focus: bool,
    pub select_demo: bool,
    // Store geometry in text-local space so wheel movements never count as reflow.
    caret_layout: Option<(Vec2, Vec2, Rect)>,
    #[cfg(test)]
    pub caret_screen: Option<(Rect, Rect)>,
}
fn range_for(d: &Draft, cursor: CCursorRange) -> Range<usize> {
    let r = cursor.as_sorted_char_range();
    d.byte_index_from_char_index(r.start).0..d.byte_index_from_char_index(r.end).0
}
fn load_cursor(ctx: &Context, id: Id) -> Option<CCursorRange> {
    TextEdit::load_state(ctx, id)?.cursor.char_range()
}
fn store_cursor(ctx: &Context, id: Id, cursor: Option<CCursorRange>) {
    let mut state = TextEdit::load_state(ctx, id).unwrap_or_default();
    state.cursor.set_char_range(cursor);
    state.clear_undoer();
    TextEdit::store_state(ctx, id, state);
}
impl Editor {
    pub fn bind(&mut self, d: &Draft, ctx: &Context, id: Id) {
        if self.id != Some(id) || !self.current.matches(d) {
            if let Some(old) = self.id.filter(|old| *old != id) {
                store_cursor(ctx, old, None);
            }
            let cursor = if self.select_demo {
                CCursorRange::select_all_str(&d.text)
            } else {
                CCursorRange::one(CCursor::end_of_str(&d.text))
            };
            *self = Self {
                current: Snapshot::of(d, Some(cursor)),
                id: Some(id),
                ..Default::default()
            };
            store_cursor(ctx, id, Some(cursor));
        }
    }
    pub fn keep_visible(&mut self, ui: &Ui, entry: Rect, out: &egui::text_edit::TextEditOutput) {
        let Some(selection) = out
            .cursor_range
            .or_else(|| out.state.cursor.range(&out.galley))
            .or(self.current.cursor)
        else {
            self.caret_layout = None;
            return;
        };
        let caret = out.galley.pos_from_cursor(selection.primary);
        let layout = (entry.size(), out.galley.size(), caret);
        let screen = caret.translate(out.galley_pos.to_vec2());
        #[cfg(test)]
        {
            self.caret_screen = Some((entry, screen));
        }
        if self.caret_layout.replace(layout) != Some(layout) && out.galley.size().y > entry.height()
        {
            ui.scroll_to_rect_animation(screen, None, egui::style::ScrollAnimation::none());
        }
    }
    fn remember(&mut self, d: &Draft, cursor: Option<CCursorRange>, typing: bool) {
        if !self.current.matches(d) {
            let merge = typing
                && self
                    .typing
                    .is_some_and(|t| t.elapsed() < Duration::from_millis(620))
                && self.current.cursor.is_none_or(|s| s.is_empty())
                && !d.text.is_empty()
                && !self.current.text.is_empty();
            let old = std::mem::replace(&mut self.current, Snapshot::of(d, cursor));
            if !merge {
                if self.past.len() == 36 {
                    self.past.pop_front();
                }
                self.past.push_back(old);
            }
            self.typing = typing.then(Instant::now);
            self.future.clear();
        } else {
            if self.current.cursor != cursor {
                self.typing = None;
            }
            self.current.cursor = cursor;
        }
    }
    fn undo(&mut self, ctx: &Context, d: &mut Draft, redo: bool) -> bool {
        let Some(id) = self.id else {
            return false;
        };
        if !self.current.matches(d) {
            return false;
        }
        let Some(s) = (if redo {
            self.future.pop()
        } else {
            self.past.pop_back()
        }) else {
            return false;
        };
        let old = std::mem::replace(&mut self.current, s);
        if redo {
            self.past.push_back(old);
        } else {
            self.future.push(old);
        }
        self.typing = None;
        d.text.clone_from(&self.current.text);
        d.entities.clone_from(&self.current.spans);
        store_cursor(ctx, id, self.current.cursor);
        self.range = self
            .current
            .cursor
            .map(|c| range_for(d, c))
            .filter(|r| !r.is_empty());
        true
    }
    pub fn finish(&mut self, d: &Draft, ctx: &Context, id: Id, changed: bool, keep: bool) {
        // egui collapses a selection as soon as focus moves to a toolbar or
        // modal field. Keep it until the style/link action has completed.
        let cursor = if keep && !changed {
            store_cursor(ctx, id, self.current.cursor);
            self.current.cursor
        } else {
            load_cursor(ctx, id)
        };
        self.remember(d, cursor, changed);
        let old = self.range.take();
        if keep || ctx.memory(|m| m.has_focus(id)) {
            self.range = cursor.map(|s| range_for(d, s)).filter(|r| !r.is_empty());
        }
        if old != self.range {
            ctx.request_repaint();
        }
        if changed {
            store_cursor(ctx, id, cursor);
        }
    }
    pub fn reset(&mut self, ctx: &Context) {
        if let Some(id) = self.id {
            store_cursor(ctx, id, None);
        }
        *self = Self::default();
    }
    pub fn show(&self, d: &Draft, prefs: &Prefs) -> bool {
        prefs.format_bar && !prefs.streamer && self.range.is_some() && self.current.matches(d)
    }
    pub(super) fn caret(&self, d: &Draft) -> Option<usize> {
        if !self.current.matches(d) {
            return None;
        }
        self.current
            .cursor
            .filter(CCursorRange::is_empty)
            .map(|c| range_for(d, c).start)
    }
    pub(super) fn substitute(
        &mut self,
        d: &mut Draft,
        ctx: &Context,
        range: Range<usize>,
        s: &str,
        user: Option<ChatId>,
    ) {
        self.replace_span(d, ctx, range, s, user.map(T::Mention));
    }
    fn replace_span(
        &mut self,
        d: &mut Draft,
        ctx: &Context,
        range: Range<usize>,
        s: &str,
        kind: Option<T>,
    ) -> bool {
        if d.text.get(range.clone()).is_none()
            || d.text.len() - range.len() + s.len() > 32768
            || d.text[..range.start].chars().count()
                + d.text[range.end..].chars().count()
                + s.chars().count()
                > 8192
        {
            return false;
        }
        let at = d.text[..range.start].chars().count() + s.chars().count();
        let start = range.start;
        d.edit_text(range, s);
        if let Some(kind) = kind {
            d.entities.push(Entity {
                start,
                end: start + s.trim_end().len(),
                kind,
            });
        }
        let caret = Some(CCursorRange::one(CCursor::new(at)));
        self.remember(d, caret, false);
        self.range = None;
        if let Some(id) = self.id {
            store_cursor(ctx, id, caret);
        }
        true
    }
    pub(super) fn insert_custom(
        &mut self,
        d: &mut Draft,
        ctx: &Context,
        doc: &crate::telegram::EmojiDoc,
        limit: usize,
    ) -> Result<(), &'static str> {
        use unicode_segmentation::UnicodeSegmentation;
        if doc.id == 0
            || doc.alt.graphemes(true).count() != 1
            || doc.alt.len() > 96
            || doc.alt.chars().any(char::is_control)
        {
            return Err("Не удалось вставить этот эмодзи");
        }
        let cursor = self.current.cursor.filter(|_| self.current.matches(d));
        let range = cursor.map_or(d.text.len()..d.text.len(), |c| range_for(d, c));
        let remaining = d
            .entities
            .iter()
            .filter(|e| {
                matches!(e.kind, T::CustomEmoji(_))
                    && (e.end <= range.start || e.start >= range.end)
            })
            .count();
        if remaining >= limit {
            return Err("Достигнут лимит эмодзи в сообщении");
        }
        if !self.replace_span(d, ctx, range, &doc.alt, Some(T::CustomEmoji(doc.id))) {
            return Err("Сообщение слишком длинное");
        }
        Ok(())
    }
    pub fn insert_emoji(&mut self, d: &mut Draft, ctx: &Context, s: &str) {
        let cursor = self.current.cursor.filter(|_| self.current.matches(d));
        let range = cursor.map_or(d.text.len()..d.text.len(), |c| range_for(d, c));
        self.substitute(d, ctx, range, s, None);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Style {
    Bold,
    Italic,
    Underline,
    Strike,
    Code,
    Spoiler,
    Link,
    Quote,
    Clear,
}
use self::Style::{Bold, Clear, Code, Italic, Link, Quote, Spoiler, Strike, Underline};
impl Style {
    fn entity(self) -> Option<T> {
        Some(match self {
            Bold => T::Bold,
            Italic => T::Italic,
            Underline => T::Underline,
            Strike => T::Strike,
            Code => T::Code,
            Spoiler => T::Spoiler,
            Link => T::Link(String::new()),
            Quote => T::Quote,
            Clear => return None,
        })
    }
    fn tip(self) -> &'static str {
        match self {
            Bold => "Полужирный · Ctrl+B",
            Italic => "Курсив · Ctrl+I",
            Underline => "Подчеркнуть · Ctrl+U",
            Strike => "Зачеркнуть · Ctrl+Shift+X",
            Code => "Моноширинный · Ctrl+Shift+M",
            Spoiler => "Спойлер · Ctrl+Shift+P",
            Link => "Вставить ссылку · Ctrl+K",
            Quote => "Цитата · Ctrl+Shift+Q",
            Clear => "Снять форматирование · Ctrl+Shift+N",
        }
    }
    fn glyph(self) -> &'static str {
        match self {
            Bold => "B",
            Italic => "I",
            Underline => "U",
            Strike => "S",
            Clear => "Tx",
            _ => "",
        }
    }
}

pub(super) fn layout(
    ui: &Ui,
    raw: &str,
    entities: &[Entity],
    letters: fonts::Letters<'_>,
    width: f32,
    t: Theme,
) -> std::sync::Arc<Galley> {
    compose_layout(ui, raw, entities, letters, width, t, None)
}
pub(super) fn compose_layout(
    ui: &Ui,
    raw: &str,
    entities: &[Entity],
    letters: fonts::Letters<'_>,
    width: f32,
    t: Theme,
    mut inline: Option<&mut Vec<super::rich::InlineEmoji>>,
) -> std::sync::Arc<Galley> {
    use unicode_segmentation::UnicodeSegmentation;
    if let Some(v) = inline.as_mut() {
        v.clear();
    }
    let mut chars = 0;
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    job.wrap.break_anywhere = false;
    if raw.is_empty() {
        // An empty job would lose the chosen font and the line height of the caret.
        job.append("", 0., letters.format(t.text));
        return ui.fonts_mut(|f| f.layout_job(job));
    }
    let mut cuts = vec![0, raw.len()];
    for s in entities {
        if raw.get(s.start..s.end).is_some() {
            cuts.extend([s.start, s.end]);
        }
    }
    cuts.sort_unstable();
    cuts.dedup();
    for pair in cuts.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let mut fmt = letters.format(t.text);
        let mut custom = None;
        for tag in entities.iter().filter(|s| s.start <= a && b <= s.end) {
            match &tag.kind {
                T::Bold => fmt.font_id = letters.strong(),
                T::Italic => fmt.italics = true,
                T::Underline => fmt.underline = Stroke::new(1., fmt.color),
                T::Strike => fmt.strikethrough = Stroke::new(1., fmt.color),
                T::Quote | T::CollapsedQuote => {
                    fmt.italics = true;
                    fmt.color = t.accent;
                }
                T::Code | T::Pre(_) => {
                    fmt.font_id = letters.code();
                    fmt.extra_letter_spacing = 0.;
                    fmt.background = t.surface;
                }
                T::Spoiler => fmt.background = mix(t.panel, t.text, 0.24),
                T::Link(_) | T::Mention(_) | T::AutoLink(_) => {
                    fmt.color = t.accent;
                    fmt.underline = Stroke::new(1., t.accent);
                }
                T::CustomEmoji(id) if tag.start == a && tag.end == b && *id != 0 => {
                    custom = Some(*id)
                }
                T::CustomEmoji(_) => (),
            }
        }
        let s = &raw[a..b];
        if let Some(items) = inline.as_mut() {
            let end = chars + s.chars().count();
            if let Some(id) = custom
                && s.len() <= 96
                && s.graphemes(true).count() == 1
                && !s.chars().any(char::is_control)
            {
                items.push(super::rich::InlineEmoji {
                    id,
                    range: chars..end,
                    alt: s.to_owned(),
                });
                fmt.color = Color32::TRANSPARENT;
            }
            chars = end;
        }
        crate::ui::emoji::runs::append(&mut job, s, fmt);
    }
    ui.fonts_mut(|f| f.layout_job(job))
}

impl Desk {
    fn apply_style(&mut self, ctx: &Context, prefs: &Prefs, style: Option<T>) {
        if !self.editor.current.matches(&self.draft) || prefs.streamer {
            return;
        }
        let Some(range) = self.editor.range.clone() else {
            return;
        };
        if let Err(e) = self.draft.format_range(range, style) {
            self.notify(e);
            return;
        }
        let cursor = self.editor.current.cursor;
        self.editor.remember(&self.draft, cursor, false);
        if let Some(id) = self.editor.id {
            store_cursor(ctx, id, cursor);
        }
        self.focus_composer = true;
        self.changed();
        self.draft_input(ctx, prefs);
        ctx.request_repaint();
    }
    fn format_action(&mut self, ctx: &Context, prefs: &Prefs, action: Style) {
        if action == Link {
            let Some(range) = &self.editor.range else {
                return;
            };
            self.editor.url = self
                .draft
                .entities
                .iter()
                .find_map(|s| {
                    if let T::Link(url) = &s.kind
                        && s.covers(range)
                    {
                        Some(url.clone())
                    } else {
                        None
                    }
                })
                .unwrap_or_default();
            self.editor.link_focus = true;
            self.sheet = Sheet::DraftLink;
        } else {
            self.apply_style(ctx, prefs, action.entity());
        }
    }
    pub(super) fn style_keys(&mut self, ctx: &Context, prefs: &Prefs) {
        let Some(id) = self.editor.id else {
            return;
        };
        if !ctx.memory(|m| m.has_focus(id))
            || !self.editor.current.matches(&self.draft)
            || self.active.is_none()
        {
            return;
        }
        let cmd = Modifiers::COMMAND;
        let shift = cmd | Modifiers::SHIFT;
        let take = |mods, key| crate::settings::shortcuts::fixed(ctx, mods, key);
        let redo = take(shift, Key::Z) || take(cmd, Key::Y);
        if redo || take(cmd, Key::Z) {
            if self.editor.undo(ctx, &mut self.draft, redo) {
                self.changed();
                self.draft_input(ctx, prefs);
                ctx.request_repaint();
            }
            return;
        }
        if prefs.streamer || self.editor.range.is_none() {
            return;
        }
        for (mods, key, action) in [
            (cmd, Key::B, Bold),
            (cmd, Key::I, Italic),
            (cmd, Key::U, Underline),
            (cmd, Key::K, Link),
            (shift, Key::M, Code),
            (shift, Key::P, Spoiler),
            (shift, Key::Q, Quote),
            (shift, Key::N, Clear),
            (shift, Key::X, Strike),
        ] {
            if take(mods, key) {
                self.format_action(ctx, prefs, action);
                break;
            }
        }
    }
    pub(super) fn style_row(&mut self, ui: &mut Ui, area: Rect, t: Theme, prefs: &Prefs) -> bool {
        let Some(range) = self.editor.range.as_ref() else {
            return false;
        };
        let p = ui.painter();
        let actions = [
            Bold, Italic, Underline, Strike, Code, Spoiler, Link, Quote, Clear,
        ];
        let w = (area.width() / actions.len() as f32).min(37.);
        let h = 29.;
        let mut chosen = None;
        for (i, action) in actions.into_iter().enumerate() {
            let c = area.left_center() + vec2(w * (i as f32 + 0.5), 0.);
            let tile = centered(c, (w - 2.).max(10.), h);
            let selected = action
                .entity()
                .is_some_and(|k| self.draft.styled(range, &k));
            let response = hit(ui, ("style", i), tile).on_hover_text(action.tip());
            let color = if selected { t.accent } else { t.soft };
            if selected || response.hovered() {
                p.rect_filled(tile, 7, if selected { t.selected } else { t.hover });
            }
            match action {
                Link => icon(p, Icon::Link, c, 17., color),
                Code => icon(p, Icon::CodeText, c, 17., color),
                Quote => icon(p, Icon::QuoteText, c, 17., color),
                Spoiler => icon(p, Icon::EyeOff, c, 17., color),
                _ => {
                    let font = if action == Bold {
                        bold(16.)
                    } else {
                        normal(if action == Clear { 13. } else { 15. })
                    };
                    let mut fmt = TextFormat::simple(font, color);
                    if action == Italic {
                        fmt.italics = true;
                    }
                    if action == Underline {
                        fmt.underline = Stroke::new(1., color);
                    }
                    if action == Strike {
                        fmt.strikethrough = Stroke::new(1., color);
                    }
                    let mut job = LayoutJob::default();
                    job.append(action.glyph(), 0., fmt);
                    let g = ui.fonts_mut(|f| f.layout_job(job));
                    p.galley(c - g.size() * 0.5, g, color);
                }
            }
            if response.clicked() {
                chosen = Some(action);
            }
        }
        p.hline(
            area.x_range(),
            area.bottom() + 1.,
            Stroke::new(1., t.border),
        );
        if let Some(action) = chosen {
            self.format_action(ui.ctx(), prefs, action);
        }
        chosen.is_some()
            || ui.input(|i| {
                i.pointer.interact_pos().is_some_and(|p| area.contains(p)) && i.pointer.any_down()
            })
    }
    pub(super) fn draft_link_form(&mut self, ui: &mut Ui, r: Rect, t: Theme, prefs: &Prefs) {
        if prefs.streamer || !self.editor.current.matches(&self.draft) {
            self.sheet = Sheet::None;
            return;
        }
        let Some(range) = &self.editor.range else {
            self.sheet = Sheet::None;
            return;
        };
        let Some(title) = self.draft.text.get(range.clone()) else {
            self.sheet = Sheet::None;
            return;
        };
        let linked = self.draft.styled(range, &T::Link(String::new()));
        line(
            ui.painter(),
            r.left_top() + vec2(0., 14.),
            r.width(),
            title,
            normal(14.5),
            t.soft,
        );
        let w = r.width();
        let edit = field(
            ui,
            "url",
            xy(r.left(), r.top() + 43., w, 45.),
            &mut self.editor.url,
            "https://",
            false,
            t,
        );
        if self.editor.link_focus {
            edit.request_focus();
            self.editor.link_focus = false;
        }
        let x = r.left();
        let at = r.bottom() - 42.;
        let width = if linked { w * 0.5 - 5. } else { w };
        let raw = self.editor.url.trim();
        let url = url::Url::parse(raw).ok().filter(|v| {
            matches!(v.scheme(), "http" | "https")
                && v.host_str().is_some()
                && v.username().is_empty()
                && v.password().is_none()
                && raw.len() <= 2048
                && !raw.chars().any(char::is_control)
        });
        let valid = url.is_some();
        if !valid && !raw.is_empty() {
            line(
                ui.painter(),
                r.left_top() + vec2(0., 109.),
                w,
                "Нужен адрес с http:// или https://",
                normal(13.),
                t.red,
            );
        }
        if linked
            && button(
                ui,
                "unlink",
                xy(x, at, width, 42.),
                "Убрать ссылку",
                false,
                t,
            )
            .clicked()
        {
            self.apply_style(ui.ctx(), prefs, Some(T::Link(String::new())));
            self.sheet = Sheet::None;
        } else if button(
            ui,
            "set-link",
            xy(r.right() - width, at, width, 42.),
            "Применить",
            valid,
            t,
        )
        .clicked()
            || edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
        {
            let Some(url) = url else {
                self.editor.link_focus = true;
                return;
            };
            self.apply_style(ui.ctx(), prefs, Some(T::Link(url.to_string())));
            self.sheet = Sheet::None;
        }
    }
}
