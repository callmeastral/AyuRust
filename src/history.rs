//! Per-dialog ordered data and viewport-independent operations. Updates and
//! overlapping history pages are merged by Telegram message id.
use crate::model::{Message, MsgId, Ticket, WebRefresh};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Weak};

const JOURNAL: usize = 96;

#[derive(Debug)]
enum Change {
    Remove(Box<[usize]>),
    Suffix(usize),
    Edit(usize),
    Prepend(usize),
}

#[derive(Debug)]
pub struct Lookback {
    pub anchor: MsgId,
    pub thread: bool,
    pub history: History,
    pub newer_pending: bool,
    pub newer_failed: bool,
    pub latest: bool,
}

#[derive(Default, Debug)]
pub struct Recovery {
    pub after: MsgId,
    pub waiting: Option<Ticket>,
    pub failed: bool,
}

#[derive(Default, Debug)]
pub struct History {
    pub recovery: Option<Recovery>,
    // Keep allocations stable on both ends. A page now moves only small
    // pointers, even when the deque grows past its current capacity.
    items: VecDeque<Box<Message>>,
    authors: HashMap<i64, Weak<str>>,
    // Page updates carry a web page ID and no message ID. Store only
    // references to actual previews. A plain conversation needs no entries.
    pages: HashMap<i64, Vec<MsgId>>,
    pub revision: u64,
    changes: VecDeque<Change>,
    pub load_failed: bool,
    pub end: bool,
    pub initial: bool,
    pub loading: bool,
    pub pin: Option<Message>,
    pub cursor: MsgId,
    pub deleted: HashSet<MsgId>,
    // Unlike 'deleted', this span only tracks records actually loaded here.
    // A server deletion may name messages outside a search or topic window.
    removed_span: Option<(MsgId, MsgId)>,
    pub oldest_expiry: Option<i64>,
    pub lookback: Option<Box<Lookback>>,
}
fn key(m: &Message) -> (bool, u64) {
    (
        m.meta.pending.is_some(),
        m.meta.pending.unwrap_or(m.id.max(0) as u64),
    )
}
impl std::ops::Index<usize> for History {
    type Output = Message;
    fn index(&self, i: usize) -> &Self::Output {
        &self.items[i]
    }
}

