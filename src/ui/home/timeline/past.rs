//! Project retained text into the displayed page. Network history stays
//! untouched, so selecting ranges or replying can never target a copy.
use super::*;
use std::collections::BTreeMap;
mod albums;

const COPY: usize = usize::MAX;
const HEIGHT: f32 = 88.;

#[derive(Default)]
pub(super) struct Past {
    cells: BTreeMap<MsgId, Arc<CopyText>>,
    groups: BTreeMap<MsgId, albums::Group>,
    count: usize,
    key: Option<(ChatId, u64, Option<MsgId>, bool, bool)>,
    pub(super) topic: Option<MsgId>,
    reveal: Option<(ChatId, Option<MsgId>, MsgId)>,
}

impl Viewport {
    /// Keep local-only ids out of the network message navigation queue.
    pub(in crate::ui::home) fn contains_copy(
        &self,
        chat: ChatId,
        topic: Option<MsgId>,
        id: MsgId,
    ) -> bool {
        self.jump.is_none()
            && self.locating.is_none()
            && self.index_key.is_some_and(|key| key.0 == chat)
            && self.past.topic == topic
            && self
                .past
                .cells
                .get(&id)
                .is_some_and(|v| v.chat == chat && topic.is_none_or(|t| v.topic == Some(t)))
            && self.find(id).is_some_and(|row| self.local_row(row))
    }
    pub(in crate::ui::home) fn request_copy(
        &mut self,
        chat: ChatId,
        topic: Option<MsgId>,
        id: MsgId,
    ) {
        if self.contains_copy(chat, topic, id) {
            self.past.reveal = Some((chat, topic, id));
        }
    }
    /// A destination selected in the copies list may not have a view index
    /// until its first page arrives. Never put this id in a network jump.
    pub(in crate::ui::home) fn reveal_after_open(
        &mut self,
        chat: ChatId,
        topic: Option<MsgId>,
        id: MsgId,
    ) {
        self.start_unread = false;
        self.past.reveal = Some((chat, topic, id));
    }

    pub(super) fn take_copy(&mut self, current: ChatId) -> Option<MsgId> {
        let (chat, topic, id) = self.past.reveal.take()?;
        (current == chat && self.contains_copy(chat, topic, id)).then_some(id)
    }
    #[cfg(test)]
    pub(in crate::ui::home) fn copy_focus(&self) -> Option<MsgId> {
        self.focus
            .map(|v| v.0)
            .filter(|id| self.past.cells.contains_key(id))
    }
    pub(super) fn local_row(&self, row: usize) -> bool {
        self.indices[row] == COPY
    }
    // Edits like view counters arrive together with newly appended messages.
    // Recheck only the edited rows unless visibility or grouping changed.
    fn past_edits(
        &mut self,
        h: &History,
        chat: &Chat,
        local: &Local,
        prefs: &Prefs,
        count: usize,
    ) -> bool {
        for i in h.edits_since(self.revision).filter(|&i| i < count) {
            let m = &h[i];
            if self
                .drag
                .is_some_and(|(id, ..)| id == m.id && !m.can_export())
            {
                self.drag = None;
                self.selection = None;
            }
            let row = self.find(m.id);
            if m.meta.album.is_some() || row.is_some() != local.accepts(m, chat.kind, prefs) {
                return false;
            }
            if let Some(row) = row {
                if self.local_row(row)
                    || self.albums.contains_key(&self.ids[row])
                    || self.indices[row] != i
                {
                    return false;
                }
                self.cache.remove(&m.id);
                if let Some(next) = self.ids.get(row + 1) {
                    self.cache.remove(next);
                }
            }
            self.cache.retain(|_, bubble| bubble.source != Some(m.id));
        }
        true
    }
    /// The history journal records live *positions* for safe deletions.
    /// Convert visible deleted rows into local rows in place and keep the
    /// already measured heights and cached layouts of surviving messages.
    fn patch_deleted(
        &mut self,
        h: &History,
        cells: &BTreeMap<MsgId, Arc<CopyText>>,
        count: usize,
    ) -> Option<usize> {
        let positions = h.removal_after(self.revision)?;
        if self
            .past
            .groups
            .values()
            .any(|g| g.ids.iter().any(|id| !cells.contains_key(id)))
        {
            return None;
        }
        let base = count.checked_sub(positions.len())?;
        if self.browsing
            || cells.is_empty()
            || positions.last().is_none_or(|&i| i >= count)
            || h.structural_from(self.revision + 1) != base
            || base > h.len()
            || base < h.len()
                && (h[base].meta.album.is_some()
                    || self
                        .ids
                        .back()
                        .is_none_or(|&last| last <= 0 || (h[base].id >= 0 && h[base].id <= last)))
        {
            return None;
        }
        for (&id, entry) in cells {
            if let Some(old) = self.past.cells.get(&id) {
                if !Arc::ptr_eq(old, entry) {
                    return None;
                }
            } else {
                if entry.tile_order.is_some() {
                    return None;
                }
                let row = self.find(id)?;
                if self.ids[row] != id || positions.binary_search(&self.indices[row]).is_err() {
                    return None;
                }
            }
        }
        let mut anchor = self.restore.take().or_else(|| self.anchor());
        let target = anchor.and_then(|(id, _)| self.find(id));
        let mut removed = Vec::with_capacity(positions.len());
        let mut converted = Vec::with_capacity(positions.len());
        let mut row = 0;
        let mut cursor = 0;
        self.indices.retain_mut(|index| {
            let r = row;
            row += 1;
            if *index == COPY {
                if cells.contains_key(&self.ids[r]) {
                    return true;
                }
            } else {
                while positions.get(cursor).is_some_and(|i| *i < *index) {
                    cursor += 1
                }
                if positions.get(cursor) != Some(index) {
                    *index -= cursor;
                    return true;
                }
                if cells.contains_key(&self.ids[r]) {
                    *index = COPY;
                    converted.push(r);
                    return true;
                }
            }
            removed.push(r);
            false
        });
        for &r in converted.iter().chain(&removed) {
            self.cache.remove(&self.ids[r]);
            self.measured.remove(&self.ids[r]);
            if let Some(next) = self.ids.get(r + 1) {
                self.cache.remove(next);
            }
        }
        for r in converted {
            self.rows.set(r, HEIGHT);
        }
        if let Some(at) = target
            && removed.binary_search(&at).is_ok()
        {
            anchor = ((at + 1)..self.ids.len())
                .chain((0..at).rev())
                .find(|r| removed.binary_search(r).is_err())
                .map(|r| (self.ids[r], 0.));
        }
        self.restore = anchor;
        if !removed.is_empty() {
            self.rows.remove_sorted(&removed);
            let mut victims = removed.into_iter().peekable();
            let mut i = 0usize;
            self.ids.retain(|_| {
                let keep = victims.next_if_eq(&i).is_none();
                i += 1;
                keep
            });
        }
        self.cache
            .retain(|_, b| b.source.is_none_or(|id| !h.deleted.contains(&id)));
        self.visibility_revision = self.visibility_revision.wrapping_add(1);
        self.revision += 1;
        debug_assert_eq!(self.indices.len(), self.ids.len());
        debug_assert_eq!(self.ids.len(), self.rows.len());
        Some(base)
    }

