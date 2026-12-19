use super::*;

fn kind(item: &InlineResult) -> &'static str {
    match item.kind.as_str() {
        "photo" => "Фото",
        "video" => "Видео",
        "audio" => "Музыка",
        "voice" => "Голосовое",
        "gif" | "mpeg4_gif" => "GIF",
        "sticker" => "Стикер",
        "article" => "Текст",
        "contact" => "Контакт",
        "location" | "venue" => "Место",
        "document" => "Файл",
        "game" => "Игра",
        _ => "Материал",
    }
}

impl Desk {
    pub(in crate::ui::home) fn inline_panel(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
    ) {
        if prefs.streamer {
            text(
                ui.painter(),
                r.center(),
                Align2::CENTER_CENTER,
                "Поиск скрыт в режиме стримера",
                normal(14.),
                t.soft,
            );
            return;
        }
        if self.inline.chat.is_none() {
            self.inline_destination(ui, r, t, prefs);
            return;
        }
        if self.inline.selected.is_some() {
            self.inline_review(ui, r, t, prefs);
            return;
        }
        let p = ui.painter().clone();
        let v = &mut self.inline;
        let mut y = r.top();
        let x = r.left();
        let w = r.width();
        let dest = v
            .chat
            .and_then(|id| self.chats.get(&id))
            .map_or("Чат", |c| c.title.as_str());
        icon(&p, Icon::Chat, pos2(x + 10., y + 10.), 17., t.accent);
        line(
            &p,
            pos2(x + 29., y + 10.),
            w - 30.,
            format!("Получатель · {dest}"),
            bold(14.),
            t.text,
        );
        y += 32.;
        let mut go = false;
        let mut reset = false;
        if v.bot.is_some() {
            let bot = v
                .owner
                .as_ref()
                .map(|c| c.username.as_str())
                .unwrap_or(v.username.as_str());
            let label = if bot.is_empty() {
                format!("Бот из сообщения · {}", v.bot.unwrap_or_default())
            } else {
                format!("@{bot}")
            };
            line(&p, pos2(x, y + 14.), w, label, bold(15.), t.accent);
            y += 39.;
        } else {
            let name = field(
                ui,
                "inline-name",
                xy(x, y, w, 39.),
                &mut v.username,
                "@имя_бота",
                false,
                t,
            );
            if v.focus && v.username.is_empty() {
                name.request_focus();
                v.focus = false;
            }
            reset |= name.changed();
            if name.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                v.focus = true;
            }
            y += 48.;
        }
        let q = field(
            ui,
            "inline-q",
            xy(x, y, w - 96., 40.),
            &mut v.query,
            "Поисковый запрос",
            false,
            t,
        );
        if v.focus {
            q.request_focus();
            v.focus = false;
        }
        reset |= q.changed();
        if q.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            go = true;
        }
        if button(
            ui,
            "inline-search",
            xy(r.right() - 86., y, 86., 40.),
            "Найти",
            true,
            t,
        )
        .clicked()
        {
            go = true;
        }
        y += 52.;
        if reset {
            self.abort_list();
        }
        if go {
            self.run_inline(false);
        }
        let v = &self.inline;
        if let Some(bot) = &v.owner {
            line(
                &p,
                pos2(x, y + 10.),
                w,
                format!(
                    "{}   ·   @{}   ·   {}",
                    bot.title,
                    bot.username,
                    v.items.len()
                ),
                bold(13.),
                t.accent,
            );
        } else {
            line(
                &p,
                pos2(x, y + 10.),
                w,
                "Бот получит запрос после запуска поиска",
                normal(13.),
                t.soft,
            );
        }
        y += 25.;
        if !v.error.is_empty() {
            line(&p, pos2(x, y + 12.), w, &v.error, normal(12.5), t.red);
            y += 29.;
        }
        if v.items.is_empty() && v.pm.is_none() {
            let at = pos2(r.center().x, (r.bottom() + y) * 0.5);
            if v.ticket.is_some() {
                ui.place(
                    centered(at, 36., 36.),
                    Spinner::new().size(28.).color(t.accent),
                );
            } else {
                icon(&p, Icon::Search, at - vec2(0., 24.), 32., t.dim);
                let label = if v.owner.is_some() {
                    "Ничего не найдено"
                } else {
                    "Результаты появятся здесь"
                };
                text(
                    &p,
                    at + vec2(0., 17.),
                    Align2::CENTER_CENTER,
                    label,
                    normal(15.),
                    t.soft,
                );
            }
            return;
        }
        let mut list = child(ui, "inline-items", xy(x, y, w, (r.bottom() - y).max(45.)));
        let mut picked = None;
        let mut more = false;
        let mut visible = Vec::new();
        let mut pm = false;
        ScrollArea::vertical()
            .id_salt(("inline-result", v.turn))
            .auto_shrink(false)
            .show(&mut list, |ui| {
                let width = ui.available_width() - 4.;
                if let Some((label, _)) = &v.pm {
                    let (strip, _) = ui.allocate_exact_size(vec2(width, 42.), Sense::hover());
                    if button(ui, "pm", strip, label, false, t).clicked() {
                        pm = true;
                    }
                }
                let cols = if v.gallery {
                    (width / 132.).floor().max(2.) as usize
                } else {
                    1
                };
                let height = if v.gallery { 143. } else { 79. };
                for (row, group) in v.items.chunks(cols).enumerate() {
                    let (strip, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
                    if !ui.is_rect_visible(strip) {
                        continue;
                    }
                    for (col, item) in group.iter().enumerate() {
                        let i = row * cols + col;
                        visible.push(i);
                        let w = width / cols as f32;
                        let rect = xy(
                            strip.left() + col as f32 * w,
                            strip.top(),
                            w - 4.,
                            height - 3.,
                        );
                        let res = hit(ui, ("item", v.turn, i), rect);
                        let p = ui.painter();
                        p.rect_filled(rect, 13, if res.hovered() { t.selected } else { t.surface });
                        let pic = if v.gallery {
                            rect.shrink(5.)
                                .shrink2(vec2(0., 15.))
                                .translate(vec2(0., -15.))
                        } else {
                            xy(rect.left() + 8., rect.top() + 8., 60., 60.)
                        };
                        if let Some(handle) = v.images.get(&i) {
                            pictures::picture(p, pic, handle, 10, true);
                        } else {
                            p.rect_filled(pic, 10, t.panel);
                            icon(
                                p,
                                if v.gallery { Icon::Image } else { Icon::File },
                                pic.center(),
                                23.,
                                t.dim,
                            );
                        }
                        let title = if item.title.is_empty() {
                            kind(item)
                        } else {
                            &item.title
                        };
                        if v.gallery {
                            line(
                                p,
                                pos2(rect.left() + 9., rect.bottom() - 17.),
                                w - 22.,
                                title,
                                bold(12.5),
                                t.text,
                            );
                        } else {
                            let x = pic.right() + 12.;
                            let w = rect.right() - x - 15.;
                            line(p, pos2(x, rect.top() + 17.), w, title, bold(14.), t.text);
                            let desc = if item.description.is_empty() {
                                &item.message
                            } else {
                                &item.description
                            };
                            line(p, pos2(x, rect.top() + 38.), w, desc, normal(12.5), t.soft);
                            line(
                                p,
                                pos2(x, rect.top() + 58.),
                                w,
                                kind(item),
                                normal(11.5),
                                t.accent,
                            );
                        }
                        if res.clicked() {
                            picked = Some(i);
                        }
                    }
                }
                if v.next.is_some() {
                    let (strip, _) = ui.allocate_exact_size(vec2(width, 39.), Sense::hover());
                    if v.ticket.is_none()
                        && button(ui, "more-inline", strip, "Показать ещё", false, t).clicked()
                    {
                        more = true;
                    } else if v.ticket.is_some() {
                        ui.place(centered(strip.center(), 27., 27.), Spinner::new().size(20.));
                    }
                }
            });
        if pm {
            self.start_inline_dialog();
            return;
        }
        if prefs.auto_photos {
            self.load_inline_images(&visible);
        }
        if let Some(i) = picked {
            self.select_inline(i);
        } else if more {
            self.run_inline(true);
        }
    }
}