impl History {
    // An in-place edit never changes the row positions. Only structural
    // changes (or falling behind the bounded journal) require a suffix rebuild.
    fn changed(&mut self, index: usize) {
        self.record(Change::Suffix(index));
    }
    fn record(&mut self, change: Change) {
        self.revision += 1;
        if self.changes.len() == JOURNAL {
            self.changes.pop_front();
        }
        self.changes.push_back(change);
    }
    fn recent(&self, previous: u64) -> impl Iterator<Item = &Change> + '_ {
        let n = self.revision.saturating_sub(previous).min(JOURNAL as u64) as usize;
        self.changes.iter().rev().take(n)
    }

    /// Positions in the view *before* a deletion. The normal suffix path
    /// remains available if the view has missed earlier changes.
    pub(crate) fn removal_after(&self, previous: u64) -> Option<&[usize]> {
        let missed = usize::try_from(self.revision.checked_sub(previous)?).ok()?;
        let index = self.changes.len().checked_sub(missed)?;
        match self.changes.get(index)? {
            Change::Remove(indices) => Some(indices),
            _ => None,
        }
    }
    // Walk the journal backwards. Positions in earlier edits and appends
    // shift by the number of messages prepended after the edit.
    pub fn changes_since(&self, previous: u64) -> (usize, usize) {
        if previous > self.revision || self.revision - previous > self.changes.len() as u64 {
            return (0, 0);
        }
        let mut head = 0;
        let mut tail = self.len();
        for change in self.recent(previous) {
            match change {
                Change::Suffix(i) => tail = tail.min(i + head),
                Change::Remove(indices) => tail = tail.min(indices[0] + head),
                Change::Prepend(n) => head += n,
                Change::Edit(_) => (),
            }
        }
        if head >= tail { (0, 0) } else { (head, tail) }
    }
    pub fn structural_from(&self, previous: u64) -> usize {
        let (head, tail) = self.changes_since(previous);
        if head == 0 { tail } else { 0 }
    }
    pub fn edits_since(&self, previous: u64) -> impl Iterator<Item = usize> + '_ {
        let mut shift = 0;
        self.recent(previous).filter_map(move |c| match c {
            Change::Edit(i) => Some(i + shift),
            Change::Prepend(n) => {
                shift += n;
                None
            }
            _ => None,
        })
    }
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &Message> + ExactSizeIterator + '_ {
        self.items.iter().map(Box::as_ref)
    }
    pub fn range(
        &self,
        start: usize,
        count: usize,
    ) -> impl DoubleEndedIterator<Item = &Message> + '_ {
        self.items
            .range(start..start.saturating_add(count).min(self.len()))
            .map(Box::as_ref)
    }
    pub fn after(
        &self,
        id: i32,
    ) -> impl DoubleEndedIterator<Item = &Message> + ExactSizeIterator + '_ {
        let at = self.items.partition_point(|m| m.id > 0 && m.id <= id);
        self.items.range(at..).map(Box::as_ref)
    }
    pub fn first(&self) -> Option<&Message> {
        self.items.front().map(Box::as_ref)
    }
    pub fn len(&self) -> usize {
        self.items.len()
    }
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
    pub fn latest(&self) -> Option<&Message> {
        self.items.back().map(Box::as_ref)
    }
    pub fn last_remote(&self) -> Option<&Message> {
        self.iter().rev().find(|m| m.meta.pending.is_none())
    }
    pub fn position(&self, id: MsgId) -> Option<usize> {
        if id < 0 {
            return self.items.iter().rposition(|m| m.id == id);
        }
        self.items
            .binary_search_by_key(&(false, id as u64), |m| key(m))
            .ok()
    }
    pub fn visible(&self) -> &Self {
        self.lookback.as_ref().map_or(self, |v| &v.history)
    }
    pub fn get(&self, id: MsgId) -> Option<&Message> {
        self.lookback
            .as_ref()
            .and_then(|l| l.history.get(id))
            .or_else(|| self.position(id).map(|i| &self[i]))
    }
    pub fn show_around(
        &mut self,
        anchor: MsgId,
        mut messages: Vec<Message>,
        older_end: bool,
        newer_end: bool,
        now: i64,
    ) -> bool {
        messages.retain(|m| !self.deleted.contains(&m.id));
        let mut history = History::default();
        history.page(messages, older_end, now);
        if history.position(anchor).is_none() {
            return false;
        }
        self.lookback = Some(Box::new(Lookback {
            anchor,
            history,
            thread: false,
            newer_pending: false,
            newer_failed: false,
            latest: newer_end,
        }));
        true
    }
    /// Only live ids can anchor network paging. A local copy may sit
    /// just beyond one edge when the server confirms the end of history.
    pub(crate) fn window_for_copy(
        &self,
        id: MsgId,
        topic: Option<MsgId>,
        mut messages: Vec<Message>,
        older_end: bool,
        newer_end: bool,
        now: i64,
    ) -> Option<Box<Lookback>> {
        if id <= 0 || self.get(id).is_some() || messages.iter().any(|m| m.id == id) {
            return None;
        }
        messages.retain(|m| {
            m.id > 0
                && !self.deleted.contains(&m.id)
                && m.meta.pending.is_none()
                && topic.is_none_or(|top| m.id == top || m.forum_topic() == top)
        });
        let mut history = History::default();
        history.page(messages, older_end, now);
        let (lo, hi) = history.loaded_span()?;
        if id < lo && !older_end || id > hi && !newer_end {
            return None;
        }
        let anchor = topic.or_else(|| {
            history
                .iter()
                .min_by_key(|m| m.id.abs_diff(id))
                .map(|m| m.id)
        })?;
        history.removed_span = Some((lo.min(id), hi.max(id)));
        Some(Box::new(Lookback {
            anchor,
            thread: topic.is_some(),
            history,
            newer_pending: false,
            newer_failed: false,
            latest: newer_end,
        }))
    }
    pub fn extend_window(
        &mut self,
        anchor: MsgId,
        newer: bool,
        mut messages: Vec<Message>,
        end: bool,
        now: i64,
    ) {
        let Some(l) = self.lookback.as_mut().filter(|v| v.anchor == anchor) else {
            return;
        };
        messages.retain(|m| !self.deleted.contains(&m.id));
        if newer {
            l.newer_pending = false;
            l.newer_failed = false;
            let prev = l.history.latest().map(|m| m.id);
            let cursor = l.history.cursor;
            let first = l.history.end;
            let loading = l.history.loading;
            let failed = l.history.load_failed;
            l.history.page(messages, false, now);
            l.history.cursor = cursor;
            l.history.end = first;
            l.history.loading = loading;
            l.history.load_failed = failed;
            l.latest = end || prev == l.history.latest().map(|m| m.id);
        } else {
            l.history.page(messages, end, now);
        }
    }
    fn track_web(&mut self, id: MsgId, before: Option<i64>, after: Option<i64>) {
        if before == after {
            return;
        }
        if let Some(old) = before
            && let Some(ids) = self.pages.get_mut(&old)
        {
            ids.retain(|v| *v != id);
            if ids.is_empty() {
                self.pages.remove(&old);
            }
        }
        if let Some(key) = after {
            self.pages.entry(key).or_default().push(id);
        }
    }

    pub fn refresh_web(&mut self, update: &WebRefresh, changed: &mut Vec<MsgId>) {
        if let Some(l) = &mut self.lookback {
            l.history.refresh_web(update, changed);
        }
        if let Some(pin) = &mut self.pin
            && update.apply(pin)
        {
            changed.push(pin.id);
        }
        let Some(ids) = self.pages.get(&update.id).cloned() else {
            return;
        };
        for id in ids {
            if let Some(i) = self.position(id)
                && update.apply(&mut self.items[i])
            {
                self.track_web(id, Some(update.id), self.items[i].web_id());
                self.record(Change::Edit(i));
                changed.push(id);
            }
        }
    }

    pub fn update(&mut self, id: MsgId, f: impl FnOnce(&mut Message)) {
        if let Some(i) = self.position(id) {
            let old_key = key(&self.items[i]);
            let old_web = self.items[i].web_id();
            f(&mut self.items[i]);
            self.items[i].meta.compact();
            self.track_web(id, old_web, self.items[i].web_id());
            debug_assert_eq!((self.items[i].id, key(&self.items[i])), (id, old_key));
            if let Some(t) = self.items[i].expires {
                self.oldest_expiry = Some(self.oldest_expiry.map_or(t, |old| old.min(t)));
            }
            if let Some(l) = &mut self.lookback
                && l.history.position(id).is_some()
            {
                l.history.upsert(self.items[i].as_ref().clone());
            }
            self.record(Change::Edit(i));
        } else if let Some(l) = &mut self.lookback {
            l.history.update(id, f);
        }
    }
    pub fn remember_tail(&mut self) {
        if !self.initial {
            return;
        }
        if let Some(r) = &mut self.recovery {
            r.failed = false;
            return;
        }
        let after = self.last_remote().map_or(0, |m| m.id);
        self.recovery = Some(Recovery {
            after,
            ..Default::default()
        });
    }
    pub fn recover(
        &mut self,
        ticket: Ticket,
        after: MsgId,
        messages: Vec<Message>,
        end: bool,
        now: i64,
    ) {
        if !self
            .recovery
            .as_ref()
            .is_some_and(|r| r.waiting == Some(ticket) && r.after == after)
        {
            return;
        }
        let mut high = after;
        for message in messages {
            if message.id <= after {
                continue;
            }
            high = high.max(message.id);
            if message.expires.is_some_and(|t| t <= now) || self.deleted.contains(&message.id) {
                continue;
            }
            if let Some(i) = self.position(message.id)
                && self[i].edit_time >= message.edit_time
            {
                continue;
            }
            let newer = self
                .get(message.id)
                .filter(|m| m.edit_time > message.edit_time)
                .cloned()
                .unwrap_or(message);
            self.upsert(newer);
        }
        self.recovery = if end || high == after {
            None
        } else {
            Some(Recovery {
                after: high,
                ..Default::default()
            })
        };
    }
    pub fn edit_loaded(&mut self, msg: Message) {
        if self.deleted.contains(&msg.id) {
            return;
        }
        if let Some(pin) = &mut self.pin
            && pin.id == msg.id
            && pin.edit_time <= msg.edit_time
        {
            pin.clone_from(&msg);
        }
        if self.position(msg.id).is_some() {
            self.upsert(msg);
        } else if let Some(l) = self.lookback.as_mut() {
            l.history.edit_loaded(msg);
        }
    }
    // Names are snapshots, not live references to a mutable user profile.
    // Reuse exact matches and never replace a historic display name on rename.
    fn prepare(&mut self, msg: &mut Message) {
        msg.meta.compact();
        if msg.sender == 0 || msg.author.is_empty() || msg.expires.is_some() {
            return;
        }
        if let Some(name) = self.authors.get(&msg.sender).and_then(Weak::upgrade)
            && name == msg.author
        {
            msg.author = name;
            return;
        }
        if self.authors.len() >= 256 {
            self.authors.clear();
        }
        self.authors.insert(msg.sender, Arc::downgrade(&msg.author));
    }
    pub fn upsert(&mut self, mut msg: Message) -> bool {
        if self.deleted.contains(&msg.id) {
            return false;
        }
        self.prepare(&mut msg);
        if let Some(l) = &mut self.lookback {
            if l.history.position(msg.id).is_some() {
                l.history.upsert(msg.clone());
                if msg.id > 0 && msg.id < self.cursor {
                    return false;
                }
            } else if l.thread {
                if l.latest && msg.in_thread(l.anchor, |id| l.history.position(id).is_some()) {
                    l.history.upsert(msg.clone());
                }
            } else if l.latest && msg.id > 0 && l.history.latest().is_some_and(|m| m.id < msg.id) {
                l.history.upsert(msg.clone());
            }
        }
        if let Some(t) = msg.expires {
            self.oldest_expiry = Some(self.oldest_expiry.map_or(t, |old| old.min(t)));
        }
        if self.items.back().is_none_or(|last| key(last) < key(&msg)) {
            self.changed(self.len());
            self.track_web(msg.id, None, msg.web_id());
            self.items.push_back(Box::new(msg));
            return true;
        }
        match self.items.binary_search_by_key(&key(&msg), |m| key(m)) {
            Ok(idx) => {
                let prev = &self[idx];
                if msg.edit_time.unwrap_or_default() < prev.edit_time.unwrap_or_default() {
                    return false;
                }
                if prev != &msg {
                    self.track_web(msg.id, prev.web_id(), msg.web_id());
                    *self.items[idx] = msg;
                    self.record(Change::Edit(idx));
                }
                false
            }
            Err(i) => {
                self.track_web(msg.id, None, msg.web_id());
                self.items.insert(i, Box::new(msg));
                self.changed(i);
                true
            }
        }
    }

    pub fn page(&mut self, mut data: Vec<Message>, end: bool, now: i64) {
        self.loading = false;
        self.load_failed = false;
        self.initial = true;
        self.end = end;
        if let Some(min) = data.iter().filter(|m| m.id > 0).map(|m| m.id).min() {
            if self.cursor != 0 && min >= self.cursor {
                self.end = true;
            }
            if self.cursor == 0 || min < self.cursor {
                self.cursor = min;
            }
        } else {
            self.end = true;
        }
        data.retain(|m| {
            !self.deleted.contains(&m.id) && m.id > 0 && m.expires.is_none_or(|t| t > now)
        });
        data.sort_unstable_by_key(key);
        data.dedup_by_key(|m| m.id);
        for item in &mut data {
            self.prepare(item);
        }
        if let Some(t) = data.iter().filter_map(|m| m.expires).min() {
            self.oldest_expiry = Some(self.oldest_expiry.map_or(t, |old| old.min(t)));
        }
        if data.is_empty() {
            return;
        }
        let before = self.len();
        if self.is_empty() || self.latest().is_some_and(|v| key(v) < key(&data[0])) {
            for m in &data {
                self.track_web(m.id, None, m.web_id());
            }
            self.items.extend(data.into_iter().map(Box::new));
            self.changed(before);
            return;
        }
        // A page often contains the boundary message or an edit already
        // delivered by the update stream. Never replace newer local data.
        let left = data.partition_point(|m| key(m) < key(&self[0]));
        for msg in data.drain(left..) {
            if let Some(i) = self.position(msg.id) {
                if msg.edit_time > self[i].edit_time {
                    self.track_web(msg.id, self[i].web_id(), msg.web_id());
                    *self.items[i] = msg;
                    self.record(Change::Edit(i));
                }
            } else {
                let i = self.items.partition_point(|m| key(m) < key(&msg));
                self.track_web(msg.id, None, msg.web_id());
                self.items.insert(i, Box::new(msg));
                self.changed(i);
            }
        }
        if left > 0 {
            self.items.reserve(left);
            for m in data.into_iter().rev() {
                self.track_web(m.id, None, m.web_id());
                self.items.push_front(Box::new(m));
            }
            self.record(Change::Prepend(left));
        }
    }

    /// Span of this loaded window, including endpoints that were since
    /// deleted. Used only for local display, never for network pagination.
    pub(crate) fn loaded_span(&self) -> Option<(MsgId, MsgId)> {
        let Some(first) = self.iter().find(|m| m.id > 0).map(|m| m.id) else {
            return self.removed_span;
        };
        let last = self.iter().rev().find(|m| m.id > 0).map_or(first, |m| m.id);
        Some(
            self.removed_span
                .map_or((first, last), |(lo, hi)| (lo.min(first), hi.max(last))),
        )
    }

    pub fn remove(&mut self, ids: &[MsgId]) {
        if ids.is_empty() {
            return;
        }
        if let Some(l) = &mut self.lookback {
            l.history.remove(ids);
        }
        self.deleted
            .extend(ids.iter().copied().filter(|id| *id > 0));
        if self.pin.as_ref().is_some_and(|m| ids.contains(&m.id)) {
            self.pin = None;
        }
        if self.is_empty() {
            return;
        }
        // A large clearing operation merits one sequential pass. Keep the
        // common small server update off the full-history hash lookup path.
        if ids.len() > 1024 && ids.len() > self.len() / 16 {
            let local: HashSet<_> = ids.iter().copied().filter(|&id| id <= 0).collect();
            let keep = |id: MsgId| {
                if id > 0 {
                    !self.deleted.contains(&id)
                } else {
                    !local.contains(&id)
                }
            };
            self.removed_span = self.loaded_span();
            let old = self.len();
            self.items.retain(|m| keep(m.id));
            if self.len() != old {
                self.pages.retain(|_, entries| {
                    entries.retain(|&id| keep(id));
                    !entries.is_empty()
                });
                self.changed(0);
            }
            return;
        }
        let mut positions: Vec<_> = ids.iter().filter_map(|&id| self.position(id)).collect();
        if positions.is_empty() {
            return;
        }
        self.removed_span = self.loaded_span();
        positions.sort_unstable();
        positions.dedup();
        let start = positions[0];
        let last = *positions.last().unwrap();
        let mut patchable = positions.len() <= 1024;
        for &i in &positions {
            if !self.pages.is_empty() {
                self.track_web(self.items[i].id, self.items[i].web_id(), None);
            }
            // Regroup any albums whose members can become adjacent.
            if patchable
                && (self.items[i].meta.album.is_some()
                    || (i > 0 && self.items[i - 1].meta.album.is_some())
                    || self
                        .items
                        .get(i + 1)
                        .is_some_and(|m| m.meta.album.is_some()))
            {
                patchable = false;
            }
        }
        if positions.len() == last - start + 1 {
            self.items.drain(start..=last);
        } else if positions.len() <= 8 {
            for &i in positions.iter().rev() {
                self.items.remove(i);
            }
        } else {
            // Walk the pointer deque once without looking up each message.
            let mut i = 0;
            let mut targets = positions.iter().copied().peekable();
            self.items.retain(|_| {
                let keep = targets.next_if_eq(&i).is_none();
                i += 1;
                keep
            });
        }
        if patchable {
            self.record(Change::Remove(positions.into_boxed_slice()));
        } else {
            self.changed(start);
        }
    }
    pub fn discard_pending(&mut self, ticket: Ticket) {
        if let Some(l) = &mut self.lookback {
            l.history.discard_pending(ticket);
        }
        if let Some(i) = self
            .items
            .iter()
            .rposition(|m| m.meta.pending == Some(ticket))
        {
            self.track_web(self.items[i].id, self.items[i].web_id(), None);
            self.items.remove(i);
            self.changed(i);
        }
    }
    pub fn failed(&mut self, ticket: Ticket) {
        if let Some(l) = &mut self.lookback {
            l.history.failed(ticket);
        }
        if let Some(i) = self
            .items
            .iter()
            .rposition(|m| m.meta.pending == Some(ticket))
        {
            self.items[i].failed = true;
            self.record(Change::Edit(i));
        }
    }
    pub fn expired_ids(&mut self, now: i64) -> Vec<MsgId> {
        let mut ids = self
            .lookback
            .as_mut()
            .map_or_else(Vec::new, |l| l.history.expired_ids(now));
        if self.oldest_expiry.is_some_and(|t| t <= now) {
            let mut next = None;
            for m in &self.items {
                if let Some(at) = m.expires {
                    if at <= now {
                        ids.push(m.id);
                    } else {
                        next = Some(next.map_or(at, |old: i64| old.min(at)));
                    }
                }
            }
            self.oldest_expiry = next;
        }
        if let Some(m) = &self.pin
            && m.expires.is_some_and(|t| t <= now)
            && !ids.contains(&m.id)
        {
            ids.push(m.id);
        }
        ids
    }
    pub fn next_expiry(&self) -> Option<i64> {
        [
            self.oldest_expiry,
            self.pin.as_ref().and_then(|m| m.expires),
            self.lookback.as_ref().and_then(|l| l.history.next_expiry()),
        ]
        .into_iter()
        .flatten()
        .min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn m(id: i32) -> Message {
        Message {
            id,
            chat: 43,
            text: id.to_string(),
            ..Default::default()
        }
    }
    #[test]
    fn journal_reports_only_the_affected_suffix() {
        let mut h = History::default();
        h.page((1..=1000).map(m).collect(), false, 0);
        let a = h.revision;
        h.upsert(m(1001));
        h.upsert(m(1002));
        h.upsert(m(1002));
        assert_eq!(h.revision, a + 2);
        h.update(22, |m| m.views = Some(1));
        h.upsert(Message {
            edit_time: Some(1),
            ..m(1)
        });
        assert_eq!(h.edits_since(a).collect::<Vec<_>>(), [0, 21]);
        assert_eq!(h.structural_from(a), 1000);
        h.remove(&[1002, 994, 501]);
        assert_eq!(h.structural_from(a), 500);
        for i in 1003..1132 {
            h.upsert(m(i));
        }
        assert_eq!(h.structural_from(a), 0);
        assert_eq!(h.structural_from(h.revision - 1), h.len() - 1);
    }
    #[test]
    fn deletion_spans_are_local_to_loaded_pages_and_do_not_move_telegram_cursors() {
        let mut h = History::default();
        h.page((5000..5011).map(m).collect(), false, 0);
        assert!(h.show_around(100, (95..=105).map(m).collect(), false, false, 0));
        h.remove(&(1..=4800).collect::<Vec<_>>());
        assert_eq!(h.loaded_span(), Some((5000, 5010)));
        assert_eq!(h.cursor, 5000);
        assert!(h.visible().is_empty());
        assert_eq!(h.visible().loaded_span(), Some((95, 105)));
        assert_eq!(h.visible().cursor, 95);
        assert!(h.show_around(4820, (4811..4830).map(m).collect(), false, false, 0));
        assert_eq!(h.visible().loaded_span(), Some((4811, 4829)));
        h.remove(&[4811, 4829]);
        h.extend_window(4820, true, (4830..=4841).map(m).collect(), false, 0);
        assert_eq!(h.visible().loaded_span(), Some((4811, 4841)));
        assert_eq!(h.visible().cursor, 4811);
        assert_eq!(h.loaded_span(), Some((5000, 5010)));
    }
    #[test]
    fn edits_and_deletes_during_page_request() {
        let mut h = History::default();
        h.upsert(Message {
            edit_time: Some(99),
            text: "правка".into(),
            ..m(5)
        });
        h.remove(&[4]);
        h.page((1..=6).rev().map(m).collect(), false, 0);
        assert_eq!(h.len(), 5);
        assert_eq!(h.get(5).unwrap().text, "правка");
        assert!(h.get(4).is_none());
        assert_eq!(h.cursor, 1);
        assert!(!h.upsert(m(4)));
    }
    #[test]
    fn deletion_positions_are_unique_old_indices_and_stop_at_album_boundaries() {
        let mut h = History::default();
        h.page((1..=1000).map(m).collect(), true, 0);
        h.update(700, |m| m.meta.album = Some(100));
        let revision = h.revision;
        h.remove(&[
            111, 150, 111, 91, 400, 601, 151, 972, 849, 835, 90, 151, 9999,
        ]);
        assert_eq!(
            h.removal_after(revision),
            Some([89, 90, 110, 149, 150, 399, 600, 834, 848, 971].as_slice())
        );
        assert_eq!(h.structural_from(revision), 89);
        assert_eq!(h.len(), 990);
        assert!(!h.upsert(m(9999)));
        let next = h.revision;
        h.remove(&[699, 702]);
        assert!(h.removal_after(next).is_none());
        assert_eq!(h.removal_after(revision).unwrap()[0], 89);
        assert!(h.removal_after(h.revision + 1).is_none());
        for id in 2000..2101 {
            h.upsert(m(id));
        }
        assert!(h.removal_after(revision).is_none());
    }
    #[test]
    fn full_clear_preserves_unspecified_pending_items_and_rejects_old_pages() {
        let mut h = History::default();
        h.page((1..=3000).map(m).collect(), false, 0);
        for i in 1..=2 {
            let mut stub = m(-i);
            stub.meta.pending = Some(i as u64);
            h.upsert(stub);
        }
        h.pin = Some(m(1001));
        let mut ids = (1..=3000).collect::<Vec<_>>();
        ids.extend([-1, 1, 2, 1001]);
        h.remove(&ids);
        assert!(h.pin.is_none());
        h.page((1..=100).map(m).collect(), true, 0);
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].id, -2);
        assert_eq!(h[0].meta.pending, Some(2));
    }
    #[test]
    fn out_of_order_ack_and_incoming_message() {
        let mut h = History::default();
        h.upsert(Message {
            meta: crate::model::MessageFields {
                pending: Some(1),
                ..Default::default()
            }
            .into(),
            ..m(-1)
        });
        h.upsert(m(12));
        h.page(vec![m(10), m(11), m(12)], false, 0);
        assert_eq!(h.latest().unwrap().id, -1);
        h.discard_pending(1);
        h.upsert(m(12));
        assert_eq!(h.len(), 3);
        assert_eq!(h.latest().unwrap().id, 12);
    }
    #[test]
    fn expiring_messages_cannot_be_restored_by_late_page() {
        let mut h = History::default();
        h.upsert(Message {
            expires: Some(10),
            ..m(2)
        });
        assert!(h.expired_ids(9).is_empty());
        let ids = h.expired_ids(10);
        assert_eq!(ids, vec![2]);
        h.remove(&ids);
        h.page(vec![m(1), m(2)], false, 11);
        assert_eq!(h.len(), 1);
    }
}

