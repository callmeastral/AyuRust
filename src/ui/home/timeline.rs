use super::sidebar::menu_item;
use super::*;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

mod album;
mod bubble;
use album::Album;
pub(super) use album::removed_tile_order;
mod interactions;
mod language;
mod past;
mod peek;
mod removals;
use bubble::{Bubble, Layout, Style};
use interactions::Action;

const JUMP_DISTANCE: f64 = 110.;

/// Size bubbles separately from the visible scroll position. The same width
/// is used with and without navigation, avoiding text reflow as unread
/// counters arrive or the jump button fades out at the end of a long chat.
fn message_track(area: Rect, navigation: bool) -> Rect {
    let margin = (area.width() * 0.035).clamp(13., 37.);
    let width = (area.width() - 2. * margin).clamp(100., 1180.);
    let mut rect = centered(area.center(), width, area.height());
    if navigation {
        // The floating button extends 57 points inward. Leave a small gap
        // for the outline and use existing whitespace on ultrawide windows.
        rect.max.x = rect.right().min(area.right() - 64.).max(rect.left() + 100.);
    }
    rect
}

fn bubble_width(area: Rect, fraction: f32) -> f32 {
    (message_track(area, false).width() * fraction)
        .max(160.)
        .min(message_track(area, true).width())
}

/// Match the final visible album against the current history at paint time.
/// This keeps removed/expired captions out of the sidebar without copying
/// text or a reverse album index into every dialog.
pub(super) fn album_line(
    h: &History,
    chat: &Chat,
    local: &Local,
    prefs: &Prefs,
    now: i64,
) -> Option<String> {
    let mut tail = h
        .iter()
        .rev()
        .take(22)
        .skip_while(|m| m.meta.pending.is_some());
    let first = tail.next()?;
    let album = first.meta.album?;
    if first.id != chat.last_id
        || first.chat != chat.id
        || first.media.spoiler
        || !first.text.is_empty()
    {
        return None;
    }
    let mut items = album::Members::new();
    items.push(first);
    items.extend(
        tail.take(album::LIMIT - 1)
            .take_while(|m| m.meta.album == Some(album)),
    );
    if items.len() < 2 || items.iter().any(|m| m.expires.is_some_and(|t| t <= now)) {
        return None;
    }
    items.reverse();
    let row = Album::read(&items, chat, local, prefs)?;
    if row.len() != items.len() {
        return None;
    }
    let lead = items[row.lead()];
    Some(if lead.text.is_empty() {
        format!("Альбом · {}", row.len())
    } else {
        lead.preview()
    })
}

struct RowContent<'a> {
    items: &'a [&'a Message],
    selected: &'a HashSet<MsgId>,
    revisions: &'a Revisions,
    view: &'a mut Viewport,
}

struct RowPaint<'a> {
    colors: &'a accents::State,
    chats: &'a HashMap<ChatId, Chat>,
    audio: &'a audio::Sound,
    p: &'a Painter,
    images: &'a mut Pictures,
    track: Rect,
    y: f32,
    highlight: f32,
}

