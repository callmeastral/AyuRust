use super::super::sidebar::menu_item;
use super::*;

const PERIODS: [(Option<i32>, &str); 12] = [
    (None, "Без таймера"),
    (Some(15), "15 секунд"),
    (Some(30), "30 секунд"),
    (Some(60), "1 минута"),
    (Some(300), "5 минут"),
    (Some(900), "15 минут"),
    (Some(3600), "1 час"),
    (Some(6 * 3600), "6 часов"),
    (Some(12 * 3600), "12 часов"),
    (Some(86400), "1 день"),
    (Some(7 * 86400), "7 дней"),
    (Some(30 * 86400), "30 дней"),
];
fn duration(period: Option<i32>) -> &'static str {
    PERIODS
        .iter()
        .find(|(v, _)| *v == period)
        .map_or("По таймеру", |v| v.1)
}

fn switch(ui: &Ui, rect: Rect, label: &str, state: &mut bool, t: Theme) {
    let label_area = Rect::from_min_max(rect.min, rect.max - vec2(53., 0.));
    let clicked = hit(ui, ("toggle-label", label), label_area);
    line(
        ui.painter(),
        label_area.left_center(),
        label_area.width(),
        label,
        normal(14.),
        if clicked.hovered() { t.accent } else { t.text },
    );
    if clicked.clicked() {
        *state = !*state;
    }
    toggle(
        ui,
        label,
        centered(rect.right_center() - vec2(23., 0.), 46., 34.),
        state,
        t,
    );
}