#[cfg(test)]
mod recovery_tests {
    use super::*;
    fn row(id: i32) -> Message {
        Message {
            chat: 1,
            id,
            text: id.to_string(),
            ..Default::default()
        }
    }
    #[test]
    fn reconnect_fills_a_gap_with_concurrent_edits_arrivals_and_expiration() {
        let mut h = History::default();
        h.page((500..=600).map(row).collect(), false, 0);
        h.remember_tail();
        h.upsert(row(699));
        h.upsert(row(701));
        h.remember_tail();
        assert_eq!(h.recovery.as_ref().unwrap().after, 600);
        h.recovery.as_mut().unwrap().waiting = Some(77);
        h.recover(76, 600, vec![row(673)], true, 0);
        assert!(h.get(673).is_none());
        h.remove(&[679]);
        h.recover(77, 600, (601..=680).map(row).collect(), false, 0);
        assert_eq!(h.recovery.as_ref().unwrap().after, 680);
        h.update(699, |m| {
            m.text = "new".into();
            m.edit_time = Some(321);
        });
        let mut tail = (681..=701).map(row).collect::<Vec<_>>();
        tail[0].expires = Some(15);
        h.recovery.as_mut().unwrap().waiting = Some(79);
        h.recover(79, 680, tail, true, 16);
        assert!(h.recovery.is_none());
        assert_eq!(h.len(), 200);
        assert_eq!(h.cursor, 500);
        assert!(!h.end);
        assert_eq!(&h.get(699).unwrap().text, "new");
        assert!(h.get(679).is_none() && h.get(681).is_none());
        assert_eq!(h.last_remote().unwrap().id, 701);
    }
    #[test]
    fn page_with_only_expired_rows_advances_without_looping() {
        let mut h = History::default();
        h.page(vec![row(94)], true, 0);
        h.remember_tail();
        h.recovery.as_mut().unwrap().waiting = Some(49);
        let mut expired = row(95);
        expired.expires = Some(1);
        h.recover(49, 94, vec![expired], false, 3);
        assert_eq!(h.recovery.as_ref().unwrap().after, 95);
        h.recovery.as_mut().unwrap().waiting = Some(50);
        h.recover(50, 95, vec![row(94)], false, 3);
        assert!(h.recovery.is_none());
        assert_eq!(h.len(), 1);
    }
}

