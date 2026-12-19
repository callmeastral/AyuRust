use super::*;
mod create;
mod vote;

#[derive(Default)]
pub(super) struct Interaction {
    poll: NewSurvey,
    selected: HashSet<Vec<u8>>,
    requested: Option<bool>,
    rules: bool,
    addition: String,
    session: Option<(ChatId, MsgId, i64)>,
    expiry_refresh: Option<i64>,
    text: String,
    url: Option<String>,
}

pub(super) fn poll_preview(p: &Painter, r: Rect, poll: &Survey, t: Theme, dim: Color32) {
    let x = r.left() + 2.;
    let y = r.top() + 10.;
    let w = r.width() - 4.;
    line(p, pos2(x, y), w, &poll.question, bold(15.), t.text);
    let now = chrono::Utc::now().timestamp();
    let title = if poll.expired(now) {
        "Опрос завершён"
    } else if poll.quiz {
        "Викторина"
    } else if poll.public {
        "Публичный опрос"
    } else {
        "Анонимный опрос"
    };
    line(
        p,
        pos2(x, y + 21.),
        w,
        format!(
            "{title}  ·  {}{}",
            poll.total,
            if !poll.expired(now) && poll.closes_at.is_some() {
                format!("  ·  {}", vote::timer(poll, now))
            } else {
                String::new()
            }
        ),
        normal(12.),
        dim,
    );
    for (i, opt) in poll.choices.iter().take(4).enumerate() {
        let at = pos2(x, y + 51. + 29. * i as f32);
        let accent = if opt.correct && poll.quiz {
            t.green
        } else {
            t.accent
        };
        if poll.results_visible()
            && let Some(value) = poll.percent(i)
        {
            let bar = xy(
                x + 42.,
                at.y + 10.,
                (w - 45.).max(1.) * value as f32 / 100.,
                3.,
            );
            p.rect_filled(bar, 1, accent);
            text(
                p,
                at,
                Align2::LEFT_CENTER,
                format!("{value}%"),
                bold(12.),
                dim,
            );
            line(
                p,
                at + vec2(42., 0.),
                w - 46.,
                &opt.text,
                normal(13.5),
                t.text,
            );
        } else {
            let center = at + vec2(8., 0.);
            p.circle_stroke(center, 6.5, Stroke::new(1.5, dim));
            if opt.chosen {
                p.circle_filled(center, 4., accent);
            }
            line(
                p,
                at + vec2(24., 0.),
                w - 25.,
                &opt.text,
                normal(13.5),
                t.text,
            );
        }
    }
    let rect = xy(x, r.bottom() - 30., w, 30.);
    p.rect_filled(rect, 8, alpha(t.rail, 108));
    let label = if poll.results_visible() {
        "Посмотреть результаты"
    } else {
        if poll.quiz {
            "Открыть викторину"
        } else {
            "Открыть опрос"
        }
    };
    text(
        p,
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        bold(13.),
        t.text,
    );
}

pub(super) fn bot_buttons(
    ui: &Ui,
    p: &Painter,
    r: Rect,
    board: &BotBoard,
    id: MsgId,
    t: Theme,
) -> Option<BotKey> {
    let mut chosen = None;
    for (i, row) in board.iter().enumerate() {
        if row.is_empty() {
            continue;
        }
        let y = r.bottom() + 5. + i as f32 * 38.;
        if y > p.clip_rect().bottom() || y + 34. < p.clip_rect().top() {
            continue;
        }
        let w = ((r.width() + 4.) / row.len() as f32 - 4.).max(6.);
        for (j, key) in row.iter().enumerate() {
            let tile = xy(r.left() + j as f32 * (w + 4.), y, w, 34.);
            let press = hit(ui, ("bot-key", id, i, j), tile).on_hover_text(&key.title);
            let bg = match key.color {
                1 => t.action,
                2 => t.green,
                3 => t.red,
                _ => t.surface,
            };
            p.rect_filled(
                tile,
                9,
                if press.hovered() {
                    mix(bg, t.accent, 0.2)
                } else {
                    bg
                },
            );
            let color = if key.color == 0 {
                t.text
            } else {
                Color32::WHITE
            };
            let text_width = p
                .layout_no_wrap(key.title.clone(), bold(13.), color)
                .size()
                .x;
            let space = (w - 12.).max(1.);
            line(
                p,
                tile.left_center() + vec2(((w - text_width) * 0.5).max(6.), 0.),
                space,
                &key.title,
                bold(13.),
                color,
            );
            if press.clicked() {
                chosen = Some(key.clone());
            }
        }
    }
    chosen
}

impl Desk {
    pub(super) fn refresh_poll(&mut self, chat: Option<ChatId>, id: Option<MsgId>, poll: i64) {
        let Some(chat) = chat.or(self.active) else {
            return;
        };
        let Some(history) = self.histories.get(&chat) else {
            return;
        };
        let Some(id) = id.or_else(|| {
            history
                .visible()
                .iter()
                .rev()
                .find(|m| m.media.survey.as_ref().is_some_and(|s| s.id == poll))
                .map(|m| m.id)
        }) else {
            return;
        };
        if !self.offline()
            && history
                .get(id)
                .is_some_and(|m| m.media.survey.as_ref().is_some_and(|s| s.id == poll))
            && !self
                .pending
                .values()
                .chain(self.queue.iter().map(|(_, v)| v))
                .any(|r| matches!(r,Request::RefreshPoll{chat:c,id:i} if *c==chat && *i==id))
        {
            self.request(Request::RefreshPoll { chat, id });
        }
    }

