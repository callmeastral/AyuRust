use super::*;

fn plain(s: &str) -> te::TextWithEntities {
    tt::TextWithEntities {
        text: s.trim().to_owned(),
        entities: vec![],
    }
    .into()
}
fn option(s: &str) -> te::PollAnswer {
    tt::InputPollAnswer {
        text: plain(s),
        media: None,
    }
    .into()
}
fn input(data: &NewSurvey) -> Result<tt::InputMediaPoll> {
    data.validate().map_err(anyhow::Error::msg)?;
    let poll = tt::Poll {
        id: rand::random(),
        closed: false,
        public_voters: data.public,
        multiple_choice: data.multiple,
        quiz: data.quiz,
        open_answers: data.open_answers,
        revoting_disabled: data.quiz || data.once,
        shuffle_answers: data.shuffle,
        hide_results_until_close: data.hidden,
        creator: false,
        subscribers_only: false,
        question: plain(&data.question),
        answers: data.answers.iter().map(|v| option(v)).collect(),
        close_period: data.period,
        close_date: None,
        countries_iso2: None,
        hash: 0,
    };
    let solution =
        (data.quiz && !data.solution.trim().is_empty()).then(|| data.solution.trim().to_owned());
    Ok(tt::InputMediaPoll {
        poll: poll.into(),
        correct_answers: data
            .quiz
            .then(|| data.correct.iter().map(|v| *v as i32).collect()),
        attached_media: None,
        solution_entities: solution.as_ref().map(|_| Vec::new()),
        solution,
        solution_media: None,
    })
}
fn access(
    countries: Option<&[String]>,
    country: Option<&str>,
    subscribers: bool,
    joined: Option<i32>,
    posted: i32,
) -> VoteAccess {
    if let Some(allowed) = countries {
        let Some(iso) = country else {
            return VoteAccess::Unavailable;
        };
        if !allowed.iter().any(|v| v.eq_ignore_ascii_case(iso)) {
            return VoteAccess::Country;
        }
    }
    if subscribers
        && joined.is_none_or(|date| date <= 0 || i64::from(posted) - i64::from(date) < 86_400)
    {
        return VoteAccess::Subscribers;
    }
    VoteAccess::Allowed
}
fn raw_poll(msg: &TgMessage) -> Result<(&tt::Message, &tt::Poll)> {
    let te::Message::Message(m) = &msg.raw else {
        bail!("Опрос недоступен")
    };
    let Some(te::MessageMedia::Poll(data)) = &m.media else {
        bail!("Опрос не найден")
    };
    let te::Poll::Poll(poll) = &data.poll;
    Ok((m, poll))
}

impl Service {
    pub(super) async fn post_poll(
        &self,
        chat: ChatId,
        data: NewSurvey,
        silent: bool,
        reply: ReplyTarget,
    ) -> Result<Reply> {
        let media = input(&data)?;
        let policy = self.policy().await;
        ensure!(
            data.answers.len() <= policy.max_answers,
            "Слишком много вариантов ответа"
        );
        ensure!(
            data.period.is_none_or(|v| v <= policy.max_period),
            "Время голосования превышает лимит Telegram"
        );
        self.post_media(chat, media.into(), String::new(), silent, reply)
            .await
    }

    async fn membership_since(&self, id: ChatId) -> Option<i32> {
        let p = self.peer(id).await.ok()?;
        let peer = self.client.resolve_peer(p).await.ok()?;
        let channel = match &peer {
            Peer::Channel(c) => &c.raw,
            Peer::Group(g) => {
                if let te::Chat::Channel(ch) = &g.raw {
                    ch
                } else {
                    return None;
                }
            }
            _ => return None,
        };
        (!channel.left).then_some(channel.date)
    }

    async fn poll_state(&self, msg: &TgMessage) -> Result<Message> {
        let (raw, v) = raw_poll(msg)?;
        let mut m = convert::message(msg);
        let p = Arc::make_mut(m.media.survey.as_mut().context("Опрос недоступен")?);
        if v.open_answers || v.subscribers_only || v.countries_iso2.is_some() {
            let policy = self.policy().await;
            p.remove_period = Some(policy.remove_period);
            p.capacity = Some(policy.max_answers);
            let (source, posted) = if let Some(te::MessageFwdHeader::Header(f)) = &raw.fwd_from {
                (f.from_id.clone().map(|v| convert::id(v.into())), f.date)
            } else {
                (Some(m.chat), raw.date)
            };
            let joined = match (v.subscribers_only, source) {
                (true, Some(id)) => self.membership_since(id).await,
                _ => None,
            };
            p.access = access(
                v.countries_iso2.as_deref(),
                policy.country.as_deref(),
                v.subscribers_only,
                joined,
                posted,
            );
        }
        Ok(m)
    }
    pub(super) async fn read_poll(&self, chat: ChatId, id: MsgId) -> Result<Reply> {
        let raw = self.one(chat, id).await?;
        Ok(Reply::Messages(vec![self.poll_state(&raw).await?]))
    }
    async fn after_poll_action(&self, chat: ChatId, id: MsgId) -> Result<Reply> {
        // Once Telegram has acknowledged a write, a failed refresh must
        // never invite a second vote or repeat an edit.
        Ok(self
            .read_poll(chat, id)
            .await
            .unwrap_or_else(|_| Reply::Messages(vec![])))
    }
    pub(super) async fn vote(
        &self,
        chat: ChatId,
        id: MsgId,
        options: Vec<Vec<u8>>,
    ) -> Result<Reply> {
        let raw = self.one(chat, id).await?;
        let m = self.poll_state(&raw).await?;
        let poll = m.media.survey.as_deref().context("Опрос недоступен")?;
        poll.validate_vote(&options, chrono::Utc::now().timestamp())
            .map_err(anyhow::Error::msg)?;
        self.client
            .invoke(&tf::messages::SendVote {
                peer: self.peer(chat).await?.into(),
                msg_id: id,
                options,
            })
            .await?;
        self.after_poll_action(chat, id).await
    }