    /// If any local rows are present, route structural changes through
    /// the merged projection, never through live-only index arithmetic.
    pub(super) fn sync_copies(
        &mut self,
        h: &History,
        chat: &Chat,
        local: &Local,
        prefs: &Prefs,
        size: (f32, f64),
        index_changed: bool,
    ) -> bool {
        let (width, height) = size;
        let copies = &local.copies;
        let active = copies.enabled
            && !copies.is_empty()
            && !chat.protected
            && !chat.left
            && !prefs.streamer;
        let key = active.then_some((
            chat.id,
            copies.generation,
            self.past.topic,
            self.browsing,
            h.end,
        ));
        let had = !self.past.cells.is_empty();
        let force = index_changed || key != self.past.key;
        let same_page = self.past.key.is_none_or(|(c, _, topic, browsing, end)| {
            c == chat.id && topic == self.past.topic && browsing == self.browsing && end == h.end
        });
        self.past.key = key;
        let mut count = std::mem::replace(&mut self.past.count, h.len());
        if !active {
            if had {
                self.past.cells.clear();
                self.past.groups.clear();
                self.invalidate();
            }
            return false;
        }
        if !force && h.revision == self.revision {
            return false;
        }
        let mut append =
            had && !force
                && !self.browsing
                && count > 0
                && count <= h.len()
                && h.structural_from(self.revision) == count
                && (count == h.len()
                    || (h[count].meta.album.is_none()
                        && self.ids.back().is_some_and(|&last| {
                            last > 0 && (h[count].id < 0 || h[count].id > last)
                        })))
                && self.past_edits(h, chat, local, prefs, count);
        if !append {
            let span = h.loaded_span();
            let cells = copies
                .iter()
                .filter(|entry| {
                    entry.chat == chat.id
                        && self
                            .past
                            .topic
                            .is_none_or(|topic| entry.topic == Some(topic))
                        && (h.end || span.is_some_and(|(lo, _)| entry.id >= lo))
                        && (!self.browsing || span.is_some_and(|(_, hi)| entry.id <= hi))
                        && h.position(entry.id).is_none()
                        && entry.visible(chat, local, prefs)
                })
                .map(|entry| (entry.id, Arc::clone(entry)))
                .collect::<BTreeMap<_, _>>();
            let changed = cells.len() != self.past.cells.len()
                || cells.iter().any(|(id, e)| {
                    self.past
                        .cells
                        .get(id)
                        .is_none_or(|old| !Arc::ptr_eq(e, old))
                });
            if !index_changed
                && same_page
                && let Some(base) = self.patch_deleted(h, &cells, count)
            {
                count = base;
                append = self.past_edits(h, chat, local, prefs, count);
            }
            if cells.is_empty() {
                self.past.groups.clear();
            }
            self.past.cells = cells;
            if self.past.cells.is_empty() {
                if had {
                    self.invalidate();
                }
                return false;
            }
            if !append
                && !changed
                && !index_changed
                && self.revision == h.revision
                && self.restore.is_none()
            {
                return false;
            }
        }
        let end = !self.browsing && self.scroll.at_end() && !self.ids.is_empty();
        let anchor = self.restore.take().or_else(|| self.anchor());
        let mut i = if append { count } else { 0 };
        if !append {
            self.visibility_revision = self.visibility_revision.wrapping_add(1);
            self.ids.clear();
            self.indices.clear();
            self.albums.clear();
            self.past.groups.clear();
            self.cache.clear();
            if index_changed {
                self.measured.clear()
            }
            for index in h.edits_since(self.revision) {
                if index < h.len() {
                    self.measured.remove(&h[index].id);
                }
            }
        }
        let retained = self.indices.len();
        let mut deleted = self.past.cells.keys().copied().peekable();
        while i < h.len() {
            let m = &h[i];
            if !append {
                while let Some(id) = deleted.next_if(|&id| m.id <= 0 || id < m.id) {
                    if let Some(group) = albums::Group::read(
                        &self.past.cells,
                        id,
                        &mut deleted,
                        (m.id > 0).then_some(m.id),
                    ) {
                        self.past.groups.insert(id, group);
                    }
                    self.ids.push_back(id);
                    self.indices.push_back(COPY);
                }
            }
            if local.accepts(m, chat.kind, prefs) {
                self.ids.push_back(m.id);
                self.indices.push_back(i);
                if m.meta.album.is_some()
                    && let Some(album) = Album::before_copy(
                        h,
                        i,
                        chat,
                        local,
                        prefs,
                        if append {
                            None
                        } else {
                            deleted.peek().copied()
                        },
                    )
                {
                    i += album.len();
                    self.albums.insert(m.id, album);
                    continue;
                }
            }
            i += 1;
        }
        if !append {
            while let Some(id) = deleted.next() {
                if let Some(group) = albums::Group::read(&self.past.cells, id, &mut deleted, None) {
                    self.past.groups.insert(id, group);
                }
                self.ids.push_back(id);
                self.indices.push_back(COPY)
            }
        }
        let heights = self.indices.range(retained..).map(|&n| {
            if n == COPY {
                HEIGHT
            } else {
                Self::estimate(&self.measured, &h[n], width)
            }
        });
        if append {
            for height in heights {
                self.rows.push(height)
            }
        } else {
            self.rows = crate::scroll::HistoryRows::from_heights(heights)
        }
        let offset = anchor.and_then(|(id, d)| self.find(id).map(|row| self.rows.start(row) + d));
        let shift = offset.map_or(0., |y| y - self.scroll.offset());
        self.scroll.resize_shifted(self.rows.total(), height, shift);
        if self.to_end || end && anchor.is_none() {
            self.scroll.jump(self.scroll.limit())
        }
        true
    }
    pub(super) fn copy_time(&self, row: usize) -> Option<i64> {
        self.past.cells.get(&self.ids[row]).map(|v| v.time)
    }
}

