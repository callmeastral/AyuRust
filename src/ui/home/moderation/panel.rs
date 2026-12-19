use super::*;
use crate::ui::home::preferences::Form;

fn overview(f: &mut Form, a: &MemberAccess) -> Option<Stage> {
    let before = &a.before;
    f.header("Управление");
    if a.may_promote() {
        let label = if before.role == Rank::Admin {
            "Права администратора"
        } else {
            "Назначить администратором"
        };
        if f.action(Icon::Shield, label, false) {
            return Some(Stage::Admin);
        }
    }
    if a.may_ban() && before.role != Rank::Removed {
        if a.modern && !a.channel && f.action(Icon::Sliders, "Ограничить действия", false)
        {
            return Some(Stage::Limits);
        }
        if f.action(Icon::LogOut, "Исключить из чата", true) {
            return Some(Stage::Remove);
        }
    }
    None
}

fn period(f: &mut Form, term: &mut Expiry, current: Option<i32>) {
    f.header("Срок");
    if let Some(end) = current {
        let name = if end <= 0 || end == i32::MAX {
            "Бессрочно".into()
        } else {
            format!("До {}", local_time(end.into()).format("%d.%m.%Y %H:%M"))
        };
        if f.action(
            if *term == Expiry::Existing {
                Icon::Check
            } else {
                Icon::Clock
            },
            &name,
            false,
        ) {
            *term = Expiry::Existing;
        }
    }
    let r = f.row(81.);
    let cell = (r.width() + 7.) / 3.;
    for (i, &x) in Expiry::OPTIONS.iter().enumerate() {
        let a = xy(
            r.left() + (i % 3) as f32 * cell,
            r.top() + (i / 3) as f32 * 42.,
            cell - 7.,
            35.,
        );
        if button(f.ui, ("term", i), a, x.label(), *term == x, f.t).clicked() {
            *term = x;
        }
    }
}

fn unchanged_control(f: &mut Form, label: &str, explainer: &str) {
    let r = f.row(44.);
    let p = f.ui.painter();
    icon(
        p,
        Icon::Lock,
        r.right_center() - vec2(18., 0.),
        17.,
        f.t.dim,
    );
    line(
        p,
        r.left_center(),
        r.width() - 45.,
        label,
        normal(14.),
        f.t.dim,
    );
    f.ui.interact(r, f.ui.scope_id().with(("fixed", label)), Sense::hover())
        .on_hover_text(explainer);
}

