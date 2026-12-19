//! Local ids stay in the view. Opening a different forum topic verifies
//! its root, then loads its normal history, never a deleted message.
use super::*;

const WAIT: Duration = Duration::from_secs(15);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Destination {
    Here(Option<MsgId>),
    Chat,
    Topic(MsgId),
    Nearby(crate::telegram::Origin),
    Tail,
}

pub(super) struct Lookup {
    ticket: Ticket,
    chat: ChatId,
    top: MsgId,
    id: MsgId,
    started: Instant,
}

/// Keep the selected card while the ordinary first page is loading.
/// There is no request for a timestamp until the second explicit click.
pub(super) struct Opening {
    chat: ChatId,
    top: Option<MsgId>,
    id: MsgId,
    started: Instant,
}
impl Opening {
    fn start(d: &mut Desk, chat: ChatId, top: Option<MsgId>, id: MsgId) -> Self {
        d.sheet = Sheet::Copies(Some(chat), Some(id));
        d.viewport.start_unread = false;
        Self {
            chat,
            top,
            id,
            started: Instant::now(),
        }
    }
}

impl Browser {
    pub(in crate::ui::home) fn wants_topic(&self, ticket: Ticket) -> bool {
        self.lookup.as_ref().is_some_and(|r| r.ticket == ticket)
    }

    pub(super) fn navigate(
        &mut self,
        d: &mut Desk,
        ui: &Ui,
        r: Rect,
        t: Theme,
        v: &CopyText,
        prefs: &Prefs,
    ) -> bool {
        if self.opening.is_some() {
            button(ui, ("opening-copy", v.chat, v.id), r, "Ждём…", false, t)
                .on_hover_text("Открываем переписку");
            return false;
        }
        let Some(dest) = d.copy_destination(v, prefs) else {
            return false;
        };
        let (name, hint) = if self.nearby.is_some() {
            ("Ждём…", "Загружаю сообщения за это время")
        } else if self.lookup.is_some() {
            ("Ждём…", "Проверяем доступ к теме")
        } else {
            match dest {
                Destination::Here(_) | Destination::Tail => {
                    ("В чате", "Показать это сообщение в переписке")
                }
                Destination::Nearby(_) => (
                    "По дате",
                    "Запросить соседние сообщения в Telegram по времени отправки и показать копию в чате",
                ),
                Destination::Chat => (
                    "В чат",
                    "Открыть переписку и выделить копию, если этот участок загружен",
                ),
                Destination::Topic(_) => (
                    "В тему",
                    "Открыть тему и выделить копию, если она есть на загруженной странице",
                ),
            }
        };
        #[cfg(test)]
        ui.ctx()
            .data_mut(|s| s.insert_temp(Id::unique("copy-go"), (r, name)));
        if !button(
            ui,
            ("show-copy-in-chat", v.chat, v.id, name),
            r,
            name,
            false,
            t,
        )
        .on_hover_text(hint)
        .clicked()
            || self.lookup.is_some()
            || self.nearby.is_some()
        {
            return false;
        }
        let (chat, id) = (v.chat, v.id);
        match dest {
            Destination::Nearby(origin) => {
                self.fetch_nearby(d, ui.ctx(), v, origin);
                return false;
            }
            Destination::Tail => {
                d.remember_position();
                d.cancel_location();
                if let Some(h) = d.histories.get_mut(&chat) {
                    h.lookback = None;
                }
                d.reveal_nearby(chat, None, id);
            }
            Destination::Here(topic) => {
                d.remember_position();
                d.viewport.request_copy(chat, topic, id);
            }
            Destination::Chat => {
                d.open_dialog(chat);
                self.opening = Some(Opening::start(d, chat, None, id));
                ui.ctx().request_repaint();
                return false;
            }
            Destination::Topic(top) => {
                self.lookup = Some(Lookup {
                    ticket: d.request(Request::TopicInfo(chat, top)),
                    chat,
                    top,
                    id,
                    started: Instant::now(),
                });
                ui.ctx().request_repaint_after(WAIT);
                return false;
            }
        }
        ui.ctx().request_repaint();
        true
    }
}

