use super::*;
use crate::telegram::{
    AttachedSet, GroupSetAction, GroupSetCmd, GroupSets, StickerItem, pack_slug,
};
mod demo;
mod panel;

#[derive(Default)]
pub(super) struct State {
    editor: Option<Editor>,
    writing: Option<(Ticket, ChatId)>,
    demo: HashMap<ChatId, GroupSets>,
}
struct Editor {
    chat: ChatId,
    emojis: bool,
    page: Option<Box<GroupSets>>,
    load: Option<Ticket>,
    proposal: Option<Preview>,
    filter: String,
    visible: Option<Vec<usize>>,
    error: Option<String>,
    stale: bool,
    scroll: Scroll,
}
struct Preview {
    candidate: Option<Pack>,
    items: Vec<StickerItem>,
    scroll: Scroll,
}
impl Editor {
    fn new(chat: ChatId, emojis: bool) -> Self {
        Self {
            chat,
            emojis,
            page: None,
            load: None,
            proposal: None,
            filter: String::new(),
            visible: None,
            error: None,
            stale: false,
            scroll: Default::default(),
        }
    }
    fn command(&self, action: GroupSetAction) -> GroupSetCmd {
        GroupSetCmd {
            chat: self.chat,
            emojis: self.emojis,
            action,
        }
    }
    fn change(&self) -> Option<GroupSetCmd> {
        let page = self.page.as_ref()?;
        let proposal = self.proposal.as_ref()?;
        if self.stale || self.load.is_some() {
            return None;
        }
        let cmd = self.command(GroupSetAction::Apply {
            previous: page.get(self.emojis).map(|v| v.id),
            next: proposal.candidate.clone(),
        });
        cmd.valid(page).then_some(cmd)
    }
}
enum Action {
    Switch(bool),
    Use(AttachedSet),
    Inspect(String, Option<i64>),
    Remove,
    Save,
    Back,
}
impl Desk {
    pub(in crate::ui::home) fn can_view_sets(&self, chat: ChatId) -> bool {
        !self.obscured
            && !self.checking_out
            && self.active == Some(chat)
            && self
                .chats
                .get(&chat)
                .is_some_and(|c| !c.left && c.kind == Kind::Group && c.staff.modern)
    }
    pub(in crate::ui::home) fn close_group_sets(&mut self) {
        if let Some(t) = self.packs.group.editor.take().and_then(|v| v.load) {
            self.cancel_read(t)
        }
        if matches!(self.sheet, Sheet::GroupSets(_)) {
            self.sheet = Sheet::None
        }
    }
    pub(in crate::ui::home) fn open_group_sets(
        &mut self,
        chat: ChatId,
        emojis: bool,
        prefs: &Prefs,
    ) {
        if prefs.streamer || !self.can_view_sets(chat) {
            return;
        }
        if self.packs.group.writing.is_some() {
            self.notify("Набор группы ещё сохраняется");
            return;
        }
        self.close_group_sets();
        self.close_shelf();
        self.sheet = Sheet::GroupSets(chat);
        let mut edit = Editor::new(chat, emojis);
        edit.load = Some(self.request(Request::GroupSets(Box::new(
            edit.command(GroupSetAction::Load),
        ))));
        self.packs.group.editor = Some(edit);
    }
    fn group_action(&mut self, chat: ChatId, action: Action, prefs: &Prefs) {
        if prefs.streamer
            || !self.can_view_sets(chat)
            || self.packs.group.writing.is_some()
            || !matches!(self.sheet,Sheet::GroupSets(c)if c==chat)
        {
            return;
        }
        let Some(edit) = self.packs.group.editor.as_mut().filter(|v| v.chat == chat) else {
            return;
        };
        if let Action::Switch(emojis) = action {
            self.open_group_sets(chat, emojis, prefs);
            return;
        }
        let Some(page) = edit.page.as_ref() else {
            return;
        };
        if edit.stale || edit.load.is_some() {
            return;
        }
        let selected = page.selected(edit.emojis);
        match action {
            Action::Switch(_) => (),
            Action::Use(key) if selected == Some(key) => {
                self.close_group_sets();
                self.open_shelf(Shelf::Attached(key));
            }
            Action::Use(_) => (),
            Action::Back => {
                edit.proposal = None;
                edit.error = None;
            }
            Action::Inspect(raw, expected) => {
                if !page.editable(edit.emojis, false) {
                    return;
                }
                let Some(slug) = pack_slug(&raw, edit.emojis) else {
                    edit.error = Some("Проверьте тип и адрес набора".into());
                    return;
                };
                edit.error = None;
                let cmd = edit.command(GroupSetAction::Inspect { slug, expected });
                let ticket = self.request(Request::GroupSets(Box::new(cmd)));
                if let Some(e) = self.packs.group.editor.as_mut() {
                    e.load = Some(ticket)
                }
            }
            Action::Remove => {
                if selected.is_some() && page.editable(edit.emojis, true) {
                    edit.proposal = Some(Preview {
                        candidate: None,
                        items: Vec::new(),
                        scroll: Default::default(),
                    });
                    edit.error = None;
                }
            }
            Action::Save => {
                if !self.chats.get(&chat).is_some_and(|c| c.can_manage) {
                    edit.stale = true;
                    edit.error = Some("Права администратора изменились".into());
                    edit.proposal = None;
                    return;
                }
                let Some(cmd) = edit.change() else { return };
                let t = self.request(Request::GroupSets(Box::new(cmd)));
                self.packs.group.writing = Some((t, chat));
            }
        }
    }
}

