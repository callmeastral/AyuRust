use super::*;
use std::{cell::Cell, sync::Arc};
mod demo;
mod paint;
mod panel;
pub(super) use paint::Brush;

#[derive(Default)]
pub(super) struct State {
    book: Arc<AccentBook>,
    wanted: Cell<bool>,
    retry: Option<Instant>,
    loading: Option<Ticket>,
    saving: Option<Ticket>,
    editor: Option<Box<Edit>>,
    error: Option<String>,
}
#[derive(Default)]
struct Edit {
    owner: Option<Box<AccentAccess>>,
    profile: bool,
    night: bool,
    chosen: PeerInk,
    other: PeerInk,
    confirming: bool,
}
impl State {
    fn resolve(&self, profile: bool, ink: &PeerInk, dark: bool) -> Option<PaintStops> {
        if self.book.names.is_empty() && ink.id.is_some() {
            self.wanted.set(true);
        }
        self.book.resolve(profile, ink, dark)
    }
}
impl Desk {
    pub(super) fn open_accents(&mut self, chat: ChatId, prefs: &Prefs) {
        if self.obscured || prefs.streamer || chat == 0 {
            return;
        }
        if self.accents.saving.is_some() {
            self.notify("Оформление сохраняется");
            return;
        }
        if chat != self.me
            && self
                .chats
                .get(&chat)
                .is_none_or(|c| c.left || !c.staff.modern || !c.can_manage)
        {
            return;
        }
        if let Some(t) = self.accents.loading.take() {
            self.cancel_read(t)
        }
        self.sheet = Sheet::Accents(chat);
        self.accents.error = None;
        self.accents.editor = Some(Box::new(Edit {
            night: prefs.dark,
            ..Default::default()
        }));
        self.accents.loading = Some(self.request(Request::Accents(Some(chat))));
    }
    pub(super) fn sync_accents(&mut self, prefs: &Prefs) {
        let hidden = self.obscured || prefs.streamer;
        if hidden || !matches!(self.sheet, Sheet::Accents(_)) {
            if (self.accents.editor.take().is_some() || hidden)
                && let Some(t) = self.accents.loading.take()
            {
                self.cancel_read(t);
            }
            self.accents.error = None;
        }
        if hidden {
            self.accents.wanted.set(false);
            return;
        }
        if self.accents.wanted.replace(false)
            && self.accents.loading.is_none()
            && self.accents.editor.is_none()
            && self.accents.book.names.is_empty()
            && self.accents.retry.is_none_or(|t| t <= Instant::now())
        {
            self.accents.loading = Some(self.request(Request::Accents(None)));
        }
    }
    pub(super) fn accents_ready(
        &mut self,
        target: Option<ChatId>,
        ticket: Ticket,
        result: Result<Reply, String>,
        prefs: &Prefs,
    ) {
        if self.accents.loading != Some(ticket) {
            return;
        }
        self.accents.loading = None;
        if self.obscured || prefs.streamer {
            return;
        }
        match result {
            Ok(Reply::Accents(book, owner)) => {
                self.accents.book = book;
                self.accents.retry = None;
                if let Some(owner) = owner
                    && target == Some(owner.chat)
                    && matches!(self.sheet,Sheet::Accents(c) if c==owner.chat)
                    && let Some(edit) = self.accents.editor.as_mut()
                {
                    edit.profile = owner.kind == Kind::Group;
                    edit.chosen = owner.current.get(edit.profile).clone();
                    edit.other = owner.current.get(!edit.profile).clone();
                    edit.owner = Some(owner);
                    self.accents.error = None;
                }
            }
            err => {
                self.accents.retry = Some(Instant::now() + Duration::from_secs(60));
                if target.is_some() {
                    self.accents.error = Some(
                        err.err()
                            .unwrap_or_else(|| "Не удалось получить палитру".into()),
                    )
                }
            }
        }
    }
    fn commit_accent(&mut self, prefs: &Prefs) {
        if self.accents.saving.is_some() || self.obscured || prefs.streamer {
            return;
        }
        let Some(edit) = self.accents.editor.as_mut() else {
            return;
        };
        let Some(owner) = edit.owner.as_ref() else {
            return;
        };
        if !matches!(self.sheet,Sheet::Accents(c) if c==owner.chat) {
            return;
        }
        let change = AccentChange {
            chat: owner.chat,
            profile: edit.profile,
            old: owner.current.get(edit.profile).clone(),
            next: edit.chosen.clone(),
        };
        if let Err(e) = change.valid(owner, &self.accents.book) {
            self.accents.error = Some(e);
            edit.confirming = false;
            return;
        }
        if !edit.confirming {
            self.accents.error = None;
            edit.confirming = true;
            return;
        }
        self.accents.saving = Some(self.request(Request::ApplyAccent(Box::new(change))));
    }
    pub(super) fn accent_saved(
        &mut self,
        change: AccentChange,
        ticket: Ticket,
        result: Result<Reply, String>,
        prefs: &Prefs,
    ) {
        if self.accents.saving != Some(ticket) {
            return;
        }
        self.accents.saving = None;
        let active = !self.obscured
            && !prefs.streamer
            && matches!(self.sheet,Sheet::Accents(c) if c==change.chat);
        if matches!(result, Ok(Reply::AccentSaved)) {
            let mut fresh = true;
            for chat in self
                .chats
                .get_mut(&change.chat)
                .into_iter()
                .chain(self.contacts.iter_mut().filter(|v| v.id == change.chat))
            {
                let mut current = chat.paint.as_deref().cloned().unwrap_or_default();
                let at = current.get(change.profile);
                if at == &change.old || at == &change.next {
                    current.set(change.profile, change.next.clone());
                    chat.paint = current.shared();
                } else {
                    fresh = false
                }
            }
            if !self.offline() {
                self.sync.peer(change.chat)
            }
            if active {
                self.sheet = Sheet::None
            }
            if !self.obscured && !prefs.streamer {
                self.notify(if fresh {
                    "Оформление сохранено"
                } else {
                    "Цвет уже изменился на другом устройстве"
                });
            }
        } else if active {
            self.accents.error = Some(
                result
                    .err()
                    .unwrap_or_else(|| "Не удалось сохранить оформление".into()),
            );
            if let Some(edit) = &mut self.accents.editor {
                edit.confirming = false
            }
        } else if !self.obscured && !prefs.streamer {
            self.notify("Не удалось сохранить оформление")
        }
    }
}
