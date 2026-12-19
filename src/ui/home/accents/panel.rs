use super::*;

fn coin(p: &Painter, c: Pos2, swatch: [u32; 3]) {
    let [a, b, d] = swatch.map(rgb);
    p.circle_filled(c, 15., a);
    if b != a || d != a {
        let sector = |start: f32, angle: f32, tint: Color32| {
            let mut path = vec![c];
            for step in 0..=14 {
                path.push(c + Vec2::angled((start + angle * step as f32 / 14.).to_radians()) * 15.);
            }
            p.add(Shape::convex_polygon(path, tint, Stroke::NONE));
        };
        sector(-45., 180., b);
        if d != a {
            sector(135., 90., d)
        }
    }
}
fn clear(p: &Painter, c: Pos2, t: Theme) {
    p.circle_stroke(c, 14., Stroke::new(1.6, t.dim));
    p.line_segment(
        [c + vec2(-10., 10.), c + vec2(10., -10.)],
        Stroke::new(1.6, t.dim),
    );
}
fn frame(p: &Painter, c: Pos2, t: Theme, active: bool, hot: bool) {
    if hot || active {
        p.circle_stroke(
            c,
            18.5,
            Stroke::new(
                if active { 2. } else { 1.5 },
                if active { t.accent } else { t.dim },
            ),
        );
    }
}
fn paragraph(p: &Painter, r: Rect, msg: &str, t: Theme) {
    let mut job =
        egui::text::LayoutJob::simple(msg.into(), normal(15.), t.soft, r.width().min(355.));
    job.halign = Align::Center;
    let g = p.layout_job(job);
    p.galley(
        pos2(r.center().x, r.center().y - g.size().y * 0.5),
        g,
        t.soft,
    );
}
impl Edit {
    fn swatches(
        &mut self,
        ui: &mut Ui,
        space: Rect,
        t: Theme,
        book: &AccentBook,
        images: &mut Pictures,
    ) {
        let mut area = child(ui, "accent-picker", space);
        let list = book
            .list(self.profile)
            .iter()
            .filter(|v| !v.hidden)
            .collect::<Vec<_>>();
        ScrollArea::vertical()
            .id_salt(("palette-scroll", self.profile))
            .auto_shrink([false, false])
            .show(&mut area, |ui| {
                ui.spacing_mut().item_spacing.y = 1.;
                let w = ui.available_width() - 8.;
                let cols = (w / 42.).floor().clamp(3., 8.) as usize;
                let dx = w / cols as f32;
                let row = 42.;
                for patterns in [false, true] {
                    let (label, n) = if patterns {
                        ("Узор", book.patterns.len())
                    } else {
                        ("Цвет", list.len())
                    };
                    let (title, _) = ui.allocate_exact_size(vec2(w, 26.), Sense::hover());
                    line(
                        ui.painter(),
                        title.left_center() + vec2(3., 0.),
                        w - 6.,
                        label,
                        bold(13.),
                        t.soft,
                    );
                    let (grid, _) = ui.allocate_exact_size(
                        vec2(w, (n + 1).div_ceil(cols) as f32 * row),
                        Sense::hover(),
                    );
                    for i in 0..=n {
                        let c = grid.min
                            + vec2(
                                (i % cols) as f32 * dx + dx / 2.,
                                (i / cols) as f32 * row + row / 2.,
                            );
                        let slot = centered(c, dx, row);
                        if !ui.is_rect_visible(slot) {
                            continue;
                        }
                        let res = hit(ui, ("color-choice", patterns, i), slot);
                        let p = ui.painter();
                        let active = if patterns {
                            let doc = i.checked_sub(1).map(|j| book.patterns[j]);
                            if let Some(id) = doc {
                                if !images.stamp(p, centered(c, 33., 33.), id, t.text, true) {
                                    p.circle_filled(c, 10., t.surface);
                                }
                            } else {
                                clear(p, c, t)
                            }
                            if res.clicked() {
                                self.chosen.pattern = doc
                            }
                            doc == self.chosen.pattern
                        } else {
                            let item = i.checked_sub(1).map(|j| list[j]);
                            if let Some(v) = item {
                                coin(p, c, v.stops(self.night).sample)
                            } else {
                                clear(p, c, t)
                            }
                            let id = item.map(|v| v.id);
                            if res.clicked() {
                                self.chosen.id = id;
                                self.chosen.gift = None
                            }
                            self.chosen.id == id && self.chosen.gift.is_none()
                        };
                        frame(p, c, t, active, res.hovered());
                        if i == 0 {
                            res.on_hover_text(if patterns {
                                "Без узора"
                            } else {
                                "Стандартный цвет"
                            });
                        }
                    }
                    ui.add_space(6.);
                }
            });
    }
}

