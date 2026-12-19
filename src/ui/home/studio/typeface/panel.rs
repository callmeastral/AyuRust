use super::*;
use crate::ui::home::preferences::Form;
use eframe::egui::text::LayoutJob;
enum Decision {
    Cancel,
    Apply,
}
fn name(value: &str) -> &str {
    if value.is_empty() {
        "По умолчанию"
    } else {
        value
    }
}
fn family(ui: &Ui, r: Rect, t: Theme, label: &str, selected: &str, code: bool) -> bool {
    let a = hit(ui, ("type-family", code), r);
    let p = ui.painter();
    if a.hovered() {
        p.rect_filled(r, 9, t.hover);
    }
    let w = (r.width() * 0.47).min(174.);
    line(
        p,
        r.left_center() + vec2(5., 0.),
        w - 10.,
        label,
        normal(14.5),
        t.text,
    );
    let max = r.width() - w - 31.;
    let gal = p.layout_no_wrap(name(selected).into(), bold(14.), t.accent);
    line(
        p,
        r.right_center() - vec2(30. + max.min(gal.size().x), 0.),
        max,
        name(selected),
        bold(14.),
        t.accent,
    );
    icon(p, Icon::Next, r.right_center() - vec2(12., 0.), 16., t.dim);
    a.clicked()
}
impl Editor {
    fn sample(&self, p: &Painter, r: Rect, theme: Theme) {
        let p = &p.with_clip_rect(p.clip_rect().intersect(r));
        p.rect_filled(r, 16, theme.back);
        p.rect_stroke(r, 16, Stroke::new(1., theme.border), StrokeKind::Inside);
        let letters = fonts::Letters::new(&self.design, self.size).sample();
        let mut body = LayoutJob::default();
        body.wrap.max_width = r.width() - 56.;
        body.wrap.max_rows = 2;
        let mut strong = letters.format(theme.text);
        strong.font_id = letters.strong();
        body.append("Вечер в горах\n", 0., strong);
        body.append(
            if self.size > 19. && r.width() < 400. {
                "Успели к закату"
            } else {
                "Успели к закату на озере"
            },
            0.,
            letters.format(theme.text),
        );
        let mut code = letters.format(theme.text);
        code.font_id = letters.code();
        code.extra_letter_spacing = 0.;
        let mut snippet = LayoutJob::default();
        snippet.wrap.max_width = r.width() - 55.;
        snippet.wrap.max_rows = 1;
        snippet.append("fn main() {}", 0., code);
        let lines = [p.layout_job(body), p.layout_job(snippet)];
        let text_h = lines[0].size().y + lines[1].size().y;
        let extra = (r.height() - text_h).max(0.);
        let padding = (extra / 7.).clamp(2., 9.);
        let gap = (extra * 0.14).clamp(3., 8.);
        let mut y = r.center().y - (text_h + 4. * padding + gap) * 0.5;
        for (i, galley) in lines.into_iter().enumerate() {
            let size = galley.size() + vec2(26., padding * 2.);
            let x = if i == 1 {
                r.right() - size.x - 12.
            } else {
                r.left() + 12.
            };
            let area = Rect::from_min_size(pos2(x, y), size);
            p.rect_filled(
                area,
                13,
                if i == 1 {
                    theme.outgoing
                } else {
                    theme.incoming
                },
            );
            p.galley(area.min + vec2(13., padding), galley, theme.text);
            y += size.y + gap;
        }
    }
    fn choose(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        code: bool,
        data: Option<&Catalog>,
        prefs: &Prefs,
    ) {
        let p = ui.painter().clone();
        if icon_button(
            ui,
            "font-back",
            r.min + vec2(16., 19.),
            Icon::Back,
            "Назад",
            t,
        )
        .clicked()
        {
            self.picker(None);
            return;
        }
        line(
            &p,
            r.min + vec2(45., 19.),
            r.width() - 47.,
            if code {
                "Моноширинный шрифт"
            } else {
                "Шрифт сообщений"
            },
            bold(16.),
            t.text,
        );
        let search = xy(r.left(), r.top() + 49., r.width(), 39.);
        if field(
            ui,
            "find-font",
            search,
            &mut self.filter,
            "Поиск среди установленных шрифтов",
            false,
            t,
        )
        .changed()
        {
            self.indexed = false;
            self.scroll.jump(0.);
        }
        let area = Rect::from_min_max(search.left_bottom() + vec2(0., 10.), r.max);
        let Some(data) = data else {
            ui.place(centered(area.center(), 26., 26.), Spinner::new());
            return;
        };
        let chosen = if code {
            &self.design.families.code
        } else {
            &self.design.families.body
        };
        let first = self.filter.trim().is_empty();
        if !self.indexed {
            let query = self.filter.trim().to_lowercase();
            self.visible.clear();
            self.visible.extend(
                data.iter()
                    .enumerate()
                    .filter(|(_, v)| (!code || v.mono) && v.key.contains(&query))
                    .map(|(i, _)| i),
            );
            self.indexed = true;
        }
        let rows = self.visible.len() + usize::from(first);
        let h = 47.;
        let view = child(ui, "list-fonts", area);
        let p = view.painter();
        self.scroll
            .resize((rows as f32 * h) as f64, area.height() as f64);
        scroll_input(&view, area, &mut self.scroll, prefs.motion(), true);
        if rows == 0 {
            center_text(
                p,
                area.center(),
                area.width(),
                "Шрифт не найден",
                normal(14.),
                t.soft,
            );
        }
        let offset = self.scroll.offset() as f32;
        let start = (offset / h) as usize;
        let end = rows.min(start + (area.height() / h).ceil() as usize + 1);
        let mut select = None;
        for i in start..end {
            let entry = if i == 0 && first {
                None
            } else {
                data.get(self.visible[i - usize::from(first)])
            };
            let family = entry.map_or("", |v| v.family.as_str());
            let row = xy(
                area.left(),
                area.top() + i as f32 * h - offset,
                area.width() - 10.,
                h - 3.,
            );
            let res = hit(&view, ("font-choice", family), row);
            let selected = family == chosen;
            if selected || res.hovered() {
                p.rect_filled(row, 10, if selected { t.selected } else { t.hover });
            }
            let stamp = if selected {
                "✓"
            } else if entry.is_some_and(|v| v.russian) {
                "Аа"
            } else {
                "Aa"
            };
            let c = row.left_center() + vec2(21., 0.);
            p.circle_filled(c, 15., if selected { t.action } else { t.surface });
            if selected {
                icon(p, Icon::Check, c, 17., Color32::WHITE)
            } else {
                center_text(p, c, 29., stamp, bold(12.), t.soft);
            }
            let right = entry.map_or("Авто", |e| {
                if e.russian {
                    "Кириллица"
                } else {
                    "Латиница"
                }
            });
            line(
                p,
                c + vec2(28., 0.),
                row.width() - 153.,
                name(family),
                bold(14.),
                if selected { t.accent } else { t.text },
            );
            text(
                p,
                row.right_center() - vec2(10., 0.),
                Align2::RIGHT_CENTER,
                right,
                normal(12.),
                t.dim,
            );
            if res.on_hover_text(name(family)).clicked() {
                select = Some(family.to_string());
            }
        }
        scrollbar(&view, "font-scroll", area, &mut self.scroll, t);
        if let Some(name) = select {
            self.use_family(code, name)
        }
    }
    fn controls(&mut self, ui: &mut Ui, r: Rect, t: Theme, prefs: &Prefs) {
        let mut area = child(ui, "type-controls", r);
        if !Popup::is_any_open(ui.ctx()) {
            scroll_input(&area, r, &mut self.controls, prefs.motion(), true);
        }
        let top = r.top() - self.controls.offset() as f32;
        let mut f = Form::new(&mut area, r.expand2(vec2(16., 0.)), top - 8., t);
        let body = f.row(43.);
        if family(
            f.ui,
            body,
            t,
            "Сообщения",
            &self.design.families.body,
            false,
        ) {
            self.picker(Some(false))
        }
        let code = f.row(43.);
        if family(f.ui, code, t, "Код", &self.design.families.code, true) {
            self.picker(Some(true))
        }
        f.slider(
            "Размер текста",
            format!("{:.0} пт", self.size),
            &mut self.size,
            12.0..=24.,
            1.,
        );
        let mut height = self.design.leading as f32;
        f.slider(
            "Межстрочный интервал",
            format!("{height:.0}%"),
            &mut height,
            120.0..=180.,
            1.,
        );
        self.design.leading = height.round() as u16;
        let mut space = self.design.tracking();
        f.slider(
            "Межбуквенный интервал",
            format!("{space:.1} пт").replace('.', ","),
            &mut space,
            -0.3..=1.5,
            0.1,
        );
        self.design.spacing = (space * 10.).round() as i8;
        f.switch(
            "Текст пожирнее",
            "Увеличить насыщенность сообщений",
            &mut self.design.heavier,
        );
        self.controls
            .resize((f.y - top + 5.) as f64, r.height() as f64);
        scrollbar(&area, "font-controls-scroll", r, &mut self.controls, t);
    }
    fn panel(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
        preview: &Loaded,
    ) -> Option<Decision> {
        let p = ui.painter().clone();
        let ready = self.design.families == preview.names;
        let sample = xy(
            r.left(),
            r.top(),
            r.width(),
            (r.height() * 0.29).clamp(154., 181.),
        );
        if ready {
            self.sample(&p, sample, t)
        } else {
            p.rect_filled(sample, 16, t.back);
            ui.place(centered(sample.center(), 28., 28.), Spinner::new());
        }
        let status = ready && preview.missing;
        let y = sample.bottom() + if status { 34. } else { 8. };
        if status {
            center_text(
                &p,
                sample.center_bottom() + vec2(0., 16.),
                r.width(),
                "Шрифт недоступен. Используется стандартный.",
                normal(13.),
                t.red,
            );
        }
        self.controls(
            ui,
            Rect::from_min_max(pos2(r.left(), y), r.max - vec2(0., 52.)),
            t,
            prefs,
        );
        let back = xy(r.left(), r.bottom() - 41., r.width() * 0.29, 41.);
        let reset = back.translate(vec2(back.width() + 8., 0.));
        let save = Rect::from_min_max(reset.right_top() + vec2(8., 0.), r.max);
        if button(ui, "type-cancel", back, "Отмена", false, t).clicked() {
            return Some(Decision::Cancel);
        }
        if button(ui, "type-reset", reset, "Сбросить", false, t).clicked() {
            self.design = Lettering::default();
            self.size = 15.;
            self.controls.jump(0.);
        }
        if ready && preview.names == self.design.families {
            if button(ui, "type-apply", save, "Применить", true, t).clicked() {
                return Some(Decision::Apply);
            }
        } else {
            p.rect_filled(save, 11, t.surface);
            center_text(
                &p,
                save.center(),
                save.width() - 12.,
                "Загрузка…",
                normal(14.),
                t.dim,
            );
        }
        None
    }
}
impl Desk {
    pub(in crate::ui::home) fn typeface_form(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &mut Prefs,
    ) {
        let state = &mut self.studio.typeface;
        let Some(edit) = state.editor.as_mut() else {
            self.sheet = Sheet::Settings;
            return;
        };
        if let Some(code) = edit.list {
            edit.choose(ui, r, t, code, state.catalog.as_ref(), prefs);
            return;
        }
        if let Some(choice) = edit.panel(ui, r, t, prefs, &state.preview) {
            if matches!(choice, Decision::Apply) {
                edit.design.sanitize();
                prefs.lettering = edit.design.clone();
                prefs.font_size = edit.size;
            }
            self.sheet = Sheet::Settings;
            self.settings_page = SettingsPage::Appearance;
        }
    }
}
