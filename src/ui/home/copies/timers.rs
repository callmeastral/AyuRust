//! Remember confirmed per-chat timers across navigation. An outstanding
//! profile read must not clear a newer timer delivered by a push update.
use super::*;

impl Desk {
    pub(in crate::ui::home) fn timer_running(&self, chat: ChatId) -> bool {
        self.history_timers
            .get(&chat)
            .is_some_and(|&(_, value)| value > 0)
            || self
                .info
                .as_ref()
                .is_some_and(|v| v.chat == chat && v.ttl > 0)
    }

    pub(in crate::ui::home) fn history_timer(
        &mut self,
        chat: ChatId,
        seconds: i32,
        request: Option<Ticket>,
    ) -> i32 {
        if let Some(ticket) = request
            && let Some(&(through, value)) = self.history_timers.get(&chat)
            && ticket <= through
        {
            return value;
        }
        let seconds = seconds.max(0);
        self.history_timers
            .insert(chat, (request.unwrap_or(self.next_ticket), seconds));
        if let Some(info) = self.info.as_mut().filter(|i| i.chat == chat) {
            info.ttl = seconds;
        }
        if seconds > 0 {
            self.recent_text.forget(Removal::Chat(chat));
            if self.local.revisions.forget(Some(chat), &[]) {
                self.changed();
            }
        }
        seconds
    }
}