#[cfg(test)]
mod author_tests {
    use super::*;
    #[test]
    fn author_sharing_is_bounded_and_keeps_renamed_messages_intact() {
        let row = |id: i32, sender: i64, name: &str| Message {
            id,
            sender,
            author: name.into(),
            ..Default::default()
        };
        let mut h = History::default();
        h.page(vec![row(2, 88, "Имя"), row(1, 88, "Имя")], false, 0);
        h.upsert(row(3, 88, "Имя"));
        assert!(Arc::ptr_eq(&h[0].author, &h[1].author));
        assert!(Arc::ptr_eq(&h[1].author, &h[2].author));
        h.upsert(row(4, 88, "Другое имя"));
        assert_eq!(&*h[0].author, "Имя");
        assert_eq!(&*h[3].author, "Другое имя");
        for i in 5..2000 {
            h.upsert(row(i, i as i64, "Имя"));
        }
        assert!(h.authors.len() <= 256);
        let mut temporary = row(2000, 8000, "Секунда");
        temporary.expires = Some(1);
        h.upsert(temporary);
        assert!(!h.authors.contains_key(&8000));
    }
}

#[cfg(test)]
mod web_tests {
    use super::*;
    use crate::model::{Media, MediaKind, WebCard, WebSize};
    fn row(id: i32, key: i64) -> Message {
        Message {
            id,
            chat: 101,
            text: "См. статью".into(),
            media: Media {
                kind: MediaKind::Web,
                web: Some(Box::new(WebCard {
                    id: key,
                    above: true,
                    size: WebSize::Small,
                    pending: true,
                    ..Default::default()
                })),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        }
    }
    #[test]
    fn updates_address_only_loaded_previews_across_older_pages_and_edits() {
        let mut h = History::default();
        h.page(vec![row(6, 10), row(11, 10)], false, 0);
        h.page(vec![row(4, 10), row(6, 11), row(8, 10)], false, 0);
        h.upsert(row(9, 10));
        h.upsert(row(12, 10));
        h.update(4, |m| m.media = Default::default());
        h.upsert(row(8, 12));
        let mut edit = row(6, 13);
        edit.edit_time = Some(123);
        h.page(vec![edit], false, 0);
        h.remove(&[9]);
        assert!(h.show_around(
            5,
            vec![row(3, 10), row(5, 10), row(11, 10)],
            false,
            false,
            0
        ));
        h.pin = Some(row(11, 10));
        let mut changed = Vec::new();
        let mut update = WebRefresh {
            channel: Some(-1_000_000_000_555),
            id: 10,
            media: Media {
                kind: MediaKind::Web,
                title: "Готово".into(),
                web: Some(Box::new(WebCard {
                    id: 10,
                    large_default: true,
                    photo: Some(42),
                    ..Default::default()
                })),
                ..Default::default()
            }
            .into(),
        };
        h.refresh_web(&update, &mut changed);
        assert!(changed.is_empty());
        update.channel = None;
        let before = h.revision;
        h.refresh_web(&update, &mut changed);
        changed.sort_unstable();
        changed.dedup();
        assert_eq!(changed, [3, 5, 11, 12]);
        assert_eq!(h.structural_from(before), h.len());
        assert_eq!(h.pin.as_ref().unwrap().media.title, "Готово");
        for id in &changed {
            let card = h.get(*id).unwrap().media.web.as_ref().unwrap();
            assert!(!card.pending && card.above && !card.large());
        }
        assert_eq!(h.get(4).unwrap().web_id(), None);
        assert_eq!(h.get(6).unwrap().web_id(), Some(13));
        assert_eq!(h.get(8).unwrap().web_id(), Some(12));
        assert!(h.get(9).is_none());
        changed.clear();
        h.refresh_web(&update, &mut changed);
        assert!(changed.is_empty());
        update.media = Default::default();
        h.refresh_web(&update, &mut changed);
        assert!(!h.pages.contains_key(&10));
        assert!(h.visible().pages.is_empty());
        assert_eq!(h.get(5).unwrap().text, "См. статью");
        assert!(h.get(11).unwrap().media.web.is_none());
        h.remove(&[1, 2, 3, 4, 5, 6, 7, 8, 10, 11, 12]);
        assert!(h.pages.is_empty());
    }
}
