use super::*;
use crate::ui::launch::request_after;
mod demo;
mod paint;
mod panel;
mod papers;
use paint::{Skin, Surface};

struct Cached {
    at: Instant,
    page: Box<ThemePage>,
}
#[derive(Default)]
pub(super) struct Shared {
    cache: HashMap<ChatId, Cached>,
    papers: papers::Library,
    skin: Option<Skin>,
    last: Option<(ChatId, Instant)>,
    pending: Option<(Ticket, ChatId, bool)>,
    writing: Option<(Ticket, ChatId)>,
    picker: Option<Picker>,
}
struct Picker {
    chat: ChatId,
    selected: SharedKey,
    dark: bool,
    confirming: bool,
    error: Option<String>,
    stale: bool,
    preview: Option<Skin>,
    scroll: Scroll,
}
impl Picker {
    fn new(chat: ChatId, dark: bool) -> Self {
        Self {
            chat,
            selected: SharedKey::Plain,
            dark,
            confirming: false,
            error: None,
            stale: false,
            preview: None,
            scroll: Scroll::default(),
        }
    }
}
impl Shared {
    fn put(&mut self, page: Box<ThemePage>) {
        let chat = page.chat;
        if self.skin.as_ref().is_some_and(|s| s.chat == chat) {
            self.skin = None;
        }
        if self.cache.len() >= 192
            && !self.cache.contains_key(&chat)
            && let Some(old) = self
                .cache
                .iter()
                .min_by_key(|(_, entry)| entry.at)
                .map(|(&id, _)| id)
        {
            self.cache.remove(&old);
        }
        self.cache.insert(
            chat,
            Cached {
                at: Instant::now(),
                page,
            },
        );
    }
}
impl Desk {
    pub(in crate::ui::home) fn shared_available(&self, chat: ChatId, prefs: &Prefs) -> bool {
        !self.obscured
            && !prefs.streamer
            && chat != self.me
            && self.chats.get(&chat).is_some_and(|c| {
                !c.left && matches!(c.kind, Kind::User | Kind::Group | Kind::Channel)
            })
    }
    fn theme_load(&mut self, chat: ChatId, browse: bool) {
        if let Some((ticket, _, _)) = self.studio.shared.pending.take() {
            self.cancel_read(ticket);
        }
        let ticket = self.request(Request::ChatThemes { chat, browse });
        self.studio.shared.pending = Some((ticket, chat, browse));
    }
    pub(in crate::ui::home) fn open_shared(&mut self, chat: ChatId, prefs: &Prefs) {
        if !self.shared_available(chat, prefs) || self.active != Some(chat) {
            return;
        }
        if self.studio.shared.writing.is_some() || self.studio.shared.papers.writing.is_some() {
            self.notify("Подождите, тема сохраняется");
            return;
        }
        self.sheet = Sheet::SharedTheme(chat);
        self.studio.shared.picker = Some(Picker::new(chat, prefs.dark));
        self.theme_load(chat, true);
    }
    pub(in crate::ui::home) fn theme_notice(&mut self, chat: ChatId) {
        let state = &mut self.studio.shared;
        if state.writing.is_some_and(|(_, c)| c == chat)
            || state.papers.writing.is_some_and(|(_, c)| c == chat)
        {
            return;
        }
        if let Some(v) = state.picker.as_mut().filter(|v| v.chat == chat) {
            v.stale = true;
            v.confirming = false;
            v.error = Some("Участник чата изменил тему".into());
        }
        state.papers.notice(chat);
        state.cache.remove(&chat);
        if state.skin.as_ref().is_some_and(|s| s.chat == chat) {
            state.skin = None;
        }
        if state.last.is_some_and(|(c, _)| c == chat) {
            state.last = None;
        }
        if let Some((t, _, _)) = state.pending.filter(|(_, c, _)| *c == chat) {
            state.pending = None;
            self.cancel_read(t);
        }
    }
    pub(in crate::ui::home) fn theme_tick(&mut self, ctx: &Context, prefs: &Prefs) {
        let active = self.active.filter(|&id| self.shared_available(id, prefs));
        let browse = matches!(self.sheet,Sheet::SharedTheme(c) if active==Some(c));
        if !browse {
            self.studio.shared.picker = None;
        }
        let auto = !self.offline()
            && self.connected
            && prefs.shared_themes
            && active.is_some_and(|id| !self.local.styles.contains_key(&id));
        if let Some((t, chat, manual)) = self.studio.shared.pending
            && (active != Some(chat) || manual != browse || !manual && !auto)
        {
            self.studio.shared.pending = None;
            self.cancel_read(t);
        }
        if matches!(self.sheet, Sheet::Papers(_)) || self.studio.shared.papers.writing.is_some() {
            return;
        }
        let Some(chat) = active.filter(|_| auto && !browse) else {
            return;
        };
        let state = &mut self.studio.shared;
        if state.writing.is_some() || state.pending.is_some() {
            return;
        }
        if state.last.is_none_or(|(c, _)| c != chat) {
            state.last = Some((chat, Instant::now()));
        }
        if state
            .cache
            .get(&chat)
            .is_some_and(|v| v.at.elapsed() < Duration::from_secs(900))
        {
            return;
        }
        let wait = Duration::from_millis(680).saturating_sub(state.last.unwrap().1.elapsed());
        if !wait.is_zero() {
            request_after(ctx, wait);
            return;
        }
        self.theme_load(chat, false);
    }
}