const INTERVAL: f32 = 0.5;
fn opacity(prefs: &Prefs, elapsed: Option<f32>) -> (f32, bool) {
    if !prefs.fade_deleted {
        return (1., false);
    }
    let target = prefs.copy_opacity();
    let Some(seconds) = elapsed.filter(|v| prefs.animate && *v < INTERVAL) else {
        return (target, false);
    };
    let left = (1. - seconds.max(0.) / INTERVAL).clamp(0., 1.);
    (target + (1. - target) * left.powi(3), true)
}

impl Viewport {
    pub(super) fn retained_reply(
        &self,
        m: &Message,
        chat: &Chat,
        prefs: &Prefs,
    ) -> Option<&CopyText> {
        if prefs.streamer
            || m.chat != chat.id
            || m.topic_parent(chat)
            || chat.left
            || chat.protected
            || m.meta
                .reply_extra
                .as_deref()
                .is_some_and(|x| !matches!(x.origin, ReplyOrigin::Here))
        {
            return None;
        }
        // Only entries already admitted to this viewport may be shown. In
        // particular a same-numbered post in a different forum thread is not it.
        let v = self.past.cells.get(&m.reply?)?;
        (v.chat == m.chat && (!chat.forum || v.topic == Some(m.forum_topic())))
            .then_some(v.as_ref())
    }
    pub(super) fn retained_sender(&self, row: usize) -> Option<(i64, ChatId)> {
        let v = self.past.cells.get(&self.ids[row])?;
        Some((v.time, v.sender))
    }
    /// Read through the currently displayed page only. Resolving the parent
    /// every paint keeps edits, filters and local erasures out of cached text.
    fn copy_parent(
        &self,
        layout: &Layout<'_>,
        entry: &CopyText,
    ) -> Option<(replies::Preview, Action)> {
        let prefs = layout.style.prefs;
        let chat = layout.style.chat;
        let id = entry.reply_to.filter(|&id| id > 0 && id < entry.id)?;
        if !layout.local.copies.enabled || !entry.available(chat, layout.local, prefs) {
            return None;
        }
        let row = self.find(id)?;
        if self.local_row(row) {
            let v = self.past.cells.get(&id)?;
            if v.topic != entry.topic || !v.visible(chat, layout.local, prefs) {
                return None;
            }
            return Some((replies::Preview::retained(v, prefs), Action::LocalCopy(id)));
        }
        // A referenced message may have disappeared or become sensitive since
        // the original reply arrived. Do not use external or embedded quotes.
        let m = &layout.history[layout.history.position(id)?];
        let topic = if chat.forum {
            Some(m.forum_topic())
        } else {
            m.thread
        };
        if entry.topic != topic
            || layout.history.deleted.contains(&id)
            || !CopyText::can_preview(m, chat)
            || layout
                .chats
                .get(&m.sender)
                .is_some_and(|c| c.kind == Kind::Bot)
            || !layout
                .local
                .accepts_text(m.chat, id, m.sender, &m.text, chat.kind, prefs)
        {
            return None;
        }
        Some((
            replies::Preview::live_text(m, chat, prefs),
            Action::Jump(id),
        ))
    }
    pub(super) fn copy_bubble(&self, layout: &Layout<'_>, row: usize) -> Option<Bubble> {
        let first = self.ids[row];
        let entry = self.past.lead(first)?;
        let style = layout.style;
        let prefs = style.prefs;
        let t = style.t;
        let inner = (style.width - 28.).max(96.);
        let preceding = row.checked_sub(1).and_then(|prev| {
            if self.local_row(prev) {
                self.retained_sender(prev)
                    .map(|(stamp, id)| (stamp, Some(id)))
            } else {
                self.row(layout.history, prev)
                    .1
                    .last()
                    .map(|m| (m.time, (!m.outgoing && !m.service).then_some(m.sender)))
            }
        });
        let same_day = preceding.is_some_and(|(stamp, _)| {
            local_time(stamp).date_naive() == local_time(entry.time).date_naive()
        });
        let grouped = same_day
            && preceding.is_some_and(|(stamp, sender)| {
                sender == Some(entry.sender) && entry.time.abs_diff(stamp) < 220
            });
        let date = (!same_day).then(|| day_label(entry.time, layout.now));
        let top = if !same_day {
            45.
        } else if grouped {
            3.
        } else {
            10.
        };
        let author = !grouped && style.chat.kind == Kind::Group && !entry.author.is_empty();
        let mut text_y = if author { 31. } else { 10. };
        if entry.reply_to.is_some() {
            text_y += replies::Preview::row_height(prefs) + 6.;
        }
        let mut media_y = text_y;
        let album_width = inner.min(422.);
        let grid = self
            .past
            .groups
            .get(&first)
            .map(|g| g.layout(&self.past.cells, album_width));
        let media_size = entry.attachment.map_or(Vec2::ZERO, |kind| {
            if let Some(ref grid) = grid {
                return vec2(album_width, grid.height);
            }
            let mut tile = bubble::inline_size(inner, &kind.kind(), entry.image_aspect);
            if layout.copy_images.get(entry).is_none() {
                tile.y = 57.;
            }
            tile
        });
        let caption = !entry.body.trim().is_empty();
        if entry.attachment.is_some() {
            text_y += media_size.y + 7.;
        }
        let mut job = rich::copy_job(entry, inner, prefs, t);
        let mut large_emoji = false;
        if prefs.large_emoji
            && entry.attachment.is_none()
            && let Some(size) = crate::ui::emoji::large_size(&job.text, inner, prefs.font_size)
        {
            for s in &mut job.sections {
                s.format.font_id.size = size;
                s.format.line_height = Some((size * 1.28).ceil());
                s.format.extra_letter_spacing = 0.;
            }
            large_emoji = true;
        }
        let g = layout.p.layout_job(job);
        let time = time_label(entry.time, prefs.seconds);
        let clock = layout
            .p
            .layout_no_wrap(time.clone(), normal(11.), t.dim)
            .size()
            .x;
        let deleted_mark =
            copies::DeletedMark::layout(layout.p, &prefs.deleted_mark, inner - clock);
        let time_width = clock + deleted_mark.width();
        let mut w = g.size().x.max(43.).max(media_size.x);
        if entry.reply_to.is_some() {
            w = w.max(222.);
        }
        if author {
            w = w.max(
                layout
                    .p
                    .layout_no_wrap(entry.author.clone(), bold(13.5), t.accent)
                    .size()
                    .x,
            );
        }
        let mut y = text_y + if caption { g.size().y } else { 11. };
        let last = g.rows.last().map_or(0., |row| row.size.x);
        let inline = last + time_width + 14.;
        if caption && entry.caption_above && entry.attachment.is_some() {
            text_y = media_y;
            media_y = text_y + g.size().y + 7.;
            y += 21.;
        } else if large_emoji {
            y += 24.;
        } else if inline > inner || inline > w + 90. && last > 180. {
            y += 16.;
        } else {
            w = w.max(inline);
        }
        let size = vec2(w.min(inner).max(time_width.min(inner)) + 28., y + 10.);
        Some(Bubble {
            height: top + size.y + 2.,
            size,
            top,
            date,
            grouped,
            author,
            text_y,
            media_size,
            grid,
            media_y,
            large_emoji,
            text: caption.then_some(g),
            time,
            time_width,
            deleted_mark,
            ..Default::default()
        })
    }

