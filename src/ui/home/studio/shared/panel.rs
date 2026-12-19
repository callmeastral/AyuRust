use super::*;
enum Action {
    Close,
    Reload,
    Apply(ThemeChange),
}
fn name(page: &ThemePage, key: &SharedKey) -> String {
    let Some(v) = page.get(key) else {
        return key.name().to_string();
    };
    if v.title.is_empty() {
        return key.name().into();
    }
    if let SharedKey::Emoji(e) = key
        && !v.title.contains(e)
    {
        format!("{e}  {}", v.title)
    } else {
        v.title.clone()
    }
}
pub(super) fn skin(page: &ThemePage, key: &SharedKey, prefs: &Prefs, dark: bool) -> Surface {
    page.get(key).and_then(|v| v.colors(dark)).map_or_else(
        || Surface::default_skin(Theme::styled(dark, prefs.style())),
        |colors| Surface::new(colors, dark),
    )
}
fn preview(p: &Painter, r: Rect, skin: &Skin) {
    skin.preview(p, r);
    let t = skin.surface.theme;
    for (out, text) in [(false, "Какой красивый цвет!"), (true, "Оставим эту тему?")]
    {
        let size = 15.;
        let w = (p.layout_no_wrap(text.into(), normal(size), t.text).size().x + 28.)
            .min(r.width() - 39.);
        let bubble = xy(
            if out {
                r.right() - w - 14.
            } else {
                r.left() + 14.
            },
            r.center().y + if out { 4. } else { -44. },
            w,
            40.,
        );
        if out {
            t.outgoing_rect(p, bubble, 14);
        } else {
            p.rect_filled(bubble, 14, t.incoming);
        }
        center_text(
            p,
            bubble.center(),
            bubble.width() - 19.,
            text,
            normal(size),
            t.text,
        );
    }
}
impl Picker {
    fn tiles(&mut self, ui: &mut Ui, r: Rect, page: &ThemePage, t: Theme, prefs: &Prefs) {
        let cols = if r.width() > 441. { 4 } else { 3 };
        let gap = 8.;
        let width = (r.width() - 10. - (cols - 1) as f32 * gap) / cols as f32;
        let rows = (1 + page.themes.len()).div_ceil(cols);
        let height = (r.height() / rows as f32).floor().clamp(87., 94.);
        self.scroll
            .resize((height * rows as f32) as f64, r.height() as f64);
        let area = child(ui, "theme-swatches", r);
        scroll_input(&area, r, &mut self.scroll, prefs.motion(), true);
        let p = area.painter();
        let start = (self.scroll.offset() as f32 / height) as usize;
        let hidden = self.scroll.offset() as f32;
        let end = rows.min(start + (r.height() / height).ceil() as usize + 1);
        for i in (start * cols)..(end * cols).min(page.themes.len() + 1) {
            let key = if i == 0 {
                &SharedKey::Plain
            } else {
                &page.themes[i - 1].key
            };
            let box_r = xy(
                r.left() + (width + gap) * (i % cols) as f32,
                r.top() + height * (i / cols) as f32 - hidden,
                width,
                height - gap,
            );
            let a = hit(&area, ("theme-chip", i), box_r);
            let active = key == &self.selected;
            p.rect_filled(
                box_r,
                12,
                if active {
                    t.selected
                } else if a.hovered() {
                    t.hover
                } else {
                    t.surface
                },
            );
            let preview = xy(
                box_r.left() + 6.,
                box_r.top() + 6.,
                box_r.width() - 12.,
                48.,
            );
            let s = skin(page, key, prefs, self.dark);
            s.show(p, preview, true);
            let span = (preview.width() * 0.58).min(58.);
            p.rect_filled(
                xy(preview.left() + 6., preview.top() + 7., span, 14.),
                6,
                s.theme.incoming,
            );
            p.rect_filled(
                xy(
                    preview.right() - span - 6.,
                    preview.bottom() - 21.,
                    span,
                    14.,
                ),
                6,
                s.theme.outgoing,
            );
            let tip = name(page, key);
            let label = if i == 0 { "Обычная" } else { key.name() };
            center_text(
                p,
                box_r.center_bottom() - vec2(0., 16.),
                width - 10.,
                label,
                if i == 0 { normal(13.) } else { normal(19.) },
                if active { t.accent } else { t.text },
            );
            if active {
                p.rect_stroke(box_r, 12, Stroke::new(1.7, t.accent), StrokeKind::Inside);
            }
            if key == &page.current {
                let at = box_r.right_top() + vec2(-12., 12.);
                p.circle_filled(at, 9., t.action);
                icon(p, Icon::Check, at, 12., Color32::WHITE);
            }
            if a.on_hover_text(tip).clicked() && !active {
                self.selected = key.clone();
                self.preview = None;
            }
        }
        scrollbar(&area, "theme-grid", r, &mut self.scroll, t);
    }
}

