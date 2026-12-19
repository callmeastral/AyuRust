use super::*;

const HEIGHT: f32 = 58.;

enum Choice {
    Open(Chat),
    Messages(Chat),
    Copy(String),
    Manage(ChatId, String),
}

fn caption(m: &Member, streamer: bool) -> String {
    let role = m.role.label();
    if streamer {
        return role.into();
    }
    if m.role == Rank::Member && m.title.is_empty() {
        return if !m.person.username.is_empty() {
            format!("@{}", m.person.username)
        } else {
            m.person.info.clone()
        };
    }
    if matches!(m.role, Rank::Restricted | Rank::Removed) && (1..i32::MAX).contains(&m.until) {
        return format!(
            "{} до {}",
            role,
            local_time(m.until.into()).format("%d.%m.%y %H:%M")
        );
    }
    if m.title.is_empty() {
        return role.into();
    }
    format!("{role} · {}", m.title)
}

impl Desk {
    pub(in crate::ui::home) fn roster_panel(
        &mut self,
        ui: &mut Ui,
        body: Rect,
        t: Theme,
        prefs: &Prefs,
        c: &Chat,
    ) {
        let area = body.shrink2(vec2(12., 10.));
        let query = xy(area.left(), area.top(), area.width() - 45., 38.);
        if !prefs.streamer {
            let input = field(
                ui,
                "member-lookup",
                query,
                &mut self.roster.query,
                "Имя или @username",
                false,
                t,
            );
            if input.changed() {
                self.changed_roster_query();
                ui.ctx().request_repaint();
            }
            if input.lost_focus()
                && ui.input(|i| i.key_pressed(Key::Enter))
                && self.roster.dirty.is_some()
            {
                self.roster_more();
            }
        }
        let y = if prefs.streamer {
            area.top()
        } else {
            area.top() + 47.
        };
        if !prefs.streamer
            && icon_button(
                ui,
                "refresh-roster",
                area.right_top() + vec2(-18., 19.),
                Icon::Refresh,
                "Обновить",
                t,
            )
            .clicked()
        {
            let q = std::mem::take(&mut self.roster.query);
            self.start_roster(self.roster.group);
            self.roster.query = q;
            if !self.roster.query.is_empty() {
                self.changed_roster_query();
            }
        }
        let current = self.roster.group;
        let selection = xy(area.left(), y, area.width(), 36.);
        let trigger = hit(ui, "role", selection);
        let painter = ui.painter();
        painter.rect_filled(
            selection,
            10,
            if trigger.hovered() {
                t.hover
            } else {
                t.surface
            },
        );
        icon(
            painter,
            Icon::Filter,
            selection.left_center() + vec2(18., 0.),
            16.,
            t.accent,
        );
        line(
            painter,
            selection.left_center() + vec2(37., 0.),
            selection.width() - 94.,
            current.title(),
            bold(13.),
            t.text,
        );
        icon(
            painter,
            Icon::Down,
            selection.right_center() - vec2(17., 0.),
            16.,
            t.soft,
        );
        if self.roster.total > 0 && self.roster.query.is_empty() {
            text(
                painter,
                selection.right_center() - vec2(35., 0.),
                Align2::RIGHT_CENTER,
                self.roster.total,
                normal(12.),
                t.dim,
            );
        }
        Popup::menu(&trigger).show(|ui| {
            use MemberGroup::*;
            for group in [All, Admins, Bots, Restricted, Removed] {
                if group.allowed(c)
                    && ui
                        .selectable_label(current == group, group.title())
                        .clicked()
                {
                    self.start_roster(group);
                    ui.close();
                }
            }
        });
        let rect = Rect::from_min_max(
            selection.left_bottom() + vec2(-4., 7.),
            area.max + vec2(5., 10.),
        );
        let list = child(ui, "roster-rows", rect);
        let r = &mut self.roster;
        let pending = r.busy.is_some() || r.dirty.is_some();
        let n = r.shown.len();
        let tail = r.error.is_some() || pending || r.next.is_some() || n == 0;
        let content = (n + usize::from(tail)) as f32 * HEIGHT;
        r.scroll.resize(content as f64, rect.height() as f64);
        if !Popup::is_any_open(ui.ctx()) {
            scroll_input(&list, rect, &mut r.scroll, prefs.motion(), true);
        }
        let offset = r.scroll.offset() as f32;
        let first = (offset / HEIGHT) as usize;
        let last = (((offset + rect.height()) / HEIGHT).ceil() as usize).min(n);
        let p = list.painter().clone();
        let mut action = None;
        for index in first..last {
            let m = &r.loaded[r.shown[index]];
            let who = &m.person;
            let row = xy(
                rect.left(),
                rect.top() + index as f32 * HEIGHT - offset,
                rect.width() - 5.,
                HEIGHT - 2.,
            );
            let target = hit(
                &list,
                ("member", who.id),
                Rect::from_min_max(
                    row.min,
                    row.max - vec2(if prefs.streamer { 0. } else { 39. }, 0.),
                ),
            );
            if target.hovered() {
                p.rect_filled(row, 10, t.hover);
            }
            self.images
                .avatar(&p, row.left_center() + vec2(26., 0.), 39., who, prefs, t);
            let x = row.left_center() + vec2(56., 0.);
            let name = if !prefs.streamer && who.id == self.me {
                "Вы".into()
            } else {
                who.label(prefs.streamer)
            };
            line(
                &p,
                x - vec2(0., 10.),
                row.width() - 94.,
                name,
                bold(14.),
                t.text,
            );
            let color = match m.role {
                Rank::Admin | Rank::Owner => t.accent,
                Rank::Restricted | Rank::Removed => t.red,
                _ => t.dim,
            };
            line(
                &p,
                x + vec2(0., 10.),
                row.width() - 94.,
                caption(m, prefs.streamer),
                normal(12.),
                color,
            );
            if target.clicked() {
                action = Some(Choice::Open(who.clone()));
            }
            if !prefs.streamer {
                let button = icon_button(
                    &list,
                    ("member-actions", who.id),
                    row.right_center() - vec2(19., 0.),
                    Icon::More,
                    "Действия",
                    t,
                );
                let mut menu = |ui: &mut Ui| {
                    if m.since > 0 && m.role == Rank::Member {
                        ui.weak(format!(
                            "В чате с {}",
                            local_time(m.since.into()).format("%d.%m.%Y")
                        ));
                    }
                    if moderation::available(c, self.me, m)
                        && menu_item(ui, Icon::Shield, "Права участника", false)
                    {
                        action = Some(Choice::Manage(who.id, who.title.clone()));
                    }
                    if menu_item(ui, Icon::Chat, "Открыть чат", false) {
                        action = Some(Choice::Open(who.clone()));
                    }
                    if c.kind == Kind::Group
                        && who.id > 0
                        && menu_item(ui, Icon::Search, "Сообщения автора", false)
                    {
                        action = Some(Choice::Messages(who.clone()));
                    }
                    if !who.username.is_empty()
                        && menu_item(ui, Icon::Copy, "Копировать @username", false)
                    {
                        action = Some(Choice::Copy(format!("@{}", who.username)));
                    }
                };
                Popup::menu(&button).show(&mut menu);
                target.context_menu(menu);
            }
        }
        let mut more = false;
        if tail {
            let bottom = xy(
                rect.left() + 6.,
                rect.top() + n as f32 * HEIGHT - offset + 6.,
                rect.width() - 16.,
                42.,
            );
            if let Some(e) = &r.error {
                more = button(
                    &list,
                    "retry-members",
                    bottom,
                    "Повторить загрузку",
                    false,
                    t,
                )
                .on_hover_text(e)
                .clicked();
            } else if pending {
                text(
                    &p,
                    bottom.center(),
                    Align2::CENTER_CENTER,
                    "Загрузка…",
                    normal(13.),
                    t.dim,
                );
            } else if r.next.is_some() {
                more = button(&list, "more-members", bottom, "Показать ещё", false, t).clicked()
                    || r.scroll.remaining() < 156. && (r.query.is_empty() || r.remote);
            } else {
                text(
                    &p,
                    bottom.center(),
                    Align2::CENTER_CENTER,
                    if r.query.is_empty() {
                        "Список пуст"
                    } else {
                        "Совпадений нет"
                    },
                    normal(13.),
                    t.dim,
                );
            }
        }
        scrollbar(&list, "members-bar", rect, &mut r.scroll, t);
        if more {
            self.roster_more();
        }
        match action {
            Some(Choice::Open(person)) => self.open_person(person),
            Some(Choice::Messages(person)) => {
                self.open_side(Side::Search);
                self.find.from = Some(person.id);
                if !self.members.iter().any(|m| m.id == person.id) {
                    self.members.push(person);
                }
                self.perform_find(false);
            }
            Some(Choice::Manage(id, name)) => self.edit_role(c.id, id, name),
            Some(Choice::Copy(username)) => {
                ui.ctx().copy_text(username);
                self.notify("Имя пользователя скопировано");
            }
            None => (),
        }
    }
}
