use super::sidebar::menu_item;
use super::*;

impl Desk {
    pub(super) fn inspector(&mut self, ui: &mut Ui, r: Rect, t: Theme, prefs: &Prefs) {
        let Some(chat) = self.active.and_then(|id| self.chats.get(&id)).cloned() else {
            return;
        };
        let p = ui.painter().clone();
        p.rect_filled(r, 0, t.panel);
        p.vline(r.left(), r.y_range(), Stroke::new(1., t.border));
        p.hline(r.x_range(), r.top() + 65., Stroke::new(1., t.border));
        let heading = match self.side {
            Side::Info => "Информация",
            Side::Search => "Поиск",
            Side::Members => "Участники",
            Side::Scheduled => "Отложенные",
            Side::Media => "Медиа и файлы",
            Side::None => return,
        };
        let top = r.top() + 32.;
        let return_button = matches!(self.side, Side::Media | Side::Members);
        if return_button
            && icon_button(
                ui,
                "return",
                pos2(r.left() + 25., top),
                Icon::Back,
                "Назад",
                t,
            )
            .clicked()
        {
            self.open_side(Side::Info);
            return;
        }
        let offset = if return_button { 48. } else { 21. };
        line(
            &p,
            pos2(r.left() + offset, top),
            r.width() - offset - 54.,
            heading,
            bold(17.),
            t.text,
        );
        if icon_button(
            ui,
            "close",
            pos2(r.right() - 28., top),
            Icon::Close,
            "Закрыть",
            t,
        )
        .clicked()
        {
            self.reset_find();
            self.side = Side::None;
            return;
        }
        let body = Rect::from_min_max(r.left_top() + vec2(0., 66.), r.max);
        match self.side {
            Side::Info => self.profile_info(ui, body, t, prefs, &chat),
            Side::Members => self.roster_panel(ui, body, t, prefs, &chat),
            Side::Media | Side::Search | Side::Scheduled => {
                self.message_search(ui, body, t, prefs, &chat)
            }
            Side::None => (),
        }
    }

