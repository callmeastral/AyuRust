use super::preferences::Form;
use super::*;

#[derive(Default)]
pub(super) struct Editor {
    demo: HashMap<ChatId, GroupPolicy>,
    view: Option<Page>,
}

#[derive(Default)]
struct Page {
    chat: ChatId,
    before: Option<GroupPolicy>,
    draft: GroupPolicy,
    slow: bool,
    scroll: Scroll,
    reading: Option<Ticket>,
    writing: Option<Ticket>,
    review: Option<GroupChange>,
    error: Option<String>,
}

impl Page {
    fn change(&self) -> GroupChange {
        if self.slow {
            GroupChange::Slow(self.draft.slow)
        } else {
            GroupChange::Defaults(self.draft.defaults)
        }
    }
    fn display(&mut self, f: &mut Form, old: GroupPolicy) {
        if let Some(op) = self.review {
            f.header("Проверьте изменения");
            match op {
                GroupChange::Slow(n) => {
                    if n == 0 {
                        f.note("Отключить медленный режим для всех участников группы.");
                    } else {
                        f.note(&format!(
                            "Участники смогут отправлять по одному сообщению каждые {n} с."
                        ));
                    }
                }
                GroupChange::Defaults(d) => {
                    for &k in Limit::ALL {
                        if old.editable(k) && old.defaults.has(k) != d.has(k) {
                            let value = if d.has(k) {
                                "Запретить"
                            } else {
                                "Разрешить"
                            };
                            f.note(&format!("{value} · {}", k.title()));
                        }
                    }
                }
            }
            f.divider();
            f.note("Изменение затронет всю группу. Личные исключения останутся в силе.");
        } else if self.slow {
            f.header("Интервал между сообщениями");
            for &(n, name) in GroupPolicy::INTERVALS {
                let r = f.row(42.);
                let active = n == self.draft.slow;
                let res = hit(f.ui, ("slow", n), r);
                let p = f.ui.painter();
                if active || res.hovered() {
                    p.rect_filled(
                        r.expand2(vec2(6., 0.)),
                        10,
                        if active { f.t.selected } else { f.t.hover },
                    );
                }
                let ink = if active { f.t.accent } else { f.t.text };
                icon(p, Icon::Clock, r.left_center() + vec2(14., 0.), 17., ink);
                text(
                    p,
                    r.left_center() + vec2(36., 0.),
                    Align2::LEFT_CENTER,
                    name,
                    normal(14.),
                    ink,
                );
                if active {
                    icon(p, Icon::Check, r.right_center() - vec2(14., 0.), 18., ink);
                }
                if res.clicked() {
                    self.draft.slow = n;
                    self.error = None;
                }
            }
            f.note("Участники группы должны ждать указанный интервал между отправками. На администраторов это ограничение не распространяется.");
        } else {
            f.header("Разрешить всем участникам");
            for &k in Limit::ALL {
                if !old.editable(k) {
                    continue;
                }
                let mut enabled = !self.draft.defaults.has(k);
                if f.switch(k.title(), "", &mut enabled) {
                    self.draft.defaults.change(k, !enabled);
                    self.error = None;
                }
            }
            if old.public {
                f.note("В публичной группе изменять информацию и закреплять сообщения могут администраторы.");
            }
            f.note("Индивидуальные ограничения доступны в списке участников.");
        }
    }
}

impl Desk {
    pub(super) fn close_policy(&mut self) {
        if let Some(ticket) = self.policy.view.take().and_then(|p| p.reading) {
            self.cancel_read(ticket);
        }
    }
    pub(super) fn open_policy(&mut self, chat: ChatId, slow: bool) {
        if self.active != Some(chat) || !self.chats.get(&chat).is_some_and(Chat::edit_defaults) {
            return;
        }
        if self
            .pending
            .values()
            .chain(self.queue.iter().map(|(_, r)| r))
            .any(|r| matches!(r,Request::Policy(PolicyOp::Apply(v,_)) if v.chat==chat))
        {
            self.notify("Дождитесь сохранения настроек группы");
            return;
        }
        self.close_policy();
        let ticket = self.request(Request::Policy(PolicyOp::Load(chat)));
        self.policy.view = Some(Page {
            chat,
            reading: Some(ticket),
            slow,
            ..Default::default()
        });
        self.sheet = Sheet::GroupPolicy;
    }
    pub(super) fn policy_result(
        &mut self,
        op: PolicyOp,
        ticket: Ticket,
        result: Result<Reply, String>,
    ) {
        let (chat, change) = match op {
            PolicyOp::Load(c) => (c, None),
            PolicyOp::Apply(v, k) => (v.chat, Some(k)),
        };
        let page =
            self.policy.view.as_mut().filter(|p| {
                p.chat == chat && (p.reading == Some(ticket) || p.writing == Some(ticket))
            });
        let v = match result {
            Ok(Reply::GroupPolicy(v)) if v.chat == chat => v,
            other => {
                let err = other
                    .err()
                    .unwrap_or_else(|| "Не удалось проверить разрешения группы".into());
                if let Some(p) = page {
                    p.reading = None;
                    p.writing = None;
                    p.before = None;
                    p.review = None;
                    p.error = Some(err);
                } else if change.is_some() {
                    self.notify(err);
                }
                return;
            }
        };
        if let Some(page) = page {
            page.reading = None;
            page.writing = None;
            page.review = None;
            page.before = Some(v);
            page.error = None;
            page.scroll.jump(0.);
            match change {
                None => {
                    page.draft = v;
                    page.slow &= v.modern;
                }
                Some(GroupChange::Defaults(_)) => page.draft.defaults = v.defaults,
                Some(GroupChange::Slow(_)) => page.draft.slow = v.slow,
            }
        }
        if change.is_some() {
            if !self.offline() {
                self.sync.peer(chat);
            }
            self.notify("Настройки группы сохранены");
        }
    }
    pub(super) fn example_policy(&self, chat: ChatId) -> GroupPolicy {
        self.policy.demo.get(&chat).copied().unwrap_or_else(|| {
            let c = self.chats.get(&chat);
            GroupPolicy {
                chat,
                modern: c.is_some_and(|c| c.staff.modern),
                forum: c.is_some_and(|c| c.forum),
                ..Default::default()
            }
        })
    }
    pub(super) fn demo_policy(&mut self, op: PolicyOp) -> Result<Reply, String> {
        let v = match op {
            PolicyOp::Load(chat) => self.example_policy(chat),
            PolicyOp::Apply(old, change) => {
                if old != self.example_policy(old.chat)
                    || !self.chats.get(&old.chat).is_some_and(Chat::edit_defaults)
                {
                    return Err("Права изменились. Обновите настройки группы".into());
                }
                let after = old.changed(change)?;
                self.policy.demo.insert(old.chat, after);
                after
            }
        };
        Ok(Reply::GroupPolicy(v))
    }