impl Desk {
    pub(in crate::ui::home) fn themes_ready(
        &mut self,
        chat: ChatId,
        browse: bool,
        ticket: Ticket,
        result: Result<Reply, String>,
        prefs: &Prefs,
    ) {
        let state = &mut self.studio.shared;
        if state.pending != Some((ticket, chat, browse)) {
            return;
        }
        state.pending = None;
        if self.obscured
            || prefs.streamer
            || self.active != Some(chat)
            || browse && !matches!(self.sheet,Sheet::SharedTheme(c)if c==chat)
        {
            return;
        }
        match result {
            Ok(Reply::ThemePage(page)) if page.chat == chat => {
                if browse && let Some(edit) = &mut state.picker {
                    edit.selected = page.current.clone();
                    edit.preview = None;
                    edit.error = None;
                    edit.stale = false;
                    edit.confirming = false;
                }
                state.put(page);
            }
            other => {
                if browse {
                    if let Some(edit) = &mut state.picker {
                        edit.error = Some(
                            other
                                .err()
                                .unwrap_or_else(|| "Не удалось получить темы".into()),
                        );
                        edit.stale = true;
                    }
                } else if let Some(cached) = state.cache.get_mut(&chat) {
                    cached.at = Instant::now();
                } else {
                    state.put(Box::new(ThemePage {
                        chat,
                        ..Default::default()
                    }));
                }
            }
        }
    }
    fn save_shared(&mut self, change: ThemeChange, prefs: &Prefs) {
        let chat = change.chat;
        if !self.shared_available(chat, prefs)
            || self.active != Some(chat)
            || !matches!(self.sheet,Sheet::SharedTheme(c) if c==chat)
        {
            return;
        }
        let state = &self.studio.shared;
        if state.writing.is_some()
            || state.pending.is_some()
            || !state.picker.as_ref().is_some_and(|v| {
                v.chat == chat && v.confirming && !v.stale && v.selected == change.next
            })
            || !state
                .cache
                .get(&chat)
                .is_some_and(|v| change.valid(&v.page))
        {
            return;
        }
        let t = self.request(Request::ApplyTheme(Box::new(change)));
        self.studio.shared.writing = Some((t, chat));
    }
    pub(in crate::ui::home) fn theme_saved(
        &mut self,
        change: ThemeChange,
        ticket: Ticket,
        result: Result<Reply, String>,
        prefs: &Prefs,
    ) {
        let chat = change.chat;
        let state = &mut self.studio.shared;
        if state.writing != Some((ticket, chat)) {
            return;
        }
        state.writing = None;
        let open =
            matches!(self.sheet,Sheet::SharedTheme(c)if c==chat) && self.active == Some(chat);
        if self.obscured || prefs.streamer {
            state.cache.remove(&chat);
            state.skin = None;
            return;
        }
        match result {
            Ok(Reply::ThemePage(page)) if page.chat == chat && page.current == change.next => {
                state.put(page);
                if open {
                    self.sheet = Sheet::None;
                    state.picker = None;
                }
                self.notify(
                    if !prefs.shared_themes || self.local.styles.contains_key(&chat) {
                        "Тема изменена. Здесь действует локальное оформление"
                    } else {
                        "Тема чата изменена"
                    },
                );
            }
            other => {
                let issue = other
                    .err()
                    .unwrap_or_else(|| "Не удалось подтвердить изменение".into());
                if open && let Some(edit) = &mut state.picker {
                    edit.confirming = false;
                    edit.error = Some(issue);
                    edit.stale = true;
                } else {
                    self.theme_notice(chat);
                    self.notify(issue);
                }
            }
        }
    }
    pub(in crate::ui::home) fn clear_shared(&mut self) {
        if let Some((t, _, _)) = self.studio.shared.pending.take() {
            self.cancel_read(t);
        }
        let papers = self.studio.shared.papers.reset();
        for t in papers {
            self.cancel_read(t);
        }
        self.studio.shared = Shared {
            papers: std::mem::take(&mut self.studio.shared.papers),
            writing: self.studio.shared.writing.take(),
            ..Default::default()
        };
    }
}
