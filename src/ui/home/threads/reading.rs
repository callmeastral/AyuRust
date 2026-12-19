//! Preserve the user's place separately from the group's all-messages view.
//! Keep only an id and a row offset, never a second cache of message contents.
use super::*;

#[derive(Clone, Copy)]
pub(super) struct Place {
    pub group: ChatId,
    pub top: MsgId,
    pub id: MsgId,
    pub inset: f64,
}

impl Threads {
    pub(in crate::ui::home) fn forget_topic_places(&mut self, chat: ChatId, ids: &[MsgId]) {
        self.places
            .retain(|x| x.group != chat || !(ids.contains(&x.id) || ids.contains(&x.top)));
    }
    pub(super) fn remembered(&self, chat: ChatId, top: MsgId) -> Option<Place> {
        self.places
            .iter()
            .rev()
            .find(|x| x.group == chat && x.top == top)
            .copied()
    }
}

impl Desk {
    pub(super) fn remember_topic_position(&mut self) {
        let Some(current) = self
            .threads
            .current
            .as_ref()
            .filter(|v| v.post.is_none() && self.chats.get(&v.chat).is_some_and(|c| c.forum))
        else {
            return;
        };
        let (group, top) = (current.chat, current.top);
        let Some(page) = self
            .histories
            .get(&group)
            .and_then(|h| h.lookback.as_ref())
            .filter(|l| l.thread && l.anchor == top && l.history.initial)
        else {
            return;
        };
        if self.viewport.jump.is_some()
            || self.viewport.locating.is_some()
            || self.viewport.retry.is_some()
        {
            return;
        }
        let list = &mut self.threads.places;
        list.retain(|x| x.group != group || x.top != top);
        if self.forum.removed(group, top) {
            return;
        }
        let position = self.viewport.history_anchor(!page.latest);
        let Some((id, inset)) = position.filter(|(id, d)| {
            *id > 0
                && d.is_finite()
                && page
                    .history
                    .get(*id)
                    .is_some_and(|m| m.meta.pending.is_none())
        }) else {
            return;
        };
        if list.len() >= 128 {
            list.pop_front();
        }
        list.push_back(Place {
            group,
            top,
            id,
            inset,
        });
    }

    // A restored position or a link can disappear while the topic is closed.
    // Never leave a new conversation showing an empty history after a failed jump.
    pub(in crate::ui::home) fn missing_topic_position(&mut self, chat: ChatId, id: MsgId) {
        self.viewport.jump = None;
        self.viewport.jump_offset = None;
        let Some(tab) = self.threads.current.as_ref().filter(|t| t.chat == chat) else {
            return;
        };
        let (top, after) = (tab.top, tab.read);
        self.threads.forget_topic_places(chat, &[id]);
        if !self
            .histories
            .get(&chat)
            .and_then(|h| h.lookback.as_ref())
            .is_some_and(|l| {
                l.thread && l.anchor == top && !l.history.initial && !l.history.loading
            })
        {
            return;
        }
        if self.forum.list_chat == Some(chat)
            && self
                .threads
                .topics
                .iter()
                .any(|t| t.id == top && t.unread > 0 && t.last > after)
        {
            self.locate(chat, crate::telegram::Origin::TopicUnread { top, after });
        } else {
            self.load_older(chat);
        }
    }
}