    pub(super) fn group_form(&mut self, ui: &mut Ui, r: Rect, t: Theme, prefs: &Prefs) {
        let Some(page) = &mut self.policy.view else {
            self.sheet = Sheet::None;
            return;
        };
        let Some(c) = self
            .chats
            .get(&page.chat)
            .filter(|c| c.edit_defaults() && Some(c.id) == self.active && !prefs.streamer)
        else {
            self.sheet = Sheet::None;
            return;
        };
        line(
            ui.painter(),
            r.left_top() + vec2(3., 12.),
            r.width() - 6.,
            &c.title,
            bold(16.),
            t.text,
        );
        if page.reading.is_some() || page.writing.is_some() {
            text(
                ui.painter(),
                r.center(),
                Align2::CENTER_CENTER,
                if page.reading.is_some() {
                    "Получаем настройки…"
                } else {
                    "Сохраняем…"
                },
                normal(14.),
                t.dim,
            );
            return;
        }
        let Some(old) = page.before else {
            let p = ui.painter();
            let g = p.layout(
                page.error.clone().unwrap_or_default(),
                normal(14.),
                t.red,
                r.width() - 12.,
            );
            p.galley(r.left_top() + vec2(5., 52.), g, t.red);
            if button(
                ui,
                "reload-policy",
                xy(r.left(), r.bottom() - 42., r.width(), 42.),
                "Обновить",
                true,
                t,
            )
            .clicked()
            {
                let (chat, slow) = (page.chat, page.slow);
                self.open_policy(chat, slow);
            }
            return;
        };
        let reviewing = page.review.is_some();
        let mut y = r.top() + 31.;
        if !reviewing && old.modern {
            let w = (r.width() - 8.) * 0.5;
            for (i, name) in ["Разрешения", "Медленный режим"].iter().enumerate()
            {
                let slot = xy(r.left() + (w + 8.) * i as f32, y, w, 38.);
                if button(ui, ("switch-mode", i), slot, name, page.slow == (i == 1), t).clicked() {
                    page.slow = i == 1;
                    page.error = None;
                    page.scroll.jump(0.);
                }
            }
            y += 45.;
        }
        let area = Rect::from_min_max(
            pos2(r.left(), y),
            r.max - vec2(0., if page.error.is_some() { 88. } else { 57. }),
        );
        let mut inner = child(ui, ("group-rules", page.slow, reviewing), area);
        scroll_input(&inner, area, &mut page.scroll, prefs.motion(), true);
        let top = area.top() - page.scroll.offset() as f32;
        let mut form = Form::new(&mut inner, area.expand2(vec2(14., 0.)), top, t);
        page.display(&mut form, old);
        page.scroll
            .resize((form.y - top + 12.) as f64, area.height() as f64);
        scrollbar(&inner, "global-rights-scroll", area, &mut page.scroll, t);
        if let Some(err) = &page.error {
            line(
                ui.painter(),
                r.left_bottom() - vec2(0., 67.),
                r.width(),
                err,
                normal(13.),
                t.red,
            );
        }
        let half = (r.width() - 10.) / 2.;
        let left = xy(r.left(), r.bottom() - 43., half, 43.);
        let right = xy(r.right() - half, r.bottom() - 43., half, 43.);
        if let Some(op) = page.review {
            if button(ui, "edit-policy", right, "Назад", false, t).clicked() {
                page.review = None;
                page.scroll.jump(0.);
            } else if button(ui, "save-policy", left, "Подтвердить", true, t).clicked() {
                let ticket = self.request(Request::Policy(PolicyOp::Apply(old, op)));
                self.policy.view.as_mut().unwrap().writing = Some(ticket);
            }
        } else if button(ui, "close-policy", left, "Закрыть", false, t).clicked() {
            self.sheet = Sheet::None;
        } else if button(ui, "preview-policy", right, "Далее", true, t).clicked() {
            let change = page.change();
            match old.changed(change) {
                Ok(_) => {
                    page.review = Some(change);
                    page.scroll.jump(0.);
                    page.error = None;
                }
                Err(e) => page.error = Some(e.into()),
            }
        }
    }
}