    fn profile_info(&mut self, ui: &mut Ui, area: Rect, t: Theme, prefs: &Prefs, c: &Chat) {
        let mut u = child(ui, "bio", area.shrink2(vec2(13., 6.)));
        ScrollArea::vertical()
            .id_salt("info-scroll")
            .show(&mut u, |ui| {
                let w = ui.available_width();
                let (r, _) = ui.allocate_exact_size(vec2(w, 188.), Sense::hover());
                let center = r.center_top();
                let p = ui.painter().clone();
                let front = if !prefs.streamer
                    && let Some(banner) = self.accents.profile(c, t)
                {
                    banner.draw(
                        &p,
                        r.shrink2(vec2(0., 2.)),
                        &mut self.images,
                        t,
                        prefs.auto_photos,
                    )
                } else {
                    t
                };
                self.images
                    .avatar(&p, center + vec2(0., 66.), 98., c, prefs, front);
                if !prefs.streamer
                    && (c.photo_id.is_some() || self.offline() || c.kind == Kind::Saved)
                    && hit(
                        ui,
                        "view-portraits",
                        centered(center + vec2(0., 66.), 98., 98.),
                    )
                    .on_hover_text("Фотографии профиля")
                    .clicked()
                {
                    self.open_portraits(c.id);
                }
                let name = self.title(c, prefs);
                self.images.title_badge(
                    &p,
                    xy(r.left() + 5., r.top() + 127., w - 10., 25.),
                    name,
                    badges::Label::Profile(c),
                    prefs,
                    front,
                );
                text(
                    &p,
                    center + vec2(0., 166.),
                    Align2::CENTER_CENTER,
                    if prefs.streamer {
                        c.kind.label()
                    } else {
                        &c.info
                    },
                    normal(13.),
                    if c.online { front.accent } else { front.dim },
                );
                if !prefs.streamer {
                    if (c.id == self.me || (c.staff.modern && c.can_manage && !c.left))
                        && panel_button(ui, Icon::Sun, "Цвет имени и профиля", t, false).clicked()
                    {
                        self.open_accents(c.id, prefs);
                    }
                    if let Some(warning) = c.warning {
                        ui.colored_label(t.red, warning.message());
                        ui.add_space(8.);
                    }
                    if !c.username.is_empty() {
                        let label = format!("@{}", c.username);
                        if panel_button(ui, Icon::Link, &label, t, false)
                            .on_hover_text("Скопировать имя")
                            .clicked()
                        {
                            ui.ctx().copy_text(label);
                            self.notify("Имя скопировано");
                        }
                    }
                    if let Some(id) = prefs.peer_id.format(c.id)
                        && panel_button(ui, Icon::Hash, &format!("ID {id}"), t, false).clicked()
                    {
                        ui.ctx().copy_text(id);
                    }
                    if let Some(info) = &self.info
                        && info.chat == c.id
                    {
                        if !info.bio.is_empty() {
                            ui.add_space(5.);
                            ui.label(RichText::new(&info.bio).color(t.soft).size(14.));
                            ui.add_space(10.);
                        }
                        if let Some(n) = info.common
                            && n > 0
                        {
                            ui.label(
                                RichText::new(format!("Общие чаты · {n}"))
                                    .color(t.dim)
                                    .size(12.),
                            );
                            ui.add_space(4.);
                        }
                    }
                }
                ui.separator();
                if panel_button(ui, Icon::Search, "Поиск в чате", t, false).clicked() {
                    self.open_side(Side::Search);
                }
                if self.room_allowed(c, prefs)
                    && panel_button(ui, Icon::People, rooms::label(c), t, false).clicked()
                {
                    self.open_room(c.id, prefs);
                }
                if self.can_dial(c, prefs)
                    && panel_button(ui, Icon::Phone, "Позвонить", t, false).clicked()
                {
                    self.open_voice(c.id, prefs);
                }
                if !prefs.streamer
                    && c.kind == Kind::User
                    && panel_button(ui, Icon::Clock, "Звонки в этом чате", t, false).clicked()
                {
                    self.open_calls(Some(c.id), false);
                }
                if panel_button(ui, Icon::Image, "Медиа и файлы", t, false).clicked() {
                    self.open_side(Side::Media);
                }
                if c.forum && panel_button(ui, Icon::Hash, "Все темы", t, false).clicked() {
                    self.reset_topics(c.id);
                }
                if let Some(&id) = self.threads.linked.get(&c.id)
                    && panel_button(
                        ui,
                        Icon::Chat,
                        if c.kind == Kind::Channel {
                            "Группа обсуждения"
                        } else {
                            "Связанный канал"
                        },
                        t,
                        false,
                    )
                    .clicked()
                {
                    if self.chats.contains_key(&id) {
                        self.select(id);
                    } else {
                        self.request(Request::UserChat(id));
                    }
                }
                if MemberGroup::All.allowed(c)
                    && panel_button(
                        ui,
                        Icon::People,
                        if c.kind == Kind::Channel {
                            "Подписчики"
                        } else {
                            "Участники"
                        },
                        t,
                        false,
                    )
                    .clicked()
                {
                    self.open_side(Side::Members);
                }
                if panel_button(ui, Icon::Clock, "Отложенные", t, false).clicked() {
                    self.open_side(Side::Scheduled);
                }
                if panel_button(
                    ui,
                    if c.muted { Icon::Bell } else { Icon::Mute },
                    if c.muted {
                        "Без уведомлений"
                    } else {
                        "Уведомления"
                    },
                    t,
                    false,
                )
                .clicked()
                {
                    self.sheet = Sheet::Mute(c.id);
                }
                if c.kind == Kind::User && !c.locked && !prefs.streamer {
                    if panel_button(
                        ui,
                        if c.contact { Icon::Pen } else { Icon::Plus },
                        if c.contact {
                            "Изменить контакт"
                        } else {
                            "Добавить в контакты"
                        },
                        t,
                        false,
                    )
                    .clicked()
                    {
                        let (first, last) = c.title.split_once(' ').unwrap_or((&c.title, ""));
                        self.tools.first = first.into();
                        self.tools.last = last.into();
                        self.sheet = Sheet::ContactEdit(c.id);
                    }
                    if c.contact
                        && panel_button(ui, Icon::Trash, "Удалить из контактов", t, true).clicked()
                    {
                        self.sheet = Sheet::Confirm(Confirm::RemoveContact(c.id));
                    }
                }
                if !prefs.streamer
                    && self.can_view_sets(c.id)
                    && panel_button(ui, Icon::Emoji, "Наборы группы", t, false).clicked()
                {
                    self.open_group_sets(c.id, false, prefs);
                }
                if !prefs.streamer
                    && c.edit_defaults()
                    && panel_button(ui, Icon::Sliders, "Разрешения группы", t, false).clicked()
                {
                    self.open_policy(c.id, false);
                }
                if !prefs.streamer
                    && c.can_manage
                    && matches!(c.kind, Kind::Channel | Kind::Group)
                    && panel_button(ui, Icon::Emoji, "Разрешённые реакции", t, false).clicked()
                {
                    self.open_reaction_rules(c.id, prefs);
                }
                if c.can_manage && !prefs.streamer {
                    if panel_button(ui, Icon::Pen, "Изменить название", t, false).clicked()
                    {
                        self.edit_title(c);
                    }
                    if let Some(v) = self.info.as_ref().filter(|v| v.chat == c.id)
                        && panel_button(ui, Icon::Info, "Изменить описание", t, false).clicked()
                    {
                        self.edit_about(c.id, v.bio.clone());
                    }
                    if panel_button(ui, Icon::Camera, "Изменить фото чата", t, false).clicked()
                    {
                        self.edit_photo(c.id);
                    }
                }
                if !prefs.streamer
                    && (c.can_manage || c.kind == Kind::User)
                    && let Some(v) = self.info.as_ref().filter(|v| v.chat == c.id)
                {
                    let timer = match v.ttl {
                        0 => "выкл.".into(),
                        86400 => "сутки".into(),
                        604800 => "неделя".into(),
                        2592000 => "30 дней".into(),
                        s => format!("{} ч", s / 3600),
                    };
                    if panel_button(
                        ui,
                        Icon::Clock,
                        &format!("Автоудаление · {timer}"),
                        t,
                        false,
                    )
                    .clicked()
                    {
                        self.edit_timer(c.id, v.ttl);
                    }
                }
                if c.can_invite && !prefs.streamer {
                    if panel_button(ui, Icon::Plus, "Добавить участника", t, false).clicked()
                    {
                        self.tools.contact_query.clear();
                        self.sheet = Sheet::InviteMember(c.id);
                        self.request(Request::Contacts);
                    }
                    if panel_button(ui, Icon::Link, "Создать ссылку", t, false).clicked()
                    {
                        self.new_invite_link(c.id);
                    }
                    let count = self
                        .info
                        .as_ref()
                        .filter(|v| v.chat == c.id)
                        .map_or(0, |v| v.awaiting);
                    let title = if count > 0 {
                        format!("Заявки и ссылки  ·  {count}")
                    } else {
                        "Заявки и ссылки".to_owned()
                    };
                    if panel_button(ui, Icon::People, &title, t, false).clicked() {
                        self.open_access(c.id, count > 0);
                    }
                }
                if let Some(info) = self.info.as_ref().filter(|v| v.chat == c.id)
                    && matches!(c.kind, Kind::User | Kind::Bot)
                {
                    let blocked = info.blocked;
                    if panel_button(
                        ui,
                        Icon::Shield,
                        if blocked {
                            "Разблокировать"
                        } else {
                            "Заблокировать"
                        },
                        t,
                        !blocked,
                    )
                    .clicked()
                    {
                        self.sheet = Sheet::Confirm(Confirm::Block(c.id, !blocked));
                    }
                }
                if !c.left
                    && matches!(c.kind, Kind::Group | Kind::Channel)
                    && panel_button(ui, Icon::LogOut, "Покинуть чат", t, true).clicked()
                {
                    self.sheet = Sheet::Confirm(Confirm::Leave(c.id));
                }
            });
    }

