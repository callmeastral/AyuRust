use super::*;

fn entries<'a>(
    source: &'a [ReactionItem],
    rows: &[Reaction],
    filter: &str,
    images: &pictures::Pictures,
) -> Vec<(&'a ReactionItem, bool)> {
    let filter = filter.trim().to_lowercase();
    let mut items = vec![];
    for item in source {
        if !filter.is_empty()
            && !matches!(item.key,ReactionKey::Custom(doc)if images.emoji_alt(doc).is_some_and(|s|s.contains(&filter)))
            && !item.key.label().contains(&filter)
            && !item.title.to_lowercase().contains(&filter)
        {
            continue;
        }
        let chosen = rows.iter().any(|v| v.key == item.key && v.order.is_some());
        items.push((item, chosen));
    }
    items
}

impl Desk {
    pub(in crate::ui::home) fn reaction_title(&self) -> &'static str {
        if self
            .reactions
            .panel
            .as_ref()
            .is_some_and(|v| v.chat == self.me)
        {
            "Метки «Избранного»"
        } else {
            "Реакции"
        }
    }
    pub(in crate::ui::home) fn reaction_panel(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &mut Prefs,
    ) {
        let Some((chat, id)) = self.reactions.panel.as_ref().map(|p| (p.chat, p.id)) else {
            self.sheet = Sheet::None;
            return;
        };
        let Some(m) = self.reaction_message(chat, id, prefs) else {
            self.sheet = Sheet::None;
            return;
        };
        let p = ui.painter().clone();
        let x = r.left();
        let y = r.top();
        let w = r.width();
        line(
            &p,
            pos2(x, y + 11.),
            w - 40.,
            m.preview(),
            normal(14.),
            t.soft,
        );
        if icon_button(
            ui,
            "reload",
            pos2(r.right() - 14., y + 10.),
            Icon::Refresh,
            "Обновить список",
            t,
        )
        .clicked()
        {
            self.open_reactions(chat, id, prefs);
            return;
        }
        let rows = m.reactions.clone();
        let panel = self.reactions.panel.as_mut().unwrap();
        if panel.ticket.is_some() {
            ui.place(centered(r.center(), 32., 32.), Spinner::new().size(25.));
            return;
        }
        let Some(_) = panel.menu.as_ref() else {
            let g = p.layout(panel.error.clone(), normal(14.), t.red, r.width() - 20.);
            p.galley(r.center() - g.size() * 0.5, g, t.red);
            if button(
                ui,
                "retry",
                xy(x, r.bottom() - 42., w, 42.),
                "Повторить",
                false,
                t,
            )
            .clicked()
            {
                self.open_reactions(chat, id, prefs);
            }
            return;
        };
        let (changed, page) = panel.toolbar(ui, r, t);
        if let Some(page) = page {
            self.reaction_page(page);
            return;
        }
        let menu = panel.menu.as_ref().unwrap();
        let mine = chosen_reactions(&rows);
        let browser = &panel.browser;
        let all = browser.page == Page::All;
        let area = Rect::from_min_max(pos2(x, y + 117.), r.right_bottom() - vec2(0., 76.));
        let source = if all { &menu.entries } else { &browser.entries };
        let filter = if matches!(browser.page, Page::Search(..)) {
            ""
        } else {
            panel.search.as_str()
        };
        let mut items = entries(source, &rows, filter, &self.images);
        // A disabled reaction can still be removed by its author.
        let missing = mine
            .iter()
            .filter(|key| !menu.entries.iter().any(|v| v.key == **key))
            .map(|key| ReactionItem {
                key: key.clone(),
                title: "Снять реакцию".into(),
                premium: false,
            })
            .collect::<Vec<_>>();
        if all && panel.search.trim().is_empty() {
            items.extend(missing.iter().map(|v| (v, true)));
        }
        let caption = if menu.tags && !menu.premium {
            "Метки доступны с Premium".into()
        } else if !all {
            if browser.title.is_empty() {
                browser.page.label().into()
            } else {
                browser.title.clone()
            }
        } else if menu.entries.is_empty() && !menu.custom {
            "Реакции в этом чате отключены".into()
        } else if menu.limit == 1 {
            "Можно выбрать одну реакцию".into()
        } else {
            format!("Выбрано {} из {}", mine.len(), menu.limit)
        };
        line(
            &p,
            pos2(x + 2., y + 96.),
            w - 86.,
            caption,
            bold(13.),
            t.soft,
        );
        if browser.ticket.is_some() {
            ui.place(centered(area.center(), 32., 32.), Spinner::new().size(25.));
            return;
        }
        if let Some(e) = &browser.error {
            let g = p.layout(e.clone(), normal(14.), t.red, r.width() - 16.);
            p.galley(area.center() - g.size() * 0.5 - vec2(0., 28.), g, t.red);
            if button(
                ui,
                "retry-page",
                centered(area.center() + vec2(0., 30.), 182., 40.),
                "Повторить",
                false,
                t,
            )
            .clicked()
            {
                let page = browser.page.clone();
                self.reaction_page(page);
            }
            return;
        }
        if browser.page == Page::Packs {
            if let Some(page) = panel.pack_listing(ui, area, t, &mut self.images, prefs) {
                self.reaction_page(page);
            }
            line(
                &p,
                pos2(x, r.bottom() - 36.),
                w,
                "Enter ищет эмодзи в Telegram",
                normal(13.),
                t.soft,
            );
            return;
        }
        if let Page::Search(query, _) = &browser.page
            && query != panel.search.trim()
        {
            let target = if panel.search.trim().is_empty() {
                Page::Packs
            } else {
                Page::Search(panel.search.trim().to_string(), 0)
            };
            if button(
                ui,
                "other-search",
                centered(area.center(), 238., 40.),
                if target == Page::Packs {
                    "К списку наборов"
                } else {
                    "Найти в Telegram"
                },
                false,
                t,
            )
            .clicked()
            {
                self.reaction_page(target);
            }
            return;
        }
        if let (Page::Search(q, _), Some(next)) = (&browser.page, browser.next) {
            if button(
                ui,
                "next-page",
                xy(r.right() - 78., y + 81., 78., 30.),
                "Ещё",
                false,
                t,
            )
            .clicked()
            {
                let target = Page::Search(q.clone(), next);
                self.reaction_page(target);
                return;
            }
        } else {
            text(
                &p,
                pos2(r.right() - 3., y + 96.),
                Align2::RIGHT_CENTER,
                format!("Всего  {}", items.len()),
                normal(12.5),
                t.dim,
            );
        }
        let mut action = None;
        let mut quick = None;
        let mut error = None;
        if items.is_empty() {
            let label = if panel.search.trim().is_empty() {
                "Нет доступных реакций"
            } else {
                "Ничего не найдено"
            };
            text(
                &p,
                area.center(),
                Align2::CENTER_CENTER,
                label,
                normal(14.),
                t.dim,
            );
        } else {
            let mut inner = child(ui, "reaction-items", area);
            inner.spacing_mut().item_spacing.y = 4.;
            let cols = (((w - 12.) / 51.) as usize).clamp(4, 9);
            let spacing = (w - 10.) / cols as f32;
            let lines = items.len().div_ceil(cols);
            let fit = (area.height() + 4.) / lines as f32 - 4.;
            let h = if fit >= 43. {
                spacing.min(fit).clamp(40., 54.)
            } else {
                spacing.clamp(40., 50.)
            };
            let mut scroll = ScrollArea::vertical().id_salt((
                "grid",
                chat,
                id,
                browser.page.label(),
                &browser.title,
            ));
            if changed {
                scroll = scroll.vertical_scroll_offset(0.);
            }
            scroll.show_rows(&mut inner, h, lines, |ui, range| {
                for row in range {
                    let (bar, _) = ui.allocate_exact_size(vec2(w - 9., h), Sense::hover());
                    for col in 0..cols {
                        let Some(&(item, chosen)) = items.get(row * cols + col) else {
                            break;
                        };
                        let box_r = xy(x + col as f32 * spacing, bar.top(), spacing - 4., h);
                        let pick = hit(ui, ("emoji", row, col), box_r);
                        let selected = match &item.key {
                            ReactionKey::Custom(doc) => self.local.quick_custom == Some(*doc),
                            ReactionKey::Emoji(s) => {
                                self.local.quick_custom.is_none() && *s == prefs.quick_reaction
                            }
                            _ => false,
                        };
                        let gate = (!chosen && (item.premium || menu.tags)) && !menu.premium;
                        let color = if chosen {
                            t.selected
                        } else if pick.hovered() {
                            t.hover
                        } else {
                            t.surface
                        };
                        ui.painter().rect_filled(box_r, 13, color);
                        let tint = if gate { t.dim } else { t.text };
                        if let ReactionKey::Custom(doc) = item.key {
                            if !self.images.draw_emoji(
                                ui.painter(),
                                centered(box_r.center(), 33., 33.),
                                doc,
                                tint,
                                prefs,
                            ) {
                                text(
                                    ui.painter(),
                                    box_r.center(),
                                    Align2::CENTER_CENTER,
                                    self.images.emoji_alt(doc).unwrap_or("✦"),
                                    emoji_font(23.),
                                    tint,
                                );
                            }
                        } else {
                            text(
                                ui.painter(),
                                box_r.center(),
                                Align2::CENTER_CENTER,
                                item.key.label(),
                                emoji_font(23.),
                                tint,
                            );
                        }
                        if selected {
                            ui.painter().circle_filled(
                                box_r.left_top() + vec2(9., 9.),
                                3.,
                                t.accent,
                            );
                        }
                        if chosen || gate {
                            let c = box_r.right_bottom() - vec2(9., 9.);
                            ui.painter().circle_filled(
                                c,
                                7.5,
                                if chosen { t.action } else { t.dim },
                            );
                            icon(
                                ui.painter(),
                                if chosen { Icon::Check } else { Icon::Lock },
                                c,
                                11.,
                                Color32::WHITE,
                            );
                        }
                        let title = if chosen {
                            format!("Снять  ·  {}", item.title)
                        } else if gate {
                            format!("Premium  ·  {}", item.title)
                        } else {
                            item.title.clone()
                        };
                        if pick.clicked() {
                            let change = ReactionChange {
                                key: item.key.clone(),
                                add: !chosen,
                                large: panel.large,
                            };
                            match menu.edit(&rows, &change) {
                                Ok(_) => action = Some(item.key.clone()),
                                Err(e) => error = Some(e),
                            }
                        } else if pick.secondary_clicked()
                            && !gate
                            && menu
                                .suggestion(item.key.clone(), "")
                                .is_some_and(|v| !v.premium || menu.premium)
                        {
                            quick = Some(item.key.clone());
                        }
                        pick.on_hover_text(title);
                    }
                }
            });
        }
        let footer = r.bottom() - 52.;
        p.hline(r.x_range(), footer - 18., Stroke::new(1., t.border));
        if !menu.tags {
            line(
                &p,
                pos2(x, footer + 3.),
                w - 55.,
                "Увеличенная реакция",
                normal(14.),
                t.text,
            );
            toggle(
                ui,
                "big",
                xy(r.right() - 47., footer - 13., 46., 32.),
                &mut panel.large,
                t,
            );
        }
        line(
            &p,
            pos2(x, r.bottom() - 13.),
            w,
            "Правый клик по эмодзи задаёт быструю реакцию",
            normal(12.5),
            t.dim,
        );
        let large = panel.large;
        if let Some(key) = quick {
            match key {
                ReactionKey::Emoji(s) => {
                    prefs.quick_reaction = s;
                    self.local.quick_custom = None;
                }
                ReactionKey::Custom(doc) => self.local.quick_custom = Some(doc),
                ReactionKey::Paid => return,
            }
            self.changed();
            self.notify("Быстрая реакция изменена");
        }
        if let Some(e) = error {
            self.notify(e);
        }
        if let Some(key) = action {
            self.toggle_reaction(chat, id, key, large, prefs);
            self.sheet = Sheet::None;
        }
    }
}