    pub(super) async fn edit_poll(
        &self,
        chat: ChatId,
        id: MsgId,
        poll: i64,
        change: PollEdit,
    ) -> Result<Reply> {
        let raw = self.one(chat, id).await?;
        let m = self.poll_state(&raw).await?;
        let state = m.media.survey.as_deref().context("Опрос недоступен")?;
        ensure!(state.id == poll && m.forward.is_empty(), "Опрос изменился");
        state
            .validate_edit(
                &change,
                convert::id(self.me.id),
                chrono::Utc::now().timestamp(),
            )
            .map_err(anyhow::Error::msg)?;
        let peer = self.peer(chat).await?.into();
        match change {
            PollEdit::Stop => {
                let mut src = raw_poll(&raw)?.1.clone();
                src.closed = true;
                let input = tt::InputMediaPoll {
                    poll: src.into(),
                    correct_answers: None,
                    attached_media: None,
                    solution: None,
                    solution_entities: None,
                    solution_media: None,
                };
                self.client
                    .invoke(&tf::messages::EditMessage {
                        peer,
                        id,
                        no_webpage: false,
                        invert_media: false,
                        message: None,
                        media: Some(input.into()),
                        reply_markup: None,
                        entities: None,
                        schedule_date: None,
                        schedule_repeat_period: None,
                        quick_reply_shortcut_id: None,
                        rich_message: None,
                    })
                    .await?;
            }
            PollEdit::Add(s) => {
                self.client
                    .invoke(&tf::messages::AddPollAnswer {
                        peer,
                        msg_id: id,
                        answer: option(&s),
                    })
                    .await?;
            }
            PollEdit::Remove(option) => {
                self.client
                    .invoke(&tf::messages::DeletePollAnswer {
                        peer,
                        msg_id: id,
                        option,
                    })
                    .await?;
            }
        }
        self.after_poll_action(chat, id).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quiz_serializes_correct_indices_and_disables_revoting() {
        let mut form = NewSurvey {
            question: "Выбери".into(),
            answers: ["X", "Y", "Z"].map(str::to_string).to_vec(),
            quiz: true,
            correct: vec![0, 2],
            multiple: true,
            period: Some(60),
            solution: " Пояснение ".into(),
            shuffle: true,
            ..Default::default()
        };
        let media = input(&form).unwrap();
        let te::Poll::Poll(p) = media.poll;
        assert!(p.quiz && p.multiple_choice && p.shuffle_answers && p.revoting_disabled);
        assert!(p.close_date.is_none());
        assert_eq!(p.close_period, Some(60));
        assert_eq!(media.correct_answers, Some(vec![0, 2]));
        assert_eq!(media.solution.as_deref(), Some("Пояснение"));
        assert_eq!(media.solution_entities.as_ref().map(Vec::len), Some(0));
        form.remove_answer(0);
        assert_eq!(form.correct, vec![1]);
        form.quiz = false;
        let plain = input(&form).unwrap();
        assert!(
            plain.correct_answers.is_none()
                && plain.solution_entities.is_none()
                && plain.solution.is_none()
        );
    }
    #[test]
    fn restricted_vote_checks_app_country_and_original_membership() {
        let allowed = vec!["KZ".into(), "DE".into()];
        assert_eq!(
            access(Some(&allowed), Some("de"), true, Some(100), 86500),
            VoteAccess::Allowed
        );
        assert_eq!(
            access(None, None, true, Some(101), 86500),
            VoteAccess::Subscribers
        );
        assert_eq!(
            access(None, None, true, None, 100000),
            VoteAccess::Subscribers
        );
        assert_eq!(
            access(Some(&allowed), None, false, None, 0),
            VoteAccess::Unavailable
        );
        assert_eq!(
            access(Some(&allowed), Some("US"), false, None, 0),
            VoteAccess::Country
        );
        assert_eq!(access(None, None, false, None, 0), VoteAccess::Allowed);
    }
}
