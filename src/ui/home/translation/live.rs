//! Local auto-translation for one conversation, with a bounded working set.
//! The Telegram peer setting only controls prompts on other sessions.
//! Enabling actual translation is a separate, per-profile local decision.
use super::*;
use detect::{Found, Job, Key as Source, Tag};
mod controls;
mod pump;
#[cfg(test)]
mod tests;

const SAMPLE_SIZE: usize = 40;
const MAX_BATCH: usize = 16;
const CLASSIFIED: usize = 256;
const QUIET: Duration = Duration::from_millis(180);
const GAP: Duration = Duration::from_millis(550);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Scope {
    chat: ChatId,
    topic: Option<MsgId>,
    target: Option<Tag>,
}
#[derive(Default)]
pub(in crate::ui::home) struct Automatic {
    flow: Option<Flow>,
    settings: controls::Settings,
    suppress: Option<ChatId>,
}
struct Batch {
    ticket: Ticket,
    items: Vec<Source>,
}
#[derive(Clone, Copy, PartialEq)]
struct Window {
    revision: u64,
    visibility: u64,
    first: MsgId,
    last: MsgId,
}
#[derive(Default)]
struct Queue {
    checked: Option<Window>,
    ready: Option<Instant>,
    wait: Option<Instant>,
    worker: Option<Job>,
    classified: VecDeque<Found>,
    noop: VecDeque<Source>,
    pending: Option<Batch>,
    error: String,
}
struct Flow {
    scope: Scope,
    job: Queue,
    offer: Option<Tag>,
    inspected: bool,
}
impl Flow {
    fn new(scope: Scope) -> Self {
        Self {
            scope,
            job: Queue::default(),
            offer: None,
            inspected: false,
        }
    }
}

fn supports(c: &Chat) -> bool {
    !c.left && !c.protected && matches!(c.kind, Kind::User | Kind::Channel | Kind::Group)
}
fn supported_message(m: &Message) -> bool {
    !m.outgoing && inline_allowed(m) && m.text.chars().any(char::is_alphabetic)
}