impl Editor {
    fn body(&mut self, f: &mut Form) -> Option<ChangeRole> {
        let a = self.snapshot.as_deref()?;
        if let Some(change) = &self.review {
            review(f, a, change);
            return None;
        }
        match self.stage {
            Stage::Overview => {
                if let Some(stage) = overview(f, a) {
                    self.set_stage(stage);
                    return None;
                }
                if a.may_ban()
                    && a.modern
                    && matches!(a.before.role, Rank::Removed | Rank::Restricted)
                {
                    let change = ChangeRole::Restore;
                    if f.action(Icon::Refresh, change.label(a.before.role), false) {
                        return Some(change);
                    }
                }
                if a.may_promote()
                    && a.before.role == Rank::Admin
                    && f.action(Icon::User, "Снять права администратора", true)
                {
                    return Some(ChangeRole::Demote);
                }
                f.divider();
                f.note("Перед применением вы увидите список изменений.");
            }
            Stage::Admin if a.modern => {
                f.header("Подпись администратора");
                let r = f.row(39.);
                if field(
                    f.ui,
                    "role-title",
                    r,
                    &mut self.title,
                    "До 16 символов",
                    false,
                    f.t,
                )
                .changed()
                {
                    self.error = None;
                }
                f.header("Разрешить");
                for &power in Power::ALL {
                    if !power.available(a.channel, a.forum) {
                        continue;
                    }
                    let mut on = self.grants.has(power);
                    if a.may_grant(power) {
                        if f.switch(power.title(), "", &mut on) {
                            self.grants.set(power, on);
                            self.error = None;
                        }
                    } else {
                        unchanged_control(
                            f,
                            power.title(),
                            if on {
                                "У участника есть это право, вы не можете его изменить"
                            } else {
                                "У вас нет этого права"
                            },
                        );
                    }
                }
                if a.before.grants.has(Power::Other) {
                    f.note("Для полного снятия прав используйте «Снять права администратора».");
                }
            }
            Stage::Admin => {
                f.header("Администратор группы");
                f.note("В этой группе администраторы получают общий набор прав. Назначение нужно будет подтвердить.");
            }
            Stage::Limits => {
                let current = (a.before.role == Rank::Restricted).then_some(a.before.until);
                period(f, &mut self.expiry, current);
                if f.action(Icon::Mute, "Запретить отправку сообщений", false)
                {
                    self.denied = self.denied.mute();
                    self.error = None;
                }
                f.header("Разрешить участнику");
                f.note("Выключите действия, которые хотите запретить. Общие правила группы сохраняются.");
                for &k in Limit::ALL {
                    if !k.visible(a.forum) {
                        continue;
                    }
                    if a.defaults.has(k) || k == Limit::Links && a.defaults.has(Limit::Plain) {
                        unchanged_control(f, k.title(), "Запрещено в настройках группы");
                    } else {
                        let mut enabled = !self.denied.has(k);
                        if f.switch(k.title(), "", &mut enabled) {
                            self.denied.change(k, !enabled);
                            self.error = None;
                        }
                    }
                }
            }
            Stage::Remove => {
                if a.modern {
                    period(f, &mut self.expiry, None);
                    f.note("Участник потеряет доступ к чату и не сможет вернуться до окончания запрета.");
                } else {
                    f.header("Исключить участника");
                    f.note("Участник покинет группу. История его сообщений сохранится.");
                }
            }
        }
        None
    }
    fn draft(&self) -> Option<ChangeRole> {
        match self.stage {
            Stage::Overview => None,
            Stage::Admin => Some(ChangeRole::Promote {
                grants: self.grants,
                title: self.title.trim().to_owned(),
            }),
            Stage::Limits => Some(ChangeRole::Restrict {
                denied: self.denied,
                term: self.expiry,
            }),
            Stage::Remove => Some(ChangeRole::Remove(self.expiry)),
        }
    }
}

fn review(f: &mut Form, a: &MemberAccess, change: &ChangeRole) {
    f.header(change.label(a.before.role));
    match change {
        ChangeRole::Promote { grants, title } if a.modern => {
            if a.before.role != Rank::Admin {
                f.note("Участник станет администратором.");
            }
            if title != &a.before.title {
                if title.is_empty() {
                    f.note("Убрать подпись");
                } else {
                    f.note(&format!("Подпись «{title}»"));
                }
            }
            for &k in Power::ALL {
                if grants.has(k) != a.before.grants.has(k) {
                    f.note(&format!(
                        "{}  {}",
                        if grants.has(k) { "+" } else { "−" },
                        k.title()
                    ));
                }
            }
        }
        ChangeRole::Promote { .. } => f.note("Участнику будут выданы права администратора группы."),
        ChangeRole::Demote => {
            f.note("Участник останется в чате и потеряет все права администратора.")
        }
        ChangeRole::Restrict { denied, term } => {
            f.note(term.label());
            for &k in Limit::ALL {
                if k.visible(a.forum) && denied.has(k) != a.before.denied.has(k) {
                    let state = if denied.has(k) {
                        "Запретить"
                    } else {
                        "Разрешить"
                    };
                    f.note(&format!("{state} · {}", k.title()));
                }
            }
        }
        ChangeRole::Remove(term) => {
            if a.modern {
                f.note(term.label());
            }
            f.note(
                "Участник потеряет доступ к чату. Клиент не будет удалять его историю сообщений.",
            );
        }
        ChangeRole::Restore if a.before.role == Rank::Removed => {
            f.note("Пользователь сможет снова вступить в чат. Приглашение не отправляется.");
        }
        ChangeRole::Restore => {
            f.note("Участнику снова доступны все действия, разрешённые в группе.")
        }
    }
}

