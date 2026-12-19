use super::*;
mod navigation;
mod rail;
pub(super) mod slim;
mod topics;

impl Desk {
    pub(super) fn title(&self, c: &Chat, prefs: &Prefs) -> String {
        if prefs.streamer {
            c.label(true)
        } else {
            self.local
                .aliases
                .get(&c.id)
                .cloned()
                .unwrap_or_else(|| c.title.clone())
        }
    }

    pub(super) fn open_contacts(&mut self) {
        self.tools.contact_query.clear();
        self.sheet = Sheet::Contacts;
        self.request(Request::Contacts);
    }
    fn choose(&mut self, filter: Section) {
        self.ranking.return_chat = None;
        self.ranking.cursor = None;
        self.leave_topic_list();
        self.filter = filter;
        self.sidebar_search.clear();
        self.list_dirty = true;
        self.sidebar_scroll.jump(0.);
        if self.virtual_width < 740. {
            self.close_chat();
        }
    }

    pub(super) fn dialogs(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        prefs: &mut Prefs,
        t: Theme,
        rail: bool,
    ) {
        let p = ui.painter().clone();
        p.rect_filled(r, 0, t.panel);
        let x = r.left() + 17.;
        let top = r.top();
        let center = top + 33.;
        let title = if !self.connected {
            "Соединение…".to_owned()
        } else {
            match self.filter {
                Section::Archive => "Архив".into(),
                Section::Bots => "Боты".into(),
                Section::Unread => "Непрочитанные".into(),
                Section::Cloud(_) | Section::Custom(_) if prefs.streamer => "Папка".into(),
                Section::Favorites => "Важные".into(),
                Section::Cloud(id) => self
                    .folders
                    .iter()
                    .find(|f| f.id == id)
                    .map(|v| v.title.clone())
                    .unwrap_or_else(|| "Чаты".into()),
                Section::Custom(i) => self
                    .local
                    .groups
                    .get(i)
                    .map(|v| v.title.clone())
                    .unwrap_or_else(|| "Чаты".into()),
                _ => "Чаты".into(),
            }
        };
        let mut label_x = x;
        if !rail {
            self.compact_menu(ui, pos2(x + 9., center), prefs, t);
            label_x += 35.;
        }
        let txtr = text(
            &p,
            pos2(label_x, center),
            Align2::LEFT_CENTER,
            if title.chars().count() <= 13 {
                title
            } else {
                format!("{}…", title.chars().take(11).collect::<String>())
            },
            bold(22.),
            t.text,
        );
        if self.offline() && txtr.right() + 72. < r.right() - 75. {
            let tag = xy(txtr.right() + 10., center - 11.5, 62., 23.);
            let demo = hit(ui, "demo-examples", tag.expand(2.)).on_hover_text("Выбрать пример");
            p.rect_filled(tag, 7, if demo.hovered() { t.hover } else { t.selected });
            if demo.clicked() {
                self.sheet = Sheet::Examples;
            }
            icon(
                &p,
                Icon::Down,
                tag.right_center() - vec2(10., 0.),
                11.,
                t.accent,
            );
            text(
                &p,
                tag.center() - vec2(6., 0.),
                Align2::CENTER_CENTER,
                "Демо",
                bold(11.5),
                t.accent,
            );
        }
        if icon_button(
            ui,
            "new",
            pos2(r.right() - 30., center),
            Icon::Pen,
            &prefs.hotkeys.tip(Hotkey::Contact, "Новый чат · Ctrl+N"),
            t,
        )
        .clicked()
        {
            self.open_contacts();
        }
        if !self.local.outbox.is_empty() && !prefs.streamer {
            let c = pos2(r.right() - 68., center);
            if icon_button(
                ui,
                "outbox",
                c,
                Icon::Send,
                &prefs
                    .hotkeys
                    .tip(Hotkey::Outbox, "Исходящие · Ctrl+Shift+O"),
                t,
            )
            .clicked()
            {
                self.sheet = Sheet::Outbox;
            }
            p.circle_filled(c + vec2(10., -10.), 4., t.accent);
        } else if self.has_saves() && r.width() >= 268. {
            let c = pos2(r.right() - 68., center);
            if icon_button(
                ui,
                "show-saves",
                c,
                Icon::Download,
                &prefs
                    .hotkeys
                    .tip(Hotkey::Transfers, "Передача файлов · Ctrl+Shift+D"),
                t,
            )
            .clicked()
            {
                self.sheet = Sheet::Transfers
            }
            p.circle_filled(c + vec2(10., -10.), 4., t.accent);
        } else if rail
            && r.width() >= 302.
            && icon_button(
                ui,
                "refresh",
                pos2(r.right() - 68., center),
                Icon::Refresh,
                "Обновить чаты",
                t,
            )
            .clicked()
        {
            if self.offline() {
                self.notify("Демо работает без сети");
            } else {
                self.refresh_requested = true;
            }
        }
        let search = xy(x - 2., top + 64., r.width() - 30., 38.);
        p.rect_filled(search, 12, t.surface);
        icon(
            &p,
            Icon::Search,
            search.left_center() + vec2(19., 0.),
            17.,
            t.dim,
        );
        let inner = xy(
            search.left() + 34.,
            search.top(),
            search.width() - 65.,
            search.height(),
        );
        let input = ui.place(
            inner,
            TextEdit::singleline(&mut self.sidebar_search)
                .id(ui.scope_id().with("dialog-search"))
                .hint_text(
                    RichText::new(if prefs.streamer {
                        "Поиск"
                    } else {
                        "Чаты и темы"
                    })
                    .color(t.dim),
                )
                .align(Align2::LEFT_CENTER)
                .frame(Frame::NONE)
                .font(normal(14.))
                .text_color(t.text)
                .margin(0.)
                .desired_width(inner.width()),
        );
        self.ranking.search_id = Some(input.id);
        if self.focus_search {
            input.request_focus();
            self.focus_search = false;
        }
        if input.changed() {
            self.search_dialogs();
        }
        if self.sidebar_search.is_empty() {
            if !prefs.streamer {
                let c = search.right_center() - vec2(17., 0.);
                if icon_button(
                    ui,
                    "search-topics-only",
                    c,
                    Icon::Hash,
                    "Темы и группы · #",
                    t,
                )
                .clicked()
                {
                    self.sidebar_search = "#".into();
                    self.search_dialogs();
                    input.request_focus();
                    let mut state = TextEdit::load_state(ui.ctx(), input.id).unwrap_or_default();
                    state
                        .cursor
                        .set_char_range(Some(egui::text::CCursorRange::one(
                            egui::text::CCursor::new(1),
                        )));
                    state.store(ui.ctx(), input.id);
                }
            }
            if !input.has_focus()
                && search.width() > 258.
                && let Some(chord) = prefs.hotkeys.get(Hotkey::FindDialogs)
            {
                text(
                    &p,
                    search.right_center() - vec2(if prefs.streamer { 12. } else { 41. }, 0.),
                    Align2::RIGHT_CENTER,
                    if chord == Hotkey::FindDialogs.default_chord() {
                        std::borrow::Cow::Borrowed("Ctrl+K")
                    } else {
                        std::borrow::Cow::Owned(chord.label())
                    },
                    normal(11.),
                    t.dim,
                );
            }
        } else {
            let c = search.right_center() - vec2(17., 0.);
            icon(&p, Icon::Close, c, 15., t.dim);
            if hit(ui, "clear-search", centered(c, 26., 26.)).clicked() {
                self.sidebar_search.clear();
                self.search_dialogs();
            }
        }
        let mut y = top + 115.;
        let mut xx = x - 2.;
        let width = r.width();
        let tabs = if width >= 310. {
            vec![
                ("Все", Section::All),
                ("Личные", Section::People),
                ("Группы", Section::Groups),
                ("Каналы", Section::Channels),
            ]
        } else {
            vec![
                ("Все", Section::All),
                ("Личные", Section::People),
                ("Группы", Section::Groups),
            ]
        };
        let max = r.right() - 42.;
        for (label, target) in tabs {
            let galley = p.layout_no_wrap(label.into(), bold(12.5), t.soft);
            let w = galley.size().x + 17.;
            if xx + w > max {
                break;
            }
            let tile = xy(xx, y, w, 29.);
            let res = hit(ui, ("tab", target), tile);
            let active = self.filter == target;
            if active || res.hovered() {
                p.rect_filled(tile, 9, if active { t.selected } else { t.surface });
            }
            text(
                &p,
                tile.center(),
                Align2::CENTER_CENTER,
                label,
                bold(12.5),
                if active { t.accent } else { t.dim },
            );
            if res.clicked() {
                self.choose(target);
            }
            xx += w + 4.;
        }
        let center = pos2(r.right() - 24., y + 14.);
        let filters = icon_button(ui, "filter", center, Icon::Filter, "Папки и фильтры", t);
        self.folder_popup(&filters, prefs);
        y += 40.;
        if self.sidebar_search.is_empty() && r.bottom() - y > 170. {
            y += self.story_strip(ui, xy(r.left() + 9., y, r.width() - 18., 76.), prefs, t);
        }
        if self.list_dirty {
            self.rebuild_list();
        }
        let search_focused = input.has_focus() || self.dialog_search_focused(ui.ctx());
        self.refresh_dialog_topics(prefs);
        let chosen = self.dialog_choice();
        if search_focused && !self.sidebar_search.is_empty() && !self.forum.finder.selection_lost {
            self.choose_dialog_row(chosen);
        }
        if input.lost_focus() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) {
            if std::mem::take(&mut self.forum.finder.selection_lost) {
                self.focus_search = true;
                self.notify("Список тем изменился. Выберите тему ещё раз");
            } else if let Some(key) = chosen
                .checked_sub(self.dialog_count())
                .and_then(|i| self.forum.finder.hits.get(i))
                .copied()
            {
                self.request_found_topic(key, prefs);
                return;
            } else if let Some(id) = self.topic_group_at(chosen) {
                self.open_topic_group(ui.ctx(), id, prefs);
                return;
            } else if self.topics_only() {
                self.focus_search = true;
                return;
            } else if let Some(&id) = self.list.get(chosen) {
                if prefs.avatars_only && self.virtual_width >= 740. {
                    self.end_dialog_search(ui.ctx());
                }
                self.ranking.return_chat = None;
                self.ranking.cursor = None;
                self.open_dialog(id);
                self.focus_composer = self.active.is_some();
            } else if self.sidebar_search.trim().starts_with('@') {
                self.resolve_name();
            } else {
                self.open_directory(false);
            }
        }
        if self.topics_only() {
            line(
                &p,
                pos2(x, y + 11.),
                r.width() - 32.,
                match (self.forum.finder.hits.len(), self.forum.finder.groups.len()) {
                    (0, n) if n > 0 => format!("Группы с темами · {n}"),
                    (n, 0) => format!("Загруженные темы · {n}"),
                    (topics, groups) => format!("Темы · {topics}     Группы · {groups}"),
                },
                bold(13.),
                t.soft,
            );
            y += 31.;
        } else if !self.sidebar_search.trim().is_empty() {
            if !prefs.streamer
                && let Some(word) = self.ranking.correction()
                && y + 140. < r.bottom()
            {
                line(
                    &p,
                    pos2(x, y + 9.),
                    r.width() - 34.,
                    format!("Результаты для «{word}»"),
                    normal(12.5),
                    t.soft,
                );
                y += 25.;
            }
            let row = xy(x - 3., y, r.width() - 28., 40.);
            if button(ui, "resolve", row, "Поиск в Telegram", false, t).clicked() {
                self.open_directory(self.sidebar_search.trim().starts_with('@'));
            }
            y += 46.;
        }
        let area = Rect::from_min_max(pos2(r.left(), y), r.max);
        self.dialog_rows(
            ui,
            area,
            prefs,
            t,
            (search_focused && !self.forum.finder.selection_lost).then_some(chosen),
            false,
        );
    }

    fn folder_popup(&mut self, filters: &Response, prefs: &Prefs) {
        egui::Popup::menu(filters).show(|ui| {
            for (title, filter) in [
                ("Все чаты", Section::All),
                ("Непрочитанные", Section::Unread),
                ("Важные", Section::Favorites),
                ("Личные", Section::People),
                ("Группы", Section::Groups),
                ("Каналы", Section::Channels),
                ("Боты", Section::Bots),
                ("Архив", Section::Archive),
            ] {
                if ui.selectable_label(self.filter == filter, title).clicked() {
                    self.choose(filter);
                    ui.close();
                }
            }
            if !self.folders.is_empty() {
                ui.separator();
                ui.weak("Telegram");
            }
            for i in 0..self.folders.len() {
                let f = &self.folders[i];
                let filter = Section::Cloud(f.id);
                if ui
                    .selectable_label(
                        self.filter == filter,
                        if prefs.streamer {
                            "Папка"
                        } else {
                            &f.title
                        },
                    )
                    .clicked()
                {
                    self.choose(filter);
                    ui.close();
                }
            }
            if !self.local.groups.is_empty() {
                ui.separator();
                ui.weak("На устройстве");
            }
            for i in 0..self.local.groups.len() {
                let group = &self.local.groups[i];
                if ui
                    .selectable_label(
                        self.filter == Section::Custom(i),
                        if prefs.streamer {
                            "Папка"
                        } else {
                            &group.title
                        },
                    )
                    .clicked()
                {
                    self.choose(Section::Custom(i));
                    ui.close();
                }
            }
            ui.separator();
            if ui.button("Поиск в Telegram…").clicked() {
                self.open_directory(false);
                ui.close();
            }
            if ui.button("Настроить папки").clicked() {
                self.settings(SettingsPage::Filters);
                ui.close();
            }
            if ui.button("Избранное").clicked() {
                self.select(self.me);
                ui.close();
            }
        });
    }
    fn dialog_rows(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        prefs: &Prefs,
        t: Theme,
        keyboard: Option<usize>,
        slim: bool,
    ) {
        if area.height() < 1. {
            return;
        }
        let y = area.top();
        let r = area;
        let list_ui = child(ui, "rows", area);
        let h = if prefs.compact {
            54.
        } else if slim {
            prefs.row_height.clamp(54., 64.)
        } else {
            prefs.row_height
        };
        let dialogs = if slim {
            self.list.len()
        } else {
            self.dialog_count()
        };
        let count = dialogs + if slim { 0 } else { self.topic_count() };
        self.ranking
            .geometry(&mut self.sidebar_scroll, count, h, area.height());
        scroll_input(
            &list_ui,
            area,
            &mut self.sidebar_scroll,
            prefs.motion(),
            false,
        );
        let start = (self.sidebar_scroll.offset() / h as f64).floor() as usize;
        let end = (start + (area.height() / h).ceil() as usize + 1).min(count);
        let now = chrono::Local::now();
        for i in start..end {
            let row = xy(
                r.left() + 7.,
                (y + i as f32 * h - self.sidebar_scroll.offset() as f32).round(),
                r.width() - 14.,
                h,
            );
            if i >= dialogs {
                self.found_topic_row(&list_ui, row, i - dialogs, keyboard == Some(i), t, prefs);
                continue;
            }
            let id = self.list[i];
            let Some(chat) = self.chats.get(&id) else {
                continue;
            };
            let resp = hit(&list_ui, ("chat", id), row);
            let active = self.forum.pane_chat().or(self.active) == Some(id);
            let current = keyboard == Some(i);
            let row_bg = if current || active {
                t.selected
            } else if resp.hovered() {
                t.hover
            } else {
                t.panel
            };
            let p = list_ui.painter();
            if current || active || resp.hovered() {
                let shape = row.shrink2(vec2(0., 1.5));
                p.rect_filled(shape, 13, row_bg);
                if current {
                    p.rect_stroke(shape, 13, Stroke::new(1.4, t.accent), StrokeKind::Inside);
                }
            }
            if slim {
                let size = (h - 15.).clamp(38., 46.);
                let portrait = if chat.pinned || chat.unread > 0 && prefs.counters {
                    PortraitMode::Plain
                } else {
                    PortraitMode::Status(row_bg)
                };
                self.images.portrait(
                    p,
                    centered(row.center(), size, size),
                    chat,
                    prefs,
                    t,
                    portrait,
                );
                slim::badges(p, row, chat, prefs, t, row_bg);
                if active {
                    p.rect_filled(
                        centered(pos2(r.left() + 3., row.center().y), 3., 25.),
                        2,
                        t.accent,
                    );
                }
                if resp.hovered() {
                    resp.clone().on_hover_text(if prefs.streamer {
                        chat.kind.label().to_owned()
                    } else {
                        self.title(chat, prefs)
                    });
                }
            } else {
                let size = (h - 20.).clamp(36., 50.);
                let at = pos2(row.left() + 11. + size / 2., row.center().y);
                self.images.portrait(
                    p,
                    centered(at, size, size),
                    chat,
                    prefs,
                    t,
                    PortraitMode::Status(row_bg),
                );
                let tx = at.x + size / 2. + 12.;
                let right = row.right() - 13.;
                let name_y = at.y - 10.5;
                let preview_y = at.y + 11.5;
                let time = if chat.time <= 0 || prefs.streamer {
                    String::new()
                } else {
                    let date = local_time(chat.time);
                    if date.date_naive() == now.date_naive() {
                        date.format("%H:%M").to_string()
                    } else {
                        date.format("%d.%m").to_string()
                    }
                };
                let time_r = text(
                    p,
                    pos2(right, name_y),
                    Align2::RIGHT_CENTER,
                    &time,
                    normal(11.8),
                    if active { t.accent } else { t.dim },
                );
                let mut cap = time_r.left() - 8.;
                if chat.muted && !prefs.streamer {
                    icon(p, Icon::Mute, pos2(cap - 7., name_y), 13., t.dim);
                    cap -= 17.;
                }
                let title = self.title(chat, prefs);
                self.images.title_badge(
                    p,
                    xy(tx, name_y - 10., cap - tx, 20.),
                    title,
                    badges::Label::Row(chat),
                    prefs,
                    t,
                );
                let mut cap = right;
                if chat.unread > 0 && prefs.counters && !prefs.streamer {
                    let label = if chat.unread > 999 {
                        "999+".into()
                    } else {
                        chat.unread.to_string()
                    };
                    let w = (label.len() as f32 * 7. + 11.).max(20.);
                    let r = xy(cap - w, preview_y - 10., w, 20.);
                    p.rect_filled(r, 10, if chat.muted { t.dim } else { t.action });
                    text(
                        p,
                        r.center(),
                        Align2::CENTER_CENTER,
                        label,
                        bold(11.5),
                        Color32::WHITE,
                    );
                    cap -= w + 7.;
                } else if chat.pinned {
                    icon(p, Icon::Pin, pos2(cap - 7., preview_y), 15., t.dim);
                    cap -= 19.;
                }
                if prefs.counters
                    && !prefs.streamer
                    && let Some(k) = AlertKind::ALL.into_iter().find(|&k| chat.alerts.get(k) > 0)
                {
                    icon(
                        p,
                        attention::symbol(k),
                        pos2(cap - 8., preview_y),
                        16.,
                        if k == AlertKind::Reaction {
                            t.red
                        } else {
                            t.accent
                        },
                    );
                    cap -= 22.;
                }
                let (text_line, color) = if prefs.streamer || !prefs.show_previews {
                    (chat.kind.label().to_owned(), t.dim)
                } else if self.typing.contains_key(&id) {
                    ("печатает…".to_owned(), t.accent)
                } else if let Some(draft) = drafts::preview::summary(
                    &self.local,
                    self.drafts.get(&id),
                    id,
                    None,
                    active,
                    prefs,
                ) {
                    (draft, t.red)
                } else {
                    let history = self.histories.get(&id);
                    let policy = previews::Filter {
                        local: &self.local,
                        prefs,
                        history,
                        now: now.timestamp(),
                    };
                    if policy.allows(
                        (id, chat.kind),
                        chat.last_id,
                        chat.preview_source,
                        &chat.preview,
                        chat.preview_expires,
                    ) {
                        (
                            history
                                .and_then(|h| {
                                    timeline::album_line(
                                        h,
                                        chat,
                                        &self.local,
                                        prefs,
                                        now.timestamp(),
                                    )
                                })
                                .unwrap_or_else(|| chat.preview.clone()),
                            if active { t.soft } else { t.dim },
                        )
                    } else {
                        (chat.kind.label().to_owned(), t.dim)
                    }
                };
                line(
                    p,
                    pos2(tx, preview_y),
                    cap - tx,
                    text_line,
                    normal(13.5),
                    color,
                );
            }
            if resp.clicked() {
                if prefs.avatars_only && !slim && self.virtual_width >= 740. {
                    self.end_dialog_search(ui.ctx());
                }
                self.ranking.return_chat = None;
                self.ranking.cursor = None;
                self.open_dialog(id);
            }
            resp.context_menu(|ui| self.chat_menu(ui, id, prefs));
        }
        if count == 0 {
            let waiting = self.pending.values().any(|r| matches!(r, Request::Dialogs));
            text(
                list_ui.painter(),
                area.center(),
                Align2::CENTER_CENTER,
                if slim {
                    if waiting { "…" } else { "Пусто" }
                } else if self.topics_only() {
                    if prefs.streamer {
                        "Режим стримера"
                    } else {
                        "Темы не найдены"
                    }
                } else if waiting {
                    "Загружаем чаты…"
                } else {
                    "Чатов нет"
                },
                normal(14.),
                t.dim,
            );
        }
        scrollbar(&list_ui, "list-scroll", area, &mut self.sidebar_scroll, t);
    }

    pub(super) fn resolve_name(&mut self) {
        let name = self.sidebar_search.trim().to_owned();
        if !name.is_empty() {
            self.request(Request::Resolve(name));
        }
    }

    pub(super) fn chat_menu(&mut self, ui: &mut Ui, id: ChatId, prefs: &Prefs) {
        let Some(chat) = self.chats.get(&id).cloned() else {
            return;
        };
        let is_fav = self.local.favorites.contains(&id);
        if menu_item(
            ui,
            Icon::Star,
            if is_fav {
                "Убрать из важных"
            } else {
                "В важные"
            },
            false,
        ) {
            if is_fav {
                self.local.favorites.remove(&id);
            } else {
                self.local.favorites.insert(id);
            }
            self.changed();
            self.list_dirty = true;
        }
        for (g, label, a) in [
            (
                Icon::Pin,
                if chat.pinned {
                    "Открепить"
                } else {
                    "Закрепить"
                },
                DialogAction::Pin(!chat.pinned),
            ),
            (
                Icon::Archive,
                if chat.archived {
                    "Вернуть из архива"
                } else {
                    "В архив"
                },
                DialogAction::Archive(!chat.archived),
            ),
            (
                Icon::DoubleCheck,
                if chat.unread > 0 {
                    "Отметить прочитанным"
                } else {
                    "Отметить непрочитанным"
                },
                DialogAction::MarkUnread(chat.unread == 0),
            ),
        ] {
            if menu_item(ui, g, label, false) {
                self.request(Request::Dialog(id, a));
            }
        }
        if menu_item(
            ui,
            if chat.muted { Icon::Mute } else { Icon::Bell },
            "Уведомления…",
            false,
        ) {
            self.sheet = Sheet::Mute(id);
        }
        if !prefs.streamer && menu_item(ui, Icon::Pen, "Локальное имя", false) {
            self.tools.query = self.local.aliases.get(&id).cloned().unwrap_or_default();
            self.sheet = Sheet::Alias(id);
        }
        if menu_item(ui, Icon::Info, "Информация", false) {
            self.select(id);
            self.open_side(Side::Info);
        }
    }
}

pub(super) fn menu_item(ui: &mut Ui, g: Icon, label: &str, danger: bool) -> bool {
    let (r, res) = ui.allocate_exact_size(vec2(223., 29.), Sense::click());
    let p = ui.painter();
    let accent = if danger {
        rgb(0xeb5967)
    } else {
        ui.visuals().text_color()
    };
    if res.hovered() {
        p.rect_filled(r, 7, ui.visuals().widgets.hovered.weak_bg_fill);
    }
    icon(p, g, r.left_center() + vec2(15., 0.), 16., accent);
    line(
        p,
        r.left_center() + vec2(32., 0.),
        r.width() - 37.,
        label,
        normal(13.2),
        accent,
    );
    if res.clicked() {
        ui.close();
        true
    } else {
        false
    }
}
