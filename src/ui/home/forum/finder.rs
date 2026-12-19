//! A small in-memory index of topic titles that were already visible to this
//! profile. Never index message previews, authors, drafts or attachment names.
use super::*;
use crate::telegram::TopicNotice;
use std::cmp::Reverse;
pub(in crate::ui::home) type Key = (ChatId, MsgId);
const LIMIT: usize = 768;
const SHOW: usize = 96;

pub(in crate::ui::home) struct Item {
    pub title: String,
    folded: String,
    color: u32,
    emoji: Option<i64>,
    pub closed: bool,
    pub pinned: bool,
    stamp: u64,
}
impl Item {
    pub(in crate::ui::home) fn badge(&self, top: MsgId) -> Badge<'_> {
        Badge {
            emoji: self.emoji,
            color: self.color,
            label: &self.title,
            general: top == 1,
        }
    }
}

fn fold(text: &str) -> String {
    text.trim().to_lowercase().replace('ё', "е")
}
pub(in crate::ui::home) fn allowed(c: &Chat) -> bool {
    c.forum && c.kind == Kind::Group && !c.left
}

#[derive(Default)]
pub(in crate::ui::home) struct Finder {
    entries: HashMap<Key, Item>,
    stamp: u64,
    dirty: bool,
    query: String,
    pub hits: Vec<Key>,
    pub groups: Vec<ChatId>,
    pub cursor: Option<Key>,
    pub selection_lost: bool,
    pub pending: Option<Pending>,
}
pub(in crate::ui::home) struct Pending {
    pub key: Key,
    pub ticket: Ticket,
    pub origin: (Option<ChatId>, Option<MsgId>),
    pub query: String,
    pub title: String,
}
impl Finder {
    pub(in crate::ui::home) fn get(&self, key: Key) -> Option<&Item> {
        self.entries.get(&key)
    }
    pub(in crate::ui::home) fn reset(&mut self) {
        if !self.entries.is_empty() || !self.query.is_empty() || self.pending.is_some() {
            *self = Self::default()
        }
    }
    pub(in crate::ui::home) fn forget(&mut self, key: Key) {
        if self.entries.remove(&key).is_some() {
            self.dirty = true;
        }
        if self.cursor == Some(key) {
            self.cursor = None;
            self.selection_lost = true;
        }
    }
    pub(super) fn observe(&mut self, chat: ChatId, t: &Topic) {
        let key = (chat, t.id);
        if t.hidden || chat == 0 || t.id <= 0 || t.title.trim().is_empty() {
            self.forget(key);
            return;
        }
        let title: String = t
            .title
            .chars()
            .take(128)
            .filter(|c| !c.is_control())
            .collect();
        if title.trim().is_empty() {
            self.forget(key);
            return;
        }
        if self.entries.get(&key).is_some_and(|old| {
            old.title == title
                && old.closed == t.closed
                && old.emoji == t.emoji
                && old.color == t.color
                && old.pinned == t.pinned
        }) {
            return;
        }
        if !self.entries.contains_key(&key)
            && self.entries.len() >= LIMIT
            && let Some(earliest) = self
                .entries
                .iter()
                .min_by_key(|(_, item)| item.stamp)
                .map(|(k, _)| *k)
        {
            self.forget(earliest);
        }
        self.stamp = self.stamp.wrapping_add(1);
        self.entries.insert(
            key,
            Item {
                folded: fold(&title),
                title,
                emoji: t.emoji,
                color: t.color,
                closed: t.closed,
                pinned: t.pinned,
                stamp: self.stamp,
            },
        );
        self.dirty = true;
    }
    pub(super) fn notice(&mut self, chat: ChatId, notice: &TopicNotice) {
        match notice {
            TopicNotice::Deleted(top) => self.forget((chat, *top)),
            TopicNotice::Pinned(top, pinned) => {
                if let Some(item) = self.entries.get_mut(&(chat, *top)) {
                    item.pinned = *pinned;
                    self.dirty = true;
                }
            }
            TopicNotice::Order(Some(order)) => {
                for (&(id, _), item) in &mut self.entries {
                    if chat == id {
                        item.pinned = false;
                    }
                }
                for &top in order.iter().rev() {
                    if let Some(item) = self.entries.get_mut(&(chat, top)) {
                        self.stamp = self.stamp.wrapping_add(1);
                        item.stamp = self.stamp;
                        item.pinned = true;
                    }
                }
                self.dirty = true;
            }
            TopicNotice::Edited {
                top,
                hidden,
                title,
                closed,
                emoji,
            } => {
                let key = (chat, *top);
                if *hidden == Some(true) || title.as_ref().is_some_and(|s| s.trim().is_empty()) {
                    self.forget(key);
                    return;
                }
                if let Some(item) = self.entries.get_mut(&key) {
                    if let Some(name) = title {
                        item.title = name.chars().take(128).filter(|c| !c.is_control()).collect();
                        item.folded = fold(&item.title);
                        if item.folded.is_empty() {
                            self.forget(key);
                            return;
                        }
                    }
                    if let Some(closed) = closed {
                        item.closed = *closed;
                    }
                    if let Some(id) = emoji {
                        item.emoji = (*id != 0).then_some(*id);
                    }
                    self.dirty = true;
                }
            }
            _ => {}
        }
    }
    pub(in crate::ui::home) fn invalidate(&mut self) {
        self.dirty = true
    }
    pub(in crate::ui::home) fn refresh(
        &mut self,
        query: &str,
        chats: &HashMap<ChatId, Chat>,
        order: &[ChatId],
        local: &Local,
    ) {
        let query = query.trim();
        if self.query != query {
            self.query.clear();
            self.query.push_str(query);
            self.selection_lost = false;
            self.cursor = None;
            self.dirty = true;
        }
        if !self.dirty {
            return;
        }
        self.dirty = false;
        self.hits.clear();
        self.groups.clear();
        if query.is_empty()
            || query.starts_with('@')
            || query.len() > 512
            || self.entries.is_empty() && !query.starts_with('#')
        {
            return;
        }
        let q = fold(query.trim_start_matches('#'));
        let alternate = preferences::wrong_layout(&q);
        let mut scored = Vec::new();
        for (&key, item) in &self.entries {
            let Some(c) = chats.get(&key.0).filter(|c| allowed(c)) else {
                continue;
            };
            if local.hidden.contains(&key) || local.ignored.contains(&key.0) {
                continue;
            }
            let rank = |q: &str| {
                if q.is_empty() || item.folded == q {
                    return Some(0);
                }
                if item.folded.starts_with(q) {
                    return Some(1);
                }
                if item.folded.contains(q) {
                    return Some(2);
                }
                if !q.contains(char::is_whitespace) {
                    return None;
                }
                let group = local.aliases.get(&c.id).unwrap_or(&c.title);
                let group = fold(group);
                let mut title = false;
                for word in q.split_whitespace() {
                    if item.folded.contains(word) {
                        title = true;
                    } else if !group.contains(word) {
                        return None;
                    }
                }
                title.then_some(3)
            };
            if let Some(score) = rank(&q).or_else(|| {
                (alternate != q)
                    .then(|| rank(&alternate))
                    .flatten()
                    .map(|v| v + 4)
            }) {
                scored.push((score, !item.pinned, Reverse(item.stamp), key));
            }
        }
        scored.sort_unstable();
        self.hits
            .extend(scored.iter().take(SHOW).map(|(_, _, _, key)| *key));
        if query.starts_with('#') {
            let shown: HashSet<_> = self.hits.iter().map(|k| k.0).collect();
            for &chat in order {
                let Some(c) = chats.get(&chat).filter(|v| allowed(v)) else {
                    continue;
                };
                if shown.contains(&chat) || local.ignored.contains(&chat) {
                    continue;
                }
                if !q.is_empty() {
                    let name = fold(local.aliases.get(&chat).unwrap_or(&c.title));
                    if ![&q, &alternate].iter().any(|s| {
                        name.contains(s.as_str()) || c.username.to_lowercase().contains(s.as_str())
                    }) {
                        continue;
                    }
                }
                self.groups.push(chat);
                if self.groups.len() == SHOW {
                    break;
                }
            }
        }
        if self.cursor.is_some_and(|v| !self.hits.contains(&v)) {
            self.selection_lost = true;
            self.cursor = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn groups() -> HashMap<ChatId, Chat> {
        [(-1, "Школа"), (-2, "Студия")]
            .into_iter()
            .map(|(id, title)| {
                (
                    id,
                    Chat {
                        id,
                        title: title.into(),
                        kind: Kind::Group,
                        forum: true,
                        ..Default::default()
                    },
                )
            })
            .collect()
    }
    fn topic(id: MsgId, title: &str) -> Topic {
        Topic {
            id,
            title: title.into(),
            ..Default::default()
        }
    }
    #[test]
    fn topics_are_scoped_to_group_and_only_visible_titles_are_indexed() {
        let mut g = groups();
        let mut local = Local::default();
        let mut f = Finder::default();
        let mut v = topic(91, "Расчёты");
        v.preview = Some(Box::new(crate::telegram::TopicPreview {
            author: "Наташа".into(),
            body: "Список участников".into(),
            ..Default::default()
        }));
        for chat in [-1, -2] {
            f.observe(chat, &v);
        }
        local.aliases.insert(-2, "Художники".into());
        for q in ["Наташа", "участников", "студия расчеты", "@расчеты"]
        {
            f.refresh(q, &g, &[-1, -2], &local);
            assert!(f.hits.is_empty(), "{q}");
        }
        f.refresh("художники расчеты", &g, &[-1, -2], &local);
        assert_eq!(f.hits, [(-2, 91)]);
        f.refresh("расчёты", &g, &[-1, -2], &local);
        assert_eq!(f.hits, [(-2, 91), (-1, 91)]);
        local.hidden.insert((-1, 91));
        f.invalidate();
        f.refresh("расчёты", &g, &[-1, -2], &local);
        assert_eq!(f.hits, [(-2, 91)]);
        local.ignored.insert(-2);
        f.refresh("#", &g, &[-1, -2], &local);
        assert!(f.hits.is_empty() && f.groups == [-1]);
        g.get_mut(&-1).unwrap().left = true;
        f.invalidate();
        f.refresh("#", &g, &[-1, -2], &local);
        assert!(f.hits.is_empty() && f.groups.is_empty());
    }

    #[test]
    fn pinned_order_is_stable_and_exact_names_beat_partial_matches() {
        let mut f = Finder::default();
        let g = groups();
        let local = Local::default();
        for (id, s) in [(68, "Итоги"), (44, "Итоги курса"), (23, "Все итоги")]
        {
            f.observe(-1, &topic(id, s));
        }
        f.notice(-1, &TopicNotice::Order(Some(vec![44, 23])));
        f.refresh("#", &g, &[], &local);
        assert_eq!(f.hits, [(-1, 44), (-1, 23), (-1, 68)]);
        f.notice(-1, &TopicNotice::Pinned(44, false));
        f.observe(-1, &topic(68, "Итоги"));
        f.refresh("#", &g, &[], &local);
        assert_eq!(f.hits, [(-1, 23), (-1, 44), (-1, 68)]);
        f.refresh("#итоги", &g, &[], &local);
        assert_eq!(f.hits, [(-1, 68), (-1, 44), (-1, 23)]);
        f.cursor = Some((-1, 44));
        f.notice(
            -1,
            &TopicNotice::Edited {
                top: 44,
                title: Some("Другое".into()),
                closed: None,
                hidden: None,
                emoji: None,
            },
        );
        f.refresh("#итоги", &g, &[], &local);
        assert!(f.cursor.is_none() && f.selection_lost);
        f.refresh("#др", &g, &[], &local);
        assert_eq!(f.hits, [(-1, 44)]);
        assert!(!f.selection_lost);
    }
    #[test]
    fn bounded_index_forgets_old_and_hidden_topics_and_caps_results() {
        let mut f = Finder::default();
        for id in 1..=LIMIT as i32 + 1 {
            f.observe(-1, &topic(id, "Мастерская"));
        }
        assert_eq!(f.entries.len(), LIMIT);
        assert!(f.get((-1, 1)).is_none());
        f.observe(
            -1,
            &Topic {
                hidden: true,
                ..topic(2, "Общая")
            },
        );
        assert!(f.get((-1, 2)).is_none());
        f.refresh("#", &groups(), &[], &Local::default());
        assert_eq!(f.hits.len(), SHOW);
        assert_eq!(f.hits[0], (-1, LIMIT as i32 + 1));
        f.reset();
        assert!(f.hits.is_empty() && f.entries.is_empty());
    }
}