impl Desk {
    pub(in crate::ui::home) fn roles_form(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
    ) {
        let Some(e) = self.roles.view.as_mut() else {
            self.sheet = Sheet::None;
            return;
        };
        if prefs.streamer
            || self.active != Some(e.chat)
            || self
                .chats
                .get(&e.chat)
                .is_none_or(|c| !c.staff.admin || c.left)
        {
            self.sheet = Sheet::None;
            return;
        }
        let p = ui.painter().clone();
        let a = e.snapshot.as_deref();
        let rank = a.map_or("Участник", |v| v.before.role.label());
        let name = if e.name.is_empty() {
            format!("ID {}", e.user)
        } else {
            e.name.clone()
        };
        let who = xy(r.left(), r.top(), r.width(), 66.);
        p.rect_filled(who, 12, t.surface);
        icon(
            &p,
            Icon::Shield,
            who.left_center() + vec2(27., 0.),
            24.,
            t.accent,
        );
        let start = who.left_center() + vec2(51., 0.);
        line(
            &p,
            start - vec2(0., 11.),
            who.width() - 62.,
            name,
            bold(16.),
            t.text,
        );
        line(
            &p,
            start + vec2(0., 11.),
            who.width() - 62.,
            format!("{rank} · {}", self.chats[&e.chat].title),
            normal(13.),
            t.soft,
        );
        if e.loading.is_some() || e.pending.is_some() {
            text(
                &p,
                r.center(),
                Align2::CENTER_CENTER,
                if e.pending.is_some() {
                    "Применяем изменения…"
                } else {
                    "Проверяем права…"
                },
                normal(14.),
                t.dim,
            );
            return;
        }
        if e.snapshot.is_none() {
            let g = p.layout(
                e.error.clone().unwrap_or_else(|| "Проверьте доступ".into()),
                normal(14.),
                t.red,
                r.width() - 12.,
            );
            p.galley(r.left_top() + vec2(6., 96.), g, t.red);
            if button(
                ui,
                "reload-rights",
                xy(r.left(), r.bottom() - 42., r.width(), 42.),
                "Обновить",
                true,
                t,
            )
            .clicked()
            {
                let (chat, user) = (e.chat, e.user);
                let label = e.name.clone();
                self.edit_role(chat, user, label);
            }
            return;
        }
        let stage = e.stage;
        let reviewing = e.review.is_some();
        let area = Rect::from_min_max(
            who.left_bottom() + vec2(0., 6.),
            r.max - vec2(0., if e.error.is_some() { 92. } else { 60. }),
        );
        let mut inner = child(ui, ("rights", stage as u8, reviewing), area);
        scroll_input(&inner, area, &mut e.scroll, prefs.motion(), true);
        let y = area.top() - e.scroll.offset() as f32;
        let mut form = Form::new(&mut inner, area.expand2(vec2(14., 0.)), y, t);
        let check = e.body(&mut form);
        e.scroll
            .resize((form.y - y + 12.) as f64, area.height() as f64);
        scrollbar(&inner, "role-scroll", area, &mut e.scroll, t);
        if let Some(c) = check {
            e.check(c);
            ui.ctx().request_repaint();
            return;
        }
        if e.stage != stage {
            ui.ctx().request_repaint();
            return;
        }
        if let Some(err) = &e.error {
            line(
                &p,
                r.left_bottom() - vec2(0., 69.),
                r.width(),
                err,
                normal(13.),
                t.red,
            );
        }
        let full = xy(r.left(), r.bottom() - 43., r.width(), 43.);
        let half = (r.width() - 12.) / 2.;
        let left = xy(full.left(), full.top(), half, 43.);
        let right = xy(full.right() - half, full.top(), half, 43.);
        if reviewing {
            if button(ui, "revise-change", right, "Назад", false, t).clicked() {
                e.review = None;
                e.scroll.jump(0.);
            } else if button(ui, "apply-role", left, "Подтвердить", true, t).clicked()
                && let (Some(expected), Some(change)) = (e.snapshot.clone(), e.review.clone())
            {
                let ticket =
                    self.request(Request::Moderation(Moderation::Apply { expected, change }));
                self.roles.view.as_mut().unwrap().pending = Some(ticket);
            }
        } else if e.stage == Stage::Overview {
            if button(ui, "dismiss-roles", full, "Закрыть", false, t).clicked() {
                self.sheet = Sheet::None;
            }
        } else if button(ui, "role-cancel", left, "Назад", false, t).clicked() {
            e.set_stage(Stage::Overview);
        } else if button(ui, "role-review", right, "Далее", true, t).clicked()
            && let Some(c) = e.draft()
        {
            e.check(c);
        }
    }
}