impl Desk {
    fn translation_premium(&self) -> bool {
        self.offline() || self.chats.get(&self.me).is_some_and(|c| c.premium)
    }
    fn automatic_available(&self, c: &Chat) -> bool {
        supports(c) && (self.translation_premium() || c.autotranslation)
    }
    fn chat_target(&self, id: ChatId) -> Option<Tag> {
        self.local.translate_chats.get(&id).and_then(|s| {
            let item = find(s);
            (item.0 == s).then_some(item.0)
        })
    }
    fn conversation_scope(&self, c: &Chat, prefs: &Prefs) -> Option<Scope> {
        if self.obscured
            || self.checking_out
            || self.active != Some(c.id)
            || prefs.streamer
            || !self.automatic_available(c)
        {
            return None;
        }
        let target = self.chat_target(c.id);
        if target.is_none()
            && (self.tools.automatic.suppress == Some(c.id)
                || self
                    .info
                    .as_ref()
                    .is_some_and(|v| v.chat == c.id && v.translations_disabled))
        {
            return None;
        }
        Some(Scope {
            chat: c.id,
            topic: self.threads.current.as_ref().map(|v| v.top),
            target,
        })
    }
    pub(in crate::ui::home) fn stop_automatic(&mut self) {
        if let Some(flow) = self.tools.automatic.flow.take()
            && let Some(batch) = flow.job.pending
        {
            self.cancel_read(batch.ticket)
        }
        self.viewport.clear_automatic();
    }
    pub(in crate::ui::home) fn translation_watch(&mut self, prefs: &Prefs) {
        if self.tools.automatic.suppress != self.active {
            self.tools.automatic.suppress = None
        }
        if let Some(flow) = self.tools.automatic.flow.as_ref()
            && self
                .chats
                .get(&flow.scope.chat)
                .and_then(|c| self.conversation_scope(c, prefs))
                != Some(flow.scope)
        {
            self.stop_automatic()
        }
        if let Sheet::TranslateChat(id) = self.sheet {
            if self.obscured
                || self.checking_out
                || prefs.streamer
                || self.active != Some(id)
                || !self.chats.get(&id).is_some_and(supports)
            {
                self.sheet = Sheet::None;
            }
        } else if self.tools.automatic.settings.chat.is_some() {
            self.tools.automatic.settings = controls::Settings::default()
        }
    }
    fn change_translation(&mut self, chat: ChatId, target: Option<Tag>, prefs: &Prefs) {
        if prefs.streamer || self.obscured || self.checking_out || self.active != Some(chat) {
            return;
        }
        if let Some(lang) = target {
            if find(lang).0 != lang
                || !self
                    .chats
                    .get(&chat)
                    .is_some_and(|c| self.automatic_available(c))
            {
                return;
            }
            self.local.translate_chats.insert(chat, lang.into());
            self.local.translation_language = lang.to_owned();
            self.tools.automatic.suppress = None;
        } else {
            self.local.translate_chats.remove(&chat);
            self.tools.automatic.suppress = Some(chat);
        }
        self.stop_automatic();
        self.changed();
    }
    fn info_for_translation(&mut self, id: ChatId) {
        if self.info.as_ref().is_some_and(|v| v.chat == id)
            || self
                .pending
                .values()
                .chain(self.queue.iter().map(|(_, r)| r))
                .any(|r| matches!(r,Request::Profile(chat) if *chat==id))
        {
            return;
        }
        self.request(Request::Profile(id));
    }
    fn hint_in_progress(&self, id: ChatId) -> bool {
        self.pending
            .values()
            .chain(self.queue.iter().map(|(_, r)| r))
            .any(|r| matches!(r,Request::TranslationHints{chat,..} if *chat==id))
    }
    fn change_translation_hint(&mut self, id: ChatId, disabled: bool) {
        if self.active == Some(id)
            && self.translation_premium()
            && !self.hint_in_progress(id)
            && self
                .info
                .as_ref()
                .is_some_and(|v| v.chat == id && v.translations_disabled != disabled)
        {
            self.request(Request::TranslationHints { chat: id, disabled });
        }
    }
    pub(in crate::ui::home) fn translation_hint_result(
        &mut self,
        id: ChatId,
        disabled: bool,
        reply: Result<Reply, String>,
    ) {
        if !matches!(reply, Ok(Reply::Done)) {
            if self.active == Some(id) && !self.obscured {
                self.notify(
                    reply
                        .err()
                        .unwrap_or_else(|| "Не удалось изменить подсказки".into()),
                )
            }
            return;
        }
        if self.active != Some(id) {
            return;
        }
        if let Some(info) = self.info.as_mut().filter(|v| v.chat == id) {
            info.translations_disabled = disabled
        }
        self.tools.automatic.suppress = disabled.then_some(id);
        if self.chat_target(id).is_none() {
            self.stop_automatic()
        }
        if !self.obscured {
            self.notify(if disabled {
                "Подсказка скрыта для этого чата"
            } else {
                "Подсказки перевода разрешены"
            })
        }
    }
}

impl Desk {
    pub(in crate::ui::home) fn benchmark_translation(&mut self, prefs: &Prefs) {
        if !self.offline() {
            return;
        }
        let Some(chat) = self.active else { return };
        self.change_translation(chat, Some("ru"), prefs);
        let h = self.histories.get_mut(&chat).unwrap();
        let ids = h
            .iter()
            .rev()
            .take(900)
            .filter(|m| supported_message(m))
            .map(|m| m.id)
            .collect::<Vec<_>>();
        for (n, id) in ids.into_iter().enumerate() {
            let (target, source) = sample::benchmark_pair(id);
            h.update(id, |m| {
                m.text = source.to_owned();
                m.entities = Box::default();
            });
            if (100..292).contains(&n) {
                self.viewport.store_translation(
                    h.get(id).unwrap(),
                    "ru",
                    Translation {
                        text: target.into(),
                        ..Default::default()
                    },
                    true,
                );
            }
        }
    }
}
