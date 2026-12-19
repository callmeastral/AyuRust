//! Only explicit activation enters a thread. Preserve the topic id across live reordering.
use super::*;
use crate::settings::shortcuts::fixed;

#[derive(Default)]
pub(super) struct Navigation {
    pub(super) field: Option<Id>,
    pub(super) cursor: Option<MsgId>,
    page: usize,
    reveal: bool,
    row: Option<usize>,
}
impl Navigation {
    pub(super) fn reset(&mut self) {
        self.cursor = None;
        self.row = None;
        self.reveal = false;
    }
    pub(super) fn reveal_id(&self) -> Option<MsgId> {
        self.cursor.filter(|_| self.reveal)
    }
    fn select(&mut self, id: MsgId) {
        self.cursor = Some(id);
        self.reveal = true;
    }
    pub(super) fn layout(
        &mut self,
        row: Option<usize>,
        scroll: &mut Scroll,
        height: f32,
        viewport: f32,
        smooth: bool,
    ) {
        self.page = (viewport / height).floor().max(1.) as usize;
        let moved = self.row.is_some() && self.row != row;
        self.row = row;
        if (std::mem::take(&mut self.reveal) || moved)
            && let Some(i) = row
        {
            scroll.reveal_row(i, f64::from(height), f64::from(viewport), smooth);
        }
    }
}
impl Control {
    pub(in crate::ui::home) fn finish_scroll(&mut self) {
        self.pane.scroll.finish();
    }
    #[cfg(test)]
    pub(in crate::ui::home) fn keyboard_row(&self) -> (Option<MsgId>, f64) {
        (self.pane.keys.cursor, self.pane.scroll.offset())
    }
}
impl Desk {
    pub(in crate::ui::home) fn start_topic_search(&mut self) {
        self.forum.pane.search = true;
        self.forum.pane.focus = true;
        self.focus_composer = false;
    }
    fn topic_query_pending(&self, chat: ChatId) -> bool {
        self.forum.list_chat != Some(chat)
            || self.forum.pane.due.is_some()
            || self.threads.query != self.forum.pane.query.trim()
    }
    pub(super) fn open_pane_topic(
        &mut self,
        chat: ChatId,
        topic: Topic,
        ctx: &Context,
        keyboard: bool,
    ) {
        if let Some(id) = self.forum.pane.keys.field {
            ctx.memory_mut(|m| m.surrender_focus(id));
        }
        self.forum.pane.focus = false;
        self.forum.pane.keys.select(topic.id);
        self.forum.pane.keys.reveal = keyboard;
        self.forum.pane.keys.row = None;
        if self
            .threads
            .current
            .as_ref()
            .is_some_and(|v| v.chat == chat && v.post.is_none() && v.top == topic.id)
        {
            self.focus_composer = true;
        } else {
            self.show_thread(chat, None, chat, topic);
        }
        ctx.request_repaint();
    }
    pub(in crate::ui::home) fn topic_list_keys(&mut self, ctx: &Context) -> bool {
        let Some(chat) = self.forum.pane_chat() else {
            return false;
        };
        if self.active.is_some() && self.virtual_width < 740. {
            return false;
        }
        let field = self
            .forum
            .pane
            .keys
            .field
            .is_some_and(|id| ctx.memory(|m| m.has_focus(id)));
        if self.forum.pane.search
            && (field || self.active.is_none())
            && fixed(ctx, Modifiers::NONE, Key::Escape)
        {
            self.close_topic_search(chat);
            return true;
        }
        if self.active.is_none()
            && self.forum.pane.filter.unread
            && fixed(ctx, Modifiers::NONE, Key::Escape)
        {
            self.forum.pane.set_filter(false);
            return true;
        }
        if !field && (self.active.is_some() || ctx.egui_wants_keyboard_input()) {
            return false;
        }
        // Editing and confirmation of IME candidates take priority over opening a result.
        if field
            && ctx.input(|i| {
                i.events.iter().any(|e| {
                    matches!(
                        e,
                        Event::Text(_)
                            | Event::Paste(_)
                            | Event::Cut
                            | Event::Ime(_)
                            | Event::Key {
                                key: Key::Backspace | Key::Delete,
                                pressed: true,
                                ..
                            }
                    )
                })
            })
        {
            return false;
        }
        ctx.input_mut(|i|i.events.retain(|e| !matches!(e, Event::Key{key: Key::Enter, pressed:true,repeat:true,modifiers,..} if modifiers.is_none())));
        let Some(key) = [
            Key::ArrowDown,
            Key::ArrowUp,
            Key::PageDown,
            Key::PageUp,
            Key::Home,
            Key::End,
            Key::Enter,
        ]
        .into_iter()
        .find(|&key| {
            !(field && matches!(key, Key::Home | Key::End)) && fixed(ctx, Modifiers::NONE, key)
        }) else {
            return false;
        };
        if self.topic_query_pending(chat) {
            if key == Key::Enter {
                self.apply_topic_search(chat);
            }
            return true;
        }
        let unread = self.forum.pane.filter.unread;
        let rows = self
            .threads
            .topics
            .iter()
            .filter(|v| filter::listed(v, unread));
        let id = self.forum.pane.keys.cursor;
        if key == Key::Enter {
            let pick = rows
                .clone()
                .find(|v| id.is_none_or(|id| v.id == id))
                .cloned();
            if let Some(topic) = pick {
                self.open_pane_topic(chat, topic, ctx, true);
            } else if self.forum.pane.failed && self.threads.loading.is_none() {
                self.find_topics(chat, self.threads.more.is_some());
            } else {
                self.forum.pane.keys.reset();
            }
            return true;
        }
        let len = rows.clone().count();
        if len == 0 {
            return true;
        }
        let pos = rows.clone().position(|v| Some(v.id) == id);
        let page = self.forum.pane.keys.page.max(1);
        let index = match key {
            Key::Home => 0,
            Key::End => len - 1,
            Key::ArrowDown => pos.map_or(0, |i| (i + 1).min(len - 1)),
            Key::ArrowUp => pos.map_or(len - 1, |i| i.saturating_sub(1)),
            Key::PageDown => pos.map_or(page - 1, |i| i + page).min(len - 1),
            _ => pos.unwrap_or(len).saturating_sub(page),
        };
        if let Some(v) = rows.into_iter().nth(index) {
            self.forum.pane.keys.select(v.id);
            ctx.request_repaint();
        }
        true
    }
    pub(in crate::ui::home) fn browse_topics(
        &mut self,
        chat: ChatId,
        up: bool,
        unread: bool,
        ctx: &Context,
    ) {
        if self.topic_query_pending(chat) {
            return;
        }
        let topics = &self.threads.topics;
        let selected = self
            .threads
            .current
            .as_ref()
            .filter(|v| v.chat == chat && v.post.is_none())
            .map(|v| v.top)
            .or(self.forum.pane.keys.cursor);
        let pos = topics.iter().position(|v| Some(v.id) == selected);
        let (before, after) = if let Some(i) = pos {
            (&topics[..i], &topics[i + 1..])
        } else {
            (&topics[..], &topics[..])
        };
        let filtered = self.forum.pane.filter.unread;
        let valid = |v: &&Topic| filter::listed(v, filtered || unread);
        let pick = if up {
            before.iter().rev().find(valid).or_else(|| {
                if unread && pos.is_some() {
                    after.iter().rev().find(valid)
                } else {
                    None
                }
            })
        } else {
            after.iter().find(valid).or_else(|| {
                if unread && pos.is_some() {
                    before.iter().find(valid)
                } else {
                    None
                }
            })
        };
        if let Some(v) = pick {
            self.open_pane_topic(chat, v.clone(), ctx, true);
        } else if unread && self.threads.loading.is_none() {
            self.notify("В загруженном списке нет других непрочитанных тем");
        }
    }
}
