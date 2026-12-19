use super::*;

impl Alerts {
    pub(in crate::ui::home) fn topic_rule(&self, c: &Chat, topic: Option<MsgId>) -> NotifyRule {
        let fallback = self.rule(c);
        topic
            .filter(|_| c.forum)
            .and_then(|top| self.topics.get(&(c.id, top)))
            .map_or(fallback, |(_, r)| r.with_defaults(fallback))
    }
    pub(in crate::ui::home) fn observe_topic(
        &mut self,
        chat: ChatId,
        top: MsgId,
        rule: NotifyRule,
        ticket: Ticket,
    ) {
        if top <= 0 || chat == 0 {
            return;
        }
        let key = (chat, top);
        if self
            .topics
            .get(&key)
            .is_some_and(|(stamp, _)| *stamp > ticket)
        {
            return;
        }
        if self.topics.len() >= 4096 && !self.topics.contains_key(&key) {
            let newest = self.topics.values().map(|v| v.0).max().unwrap_or_default();
            self.topics
                .retain(|_, (at, _)| at.saturating_add(64) > newest);
            if self.topics.len() >= 4096 {
                self.topics.clear();
            }
        }
        self.topics.insert(key, (ticket, rule));
        if rule.muted(chrono::Utc::now().timestamp())
            && self
                .queued
                .as_ref()
                .is_some_and(|(_, b)| b.chat == chat && b.topic == Some(top))
        {
            self.queued = None;
        }
    }
    pub(in crate::ui::home) fn forget_topic(&mut self, chat: ChatId, top: MsgId) {
        self.topics.remove(&(chat, top));
        if self
            .queued
            .as_ref()
            .is_some_and(|(_, b)| b.chat == chat && b.topic == Some(top))
        {
            self.queued = None;
        }
    }
}

impl Desk {
    pub(super) fn mute_target(&self, chat: ChatId, top: MsgId) -> Option<&str> {
        if top <= 0
            || self.obscured
            || !self.chats.get(&chat).is_some_and(|c| c.forum)
            || self.forum.removed(chat, top)
            || !matches!(self.sheet,Sheet::TopicMute(c,t) if c==chat && t==top)
        {
            return None;
        }
        if let Some(v) = self
            .threads
            .current
            .as_ref()
            .filter(|v| v.chat == chat && v.top == top && v.post.is_none())
        {
            return Some(&v.title);
        }
        if self.forum.list_chat == Some(chat) && self.forum.pane_chat() == Some(chat) {
            return self
                .threads
                .topics
                .iter()
                .find(|v| v.id == top && !v.hidden)
                .map(|v| v.title.as_str());
        }
        None
    }

    pub(in crate::ui::home) fn set_topic_mute(&mut self, chat: ChatId, top: MsgId, until: i32) {
        if until < 0 || self.mute_target(chat, top).is_none() {
            return;
        }
        if self
            .pending
            .values()
            .chain(self.queue.iter().map(|(_, r)| r))
            .any(|r| matches!(r, Request::SetTopicMute{chat:c,top:t,..}if *c==chat && *t==top))
        {
            self.notify("Сохраняем настройки этой темы");
            return;
        }
        self.request(Request::SetTopicMute { chat, top, until });
    }
    pub(in crate::ui::home) fn topic_muted(
        &mut self,
        chat: ChatId,
        top: MsgId,
        until: i32,
        ticket: Ticket,
        result: Result<Reply, String>,
    ) {
        if let Err(why) = result {
            self.notify(why);
            return;
        }
        if self.forum.removed(chat, top) {
            return;
        }
        let mut rule = self
            .alerts
            .topics
            .get(&(chat, top))
            .map(|v| v.1)
            .unwrap_or_default();
        rule.until = Some(until);
        self.alerts.observe_topic(chat, top, rule, ticket);
        self.notify("Уведомления темы обновлены");
    }
    pub(in crate::ui::home) fn incoming_topic_rule(
        &mut self,
        chat: ChatId,
        top: MsgId,
        rule: NotifyRule,
    ) {
        if self.forum.removed(chat, top) {
            return;
        }
        // Retain the ordering of pushes against overlapping metadata and page reads.
        self.next_ticket += 1;
        self.alerts.observe_topic(chat, top, rule, self.next_ticket);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn topic_override_respects_message_privacy_and_ignores_late_metadata() {
        let mut alerts = Alerts::default();
        let prefs = Prefs {
            alert_text: true,
            alert_sound: true,
            ..Default::default()
        };
        let c = Chat {
            id: -201,
            forum: true,
            muted: true,
            kind: Kind::Group,
            notify: NotifyRule {
                until: Some(i32::MAX),
                show: Some(false),
                sound: Some(false),
            },
            ..Default::default()
        };
        let msg = Message {
            chat: -201,
            id: 1001,
            text: "Текст".into(),
            thread: Some(84),
            ..Default::default()
        };
        let mut rule = NotifyRule {
            until: Some(0),
            ..Default::default()
        };
        alerts.observe_topic(-201, 84, rule, 8);
        alerts.observe_topic(-201, 84, NotifyRule::default(), 7);
        assert!(!alerts.topic_rule(&c, Some(84)).muted(123));
        assert!(alerts.topic_rule(&c, Some(41)).muted(123));
        let b = alerts.banner(&c, &msg, &prefs);
        assert!(!b.sound);
        assert_eq!(b.summary, "Новое сообщение");
        alerts.queued = Some((Instant::now(), b));
        rule.until = Some(i32::MAX);
        alerts.observe_topic(-201, 41, rule, 9);
        assert!(alerts.queued.is_some());
        alerts.observe_topic(-201, 84, rule, 10);
        assert!(alerts.queued.is_none());
    }

    #[test]
    fn topic_mute_is_confirmed_once_and_an_error_keeps_the_previous_rule() {
        let mut d = Desk::demo(&Options::parse(["--demo".to_owned()].into_iter()));
        d.sample_topic_mute();
        d.set_topic_mute(-201, 41, 0);
        d.set_topic_mute(-201, 84, i32::MAX);
        d.set_topic_mute(-201, 84, i32::MAX);
        let mutations = d
            .queue
            .iter()
            .filter(|(_, r)| matches!(r, Request::SetTopicMute { .. }))
            .collect::<Vec<_>>();
        assert_eq!(mutations.len(), 1);
        let id = mutations[0].0;
        d.topic_muted(-201, 84, i32::MAX, id, Err("Ошибка".into()));
        assert!(!d.alerts.topics.contains_key(&(-201, 84)));
        d.incoming_topic_rule(
            -201,
            84,
            NotifyRule {
                until: Some(12345),
                ..Default::default()
            },
        );
        d.topic_muted(-201, 84, i32::MAX, id, Ok(Reply::Done));
        assert_eq!(d.alerts.topics[&(-201, 84)].1.until, Some(12345));
    }
}