impl Desk {
    pub(super) fn copy_destination(&self, v: &CopyText, prefs: &Prefs) -> Option<Destination> {
        if !self.local.copies.enabled
            || self.obscured
            || self.checking_out
            || self.accounts.parked
            || prefs.streamer
            || v.id <= 0
        {
            return None;
        }
        let c = self.copy_chat(v, prefs)?;
        let topic = self
            .threads
            .current
            .as_ref()
            .filter(|t| t.chat == v.chat)
            .map(|t| t.top);
        if self.active == Some(v.chat)
            && self.viewport.contains_copy(v.chat, topic, v.id)
            && self.ranking.return_chat.is_none()
            && !self.details_visible
        {
            return Some(Destination::Here(topic));
        }
        if c.forum {
            let top = v.topic?;
            if c.kind != Kind::Group
                || top <= 0
                || top >= v.id
                || self.forum.removed(v.chat, top)
                || top > 1
                    && self
                        .histories
                        .get(&v.chat)
                        .is_some_and(|h| h.deleted.contains(&top))
                || self.forum.list_chat == Some(v.chat)
                    && self.threads.topics.iter().any(|t| t.id == top && t.hidden)
            {
                return None;
            }
            if self.active == Some(v.chat) && topic == Some(top) {
                return self.nearby_destination(v, Some(top));
            }
            Some(Destination::Topic(top))
        } else if self.active != Some(v.chat) || topic.is_some() {
            Some(Destination::Chat)
        } else {
            self.nearby_destination(v, None)
        }
    }

    /// Runs after the timeline projection and before the card is painted.
    pub(in crate::ui::home) fn check_copy_opening(&mut self, ctx: &Context, prefs: &Prefs) {
        let Some(r) = self.copy_browser.opening.take() else {
            return;
        };
        if self.active != Some(r.chat)
            || !matches!(self.sheet,Sheet::Copies(Some(chat),Some(id)) if (chat,id)==(r.chat,r.id))
            || self.threads.current.as_ref().map(|v| (v.chat, v.top))
                != r.top.map(|top| (r.chat, top))
            || self.obscured
            || self.checking_out
            || self.accounts.parked
            || prefs.streamer
            || !self.local.copies.enabled
        {
            return;
        }
        let Some(v) = self
            .local
            .copies
            .iter()
            .find(|v| (v.chat, v.id) == (r.chat, r.id))
            .filter(|v| self.copy_chat(v, prefs).is_some())
        else {
            return;
        };
        if r.started.elapsed() >= WAIT {
            self.notify("История не загрузилась. Копия осталась здесь");
            return;
        }
        let dest = self.copy_destination(v, prefs);
        if dest == Some(Destination::Here(r.top)) {
            self.sheet = Sheet::None;
            self.viewport.request_copy(r.chat, r.top, r.id);
            ctx.request_repaint();
        } else if self
            .histories
            .get(&r.chat)
            .is_some_and(|h| h.visible().loading && !h.visible().initial)
        {
            ctx.request_repaint_after(WAIT.saturating_sub(r.started.elapsed()));
            self.copy_browser.opening = Some(r);
        } else if matches!(dest, Some(Destination::Nearby(_))) {
            self.notify("Для старой копии нажмите «По дате»");
        }
    }

    fn lookup_current(&self, r: &Lookup, prefs: &Prefs) -> bool {
        matches!(self.sheet, Sheet::Copies(Some(chat),Some(id)) if (chat,id)==(r.chat,r.id))
            && self
                .local
                .copies
                .iter()
                .find(|v| (v.chat, v.id) == (r.chat, r.id))
                .and_then(|v| self.copy_destination(v, prefs))
                == Some(Destination::Topic(r.top))
    }
    pub(in crate::ui::home) fn check_copy_lookup(&mut self, prefs: &Prefs) {
        self.check_nearby(prefs);
        let Some(r) = self.copy_browser.lookup.as_ref() else {
            return;
        };
        let current = self.lookup_current(r, prefs);
        if !current || r.started.elapsed() >= WAIT {
            let ticket = r.ticket;
            self.copy_browser.lookup = None;
            self.cancel_read(ticket);
            if current {
                self.notify("Тема не ответила. Попробуйте ещё раз");
            }
        }
    }

