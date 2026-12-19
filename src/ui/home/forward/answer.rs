use super::*;

pub(super) struct External {
    draft: CrossReply,
    pub(super) wait: Option<Ticket>,
    previous: Option<CrossReply>,
    focus: bool,
}
impl Forward {
    pub(in crate::ui::home) fn answering(&self) -> bool {
        self.answer.is_some()
    }
}
impl Desk {
    pub(in crate::ui::home) fn begin_external(
        &mut self,
        chat: ChatId,
        id: MsgId,
        quote: Option<std::sync::Arc<Quotation>>,
        prefs: &Prefs,
    ) {
        let Some(m) = self.histories.get(&chat).and_then(|h| h.get(id)) else {
            return;
        };
        if prefs.streamer
            || !self.can_share(chat, &[id])
            || self
                .chats
                .get(&chat)
                .is_none_or(|c| !self.local.accepts(m, c.kind, prefs))
        {
            return;
        }
        let draft = CrossReply::new(m, quote, prefs.silent);
        if !draft.still_current(m) {
            self.notify("Для этого сообщения ответ в другом чате недоступен");
            return;
        }
        self.begin_forward(chat, vec![id], prefs.silent);
        self.forwarding.answer = Some(External {
            draft,
            wait: None,
            previous: None,
            focus: true,
        });
    }
    fn source_ok(&self, d: &CrossReply, prefs: &Prefs) -> bool {
        !prefs.streamer
            && self.chats.get(&d.source).is_some_and(|c| {
                !c.protected
                    && self
                        .histories
                        .get(&d.source)
                        .and_then(|h| h.get(d.id))
                        .is_some_and(|m| d.still_current(m) && self.local.accepts(m, c.kind, prefs))
            })
    }
    fn post_external(&mut self, prefs: &Prefs) {
        let Some(to) = self.forwarding.to else {
            return;
        };
        let Some(answer) = self.forwarding.answer.as_ref().filter(|a| a.wait.is_none()) else {
            return;
        };
        let Some(c) = self.chats.get(&to).filter(|c| !c.locked) else {
            return;
        };
        let mut item = answer.draft.clone();
        if !self.source_ok(&item, prefs)
            || !matches!(&self.sheet,Sheet::Forward(chat,ids) if *chat==item.source&&ids.as_slice()==[item.id])
        {
            self.notify("Сообщение изменилось. Откройте ответ заново");
            return;
        }
        item.to = to;
        item.topic = self.forwarding.options.topic.filter(|_| c.forum);
        if c.forum && self.forum.blocked(to, item.topic.unwrap_or(1)) {
            self.notify("Эта тема недоступна");
            return;
        }
        item.message = item.message.trim().to_owned();
        if let Err(e) = item.validate() {
            self.notify(e);
            return;
        }
        if let Some(old) = &answer.previous {
            item.nonce = old.nonce;
            if &item != old {
                item.nonce = rand::random();
            }
        }
        if !self.check_posting(to, Limit::Plain, true) {
            return;
        }
        let ticket = self.request(Request::CrossReply(Box::new(item.clone())));
        if let Some(a) = self.forwarding.answer.as_mut() {
            a.wait = Some(ticket);
            a.previous = Some(item);
        }
    }
    pub(in crate::ui::home) fn external_result(&mut self, ticket: Ticket, ok: bool) {
        let Some(a) = self
            .forwarding
            .answer
            .as_mut()
            .filter(|a| a.wait == Some(ticket))
        else {
            return;
        };
        a.wait = None;
        if ok {
            if matches!(self.sheet, Sheet::Forward(..)) {
                self.sheet = Sheet::None;
                self.notify("Ответ отправлен");
            }
            self.forwarding = Forward::default();
        }
    }
    pub(super) fn external_panel(&mut self, ui: &mut Ui, r: Rect, t: Theme, prefs: &Prefs) {
        let Some(editor) = &self.forwarding.answer else {
            return;
        };
        let item = &editor.draft;
        let valid = self.source_ok(item, prefs);
        let old = self
            .histories
            .get(&item.source)
            .and_then(|h| h.get(item.id));
        let (title, body) = if let Some(m) = old.filter(|_| valid) {
            let label = if m.author.is_empty() {
                self.chats
                    .get(&item.source)
                    .map(|c| c.title.as_str())
                    .unwrap_or("Сообщение")
            } else {
                m.author.as_ref()
            };
            (
                format!("Ответ · {label}"),
                item.quote
                    .as_deref()
                    .map(Quotation::preview)
                    .unwrap_or_else(|| m.body_preview()),
            )
        } else {
            (
                "Источник изменился".to_owned(),
                "Откройте сообщение заново".to_owned(),
            )
        };
        let p = ui.painter().clone();
        let x = r.left();
        let w = r.width();
        let snippet = xy(x, r.top() + 3., w, 58.);
        let accent = if valid { t.accent } else { t.red };
        p.rect_filled(snippet, 10, alpha(accent, 21));
        p.rect_filled(xy(x, snippet.top() + 5., 3., 48.), 2, accent);
        line(
            &p,
            snippet.left_center() + vec2(14., -10.),
            w - 26.,
            title,
            bold(13.),
            accent,
        );
        line(
            &p,
            snippet.left_center() + vec2(14., 11.),
            w - 26.,
            body,
            normal(13.),
            t.text,
        );
        let a = self.forwarding.answer.as_mut().unwrap();
        let busy = a.wait.is_some();
        let bottom = r.bottom() - 43.;
        let controls = xy(x, bottom - 46., w, 40.);
        let tip = if a.previous.is_some() && !busy {
            "Перед повтором проверьте чат получателя"
        } else {
            "Получатель увидит цитату и имя автора"
        };
        line(
            &p,
            pos2(x + 2., snippet.bottom() + 17.),
            w - 4.,
            tip,
            normal(12.5),
            t.soft,
        );
        let area = Rect::from_min_max(
            pos2(x, snippet.bottom() + 35.),
            pos2(r.right(), controls.top() - 7.),
        );
        soft_rect(&p, area, 12, t.surface, t.border);
        let mut content = child(ui, "answer-editor", area.shrink2(vec2(12., 10.)));
        ScrollArea::vertical().show(&mut content, |ui| {
            let input = ui.add(
                TextEdit::multiline(&mut a.draft.message)
                    .font(normal(15.))
                    .interactive(!busy)
                    .char_limit(4096)
                    .hint_text("Напишите ответ")
                    .frame(Frame::NONE)
                    .desired_width(ui.available_width())
                    .desired_rows(3),
            );
            if !busy && std::mem::take(&mut a.focus) {
                input.request_focus();
            }
        });
        let n = a.draft.message.chars().count();
        line(
            &p,
            controls.left_center(),
            w - 110.,
            format!("{n} / 4096"),
            normal(12.5),
            t.soft,
        );
        if !busy {
            let control = centered(controls.right_center() - vec2(24., 0.), 47., 34.);
            let label = xy(
                control.left() - 108.,
                controls.top(),
                107.,
                controls.height(),
            );
            text(
                &p,
                label.right_center() - vec2(11., 0.),
                Align2::RIGHT_CENTER,
                "Без звука",
                normal(13.),
                t.text,
            );
            if hit(ui, "silent-answer-label", label).clicked() {
                a.draft.silent = !a.draft.silent;
            }
            toggle(ui, "silent-answer", control, &mut a.draft.silent, t);
        }
        let enabled = valid && !busy && !a.draft.message.trim().is_empty();
        let send = xy(x, bottom, w, 42.);
        if enabled {
            if button(
                ui,
                "submit-answer",
                send,
                if self.offline() {
                    "Ответить в демочате"
                } else {
                    "Отправить ответ"
                },
                true,
                t,
            )
            .clicked()
            {
                self.post_external(prefs);
            }
        } else {
            p.rect_filled(send, 11, t.surface);
            text(
                &p,
                send.center(),
                Align2::CENTER_CENTER,
                if busy {
                    "Отправка…"
                } else {
                    "Отправить ответ"
                },
                bold(14.),
                t.dim,
            );
        }
    }
    pub(in crate::ui::home) fn demo_external(
        &mut self,
        item: &CrossReply,
    ) -> Result<Reply, String> {
        item.validate()?;
        let Some(src) = self
            .histories
            .get(&item.source)
            .and_then(|h| h.get(item.id))
            .filter(|m| item.still_current(m) && self.can_share(item.source, &[item.id]))
        else {
            return Err("Исходное сообщение изменилось".to_string());
        };
        let origin = ReplyOrigin::Other {
            chat: item.source,
            id: Some(item.id),
            name: src.author.to_string(),
            author: src.sender,
        };
        self.demo_history(item.to, 40);
        let id = self
            .histories
            .get(&item.to)
            .and_then(History::last_remote)
            .map_or(1, |m| m.id + 1);
        let m = Message {
            chat: item.to,
            id,
            sender: self.me,
            author: self.name.as_str().into(),
            time: chrono::Utc::now().timestamp(),
            outgoing: true,
            text: item.message.clone(),
            thread: item.topic,
            silent_delivery: item.silent,
            meta: crate::model::MessageFields {
                reply_extra: Some(
                    ReplyExtra {
                        origin,
                        quote: item.quote.clone(),
                    }
                    .into(),
                ),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        };
        Ok(Reply::Delivered {
            chat: item.to,
            messages: vec![m],
            missing: Vec::new(),
        })
    }
    pub(in crate::ui::home) fn sample_external(&mut self, prefs: &Prefs, scene: &str) {
        if !self.offline() {
            return;
        }
        self.select(101);
        let Some(source) = self.histories.get(&101).and_then(|h| h.get(537)) else {
            return;
        };
        let quote = Quotation::select(&source.text, 6, 13, "в 15:30").ok();
        self.begin_external(101, 537, quote, prefs);
        if scene == "cross-reply"
            && let Some(a) = &mut self.forwarding.answer
        {
            self.forwarding.to = Some(103);
            a.draft.message = "Успеешь подойти к этому времени?".to_owned();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn setup() -> (Desk, Prefs, Context) {
        let p = Prefs::default();
        let mut d = Desk::demo(&Options::parse(["--demo".to_string()].into_iter()));
        d.sample_external(&p, "cross-reply");
        assert!(d.forwarding.answering());
        d.queue.clear();
        (d, p, Context::default())
    }
    #[test]
    fn a_second_click_never_duplicates_the_send_and_both_drafts_survive() {
        let (mut d, p, ctx) = setup();
        d.draft.text = "Неотправленное".into();
        d.local.drafts.insert(103, "Оставить здесь".to_owned());
        d.post_external(&p);
        d.post_external(&p);
        assert_eq!(
            d.queue
                .iter()
                .filter(|(_, r)| matches!(r, Request::CrossReply(_)))
                .count(),
            1
        );
        assert!(d.forwarding.answer.as_ref().unwrap().wait.is_some());
        d.dispatch(&ctx, &p, None);
        assert!(matches!(d.sheet, Sheet::None));
        assert_eq!(d.draft.text, "Неотправленное");
        assert_eq!(d.local.drafts[&103], "Оставить здесь");
        let m = d.histories[&103].last_remote().unwrap();
        assert_eq!(m.text, "Успеешь подойти к этому времени?");
        assert!(m.reply.is_none());
        let extra = m.meta.reply_extra.as_ref().unwrap();
        assert_eq!(extra.quote.as_ref().unwrap().text, "в 15:30");
        assert!(matches!(
            extra.origin,
            ReplyOrigin::Other {
                chat: 101,
                id: Some(537),
                ..
            }
        ));
    }
    #[test]
    fn explicit_retry_returns_the_same_nonce_until_the_payload_changes() {
        let (mut d, p, _) = setup();
        let attempt = |d: &mut Desk| {
            d.post_external(&p);
            let (ticket, Request::CrossReply(item)) = d.queue.pop_back().unwrap() else {
                panic!()
            };
            d.external_result(ticket, false);
            item.nonce
        };
        let first = attempt(&mut d);
        assert_eq!(first, attempt(&mut d));
        d.forwarding
            .answer
            .as_mut()
            .unwrap()
            .draft
            .message
            .push('?');
        assert_ne!(first, attempt(&mut d));
    }
    #[test]
    fn protected_edited_expiring_and_hidden_messages_are_rejected_before_submit() {
        let (mut d, mut p, _) = setup();
        d.chats.get_mut(&101).unwrap().protected = true;
        d.post_external(&p);
        d.chats.get_mut(&101).unwrap().protected = false;
        d.local.hidden.insert((101, 537));
        d.post_external(&p);
        d.local.hidden.clear();
        d.histories
            .get_mut(&101)
            .unwrap()
            .update(537, |m| m.expires = Some(i64::MAX));
        d.post_external(&p);
        d.histories.get_mut(&101).unwrap().update(537, |m| {
            m.expires = None;
            m.media.object_id = 12;
        });
        d.post_external(&p);
        d.histories
            .get_mut(&101)
            .unwrap()
            .update(537, |m| m.media.object_id = 0);
        p.streamer = true;
        d.post_external(&p);
        p.streamer = false;
        d.histories
            .get_mut(&101)
            .unwrap()
            .update(537, |m| m.text = "Теперь в другое время".into());
        d.post_external(&p);
        assert!(d.queue.is_empty());
    }
}