#[derive(Default)]
pub(super) struct Viewport {
    pub scroll: Scroll,
    pub to_end: bool,
    pub restore: Option<(MsgId, f64)>,
    pub jump: Option<MsgId>,
    pub jump_offset: Option<f64>,
    pub(super) start_unread: bool,
    pub(super) marker: Option<MsgId>,
    pub(super) locating: Option<(Ticket, crate::telegram::Origin)>,
    pub(super) retry: Option<crate::telegram::Origin>,
    browsing: bool,
    rows: crate::scroll::HistoryRows,
    indices: VecDeque<usize>,
    past: past::Past,
    ids: VecDeque<MsgId>,
    albums: HashMap<MsgId, Album>,
    cache: HashMap<MsgId, Arc<Bubble>>,
    measured: HashMap<MsgId, f32>,
    words: HashMap<MsgId, language::Layer>,
    word_counter: u64,
    peek: peek::Peek,
    pub(super) visibility_revision: u64,
    index_key: Option<(ChatId, Kind, bool, bool)>,
    visual_signature: u64,
    ink: Option<(Color32, Color32, Color32)>,
    pixels_per_point: f32,
    last_second: i64,
    calendar: Option<(chrono::NaiveDate, i32)>,
    revision: u64,
    focus: Option<(MsgId, Instant)>,
    pub(super) revealed: HashSet<MsgId>,
    benchmark_tick: i32,
    drag: Option<(MsgId, usize, usize)>,
    selection: Option<String>,
    range_start: Option<MsgId>,
    range_base: HashSet<MsgId>,
}
impl Viewport {
    pub(super) fn set_ink(&mut self, t: Theme) {
        let next = (t.accent, t.outgoing, t.incoming);
        if self.ink.replace(next).is_some_and(|prev| prev != next) {
            self.clear_layouts();
        }
    }
    pub(super) fn invalidate(&mut self) {
        self.index_key = None;
        self.clear_layouts();
    }
    pub(super) fn clear_layouts(&mut self) {
        self.cache.clear();
        self.measured.clear();
    }
    fn environment(&mut self, pixels_per_point: f32, now: i64) {
        // Galleys refer to a scale-specific glyph atlas. Date labels also
        // become stale when the local day or UTC offset changes.
        if self.pixels_per_point != pixels_per_point {
            self.pixels_per_point = pixels_per_point;
            self.clear_layouts();
        }
        if self.last_second != now {
            self.last_second = now;
            let local = local_time(now);
            let key = (local.date_naive(), local.offset().local_minus_utc());
            if self.calendar.replace(key) != Some(key) {
                self.cache.clear();
            }
        }
    }
    pub(super) fn anchor(&self) -> Option<(MsgId, f64)> {
        if self.scroll.at_end() {
            return None;
        }
        self.top_visible()
    }
    // A cloud bookmark needs a live message. A retained row may be the first
    // visible one, so preserve the signed offset to its closest live neighbor.
    pub(super) fn history_anchor(&self, include_end: bool) -> Option<(MsgId, f64)> {
        if self.ids.is_empty() || !include_end && self.scroll.at_end() {
            return None;
        }
        let y = self.scroll.offset();
        let top = self.rows.row_at(y);
        if !self.local_row(top) {
            return self.top_visible();
        }
        let live = |&i: &usize| self.ids[i] > 0 && !self.local_row(i);
        let above = (0..top).rev().find(live);
        let below = ((top + 1)..self.ids.len()).find(live);
        [above, below]
            .into_iter()
            .flatten()
            .map(|i| (self.ids[i], y - self.rows.start(i)))
            .min_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
    }
    pub(super) fn top_visible(&self) -> Option<(MsgId, f64)> {
        if self.ids.is_empty() {
            return None;
        }
        let i = self.rows.row_at(self.scroll.offset());
        self.ids
            .get(i)
            .map(|&id| (id, self.scroll.offset() - self.rows.start(i)))
    }
    pub(super) fn discard_reply_sources(&mut self, chat: ChatId, ids: &[MsgId]) {
        self.cache.retain(|_, b| {
            b.reply
                .as_ref()
                .and_then(|v| v.target)
                .is_none_or(|(c, id)| c != chat || !ids.contains(&id))
        });
    }
    pub(super) fn removed(&mut self, ids: &[MsgId]) {
        if self.range_start.is_some_and(|id| ids.contains(&id)) {
            self.range_start = None;
        }
        if !self.range_base.is_empty() {
            self.range_base.retain(|id| !ids.contains(id));
        }
        if self.marker.is_some_and(|id| ids.contains(&id)) {
            self.marker = None;
        }
        if self.jump.is_some_and(|id| ids.contains(&id)) {
            self.jump = None;
        }
        if self.drag.is_some_and(|(id, ..)| ids.contains(&id)) {
            self.drag = None;
        }
        self.selection = None;
        for id in ids {
            self.words.remove(id);
            self.revealed.remove(id);
            self.measured.remove(id);
            self.cache.remove(id);
        }
    }
    // An album occupies one virtual row. Only albums need an auxiliary
    // entry, so ordinary conversations keep their flat, sorted ID index.
    fn row<'a>(&self, h: &'a History, i: usize) -> (usize, album::Members<'a>) {
        let first = self.indices[i];
        let album = self.albums.get(&self.ids[i]);
        let n = album.map_or(1, Album::len);
        (album.map_or(0, Album::lead), h.range(first, n).collect())
    }
    fn rewind(&self, h: &History, first: usize) -> usize {
        if first == 0 || first > h.len() {
            return first;
        }
        let keep = self.indices.partition_point(|&index| index < first);
        if keep == 0 {
            return first;
        }
        let pos = self.indices[keep - 1];
        if pos + self.albums.get(&self.ids[keep - 1]).map_or(1, Album::len) > first
            || first < h.len()
                && h[first].meta.album.is_some()
                && h[pos].meta.album == h[first].meta.album
        {
            return pos;
        }
        first
    }
    fn refresh_edits(
        &mut self,
        h: &History,
        chat: &Chat,
        local: &Local,
        prefs: &Prefs,
        mut first: usize,
    ) -> usize {
        if first == 0 {
            return 0;
        }
        for i in h.edits_since(self.revision) {
            if i >= first {
                continue;
            }
            let msg = &h[i];
            if self
                .drag
                .is_some_and(|(id, ..)| id == msg.id && !msg.can_export())
            {
                self.drag = None;
                self.selection = None;
            }
            let at = self.indices.partition_point(|&index| index <= i);
            let row = at.checked_sub(1).filter(|&row| {
                self.indices[row] == i
                    || self
                        .albums
                        .get(&self.ids[row])
                        .is_some_and(|g| g.contains(msg.id))
            });
            if row.is_some() != local.accepts(msg, chat.kind, prefs) {
                first = self.rewind(h, i);
                continue;
            }
            if let Some(row) = row {
                let index = self.indices[row];
                let key = self.ids[row];
                let album = self.albums.get(&key);
                if album.is_some() || msg.meta.album.is_some() {
                    if row > 0 {
                        let prev = self.indices[row - 1];
                        if h[prev].meta.album.is_some()
                            && h[prev].meta.album == h[index].meta.album
                            && Album::from_index(h, prev, chat, local, prefs).as_ref()
                                != self.albums.get(&self.ids[row - 1])
                        {
                            first = prev;
                            continue;
                        }
                    }
                    let new = Album::from_index(h, index, chat, local, prefs);
                    if new.as_ref() != album {
                        first = self.rewind(h, index);
                        continue;
                    }
                }
                self.cache.remove(&key);
                // Sender and date group boundaries can move with the edit.
                if let Some(next) = self.ids.get(row + 1) {
                    self.cache.remove(next);
                }
            }
            self.cache.retain(|_, bubble| bubble.source != Some(msg.id));
        }
        first
    }
    fn estimate(measured: &HashMap<MsgId, f32>, m: &Message, width: f32) -> f32 {
        if let Some(&height) = measured.get(&m.id) {
            return height;
        }
        let lines = (m.text.len() as f32 / (width.max(180.) * 0.125))
            .floor()
            .min(80.);
        50. + lines * 18.
            + if m.media.kind == MediaKind::Photo {
                170.
            } else if m.media.kind == MediaKind::None {
                0.
            } else {
                60.
            }
    }
    fn prepend(
        &mut self,
        h: &History,
        chat: &Chat,
        local: &Local,
        prefs: &Prefs,
        width: f32,
        count: usize,
    ) {
        // The first old row may acquire a previous sender, date or album
        // sibling. Rebuild only that boundary, retaining layouts elsewhere.
        if let Some(&first) = self.ids.front() {
            self.cache.remove(&first);
        }
        // Replies to unloaded sources may now have text, a hidden sender
        // or an expiring attachment in the newly prepended page.
        self.cache.retain(|_, b| {
            b.source
                .is_none_or(|id| h.position(id).is_none_or(|i| i >= count))
        });
        for index in &mut self.indices {
            *index += count;
        }
        let mut i = 0;
        let mut rows = Vec::with_capacity(count);
        let mut end = count;
        while i < end {
            let m = &h[i];
            let mut n = 1;
            if local.accepts(m, chat.kind, prefs) {
                rows.push((i, m.id, Self::estimate(&self.measured, m, width)));
                if m.meta.album.is_some()
                    && let Some(album) = Album::from_index(h, i, chat, local, prefs)
                {
                    n = album.len();
                    self.albums.insert(m.id, album);
                }
            }
            i += n;
            // Including the start of an old album may leave some of its
            // members outside the new row (for instance, two captions).
            // Regroup those members too, up to the next unchanged boundary.
            while self.indices.front().is_some_and(|&index| index < i) {
                let index = self.indices.pop_front().unwrap();
                let id = self.ids.pop_front().unwrap();
                let extent = self.albums.remove(&id).map_or(1, |v| v.len());
                self.rows.pop_front();
                self.cache.remove(&id);
                end = end.max((index + extent).min(h.len()));
            }
        }
        for (index, id, estimate) in rows.into_iter().rev() {
            self.indices.push_front(index);
            self.ids.push_front(id);
            self.rows.push_front(estimate);
        }
        if i > count
            && let Some(id) = self.ids.get(self.indices.partition_point(|&v| v < i))
        {
            self.cache.remove(id);
        }
    }
    fn sync(
        &mut self,
        h: &History,
        chat: &Chat,
        local: &Local,
        prefs: &Prefs,
        width: f32,
        height: f64,
    ) {
        self.check_layers(h, chat, local, prefs);
        // Only visibility and grouping affect the mapping of messages to rows.
        // Local hide / ignore / keyword edits explicitly invalidate this key.
        let index_key = Some((
            chat.id,
            chat.kind,
            prefs.filters_enabled,
            prefs.filter_private,
        ));
        let mut hash = std::hash::DefaultHasher::new();
        (self.marker, width.round() as i32).hash(&mut hash);
        let colors = local
            .styles
            .get(&chat.id)
            .copied()
            .unwrap_or_else(|| prefs.style());
        (colors.palette, colors.accent, colors.tint).hash(&mut hash);
        (
            prefs.dark,
            prefs.accent,
            prefs.streamer,
            prefs.seconds,
            (prefs.filter_zalgo, prefs.large_emoji, prefs.system_emoji),
            prefs.show_reactions,
            prefs.font_size.to_bits(),
            &prefs.lettering,
            (prefs.edited_mark.as_str(), prefs.deleted_mark.as_str()),
            prefs.reply_style,
            prefs.info_icons,
        )
            .hash(&mut hash);
        let visual = hash.finish();
        if self.visual_signature != visual {
            self.visual_signature = visual;
            // Keep old heights as estimates. Measure only the viewport and
            // overscan, adjusting the scroll anchor as those heights change.
            self.clear_layouts();
        }
        if self.sync_copies(
            h,
            chat,
            local,
            prefs,
            (width, height),
            self.index_key != index_key,
        ) {
            self.index_key = index_key;
            self.revision = h.revision;
            return;
        }
        if self.index_key != index_key || self.revision != h.revision {
            let end = !self.browsing && self.scroll.at_end() && !self.ids.is_empty();
            let mut anchor = self.restore.take().or_else(|| self.anchor());
            let first = if self.index_key != index_key {
                self.visibility_revision = self.visibility_revision.wrapping_add(1);
                self.clear_layouts();
                0
            } else {
                self.apply_removals(h, &mut anchor);
                let (count, tail) = h.changes_since(self.revision);
                if count > 0 {
                    self.prepend(h, chat, local, prefs, width, count);
                }
                let from = self.refresh_edits(h, chat, local, prefs, tail);
                self.rewind(h, from)
            };
            let keep = self.indices.partition_point(|&i| i < first);
            if keep < self.indices.len() {
                if keep == 0 {
                    self.cache.clear();
                } else {
                    self.cache
                        .retain(|&id, _| h.position(id).is_some_and(|i| i < first));
                }
                if keep == 0 {
                    self.albums.clear();
                } else if !self.albums.is_empty() {
                    for id in self.ids.range(keep..) {
                        self.albums.remove(id);
                    }
                }
                self.ids.truncate(keep);
                self.indices.truncate(keep);
                self.rows.truncate(keep);
            }
            let reserve = h.len().saturating_sub(first);
            self.indices.reserve(reserve);
            self.ids.reserve(reserve);
            let mut i = first;
            while i < h.len() {
                let m = &h[i];
                if local.accepts(m, chat.kind, prefs) {
                    self.indices.push_back(i);
                    self.ids.push_back(m.id);
                    if m.meta.album.is_some()
                        && let Some(album) = Album::from_index(h, i, chat, local, prefs)
                    {
                        i += album.len();
                        self.albums.insert(m.id, album);
                        continue;
                    }
                }
                i += 1;
            }
            let guess = |&i: &usize| Self::estimate(&self.measured, &h[i], width);
            if keep == 0 {
                self.rows =
                    crate::scroll::HistoryRows::from_heights(self.indices.iter().map(guess));
            } else {
                for h in self.indices.range(keep..).map(guess) {
                    self.rows.push(h);
                }
            }
            self.index_key = index_key;
            self.revision = h.revision;
            let offset = anchor.and_then(|(id, d)| self.find(id).map(|i| self.rows.start(i) + d));
            let shift = offset.map_or(0., |y| y - self.scroll.offset());
            self.scroll.resize_shifted(self.rows.total(), height, shift);
            if self.to_end || end && anchor.is_none() {
                self.scroll.jump(self.scroll.limit());
            }
        } else {
            let pinned = self.scroll.at_end();
            self.scroll.resize(self.rows.total(), height);
            if pinned {
                self.scroll.jump(self.scroll.limit());
            }
        }
    }
    fn find(&self, id: i32) -> Option<usize> {
        if id <= 0 {
            return self.ids.iter().position(|&v| v == id);
        }
        let index = self.ids.partition_point(|&other| other > 0 && other < id);
        if self.ids.get(index) == Some(&id) {
            return Some(index);
        }
        if let Some(prev) = index.checked_sub(1)
            && self.local_row(prev)
            && self.past.contains_member(self.ids[prev], id)
        {
            return Some(prev);
        }
        (0..index)
            .rev()
            .find(|&row| !self.local_row(row))
            .filter(|&row| {
                self.albums
                    .get(&self.ids[row])
                    .is_some_and(|group| group.contains(id))
            })
    }
    fn measure(&mut self, layout: &Layout<'_>, height: f64) {
        let pinned = self.to_end || self.scroll.at_end();
        let mut changed = false;
        for _ in 0..4 {
            let view = self.rows.visible(self.scroll.offset(), height, 3);
            let anchor = self.rows.row_at(self.scroll.offset());
            let mut adjust = 0.;
            let mut moved = false;
            for i in view {
                let key = self.ids[i];
                if self.cache.contains_key(&key) {
                    continue;
                }
                if self.local_row(i) {
                    if let Some(b) = self.copy_bubble(layout, i) {
                        let delta = self.rows.set(i, b.height);
                        self.cache.insert(key, Arc::new(b));
                        if i < anchor {
                            adjust += delta;
                        }
                        moved |= delta.abs() > 0.01;
                    }
                    continue;
                }
                let (lead, items) = self.row(layout.history, i);
                let m = items[lead];
                let previous = i
                    .checked_sub(1)
                    .filter(|&prev| !self.local_row(prev))
                    .and_then(|prev| self.row(layout.history, prev).1.last().copied());
                let mut b = layout.bubble(
                    m,
                    previous,
                    i.checked_sub(1)
                        .filter(|&row| self.local_row(row))
                        .and_then(|row| self.retained_sender(row)),
                    self.revealed.contains(&m.id),
                    &items,
                    self.words.get(&m.id),
                );
                if self
                    .marker
                    .is_some_and(|id| items.iter().any(|v| v.id == id))
                {
                    b.unread = true;
                    b.top += 31.;
                    b.height += 31.;
                }
                let delta = self.rows.set(i, b.height);
                self.measured.insert(key, b.height);
                self.cache.insert(key, Arc::new(b));
                if i < anchor {
                    adjust += delta;
                }
                moved |= delta.abs() > 0.01;
            }
            if !moved {
                break;
            }
            changed = true;
            self.scroll
                .resize_shifted(self.rows.total(), height, adjust);
            if pinned {
                self.scroll.jump(self.scroll.limit());
            }
        }
        if (changed || self.cache.len() > 300) && self.cache.len() > 220 {
            let keep = self.rows.visible(self.scroll.offset(), height, 58);
            let keep: HashSet<_> = keep.map(|i| self.ids[i]).collect();
            self.cache.retain(|id, _| keep.contains(id));
        }
    }
}