    pub(super) fn open_poll(&mut self, chat: ChatId, id: MsgId) {
        let Some(poll) = self
            .histories
            .get(&chat)
            .and_then(|h| h.get(id))
            .and_then(|m| m.media.survey.as_ref())
        else {
            return;
        };
        self.interactive.addition.clear();
        self.interactive.session = Some((chat, id, poll.id));
        self.interactive.expiry_refresh = None;
        self.interactive.selected = poll
            .choices
            .iter()
            .filter(|v| v.chosen)
            .map(|v| v.key.clone())
            .collect();
        self.sheet = Sheet::Vote(chat, id);
        self.refresh_poll(Some(chat), Some(id), poll.id);
    }
    pub(super) fn new_poll(&mut self, chat: ChatId) {
        if !self.check_posting(chat, Limit::Polls, false) {
            return;
        }
        self.interactive.requested = None;
        self.interactive.rules = false;
        self.interactive.poll = NewSurvey {
            answers: vec![String::new(), String::new()],
            ..Default::default()
        };
        self.sheet = Sheet::NewPoll(chat);
    }

    pub(super) fn bot_clicked(&mut self, chat: ChatId, id: MsgId, key: BotKey, ctx: &Context) {
        match key.action {
            KeyAction::Link(url) => self.open_link(url),
            KeyAction::Copy(text) => {
                ctx.copy_text(text);
                self.notify("Текст скопирован");
            }
            KeyAction::User(user) => {
                if self.chats.contains_key(&user) {
                    self.select(user);
                } else {
                    self.request(Request::UserChat(user));
                }
            }
            KeyAction::Draft(s) => self.put_text(s),
            KeyAction::Query {
                query,
                same,
                targets,
            } => self.inline_button(chat, id, query, same, targets),
            KeyAction::Poll(mode) => {
                self.new_poll(chat);
                self.interactive.requested = mode;
                self.interactive.poll.quiz = mode.unwrap_or(false);
            }
            KeyAction::Callback(data) => {
                if !self
                    .pending
                    .values()
                    .any(|r| matches!(r,Request::Callback{chat:c,id:m,..} if *c==chat && *m==id))
                {
                    self.request(Request::Callback { chat, id, data });
                }
            }
            KeyAction::Unavailable(msg) => self.notify(msg),
        }
    }
    fn put_text(&mut self, text: String) {
        if !self.draft.empty() {
            self.notify("Сначала освободите поле ввода");
            return;
        }
        self.draft.text = text;
        self.draft.entities.clear();
        self.focus_composer = true;
        self.changed();
    }
    pub(super) fn show_bot_answer(&mut self, text: String, alert: bool, url: Option<String>) {
        if alert || url.is_some() {
            self.interactive.text = text;
            self.interactive.url = url;
            self.sheet = Sheet::BotAnswer;
        } else if !text.is_empty() {
            self.notify(text);
        }
    }
    pub(super) fn bot_answer(&mut self, ui: &mut Ui, r: Rect, t: Theme) {
        let mut content = child(
            ui,
            "answer-text",
            Rect::from_min_max(r.min, r.max - vec2(0., 54.)),
        );
        ScrollArea::vertical().show(&mut content, |ui| {
            ui.label(&self.interactive.text);
            if let Some(s) = &self.interactive.url {
                ui.add_space(8.);
                ui.label(RichText::new(s).color(t.accent));
            }
        });
        let label = if self.interactive.url.is_some() {
            "Перейти по ссылке"
        } else {
            "Понятно"
        };
        if button(
            ui,
            "ack",
            xy(r.left(), r.bottom() - 43., r.width(), 43.),
            label,
            true,
            t,
        )
        .clicked()
        {
            self.sheet = Sheet::None;
            if let Some(s) = self.interactive.url.take() {
                self.open_link(s);
            }
        }
    }
}

impl Desk {
    pub(super) fn preview_quiz(&mut self, scene: &str) {
        let chat = -201;
        self.select(chat);
        self.new_poll(chat);
        let open = scene == "open-vote";
        let f = if open {
            NewSurvey {
                question: "Куда отправимся на выходных?".to_owned(),
                answers: ["Озеро", "Смотровая площадка", "Сосновый бор"]
                    .map(str::to_string)
                    .to_vec(),
                public: true,
                open_answers: true,
                period: Some(86400),
                multiple: true,
                ..Default::default()
            }
        } else {
            NewSurvey {
                question: "Какая планета ближе всего к Солнцу?".into(),
                answers: ["Венера", "Меркурий", "Марс", "Земля"]
                    .map(str::to_owned)
                    .to_vec(),
                quiz: true,
                correct: vec![1],
                solution: "Меркурий делает оборот вокруг Солнца за 88 земных суток.".into(),
                period: Some(300),
                shuffle: true,
                ..Default::default()
            }
        };
        if matches!(scene, "poll-settings" | "quiz-form") {
            self.interactive.rules = scene == "poll-settings";
            self.interactive.poll = f;
            return;
        }
        let Some(h) = self.histories.get_mut(&chat) else {
            return;
        };
        let Some(id) = h.last_remote().map(|m| m.id) else {
            return;
        };
        h.update(id, |m| {
            m.outgoing = true;
            m.media = super::demo::demo_survey(&f, id).into();
            m.text.clear();
            m.reply = None;
            if let Some(data) = m.media.survey.as_mut() {
                let poll = std::sync::Arc::make_mut(data);
                if scene == "quiz-results" {
                    poll.total = 20;
                    for (i, (v, n)) in poll.choices.iter_mut().zip([2, 15, 1, 2]).enumerate() {
                        v.chosen = i == 0;
                        v.votes = Some(n);
                    }
                }
            }
        });
        self.open_poll(chat, id);
    }
}
