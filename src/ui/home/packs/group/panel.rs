use super::*;
struct Render<'a> {
    t: Theme,
    prefs: &'a Prefs,
    images: &'a mut pictures::Pictures,
    demo: bool,
}
fn paragraph(p: &Painter, r: Rect, s: &str, t: Color32, size: f32) {
    let mut job = egui::text::LayoutJob::simple(s.to_owned(), normal(size), t, r.width().min(389.));
    job.halign = Align::Center;
    let g = p.layout_job(job);
    p.galley(r.center() - vec2(0., g.size().y / 2.), g, t);
}
impl Render<'_> {
    fn row(&mut self, p: &Painter, r: Rect, pack: &Pack) {
        let start = r.left_center() + vec2(26., 0.);
        self.images
            .cover(p, centered(start, 42., 42.), pack, self.t, self.prefs);
        let w = (r.width() - 60.).max(20.);
        line(
            p,
            start + vec2(32., -11.),
            w,
            &pack.title,
            bold(14.5),
            self.t.text,
        );
        line(
            p,
            start + vec2(32., 11.),
            w,
            format!("{}  ·  {}", pack.count, pack.slug),
            normal(13.),
            self.t.soft,
        );
    }
    fn review(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        current: Option<&Pack>,
        review: &mut Preview,
    ) -> Option<Action> {
        let t = self.t;
        let p = ui.painter().clone();
        let back = xy(r.left(), r.bottom() - 42., r.width() * 0.38, 42.);
        let apply = Rect::from_min_max(back.right_top() + vec2(9., 0.), r.max);
        if button(ui, "gs-back", back, "Назад", false, t).clicked() {
            return Some(Action::Back);
        }
        if let Some(pack) = review.candidate.as_ref() {
            let header = xy(r.left(), r.top(), r.width(), 64.);
            p.rect_filled(header, 12, t.surface);
            self.row(&p, header, pack);
            let wording = if let Some(previous) = current {
                format!(
                    "Заменить «{}» для участников группы?",
                    previous.title.chars().take(40).collect::<String>()
                )
            } else {
                "Назначить этот набор для всех участников группы?".into()
            };
            let text = xy(r.left(), back.top() - 60., r.width(), 50.);
            paragraph(&p, text, &wording, t.text, 14.);
            let area = Rect::from_min_max(
                header.left_bottom() + vec2(0., 10.),
                text.right_top() - vec2(0., 7.),
            );
            let inner = child(ui, "group-pack-preview", area);
            let cols = (area.width() / if pack.emojis { 58. } else { 84. })
                .floor()
                .max(3.) as usize;
            let cell = (area.width() - 9.) / cols as f32;
            let rows = review.items.len().div_ceil(cols);
            review
                .scroll
                .resize((rows as f32 * cell) as f64, area.height() as f64);
            scroll_input(&inner, area, &mut review.scroll, self.prefs.motion(), true);
            let offset = review.scroll.offset() as f32;
            let painter = inner.painter();
            let first = (offset / cell) as usize;
            let end = rows.min(first + (area.height() / cell).ceil() as usize + 1);
            for (i, doc) in review
                .items
                .iter()
                .enumerate()
                .take(end * cols)
                .skip(first * cols)
            {
                let tile = xy(
                    area.left() + cell * (i % cols) as f32,
                    area.top() + cell * (i / cols) as f32 - offset,
                    cell,
                    cell,
                )
                .shrink(5.);
                let res = inner.interact(
                    tile,
                    inner.scope_id().with(("group-spot", i)),
                    Sense::hover(),
                );
                if let Some(custom) = &doc.custom {
                    if !self
                        .images
                        .draw_emoji(painter, tile, doc.id, t.accent, self.prefs)
                    {
                        center_text(
                            painter,
                            tile.center(),
                            tile.width(),
                            &custom.alt,
                            normal(24.),
                            t.soft,
                        );
                    }
                } else {
                    stickers::draw(self.images, painter, tile, doc, t, self.demo, res.hovered());
                }
                if !doc.emoji.is_empty() {
                    res.on_hover_text(&doc.emoji);
                }
            }
            scrollbar(&inner, "gs-emoji-scroll", area, &mut review.scroll, t);
            if button(ui, "gs-commit", apply, "Назначить", true, t).clicked() {
                return Some(Action::Save);
            }
        } else if let Some(pack) = current {
            let header = xy(r.left(), r.top() + 14., r.width(), 67.);
            p.rect_filled(header, 12, t.surface);
            self.row(&p, header, pack);
            paragraph(
                &p,
                Rect::from_min_max(
                    header.left_bottom() + vec2(10., 0.),
                    apply.right_top() - vec2(10., 0.),
                ),
                "Открепить набор для всех участников группы? Личные коллекции останутся без изменений.",
                t.text,
                15.,
            );
            let mut danger = t;
            danger.action = t.red;
            if button(ui, "gs-unlink", apply, "Открепить", true, danger).clicked() {
                return Some(Action::Save);
            }
        }
        None
    }
}

