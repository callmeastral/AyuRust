use super::*;
use crate::ui::home::composer::EMOJI;

const TABS: [(&str, &str); 9] = [
    ("", "Недавние"),
    ("😀", "Улыбки и люди"),
    ("🐻", "Животные и природа"),
    ("🍎", "Еда и напитки"),
    ("⚽️", "Спорт и увлечения"),
    ("🚗", "Путешествия"),
    ("💡", "Предметы"),
    ("❤️", "Символы"),
    ("🏁", "Флаги"),
];
/// Only a stationary primary press on this tile opens the palette.
/// A drag, a wheel scroll or the release over another cell is never a choice.
fn held(response: &Response) -> bool {
    if !response.is_pointer_button_down_on() || !response.hovered() {
        return false;
    }
    let elapsed = response.ctx.input(|i| {
        let mouse = &i.pointer;
        if !i.focused
            || !mouse.primary_down()
            || mouse.secondary_down()
            || i.events
                .iter()
                .any(|e| matches!(e, Event::MouseWheel { .. }))
            || mouse.press_origin()?.distance(mouse.interact_pos()?) > 6.
        {
            return None;
        }
        Some(i.time - mouse.press_start_time()?)
    });
    if let Some(age) = elapsed {
        if age >= 0.38 {
            return true;
        }
        response
            .ctx
            .request_repaint_after(std::time::Duration::from_secs_f64(
                (0.38 - age).clamp(0., 0.38),
            ));
    }
    false
}