impl Desk {
    pub(super) fn timeline(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        chat: &Chat,
        prefs: &Prefs,
        t: Theme,
        perf: &Perf,
    ) {
        self.begin_unread_if_needed(chat, prefs);
        if self.locating_message(ui, area, t) {
            return;
        }
        let mut view = std::mem::take(&mut self.viewport);
        let chat_id = chat.id;
        let Some(h) = self.histories.get(&chat_id) else {
            self.viewport = view;
            return;
        };
        let current = h.recovery.is_none() && self.connected;
        let thread = h.lookback.as_ref().is_some_and(|l| l.thread);
        let past = h.lookback.as_ref().filter(|l| !l.thread || !l.latest);
        view.browsing = past.is_some();
        let h = h.visible();
        if prefs.streamer || chat.protected {
            view.drag = None;
            view.selection = None;
        }
        let height = area.height() as f64;
        let focused = ui.input(|i| i.focused);
        let enabled = !self.sheet.open()
            && !self.picker_popup()
            && !self.suggest.over(ui.ctx())
            && !self.sticker_hints.over(ui.ctx());
        let p = ui.painter().with_clip_rect(area);
        let counts = self
            .threads
            .current
            .as_ref()
            .map_or(chat.alerts, |v| v.alerts);
        let width = bubble_width(area, prefs.max_width);
        let style = Style {
            t,
            prefs,
            width,
            chat,
        };
        let layout = Layout {
            copy_images: &self.copy_images,
            histories: &self.histories,
            chats: &self.chats,
            local: &self.local,
            history: h,
            style: &style,
            p: &p,
            now: chrono::Utc::now().timestamp(),
        };
        view.environment(ui.ctx().pixels_per_point(), layout.now);
        view.past.topic = self
            .threads
            .current
            .as_ref()
            .filter(|v| v.chat == chat_id)
            .map(|v| v.top);
        view.sync(h, chat, &self.local, prefs, width, height);
        if view.to_end {
            view.scroll.jump(view.scroll.limit());
        }
        let mut landing = None;
        let copy = if h.loading
            && !h.initial
            && !prefs.streamer
            && !self.obscured
            && self.local.copies.enabled
        {
            None
        } else {
            view.take_copy(chat_id)
        };
        if let Some(id) = view.jump.or(copy)
            && let Some(i) = view.find(id)
        {
            let unread = copy.is_none() && view.marker == Some(id);
            let returning = view.jump_offset.take().filter(|_| copy.is_none());
            let inset = returning.map_or_else(
                || height * if unread { 0.18 } else { 0.42 },
                |offset| -offset,
            );
            view.scroll.jump(view.rows.start(i) - inset);
            landing = Some((i, inset, !unread && returning.is_none()));
            view.focus = (copy.is_some() || prefs.animate && !unread && returning.is_none())
                .then(|| (id, Instant::now()));
            view.jump = None;
            view.to_end = false;
        }
        let mut hidden_target = false;
        if view.jump.is_some_and(|id| h.position(id).is_some()) {
            view.jump = None;
            hidden_target = true;
        }
        let mut touched = false;
        if enabled {
            touched = scroll_input(
                ui,
                area,
                &mut view.scroll,
                prefs.motion(),
                !self.details_visible && self.side != Side::Search && !self.emoji_open,
            );
        }
        if perf.active() {
            let tick = (perf.elapsed() * 15.) as i32;
            if perf.opts.scene == "translation-bench" {
                let [_, layers, frames] = perf.translations.get();
                perf.translations.set([
                    view.word_counter,
                    layers.max(view.words.len() as u64),
                    frames + u64::from(!view.words.is_empty()),
                ]);
            }
            if view.benchmark_tick != tick
                && (perf.opts.scene != "translation-bench" || tick % 30 < 10)
            {
                let sign = if tick / 42 % 2 == 0 { -1.0 } else { 1.0 };
                view.scroll.wheel(106. * sign, false, prefs.motion());
                view.benchmark_tick = tick;
                touched = true;
            }
        }
        if touched {
            view.to_end = false;
        }
        view.measure(&layout, height);
        // A large message can turn a formerly short list into a tall one.
        // Reapply the requested position with the measured row heights.
        if !touched && let Some((row, inset, center)) = landing {
            // Leave the complete caption in view on tall media. A saved reading
            // position and the first unread divider keep their exact offsets.
            let inset = if center {
                let row_height = view.rows.start(row + 1) - view.rows.start(row);
                inset.min(((height - row_height) * 0.5).max(7.))
            } else {
                inset
            };
            let target = (view.rows.start(row) - inset).clamp(0., view.scroll.limit());
            if (target - view.scroll.offset()).abs() > 0.5 {
                view.scroll.jump(target);
                view.measure(&layout, height);
            }
        }
        view.to_end = false;
        let mut action = None;
        if view.ids.is_empty() {
            let center = area.center();
            let label = if h.loading {
                "Загружаем историю…"
            } else if h.load_failed {
                "Не удалось получить историю"
            } else if !h.is_empty() {
                "Сообщения скрыты фильтрами"
            } else {
                "Здесь пока нет сообщений"
            };
            let g = p.layout_no_wrap(label.into(), normal(14.), t.soft);
            p.rect_filled(
                Rect::from_center_size(center, g.size() + vec2(28., 16.)),
                16,
                t.panel,
            );
            p.galley(center - g.size() * 0.5, g, t.soft);
            if !h.loading
                && (!h.initial || h.load_failed)
                && !self.offline()
                && button(
                    ui,
                    "load-history",
                    centered(center + vec2(0., 52.), 190., 38.),
                    "Загрузить историю",
                    false,
                    t,
                )
                .clicked()
            {
                action = Some(Action::Reload);
            }
        }
        if let Some((_, at)) = view.focus {
            let left = Duration::from_millis(1200).saturating_sub(at.elapsed());
            if left.is_zero() {
                view.focus = None;
            } else if !prefs.animate {
                ui.ctx().request_repaint_after(left);
            } else {
                crate::ui::launch::request_animation(ui.ctx());
            }
        }
        let base = area.top() + (height - view.rows.total()).max(0.) as f32;
        let check = focused
            && enabled
            && current
            && !self.offline()
            && !prefs.streamer
            && !self.obscured
            && prefs.show_reactions[chat.kind.reaction_slot()]
            && self.reactions.due(ui.ctx(), chat_id);
        let mut reaction_ids = vec![];
        view.peek.begin(
            ui.ctx(),
            prefs,
            enabled
                && !self.obscured
                && !chat.protected
                && self.selected.is_empty()
                && !touched
                && !view.scroll.moving(),
        );
        let mut visible_read = 0;
        let navigation = (!prefs.streamer && counts.any())
            || past.is_some()
            || self.travel.can_back()
            || view.scroll.limit() > JUMP_DISTANCE;
        let track = message_track(area, navigation);
        let mut first_visible = None;
        let mut next_date = None;
        let visible = view.rows.visible(view.scroll.offset(), height, 1);
        let mut open_copy = None;
        for i in visible {
            if view.local_row(i) {
                let y = base + (view.rows.start(i) - view.scroll.offset()) as f32;
                if first_visible.is_none()
                    && y + (view.rows.start(i + 1) - view.rows.start(i)) as f32 > area.top()
                    && let Some(time) = view.copy_time(i)
                {
                    first_visible = Some((
                        time,
                        y,
                        view.cache
                            .get(&view.ids[i])
                            .is_some_and(|b| b.date.is_some()),
                    ));
                }
                if let Some(target) =
                    view.paint_copy(ui, &layout, i, track, y, enabled && !self.obscured)
                {
                    open_copy = Some(target);
                }
                continue;
            }
            let (lead, items) = view.row(h, i);
            let msg = items[lead];
            let Some(b) = view.cache.get(&view.ids[i]).cloned() else {
                continue;
            };
            let y = base + (view.rows.start(i) - view.scroll.offset()) as f32;
            if y + b.height < area.top() || y > area.bottom() {
                continue;
            }
            if check && y + b.top + 8. < area.bottom() && y + b.height - 8. > area.top() {
                for m in &items {
                    if !m.outgoing
                        && !m.reactions.is_empty()
                        && m.id > 0
                        && m.meta.pending.is_none()
                        && !m.media.expiring
                        && m.expires.is_none_or(|v| v > layout.now)
                        && reaction_ids.len() < 64
                    {
                        reaction_ids.push(m.id);
                    }
                }
            }
            if focused
                && enabled
                && !prefs.streamer
                && chat.kind == Kind::Channel
                && msg.views.is_some()
                && y + 25. < area.bottom()
                && y + b.height - 25. > area.top()
            {
                for item in items.iter().filter(|m| m.views.is_some()) {
                    self.threads.viewed(ui.ctx(), chat_id, item.id);
                }
            }
            if focused
                && enabled
                && !prefs.streamer
                && !hidden_target
                && !view.start_unread
                && y + b.top + 12. < area.bottom()
                && y + b.height - 12. > area.top()
            {
                for m in &items {
                    if m.attention.visible()
                        && !m.media.expiring
                        && m.meta.pending.is_none()
                        && m.expires.is_none_or(|v| v > layout.now)
                    {
                        self.inbox.saw(ui.ctx(), chat_id, m.id);
                    }
                }
            }
            if !msg.outgoing && y + b.top + 12. < area.bottom() {
                visible_read = visible_read.max(items.last().unwrap().id);
            }
            if first_visible.is_none() && y + b.height > area.top() {
                first_visible = Some((msg.time, y, b.date.is_some()));
            }
            if y > area.top() && b.date.is_some() && next_date.is_none() {
                next_date = Some(y);
            }
            let highlighted = if let Some((id, at)) = view.focus
                && items.iter().any(|m| m.id == id)
            {
                1. - (at.elapsed().as_secs_f32() / 1.2).clamp(0., 1.)
            } else {
                0.
            };
            let row = RowContent {
                items: &items,
                selected: &self.selected,
                revisions: &self.local.revisions,
                view: &mut view,
            };
            let paint = RowPaint {
                colors: &self.accents,
                chats: &self.chats,
                audio: &self.audio,
                p: &p,
                images: &mut self.images,
                track,
                y,
                highlight: highlighted,
            };
            let response = style.paint(ui, paint, &b, msg, row);
            if response.is_some() {
                action = response;
            }
        }
        if let Some((stamp, y, has_date)) = first_visible
            && (!has_date || y < area.top() - 33.)
            && view.scroll.moving()
        {
            let pos = pos2(
                track.center().x,
                next_date
                    .map_or(area.top() + 20., |d| d - 14.)
                    .min(area.top() + 20.),
            );
            bubble::date_badge(&p, pos, &day_label(stamp, layout.now), t);
        }
        if let Some(s) = view
            .selection
            .as_ref()
            .filter(|_| enabled && !prefs.streamer && !chat.protected)
            && view.drag.is_some_and(|(id, ..)| {
                h.get(id)
                    .is_some_and(|m| m.can_export() && self.local.accepts(m, chat.kind, prefs))
            })
            && ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy)))
        {
            ui.ctx().copy_text(s.clone());
        }
        let mut fetch = false;
        let mut newer = false;
        let mut latest = false;
        let mut go_back = false;
        let mut alert = None;
        if enabled {
            scrollbar(ui, "history-scroll", area, &mut view.scroll, t);
            let down = past.is_some() || view.scroll.remaining() > JUMP_DISTANCE;
            let back = self.travel.can_back() && area.height() > 146.;
            if !prefs.streamer {
                let below = u32::from(down && area.height() > 100.) + u32::from(back);
                alert = self.inbox.buttons(ui, area, below, counts, t);
            }
            if back {
                let at = area.right_bottom() - vec2(36., if down { 93. } else { 36. });
                let res = hit(ui, "jump-previous", centered(at, 43., 43.)).on_hover_text(
                    prefs
                        .hotkeys
                        .tip(Hotkey::Back, "Назад к месту чтения · Alt+←")
                        .as_ref(),
                );
                p.circle_filled(at, 21., if res.hovered() { t.surface } else { t.panel });
                p.circle_stroke(at, 21., Stroke::new(1., t.border));
                icon(&p, Icon::Reply, at, 22., t.accent);
                go_back = res.clicked();
            }
            if down && area.height() > 100. {
                let at = area.right_bottom() - vec2(36., 36.);
                let res = hit(ui, "jump-end", centered(at, 43., 43.));
                p.circle_filled(at, 21., if res.hovered() { t.surface } else { t.panel });
                p.circle_stroke(at, 21., Stroke::new(1., t.border));
                icon(&p, Icon::Down, at, 22., t.accent);
                if self.new_count > 0 && prefs.counters {
                    let spot = at - vec2(0., 20.);
                    p.circle_filled(spot, 11., t.action);
                    text(
                        &p,
                        spot,
                        Align2::CENTER_CENTER,
                        self.new_count.min(99),
                        bold(11.),
                        Color32::WHITE,
                    );
                }
                if res.clicked() && past.is_some() {
                    latest = true;
                } else if res.clicked() {
                    self.travel.clear();
                    view.scroll.seek(
                        view.scroll.limit(),
                        prefs.smooth && view.scroll.remaining() < height * 6.,
                    );
                    ui.ctx().request_repaint();
                }
            }
            if let Some(l) = past {
                if ui.input(|i| i.modifiers.command && i.key_pressed(Key::End)) {
                    latest = true;
                }
                if view.scroll.remaining() < height * 0.45 && !l.latest && !l.newer_pending {
                    newer = !l.newer_failed
                        || button(
                            ui,
                            "retry-newer",
                            centered(area.center_bottom() - vec2(0., 36.), 192., 34.),
                            "Повторить загрузку",
                            false,
                            t,
                        )
                        .clicked();
                }
                let label = if l.newer_pending {
                    "Загрузка…"
                } else {
                    "К последним"
                };
                if button(
                    ui,
                    "latest",
                    xy(area.right() - 129., area.top() + 11., 113., 30.),
                    label,
                    false,
                    t,
                )
                .clicked()
                {
                    latest = true;
                }
            } else if view.scroll.at_end() {
                self.new_count = 0;
            }
            if view.jump.is_none()
                && view.scroll.offset() < height * 0.45
                && !h.end
                && !h.loading
                && h.initial
            {
                fetch = !h.load_failed;
                if h.load_failed
                    && !view.ids.is_empty()
                    && button(
                        ui,
                        "retry-older",
                        centered(area.center_top() + vec2(0., 39.), 184., 34.),
                        "Повторить загрузку",
                        false,
                        t,
                    )
                    .clicked()
                {
                    action = Some(Action::Reload);
                }
            }
        }
        let preview = view.peek.finish(
            ui.ctx(),
            &peek::paint::Scope {
                chat,
                prefs,
                local: &self.local,
                history: h,
                t,
            },
            &mut self.images,
        );
        if preview.block_click {
            action = preview.quick_react.map(Action::QuickReact);
        }
        let through = if view.scroll.at_end() {
            h.last_remote().map_or(0, |m| m.id)
        } else {
            visible_read
        };
        if thread
            && enabled
            && focused
            && view.jump.is_none()
            && !prefs.streamer
            && !hidden_target
            && !latest
            && !view.start_unread
        {
            self.read_thread(ui.ctx(), through);
        }
        if !thread
            && current
            && enabled
            && focused
            && view.jump.is_none()
            && !view.start_unread
            && !hidden_target
            && !latest
            && chat.unread > 0
            && chat.read_in < through
            && self.update_read.is_none()
            && !self
                .pending
                .values()
                .any(|r| matches!(r,Request::Read{chat,..}if *chat==chat_id))
        {
            self.update_read = Some((chat_id, through, Instant::now()));
            ui.ctx().request_repaint_after_secs(0.26);
        }
        self.viewport = view;
        if let Some(target) = open_copy {
            self.message_action(target, chat_id, ui.ctx(), prefs);
            ui.ctx().request_repaint();
            return;
        }
        self.automatic_frame(ui.ctx(), chat, prefs, height);
        if check {
            self.check_reactions(chat_id, reaction_ids);
        }
        if hidden_target {
            self.notify("Сообщение скрыто фильтрами");
        }
        if let Some(act) = alert {
            self.perform_alert(act);
            ui.ctx().request_repaint();
            return;
        }
        if go_back {
            self.move_in_history(false);
            ui.ctx().request_repaint();
            return;
        }
        if latest {
            self.latest(chat_id);
            ui.ctx().request_repaint();
            return;
        }
        if newer {
            self.load_newer(chat_id);
        }
        if fetch {
            self.load_older(chat_id);
        }
        if let Some(action) = action {
            self.message_action(action, chat_id, ui.ctx(), prefs);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn loading_the_source_page_rebuilds_an_existing_reply() {
        let chat = Chat {
            id: 101,
            ..Default::default()
        };
        let p = Prefs::default();
        let local = Local::default();
        let mut h = History::default();
        let msg = |id| Message {
            id,
            chat: 101,
            ..Default::default()
        };
        h.page(vec![msg(20), msg(21), msg(22)], false, 500);
        let mut v = Viewport::default();
        v.sync(&h, &chat, &local, &p, 440., 600.);
        v.cache.insert(
            21,
            Arc::new(Bubble {
                source: Some(14),
                ..Default::default()
            }),
        );
        v.cache.insert(
            22,
            Arc::new(Bubble {
                source: Some(20),
                ..Default::default()
            }),
        );
        h.page(vec![msg(14), msg(15)], false, 500);
        v.sync(&h, &chat, &local, &p, 440., 600.);
        assert!(!v.cache.contains_key(&21));
        assert!(v.cache.contains_key(&22));
    }
    #[test]
    fn sparse_edits_in_a_long_chat_preserve_anchor_and_cached_layouts() {
        let mut h = History::default();
        h.page(
            (1..=100_000)
                .map(|id| Message {
                    id,
                    chat: 101,
                    sender: 42,
                    ..Default::default()
                })
                .collect(),
            true,
            0,
        );
        let chat = Chat {
            id: 101,
            kind: Kind::User,
            ..Default::default()
        };
        let local = Local::default();
        let prefs = Prefs::default();
        let mut v = Viewport::default();
        v.sync(&h, &chat, &local, &prefs, 570., 800.);
        v.scroll.jump(445_000.);
        let before = v.anchor();
        let untouched = Arc::new(Bubble::default());
        v.cache.insert(89_123, Arc::clone(&untouched));
        v.cache.insert(
            90_000,
            Arc::new(Bubble {
                source: Some(1),
                ..Default::default()
            }),
        );
        v.cache.insert(2, Arc::default());
        h.update(1, |m| m.views = Some(123));
        h.update(95_000, |m| m.text = "edited".into());
        h.upsert(Message {
            id: 100_001,
            chat: 101,
            ..Default::default()
        });
        assert_eq!(h.structural_from(v.revision), 100_000);
        v.sync(&h, &chat, &local, &prefs, 570., 800.);
        assert_eq!(v.anchor(), before);
        assert!(Arc::ptr_eq(&untouched, &v.cache[&89_123]));
        assert!(!v.cache.contains_key(&2));
        assert!(!v.cache.contains_key(&90_000));
        assert_eq!(v.find(100_001), Some(100_000));
    }
    #[test]
    fn appearance_changes_keep_heights_and_anchor_while_messages_arrive() {
        let make = |id| Message {
            id,
            chat: 101,
            sender: 42,
            ..Default::default()
        };
        let mut h = History::default();
        h.page((1..=100_000).map(make).collect(), true, 0);
        let chat = Chat {
            id: 101,
            kind: Kind::User,
            ..Default::default()
        };
        let mut local = Local::default();
        local.add_keyword("скрыто");
        let mut prefs = Prefs {
            filters_enabled: true,
            filter_private: false,
            ..Default::default()
        };
        let mut v = Viewport::default();
        v.sync(&h, &chat, &local, &prefs, 570., 800.);
        // A measured row outside the current viewport must retain its real height,
        // including when an unrelated earlier row is edited at the same time.
        let row = v.find(140).unwrap();
        v.rows.set(row, 137.25);
        v.measured.insert(140, 137.25);
        v.scroll.jump(341_234.25);
        let anchor = v.anchor().unwrap();
        let start = v.rows.start(row + 1);
        h.update(4, |m| m.text = "Скрыто".into());
        h.upsert(make(100_001));
        prefs.flip_dark();
        prefs.font_size = 18.;
        prefs.max_width = 0.67;
        for (pass, width) in [421., 424., 424., 424., 424., 424.].into_iter().enumerate() {
            if pass == 2 {
                prefs.streamer = true;
            }
            if pass == 3 {
                v.marker = Some(1234);
            }
            if pass == 4 {
                prefs.lettering.families.body = "Georgia".into();
            }
            if pass == 5 {
                prefs.lettering.leading = 180;
                prefs.lettering.spacing = 15;
            }
            v.cache.insert(140, Arc::default());
            v.sync(&h, &chat, &local, &prefs, width, 800.);
            assert_eq!(v.anchor(), Some(anchor));
            assert_eq!(v.rows.start(row + 1), start);
            assert!(v.measured.is_empty());
            assert!(v.cache.is_empty());
            assert_eq!(v.find(4), Some(3));
            assert_eq!(v.find(100_001), Some(100_000));
        }
        prefs.filter_private = true;
        v.sync(&h, &chat, &local, &prefs, 424., 800.);
        assert_eq!(v.find(4), None);
        assert_eq!(v.anchor(), Some(anchor));
        assert_eq!(v.find(100_001), Some(99_999));
    }

    #[test]
    fn crossing_midnight_and_moving_monitors_refresh_cached_galleys() {
        let mut v = Viewport::default();
        let stamp = 1_770_000_000;
        v.environment(1., stamp);
        v.cache.insert(1, Arc::default());
        v.measured.insert(1, 74.);
        v.environment(1., stamp);
        assert_eq!(v.cache.len(), 1);
        v.environment(1., stamp + 2 * 86_400);
        assert!(v.cache.is_empty());
        assert_eq!(v.measured[&1], 74.);
        v.cache.insert(1, Arc::default());
        v.environment(1.5, stamp + 2 * 86_400);
        assert!(v.cache.is_empty());
        assert!(v.measured.is_empty());
    }

    #[test]
    fn editing_across_a_keyword_boundary_rebuilds_visible_indices() {
        let mut h = History::default();
        h.page(
            (1..=15)
                .map(|id| Message {
                    id,
                    chat: -55,
                    ..Default::default()
                })
                .collect(),
            true,
            0,
        );
        let chat = Chat {
            id: -55,
            kind: Kind::Group,
            ..Default::default()
        };
        let mut local = Local::default();
        local.add_keyword("спам");
        let prefs = Prefs {
            filters_enabled: true,
            ..Default::default()
        };
        let mut v = Viewport::default();
        for hidden in [true, false, true, false] {
            v.sync(&h, &chat, &local, &prefs, 600., 180.);
            let previous = v.revision;
            h.update(5, |m| {
                m.text = if hidden {
                    "Спам!".into()
                } else {
                    String::new()
                }
            });
            assert_eq!(h.structural_from(previous), h.len());
            v.sync(&h, &chat, &local, &prefs, 600., 180.);
            assert_eq!(v.find(5), (!hidden).then_some(4));
            assert_eq!(v.find(15), Some(if hidden { 13 } else { 14 }));
        }
        h.update(5, |m| m.text = "спам".into());
        h.remove(&[2]);
        h.update(15, |m| m.sender = 88);
        v.sync(&h, &chat, &local, &prefs, 600., 180.);
        assert_eq!(v.ids, [1, 3, 4, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]);
    }
}

