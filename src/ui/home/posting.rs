use super::*;

#[derive(Clone, Copy, Default)]
pub(super) struct Pace {
    interval: u32,
    until: Option<Instant>,
}

impl Pace {
    fn delay(self) -> u32 {
        self.until.map_or(0, |at| {
            at.saturating_duration_since(Instant::now())
                .as_secs_f64()
                .ceil() as u32
        })
    }
    fn wait(&mut self, seconds: u32) {
        if seconds > 0 {
            let next = Instant::now() + Duration::from_secs(u64::from(seconds.min(86400)));
            self.until = Some(self.until.map_or(next, |old| old.max(next)));
        }
    }
}
pub(super) fn remaining(seconds: u32) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}
impl Desk {
    pub(super) fn slow_ready(&mut self, info: &Info) {
        if !self.chats.get(&info.chat).is_some_and(Chat::slowed) {
            self.pace.remove(&info.chat);
            return;
        }
        if info.interval <= 0 {
            if self.send_delay(info.chat) == 0 {
                self.pace.remove(&info.chat);
            }
            return;
        }
        let now = chrono::Utc::now().timestamp();
        let seconds = (i64::from(info.next_send) - now).clamp(0, 86400) as u32;
        let pace = self.pace.entry(info.chat).or_default();
        // An older profile response must not shorten an active send timeout.
        if pace.interval > 0 && pace.interval != info.interval as u32 {
            pace.until = None;
        }
        pace.interval = info.interval as u32;
        pace.wait(seconds);
    }
    pub(super) fn slow_error(&mut self, chat: ChatId, seconds: u32) {
        if let Some(c) = self.chats.get_mut(&chat)
            && c.kind == Kind::Group
            && !c.staff.admin
        {
            c.posting.slow = true;
            self.pace.entry(chat).or_default().wait(seconds);
            if self.active == Some(chat) {
                self.request(Request::Profile(chat));
            }
        }
    }
    pub(super) fn sent_now(&mut self, chat: ChatId) {
        if !self.chats.get(&chat).is_some_and(Chat::slowed) {
            return;
        }
        let p = self.pace.entry(chat).or_default();
        if p.interval == 0 {
            self.request(Request::Profile(chat));
        } else {
            p.wait(p.interval);
        }
    }
    pub(super) fn send_delay(&self, chat: ChatId) -> u32 {
        if !self.chats.get(&chat).is_some_and(Chat::slowed) {
            return 0;
        }
        self.pace.get(&chat).copied().unwrap_or_default().delay()
    }
    pub(super) fn posting_issue(
        &self,
        chat: ChatId,
        kind: Limit,
        immediate: bool,
    ) -> Option<String> {
        let c = self.chats.get(&chat)?;
        if c.denies(kind) {
            return Some(kind.message().into());
        }
        if !immediate || !c.slowed() {
            return None;
        }
        let delay = self.send_delay(chat);
        if delay > 0 {
            return Some(format!("Медленный режим · подождите {}", remaining(delay)));
        }
        if self
            .pending
            .values()
            .chain(self.queue.iter().map(|(_, r)| r))
            .any(|r| r.posting_to() == Some(chat))
        {
            return Some("Медленный режим · дождитесь отправки".into());
        }
        None
    }
    pub(super) fn check_posting(&mut self, chat: ChatId, kind: Limit, immediate: bool) -> bool {
        if let Some(text) = self.posting_issue(chat, kind, immediate) {
            self.notify(text);
            return false;
        }
        true
    }
    pub(super) fn demo_slow(&mut self) {
        self.select(-202);
        let c = self.chats.get_mut(&-202).unwrap();
        c.posting.slow = true;
        c.staff = Staff {
            modern: true,
            ..Default::default()
        };
        self.slow_ready(&Info {
            chat: -202,
            interval: 60,
            next_send: chrono::Utc::now().timestamp() as i32 + 48,
            ..Default::default()
        });
        self.draft.text = "Увидимся у входа в 15:30".into();
    }
}
