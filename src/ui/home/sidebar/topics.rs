//! Quick navigation only uses local titles until the user confirms a result.
//! Re-check the selected topic by id before opening or marking anything read.
use super::*;
use crate::ui::home::forum::finder::{Key as Target, Pending, allowed};

impl Desk {
    fn topic_search_origin(&self) -> (Option<ChatId>, Option<MsgId>) {
        (self.active, self.threads.current.as_ref().map(|v| v.top))
    }
    pub(in crate::ui::home) fn stop_topic_search(&mut self) {
        if let Some(q) = self.forum.finder.pending.take() {
            self.cancel_read(q.ticket);
        }
    }
    fn can_find_topic(&self, key: Target, prefs: &Prefs) -> bool {
        !prefs.streamer
            && !self.obscured
            && !self.local.ignored.contains(&key.0)
            && !self.local.hidden.contains(&key)
            && self.chats.get(&key.0).is_some_and(allowed)
            && !self.forum.removed(key.0, key.1)
            && self.forum.finder.get(key).is_some()
    }
    fn current_topic_search(&self, q: &Pending, prefs: &Prefs) -> bool {
        self.can_find_topic(q.key, prefs)
            && !self.sheet.open()
            && self.forum.pane_chat().is_none()
            && self.topic_search_origin() == q.origin
            && self.sidebar_search == q.query
            && self
                .forum
                .finder
                .get(q.key)
                .is_some_and(|v| v.title == q.title)
    }
    pub(in crate::ui::home) fn check_topic_search(&mut self, prefs: &Prefs) {
        if self
            .forum
            .finder
            .pending
            .as_ref()
            .is_some_and(|q| !self.current_topic_search(q, prefs))
        {
            self.stop_topic_search();
        }
        if prefs.streamer || self.obscured {
            self.forum.finder.reset();
        }
    }
    pub(super) fn request_found_topic(&mut self, key: Target, prefs: &Prefs) {
        if !self.can_find_topic(key, prefs)
            || self.sheet.open()
            || self.sidebar_search.trim().is_empty()
            || !self.forum.finder.hits.contains(&key)
            || self
                .forum
                .finder
                .pending
                .as_ref()
                .is_some_and(|p| p.key == key)
        {
            return;
        }
        self.stop_topic_search();
        let Some(row) = self.forum.finder.get(key) else {
            return;
        };
        let title = row.title.clone();
        let origin = self.topic_search_origin();
        let ticket = self.request(Request::TopicInfo(key.0, key.1));
        self.forum.finder.selection_lost = false;
        self.forum.finder.cursor = Some(key);
        self.ranking.cursor = None;
        self.forum.finder.pending = Some(Pending {
            key,
            ticket,
            origin,
            query: self.sidebar_search.clone(),
            title,
        });
    }
    pub(in crate::ui::home) fn found_topic_ready(
        &mut self,
        key: Target,
        ticket: Ticket,
        result: Result<Reply, String>,
        prefs: &Prefs,
        ctx: &Context,
    ) {
        let Some(q) = self.forum.finder.pending.as_ref() else {
            return;
        };
        if q.ticket != ticket {
            return;
        }
        let Some(q) = self.forum.finder.pending.take() else {
            return;
        };
        if q.key != key || !self.current_topic_search(&q, prefs) {
            return;
        }
        let (chat, top) = key;
        match result {
            Ok(Reply::TopicInfo(Some(t)))
                if t.id == top && !t.hidden && !t.title.trim().is_empty() =>
            {
                self.forum.observe(chat, &t);
                if !self
                    .forum
                    .finder
                    .get(key)
                    .is_some_and(|v| v.title == q.title)
                {
                    self.focus_search = true;
                    self.notify("Название темы изменилось. Проверьте результат поиска");
                    return;
                }
                self.end_dialog_search(ctx);
                if !self
                    .threads
                    .current
                    .as_ref()
                    .is_some_and(|v| v.chat == chat && v.top == top && v.post.is_none())
                {
                    self.verified_topic(chat, t);
                }
                if self.virtual_width >= 740. {
                    self.reveal_topic_list(chat);
                }
                self.focus_composer = true;
            }
            Ok(Reply::TopicInfo(_)) => {
                self.forum.finder.forget(key);
                self.focus_search = true;
                self.notify("Эта тема больше недоступна");
            }
            _ => {
                self.focus_search = true;
                self.notify("Не удалось открыть тему. Попробуйте ещё раз");
            }
        }
        ctx.request_repaint();
    }
}