impl Desk {
    fn accent_preview(
        &mut self,
        p: &Painter,
        r: Rect,
        edit: &Edit,
        prefs: &Prefs,
        name: &str,
        chat: ChatId,
    ) {
        let t = Theme::styled(edit.night, prefs.style());
        let c = r.center();
        if edit.profile {
            let front = if !edit.chosen.empty() {
                self.accents
                    .backdrop(&edit.chosen, t)
                    .draw(p, r, &mut self.images, t, true)
            } else {
                p.rect_filled(r, 16, t.surface);
                t
            };
            let radius = (r.height() * 0.243).clamp(18., 34.);
            let at = c - vec2(0., 13.);
            p.circle_filled(at, radius + 2., alpha(Color32::WHITE, 126));
            if let Some(photo) = self
                .chats
                .get(&chat)
                .and_then(|v| v.photo_id)
                .filter(|_| prefs.auto_avatars)
                && let Some(tex) = self.images.get(ImageKey::Avatar(chat, photo), true)
            {
                pictures::picture(
                    p,
                    centered(at, 2. * radius, 2. * radius),
                    &tex,
                    radius.round() as u8,
                    true,
                )
            } else {
                p.circle_filled(at, radius, rgb(0x487fca));
                text(
                    p,
                    at,
                    Align2::CENTER_CENTER,
                    initials(name),
                    bold(radius * 0.7),
                    Color32::WHITE,
                );
            }
            center_text(
                p,
                c + vec2(0., radius + 5.),
                r.width() - 30.,
                name,
                bold(16.),
                front.text,
            );
        } else {
            p.rect_filled(r, 15, t.surface);
            let outer = centered(c, (r.width() - 30.).min(336.), (r.height() - 16.).min(101.));
            p.rect_filled(outer, 13, t.incoming);
            let q = xy(
                outer.left() + 11.,
                outer.top() + 9.,
                outer.width() - 22.,
                45.,
            );
            let brush = self
                .accents
                .brush(chat, Some(&edit.chosen), edit.night, t.incoming);
            p.rect_filled(q, 7, alpha(brush.main, 23));
            brush.stripe(p, q);
            brush.decor(p, q, &mut self.images, true);
            line(
                p,
                q.min + vec2(11., 13.),
                q.width() - 25.,
                name,
                bold(13.),
                brush.main,
            );
            line(
                p,
                q.min + vec2(11., 31.),
                q.width() - 18.,
                "Встречаемся на набережной?",
                normal(13.),
                t.soft,
            );
            line(
                p,
                outer.left_bottom() + vec2(14., -16.),
                outer.width() - 26.,
                "Да, буду там к пяти!",
                normal(14.),
                t.text,
            );
        }
    }
    pub(in crate::ui::home) fn accent_form(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
        chat: ChatId,
    ) {
        if self.obscured || prefs.streamer {
            self.sheet = Sheet::None;
            return;
        }
        let Some(mut edit) = self.accents.editor.take() else {
            self.sheet = Sheet::None;
            return;
        };
        let p = ui.painter().clone();
        let b = xy(r.left(), r.bottom() - 42., r.width(), 42.);
        let Some(owner) = edit.owner.as_ref() else {
            let retry = if self.accents.loading.is_some() {
                paragraph(&p, r, "Загружаю палитры…", t);
                false
            } else {
                paragraph(
                    &p,
                    r,
                    self.accents
                        .error
                        .as_deref()
                        .unwrap_or("Нет доступа к оформлению"),
                    t,
                );
                button(ui, "retry-color", b, "Обновить", true, t).clicked()
            };
            self.accents.editor = Some(edit);
            if retry {
                self.open_accents(chat, prefs)
            }
            return;
        };
        let name = if chat == self.me {
            self.name.clone()
        } else {
            self.chats
                .get(&chat)
                .map_or_else(|| "Профиль".into(), |v| v.title.clone())
        };
        let group = owner.kind == Kind::Group;
        let waiting = self.accents.saving.is_some();
        let tabs = xy(r.left(), r.top(), r.width() - 50., 34.);
        if !edit.confirming && !group {
            p.rect_filled(tabs, 10, t.surface);
            for (i, label) in ["Сообщения", "Профиль"].into_iter().enumerate() {
                let slot = xy(
                    tabs.left() + i as f32 * tabs.width() / 2.,
                    tabs.top(),
                    tabs.width() / 2.,
                    tabs.height(),
                )
                .shrink(2.);
                let res = hit(ui, ("accent-kind", i), slot);
                if res.clicked() && edit.profile != (i == 1) {
                    edit.profile = i == 1;
                    std::mem::swap(&mut edit.chosen, &mut edit.other);
                    self.accents.error = None;
                }
                let active = edit.profile == (i == 1);
                if active || res.hovered() {
                    p.rect_filled(slot, 8, if active { t.panel } else { t.hover });
                }
                center_text(
                    &p,
                    slot.center(),
                    slot.width() - 4.,
                    label,
                    bold(13.),
                    if active { t.accent } else { t.soft },
                );
            }
        } else {
            line(
                &p,
                tabs.left_center(),
                tabs.width(),
                if group {
                    "Профиль группы"
                } else if edit.profile {
                    "Цвет профиля"
                } else {
                    "Цвет сообщений"
                },
                bold(15.),
                t.text,
            );
        }
        if icon_button(
            ui,
            "accent-night",
            r.min + vec2(r.width() - 19., 17.),
            if edit.night { Icon::Sun } else { Icon::Moon },
            "Сменить освещение превью",
            t,
        )
        .clicked()
        {
            edit.night = !edit.night
        }
        let preview = xy(
            r.left(),
            tabs.bottom() + 12.,
            r.width(),
            (r.height() * 0.25).clamp(104., 134.),
        );
        self.accent_preview(&p, preview, &edit, prefs, &name, chat);
        let controls = Rect::from_min_max(
            preview.left_bottom() + vec2(0., 8.),
            b.right_top() - vec2(0., 39.),
        );
        let check = owner.check(&self.accents.book, edit.profile, &edit.chosen);
        let altered = owner.current.get(edit.profile) != &edit.chosen;
        let issue = check.err();
        let note = if let Some(err) = self.accents.error.as_deref() {
            err.to_string()
        } else if let Some(reason) = issue.as_ref() {
            reason.clone()
        } else if owner.kind == Kind::Saved {
            "Изменение будет видно другим пользователям".into()
        } else {
            format!("Уровень чата · {}", owner.level)
        };
        let failed = self.accents.error.is_some();
        if edit.confirming {
            paragraph(
                &p,
                controls,
                if edit.profile {
                    "Применить это оформление профиля в Telegram?"
                } else {
                    "Применить цвет имени, ответов и ссылок в Telegram?"
                },
                t,
            );
        } else {
            let old = edit.chosen.clone();
            edit.swatches(ui, controls, t, &self.accents.book, &mut self.images);
            if old != edit.chosen {
                self.accents.error = None;
                ui.ctx().request_repaint()
            }
        }
        let status = xy(r.left(), b.top() - 34., r.width(), 26.);
        line(
            &p,
            status.left_center(),
            status.width(),
            &note,
            normal(12.5),
            if failed { t.red } else { t.dim },
        );
        hit(ui, "accent-note", status).on_hover_text(note);
        let half = b.width() * 0.5 - 5.;
        let back = xy(b.left(), b.top(), half, b.height());
        let go = xy(b.right() - half, b.top(), half, b.height());
        let mut save = false;
        let mut retry = false;
        if waiting {
            center_text(&p, b.center(), b.width(), "Сохраняю…", bold(14.), t.dim);
        } else {
            if button(
                ui,
                "back-color",
                back,
                if edit.confirming {
                    "Назад"
                } else {
                    "Закрыть"
                },
                false,
                t,
            )
            .clicked()
            {
                if edit.confirming {
                    edit.confirming = false
                } else {
                    self.sheet = Sheet::None
                }
            }
            if failed {
                retry = button(ui, "reload-color", go, "Обновить", true, t).clicked();
            } else if issue.is_none() && altered {
                save = button(
                    ui,
                    ("apply-color", edit.confirming),
                    go,
                    if edit.confirming {
                        "Сохранить"
                    } else {
                        "Продолжить"
                    },
                    true,
                    t,
                )
                .clicked();
            } else {
                p.rect_filled(go, 11, t.surface);
                center_text(&p, go.center(), go.width(), "Продолжить", bold(14.), t.dim);
            }
        }
        self.accents.editor = Some(edit);
        if save {
            self.commit_accent(prefs)
        } else if retry {
            self.open_accents(chat, prefs)
        }
    }
}