#[test]
fn page_prepend_preserves_exact_offset_through_concurrent_edit_and_album_boundary() {
    let chat = Chat {
        id: 42,
        kind: Kind::Group,
        ..Default::default()
    };
    let local = Local::default();
    let prefs = Prefs::default();
    let make = |id| {
        let mut msg = Message {
            id,
            chat: 42,
            sender: 5,
            ..Default::default()
        };
        if (78..=84).contains(&id) {
            msg.meta.album = Some(58);
            msg.media.kind = MediaKind::Photo;
        }
        msg
    };
    let mut h = History::default();
    h.page((81..=4000).map(make).collect(), false, 0);
    let mut v = Viewport::default();
    v.sync(&h, &chat, &local, &prefs, 440., 790.);
    v.scroll.jump(5500.125);
    let before = v.anchor().unwrap();
    let keep = Arc::new(Bubble::default());
    v.cache.insert(before.0, Arc::clone(&keep));
    v.cache.insert(120, Arc::default());
    let row = v.find(before.0).unwrap();
    v.rows.set(row, 97.25);
    h.update(120, |m| m.text = "Текст изменён".into());
    h.upsert(make(4001));
    h.page((41..=83).rev().map(make).collect(), false, 0);
    h.update(82, |m| m.text = "Подпись".into());
    h.page((1..=40).rev().map(make).collect(), true, 0);
    assert_eq!(h.changes_since(v.revision), (80, 4000));
    v.sync(&h, &chat, &local, &prefs, 440., 790.);
    let mut fresh = Viewport::default();
    fresh.sync(&h, &chat, &local, &prefs, 440., 790.);
    assert_eq!(v.indices, fresh.indices);
    assert_eq!(v.ids, fresh.ids);
    assert_eq!(v.albums, fresh.albums);
    assert!(Arc::ptr_eq(&keep, &v.cache[&before.0]));
    assert!(!v.cache.contains_key(&120));
    let row = v.find(before.0).unwrap();
    assert_eq!(v.rows.start(row + 1) - v.rows.start(row), 97.25);
    assert_eq!(v.anchor(), Some(before));
    assert_eq!(v.find(78), v.find(84));
    assert_eq!(v.find(4001), Some(v.ids.len() - 1));
}

