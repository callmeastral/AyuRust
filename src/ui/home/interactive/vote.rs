use super::*;

pub(super) fn timer(poll: &Survey, now: i64) -> String {
    let Some(at) = poll.closes_at else {
        return String::new();
    };
    let n = at.saturating_sub(now).max(0);
    if n >= 86_400 {
        format!("{} д. {} ч.", n / 86_400, (n % 86_400) / 3600)
    } else if n >= 3600 {
        format!("{}:{:02}:{:02}", n / 3600, (n % 3600) / 60, n % 60)
    } else {
        format!("{}:{:02}", n / 60, n % 60)
    }
}
fn status(poll: &Survey, now: i64) -> String {
    let audience = if poll.public {
        "Ваш ответ виден другим"
    } else {
        "Анонимно"
    };
    let phase = if poll.closed {
        "Завершён".to_owned()
    } else if poll.expired(now) {
        "Время вышло".into()
    } else if poll.closes_at.is_some() {
        format!("Осталось {}", timer(poll, now))
    } else {
        String::new()
    };
    let mut words = vec![audience.to_owned(), format!("Голосов {}", poll.total)];
    if !phase.is_empty() {
        words.push(phase);
    }
    words.join("  ·  ")
}

fn answers(
    ui: &mut Ui,
    t: Theme,
    poll: &Survey,
    selected: &mut HashSet<Vec<u8>>,
    me: ChatId,
    now: i64,
    pending: bool,
) -> Option<PollEdit> {
    let mut edit = None;
    let results = poll.results_visible();
    let can_choose = poll.can_vote(now) && !pending;
    for (i, opt) in poll.choices.iter().enumerate() {
        let checked = selected.contains(&opt.key);
        let right = if !pending && poll.can_remove(opt, me, now) {
            38.
        } else {
            0.
        };
        let w = (ui.available_width() - right).max(115.);
        let percent = if results { poll.percent(i) } else { None };
        let space = if percent.is_some() { 63. } else { 14. };
        let g = ui.painter().layout(
            opt.text.clone(),
            normal(14.),
            t.text,
            (w - 40. - space).max(40.),
        );
        let h = (g.size().y + 26.).max(46.);
        let (area, resp) = ui.allocate_exact_size(
            vec2(w, h),
            if can_choose {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        let p = ui.painter();
        let correct = results && poll.quiz && opt.correct;
        let wrong = results && poll.quiz && opt.chosen && !opt.correct;
        let accent = if correct {
            t.green
        } else if wrong {
            t.red
        } else {
            t.accent
        };
        p.rect_filled(
            area,
            11,
            if checked || correct {
                mix(t.surface, accent, 0.16)
            } else if resp.hovered() && can_choose {
                t.hover
            } else {
                t.surface
            },
        );
        let at = area.left_center() + vec2(20., -1.);
        if checked || correct {
            p.circle_filled(at, 9.5, accent);
            icon(
                p,
                if wrong { Icon::Close } else { Icon::Check },
                at,
                15.,
                Color32::WHITE,
            );
        } else {
            p.circle_stroke(at, 8.5, Stroke::new(1.5, t.dim));
        }
        p.galley(
            area.left_center() + vec2(39., -g.size().y * 0.5 - 1.),
            g,
            t.text,
        );
        if let Some(n) = percent {
            text(
                p,
                area.right_center() - vec2(12., 1.),
                Align2::RIGHT_CENTER,
                format!("{n}%"),
                bold(13.),
                accent,
            );
            if n > 0 {
                p.rect_filled(
                    xy(
                        area.left() + 12.,
                        area.bottom() - 6.,
                        (w - 24.) * n as f32 / 100.,
                        3.,
                    ),
                    1,
                    accent,
                );
            }
        }
        if right > 0.
            && icon_button(
                ui,
                ("remove", i),
                area.right_center() + vec2(20., 0.),
                Icon::Trash,
                "Удалить добавленный вариант",
                t,
            )
            .clicked()
        {
            edit = Some(PollEdit::Remove(opt.key.clone()));
        }
        if resp.clicked() && can_choose {
            if checked {
                selected.remove(&opt.key);
            } else {
                if !poll.multiple {
                    selected.clear();
                }
                selected.insert(opt.key.clone());
            }
        }
        if results && let Some(v) = opt.votes {
            resp.on_hover_text(format!("Голосов за вариант — {v}"));
        }
        ui.add_space(2.);
    }
    edit
}

impl Desk {
    pub(in crate::ui::home) fn poll_heading(&self) -> &'static str {
        if let Sheet::Vote(chat, id) = self.sheet
            && self
                .histories
                .get(&chat)
                .and_then(|h| h.get(id))
                .and_then(|m| m.media.survey.as_ref())
                .is_some_and(|p| p.quiz)
        {
            "Викторина"
        } else {
            "Опрос"
        }
    }
    fn poll_busy(&self, chat: ChatId, id: MsgId) -> bool {
        self.pending.values().chain(self.queue.iter().map(|(_,r)|r)).any(|r|
            matches!(r,Request::Vote{chat:c,id:i,..}|Request::PollEdit{chat:c,id:i,..} if *c==chat&&*i==id))
    }
    pub(in crate::ui::home) fn apply_poll_edit(
        &mut self,
        chat: ChatId,
        id: MsgId,
        poll: i64,
        change: PollEdit,
    ) {
        if self.active != Some(chat) || self.poll_busy(chat, id) {
            return;
        }
        let Some(data) = self
            .histories
            .get(&chat)
            .and_then(|h| h.get(id))
            .and_then(|m| m.media.survey.as_ref())
            .filter(|v| v.id == poll)
        else {
            self.notify("Опрос уже изменился");
            return;
        };
        if let Err(e) = data.validate_edit(&change, self.me, chrono::Utc::now().timestamp()) {
            self.notify(e);
            return;
        }
        self.request(Request::PollEdit {
            chat,
            id,
            poll,
            change,
        });
    }
    pub(in crate::ui::home) fn poll_changed(
        &mut self,
        chat: ChatId,
        id: MsgId,
        req: &Request,
        mut msgs: Vec<Message>,
    ) {
        let changed = !matches!(req, Request::RefreshPoll { .. });
        let Some(h) = self.histories.get_mut(&chat) else {
            return;
        };
        let Some(current) = h
            .get(id)
            .and_then(|m| m.media.survey.as_ref())
            .map(|p| p.id)
        else {
            return;
        };
        let same = self.interactive.session == Some((chat, id, current));
        if let Some(m) = msgs.pop().filter(|m| {
            m.chat == chat && m.id == id && m.media.survey.as_ref().is_some_and(|v| v.id == current)
        }) {
            if same
                && matches!(req, Request::Vote { .. })
                && let Some(poll) = m.media.survey.as_ref()
            {
                self.interactive.selected = poll
                    .choices
                    .iter()
                    .filter(|c| c.chosen)
                    .map(|c| c.key.clone())
                    .collect();
            }
            h.upsert(m);
        } else if changed {
            self.refresh_poll(Some(chat), Some(id), current);
        }
        match req {
            Request::Vote { options, .. } => self.notify(if options.is_empty() {
                "Голос отозван"
            } else {
                "Голос учтён"
            }),
            Request::PollEdit { change, .. } => match change {
                PollEdit::Add(_) => {
                    if same {
                        self.interactive.addition.clear();
                    }
                    self.notify("Вариант добавлен");
                }
                PollEdit::Stop => self.notify("Голосование завершено"),
                PollEdit::Remove(_) => self.notify("Вариант удалён"),
            },
            _ => {}
        }
    }

    pub(in crate::ui::home) fn vote_form(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        chat: ChatId,
        id: MsgId,
        prefs: &Prefs,
    ) {
        let Some(poll) = self
            .histories
            .get(&chat)
            .and_then(|h| h.get(id))
            .and_then(|m| m.media.survey.clone())
        else {
            self.sheet = Sheet::None;
            return;
        };
        let now = chrono::Utc::now().timestamp();
        if !poll.closed
            && let Some(at) = poll.closes_at
        {
            if at > now {
                ui.ctx().request_repaint_after_secs(1.);
            } else if self.interactive.expiry_refresh != Some(poll.id) {
                self.interactive.expiry_refresh = Some(poll.id);
                if self.offline() {
                    if let Some(h) = self.histories.get_mut(&chat) {
                        h.update(id, |m| {
                            if let Some(p) = m.media.survey.as_mut() {
                                std::sync::Arc::make_mut(p).closed = true;
                            }
                        });
                    }
                    ui.ctx().request_repaint();
                } else {
                    self.refresh_poll(Some(chat), Some(id), poll.id);
                }
            }
        }
        let pending = self.poll_busy(chat, id);
        let can_vote = poll.can_vote(now);
        let mut inside = child(
            ui,
            "poll-data",
            Rect::from_min_max(r.min, r.max - vec2(0., 58.)),
        );
        let mut details = false;
        let mut edit = None;
        let mut refresh = false;
        let public = !prefs.streamer
            && poll.public
            && poll.results_visible()
            && poll.total > 0
            && self
                .chats
                .get(&chat)
                .is_some_and(|c| !c.left && !matches!(c.kind, Kind::Channel | Kind::Saved));
        let state = &mut self.interactive;
        let selected = &mut state.selected;
        selected.retain(|k| poll.choices.iter().any(|o| o.key == *k));
        ScrollArea::vertical()
            .id_salt(("ballot", chat, id))
            .show(&mut inside, |ui| {
                ui.set_width(r.width() - 14.);
                ui.label(
                    RichText::new(&poll.question)
                        .size(17.)
                        .strong()
                        .color(t.text),
                );
                ui.add_space(3.);
                ui.label(
                    RichText::new(status(&poll, now))
                        .size(13.)
                        .color(if poll.public { t.accent } else { t.soft }),
                );
                if !poll.expired(now) {
                    if let Some(note) = poll.access.reason() {
                        ui.label(RichText::new(note).size(13.).color(t.soft));
                    } else if poll.multiple && can_vote {
                        ui.label(
                            RichText::new("Можно выбрать несколько вариантов")
                                .size(13.)
                                .color(t.soft),
                        );
                    }
                    if poll.hidden {
                        ui.label(
                            RichText::new("Итоги появятся после завершения")
                                .size(13.)
                                .color(t.dim),
                        );
                    }
                    if !poll.change_allowed && !poll.voted() {
                        ui.label(
                            RichText::new("Ответ нельзя будет изменить")
                                .size(13.)
                                .color(t.soft),
                        );
                    }
                }
                ui.add_space(10.);
                edit = answers(ui, t, &poll, selected, self.me, now, pending);
                if !poll.explanation.is_empty() && poll.results_visible() {
                    ui.add_space(8.);
                    ui.label(
                        RichText::new("Пояснение")
                            .strong()
                            .size(13.)
                            .color(t.accent),
                    );
                    ui.label(RichText::new(&poll.explanation).size(14.).color(t.text));
                }
                if poll.can_add(now) && !pending {
                    let (bar, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 41.), Sense::hover());
                    field(
                        ui,
                        "new-option",
                        Rect::from_min_max(bar.min, bar.max - vec2(44., 0.)),
                        &mut state.addition,
                        "Добавить свой вариант",
                        false,
                        t,
                    );
                    if icon_button(
                        ui,
                        "add-option",
                        bar.right_center() - vec2(18., 0.),
                        Icon::Plus,
                        "Добавить в опрос",
                        t,
                    )
                    .clicked()
                    {
                        edit = Some(PollEdit::Add(state.addition.trim().to_owned()));
                    }
                }
                if !pending {
                    ui.add_space(7.);
                    if public {
                        let (bar, _) =
                            ui.allocate_exact_size(vec2(ui.available_width(), 38.), Sense::hover());
                        if button(ui, "all-votes", bar, "Кто проголосовал", false, t).clicked()
                        {
                            details = true;
                        }
                    }
                    if poll.creator && !poll.expired(now) {
                        let (bar, _) =
                            ui.allocate_exact_size(vec2(ui.available_width(), 38.), Sense::hover());
                        let mut style = t;
                        style.text = t.red;
                        if button(ui, "stop-vote", bar, "Завершить голосование", false, style)
                            .clicked()
                        {
                            edit = Some(PollEdit::Stop);
                        }
                    }
                    if !poll.closed
                        && (poll.expired(now)
                            || matches!(
                                poll.access,
                                VoteAccess::Checking | VoteAccess::Unavailable
                            ))
                    {
                        let (bar, _) =
                            ui.allocate_exact_size(vec2(ui.available_width(), 38.), Sense::hover());
                        if button(ui, "reload-vote", bar, "Обновить", false, t).clicked() {
                            refresh = true;
                        }
                    }
                }
            });
        let same = poll
            .choices
            .iter()
            .all(|c| c.chosen == selected.contains(&c.key));
        let done = !can_vote || same;
        let label = if pending {
            "Сохраняем…"
        } else if done {
            "Закрыть"
        } else if selected.is_empty() {
            "Отозвать голос"
        } else if poll.voted() {
            "Изменить ответ"
        } else {
            "Проголосовать"
        };
        if button(
            ui,
            "vote",
            xy(r.left(), r.bottom() - 43., r.width(), 43.),
            label,
            !done,
            t,
        )
        .clicked()
            && !pending
        {
            if done {
                self.sheet = Sheet::None;
            } else {
                let options = poll
                    .choices
                    .iter()
                    .filter(|v| selected.contains(&v.key))
                    .map(|v| v.key.clone())
                    .collect::<Vec<_>>();
                if let Err(e) = poll.validate_vote(&options, now) {
                    self.notify(e);
                } else {
                    self.request(Request::Vote { chat, id, options });
                }
            }
        } else if refresh {
            self.refresh_poll(Some(chat), Some(id), poll.id);
        } else if details {
            self.open_activity(chat, id, true, prefs);
        } else if let Some(change) = edit {
            if matches!(change, PollEdit::Add(_)) {
                self.apply_poll_edit(chat, id, poll.id, change);
            } else {
                self.sheet = Sheet::Confirm(Confirm::Poll(chat, id, poll.id, change));
            }
        }
    }
}
