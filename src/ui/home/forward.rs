use super::*;
mod answer;

#[derive(Default)]
pub(super) struct Forward {
    pub to: Option<ChatId>,
    pub choosing: bool,
    topic: String,
    options: ForwardOptions,
    answer: Option<answer::External>,
}
impl Desk {
    fn can_share(&self, chat: ChatId, ids: &[MsgId]) -> bool {
        self.chats.get(&chat).is_some_and(|c| !c.protected)
            && self.histories.get(&chat).is_some_and(|h| {
                ids.iter()
                    .all(|&id| h.get(id).is_some_and(|m| m.can_export() && !m.service))
            })
    }
    pub(super) fn begin_forward(&mut self, chat: ChatId, ids: Vec<MsgId>, silent: bool) {
        let options = ForwardOptions {
            silent,
            ..Default::default()
        };
        if let Err(e) = options.check(&ids) {
            self.notify(e);
            return;
        }
        if !self.can_share(chat, &ids) {
            self.notify("Эти сообщения нельзя пересылать");
            return;
        }
        self.tools.contact_query.clear();
        self.forwarding = Forward {
            options,
            ..Default::default()
        };
        self.sheet = Sheet::Forward(chat, ids);
    }
    pub(super) fn forward_topic(&mut self, topic: crate::telegram::Topic) {
        if topic.closed || topic.hidden {
            self.notify("Эта тема закрыта");
            return;
        }
        self.forwarding.choosing = false;
        self.forwarding.options.topic = Some(topic.id);
        self.forwarding.topic = topic.title;
    }
    pub(super) fn forward_review(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
        chat: ChatId,
        ids: &[MsgId],
    ) {
        if prefs.streamer || !self.can_share(chat, ids) {
            self.sheet = Sheet::None;
            self.notify("Пересылка недоступна");
            return;
        }
        let Some(to) = self.forwarding.to else {
            return;
        };
        let busy = self
            .forwarding
            .answer
            .as_ref()
            .is_some_and(|a| a.wait.is_some());
        let Some(c) = self.chats.get(&to).filter(|c| !c.locked) else {
            self.forwarding.to = None;
            return;
        };
        let (x, y, w) = (r.left(), r.top(), r.width());
        let p = ui.painter().clone();
        let target = xy(x, y, w, 64.);
        p.rect_filled(target, 12, t.surface);
        self.images
            .avatar(&p, target.left_center() + vec2(31., 0.), 43., c, prefs, t);
        let at = target.left_center() + vec2(63., 0.);
        line(
            &p,
            at - vec2(0., 10.),
            w - 105.,
            self.title(c, prefs),
            bold(15.),
            t.text,
        );
        line(
            &p,
            at + vec2(0., 11.),
            w - 105.,
            if busy {
                "Отправка…"
            } else if self.forwarding.choosing {
                "Вернуться к сообщению"
            } else {
                "Изменить получателя"
            },
            normal(12.5),
            t.accent,
        );
        icon(
            &p,
            Icon::Back,
            target.right_center() - vec2(24., 0.),
            17.,
            t.dim,
        );
        if !busy && hit(ui, "recipient", target).clicked() {
            if self.forwarding.choosing {
                self.forwarding.choosing = false;
            } else {
                self.forwarding.to = None;
                self.forwarding.topic.clear();
                self.forwarding.options.topic = None;
            }
            return;
        }
        if self.forwarding.choosing {
            self.topics_form(
                ui,
                Rect::from_min_max(pos2(x, y + 77.), r.max),
                t,
                prefs,
                to,
            );
            return;
        }
        let mut top = y + 74.;
        if c.forum {
            let title = if self.forwarding.topic.is_empty() {
                "Общая тема"
            } else {
                &self.forwarding.topic
            };
            let row = xy(x, top, w, 38.);
            p.rect_filled(row, 9, t.surface);
            icon(
                &p,
                Icon::Hash,
                row.left_center() + vec2(20., 0.),
                17.,
                t.accent,
            );
            line(
                &p,
                row.left_center() + vec2(38., 0.),
                w - 82.,
                title,
                normal(14.),
                t.text,
            );
            icon(
                &p,
                Icon::Next,
                row.right_center() - vec2(20., 0.),
                17.,
                t.dim,
            );
            if !busy && hit(ui, "pick-forward-topic", row).clicked() {
                self.forwarding.choosing = true;
                self.threads.query.clear();
                self.find_topics(to, false);
                return;
            }
            top += 49.;
        }
        if self.forwarding.answer.is_some() {
            self.external_panel(ui, Rect::from_min_max(pos2(x, top), r.max), t, prefs);
            return;
        }
        let history = &self.histories[&chat];
        let captions = ids.iter().any(|&id| {
            history
                .get(id)
                .is_some_and(ForwardOptions::can_remove_caption)
        });
        let options = &mut self.forwarding.options;
        if !captions {
            options.remove_captions = false;
        }
        let control_count = 2 + usize::from(captions);
        let options_y = r.bottom() - 55. - control_count as f32 * 41.;
        let preview = Rect::from_min_max(pos2(x, top), pos2(r.right(), options_y - 8.));
        let mut list = child(ui, "forward-preview", preview);
        ScrollArea::vertical().show_rows(&mut list, 52., ids.len(), |ui, range| {
            for i in range {
                let Some(m) = history.get(ids[i]) else {
                    continue;
                };
                let (row, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 52.), Sense::hover());
                let p = ui.painter();
                p.rect_filled(xy(row.left() + 2., row.top() + 7., 3., 38.), 2, t.accent);
                let title = if options.anonymous {
                    "Без имени автора"
                } else if !m.forward.is_empty() {
                    m.forward.as_ref()
                } else {
                    m.author.as_ref()
                };
                let preview = if options.remove_captions && ForwardOptions::can_remove_caption(m) {
                    m.media.kind.label().to_owned()
                } else {
                    m.preview()
                };
                line(
                    p,
                    row.left_center() + vec2(16., -10.),
                    row.width() - 20.,
                    title,
                    bold(13.),
                    t.accent,
                );
                line(
                    p,
                    row.left_center() + vec2(16., 10.),
                    row.width() - 20.,
                    preview.trim_start_matches("Вы: "),
                    normal(14.),
                    t.text,
                );
            }
        });
        let mut yy = options_y;
        let mut switch = |id: &str, label: &str, value: &mut bool| {
            let row = xy(x, yy, w, 40.);
            let label_area = xy(x, yy, w - 55., 40.);
            line(&p, row.left_center(), w - 57., label, normal(14.5), t.soft);
            if hit(ui, ("toggle-text", id), label_area).clicked() {
                *value = !*value;
            }
            toggle(
                ui,
                id,
                centered(row.right_center() - vec2(24., 0.), 47., 34.),
                value,
                t,
            );
            yy += 41.;
        };
        let was = options.anonymous;
        switch("anonymous", "Скрыть имя автора", &mut options.anonymous);
        if was && !options.anonymous {
            options.remove_captions = false;
        }
        if captions {
            switch(
                "remove-cap",
                "Убрать подписи к медиа",
                &mut options.remove_captions,
            );
            if options.remove_captions {
                options.anonymous = true;
            }
        }
        switch("silent", "Без звука", &mut options.silent);
        let opts = *options;
        let label = if to == self.me {
            "Сохранить в «Избранном»"
        } else {
            "Переслать"
        };
        if button(
            ui,
            "forward",
            xy(x, r.bottom() - 43., w, 43.),
            &format!("{label}  ·  {}", ids.len()),
            true,
            t,
        )
        .clicked()
        {
            if c.forum && self.forum.blocked(to, opts.topic.unwrap_or(1)) {
                self.notify("Эта тема недоступна. Выберите другую");
                return;
            }
            if let Err(e) = opts.check(ids) {
                self.notify(e);
                return;
            }
            if c.slowed() && ids.len() > 1 {
                self.notify("Медленный режим · выберите одно сообщение");
                return;
            }
            for &id in ids {
                if let Some(m) = self.histories.get(&chat).and_then(|h| h.get(id))
                    && let Some(e) = self.posting_issue(to, Limit::for_media(&m.media.kind), true)
                {
                    self.notify(e);
                    return;
                }
            }
            self.request(Request::Forward {
                chat,
                ids: ids.to_vec(),
                to,
                options: opts,
            });
            self.sheet = Sheet::None;
            self.selected.clear();
            self.forwarding = Forward::default();
        }
    }
}