#[cfg(test)]
mod caption_tests {
    use super::*;
    fn sample(id: i32) -> Message {
        Message {
            id,
            chat: 101,
            meta: crate::model::MessageFields {
                album: Some(2),
                ..Default::default()
            }
            .into(),
            sender: 7,
            outgoing: true,
            media: Media {
                kind: MediaKind::Photo,
                object_id: 1000 + i64::from(id),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        }
    }
    #[test]
    fn dialog_caption_follows_current_album_members_and_respects_filtering() {
        let chat = Chat {
            id: 101,
            last_id: 3,
            ..Default::default()
        };
        let p = Prefs::default();
        let mut local = Local::default();
        let mut h = History::default();
        h.page(vec![sample(1), sample(2), sample(3)], false, 200);
        let get = |h: &History, local: &Local| album_line(h, &chat, local, &p, 100);
        assert_eq!(get(&h, &local).as_deref(), Some("Альбом · 3"));
        h.update(1, |m| m.text = "С заката".into());
        assert_eq!(get(&h, &local).as_deref(), Some("Вы: С заката"));
        local.hidden.insert((101, 1));
        assert!(get(&h, &local).is_none());
        local.hidden.clear();
        h.update(1, |m| m.media.spoiler = true);
        assert_eq!(get(&h, &local).as_deref(), Some("Скрытое содержимое"));
        h.update(1, |m| {
            m.media.spoiler = false;
            m.expires = Some(99);
        });
        assert!(get(&h, &local).is_none());
        h.remove(&[1]);
        assert_eq!(get(&h, &local).as_deref(), Some("Альбом · 2"));
        h.remove(&[2]);
        assert!(get(&h, &local).is_none());
    }
    #[test]
    fn caption_above_and_below_reserve_disjoint_areas_for_media_text_and_stamp() {
        let ctx = Context::default();
        let chat = Chat {
            id: 101,
            ..Default::default()
        };
        let prefs = Prefs::default();
        let local = Local::default();
        let h = History::default();
        let chats = HashMap::new();
        let histories = HashMap::new();
        let mut output = ctx.run_ui(RawInput::default(), |ui| {
            for width in [183., 428.] {
                let style = Style {
                    t: Theme::new(&prefs),
                    prefs: &prefs,
                    width,
                    chat: &chat,
                };
                let layout = Layout {
                    copy_images: &Default::default(),
                    local: &local,
                    histories: &histories,
                    chats: &chats,
                    history: &h,
                    style: &style,
                    p: ui.painter(),
                    now: 100,
                };
                for above in [true, false] {
                    let mut m = sample(1);
                    m.text = "Текст в две строки\nсо ссылкой и подписью".into();
                    m.media.caption_above = above;
                    let extra = sample(2);
                    for count in [1, 2] {
                        let items = [&m, &extra];
                        let b = layout.bubble(&m, None, None, false, &items[..count], None);
                        let text_bottom = b.text_y + b.text.as_ref().unwrap().size().y;
                        let media_bottom = b.media_y + b.media_size.y;
                        if above {
                            assert!(text_bottom <= b.media_y);
                            assert!(media_bottom + 12. <= b.size.y);
                        } else {
                            assert!(media_bottom <= b.text_y);
                            assert!(text_bottom <= b.size.y);
                        }
                    }
                }
            }
        });
        output.textures_delta.clear();
    }
    #[test]
    fn editing_an_empty_caption_remembers_the_photo_and_detects_replacement() {
        let ctx = Context::default();
        let p = Prefs::default();
        let mut d = Desk::demo(&Options::parse(["--demo".to_owned()].into_iter()));
        let original = sample(801);
        d.histories.entry(101).or_default().upsert(original.clone());
        d.message_action(Action::Edit(801), 101, &ctx, &p);
        assert!(d.draft.caption_target.is_some());
        assert!(!d.draft.empty());
        d.draft.text = "https://example.org/picture".into();
        d.draft.caption_above = true;
        assert!(d.draft.caption_first());
        assert!(d.draft.web_links().is_empty());
        d.send(&p);
        d.dispatch(&ctx, &p, None);
        let now = d.histories[&101].get(801).unwrap();
        assert_eq!(now.media.object_id, original.media.object_id);
        assert_eq!(now.meta.album, original.meta.album);
        assert!(now.media.caption_above);
        assert_eq!(now.text, "https://example.org/picture");
        d.message_action(Action::Edit(801), 101, &ctx, &p);
        d.draft.text.clear();
        assert!(d.draft.validate(0).is_ok());
        d.send(&p);
        d.dispatch(&ctx, &p, None);
        let now = d.histories[&101].get(801).unwrap();
        assert_eq!(now.media.kind, MediaKind::Photo);
        assert!(now.text.is_empty() && !now.media.caption_above);
        d.message_action(Action::Edit(801), 101, &ctx, &p);
        d.draft.text = "Заголовок".into();
        d.histories
            .get_mut(&101)
            .unwrap()
            .update(801, |m| m.media.object_id = 811);
        d.send(&p);
        assert_eq!(d.draft.text, "Заголовок");
        assert!(
            !d.queue
                .iter()
                .any(|(_, r)| matches!(r, Request::Send { .. }))
        );
    }
}

#[cfg(test)]
mod navigation_layout {
    use super::*;

    #[test]
    fn long_chat_bubbles_cannot_overlap_the_jump_button_or_reflow_on_scroll() {
        for width in [276., 320., 420., 561., 732., 880., 1260., 2450.] {
            let area = xy(37., 22., width, 550.);
            let open = message_track(area, true);
            let closed = message_track(area, false);
            assert!(open.right() <= area.right() - 63.9);
            assert_eq!(closed.left(), open.left());
            assert!(open.width() <= closed.width());
            for f in [0.50, 0.76, 0.96] {
                let w = bubble_width(area, f);
                assert!(w <= open.width() && w <= closed.width());
                assert!(w >= 160.);
            }
        }
        let wide = xy(0., 0., 1900., 800.);
        assert_eq!(message_track(wide, true), message_track(wide, false));
    }
}