impl Picker {
    pub(in crate::ui::home) fn escape_tones(&mut self) -> bool {
        if !self.leave_tones() {
            return false;
        }
        self.keys.focus = true;
        true
    }
    fn leave_tones(&mut self) -> bool {
        if self.tones.take().is_none() {
            return false;
        }
        self.scroll = std::mem::take(&mut self.before_tones);
        self.keys.clear();
        true
    }
    pub(super) fn filter(&mut self, d: &Desk) {
        self.tones = None;
        self.keys.clear();
        self.scroll.jump(0.);
        self.visible = if self.search.trim().is_empty() && self.section == 0 {
            let mut seen = HashSet::new();
            d.local
                .recent_emoji
                .iter()
                .map(String::as_str)
                .chain(EMOJI.iter().copied())
                .filter_map(emoji::find)
                .filter(|&idx| seen.insert(emoji::entries()[idx].base))
                .collect()
        } else {
            emoji::search(&self.search, self.section.checked_sub(1).map(|v| v as u8))
        };
    }
    fn categories(&mut self, d: &Desk, ui: &Ui, r: Rect, t: Theme) {
        let p = ui.painter();
        let size = r.width() / TABS.len() as f32;
        p.hline(r.x_range(), r.top(), Stroke::new(1., t.border));
        for (i, (value, label)) in TABS.iter().enumerate() {
            let pos = pos2(r.left() + size * (i as f32 + 0.5), r.center().y + 2.);
            let tile = centered(pos, size - 2., r.height() - 7.);
            let resp = hit(ui, ("emoji-category", i), tile).on_hover_text(*label);
            let active = self.search.is_empty() && self.section == i;
            if resp.hovered() || active {
                p.rect_filled(tile, 10, if active { t.selected } else { t.hover });
            }
            if i == 0 {
                icon(
                    p,
                    Icon::Clock,
                    pos,
                    21.,
                    if active { t.accent } else { t.soft },
                );
            } else {
                text(
                    p,
                    pos,
                    Align2::CENTER_CENTER,
                    *value,
                    emoji_font(19.),
                    t.text,
                );
            }
            if resp.clicked() {
                self.section = i;
                self.search.clear();
                self.filter(d);
            }
        }
    }
    pub(super) fn faces(&mut self, d: &mut Desk, ui: &mut Ui, r: Rect, t: Theme, prefs: &Prefs) {
        let cat = xy(r.left(), r.bottom() - 44., r.width(), 44.);
        self.categories(d, ui, cat, t);
        let all = emoji::entries();
        let tone = self
            .tones
            .filter(|&v| v < all.len() && all[v].variants != 0);
        let (title, items, cols) = if let Some(first) = tone {
            let n = all[first].variants as usize;
            (
                "Выберите оттенок".to_owned(),
                n + 1,
                if n == 5 { 6 } else { 5 },
            )
        } else {
            let title = if self.search.trim().is_empty() {
                TABS[self.section].1.to_owned()
            } else {
                format!("Результаты · {}", self.visible.len())
            };
            (title, self.visible.len(), 9)
        };
        let pos = r.left_top() + vec2(10., 12.);
        let title_space = if tone.is_some() { 49. } else { 143. };
        line(
            ui.painter(),
            pos,
            r.width() - title_space,
            title,
            bold(13.),
            t.soft,
        );
        if tone.is_none() {
            let label = match emoji::source(ui.ctx()) {
                emoji::Source::Missing => "Эмодзи Mac",
                emoji::Source::Installed => "Стиль · Windows",
                emoji::Source::Active => "Стиль · Mac",
            };
            let rect = xy(r.right() - 124., r.top(), 122., 24.);
            let open = hit(ui, "emoji-style", rect)
                .on_hover_text("Стиль эмодзи · Windows или Mac из AyuGram");
            let p = ui.painter();
            if open.hovered() {
                p.rect_filled(rect, 9, t.hover);
            }
            icon(
                p,
                Icon::Settings,
                rect.right_center() - vec2(12., 0.),
                15.,
                t.accent,
            );
            text(
                p,
                rect.right_center() - vec2(25., 0.),
                Align2::RIGHT_CENTER,
                label,
                normal(13.),
                t.accent,
            );
            if open.clicked() {
                self.dismiss();
                d.emoji_open = false;
                d.jump_setting(SettingsPage::Chat, "Стиль эмодзи");
                return;
            }
        }
        if tone.is_some()
            && icon_button(
                ui,
                "tone-exit",
                pos2(r.right() - 18., pos.y),
                Icon::Back,
                "Назад",
                t,
            )
            .clicked()
        {
            self.leave_tones();
            return;
        }
        let view = Rect::from_min_max(
            pos2(r.left(), r.top() + 26.),
            cat.right_top() - vec2(0., 4.),
        );
        // A literal search must keep the exact Unicode sequence requested.
        let literal = !self.search.is_empty()
            && emoji::find(
                self.search
                    .trim_matches(|c: char| c.is_whitespace() || c == ':'),
            )
            .is_some();
        // Reserve a neutral row above the 5×5 matrix for dual skin tones.
        let matrix = tone.is_some() && items == 26;
        let pad = if matrix { cols - 1 } else { 0 };
        let rows = (items + pad).div_ceil(cols);
        let (view, w, h) = if let Some(base) = tone {
            let Some(inner) = self.palette(&d.local, ui, view, base, t, literal) else {
                self.leave_tones();
                ui.ctx().request_repaint();
                return;
            };
            let pitch = (inner.height() / rows as f32)
                .floor()
                .clamp(36., 49.)
                .min(inner.height());
            let scrollbar = if rows as f32 * pitch > inner.height() {
                8.
            } else {
                0.
            };
            let width = (inner.width() - scrollbar) / cols as f32;
            let height = pitch.min(width);
            let visible = (height * rows as f32).min(inner.height());
            (
                Rect::from_center_size(inner.center(), vec2(inner.width(), visible)),
                width,
                height,
            )
        } else {
            let w = (view.width() - 8.) / cols as f32;
            (view, w, w.min(42.))
        };
        let grid = child(ui, ("faces", self.section, tone), view);
        self.scroll
            .resize(f64::from(h) * rows as f64, view.height().into());
        if scroll_input(&grid, view, &mut self.scroll, prefs.motion(), false) {
            self.keys.clear();
        }
        let resolve = |i: usize| {
            if let Some(base) = tone {
                return base + i;
            }
            let idx = self.visible[i];
            if literal {
                idx
            } else {
                d.local.preferred_tone(all[idx].base).unwrap_or(idx)
            }
        };
        if matrix {
            self.keys.prepare_tone_matrix()
        }
        let keyboard = self
            .keys
            .choose(items, cols, (view.height() / h).floor() as usize, |i| {
                keyboard::Item::Emoji(resolve(i))
            });
        if let Some(i) = self.keys.index() {
            self.scroll.reveal_row(
                (i + pad) / cols,
                h.into(),
                view.height().into(),
                prefs.smooth,
            );
        }
        let offset = self.scroll.offset() as f32;
        let start = (offset / h).floor() as usize;
        let end = rows.min(start + (view.height() / h).ceil() as usize + 1);
        let mut next = keyboard.map(|(i, variants)| (resolve(i), variants));
        let positions =
            (start * cols).saturating_sub(pad)..(end * cols).saturating_sub(pad).min(items);
        for (i, idx) in positions.map(|i| (i, resolve(i))) {
            let v = all[idx];
            let variants = all[v.base].variants > 0 && tone.is_none();
            let row = (i + pad) / cols;
            let reset = matrix && i == 0;
            let col = if reset { 0 } else { (i + pad) % cols };
            let slot = xy(
                view.left() + w * col as f32,
                (view.top() + h * row as f32 - offset).round(),
                if reset { w * cols as f32 } else { w },
                h,
            );
            #[cfg(test)]
            grid.ctx()
                .data_mut(|d| d.insert_temp(Id::unique(("quick-face-slot", tone, i)), (idx, slot)));
            let hover = hit(&grid, ("quick-face", idx), slot);
            let p = grid.painter();
            if hover.hovered()
                || tone.is_some() && d.local.preferred_tone(v.base).unwrap_or(v.base) == idx
            {
                p.rect_filled(slot.shrink(1.), 10, t.selected);
            }
            self.keys.paint(p, i, slot, t);
            let size = (w.min(h * 1.08) * 0.61).clamp(18., 28.);
            let center = if reset {
                line(
                    p,
                    slot.left_center() + vec2(w + 2., 0.),
                    slot.width() - w - 8.,
                    "Без оттенка",
                    bold(13.),
                    t.text,
                );
                slot.left_center() + vec2(w / 2., 0.)
            } else {
                slot.center()
            };
            text(
                p,
                center,
                Align2::CENTER_CENTER,
                v.value,
                emoji_font(size),
                t.text,
            );
            if variants {
                p.circle_filled(slot.right_bottom() - vec2(5., 5.), 1.75, t.dim);
            }
            if variants && (hover.secondary_clicked() || hover.long_touched() || held(&hover)) {
                next = Some((idx, true));
            } else if hover.clicked() {
                next = Some((idx, false));
            }
            if variants {
                hover.on_hover_text(format!(
                    "{} · Удерживайте или нажмите ПКМ для выбора оттенка",
                    v.name
                ));
            } else {
                hover.on_hover_text(v.name);
            }
        }
        if items == 0 {
            text(
                grid.painter(),
                view.center(),
                Align2::CENTER_CENTER,
                "Эмодзи не найдены",
                normal(14.),
                t.soft,
            );
        }
        scrollbar(&grid, "faces-scroll", view, &mut self.scroll, t);
        if let Some((idx, variants)) = next {
            if variants {
                let base = all[idx].base;
                if all[base].variants == 0 || tone.is_some() {
                    return;
                }
                self.keys.clear();
                self.tones = Some(base);
                self.before_tones = std::mem::take(&mut self.scroll);
                self.before_tones.jump(self.before_tones.offset());
                self.hover.pin();
                ui.ctx().request_repaint();
            } else {
                self.keys.clear();
                if self.leave_tones() {
                    d.local.choose_tone(idx);
                    for id in &mut self.visible {
                        if all[*id].base == all[idx].base && !literal {
                            *id = all[idx].base;
                        }
                    }
                }
                let value = all[idx].value;
                d.editor.insert_emoji(&mut d.draft, ui.ctx(), value);
                d.local.remember_emoji(value);
                if let Some(chat) = d.active {
                    d.typed(chat, ui.ctx());
                }
                d.draft_input(ui.ctx(), prefs);
                d.changed();
                if keyboard.is_some() && d.emoji_dock.is_none() {
                    d.emoji_open = false;
                }
                d.focus_composer = true;
            }
        }
    }
}