impl Desk {
    fn inline_review(&mut self, ui: &mut Ui, r: Rect, t: Theme, prefs: &Prefs) {
        let v = &self.inline;
        let Some(i) = v.selected else {
            return;
        };
        let (Some(item), Some(bot)) = (v.items.get(i), v.owner.as_ref()) else {
            return;
        };
        let p = ui.painter().clone();
        let busy = v.sending.is_some();
        let room = v
            .chat
            .and_then(|id| self.chats.get(&id))
            .map_or("Чат", |c| c.title.as_str());
        let top = r.min + vec2(13., 15.);
        if icon_button(ui, "inline-back", top, Icon::Back, "К результатам", t).clicked() && !busy
        {
            self.inline.selected = None;
            self.inline.error.clear();
            return;
        }
        line(
            &p,
            top + vec2(27., 0.),
            r.width() - 45.,
            format!("Через @{}   ·   {}", bot.username, kind(item)),
            bold(14.),
            t.accent,
        );
        let at = pos2(r.left(), r.bottom() - 85.);
        line(
            &p,
            at,
            r.width(),
            format!("Получатель · {room}"),
            bold(14.),
            t.text,
        );
        let status = if let Some(msg) = item.unavailable {
            msg
        } else if !v.error.is_empty() {
            &v.error
        } else if v.silent || prefs.silent {
            "Без звука"
        } else {
            "Имя бота будет видно в сообщении"
        };
        let warning = item.unavailable.is_some() || !v.error.is_empty();
        line(
            &p,
            at + vec2(0., 22.),
            r.width(),
            status,
            normal(12.5),
            if warning { t.red } else { t.soft },
        );
        let bar = xy(r.left(), r.bottom() - 43., r.width(), 43.);
        let send = if busy {
            ui.place(centered(bar.center(), 36., 36.), Spinner::new().size(25.));
            false
        } else if item.unavailable.is_some() {
            if button(
                ui,
                "inline-unavailable",
                bar,
                "Вернуться к результатам",
                false,
                t,
            )
            .clicked()
            {
                self.inline.selected = None;
                return;
            }
            false
        } else {
            button(ui, "inline-post", bar, "Отправить в чат", true, t).clicked()
        };
        let body = xy(
            r.left(),
            r.top() + 46.,
            r.width(),
            (r.height() - 155.).max(55.),
        );
        let mut scroll = child(ui, "inline-preview", body);
        ScrollArea::vertical()
            .id_salt(("review", i))
            .show(&mut scroll, |ui| {
                if let Some(image) = v.images.get(&i) {
                    let w = ui.available_width().min(505.);
                    let (r, _) = ui.allocate_exact_size(
                        vec2(w, 186_f32.min(body.height() * 0.6)),
                        Sense::hover(),
                    );
                    ui.painter().rect_filled(r, 14, t.surface);
                    pictures::picture(ui.painter(), r, image, 13, false);
                    ui.add_space(9.);
                }
                if !item.title.is_empty() {
                    ui.add(
                        Label::new(RichText::new(&item.title).size(17.).strong().color(t.text))
                            .wrap(),
                    );
                }
                if !item.description.is_empty() && item.description != item.message {
                    ui.add(
                        Label::new(RichText::new(&item.description).size(13.5).color(t.soft))
                            .wrap(),
                    );
                }
                if !item.message.is_empty() && item.message != item.title {
                    ui.add_space(9.);
                    ui.add(Label::new(RichText::new(&item.message).size(15.).color(t.text)).wrap());
                }
                if !item.url.is_empty() {
                    ui.add_space(8.);
                    ui.add(Label::new(RichText::new(&item.url).size(13.).color(t.accent)).wrap());
                }
                if !item.buttons.is_empty() {
                    ui.add_space(9.);
                    ui.add(
                        Label::new(
                            RichText::new(format!("Кнопки бота · {}", item.buttons.join("  /  ")))
                                .size(13.)
                                .color(t.soft),
                        )
                        .wrap(),
                    );
                }
            });
        self.load_inline_images(&[i]);
        if send {
            self.send_inline(prefs);
        }
    }

