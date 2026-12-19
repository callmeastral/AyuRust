//! No search database. Keep a transient offset into each bounded copy, never
//! a duplicate of the text. The UI rechecks visibility before showing results.
use super::*;
use zeroize::Zeroizing;

mod highlight;
mod needle;
use needle::Needle;

#[derive(Default)]
pub(super) struct Matches {
    generation: Option<u64>,
    filters: Zeroizing<Vec<String>>,
    allowed: HashMap<(ChatId, MsgId), bool>,
    started: Option<Instant>,
    pub(super) pending: bool,
    needle: Needle,
    card: highlight::Card,
    offsets: HashMap<(ChatId, MsgId), Option<usize>>,
}
impl Matches {
    pub(super) fn begin(&mut self, query: &str, generation: u64) {
        self.started = None;
        self.pending = false;
        let same = self.generation == Some(generation);
        let changed = self.needle.replace(query.trim());
        if changed.is_some() || !same {
            self.card = Default::default();
        }
        if !same {
            self.generation = Some(generation);
            self.allowed.clear();
            self.offsets.clear();
        } else if let Some(extends) = changed {
            if extends {
                self.offsets.retain(|_, location| location.is_none());
            } else {
                self.offsets.clear();
            }
        }
    }
    pub(super) fn filters(&mut self, words: &[String]) {
        if self.filters.as_slice() != words {
            self.allowed.clear();
            self.filters = Zeroizing::new(words.to_vec());
        }
    }
    // Do at least one uncached item on each pass. Remaining work is resumed
    // on repaint. No worker or cloned snapshot can outlive a profile lock.
    fn work(&mut self) -> bool {
        if self.pending {
            return false;
        }
        if let Some(t) = self.started {
            if t.elapsed() >= Duration::from_micros(770) {
                self.pending = true;
                return false;
            }
        } else {
            self.started = Some(Instant::now());
        }
        true
    }
    pub(super) fn eligible(
        &mut self,
        v: &CopyText,
        c: &Chat,
        local: &Local,
        prefs: &Prefs,
    ) -> bool {
        // Never cache chat permissions, blocked senders, hidden rows or current
        // filter enablement. Cache only the keyword check on immutable text.
        if !v.available(c, local, prefs) {
            return false;
        }
        if !local.filter_words(c.kind, prefs) {
            return true;
        }
        let key = (v.chat, v.id);
        if let Some(allowed) = self.allowed.get(&key) {
            return *allowed;
        }
        if !self.work() {
            return false;
        }
        let allowed = local.allowed_words(&v.body);
        self.allowed.insert(key, allowed);
        allowed
    }
    /// Offsets count original characters, including for expanding lowercase mappings.
    pub(super) fn hit(&mut self, d: &Desk, c: &Chat, v: &CopyText) -> Option<usize> {
        if self.needle.is_empty() {
            return Some(0);
        }
        if !self.offsets.contains_key(&(v.chat, v.id)) && !self.work() {
            return None;
        }
        let needle = &self.needle;
        let body = self
            .offsets
            .entry((v.chat, v.id))
            .or_insert_with(|| needle.find(&v.body));
        if body.is_some() {
            return *body;
        }
        let matches = |s: &str| needle.find(s).is_some();
        (v.attachment.is_some_and(|kind| matches(kind.label()))
            || matches(&v.author)
            || matches(&c.title)
            || c.forum && v.topic.is_some_and(|id| matches(&d.copy_topic(c.id, id))))
        .then_some(0)
    }
}
pub(super) fn preview(v: &CopyText, at: usize) -> String {
    if at <= 18 {
        return v.preview();
    }
    use unicode_segmentation::UnicodeSegmentation;
    let mut start = 0;
    let mut count = 0;
    for (i, g) in v.body.grapheme_indices(true) {
        if count > at - 12 {
            break;
        }
        start = i;
        count += g.chars().count();
    }
    let mut out = String::from("…");
    out.extend(
        v.body[start..]
            .chars()
            .take(220)
            .map(|c| if c.is_control() { ' ' } else { c }),
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn copy(id: MsgId, topic: MsgId, chat: ChatId) -> CopyText {
        CopyText {
            chat,
            id,
            sender: 8,
            author: "Юля".into(),
            body: "Встреча в фойе".into(),
            time: 1000,
            removed: 1001,
            marks: Vec::new(),
            reply_to: None,
            attachment: None,
            image_aspect: None,
            caption_above: false,
            fade_started: None,
            tile_order: None,
            topic: Some(topic),
        }
    }

    #[test]
    fn attachment_label_and_caption_are_separately_searchable_after_deletion() {
        let d = Desk::demo(&Options::parse(["--demo".into()].into_iter()));
        let c = &d.chats[&101];
        let mut filter = Matches::default();
        let mut v = copy(42, 1, c.id);
        v.attachment = Some(CopyKind::Photo);
        for (query, expect) in [
            ("фОТО", true),
            ("ВСТРЕЧА", true),
            ("голосовое", false),
            ("file.mp4", false),
        ] {
            filter.begin(query, 1);
            assert_eq!(filter.hit(&d, c, &v).is_some(), expect);
        }
        v.body.clear();
        v.attachment = Some(CopyKind::Voice);
        filter.begin("голосовое", 2);
        assert_eq!(filter.hit(&d, c, &v), Some(0));
        assert_eq!(preview(&v, 0), "Голосовое сообщение");
    }
    #[test]
    fn incremental_copy_filter_discards_stale_permissions_and_resumes_on_the_next_pass() {
        let d = Desk::demo(&Options::parse(["--demo".into()].into_iter()));
        let mut scan = Matches::default();
        let mut l = Local::default();
        let prefs = Prefs {
            filter_private: true,
            ..Default::default()
        };
        let c = &d.chats[&101];
        let v = copy(99, 1, c.id);
        l.add_keyword("нет такого текста");
        scan.begin("фойе", 1);
        scan.filters(&l.keywords);
        scan.started = Some(Instant::now() - Duration::from_secs(1));
        assert!(!scan.eligible(&v, c, &l, &prefs));
        assert!(scan.pending && scan.allowed.is_empty());
        scan.begin("фойе", 1);
        scan.filters(&l.keywords);
        assert!(scan.eligible(&v, c, &l, &prefs));
        scan.started = Some(Instant::now() - Duration::from_secs(1));
        assert!(scan.hit(&d, c, &v).is_none() && scan.pending);
        scan.begin("фойе", 1);
        assert!(scan.hit(&d, c, &v).is_some());
        l.hidden.insert((v.chat, v.id));
        assert!(!scan.eligible(&v, c, &l, &prefs));
        l.hidden.clear();
        l.add_keyword("фойе");
        scan.begin("фойе", 1);
        scan.filters(&l.keywords);
        assert!(!scan.eligible(&v, c, &l, &prefs));
        l.keywords.clear();
        scan.filters(&l.keywords);
        assert!(scan.eligible(&v, c, &l, &prefs));
        l.ignored.insert(v.sender);
        assert!(!scan.eligible(&v, c, &l, &prefs));
    }
    #[test]
    fn all_512_rows_finish_after_yielding_and_restarting_with_a_new_query() {
        let d = Desk::demo(&Options::parse(["--demo".into()].into_iter()));
        let mut scan = Matches::default();
        let c = &d.chats[&101];
        let mut l = Local::default();
        l.copies.enabled = true;
        l.add_keyword("пропуск");
        for i in 1..=512 {
            let mut v = copy(i, 1, c.id);
            v.body = "пример ".repeat(266);
            v.body.push_str(if i % 4 == 0 {
                "пропуск"
            } else if i % 2 == 0 {
                "билет"
            } else {
                "автобус"
            });
            assert!(l.copies.record(v));
        }
        let p = Prefs {
            filter_private: true,
            ..Default::default()
        };
        let mut found = Vec::new();
        for turn in 0..1100 {
            scan.begin(
                if turn == 0 {
                    "автобус"
                } else {
                    "БИЛЕТ"
                },
                l.copies.generation,
            );
            scan.filters(&l.keywords);
            found.clear();
            for v in l.copies.iter().rev() {
                if scan.eligible(v, c, &l, &p) && scan.hit(&d, c, v).is_some() {
                    found.push(v.id);
                }
            }
            if !scan.pending && turn >= 1 {
                break;
            }
        }
        assert!(!scan.pending);
        assert_eq!(
            found,
            (1..=512).rev().filter(|n| n % 4 == 2).collect::<Vec<_>>()
        );
    }
    #[test]
    fn clearing_one_topic_preserves_other_topics_and_same_id_in_another_group() {
        let mut local = Local::default();
        local.copies.enabled = true;
        for v in [
            copy(8, 1, -10),
            copy(9, 5, -10),
            copy(10, 5, -10),
            copy(9, 5, -12),
        ] {
            assert!(local.copies.record(v));
        }
        let before = local.copies.generation;
        assert!(!local.copies.erase_topic(-10, 2));
        assert_eq!(local.copies.generation, before);
        assert!(local.copies.erase_topic(-10, 5));
        assert_eq!(local.copies.generation, before + 1);
        assert_eq!(
            local
                .copies
                .iter()
                .map(|v| (v.chat, v.id))
                .collect::<Vec<_>>(),
            vec![(-10, 8), (-12, 9)]
        );
        assert!(!local.copies.erase_topic(-10, 5));
    }
    #[test]
    fn a_longer_prefix_restores_body_misses_but_still_checks_chat_names_and_authors() {
        let d = Desk::demo(&Options::parse(["--demo".into()].into_iter()));
        let c = &d.chats[&101];
        let mut a = copy(72, 41, 101);
        let mut b = copy(74, 41, 101);
        a.author = "Михаил".into();
        b.body = "Мы были у моста".into();
        let mut scan = Matches::default();
        scan.begin("м", 7);
        assert_eq!(scan.hit(&d, c, &a), Some(0));
        assert_eq!(scan.hit(&d, c, &b), Some(0));
        scan.begin("ми", 7);
        assert_eq!(scan.offsets.get(&(101, 72)), Some(&None));
        assert!(!scan.offsets.contains_key(&(101, 74)));
        assert_eq!(scan.hit(&d, c, &a), Some(0));
        assert_eq!(scan.hit(&d, c, &b), None);
        a.author = "Мария".into();
        scan.begin("мих", 7);
        assert_eq!(scan.hit(&d, c, &a), None);
        scan.begin("мы", 7);
        assert!(scan.offsets.is_empty());
        assert_eq!(scan.hit(&d, c, &b), Some(0));
        a.body = "мысли".into();
        scan.begin("мысл", 8);
        assert!(scan.offsets.is_empty());
        assert_eq!(scan.hit(&d, c, &a), Some(0));
    }
    #[test]
    fn a_long_run_of_expanding_letters_still_shows_the_right_search_hit() {
        let d = Desk::demo(&Options::parse(["--demo".into()].into_iter()));
        let c = &d.chats[&101];
        let mut a = copy(72, 41, 101);
        a.body = "İ".repeat(360) + "Съёмка вечером";
        let mut scan = Matches::default();
        scan.begin("съемка", 9);
        let at = scan.hit(&d, c, &a).unwrap();
        assert_eq!(at, 360);
        assert!(preview(&a, at).contains("Съёмка"));
    }
    #[test]
    fn copies_search_late_cyrillic_hits_scope_and_generation_changes() {
        let d = Desk::demo(&Options::parse(["--demo".into()].into_iter()));
        let c = &d.chats[&101];
        let mut v = copy(90, 1, c.id);
        v.body = format!("{}Съёмка вечером", "🌤️".repeat(325));
        let mut scan = Matches::default();
        scan.begin("  СЪЕМКА ", 1);
        let pos = scan.hit(&d, c, &v).unwrap();
        let snippet = preview(&v, pos);
        assert!(snippet.starts_with('…') && snippet.contains("Съёмка"));
        assert!(snippet.chars().count() < 100);
        v.body = "Поздно".into();
        scan.begin("съёмка", 2);
        assert!(scan.hit(&d, c, &v).is_none());
        for q in ["юЛЯ", &c.title, "поздно", ""] {
            scan.begin(q, 2);
            assert_eq!(scan.hit(&d, c, &v), Some(0));
        }
    }
}
