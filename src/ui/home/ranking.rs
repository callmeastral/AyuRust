//! Dialog membership and order are independent of the painted rows.
//! One network event changes at most one entry in each sorted vector.
//! Search scans a compact ordered view, without collecting and sorting chat metadata.
use super::*;
use std::cmp::Reverse;
use std::sync::Arc;

type Key = (usize, Reverse<i64>, Reverse<u64>, ChatId);
#[derive(Clone, Copy, PartialEq, Eq)]
struct Meta {
    key: Key,
    visible: bool,
    unread: u32,
}

struct SearchRow {
    id: ChatId,
    text: Arc<str>,
    included: bool,
}
impl SearchRow {
    fn new(c: &Chat, alias: Option<&String>, included: bool) -> Self {
        let text = if let Some(value) = alias {
            format!("{}\t{}", c.search_key, value.to_lowercase())
                .replace('ё', "е")
                .into()
        } else if c.search_key.contains('ё') {
            c.search_key.replace('ё', "е").into()
        } else {
            c.search_key.clone()
        };
        Self {
            id: c.id,
            text,
            included,
        }
    }
    fn matches(&self, query: &str) -> bool {
        if query.is_empty() {
            self.included
        } else {
            self.text.contains(query)
        }
    }
}

#[derive(Default)]
pub(super) struct Ranking {
    serial: u64,
    entries: HashMap<ChatId, Meta>,
    query: String,
    rows: Vec<SearchRow>,
    pub(super) alternate: bool,
    pub(super) cursor: Option<ChatId>,
    pub(super) search_id: Option<Id>,
    pub(super) return_chat: Option<ChatId>,
    pins: HashMap<ChatId, usize>,
    inline_bots: HashMap<String, ChatId>,
    count: u64,
    height: f64,
    viewport: f64,
}
impl Ranking {
    pub(super) fn geometry(
        &mut self,
        scroll: &mut Scroll,
        count: usize,
        height: f32,
        viewport: f32,
    ) {
        let row = scroll.offset() / self.height.max(1.);
        let resize = self.height > 0. && self.height != height as f64;
        self.height = height as f64;
        self.viewport = viewport.max(0.) as f64;
        scroll.resize(count as f64 * self.height, self.viewport);
        if resize {
            scroll.jump(row * self.height);
        }
    }
    pub(super) fn locate(&self, ids: &[ChatId], id: ChatId) -> Option<usize> {
        self.index(ids, self.entries.get(&id)?.key).ok()
    }
    pub(super) fn correction(&self) -> Option<&str> {
        self.alternate.then_some(&self.query)
    }
    pub(super) fn rows_per_page(&self) -> usize {
        (self.viewport / self.height.max(1.)).floor().max(1.) as usize
    }
    pub(super) fn reveal(&self, scroll: &mut Scroll, i: usize, smooth: bool) {
        scroll.reveal_row(i, self.height, self.viewport, smooth);
    }
    fn badge(&self) -> u32 {
        self.count.min(u32::MAX as u64) as u32
    }
    fn index(&self, ids: &[ChatId], key: Key) -> Result<usize, usize> {
        ids.binary_search_by_key(&key, |id| self.entries[id].key)
    }
    fn reposition(&self, ids: &mut Vec<ChatId>, old: Option<Key>, new: Option<Key>) {
        if old == new {
            return;
        }
        if let Some(k) = old {
            let Ok(i) = self.index(ids, k) else {
                debug_assert!(false, "missing dialog in rank index");
                return;
            };
            ids.remove(i);
        }
        if let Some(k) = new
            && let Err(i) = self.index(ids, k)
        {
            ids.insert(i, k.3);
        }
    }
}
impl Desk {
    fn dialog_meta(&self, c: &Chat, arrival: u64) -> Meta {
        let id = c.id;
        let cloud = matches!(self.filter, Section::Cloud(_));
        let visible = if c.archived && self.filter != Section::Archive && !cloud {
            false
        } else {
            match self.filter {
                Section::All => true,
                Section::Unread => c.unread > 0 || c.alerts.any(),
                Section::Favorites => self.local.favorites.contains(&id),
                Section::People => c.kind == Kind::User,
                Section::Groups => c.kind == Kind::Group,
                Section::Channels => c.kind == Kind::Channel,
                Section::Bots => c.kind == Kind::Bot,
                Section::Archive => c.archived,
                Section::Cloud(k) => self
                    .folders
                    .iter()
                    .find(|f| f.id == k)
                    .is_some_and(|f| f.accepts(c)),
                Section::Custom(i) => self
                    .local
                    .groups
                    .get(i)
                    .is_some_and(|g| g.peers.contains(&id)),
            }
        };
        let slot = if cloud {
            self.ranking.pins.get(&id).copied().unwrap_or(usize::MAX)
        } else if c.pinned {
            c.pin_slot as usize
        } else {
            usize::MAX
        };
        let unread = if c.muted || c.archived { 0 } else { c.unread };
        Meta {
            key: (slot, Reverse(c.time), Reverse(arrival), id),
            visible,
            unread,
        }
    }
    fn sidebar_anchor(&self, changing: Option<ChatId>) -> Option<(usize, ChatId)> {
        let h = self.ranking.height;
        if h <= 0. || self.sidebar_scroll.offset() < h {
            return None;
        }
        let top = (self.sidebar_scroll.offset() / h).floor() as usize;
        let index = if self.list.get(top).copied() == changing {
            top + 1
        } else {
            top
        };
        self.list.get(index).map(|id| (index, *id))
    }
    fn restore_sidebar_anchor(&mut self, anchor: Option<(usize, ChatId)>) {
        let Some((was, id)) = anchor else {
            return;
        };
        let r = &self.ranking;
        let Some(m) = r.entries.get(&id) else {
            return;
        };
        if self.list.get(was) == Some(&id) {
            return;
        }
        if let Ok(i) = r.index(&self.list, m.key) {
            self.sidebar_scroll
                .resize(self.list.len() as f64 * r.height, r.viewport);
            self.sidebar_scroll
                .shift_anchor((i as f64 - was as f64) * r.height);
        }
    }
    pub(super) fn has_inline_bot(&self, username: &str) -> bool {
        self.ranking
            .inline_bots
            .get(&username.to_ascii_lowercase())
            .and_then(|id| self.chats.get(id))
            .is_some_and(|c| c.inline_hint.is_some() && c.username.eq_ignore_ascii_case(username))
    }
    pub(super) fn index_bot(&mut self, c: &Chat) {
        if c.forum || self.chats.get(&c.id).is_some_and(|v| v.forum) {
            self.forum.finder.invalidate();
        }
        if let Some(old) = self.chats.get(&c.id).filter(|p| p.inline_hint.is_some()) {
            self.ranking
                .inline_bots
                .remove(&old.username.to_ascii_lowercase());
        }
        if c.inline_hint.is_some() && !c.username.is_empty() {
            self.ranking
                .inline_bots
                .insert(c.username.to_ascii_lowercase(), c.id);
        }
    }
    pub(super) fn rebuild_list(&mut self) {
        self.forum.finder.invalidate();
        let anchor = self.sidebar_anchor(None);
        self.list_dirty = false;
        self.ranking.rows.clear();
        self.ranking.pins.clear();
        if let Section::Cloud(k) = self.filter
            && let Some(f) = self.folders.iter().find(|f| f.id == k)
        {
            self.ranking
                .pins
                .extend(f.pinned.iter().enumerate().map(|(i, id)| (*id, i)));
        }
        let mut keys = Vec::with_capacity(self.chats.len());
        let mut count = 0_u64;
        self.ranking
            .entries
            .retain(|k, _| self.chats.contains_key(k));
        self.ranking.inline_bots.clear();
        for (&id, c) in &self.chats {
            if c.inline_hint.is_some() && !c.username.is_empty() {
                self.ranking
                    .inline_bots
                    .insert(c.username.to_ascii_lowercase(), id);
            }
            let arrival = self.ranking.entries.get(&id).map_or(0, |m| (m.key.2).0);
            let m = self.dialog_meta(c, arrival);
            self.ranking.entries.insert(id, m);
            count += u64::from(m.unread);
            keys.push((m.key, m.visible));
        }
        keys.sort_unstable();
        self.order.clear();
        self.ranking.rows.reserve(keys.len());
        for (key, visible) in keys {
            self.order.push(key.3);
            let c = &self.chats[&key.3];
            self.ranking
                .rows
                .push(SearchRow::new(c, self.local.aliases.get(&key.3), visible));
        }
        self.filter_dialogs();
        self.ranking.count = count;
        self.badge = self.ranking.badge();
        self.restore_sidebar_anchor(anchor);
    }
    /// Search all chats while a query is present. Clearing it restores the folder.
    fn filter_dialogs(&mut self) {
        let rank = &mut self.ranking;
        let query = self.sidebar_search.trim().to_lowercase().replace('ё', "е");
        self.list.clear();
        self.list
            .extend(rank.rows.iter().filter(|v| v.matches(&query)).map(|v| v.id));
        rank.alternate = false;
        if self.list.is_empty() && !query.is_empty() {
            let alt = preferences::wrong_layout(&query);
            if alt != query {
                self.list
                    .extend(rank.rows.iter().filter(|v| v.matches(&alt)).map(|v| v.id));
                if !self.list.is_empty() {
                    rank.alternate = true;
                    rank.query = alt;
                    return;
                }
            }
        }
        rank.query = query;
    }
    pub(super) fn search_dialogs(&mut self) {
        self.forum.finder.cursor = None;
        self.forum.finder.selection_lost = false;
        self.stop_topic_search();
        if self.list_dirty || self.order.len() != self.ranking.rows.len() {
            self.rebuild_list();
        } else {
            self.filter_dialogs();
        }
        self.ranking.cursor = None;
        self.sidebar_scroll.jump(0.);
    }
    pub(super) fn update_dialog(&mut self, id: ChatId, new_message: bool) {
        if self.list_dirty {
            return;
        }
        let Some(c) = self.chats.get(&id) else {
            return;
        };
        let prev = self.ranking.entries.get(&id).copied();
        let sequence = if new_message {
            self.ranking.serial = self.ranking.serial.saturating_add(1);
            self.ranking.serial
        } else {
            prev.map_or(0, |m| (m.key.2).0)
        };
        let next = self.dialog_meta(c, sequence);
        let rank = &self.ranking;
        let before = prev.and_then(|m| rank.index(&self.order, m.key).ok());
        let cached = before.and_then(|i| rank.rows.get(i));
        let alias = self.local.aliases.get(&id);
        let fresh = cached.is_none_or(|v| !Arc::ptr_eq(&v.text, &c.search_key));
        let replacement = fresh.then(|| SearchRow::new(c, alias, next.visible));
        let renamed = replacement
            .as_ref()
            .is_some_and(|new| cached.is_none_or(|v| v.text != new.text));
        if !renamed && Some(next) == prev {
            return;
        }
        let old_visible = cached.is_some_and(|v| v.matches(&rank.query));
        let anchor = self.sidebar_anchor(Some(id));
        let r = &mut self.ranking;
        let visible = if let Some(i) = before.filter(|_| prev.is_some_and(|m| m.key == next.key)) {
            let row = &mut r.rows[i];
            if let Some(fresh) = replacement {
                *row = fresh;
            }
            row.included = next.visible;
            row.matches(&r.query)
        } else {
            let mut moved = before.map(|i| {
                self.order.remove(i);
                r.rows.remove(i)
            });
            if replacement.is_some() {
                moved = replacement;
            }
            let Some(mut row) = moved else {
                self.list_dirty = true;
                return;
            };
            row.included = next.visible;
            let visible = row.matches(&r.query);
            let at = r.index(&self.order, next.key).unwrap_or_else(|i| i);
            self.order.insert(at, id);
            r.rows.insert(at, row);
            visible
        };
        r.reposition(
            &mut self.list,
            prev.filter(|_| old_visible).map(|m| m.key),
            visible.then_some(next.key),
        );
        r.count = r
            .count
            .saturating_sub(u64::from(prev.map_or(0, |m| m.unread)))
            + u64::from(next.unread);
        r.entries.insert(id, next);
        self.badge = r.badge();
        if renamed && !r.query.is_empty() && (r.alternate || self.list.is_empty()) {
            self.filter_dialogs();
        }
        self.restore_sidebar_anchor(anchor);
    }
}