impl Desk {
    pub(super) fn topics_only(&self) -> bool {
        self.sidebar_search.trim_start().starts_with('#')
    }
    pub(super) fn dialog_count(&self) -> usize {
        if self.topics_only() {
            0
        } else {
            self.list.len()
        }
    }
    pub(super) fn topic_count(&self) -> usize {
        if self.sidebar_search.trim().is_empty() {
            0
        } else {
            self.forum.finder.hits.len() + self.forum.finder.groups.len()
        }
    }
    pub(super) fn refresh_dialog_topics(&mut self, prefs: &Prefs) {
        if prefs.streamer || self.obscured {
            self.forum.finder.reset();
        } else {
            self.forum
                .finder
                .refresh(&self.sidebar_search, &self.chats, &self.order, &self.local);
            if self.topics_only()
                && self
                    .ranking
                    .cursor
                    .is_some_and(|id| !self.forum.finder.groups.contains(&id))
            {
                self.ranking.cursor = None;
                self.forum.finder.selection_lost = true;
            }
        }
    }
    pub(super) fn dialog_choice(&self) -> usize {
        let count = self.dialog_count();
        if let Some(key) = self.forum.finder.cursor
            && self.topic_count() > 0
            && let Some(i) = self.forum.finder.hits.iter().position(|v| *v == key)
        {
            return count + i;
        }
        if self.topics_only()
            && let Some(id) = self.ranking.cursor
            && let Some(i) = self.forum.finder.groups.iter().position(|&v| v == id)
        {
            return self.forum.finder.hits.len() + i;
        }
        self.ranking
            .cursor
            .and_then(|id| self.ranking.locate(&self.list, id))
            .filter(|&i| i < count)
            .unwrap_or(0)
    }
    pub(super) fn choose_dialog_row(&mut self, index: usize) {
        self.forum.finder.selection_lost = false;
        let offset = self.dialog_count();
        self.ranking.cursor = self
            .list
            .get(index)
            .copied()
            .filter(|_| index < offset)
            .or_else(|| self.topic_group_at(index));
        self.forum.finder.cursor = index
            .checked_sub(offset)
            .and_then(|i| self.forum.finder.hits.get(i).copied());
    }
    pub(super) fn found_topic_row(
        &mut self,
        ui: &Ui,
        row: Rect,
        i: usize,
        current: bool,
        t: Theme,
        prefs: &Prefs,
    ) {
        let Some(&key) = self.forum.finder.hits.get(i) else {
            if let Some(id) = self.topic_group_at(i) {
                self.found_group_row(ui, row, id, current, t, prefs);
            }
            return;
        };
        if !self.can_find_topic(key, prefs) {
            return;
        }
        let Some(item) = self.forum.finder.get(key) else {
            return;
        };
        let Some(chat) = self.chats.get(&key.0) else {
            return;
        };
        let group = self.title(chat, prefs);
        let demo = self.offline();
        let pending = self
            .forum
            .finder
            .pending
            .as_ref()
            .is_some_and(|q| q.key == key);
        let res = hit(ui, ("found-topic", key), row);
        let p = ui.painter();
        let r = row.shrink2(vec2(0., 1.5));
        let active = self
            .threads
            .current
            .as_ref()
            .is_some_and(|v| v.post.is_none() && (v.chat, v.top) == key);
        if current || active || pending || res.hovered() {
            p.rect_filled(
                r,
                13,
                if current || active || pending {
                    t.selected
                } else {
                    t.hover
                },
            );
            if current {
                p.rect_stroke(r, 13, Stroke::new(1.4, t.accent), StrokeKind::Inside);
            }
        }
        let center = row.left_center() + vec2(28., 0.);
        p.circle_filled(center, 20., alpha(t.accent, 24));
        item.badge(key.1)
            .paint(&mut self.images, p, center, t, prefs, demo);
        let left = row.left() + 58.;
        let right = row.right() - 11.;
        let y = row.center().y;
        line(
            p,
            pos2(left, y - 10.),
            right - left - 20.,
            &item.title,
            bold(14.),
            t.text,
        );
        line(
            p,
            pos2(left, y + 11.),
            right - left,
            if pending {
                "Проверяю тему…".to_owned()
            } else {
                format!("Тема · {group}")
            },
            normal(13.),
            t.soft,
        );
        icon(
            p,
            if item.closed {
                Icon::Lock
            } else if item.pinned {
                Icon::Pin
            } else {
                Icon::Hash
            },
            pos2(right - 7., y - 10.),
            14.,
            if item.closed { t.dim } else { t.accent },
        );
        #[cfg(test)]
        ui.ctx()
            .data_mut(|d| d.insert_temp(Id::unique(("topic-hit", key)), row));
        if res
            .on_hover_text(format!("{} · {group}", item.title))
            .clicked()
        {
            self.request_found_topic(key, prefs);
        }
    }
}