    fn inline_destination(&mut self, ui: &mut Ui, r: Rect, t: Theme, prefs: &Prefs) {
        let v = &mut self.inline;
        let f = field(
            ui,
            "inline-chat",
            xy(r.left(), r.top(), r.width(), 41.),
            &mut v.filter,
            "Выберите чат для результата",
            false,
            t,
        );
        if std::mem::take(&mut v.focus) {
            f.request_focus();
        }
        let key = v.filter.trim().to_lowercase();
        let mut chosen = None;
        let mut body = child(
            ui,
            "receivers",
            xy(r.left(), r.top() + 54., r.width(), r.height() - 54.),
        );
        let choices = self
            .order
            .iter()
            .filter_map(|id| self.chats.get(id))
            .filter(|c| {
                allowed(c, v.bot, &v.targets)
                    && (key.is_empty()
                        || c.title.to_lowercase().contains(&key)
                        || c.username
                            .to_lowercase()
                            .contains(key.trim_start_matches('@')))
            })
            .collect::<Vec<_>>();
        if choices.is_empty() {
            text(
                ui.painter(),
                r.center(),
                Align2::CENTER_CENTER,
                "Нет подходящих чатов",
                normal(14.),
                t.soft,
            );
        }
        ScrollArea::vertical().show_rows(&mut body, 57., choices.len(), |ui, rows| {
            for n in rows {
                let c = choices[n];
                let (row, _) =
                    ui.allocate_exact_size(vec2(ui.available_width() - 5., 57.), Sense::hover());
                let pick = hit(ui, ("inline-peer", c.id), row);
                if pick.hovered() {
                    ui.painter().rect_filled(row, 11, t.hover);
                }
                let at = row.left_center() + vec2(26., 0.);
                self.images.avatar(ui.painter(), at, 39., c, prefs, t);
                line(
                    ui.painter(),
                    at + vec2(30., -9.),
                    row.width() - 70.,
                    &c.title,
                    bold(14.),
                    t.text,
                );
                line(
                    ui.painter(),
                    at + vec2(30., 10.),
                    row.width() - 70.,
                    c.kind.label(),
                    normal(12.5),
                    t.soft,
                );
                if pick.clicked() {
                    chosen = Some(c.id);
                }
            }
        });
        if let Some(id) = chosen {
            v.chat = Some(id);
            v.focus = true;
        }
    }
    fn start_inline_dialog(&mut self) {
        let Some(bot) = self.inline.owner.clone() else {
            return;
        };
        let Some((_, param)) = self.inline.pm.clone() else {
            return;
        };
        if param.len() > 64
            || !param
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            self.notify("Некорректная команда запуска");
            return;
        }
        let id = bot.id;
        if !self.chats.contains_key(&id) {
            self.merge_dialogs(vec![bot]);
        }
        self.sheet = Sheet::None;
        self.select(id);
        if !self.draft.empty() || self.draft.reply.is_some() || self.draft.edit.is_some() {
            self.notify("Сохранён прежний черновик");
            return;
        }
        self.draft.text = format!("/start {param}");
        self.focus_composer = true;
        self.changed();
        self.notify("Команда добавлена в черновик бота");
    }
}