    pub(super) fn paint_copy(
        &self,
        ui: &Ui,
        layout: &Layout<'_>,
        row: usize,
        track: Rect,
        y: f32,
        enabled: bool,
    ) -> Option<Action> {
        let first = self.ids[row];
        let e = self.past.lead(first)?;
        let group = self.past.groups.get(&first);
        let b = self.cache.get(&first)?;
        let style = layout.style;
        let t = style.t;
        if let Some(label) = &b.date {
            bubble::date_badge(layout.p, pos2(track.center().x, y + 23.), label, t);
        }
        let rect = Rect::from_min_size(pos2(track.left(), y + b.top), b.size);
        if !layout.p.clip_rect().intersects(rect) {
            return None;
        }
        let res = enabled.then(|| {
            hit(
                ui,
                ("retained", e.chat, first),
                rect.intersect(layout.p.clip_rect()),
            )
            .on_hover_cursor(CursorIcon::PointingHand)
        });
        let (alpha_factor, animating) = opacity(
            style.prefs,
            e.fade_started
                .filter(|_| group.is_none())
                .map(|v| v.elapsed().as_secs_f32()),
        );
        if animating {
            ui.ctx().request_repaint();
        }
        #[cfg(test)]
        ui.ctx().data_mut(|d| {
            d.insert_temp(
                Id::unique(("copy-stamp", e.chat, e.id)),
                (b.deleted_mark.width(), b.time_width, rect.width()),
            );
            d.insert_temp(
                Id::unique(("local-copy-rect", e.chat, e.id)),
                (rect, alpha_factor),
            )
        });
        let mut faded = layout.p.clone();
        faded.multiply_opacity(alpha_factor);
        let p = &faded;
        let standalone = matches!(e.attachment, Some(CopyKind::Round | CopyKind::Sticker))
            && b.text.is_none()
            && layout.copy_images.get(e).is_some();
        let isolated = (b.large_emoji || standalone) && !b.author && e.reply_to.is_none();
        style.background(p, rect, b, false, isolated);
        let mut tile_focus = None;
        if let Some((target, at)) = self
            .focus
            .filter(|(id, _)| *id == e.id || group.is_some_and(|g| g.ids.contains(id)))
        {
            let a = if style.prefs.animate {
                (1. - at.elapsed().as_secs_f32() / 1.2).clamp(0., 1.)
            } else {
                1.
            };
            let stroke = Stroke::new(2., alpha(t.accent, (a * 230.) as u8));
            if group.is_some() {
                tile_focus = Some((target, stroke));
            }
            layout.p.rect_stroke(
                rect.expand(1.),
                style.prefs.bubble_radius.min(20),
                stroke,
                StrokeKind::Inside,
            );
        }
        let x = rect.left() + 14.;
        if b.author {
            line(
                p,
                pos2(x, rect.top() + 18.),
                rect.width() - 28.,
                &e.author,
                bold(13.5),
                t.accent,
            );
        }
        let mut hint = "Удалено · Нажмите, чтобы открыть локальную копию";
        let mut parent_action = None;
        if e.reply_to.is_some() {
            let height = replies::Preview::row_height(style.prefs);
            let area = xy(
                x - 4.,
                rect.top() + b.media_y.min(b.text_y) - height - 6.,
                rect.width() - 20.,
                height,
            );
            if let Some((card, action)) = self.copy_parent(layout, e) {
                card.local_card(p, area, t, style.prefs);
                #[cfg(test)]
                ui.ctx().data_mut(|d| {
                    d.insert_temp(
                        Id::unique(("copy-parent", e.chat, e.id)),
                        (area, card.body.clone()),
                    )
                });
                if let Some(response) = &res {
                    if response.hovered() && ui.rect_contains_pointer(area) {
                        hint = if matches!(action, Action::LocalCopy(_)) {
                            "Открыть исходную копию"
                        } else {
                            "Перейти к сообщению"
                        };
                    }
                    if bubble::clicked_region(response, area) {
                        parent_action = Some(action);
                    }
                }
            } else {
                replies::Preview::hidden("Оригинал недоступен").local_card(p, area, t, style.prefs);
            }
        }
        let mut open = e.id;
        if e.attachment.is_some() {
            let media = Rect::from_min_size(pos2(x, rect.top() + b.media_y), b.media_size);
            let tiles = group.map_or(std::slice::from_ref(&e.id), |g| g.ids.as_ref());
            for (i, &id) in tiles.iter().enumerate() {
                let item = self.past.cells.get(&id)?;
                let kind = item.attachment?;
                let image = layout.copy_images.get(item);
                let area = if let Some(g) = &b.grid {
                    let tile = g.cells.get(i)?.translate(media.min.to_vec2());
                    copies::media::album_tile(p, tile, kind, image, t);
                    if let Some((_, stroke)) = tile_focus.filter(|(target, _)| *target == id) {
                        layout.p.rect_stroke(tile, 6, stroke, StrokeKind::Inside);
                    }
                    tile
                } else {
                    copies::media::paint(p, media, kind, image, t);
                    media
                };
                if ui.rect_contains_pointer(area) {
                    hint = if image.is_some() {
                        "Открыть локальную миниатюру"
                    } else {
                        "Тип вложения · Оригинал не сохранён"
                    };
                }
                if res
                    .as_ref()
                    .is_some_and(|response| bubble::clicked_region(response, area))
                {
                    open = id;
                }
                #[cfg(test)]
                ui.ctx().data_mut(|d| {
                    d.insert_temp(
                        Id::unique(("copy-attachment", item.chat, id)),
                        (area, image.is_some()),
                    );
                    d.insert_temp(
                        Id::unique(("local-copy-rect", item.chat, id)),
                        (rect, alpha_factor),
                    );
                });
            }
        }
        if let Some(g) = &b.text {
            p.galley(pos2(x, rect.top() + b.text_y), Arc::clone(g), t.text);
        }
        let stamp = rect.right_bottom() - vec2(13., 18.);
        if isolated {
            p.rect_filled(
                centered(
                    stamp - vec2(b.time_width * 0.5, 0.),
                    b.time_width + 14.,
                    20.,
                ),
                10,
                alpha(rgb(0x10192a), if t.dark { 150 } else { 107 }),
            );
        }
        let color = if isolated { Color32::WHITE } else { t.dim };
        let start = pos2((stamp.x - b.time_width).max(x), stamp.y);
        b.deleted_mark
            .paint(p, start, if isolated { color } else { t.red });
        let offset = b.deleted_mark.width();
        line(
            p,
            start + vec2(offset, 0.),
            b.time_width - offset + 1.,
            &b.time,
            normal(11.),
            color,
        );
        let clicked = res?.on_hover_text(hint).clicked();
        parent_action.or_else(|| clicked.then_some(Action::LocalCopy(open)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deleted_bubble_fades_for_half_a_second_and_old_copies_stay_dim() {
        let mut p = Prefs::default();
        assert_eq!(opacity(&p, Some(0.)), (1., true));
        assert!((opacity(&p, Some(0.25)).0 - 0.7375).abs() < 0.0001);
        assert_eq!(opacity(&p, Some(0.5)), (0.7, false));
        assert_eq!(opacity(&p, None), (0.7, false));
        p.animate = false;
        assert_eq!(opacity(&p, Some(0.)), (0.7, false));
        p.deleted_opacity = 45;
        assert_eq!(opacity(&p, None), (0.45, false));
        p.animate = true;
        assert_eq!(opacity(&p, Some(0.5)), (0.45, false));
        assert!((opacity(&p, Some(0.25)).0 - 0.51875).abs() < 0.0001);
        p.fade_deleted = false;
        assert_eq!(opacity(&p, None), (1., false));
        assert_eq!(opacity(&p, Some(0.2)), (1., false));
    }
    fn msg(id: MsgId) -> Message {
        Message {
            chat: 101,
            sender: 16,
            id,
            time: 11000 + id as i64,
            text: format!("Текст {id}"),
            ..Default::default()
        }
    }
    fn chat() -> Chat {
        Chat {
            id: 101,
            ..Default::default()
        }
    }
    fn insert(l: &mut Local, id: MsgId) {
        l.copies.enabled = true;
        assert!(
            l.copies
                .record(CopyText::from_message(&msg(id), &chat(), 20000).unwrap())
        );
    }
    fn sync(v: &mut Viewport, h: &History, l: &Local) {
        v.sync(h, &chat(), l, &Prefs::default(), 440., 500.);
        assert_eq!(v.rows.len(), v.ids.len());
        assert_eq!(v.indices.len(), v.ids.len());
        for (row, &id) in v.ids.iter().enumerate() {
            if v.local_row(row) {
                assert_eq!(v.past.cells[&id].body, format!("Текст {id}"));
                assert!(h.position(id).is_none());
            } else {
                assert_eq!(h[v.indices[row]].id, id);
            }
            assert_eq!(v.find(id), Some(row));
        }
    }
    #[test]
    fn local_replies_check_forum_scope_current_visibility_and_reply_origin() {
        let mut history = History::default();
        history.page(vec![msg(9), msg(18)], false, 0);
        let c = Chat {
            kind: Kind::Group,
            forum: true,
            ..chat()
        };
        let mut local = Local::default();
        local.copies.enabled = true;
        let original = Message {
            thread: Some(4),
            ..msg(12)
        };
        local
            .copies
            .record(CopyText::from_message(&original, &c, 999999).unwrap());
        let mut view = Viewport::default();
        let p = Prefs::default();
        let reply = Message {
            thread: Some(4),
            reply: Some(12),
            ..msg(18)
        };
        view.sync(&history, &c, &local, &p, 320., 400.);
        assert_eq!(view.retained_reply(&reply, &c, &p).unwrap().id, 12);
        for wrong in [
            Message {
                thread: Some(1),
                ..reply.clone()
            },
            Message {
                chat: 201,
                ..reply.clone()
            },
            Message {
                meta: MessageFields {
                    reply_extra: Some(
                        ReplyExtra {
                            origin: ReplyOrigin::Unavailable,
                            quote: None,
                        }
                        .into(),
                    ),
                    ..Default::default()
                }
                .into(),
                ..reply.clone()
            },
            Message {
                meta: MessageFields {
                    reply_extra: Some(
                        ReplyExtra {
                            origin: ReplyOrigin::Other {
                                chat: 201,
                                id: Some(12),
                                author: 16,
                                name: "Другой чат".into(),
                            },
                            quote: None,
                        }
                        .into(),
                    ),
                    ..Default::default()
                }
                .into(),
                ..reply.clone()
            },
        ] {
            assert!(view.retained_reply(&wrong, &c, &p).is_none());
        }
        assert!(
            view.retained_reply(
                &reply,
                &c,
                &Prefs {
                    streamer: true,
                    ..p.clone()
                }
            )
            .is_none()
        );
        local.ignored.insert(16);
        view.invalidate();
        view.sync(&history, &c, &local, &p, 320., 400.);
        assert!(view.retained_reply(&reply, &c, &p).is_none());
    }
    #[test]
    fn show_copy_in_chat_keeps_a_cloud_anchor_on_a_live_neighbor_and_never_crosses_topics() {
        let mut h = History::default();
        h.page((1..=60).map(msg).collect(), false, 0);
        let mut l = Local::default();
        let mut view = Viewport::default();
        for i in 16..=19 {
            insert(&mut l, i);
        }
        h.remove(&[16, 17, 18, 19]);
        sync(&mut view, &h, &l);
        let row = view.find(18).unwrap();
        view.scroll.jump(view.rows.start(row) + 7.);
        assert_eq!(view.top_visible(), Some((18, 7.)));
        let (id, delta) = view.history_anchor(true).unwrap();
        assert_eq!(id, 20);
        assert!(delta < 0.);
        assert_eq!(
            view.rows.start(view.find(id).unwrap()) + delta,
            view.scroll.offset()
        );
        view.request_copy(101, None, 18);
        view.past.topic = Some(5);
        assert!(view.take_copy(101).is_none());
        view.past.topic = None;
        assert!(view.take_copy(101).is_none());
        view.request_copy(101, None, 18);
        assert_eq!(view.take_copy(101), Some(18));
        assert!(view.jump.is_none());
    }
    #[test]
    fn copies_preserve_virtual_order_anchors_and_fast_live_tail() {
        let mut history = History::default();
        history.page((251..=620).map(msg).collect(), false, 0);
        let mut local = Local::default();
        let mut view = Viewport::default();
        sync(&mut view, &history, &local);
        view.scroll.jump(5000.);
        let anchor = view.anchor();
        for id in [123, 272, 449, 619, 620] {
            insert(&mut local, id)
        }
        history.remove(&[272, 449, 619, 620]);
        sync(&mut view, &history, &local);
        assert_eq!(view.anchor(), anchor);
        assert!(view.ids.iter().copied().eq(251..=620));
        let cached = Arc::new(Bubble::default());
        view.cache.insert(300, Arc::clone(&cached));
        for id in 621..=623 {
            history.upsert(msg(id));
            history.update(262, |m| m.views = Some(id));
            sync(&mut view, &history, &local);
            assert!(Arc::ptr_eq(&cached, &view.cache[&300]));
        }
        history.page((1..=250).filter(|i| *i != 123).map(msg).collect(), true, 0);
        sync(&mut view, &history, &local);
        assert!(view.ids.iter().copied().eq(1..=623));
        assert_eq!(view.anchor(), anchor);
        history.remove(&[81, 268, 369]);
        history.update(315, |m| m.text = "Правка".into());
        sync(&mut view, &history, &local);
        assert_eq!(view.anchor(), anchor);
        assert!(local.copies.erase(None, None));
        sync(&mut view, &history, &local);
        assert!(view.ids.iter().copied().eq(history.iter().map(|m| m.id)));
        history.remove(&[7, 292]);
        sync(&mut view, &history, &local);
    }

    #[test]
    fn sparse_removals_and_copy_eviction_match_a_fresh_index_with_filters() {
        let mut h = History::default();
        h.page((1..=4000).map(msg).collect(), true, 0);
        let mut l = Local::default();
        for id in (1..=4000).step_by(17) {
            l.hidden.insert((101, id));
        }
        let mut v = Viewport::default();
        sync(&mut v, &h, &l);
        v.scroll.jump(v.rows.start(v.find(1356).unwrap()) + 9.);
        let cached = Arc::new(Bubble::default());
        v.cache.insert(1356, cached.clone());
        let anchor = v.anchor();
        for batch in 0..16 {
            let ids: Vec<i32> = (0..100)
                .map(|offset| 1 + offset * 40 + batch)
                .filter(|&id| id != 1356)
                .collect();
            for &id in &ids {
                if id % 3 != 0 && !l.hidden.contains(&(101, id)) {
                    insert(&mut l, id);
                }
            }
            h.remove(&ids);
            h.upsert(msg(4001 + batch));
            h.update(1000, |m| m.views = Some(batch));
            sync(&mut v, &h, &l);
            assert!(Arc::ptr_eq(&cached, &v.cache[&1356]));
            assert_eq!(v.anchor(), anchor);
            let mut fresh = Viewport::default();
            sync(&mut fresh, &h, &l);
            assert_eq!(fresh.ids, v.ids);
            assert_eq!(fresh.indices, v.indices);
            assert_eq!(fresh.rows.total(), v.rows.total());
        }
        assert_eq!(v.past.cells.len(), 512);
    }

    #[test]
    fn historical_window_keeps_its_deleted_edges_and_no_offscreen_copies() {
        let mut h = History::default();
        h.page(vec![msg(20), msg(25), msg(30)], false, 0);
        let mut local = Local::default();
        for id in [10, 23, 40] {
            insert(&mut local, id);
        }
        let mut view = Viewport {
            browsing: true,
            ..Default::default()
        };
        sync(&mut view, &h, &local);
        assert_eq!(Vec::from(view.ids.clone()), [20, 23, 25, 30]);
        h.remove(&[10, 20, 30, 40]);
        for id in [20, 30] {
            insert(&mut local, id);
        }
        sync(&mut view, &h, &local);
        assert_eq!(Vec::from(view.ids.clone()), [20, 23, 25, 30]);
        h.remove(&[25]);
        insert(&mut local, 25);
        sync(&mut view, &h, &local);
        assert_eq!(Vec::from(view.ids.clone()), [20, 23, 25, 30]);
        assert!(view.indices.iter().all(|&i| i == COPY));
        let mut rebuilt = Viewport {
            browsing: true,
            ..Default::default()
        };
        sync(&mut rebuilt, &h, &local);
        assert_eq!(view.ids, rebuilt.ids);
    }
    #[test]
    fn hidden_streamer_topic_and_lookback_do_not_leak_retained_text() {
        let mut h = History::default();
        h.page(vec![msg(10), msg(13), msg(16)], false, 0);
        let group = Chat {
            id: 101,
            kind: Kind::Group,
            forum: true,
            ..Default::default()
        };
        let mut l = Local::default();
        l.copies.enabled = true;
        for (id, top) in [(4, 2), (11, 2), (12, 8), (13, 8), (15, 2), (17, 2)] {
            let m = Message {
                thread: Some(top),
                ..msg(id)
            };
            l.copies
                .record(CopyText::from_message(&m, &group, 20000).unwrap());
        }
        let mut v = Viewport::default();
        v.past.topic = Some(2);
        let p = Prefs::default();
        v.sync(&h, &group, &l, &p, 420., 320.);
        assert!(v.ids.iter().copied().eq([10, 11, 13, 15, 16, 17]));
        v.browsing = true;
        v.sync(&h, &group, &l, &p, 420., 320.);
        assert!(v.ids.iter().copied().eq([10, 11, 13, 15, 16]));
        v.past.topic = Some(8);
        v.sync(&h, &group, &l, &p, 420., 320.);
        assert!(v.ids.iter().copied().eq([10, 12, 13, 16]));
        let muted = Prefs {
            streamer: true,
            ..Default::default()
        };
        v.sync(&h, &group, &l, &muted, 420., 320.);
        assert!(v.past.cells.is_empty());
        assert!(v.ids.iter().copied().eq([10, 13, 16]));
        l.hidden.insert((101, 12));
        v.sync(&h, &group, &l, &p, 420., 320.);
        assert!(v.past.cells.is_empty());
        l.hidden.clear();
        v.invalidate();
        v.sync(&h, &group, &l, &p, 420., 320.);
        assert_eq!(v.past.cells.len(), 1);
        l.copies.enabled = false;
        v.sync(&h, &group, &l, &p, 420., 320.);
        assert!(v.past.cells.is_empty());
        assert!(v.ids.iter().copied().eq([10, 13, 16]));
    }
}
