use super::super::sidebar::menu_item;
use super::*;

fn choices(what: &What, m: &Message) -> Vec<(What, String)> {
    let mut options = vec![];
    match what {
        What::Read => {}
        What::Reactions(_) => {
            options.push((What::Reactions(None), "Все реакции".into()));
            for item in m
                .reactions
                .iter()
                .filter(|v| v.count > 0 && v.key.ordinary())
            {
                options.push((
                    What::Reactions(Some(item.key.clone())),
                    format!("{}   ·   {}", item.key.label(), item.count),
                ));
            }
        }
        What::Votes(_) => {
            options.push((What::Votes(None), "Все варианты".into()));
            if let Some(p) = &m.media.survey {
                for v in &p.choices {
                    let mut name: String = v.text.chars().take(36).collect();
                    if name.len() < v.text.len() {
                        name.push('…');
                    }
                    if let Some(n) = v.votes {
                        name.push_str(&format!("   ·   {n}"));
                    }
                    options.push((What::Votes(Some(v.key.clone())), name));
                }
            }
        }
    }
    options
}
impl Desk {
    pub(in crate::ui::home) fn activity_panel(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
    ) {
        let Some(kind) = self.activity.kind.clone() else {
            self.sheet = Sheet::None;
            return;
        };
        let Some(m) = self.activity_source(&kind, prefs) else {
            self.sheet = Sheet::None;
            self.close_activity();
            return;
        };
        let p = ui.painter().clone();
        let options = choices(&kind, m);
        let chat = &self.chats[&m.chat];
        let sections = tabs(chat, m, prefs);
        let a = &self.activity;
        let mut y = r.top();
        let x = r.left();
        let width = r.width();
        let preview = m
            .media
            .survey
            .as_ref()
            .map_or_else(|| m.preview(), |v| v.question.clone());
        let back = if a.return_to_poll { 36. } else { 0. };
        line(
            &p,
            pos2(x + back, y + 11.),
            width - back - 38.,
            &chat.title,
            bold(15.),
            t.text,
        );
        line(
            &p,
            pos2(x + back, y + 33.),
            width - back - 38.,
            preview,
            normal(13.),
            t.soft,
        );
        if a.return_to_poll
            && icon_button(
                ui,
                "poll-return",
                pos2(x + 12., y + 20.),
                Icon::Back,
                "Вернуться к опросу",
                t,
            )
            .clicked()
        {
            self.sheet = Sheet::Vote(a.chat, a.id);
            return;
        }
        let mut choice = None;
        if icon_button(
            ui,
            "refresh-list",
            pos2(r.right() - 13., y + 18.),
            Icon::Refresh,
            "Обновить",
            t,
        )
        .clicked()
        {
            choice = Some(kind.clone());
        }
        y += 54.;
        if sections.len() > 1 {
            let part = (width + 6.) / sections.len() as f32;
            for (i, what) in sections.iter().enumerate() {
                let area = xy(x + i as f32 * part, y, part - 6., 34.);
                let active = tab(&kind) == *what;
                let pick = hit(ui, ("group", what), area);
                p.rect_filled(
                    area,
                    11,
                    if active {
                        t.selected
                    } else if pick.hovered() {
                        t.hover
                    } else {
                        t.surface
                    },
                );
                text(
                    &p,
                    area.center(),
                    Align2::CENTER_CENTER,
                    what.label(),
                    bold(if width < 336. { 12. } else { 13.5 }),
                    if active { t.accent } else { t.soft },
                );
                if pick.clicked() && !active {
                    choice = Some(what.clone());
                }
            }
            y += 44.;
        }
        if options.len() > 1 {
            let area = xy(x, y, width, 36.);
            let open = hit(ui, "action-filter", area);
            p.rect_filled(area, 10, if open.hovered() { t.hover } else { t.surface });
            let label = options
                .iter()
                .find(|(k, _)| k == &kind)
                .unwrap_or(&options[0]);
            let symbol = if matches!(kind, What::Votes(_)) {
                Icon::Poll
            } else {
                Icon::Heart
            };
            icon(
                &p,
                symbol,
                area.left_center() + vec2(20., 0.),
                17.,
                t.accent,
            );
            line(
                &p,
                area.left_center() + vec2(39., 0.),
                width - 84.,
                &label.1,
                normal(14.),
                t.text,
            );
            icon(
                &p,
                Icon::Down,
                area.right_center() - vec2(19., 0.),
                17.,
                t.soft,
            );
            Popup::menu(&open).show(|ui| {
                ScrollArea::vertical().max_height(290.).show(ui, |ui| {
                    for (what, label) in options {
                        if menu_item(
                            ui,
                            if kind == what { Icon::Check } else { symbol },
                            &label,
                            false,
                        ) {
                            choice = Some(what);
                        }
                    }
                });
            });
            y += 45.;
        }
        if let Some(key) = choice {
            self.load_activity(key, false, prefs);
            return;
        }
        let a = &mut self.activity;
        if a.rows.len() > 8 || !a.filter.is_empty() || a.next.is_some() {
            let response = field(
                ui,
                "participant-filter",
                xy(x, y, width, 39.),
                &mut a.filter,
                "Имя или @пользователь среди загруженных",
                false,
                t,
            );
            if response.changed() {
                a.generation = a.generation.wrapping_add(1);
            }
            y += 47.;
        }
        let query = a.filter.trim().to_lowercase();
        let rows = a
            .rows
            .iter()
            .filter(|v| query.is_empty() || v.peer.search_key.contains(&query))
            .collect::<Vec<_>>();
        let busy = a.ticket.is_some();
        let more = a.next.is_some() || !a.error.is_empty();
        let label = if !query.is_empty() {
            format!("Совпадений  ·  {}", rows.len())
        } else if a.rows.len() >= LIMIT {
            "Показаны первые 2 400 записей".into()
        } else if a.next.is_some() {
            format!("{}   ·   {} из {}", kind.label(), a.rows.len(), a.count)
        } else if busy && a.rows.is_empty() {
            "Получаем данные…".into()
        } else {
            format!("{}   ·   {}", kind.label(), a.rows.len())
        };
        line(
            &p,
            pos2(x + 2., y + 10.),
            width - 34.,
            label,
            bold(13.),
            t.accent,
        );
        if busy {
            ui.place(
                centered(pos2(r.right() - 13., y + 10.), 24., 24.),
                Spinner::new().size(19.),
            );
        }
        y += 26.;
        let area = Rect::from_min_max(
            pos2(x, y),
            pos2(
                r.right(),
                (r.bottom() - if more { 53. } else { 0. }).max(y + 25.),
            ),
        );
        let mut selected = None;
        if rows.is_empty() && !busy {
            let msg = if !a.error.is_empty() {
                &a.error
            } else if !query.is_empty() {
                "Никого не нашли"
            } else if matches!(kind, What::Read) {
                "Пока нет отметок прочтения"
            } else {
                "Список пока пуст"
            };
            let text = p.layout(
                msg.to_owned(),
                normal(14.),
                if a.error.is_empty() { t.soft } else { t.red },
                width - 20.,
            );
            p.galley(area.center() - text.size() * 0.5, text, t.soft);
        } else {
            let mut body = child(ui, "activity-list", area);
            body.spacing_mut().item_spacing.y = 1.;
            ScrollArea::vertical()
                .id_salt(("activity-rows", a.generation))
                .show_rows(&mut body, 56., rows.len(), |ui, range| {
                    for i in range {
                        let row = rows[i];
                        let (r, response) = ui.allocate_exact_size(
                            vec2(ui.available_width() - 7., 56.),
                            if row.clickable {
                                Sense::click()
                            } else {
                                Sense::hover()
                            },
                        );
                        let p = ui.painter();
                        if row.clickable && response.hovered() {
                            p.rect_filled(r, 12, t.hover);
                        }
                        self.images.avatar(
                            p,
                            r.left_center() + vec2(24., 0.),
                            41.,
                            &row.peer,
                            prefs,
                            t,
                        );
                        let top = r.left_center() + vec2(56., -10.);
                        let room = r.width() - 66.;
                        let dt = if prefs.seconds { 116. } else { 98. };
                        let extra = if row.heart.is_some() { 30. } else { 0. };
                        line(p, top, room - extra, &row.peer.title, bold(14.5), t.text);
                        line(
                            p,
                            top + vec2(0., 21.),
                            room - dt,
                            &row.note,
                            normal(12.5),
                            t.soft,
                        );
                        text(
                            p,
                            pos2(r.right() - 8., top.y + 21.),
                            Align2::RIGHT_CENTER,
                            &row.date,
                            normal(12.),
                            t.dim,
                        );
                        if let Some(emoji) = &row.heart {
                            let at = pos2(r.right() - 17., top.y);
                            if let ReactionKey::Custom(doc) = emoji {
                                if !self.images.draw_emoji(
                                    p,
                                    centered(at, 23., 23.),
                                    *doc,
                                    t.text,
                                    prefs,
                                ) {
                                    text(
                                        p,
                                        at,
                                        Align2::CENTER_CENTER,
                                        self.images.emoji_alt(*doc).unwrap_or("✦"),
                                        normal(17.),
                                        t.text,
                                    );
                                }
                            } else {
                                text(
                                    p,
                                    at,
                                    Align2::CENTER_CENTER,
                                    emoji.label(),
                                    normal(17.),
                                    t.text,
                                );
                            }
                        }
                        if response.clicked() && row.clickable {
                            selected = Some(row.peer.clone());
                        }
                        if r.width() < 350. || row.note.chars().count() > 24 {
                            response.on_hover_text(&row.note);
                        }
                    }
                });
        }
        if let Some(person) = selected {
            self.open_person(person);
            return;
        }
        if more && !busy {
            let failed = !a.error.is_empty();
            let label = if failed {
                "Повторить"
            } else {
                "Показать ещё"
            };
            let btn = button(
                ui,
                "more-activity",
                xy(x, r.bottom() - 42., width, 42.),
                label,
                false,
                t,
            );
            let append = a.next.is_some();
            if btn.clicked() {
                self.load_activity(kind, append, prefs);
            } else if failed {
                btn.on_hover_text(&a.error);
            }
        }
    }
}