    pub(in crate::ui::home) fn copy_topic_ready(
        &mut self,
        chat: ChatId,
        top: MsgId,
        ticket: Ticket,
        result: Result<Reply, String>,
        prefs: &Prefs,
    ) {
        if !self.copy_browser.wants_topic(ticket) {
            return;
        }
        let Some(r) = self.copy_browser.lookup.take() else {
            return;
        };
        if (r.chat, r.top) != (chat, top) || !self.lookup_current(&r, prefs) {
            return;
        }
        let topic = match result {
            Ok(Reply::TopicInfo(Some(t)))
                if t.id == top && !t.hidden && r.started.elapsed() < WAIT =>
            {
                t
            }
            _ => {
                self.notify("Не удалось открыть тему. Локальная копия доступна здесь");
                return;
            }
        };
        if self.forum.pane_chat() != Some(chat) {
            self.open_dialog(chat);
        }
        // Using the verified root requests the normal tail without an extra
        // jump to a saved reading position or the first unread message.
        self.linked_topic(chat, topic, top);
        self.copy_browser.opening = Some(Opening::start(self, chat, Some(top), r.id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telegram::Topic;

    fn waiting() -> (Desk, Prefs, Ticket) {
        let mut prefs = Prefs::default();
        let options = Options {
            demo: true,
            isolated: true,
            scene: "deleted-topic".into(),
            ..Default::default()
        };
        let mut d = Desk::demo(&options);
        d.initial_scene(&options, &mut prefs);
        d.queue.clear();
        d.sheet = Sheet::Copies(Some(-201), Some(819));
        let ticket = d.request(Request::TopicInfo(-201, 41));
        d.copy_browser.lookup = Some(Lookup {
            ticket,
            chat: -201,
            top: 41,
            id: 819,
            started: Instant::now(),
        });
        assert!(d.lookup_current(d.copy_browser.lookup.as_ref().unwrap(), &prefs));
        (d, prefs, ticket)
    }

    fn response() -> Result<Reply, String> {
        Ok(Reply::TopicInfo(Some(Topic {
            id: 41,
            title: "Планы".into(),
            ..Default::default()
        })))
    }

    #[test]
    fn copy_destination_drops_a_late_answer_when_the_user_changes_the_sheet_or_privacy() {
        for reason in 0..9 {
            let (mut d, mut p, ticket) = waiting();
            match reason {
                0 => d.sheet = Sheet::None,
                1 => d.sheet = Sheet::Copies(Some(-201), Some(815)),
                2 => d.obscured = true,
                3 => p.streamer = true,
                4 => d.chats.get_mut(&-201).unwrap().protected = true,
                5 => d.local.copies.enabled = false,
                6 => {
                    d.local.copies.erase(Some(-201), Some(819));
                }
                7 => d.accounts.parked = true,
                _ => d.copy_browser.lookup.as_mut().unwrap().started -= WAIT,
            }
            d.check_copy_lookup(&p);
            assert!(!d.copy_browser.wants_topic(ticket));
            assert!(d.queue.is_empty(), "{reason}");
            d.copy_topic_ready(-201, 41, ticket, response(), &p);
            assert_eq!(d.threads.current.as_ref().unwrap().top, 84);
        }
    }

    #[test]
    fn copy_destination_verifies_ticket_topic_and_access_before_any_navigation() {
        for reason in 0..6 {
            let (mut d, p, ticket) = waiting();
            d.copy_topic_ready(-201, 41, ticket + 1, response(), &p);
            assert!(d.copy_browser.wants_topic(ticket));
            let result = match reason {
                0 => Err("offline".into()),
                1 => Ok(Reply::TopicInfo(None)),
                2 => Ok(Reply::TopicInfo(Some(Topic {
                    id: 1,
                    ..Default::default()
                }))),
                3 => Ok(Reply::TopicInfo(Some(Topic {
                    id: 41,
                    hidden: true,
                    ..Default::default()
                }))),
                4 => {
                    d.chats.get_mut(&-201).unwrap().left = true;
                    response()
                }
                _ => {
                    d.local.hidden.insert((-201, 819));
                    response()
                }
            };
            d.copy_topic_ready(-201, 41, ticket, result, &p);
            assert!(!d.copy_browser.wants_topic(ticket));
            assert_eq!(d.threads.current.as_ref().unwrap().top, 84);
            assert!(matches!(d.sheet, Sheet::Copies(Some(-201), Some(819))));
            assert_eq!(d.queue.len(), 1);
        }
    }

    #[test]
    fn copy_destination_uses_only_the_topic_root_in_requests() {
        let (mut d, p, ticket) = waiting();
        let (_, q) = d.queue.pop_front().unwrap();
        assert!(matches!(q, Request::TopicInfo(-201, 41)));
        d.copy_topic_ready(-201, 41, ticket, response(), &p);
        assert_eq!(d.threads.current.as_ref().unwrap().top, 41);
        assert!(d.queue.iter().any(|(_, r)| matches!(
            r,
            Request::ThreadPage {
                chat: -201,
                top: 41,
                before: 0
            }
        )));
        assert!(!d.queue.iter().any(|(_, r)| matches!(
            r,
            Request::Around { .. } | Request::Locate(..) | Request::ThreadWindow { .. }
        )));
        assert!(d.viewport.jump.is_none());
    }
}