fn rules(ui: &mut Ui, r: Rect, f: &mut NewSurvey, channel: bool, t: Theme) {
    let mut y = r.top();
    let x = r.left();
    let w = r.width();
    line(
        ui.painter(),
        pos2(x, y + 10.),
        w,
        "Время голосования",
        bold(13.),
        t.soft,
    );
    y += 27.;
    let area = xy(x, y, w, 41.);
    let open = hit(ui, "poll-period", area);
    let p = ui.painter().clone();
    p.rect_filled(area, 11, if open.hovered() { t.hover } else { t.surface });
    icon(
        &p,
        Icon::Clock,
        area.left_center() + vec2(21., 0.),
        18.,
        t.accent,
    );
    line(
        &p,
        area.left_center() + vec2(40., 0.),
        w - 80.,
        duration(f.period),
        normal(14.),
        t.text,
    );
    icon(
        &p,
        Icon::Down,
        area.right_center() - vec2(20., 0.),
        16.,
        t.soft,
    );
    Popup::menu(&open).show(|ui| {
        ScrollArea::vertical().max_height(258.).show(ui, |ui| {
            for (period, name) in PERIODS {
                if menu_item(
                    ui,
                    if period == f.period {
                        Icon::Check
                    } else {
                        Icon::Clock
                    },
                    name,
                    false,
                ) {
                    f.period = period;
                }
            }
        });
    });
    y += 52.;
    line(&p, pos2(x, y + 10.), w, "Правила", bold(13.), t.soft);
    y += 27.;
    if !channel {
        switch(
            ui,
            xy(x, y, w, 42.),
            "Показывать, кто как голосовал",
            &mut f.public,
            t,
        );
        y += 42.;
    }
    switch(
        ui,
        xy(x, y, w, 42.),
        "Несколько ответов",
        &mut f.multiple,
        t,
    );
    if !f.multiple {
        f.correct.truncate(1);
    }
    y += 42.;
    switch(
        ui,
        xy(x, y, w, 42.),
        "Перемешивать варианты",
        &mut f.shuffle,
        t,
    );
    y += 42.;
    switch(
        ui,
        xy(x, y, w, 42.),
        "Скрыть итоги до завершения",
        &mut f.hidden,
        t,
    );
    y += 42.;
    if !f.quiz {
        switch(
            ui,
            xy(x, y, w, 42.),
            "Запретить менять голос",
            &mut f.once,
            t,
        );
        y += 42.;
        switch(
            ui,
            xy(x, y, w, 42.),
            "Участники могут добавлять ответы",
            &mut f.open_answers,
            t,
        );
        y += 42.;
    }
    let note = if f.quiz {
        "После отправки ответа в викторине изменить его нельзя."
    } else if f.open_answers {
        "У добавленных вариантов Telegram может показать автора."
    } else if channel {
        "В каналах голосование анонимно."
    } else if f.public {
        "Участники будут видеть имена проголосовавших."
    } else {
        "Имена проголосовавших останутся скрыты."
    };
    let g = p.layout(note.into(), normal(13.), t.soft, w);
    let bottom = y - r.top() + g.size().y + 19.;
    p.galley(pos2(x, y + 10.), g, t.soft);
    ui.set_min_height(bottom);
}
fn editor(ui: &mut Ui, r: Rect, f: &mut NewSurvey, requested: Option<bool>, t: Theme) {
    let p = ui.painter().clone();
    let x = r.left();
    let mut y = r.top();
    let w = r.width();
    if let Some(mode) = requested {
        f.quiz = mode;
        line(
            &p,
            pos2(x, y + 16.),
            w,
            if mode {
                "Бот запросил викторину"
            } else {
                "Бот запросил обычный опрос"
            },
            bold(13.),
            t.accent,
        );
    } else {
        switch(ui, xy(x, y, w, 33.), "Викторина", &mut f.quiz, t);
    }
    if f.quiz {
        f.open_answers = false;
    }
    y += 38.;
    line(&p, pos2(x, y + 8.), w - 66., "Вопрос", bold(13.), t.soft);
    let n = f.question.trim().encode_utf16().count();
    text(
        &p,
        pos2(r.right() - 3., y + 8.),
        Align2::RIGHT_CENTER,
        format!("{n}/255"),
        normal(12.),
        if n > 255 { t.red } else { t.dim },
    );
    y += 22.;
    field(
        ui,
        "poll-question",
        xy(x, y, w, 42.),
        &mut f.question,
        "Что хотите спросить?",
        false,
        t,
    );
    y += 52.;
    line(
        &p,
        pos2(x, y + 9.),
        w,
        if !f.quiz {
            "Варианты ответа"
        } else if f.multiple {
            "Отметьте все правильные ответы"
        } else {
            "Отметьте правильный ответ"
        },
        bold(13.),
        t.soft,
    );
    y += 24.;
    let mut remove = None;
    let dx = if f.quiz { 35. } else { 0. };
    for i in 0..f.answers.len() {
        if f.quiz {
            let at = pos2(x + 13., y + 20.);
            let choice =
                hit(ui, ("correct", i), centered(at, 29., 36.)).on_hover_text("Правильный ответ");
            if choice.clicked() {
                f.toggle_correct(i);
            }
            if f.correct.contains(&i) {
                p.circle_filled(at, 10., t.green);
                icon(&p, Icon::Check, at, 15., Color32::WHITE);
            } else {
                p.circle_stroke(
                    at,
                    9.,
                    Stroke::new(1.6, if choice.hovered() { t.accent } else { t.dim }),
                );
            }
        }
        field(
            ui,
            ("poll-answer", i),
            xy(x + dx, y, w - 38. - dx, 40.),
            &mut f.answers[i],
            "Вариант ответа",
            false,
            t,
        );
        if icon_button(
            ui,
            ("remove-answer", i),
            pos2(r.right() - 15., y + 20.),
            Icon::Close,
            "Очистить или убрать вариант",
            t,
        )
        .clicked()
        {
            remove = Some(i);
        }
        y += 45.;
    }
    if let Some(i) = remove {
        f.remove_answer(i);
    }
    if f.answers.len() < MAX_CHOICES {
        if button(
            ui,
            "another",
            xy(x, y, w, 36.),
            "+ Ещё один вариант",
            false,
            t,
        )
        .clicked()
        {
            let i = f.answers.len();
            f.answers.push(String::new());
            ui.memory_mut(|m| m.request_focus(ui.scope_id().with(("poll-answer", i))));
            ui.scroll_to_rect(xy(x, y + 49., w, 40.), Some(Align::BOTTOM));
        }
        y += 45.;
    }
    if f.quiz {
        y += 2.;
        line(
            &p,
            pos2(x, y + 8.),
            w,
            "Пояснение после ответа",
            bold(13.),
            t.soft,
        );
        y += 23.;
        field(
            ui,
            "poll-solution",
            xy(x, y, w, 40.),
            &mut f.solution,
            "Необязательно, до 200 символов",
            false,
            t,
        );
        y += 45.;
    }
    ui.set_min_height(y - r.top() + 2.);
}
impl Desk {
    pub(in crate::ui::home) fn new_poll_form(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
        chat: ChatId,
    ) {
        let p = ui.painter().clone();
        let pending = self
            .pending
            .values()
            .chain(self.queue.iter().map(|(_, v)| v))
            .any(|r| matches!(r,Request::PostPoll{chat:c,..} if *c==chat));
        let channel = self
            .chats
            .get(&chat)
            .is_some_and(|c| c.kind == Kind::Channel);
        let state = &mut self.interactive;
        let f = &mut state.poll;
        if channel {
            f.public = false;
        }
        let half = (r.width() - 6.) * 0.5;
        for (i, title) in ["Вопрос и ответы", "Параметры"].into_iter().enumerate()
        {
            let area = xy(r.left() + (half + 6.) * i as f32, r.top(), half, 35.);
            let selected = state.rules == (i == 1);
            let resp = hit(ui, ("poll-tab", i), area);
            if resp.clicked() {
                state.rules = i == 1;
            }
            p.rect_filled(
                area,
                10,
                if selected {
                    t.selected
                } else if resp.hovered() {
                    t.hover
                } else {
                    t.surface
                },
            );
            text(
                &p,
                area.center(),
                Align2::CENTER_CENTER,
                title,
                bold(13.5),
                if selected { t.accent } else { t.soft },
            );
        }
        let content = Rect::from_min_max(r.min + vec2(0., 48.), r.max - vec2(0., 84.));
        let mut body = child(ui, "poll-body", content);
        if pending {
            body.disable();
        }
        ScrollArea::vertical()
            .id_salt(("new-poll", state.rules, chat))
            .show(&mut body, |ui| {
                let r = xy(
                    content.left(),
                    ui.cursor().top(),
                    content.width() - 13.,
                    content.height(),
                );
                if state.rules {
                    rules(ui, r, f, channel, t);
                } else {
                    editor(ui, r, f, state.requested, t);
                }
            });
        let desc = format!(
            "{}   ·   {}   ·   {}",
            if f.public {
                "С именами"
            } else {
                "Анонимно"
            },
            if f.multiple {
                "Несколько ответов"
            } else {
                "Один ответ"
            },
            duration(f.period)
        );
        line(
            &p,
            pos2(r.left(), r.bottom() - 63.),
            r.width(),
            desc,
            normal(13.),
            t.soft,
        );
        let label = if pending {
            "Отправка…"
        } else if f.quiz {
            "Отправить викторину"
        } else {
            "Отправить опрос"
        };
        if button(
            ui,
            "create-poll",
            xy(r.left(), r.bottom() - 43., r.width(), 43.),
            label,
            true,
            t,
        )
        .clicked()
            && !pending
        {
            let poll = f.clone();
            if let Err(e) = poll.validate() {
                state.rules = false;
                self.notify(e);
            } else if self.check_posting(chat, Limit::Polls, true) {
                self.request(Request::PostPoll {
                    chat,
                    poll,
                    silent: prefs.silent,
                    reply: self.reply_target(chat),
                });
            }
        }
    }
}