impl Desk {
    pub(super) fn topic_group_at(&self, index: usize) -> Option<ChatId> {
        if !self.topics_only() {
            return None;
        }
        let finder = &self.forum.finder;
        finder
            .groups
            .get(index.checked_sub(finder.hits.len())?)
            .copied()
    }
    pub(super) fn open_topic_group(&mut self, ctx: &Context, id: ChatId, prefs: &Prefs) {
        if !self.topics_only()
            || prefs.streamer
            || self.obscured
            || self.sheet.open()
            || self.local.ignored.contains(&id)
            || !self.chats.get(&id).is_some_and(allowed)
            || !self.forum.finder.groups.contains(&id)
        {
            return;
        }
        self.end_dialog_search(ctx);
        self.open_dialog(id);
        ctx.request_repaint();
    }
    fn found_group_row(
        &mut self,
        ui: &Ui,
        row: Rect,
        id: ChatId,
        current: bool,
        t: Theme,
        prefs: &Prefs,
    ) {
        let Some(chat) = self.chats.get(&id).filter(|v| allowed(v)) else {
            return;
        };
        if prefs.streamer || self.obscured || self.local.ignored.contains(&id) {
            return;
        }
        let r = row.shrink2(vec2(0., 1.5));
        let resp = hit(ui, ("find-forum", id), row);
        let p = ui.painter();
        if current || resp.hovered() {
            p.rect_filled(r, 13, if current { t.selected } else { t.hover });
            if current {
                p.rect_stroke(r, 13, Stroke::new(1.4, t.accent), StrokeKind::Inside);
            }
        }
        let center = row.left_center() + vec2(28., 0.);
        p.circle_filled(center, 20., alpha(t.accent, 30));
        icon(p, Icon::People, center, 21., t.accent);
        let title = self.title(chat, prefs);
        let pos = row.left_center() + vec2(58., 0.);
        line(
            p,
            pos - vec2(0., 10.),
            row.width() - 92.,
            &title,
            bold(14.),
            t.text,
        );
        line(
            p,
            pos + vec2(0., 11.),
            row.width() - 76.,
            "Открыть список тем",
            normal(13.),
            t.accent,
        );
        icon(
            p,
            Icon::Next,
            row.right_center() - vec2(16., 0.),
            16.,
            t.dim,
        );
        #[cfg(test)]
        ui.ctx()
            .data_mut(|d| d.insert_temp(Id::unique(("find-forum", id)), row));
        if resp.on_hover_text(title).clicked() {
            self.open_topic_group(ui.ctx(), id, prefs);
        }
    }
}