    pub(super) fn open_person(&mut self, chat: Chat) {
        let id = chat.id;
        if !self.chats.contains_key(&id) {
            self.order.push(id);
            self.chats.insert(id, chat);
            self.list_dirty = true;
        }
        self.sheet = Sheet::None;
        self.select(id);
    }

    fn message_search(&mut self, ui: &mut Ui, area: Rect, t: Theme, prefs: &Prefs, c: &Chat) {
        let p = ui.painter().clone();
        let x = area.left() + 14.;
        let w = area.width() - 28.;
        let scheduled = self.side == Side::Scheduled;
        let mut top = if scheduled {
            area.top() + 12.
        } else {
            self.search_inputs(ui, area, c, t, prefs)
        };
        if self.side == Side::None {
            return;
        }
        if !scheduled && self.find.failed {
            if button(
                ui,
                "retry-search",
                xy(x, top, w, 34.),
                "Повторить поиск",
                false,
                t,
            )
            .clicked()
            {
                self.perform_find(self.find.error_append);
            }
            top += 42.;
        } else if !scheduled && !self.find.results.is_empty() {
            if icon_button(
                ui,
                "find-earlier",
                pos2(x + w - 18., top + 14.),
                Icon::Down,
                "Следующий результат · F3",
                t,
            )
            .clicked()
            {
                self.search_step(1);
            }
            if icon_button(
                ui,
                "find-later",
                pos2(x + w - 55., top + 14.),
                Icon::Up,
                "Предыдущий результат · Shift+F3",
                t,
            )
            .clicked()
            {
                self.search_step(-1);
            }
        }
        let list = if scheduled {
            &self.scheduled
        } else {
            &self.find.results
        };
        let count = list.len();
        let idle = self.find.tags.is_empty()
            && self.find.saved.is_none()
            && self.find.query.trim().is_empty()
            && self.find.from.is_none()
            && self.find.interval.is_none()
            && self.find.kind.unwrap_or(FindKind::Text) == FindKind::Text;
        let status = if self.find.waiting.is_some()
            || self.find.dirty.is_some()
            || scheduled && self.planner.busy()
        {
            "Поиск…".to_owned()
        } else if self.find.failed {
            "Не удалось загрузить".into()
        } else if count == 0 {
            if scheduled {
                "Нет отложенных сообщений".into()
            } else if idle {
                "Введите запрос или выберите фильтр".into()
            } else {
                "Совпадений нет".into()
            }
        } else if let Some(i) = self
            .find
            .chosen
            .and_then(|id| list.iter().position(|m| m.id == id))
        {
            format!(
                "{} из {count}{}",
                i + 1,
                if self.find.next != 0 { "+" } else { "" }
            )
        } else {
            format!(
                "Найдено · {count}{}",
                if self.find.next != 0 { "+" } else { "" }
            )
        };
        line(
            &p,
            pos2(x + 3., top + 14.),
            w - if count > 0 && !scheduled { 80. } else { 5. },
            status,
            normal(12.),
            t.dim,
        );
        top += 37.;
        if top + 4. > area.bottom() {
            return;
        }
        let r = Rect::from_min_max(pos2(area.left(), top), area.max);
        let view = child(ui, "results", r);
        let row_h = 76.;
        let more = self.find.next != 0 && !scheduled && !self.find.failed;
        self.find.scroll.resize(
            (row_h * count as f32 + if more { 52. } else { 0. }) as f64,
            r.height() as f64,
        );
        if std::mem::take(&mut self.find.reveal)
            && let Some(i) = self
                .find
                .chosen
                .and_then(|id| list.iter().position(|m| m.id == id))
        {
            let y = i as f64 * row_h as f64;
            let offset = self.find.scroll.offset();
            let target = if y < offset {
                y
            } else {
                (y + row_h as f64 - r.height() as f64).max(offset)
            };
            self.find.scroll.jump(target);
        }
        if !Popup::is_any_open(ui.ctx()) {
            scroll_input(&view, r, &mut self.find.scroll, prefs.motion(), false);
        }
        let skip = (self.find.scroll.offset() / row_h as f64) as usize;
        let shown = (r.height() / row_h).ceil() as usize + 1;
        let mut clicked = None;
        for (i, m) in list.iter().enumerate().skip(skip).take(shown) {
            if m.chat != c.id {
                continue;
            }
            let row = xy(
                x - 5.,
                top + i as f32 * row_h - self.find.scroll.offset() as f32,
                w + 10.,
                row_h - 3.,
            );
            let res = hit(&view, ("result", i), row);
            let p = view.painter();
            if !scheduled && self.find.chosen == Some(m.id) {
                p.rect_filled(row, 11, mix(t.surface, t.accent, 0.18));
            } else if res.hovered() {
                p.rect_filled(row, 11, t.hover);
            }
            let stamp = if scheduled && m.time == WHEN_ONLINE {
                "При входе в сеть".to_owned()
            } else {
                local_time(m.time).format("%d.%m · %H:%M").to_string()
            };
            let sender = if prefs.streamer {
                "Сообщение"
            } else if scheduled {
                m.meta
                    .schedule
                    .as_ref()
                    .and_then(|v| v.period)
                    .map_or("Отправка", |p| interval_name(Some(p)))
            } else if c.id == self.me {
                self.find.saved.as_ref().map_or_else(
                    || {
                        if m.forward.is_empty() {
                            "Избранное"
                        } else {
                            "Переслано"
                        }
                    },
                    |(_, title)| title.as_str(),
                )
            } else if m.outgoing {
                "Вы"
            } else if m.author.is_empty() {
                c.title.as_str()
            } else {
                m.author.as_ref()
            };
            line(
                p,
                row.left_top() + vec2(9., 18.),
                row.width() - 137.,
                sender,
                bold(13.),
                t.accent,
            );
            text(
                p,
                row.right_top() + vec2(-9., 18.),
                Align2::RIGHT_CENTER,
                stamp,
                normal(11.5),
                t.dim,
            );
            let at = row.left_top() + vec2(9., 44.);
            if prefs.streamer || scheduled {
                line(
                    p,
                    at,
                    row.width() - 18.,
                    if prefs.streamer {
                        "Скрыто".into()
                    } else {
                        m.preview()
                    },
                    normal(13.5),
                    t.text,
                );
            } else {
                self.find
                    .snippets
                    .entry(m.id)
                    .or_insert_with(|| lookup::Snippet::new(m, &self.find.query))
                    .draw(p, at, row.width() - 18., t);
            }
            if scheduled {
                if res.clicked() && !prefs.streamer {
                    clicked = Some(m.id);
                }
                res.context_menu(|ui| {
                    if !prefs.streamer && menu_item(ui, Icon::Pen, "Изменить отправку", false)
                    {
                        clicked = Some(m.id);
                    }
                    if menu_item(ui, Icon::Send, "Отправить сейчас", false) {
                        self.sheet = Sheet::Confirm(Confirm::SendNow(c.id, vec![m.id]));
                    }
                    if menu_item(ui, Icon::Trash, "Удалить", true) {
                        self.sheet = Sheet::Confirm(Confirm::RemoveScheduled(c.id, vec![m.id]));
                    }
                });
            } else if res.clicked() {
                clicked = Some(m.id);
            }
        }
        scrollbar(&view, "result-bar", r, &mut self.find.scroll, t);
        if more
            && button(
                &view,
                "more",
                xy(
                    x,
                    top + count as f32 * row_h - self.find.scroll.offset() as f32,
                    w,
                    39.,
                ),
                "Показать ещё",
                false,
                t,
            )
            .clicked()
            && self.find.waiting.is_none()
        {
            self.perform_find(true);
        }
        if let Some(id) = clicked {
            if scheduled {
                self.edit_planned(c.id, id);
            } else {
                self.choose_result(id);
            }
        }
    }
}

pub(super) fn panel_button(ui: &mut Ui, g: Icon, label: &str, t: Theme, danger: bool) -> Response {
    let (r, res) = ui.allocate_exact_size(vec2(ui.available_width(), 38.), Sense::click());
    let p = ui.painter();
    if res.hovered() {
        p.rect_filled(r, 10, t.hover);
    }
    icon(
        p,
        g,
        r.left_center() + vec2(19., 0.),
        19.,
        if danger { t.red } else { t.accent },
    );
    line(
        p,
        r.left_center() + vec2(43., 0.),
        r.width() - 50.,
        label,
        normal(14.),
        if danger { t.red } else { t.text },
    );
    res.on_hover_cursor(CursorIcon::PointingHand)
}
