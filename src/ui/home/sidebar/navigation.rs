use super::*;

impl Desk {
    pub(in crate::ui::home) fn dialog_search_focused(&self, ctx: &Context) -> bool {
        self.ranking
            .search_id
            .is_some_and(|id| ctx.memory(|m| m.has_focus(id)))
    }
    pub(in crate::ui::home) fn start_dialog_search(&mut self) {
        self.leave_topic_list();
        self.stop_topic_search();
        self.forum.finder.cursor = None;
        self.forum.finder.selection_lost = false;
        if self.virtual_width < 740. && self.active.is_some() {
            self.ranking.return_chat = self.active;
            self.update_read = None;
            self.stop_typing();
            self.emoji_open = false;
            self.clear_suggestions();
        }
        self.focus_composer = false;
        self.focus_search = true;
        self.ranking.cursor = None;
        self.sidebar_scroll.jump(0.);
    }
    pub(in crate::ui::home) fn end_dialog_search(&mut self, ctx: &Context) {
        if let Some(id) = self.ranking.search_id {
            ctx.memory_mut(|m| m.surrender_focus(id));
        }
        self.focus_search = false;
        self.ranking.cursor = None;
        if !self.sidebar_search.is_empty() {
            self.sidebar_search.clear();
            self.search_dialogs();
        }
        self.ranking.return_chat = None;
        self.focus_composer = self.active.is_some();
    }
    fn folder_at(&self, i: usize) -> Option<Section> {
        if i == 0 {
            Some(Section::All)
        } else if let Some(f) = self.folders.get(i - 1) {
            Some(Section::Cloud(f.id))
        } else {
            let local = i - 1 - self.folders.len();
            (local < self.local.groups.len()).then_some(Section::Custom(local))
        }
    }
    pub(in crate::ui::home) fn cycle_folder(&mut self, forward: bool) {
        let count = 1 + self.folders.len() + self.local.groups.len();
        let at = match self.filter {
            Section::Cloud(id) => self
                .folders
                .iter()
                .position(|v| v.id == id)
                .map_or(0, |n| n + 1),
            Section::Custom(i) => 1 + self.folders.len() + i,
            _ => 0,
        };
        let n = if forward {
            (at + 1) % count
        } else {
            (at + count - 1) % count
        };
        if let Some(section) = self.folder_at(n) {
            self.choose(section);
        }
    }
    pub(in crate::ui::home) fn browse_dialogs(&mut self, up: bool, unread: bool, smooth: bool) {
        if self.list_dirty {
            self.rebuild_list();
        }
        let len = self.list.len();
        if len == 0 {
            return;
        }
        let position = self
            .active
            .and_then(|id| self.ranking.locate(&self.list, id));
        let target = if unread {
            let start = position.unwrap_or(if up { 0 } else { len - 1 });
            (1..=len)
                .map(|i| {
                    if up {
                        (start + len - i) % len
                    } else {
                        (start + i) % len
                    }
                })
                .find(|&i| {
                    let id = self.list[i];
                    self.active != Some(id)
                        && self
                            .chats
                            .get(&id)
                            .is_some_and(|c| c.unread > 0 || c.alerts.any())
                })
        } else if up {
            Some(position.unwrap_or(1).saturating_sub(1))
        } else {
            Some(position.map_or(0, |i| i + 1))
        };
        if let Some(i) = target
            && let Some(&id) = self.list.get(i)
        {
            self.ranking.return_chat = None;
            self.ranking.cursor = None;
            self.open_dialog(id);
            self.ranking.reveal(&mut self.sidebar_scroll, i, smooth);
        } else if unread {
            self.notify("Других непрочитанных чатов в этом списке нет");
        }
    }
    pub(in crate::ui::home) fn dialog_keys(&mut self, ctx: &Context, prefs: &Prefs) -> bool {
        if !ctx.input(|i| {
            i.events
                .iter()
                .any(|e| matches!(e, egui::Event::Key { pressed: true, .. }))
        }) {
            return false;
        }
        let consume = |m, k| crate::settings::shortcuts::fixed(ctx, m, k);
        if (self.ranking.return_chat.is_some()
            || self.forum.finder.pending.is_some()
            || self
                .ranking
                .search_id
                .is_some_and(|id| ctx.memory(|m| m.has_focus(id) || m.had_focus_last_frame(id))))
            && consume(Modifiers::NONE, Key::Escape)
        {
            self.end_dialog_search(ctx);
            return true;
        }
        if self.dialog_search_focused(ctx) {
            self.refresh_dialog_topics(prefs);
            let page = self.ranking.rows_per_page() as isize;
            for (key, step) in [
                (Key::PageUp, -page),
                (Key::PageDown, page),
                (Key::ArrowUp, -1),
                (Key::ArrowDown, 1),
            ] {
                if consume(Modifiers::NONE, key) {
                    self.stop_topic_search();
                    let len = self.dialog_count() + self.topic_count();
                    let at = self
                        .dialog_choice()
                        .saturating_add_signed(step)
                        .min(len.saturating_sub(1));
                    self.choose_dialog_row(at);
                    self.ranking
                        .reveal(&mut self.sidebar_scroll, at, prefs.smooth);
                    return true;
                }
            }
        }
        let cmd = Modifiers::COMMAND;
        for (i, key) in [
            Key::Num1,
            Key::Num2,
            Key::Num3,
            Key::Num4,
            Key::Num5,
            Key::Num6,
            Key::Num7,
            Key::Num8,
            Key::Num9,
        ]
        .into_iter()
        .enumerate()
        {
            if consume(cmd, key) {
                if let Some(section) = self.folder_at(i) {
                    self.choose(section);
                } else {
                    self.notify("Папки с таким номером нет");
                }
                return true;
            }
        }
        false
    }
}