impl Picker {
    fn show(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
        page: &ThemePage,
        overridden: bool,
    ) -> Option<Action> {
        let p = ui.painter().clone();
        if icon_button(
            ui,
            "preview-mode",
            r.right_top() + vec2(-61., 15.),
            if self.dark { Icon::Sun } else { Icon::Moon },
            if self.dark {
                "Посмотреть днём"
            } else {
                "Посмотреть ночью"
            },
            t,
        )
        .clicked()
        {
            self.dark = !self.dark;
            self.preview = None;
        }
        if icon_button(
            ui,
            "reset",
            r.right_top() + vec2(-18., 15.),
            Icon::Refresh,
            "Обновить темы",
            t,
        )
        .clicked()
        {
            return Some(Action::Reload);
        }
        let h = (r.height() * 0.29).clamp(107., 146.);
        let sample = xy(r.left(), r.top() + 40., r.width(), h);
        let grid = Rect::from_min_max(sample.left_bottom() + vec2(0., 42.), r.max - vec2(0., 78.));
        if !self.confirming {
            self.tiles(ui, grid, page, t, prefs);
        }
        let skin = self.preview.get_or_insert_with(|| {
            Skin::make(
                ui.ctx(),
                self.chat,
                skin(page, &self.selected, prefs, self.dark),
            )
        });
        preview(&p, sample, skin);
        let display = name(page, &self.selected);
        center_text(
            &p,
            sample.center_bottom() + vec2(0., 21.),
            r.width(),
            &display,
            bold(15.),
            t.text,
        );
        let left = xy(r.left(), r.bottom() - 41., (r.width() - 10.) * 0.46, 41.);
        let right = Rect::from_min_max(left.right_top() + vec2(10., 0.), r.max);
        let change = page.change(self.selected.clone());
        let hint = if !page.allowed {
            "Просмотр без права менять тему чата"
        } else if overridden {
            "Вы продолжите видеть локальную тему"
        } else if self.confirming {
            ""
        } else if self.selected == page.current {
            "Уже используется в этом чате"
        } else {
            "Изменение будет видно всем участникам"
        };
        line(
            &p,
            left.left_top() - vec2(0., 19.),
            r.width(),
            hint,
            normal(12.5),
            t.soft,
        );
        if self.confirming {
            let action = if matches!(self.selected, SharedKey::Plain) {
                "Вернуть стандартную тему для всех участников?"
            } else {
                "Применить выбранную тему для всех участников?"
            };
            let info = if matches!(page.current, SharedKey::Gift(_)) {
                "Оформление подарка будет снято. Telegram добавит служебное сообщение."
            } else {
                "Telegram добавит в чат служебное сообщение."
            };
            let mut job = egui::text::LayoutJob::simple(
                format!("{action}\n{info}"),
                normal(15.),
                t.text,
                grid.width().min(393.),
            );
            job.halign = Align::Center;
            let g = p.layout_job(job);
            p.galley(grid.center() - vec2(0., g.size().y * 0.5), g, t.text);
            if button(ui, "cancel-shared", left, "Назад", false, t).clicked() {
                self.confirming = false;
            }
            if let Some(change) = change
                && button(ui, "apply-shared", right, "Применить для всех", true, t).clicked()
            {
                return Some(Action::Apply(change));
            }
        } else {
            if button(ui, "cancel-picker", left, "Закрыть", false, t).clicked() {
                return Some(Action::Close);
            }
            if change.is_some() {
                if button(ui, "next-shared", right, "Продолжить", true, t).clicked() {
                    self.confirming = true;
                }
            } else {
                center_text(
                    &p,
                    right.center(),
                    right.width(),
                    if page.allowed {
                        "Установлена"
                    } else {
                        "Только просмотр"
                    },
                    normal(14.),
                    t.soft,
                );
            }
        }
        None
    }
}
impl Desk {
    pub(in crate::ui::home) fn shared_theme_form(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
        chat: ChatId,
    ) {
        if self.active != Some(chat) || !self.shared_available(chat, prefs) {
            self.sheet = Sheet::None;
            return;
        }
        let title = self.title(&self.chats[&chat], prefs);
        let state = &mut self.studio.shared;
        let Some(edit) = state.picker.as_mut().filter(|v| v.chat == chat) else {
            self.sheet = Sheet::None;
            return;
        };
        line(
            ui.painter(),
            r.left_top() + vec2(0., 15.),
            r.width() - 88.,
            &title,
            bold(15.),
            t.text,
        );
        let busy = state.writing.is_some();
        if busy || state.pending.is_some() {
            center_text(
                ui.painter(),
                r.center(),
                r.width(),
                if busy {
                    "Сохраняем тему…"
                } else {
                    "Загружаем темы…"
                },
                normal(15.),
                t.soft,
            );
            return;
        }
        let action = if edit.stale || !state.cache.contains_key(&chat) {
            let issue = edit
                .error
                .as_deref()
                .unwrap_or("Данные изменились. Обновите список");
            let g = ui
                .painter()
                .layout(issue.to_owned(), normal(15.), t.red, r.width() - 22.);
            ui.painter().galley(r.center() - g.size() * 0.5, g, t.red);
            let refresh = xy(r.left(), r.bottom() - 42., r.width(), 42.);
            button(ui, "reload-themes", refresh, "Обновить", true, t)
                .clicked()
                .then_some(Action::Reload)
        } else {
            edit.show(
                ui,
                r,
                t,
                prefs,
                &state.cache[&chat].page,
                !prefs.shared_themes || self.local.styles.contains_key(&chat),
            )
        };
        match action {
            Some(Action::Close) => self.sheet = Sheet::None,
            Some(Action::Reload) => self.open_shared(chat, prefs),
            Some(Action::Apply(change)) => self.save_shared(change, prefs),
            None => (),
        }
    }
}
