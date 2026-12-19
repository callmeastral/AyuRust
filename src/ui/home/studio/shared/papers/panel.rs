use super::*;
mod custom;
pub(super) mod grid;
enum Intent {
    Close,
    Refresh,
    Save,
}

fn message(p: &Painter, r: Rect, copy: &str, color: Color32, size: f32) {
    let mut job =
        egui::text::LayoutJob::simple(copy.into(), normal(size), color, r.width().min(422.));
    job.halign = Align::Center;
    let g = p.layout_job(job);
    p.galley(r.center() - vec2(0., g.size().y * 0.5), g, color);
}
fn dialogue(p: &Painter, r: Rect, t: Theme) {
    for (right, label) in [(false, "Как тебе этот фон?"), (true, "Мне нравится!")]
    {
        let width = p.layout_no_wrap(label.into(), normal(14.), t.text).size().x + 27.;
        let rect = xy(
            if right {
                r.right() - width - 13.
            } else {
                r.left() + 13.
            },
            if right {
                r.bottom() - 43.
            } else {
                r.top() + 10.
            },
            width,
            33.,
        );
        if right {
            t.outgoing_rect(p, rect, 14)
        } else {
            p.rect_filled(rect, 14, t.incoming);
        }
        center_text(p, rect.center(), width - 12., label, normal(14.), t.text);
    }
}
struct Layout {
    r: Rect,
    t: Theme,
    hidden: bool,
}
impl Editor {
    fn prompt(&self, page: &ThemePage, hidden: bool) -> String {
        let mut body = if self.revert {
            "Вернуть у себя фон, который был до изменения собеседником?".to_owned()
        } else if self.select.is_none() {
            if page.wall.role == PaperRole::Channel {
                "Убрать фон для всех участников чата?"
            } else {
                "Сбросить фон этого чата у себя в Telegram?"
            }
            .to_owned()
        } else if page.wall.role == PaperRole::Channel {
            "Применить этот фон для всех участников? Telegram проверит права и уровень голосов."
                .into()
        } else if self.both {
            "Установить фон для обоих? Он сразу изменится и у собеседника.".into()
        } else {
            "Изменить фон у себя? Собеседник увидит служебное сообщение с предложением этого фона."
                .into()
        };
        if matches!(
            self.select.as_ref().map(|p| &p.source),
            Some(PaperSource::Upload)
        ) {
            body.push_str(
                "\nВ чат загрузится фото без размытия. Эффект меняет только отображение.",
            );
        }
        if hidden {
            body.push_str("\nЗдесь останется локальное оформление.")
        }
        body
    }
    fn show(
        &mut self,
        ui: &mut Ui,
        layout: Layout,
        page: &ThemePage,
        canvas: &mut Canvas,
        visible: &mut Vec<PaperFile>,
        prefs: &Prefs,
    ) -> Option<Intent> {
        let Layout { r, t, hidden } = layout;
        let p = ui.painter().clone();
        let theme = super::super::panel::skin(page, &page.current, prefs, self.dark).theme;
        let preview = xy(
            r.left(),
            r.top() + 38.,
            r.width(),
            (r.height() * 0.246).clamp(91., 157.),
        );
        if let Some(paper) = &self.select {
            canvas.draw(
                &p,
                preview,
                View {
                    paper,
                    page,
                    t: theme,
                    mode: Mode::Preview(self.picked.as_ref().map(|(tex, _)| tex)),
                },
            );
        } else {
            p.rect_filled(preview, 14, theme.back);
        }
        dialogue(&p, preview, theme);
        p.rect_stroke(
            preview,
            14,
            Stroke::new(1., alpha(t.dim, 49)),
            StrokeKind::Inside,
        );
        let back = xy(r.left(), r.bottom() - 42., r.width() * 0.36, 42.);
        let save = Rect::from_min_max(back.right_top() + vec2(10., 0.), r.max);
        let body = Rect::from_min_max(
            preview.left_bottom() + vec2(0., 10.),
            save.right_top() - vec2(0., 9.),
        );
        if self.confirming {
            message(
                &p,
                body,
                &self.prompt(page, hidden),
                t.text,
                if r.height() < 480. { 14. } else { 15. },
            );
            if button(ui, "paper-return", back, "Назад", false, t).clicked() {
                self.confirming = false
            }
            if button(
                ui,
                "paper-commit",
                save,
                if self.revert {
                    "Вернуть"
                } else if self.select.is_none() {
                    "Сбросить"
                } else {
                    "Применить"
                },
                true,
                t,
            )
            .clicked()
            {
                return Some(Intent::Save);
            }
            return None;
        }
        let tab_rect = xy(body.left(), body.top(), body.width(), 35.);
        p.rect_filled(tab_rect, 10, t.surface);
        for (i, (tab, label)) in [
            (Tab::Colors, "Цвета"),
            (Tab::Library, "Telegram"),
            (Tab::Custom, "Настроить"),
        ]
        .into_iter()
        .enumerate()
        {
            let width = (tab_rect.width() - 4.) / 3.;
            let rect = xy(
                tab_rect.left() + 2. + i as f32 * width,
                tab_rect.top() + 2.,
                width,
                31.,
            );
            let res = hit(ui, ("paper-tab", i), rect);
            if res.clicked() && self.tab != tab {
                self.tab = tab;
                self.scroll.jump(0.);
            }
            let on = self.tab == tab;
            if on || res.hovered() {
                p.rect_filled(rect, 9, if on { t.panel } else { t.hover });
            }
            center_text(
                &p,
                rect.center(),
                width - 6.,
                label,
                bold(13.5),
                if on { t.accent } else { t.soft },
            );
        }
        let status = xy(body.left(), body.bottom() - 32., body.width(), 32.);
        let area = Rect::from_min_max(
            tab_rect.left_bottom() + vec2(0., 10.),
            status.right_top() - vec2(0., 4.),
        );
        if self.tab == Tab::Custom {
            self.custom(ui, area, t)
        } else {
            self.tiles(
                ui,
                Layout { r: area, t, hidden },
                page,
                canvas,
                visible,
                prefs,
            )
        }
        let file = self.select.as_ref().and_then(ChatPaper::file);
        let failed = file.is_some_and(|v| canvas.failed.contains(&(v, false)));
        let loading = file.is_some_and(|v| !canvas.has(v, false));
        let offer = self
            .proposed
            .as_ref()
            .is_some_and(|(_, v)| self.select.as_ref().is_some_and(|p| p.matches_offer(v)));
        let enable = self.change(page).is_some() && !loading;
        if failed {
            line(
                &p,
                status.left_center(),
                status.width() - 48.,
                "Не удалось загрузить фон",
                normal(13.),
                t.red,
            );
            if icon_button(
                ui,
                "retry-wall",
                status.right_center() - vec2(17., 0.),
                Icon::Refresh,
                "Загрузить снова",
                t,
            )
            .clicked()
                && let Some(k) = file
            {
                canvas.failed.remove(&(k, false));
            }
        } else if matches!(page.wall.role, PaperRole::User { premium: true })
            && self.select.is_some()
            && !offer
            && !loading
        {
            line(
                &p,
                status.left_center(),
                status.width() - 58.,
                "Установить для обоих",
                normal(14.),
                t.text,
            );
            toggle(
                ui,
                "paper-both",
                centered(status.right_center() - vec2(23., 0.), 46., 32.),
                &mut self.both,
                t,
            );
        } else {
            let caption = if loading {
                "Загружаем фон…"
            } else if page.wall.role == PaperRole::View {
                "В этом чате доступен только просмотр"
            } else if self.revert {
                "Восстановить предыдущий фон у себя"
            } else if offer {
                "Фон из сообщения собеседника"
            } else if page.wall.role == PaperRole::Channel {
                "Фон для всех участников"
            } else if hidden {
                "В этом чате действует локальное оформление"
            } else if self.select.is_none() {
                "Стандартный фон"
            } else {
                "Изменение будет видно в чате"
            };
            center_text(
                &p,
                status.center(),
                status.width(),
                caption,
                normal(13.),
                t.soft,
            );
        }
        if button(ui, "paper-cancel", back, "Отмена", false, t).clicked() {
            return Some(Intent::Close);
        }
        if enable {
            if button(ui, "paper-next", save, "Продолжить", true, t).clicked() {
                self.confirming = true
            }
        } else {
            p.rect_filled(save, 11, t.surface);
            center_text(
                &p,
                save.center(),
                save.width() - 12.,
                if page.wall.role == PaperRole::View {
                    "Только просмотр"
                } else if self.select == page.wall.current && !self.revert {
                    "Текущий фон"
                } else {
                    "Продолжить"
                },
                bold(14.),
                t.dim,
            );
        }
        None
    }
}
impl Desk {
    pub(in crate::ui::home) fn paper_panel(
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
        let state = &mut self.studio.shared;
        let lib = &mut state.papers;
        let Some(e) = lib.editor.as_mut().filter(|v| v.chat == chat) else {
            self.sheet = Sheet::None;
            return;
        };
        let p = ui.painter().clone();
        let title = self
            .chats
            .get(&chat)
            .map(|v| v.title.as_str())
            .unwrap_or_default();
        line(
            &p,
            r.min + vec2(0., 13.),
            r.width() - 88.,
            title,
            bold(15.),
            t.text,
        );
        let saving = lib.writing.is_some();
        if saving || lib.pending.is_some() || e.picking.is_some() {
            center_text(
                &p,
                r.center(),
                r.width(),
                if saving {
                    "Сохраняем фон…"
                } else if e.picking.is_some() {
                    "Выберите фотографию…"
                } else {
                    "Загружаем фоны…"
                },
                normal(15.),
                t.soft,
            );
            return;
        }
        let top = r.right_top() + vec2(-17., 13.);
        if icon_button(
            ui,
            "paper-light",
            top - vec2(39., 0.),
            if e.dark { Icon::Sun } else { Icon::Moon },
            "Светлый или тёмный просмотр",
            t,
        )
        .clicked()
        {
            e.dark = !e.dark;
        }
        let msg = e.proposed.as_ref().map(|(id, _)| *id);
        let action = if icon_button(ui, "paper-refresh", top, Icon::Refresh, "Обновить", t)
            .clicked()
        {
            Some(Intent::Refresh)
        } else if e.issue.is_some() || !state.cache.contains_key(&chat) {
            message(
                &p,
                r.shrink2(vec2(10., 55.)),
                e.issue.as_deref().unwrap_or("Фон чата изменился"),
                t.red,
                15.,
            );
            button(
                ui,
                "paper-error",
                xy(r.left(), r.bottom() - 42., r.width(), 42.),
                "Обновить",
                true,
                t,
            )
            .clicked()
            .then_some(Intent::Refresh)
        } else {
            let page = &state.cache[&chat].page;
            let hidden = !prefs.shared_themes || self.local.styles.contains_key(&chat);
            e.show(
                ui,
                Layout { r, t, hidden },
                page,
                &mut lib.canvas,
                &mut lib.visible,
                prefs,
            )
        };
        match action {
            Some(Intent::Refresh) => self.open_papers(chat, msg, prefs),
            Some(Intent::Save) => self.save_paper(chat, prefs),
            Some(Intent::Close) => self.sheet = Sheet::None,
            None => (),
        }
    }
}