impl Desk {
    pub(in crate::ui::home) fn group_set_result(
        &mut self,
        ticket: Ticket,
        cmd: GroupSetCmd,
        result: Result<Reply, String>,
        prefs: &Prefs,
    ) {
        let chat = cmd.chat;
        let current = !prefs.streamer
            && self.can_view_sets(chat)
            && matches!(self.sheet,Sheet::GroupSets(c)if c==chat);
        let state = &mut self.packs.group;
        let write = matches!(cmd.action, GroupSetAction::Apply { .. });
        if write {
            if state.writing != Some((ticket, chat)) {
                return;
            }
            state.writing = None;
            if !current {
                if !self.obscured && !prefs.streamer {
                    self.notify(if result.is_ok() {
                        "Набор группы изменён"
                    } else {
                        "Не удалось изменить набор группы"
                    });
                }
                return;
            }
        }
        let Some(e) = state
            .editor
            .as_mut()
            .filter(|v| current && v.chat == chat && cmd.emojis == v.emojis)
        else {
            return;
        };
        if !write {
            if e.load != Some(ticket) {
                return;
            }
            e.load = None;
        }
        match (cmd.action, result) {
            (GroupSetAction::Load, Ok(Reply::GroupSets(page))) if page.chat == chat => {
                e.page = Some(page);
                e.visible = None;
                e.error = None;
                e.stale = false;
            }
            (GroupSetAction::Inspect { slug, expected }, Ok(Reply::Stickers(data))) => {
                let Some(pack) = data.info.filter(|v| {
                    v.emojis == e.emojis
                        && v.slug.eq_ignore_ascii_case(&slug)
                        && v.id != 0
                        && v.count > 0
                        && expected.is_none_or(|id| v.id == id)
                }) else {
                    e.error = Some("Набор не найден или его тип изменился".into());
                    return;
                };
                if e.page
                    .as_ref()
                    .and_then(|v| v.get(e.emojis))
                    .is_some_and(|v| v.id == pack.id)
                {
                    e.error = Some("Этот набор уже назначен".into());
                    return;
                }
                for icon in data.items.iter().filter_map(|v| v.custom.as_ref()) {
                    self.images.remember_icon(icon.clone());
                }
                e.proposal = Some(Preview {
                    candidate: Some(pack),
                    items: data.items,
                    scroll: Default::default(),
                });
                e.error = None;
            }
            (GroupSetAction::Apply { next, .. }, Ok(Reply::GroupSets(page)))
                if page.chat == chat
                    && page.get(e.emojis).map(|p| p.id) == next.as_ref().map(|p| p.id) =>
            {
                self.close_group_sets();
                self.notify(if next.is_some() {
                    "Набор группы изменён"
                } else {
                    "Набор откреплён от группы"
                });
            }
            (_, other) => {
                e.error = Some(
                    other
                        .err()
                        .unwrap_or_else(|| "Не удалось подтвердить набор группы".into()),
                );
                e.stale = write || e.page.is_none();
                e.proposal = None;
            }
        }
    }
}
