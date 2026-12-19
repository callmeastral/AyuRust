use super::*;
use crate::telegram::SavedTag;
mod panel;

struct Edit {
    old: SavedTag,
    input: String,
    focus: bool,
}

#[derive(Default)]
pub(super) struct Picker {
    all: Vec<SavedTag>,
    chosen: Vec<SavedTag>,
    source: Option<ChatId>,
    query: String,
    error: String,
    waiting: Option<Ticket>,
    renaming: Option<Ticket>,
    edit: Option<Edit>,
    demo: HashMap<ReactionKey, String>,
}
impl Picker {
    pub(super) fn seed(&mut self, messages: &mut [Message]) {
        let tags = [
            ("❤", "Любимое"),
            ("💡", "Идеи"),
            ("🔥", "Важное"),
            ("👍", "Прочитать"),
            ("🎉", "Выходные"),
            ("👀", "На потом"),
        ];
        self.demo
            .extend(tags.map(|(e, v)| (ReactionKey::from(e), v.to_owned())));
        for (i, m) in messages.iter_mut().rev().enumerate() {
            if i % 7 == 6 {
                continue;
            }
            let mut selected = vec![ReactionKey::from(tags[i % tags.len()].0)];
            if i % 5 == 0 {
                selected.push(ReactionKey::from(tags[(i + 1) % tags.len()].0));
            }
            m.reactions_as_tags = true;
            let mut rows = std::mem::take(&mut m.reactions).into_vec();
            set_chosen(&mut rows, &selected);
            m.reactions = rows.into();
        }
    }
    fn toggle(&mut self, item: SavedTag) {
        if let Some(pos) = self.chosen.iter().position(|v| v.key == item.key) {
            self.chosen.remove(pos);
        } else if item.key.ordinary() {
            self.chosen.push(item);
        }
    }
    fn start_edit(&mut self, item: SavedTag) {
        self.error.clear();
        self.edit = Some(Edit {
            input: item.title.clone(),
            old: item,
            focus: true,
        });
    }
    fn assign(&mut self, key: &ReactionKey, title: &str) {
        for t in self.all.iter_mut().chain(&mut self.chosen) {
            if t.key == *key {
                t.title = title.into();
            }
        }
    }
}
impl Desk {
    pub(in crate::ui::home) fn demo_tags(&self, source: Option<ChatId>) -> Result<Reply, String> {
        let mut tags = HashMap::<ReactionKey, i32>::new();
        if let Some(h) = self.histories.get(&self.me) {
            for m in h.iter() {
                if m.id <= 0
                    || !m.reactions_as_tags
                    || source.is_some_and(|id| id != self.saves.demo_peer(m.id, self.me))
                {
                    continue;
                }
                for key in chosen_reactions(&m.reactions) {
                    *tags.entry(key).or_default() += 1;
                }
            }
        }
        let mut values = tags
            .into_iter()
            .map(|(key, count)| SavedTag {
                title: self.saves.tags.demo.get(&key).cloned().unwrap_or_default(),
                key,
                count,
            })
            .collect::<Vec<_>>();
        values.sort_by(|a, b| {
            b.count
                .cmp(&a.count)
                .then(a.title.cmp(&b.title))
                .then(a.key.label().cmp(b.key.label()))
        });
        Ok(Reply::SavedTags(values))
    }
    pub(in crate::ui::home) fn demo_tag_name(
        &mut self,
        key: &ReactionKey,
        title: &str,
    ) -> Result<Reply, String> {
        if !key.ordinary() {
            return Err("Неизвестная метка".into());
        }
        self.saves
            .tags
            .demo
            .insert(key.clone(), SavedTag::new_name(title)?.unwrap_or_default());
        Ok(Reply::Done)
    }
    pub(in crate::ui::home) fn sample_saved_tags(&mut self, scene: &str, prefs: &Prefs) {
        self.select(self.me);
        self.open_tags(prefs);
        let Ok(Reply::SavedTags(rows)) = self.demo_tags(None) else {
            return;
        };
        if let Some(t) = rows.into_iter().find(|v| v.title == "Идеи") {
            self.saves.tags.toggle(t.clone());
            if scene == "saved-tag-edit" {
                self.saves.tags.start_edit(t);
            }
            if scene == "saved-tag-filter" {
                self.apply_tags();
            }
        }
    }
    pub(in crate::ui::home) fn open_tags(&mut self, prefs: &Prefs) {
        if prefs.streamer || self.active != Some(self.me) {
            return;
        }
        if !matches!(self.side, Side::Search | Side::Media) {
            self.open_side(Side::Search);
        }
        self.focus_find = false;
        self.saves.tags.chosen = self.find.tags.clone();
        self.saves.tags.source = self.find.saved.as_ref().map(|v| v.0);
        self.saves.tags.query.clear();
        self.saves.tags.edit = None;
        self.sheet = Sheet::SavedTags;
        self.fetch_tags();
    }
    fn apply_tags(&mut self) {
        if self.active != Some(self.me) || !matches!(self.sheet, Sheet::SavedTags) {
            return;
        }
        self.find.tags = self.saves.tags.chosen.clone();
        self.sheet = Sheet::None;
        self.perform_find(false);
    }
    fn fetch_tags(&mut self) {
        if let Some(t) = self.saves.tags.waiting.take() {
            self.cancel_read(t);
        }
        self.saves.tags.error.clear();
        self.saves.tags.waiting = Some(self.request(Request::SavedTags(self.saves.tags.source)));
    }
    pub(in crate::ui::home) fn close_tags(&mut self) {
        if let Some(t) = self.saves.tags.waiting.take() {
            self.cancel_read(t);
        }
        let p = &mut self.saves.tags;
        p.chosen.clear();
        p.all.clear();
        p.source = None;
        p.error.clear();
        p.query.clear();
        p.edit = None;
    }
    pub(in crate::ui::home) fn tag_heading(&self) -> &'static str {
        if self.saves.tags.edit.is_some() {
            "Название метки"
        } else {
            "Метки «Избранного»"
        }
    }
    pub(in crate::ui::home) fn tags_dirty(&mut self) {
        if self.active != Some(self.me) {
            return;
        }
        if matches!(self.sheet, Sheet::SavedTags) {
            self.fetch_tags();
        } else if !self.find.tags.is_empty() && matches!(self.side, Side::Search | Side::Media) {
            self.find.dirty = Some(Instant::now());
        }
    }
    pub(in crate::ui::home) fn tags_ready(
        &mut self,
        ticket: Ticket,
        source: Option<ChatId>,
        result: Result<Reply, String>,
    ) {
        let p = &mut self.saves.tags;
        if p.waiting != Some(ticket) || p.source != source {
            return;
        }
        p.waiting = None;
        if !matches!(self.sheet, Sheet::SavedTags) || self.active != Some(self.me) {
            return;
        }
        match result {
            Ok(Reply::SavedTags(mut rows)) => {
                for t in &mut p.chosen {
                    if let Some(current) = rows.iter().find(|v| v.key == t.key) {
                        t.clone_from(current);
                    } else {
                        t.count = 0;
                        rows.push(t.clone());
                    }
                }
                if let Some(edit) = &p.edit
                    && !rows
                        .iter()
                        .any(|t| t.key == edit.old.key && t.title == edit.old.title)
                {
                    p.edit = None;
                    p.error = "Метка изменилась на другом устройстве. Выберите её заново".into();
                }
                p.all = rows;
            }
            Err(e) => p.error = e,
            _ => {}
        }
    }
    fn can_rename_tag(&self) -> bool {
        self.offline() || self.chats.get(&self.me).is_some_and(|v| v.premium)
    }
    fn rename_saved_tag(&mut self) {
        if !self.can_rename_tag()
            || self.active != Some(self.me)
            || !matches!(self.sheet, Sheet::SavedTags)
        {
            return;
        }
        let p = &mut self.saves.tags;
        if p.waiting.is_some() || p.renaming.is_some() {
            return;
        }
        let Some(edit) = &p.edit else {
            return;
        };
        let key = edit.old.key.clone();
        if !key.ordinary()
            || !p
                .all
                .iter()
                .any(|v| v.key == key && v.title == edit.old.title)
        {
            return;
        }
        let title = match SavedTag::new_name(&edit.input) {
            Ok(value) => value.unwrap_or_default(),
            Err(e) => {
                p.error = e.into();
                return;
            }
        };
        if title == edit.old.title {
            p.edit = None;
            return;
        }
        p.error.clear();
        self.saves.tags.renaming = Some(self.request(Request::RenameTag { key, title }));
    }
    pub(in crate::ui::home) fn tag_renamed(
        &mut self,
        ticket: Ticket,
        key: ReactionKey,
        title: String,
        result: Result<Reply, String>,
    ) {
        if self.saves.tags.renaming != Some(ticket) {
            return;
        }
        let p = &mut self.saves.tags;
        p.renaming = None;
        let open = matches!(self.sheet, Sheet::SavedTags) && self.active == Some(self.me);
        if let Err(why) = result {
            if open {
                p.error = why;
            } else {
                self.notify(why);
            }
            return;
        }
        p.assign(&key, &title);
        for tag in &mut self.find.tags {
            if tag.key == key {
                tag.title.clone_from(&title);
            }
        }
        if open {
            p.edit = None;
            self.fetch_tags();
        }
        self.notify(if title.is_empty() {
            "Название метки удалено"
        } else {
            "Метка переименована"
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn edit() -> (Desk, Prefs, Context) {
        let mut d = Desk::demo(&Options::parse(["--demo".to_string()].into_iter()));
        let prefs = Prefs::default();
        let ctx = Context::default();
        d.sample_saved_tags("saved-tag-edit", &prefs);
        d.dispatch(&ctx, &prefs, None);
        assert!(d.saves.tags.edit.is_some());
        (d, prefs, ctx)
    }
    #[test]
    fn a_remote_tag_name_change_blocks_the_stale_edit() {
        let (mut d, p, ctx) = edit();
        let key = d.saves.tags.edit.as_ref().unwrap().old.key.clone();
        d.saves.tags.edit.as_mut().unwrap().input = "Мой текст".into();
        d.saves.tags.demo.insert(key.clone(), "Новое".into());
        d.event(Wire::TagsChanged, &ctx, &p);
        d.rename_saved_tag();
        assert!(d.saves.tags.renaming.is_none());
        d.dispatch(&ctx, &p, None);
        assert!(d.saves.tags.edit.is_none());
        assert!(d.saves.tags.error.contains("изменилась"));
        assert_eq!(d.saves.tags.demo[&key], "Новое");
    }
    #[test]
    fn changing_or_clearing_a_label_never_removes_the_tag() {
        let (mut d, p, ctx) = edit();
        let mut item = d.saves.tags.edit.as_ref().unwrap().old.clone();
        for name in ["Поездки", ""] {
            d.saves.tags.start_edit(item.clone());
            d.saves.tags.edit.as_mut().unwrap().input = name.into();
            d.rename_saved_tag();
            d.rename_saved_tag();
            assert_eq!(
                d.queue
                    .iter()
                    .filter(|(_, r)| matches!(r, Request::RenameTag { .. }))
                    .count(),
                1
            );
            d.dispatch(&ctx, &p, None);
            let current = d.saves.tags.all.iter().find(|t| t.key == item.key).unwrap();
            assert_eq!(current.title, name);
            assert_eq!(current.count, item.count);
            assert_eq!(d.saves.tags.chosen[0].title, name);
            item = current.clone();
        }
        d.apply_tags();
        d.dispatch(&ctx, &p, None);
        assert_eq!(d.find.results.len(), item.count as usize);
    }
    #[test]
    fn sources_and_tags_combine_without_leaking_to_another_chat() {
        let (mut d, p, ctx) = edit();
        d.saves.tags.edit = None;
        d.apply_tags();
        d.dispatch(&ctx, &p, None);
        let n = d.find.results.len();
        assert!(n > 1);
        d.browse_source(-201, "Студия Север".into());
        d.dispatch(&ctx, &p, None);
        assert!(!d.find.results.is_empty() && d.find.results.len() < n);
        assert!(d.find.results.iter().all(|v| v.reactions_as_tags
            && d.saves.demo_peer(v.id, d.me) == -201
            && chosen_reactions(&v.reactions).contains(&d.find.tags[0].key)));
        d.select(101);
        assert!(d.find.tags.is_empty() && d.find.saved.is_none());
        d.open_tags(&p);
        assert!(!matches!(d.sheet, Sheet::SavedTags));
    }
}