impl Editor {
    fn draw(&mut self, ui: &mut Ui, r: Rect, render: &mut Render<'_>) -> Option<Action> {
        let t = render.t;
        let p = ui.painter().clone();
        let refresh = pos2(r.right() - 18., r.top() + 17.);
        if icon_button(ui, "gs-refresh", refresh, Icon::Refresh, "Обновить", t).clicked() {
            return Some(Action::Switch(self.emojis));
        }
        let tabs = xy(r.left(), r.top(), r.width() - 46., 36.);
        p.rect_filled(tabs, 11, t.surface);
        for (emoji, label) in [(false, "Стикеры"), (true, "Эмодзи")] {
            let w = (tabs.width() - 4.) / 2.;
            let rect = xy(
                tabs.left() + 2. + if emoji { w } else { 0. },
                r.top() + 2.,
                w,
                32.,
            );
            let res = hit(ui, ("gs-tab", emoji), rect);
            if self.emojis == emoji || res.hovered() {
                p.rect_filled(
                    rect,
                    9,
                    if self.emojis == emoji {
                        t.panel
                    } else {
                        t.hover
                    },
                );
            }
            center_text(
                &p,
                rect.center(),
                w - 10.,
                label,
                bold(14.),
                if self.emojis == emoji {
                    t.accent
                } else {
                    t.soft
                },
            );
            if res.clicked() && self.emojis != emoji {
                return Some(Action::Switch(emoji));
            }
        }
        let body = Rect::from_min_max(r.min + vec2(0., 49.), r.max);
        if self.load.is_some() {
            ui.place(centered(body.center(), 28., 28.), Spinner::new());
            return None;
        }
        let Some(page) = self.page.as_deref().filter(|_| !self.stale) else {
            paragraph(
                &p,
                body.shrink2(vec2(6., 51.)),
                self.error.as_deref().unwrap_or("Обновите список"),
                t.red,
                14.,
            );
            return button(
                ui,
                "gs-reload",
                xy(r.left(), r.bottom() - 41., r.width(), 41.),
                "Обновить",
                true,
                t,
            )
            .clicked()
            .then_some(Action::Switch(self.emojis));
        };
        let current = page.get(self.emojis);
        if let Some(preview) = &mut self.proposal {
            return render.review(ui, body, current, preview);
        }
        let card = xy(r.left(), body.top(), r.width(), 66.);
        p.rect_filled(card, 13, t.surface);
        if let Some(pack) = current {
            let remove = page.editable(self.emojis, true);
            let show =
                Rect::from_min_max(card.min, card.max - vec2(if remove { 46. } else { 0. }, 0.));
            let res = hit(ui, "gs-current", show);
            if res.hovered() {
                p.rect_filled(show, 13, t.hover);
            }
            render.row(
                &p,
                Rect::from_min_max(show.min, show.max - vec2(36., 0.)),
                pack,
            );
            icon(
                &p,
                Icon::Next,
                show.right_center() - vec2(15., 0.),
                17.,
                t.dim,
            );
            if res.on_hover_text("Открыть набор группы").clicked()
                && let Some(k) = page.selected(self.emojis)
            {
                return Some(Action::Use(k));
            }
            if remove
                && icon_button(
                    ui,
                    "gs-remove",
                    card.right_center() - vec2(23., 0.),
                    Icon::Close,
                    "Открепить от группы",
                    t,
                )
                .clicked()
            {
                return Some(Action::Remove);
            }
        } else {
            center_text(
                &p,
                card.center(),
                card.width() - 12.,
                "Набор не назначен",
                normal(14.),
                t.dim,
            );
        }
        if !page.editable(self.emojis, false) {
            let explanation = if !page.can_manage {
                if self.emojis{"Эмодзи из набора группы можно использовать здесь без Premium. Назначить набор может администратор с правом менять информацию."}else{"Откройте набор выше, чтобы отправить стикер в чат. Назначить набор могут администраторы группы."}.to_owned()
            } else if self.emojis {
                format!(
                    "Сейчас у группы уровень {}. Для набора эмодзи нужен уровень {}.",
                    page.level, page.needed
                )
            } else {
                "Telegram пока не разрешает назначить набор стикеров этой группе.".into()
            };
            paragraph(
                &p,
                Rect::from_min_max(card.left_bottom() + vec2(9., 7.), r.max - vec2(9., 0.)),
                &explanation,
                t.soft,
                15.,
            );
            return None;
        }
        let form = xy(r.left(), card.bottom() + 13., r.width() - 51., 39.);
        let input = field(
            ui,
            "gs-find",
            form,
            &mut self.filter,
            if self.emojis {
                "Имя или ссылка на эмодзи"
            } else {
                "Имя или ссылка на стикеры"
            },
            false,
            t,
        );
        if input.changed() {
            self.visible = None;
            self.scroll.jump(0.);
            self.error = None;
        }
        if icon_button(
            ui,
            "gs-lookup",
            form.right_center() + vec2(28., 0.),
            Icon::Search,
            "Открыть набор по ссылке или имени",
            t,
        )
        .clicked()
            || input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
        {
            return Some(Action::Inspect(self.filter.clone(), None));
        }
        let label = xy(r.left() + 3., form.bottom() + 8., r.width() - 6., 25.);
        line(
            &p,
            label.left_center(),
            label.width(),
            self.error.as_deref().unwrap_or("Мои наборы"),
            bold(13.),
            if self.error.is_some() { t.red } else { t.soft },
        );
        let foot = xy(r.left(), r.bottom() - 39., r.width(), 39.);
        let area = Rect::from_min_max(
            pos2(r.left(), label.bottom() + 2.),
            foot.right_top() - vec2(0., 3.),
        );
        let inner = child(ui, "group-sets-list", area);
        let list = self.visible.get_or_insert_with(|| {
            let query = self.filter.trim().to_lowercase();
            page.choices
                .iter()
                .enumerate()
                .filter(|(_, v)| {
                    v.emojis == self.emojis
                        && current.is_none_or(|s| s.id != v.id)
                        && (query.is_empty()
                            || v.slug.to_lowercase().contains(&query)
                            || v.title.to_lowercase().contains(&query))
                })
                .map(|(i, _)| i)
                .collect::<Vec<_>>()
        });
        let height = 58.;
        self.scroll
            .resize((height * list.len() as f32) as f64, area.height() as f64);
        scroll_input(&inner, area, &mut self.scroll, render.prefs.motion(), true);
        let offset = self.scroll.offset() as f32;
        let first = (offset / height) as usize;
        let painter = inner.painter();
        if list.is_empty() {
            paragraph(
                painter,
                area.shrink(4.),
                if self.filter.trim().is_empty() {
                    "Вставьте ссылку на другой набор и нажмите лупу."
                } else {
                    "Нажмите лупу, чтобы найти набор в Telegram."
                },
                t.dim,
                13.,
            );
        }
        for (i, &index) in list
            .iter()
            .enumerate()
            .skip(first)
            .take(1 + (area.height() / height).ceil() as usize)
        {
            let pack = &page.choices[index];
            let row = xy(
                area.left(),
                area.top() + i as f32 * height - offset,
                area.width() - 10.,
                height - 1.,
            );
            let res = hit(&inner, ("group-set", pack.id), row);
            if res.hovered() {
                painter.rect_filled(row, 12, t.hover);
            }
            render.row(
                painter,
                Rect::from_min_max(row.min, row.max - vec2(41., 0.)),
                pack,
            );
            icon(
                painter,
                Icon::Next,
                row.right_center() - vec2(20., 0.),
                17.,
                t.dim,
            );
            if res.clicked() {
                return Some(Action::Inspect(pack.slug.clone(), Some(pack.id)));
            }
        }
        scrollbar(&inner, "gs-list", area, &mut self.scroll, t);
        paragraph(
            &p,
            foot,
            if self.emojis {
                "Все участники могут использовать эти эмодзи в группе без Premium."
            } else {
                "Откройте набор, чтобы просмотреть его перед назначением."
            },
            t.soft,
            12.5,
        );
        None
    }
}
impl Desk {
    pub(in crate::ui::home) fn group_set_panel(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
        chat: ChatId,
    ) {
        if !self.can_view_sets(chat) || prefs.streamer {
            self.close_group_sets();
            return;
        }
        let demo = self.offline();
        let Some(edit) = self.packs.group.editor.as_mut().filter(|v| v.chat == chat) else {
            self.close_group_sets();
            return;
        };
        let title = &self.chats[&chat].title;
        line(
            ui.painter(),
            r.min + vec2(1., 12.),
            r.width() - 3.,
            title,
            bold(15.),
            t.text,
        );
        if self.packs.group.writing.is_some() {
            center_text(
                ui.painter(),
                r.center(),
                r.width(),
                "Сохраняем набор…",
                normal(15.),
                t.soft,
            );
            return;
        }
        let mut render = Render {
            t,
            prefs,
            images: &mut self.images,
            demo,
        };
        if let Some(action) = edit.draw(
            ui,
            Rect::from_min_max(r.min + vec2(0., 35.), r.max),
            &mut render,
        ) {
            self.group_action(chat, action, prefs);
        }
    }
}
