use super::*;
use crate::telegram::{TOPIC_COLORS, Topic, TopicAction, TopicChange, topic_title};

mod badges;
pub(super) mod finder;
pub(super) use badges::{Badge, sample_icons};
mod pane;
mod panel;
mod sync;

#[derive(Default)]
pub(super) struct Control {
    pub form: Option<Form>,
    pub finder: finder::Finder,
    sync: sync::Sync,
    pub list_chat: Option<ChatId>,
    pane: pane::Pane,
    pub nav: Scroll,
    saving: Option<Ticket>,
    icons: badges::Icons,
    demo: HashMap<ChatId, Vec<Topic>>,
}
pub(super) struct Form {
    chat: ChatId,
    from_pane: bool,
    topic: Option<Topic>,
    name: String,
    color: u32,
    emoji: Option<i64>,
    choosing: bool,
    scroll: Scroll,
    focus: bool,
    confirm: Option<TopicChange>,
    error: String,
}
impl Control {
    pub fn heading(&self) -> &'static str {
        if self.form.as_ref().is_some_and(|f| f.choosing) {
            "Значок темы"
        } else if self.form.as_ref().is_some_and(|f| f.confirm.is_some()) {
            "Подтвердите действие"
        } else if self.form.as_ref().is_some_and(|f| f.topic.is_some()) {
            "Управление темой"
        } else {
            "Новая тема"
        }
    }
    fn samples() -> Vec<Topic> {
        [
            ("Общая", 1, 0x6fb9f0),
            ("Выставки", 84, 0xcb86db),
            ("Дизайн", 41, 0x8eee98),
            ("Анонсы", 23, 0xffd67e),
            ("Вопросы", 15, 0xff93b2),
        ]
        .into_iter()
        .map(|(name, id, color)| Topic {
            id,
            title: name.into(),
            color,
            emoji: badges::sample_for(id),
            pinned: id == 1,
            closed: id == 15,
            unread: if id == 84 { 4 } else { 0 },
            date: (chrono::Utc::now().timestamp()
                - match id {
                    1 => 91,
                    84 => 326,
                    41 => 1516,
                    23 => 92000,
                    _ => 482000,
                }) as i32,
            last: id + 100,
            preview: Some(Box::new({
                let (author, body) = match id {
                    1 => ("Миша", "Как вам новые макеты?"),
                    84 => ("Алиса", "Фотография"),
                    41 => ("Даша", "Обновила палитру"),
                    23 => ("Артём", "Завтра встреча в 11"),
                    _ => ("Илья", "Разобрались, спасибо!"),
                };
                crate::telegram::TopicPreview {
                    source: Default::default(),
                    author: author.into(),
                    body: body.into(),
                    expires: None,
                }
            })),
            ..Default::default()
        })
        .collect()
    }
    pub fn demo_mute(&mut self, chat: ChatId, top: MsgId, until: i32) -> Result<Reply, String> {
        let t = self
            .demo
            .entry(chat)
            .or_insert_with(Self::samples)
            .iter_mut()
            .find(|t| t.id == top)
            .ok_or("Тема недоступна")?;
        t.notify.until = Some(until);
        Ok(Reply::Done)
    }
    pub(super) fn demo_root(&self, chat: ChatId, id: MsgId) -> bool {
        self.demo
            .get(&chat)
            .is_some_and(|rows| rows.iter().any(|row| row.id == id))
    }
    pub fn demo_topics(&mut self, chat: ChatId, query: &str) -> Reply {
        let filter = query.trim().to_lowercase();
        let topics = self
            .demo
            .entry(chat)
            .or_insert_with(Self::samples)
            .iter()
            .filter(|t| t.title.to_lowercase().contains(&filter))
            .cloned()
            .collect();
        Reply::Forum { topics, next: None }
    }
    pub fn demo_change(&mut self, change: &TopicChange) -> Result<Reply, String> {
        let topics = self.demo.entry(change.chat).or_insert_with(Self::samples);
        let current = topics.iter_mut().find(|t| t.id == change.id);
        change.validate(current.as_deref())?;
        if let TopicAction::Create {
            name, color, emoji, ..
        } = &change.action
        {
            let id = topics.iter().map(|t| t.id).max().unwrap_or(1).max(800) + 1;
            let slot = topics.partition_point(|v| v.pinned);
            topics.insert(
                slot,
                Topic {
                    title: name.trim().into(),
                    id,
                    color: *color,
                    emoji: *emoji,
                    ..Default::default()
                },
            );
        } else if let Some(v) = current {
            change.apply(v);
            topics.sort_by_key(|t| !t.pinned);
        }
        Ok(Reply::Done)
    }
}
impl Form {
    fn review(&mut self, action: TopicAction) {
        let change = TopicChange {
            chat: self.chat,
            id: self.topic.as_ref().map_or(0, |t| t.id),
            action,
        };
        if let Err(why) = change.validate(self.topic.as_ref()) {
            self.error = why.into();
            return;
        }
        self.error.clear();
        self.confirm = Some(change);
    }
    fn name_review(&mut self) {
        let name = match topic_title(&self.name) {
            Ok(v) => v.to_owned(),
            Err(e) => {
                self.error = e.into();
                return;
            }
        };
        self.review(if let Some(t) = &self.topic {
            TopicAction::Edit {
                before: t.title.clone(),
                previous: t.emoji,
                emoji: self.emoji,
                name,
            }
        } else {
            let random = loop {
                let value = rand::random::<i64>();
                if value != 0 {
                    break value;
                }
            };
            TopicAction::Create {
                name,
                color: self.color,
                emoji: self.emoji,
                random,
            }
        });
    }
}

impl Desk {
    pub(super) fn topic_admin(&self, chat: ChatId, prefs: &Prefs) -> bool {
        !prefs.streamer
            && self.chats.get(&chat).is_some_and(|c| {
                c.kind == Kind::Group
                    && c.forum
                    && c.staff.modern
                    && (c.staff.owner || c.staff.topics)
            })
    }
    pub(super) fn begin_topic(&mut self, chat: ChatId, topic: Option<Topic>, prefs: &Prefs) {
        if self.forum.saving.is_some() {
            self.notify("Сохраняем изменения темы");
            return;
        }
        if !self.topic_admin(chat, prefs) {
            return;
        }
        self.forum.form = Some(Form {
            chat,
            from_pane: self.forum.pane_chat() == Some(chat)
                && !matches!(self.sheet, Sheet::Topics(_)),
            name: topic.as_ref().map(|t| t.title.clone()).unwrap_or_default(),
            color: topic.as_ref().map_or(TOPIC_COLORS[0], |t| t.color),
            focus: topic.is_none(),
            emoji: topic.as_ref().and_then(|v| v.emoji),
            choosing: false,
            scroll: Scroll::default(),
            topic,
            confirm: None,
            error: String::new(),
        });
        self.sheet = Sheet::TopicEditor(chat);
    }
    fn review_topic_pin(&mut self, chat: ChatId, top: MsgId, prefs: &Prefs) {
        if !self.topic_admin(chat, prefs)
            || self.obscured
            || self.sheet.open()
            || self.forum.pane_chat() != Some(chat)
            || self.forum.list_chat != Some(chat)
            || self.forum.saving.is_some()
            || self.forum.removed(chat, top)
        {
            return;
        }
        let Some(topic) = self
            .threads
            .topics
            .iter()
            .find(|v| v.id == top && !v.hidden)
            .cloned()
        else {
            return;
        };
        let next = !topic.pinned;
        self.begin_topic(chat, Some(topic), prefs);
        if let Some(form) = self.forum.form.as_mut() {
            form.review(TopicAction::Pin(next));
        }
    }

    fn submit_topic(&mut self, prefs: &Prefs) {
        if self.forum.saving.is_some() {
            return;
        }
        let Some(f) = &self.forum.form else {
            return;
        };
        let Some(change) = f.confirm.clone() else {
            return;
        };
        if !matches!(self.sheet,Sheet::TopicEditor(chat) if chat==change.chat)
            || !self.topic_admin(change.chat, prefs)
        {
            return;
        }
        if !self.forum.icons.permits(&change.action)
            || change.validate(f.topic.as_ref()).is_err()
            || self.obscured
            || self.forum.removed(change.chat, change.id)
        {
            return;
        }
        if f.from_pane && change.id > 0 {
            let visible = self.forum.pane_chat() == Some(change.chat)
                && self.forum.list_chat == Some(change.chat);
            let current = self
                .threads
                .topics
                .iter()
                .find(|t| visible && t.id == change.id && !t.hidden);
            if let Err(error) = change.validate(current) {
                if let Some(f) = self.forum.form.as_mut() {
                    f.error = error.into();
                }
                return;
            }
        }
        self.forum.saving = Some(self.request(Request::ChangeTopic(change)));
    }

    pub(super) fn topic_changed(
        &mut self,
        ticket: Ticket,
        change: TopicChange,
        result: Result<Reply, String>,
    ) {
        if self.forum.saving != Some(ticket) {
            return;
        }
        self.forum.saving = None;
        let chat = change.chat;
        let open = matches!(self.sheet,Sheet::TopicEditor(id) if id==chat);
        if let Err(why) = result {
            if open && let Some(f) = self.forum.form.as_mut() {
                f.error = why;
            } else {
                self.notify(why);
            }
            return;
        }
        if let Some(notice) = change.notice() {
            self.topic_notice(chat, notice);
        }
        if open {
            let pane = self.forum.form.take().is_some_and(|form| form.from_pane);
            self.sheet = if pane {
                Sheet::None
            } else {
                Sheet::Topics(chat)
            };
            if pane
                && matches!(change.action, TopicAction::Create { .. })
                && self.forum.pane_chat() == Some(chat)
            {
                self.find_topics(chat, false);
            }
        }
        if matches!(self.sheet,Sheet::Topics(id) if id==chat) {
            if matches!(
                change.action,
                TopicAction::Create { .. } | TopicAction::Edit { .. }
            ) {
                self.threads.query.clear();
            }
            self.find_topics(chat, false);
        }
        self.notify(if matches!(change.action, TopicAction::Create { .. }) {
            "Тема создана"
        } else {
            "Тема обновлена"
        });
    }
    pub(super) fn sample_topic_mute(&mut self) {
        self.select(-201);
        let topic = Control::samples()[1].clone();
        self.show_thread(-201, None, -201, topic);
        self.sheet = Sheet::TopicMute(-201, 84);
    }
    pub(super) fn sample_topic_editor(&mut self, scene: &str, prefs: &Prefs) {
        self.select(-201);
        let topic = match scene {
            "topic-new" => None,
            "topic-general" => Control::samples().into_iter().next(),
            _ => Control::samples().into_iter().nth(1),
        };
        self.begin_topic(-201, topic, prefs);
        if let Some(f) = &mut self.forum.form {
            if scene == "topic-new" {
                f.name = "Встречи команды".into();
                f.color = TOPIC_COLORS[2];
            }
            if scene == "topic-confirm" {
                f.review(TopicAction::Close(true));
            }
            if scene == "topic-icon-confirm" {
                self.forum.icons.items = sample_icons();
                f.emoji = badges::sample_for(41);
                f.name_review();
            }
        }
        if scene == "topic-icons" {
            self.choose_topic_icon(prefs);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group() -> (Desk, Prefs, Context) {
        let opts = Options::parse(["--demo".to_owned()].into_iter());
        let mut d = Desk::demo(&opts);
        let prefs = Prefs::default();
        let ctx = Context::default();
        d.select(-201);
        d.reset_topics(-201);
        d.dispatch(&ctx, &prefs, None);
        assert_eq!(d.threads.topics.len(), 5);
        (d, prefs, ctx)
    }

    #[test]
    fn pane_pin_and_unpin_wait_for_confirmation_and_keep_the_sidebar() {
        let (mut d, prefs, ctx) = group();
        d.sheet = Sheet::None;
        d.open_dialog(-201);
        d.dispatch(&ctx, &prefs, None);
        for expected in [true, false] {
            d.review_topic_pin(-201, 41, &prefs);
            assert!(matches!(d.sheet, Sheet::TopicEditor(-201)));
            assert!(
                matches!(&d.forum.form.as_ref().unwrap().confirm,Some(TopicChange{id:41,action:TopicAction::Pin(on),..}) if *on==expected)
            );
            assert!(
                !d.queue
                    .iter()
                    .any(|(_, r)| matches!(r, Request::ChangeTopic(_)))
            );
            d.submit_topic(&prefs);
            d.submit_topic(&prefs);
            assert_eq!(
                d.queue
                    .iter()
                    .filter(|(_, r)| matches!(r, Request::ChangeTopic(_)))
                    .count(),
                1
            );
            d.dispatch(&ctx, &prefs, None);
            assert!(matches!(d.sheet, Sheet::None));
            assert!(d.threads.current.is_none());
            assert_eq!(d.forum.pane_chat(), Some(-201));
            assert_eq!(
                d.threads.topics.iter().find(|v| v.id == 41).unwrap().pinned,
                expected
            );
        }
    }
    #[test]
    fn pane_pin_ignores_lost_permissions_streamer_mode_and_conflicting_updates() {
        let (mut d, mut prefs, ctx) = group();
        d.sheet = Sheet::None;
        d.open_dialog(-201);
        d.dispatch(&ctx, &prefs, None);
        prefs.streamer = true;
        d.review_topic_pin(-201, 41, &prefs);
        assert!(matches!(d.sheet, Sheet::None));
        prefs.streamer = false;
        d.review_topic_pin(-201, 41, &prefs);
        d.chats.get_mut(&-201).unwrap().staff.topics = false;
        d.chats.get_mut(&-201).unwrap().staff.owner = false;
        d.submit_topic(&prefs);
        assert!(d.forum.saving.is_none());
        d.chats.get_mut(&-201).unwrap().staff.topics = true;
        d.topic_notice(-201, crate::telegram::TopicNotice::Pinned(41, true));
        d.submit_topic(&prefs);
        assert!(d.forum.saving.is_none());
        assert!(d.forum.form.as_ref().unwrap().error.contains("закрепления"));
        d.topic_notice(-201, crate::telegram::TopicNotice::Deleted(41));
        assert!(matches!(d.sheet, Sheet::None));
        assert!(d.forum.form.is_none());
    }
    #[test]
    fn topic_icon_update_refreshes_header_and_list_and_prevents_overwriting_newer_choice() {
        use crate::telegram::TopicNotice;
        let (mut d, p, ctx) = group();
        d.sheet = Sheet::None;
        d.open_dialog(-201);
        d.dispatch(&ctx, &p, None);
        let t = d
            .threads
            .topics
            .iter()
            .find(|t| t.id == 84)
            .unwrap()
            .clone();
        d.show_thread(-201, None, -201, t.clone());
        d.dispatch(&ctx, &p, None);
        d.begin_topic(-201, Some(t.clone()), &p);
        d.choose_topic_icon(&p);
        d.dispatch(&ctx, &p, None);
        let icon = d.forum.icons.items[7].id;
        let other = d.forum.icons.items[11].id;
        let f = d.forum.form.as_mut().unwrap();
        f.choosing = false;
        f.emoji = Some(icon);
        f.name_review();
        let changed = |id| TopicNotice::Edited {
            top: 84,
            emoji: Some(id),
            title: None,
            hidden: None,
            closed: None,
        };
        d.topic_notice(-201, changed(other));
        assert_eq!(d.threads.current.as_ref().unwrap().emoji, Some(other));
        assert_eq!(
            d.threads.topics.iter().find(|t| t.id == 84).unwrap().emoji,
            Some(other)
        );
        d.submit_topic(&p);
        assert!(d.forum.saving.is_none());
        assert!(d.forum.form.as_ref().unwrap().error.contains("Значок"));
        d.topic_notice(-201, changed(0));
        assert_eq!(d.threads.current.as_ref().unwrap().emoji, None);
        assert_eq!(
            d.threads.topics.iter().find(|t| t.id == 84).unwrap().emoji,
            None
        );
    }

    #[test]
    fn topic_icons_only_load_for_an_explicit_choice_and_obey_admin_and_privacy_guards() {
        let (mut d, mut p, _) = group();
        d.begin_topic(-201, Some(d.threads.topics[0].clone()), &p);
        d.choose_topic_icon(&p);
        assert!(!d.forum.form.as_ref().unwrap().choosing);
        d.begin_topic(-201, None, &p);
        let count = |d: &Desk| {
            d.queue
                .iter()
                .filter(|(_, q)| matches!(q, Request::TopicIcons))
                .count()
        };
        assert_eq!(count(&d), 0);
        d.choose_topic_icon(&p);
        d.choose_topic_icon(&p);
        assert_eq!(count(&d), 1);
        let ticket = d
            .queue
            .iter()
            .find(|(_, q)| matches!(q, Request::TopicIcons))
            .unwrap()
            .0;
        p.streamer = true;
        d.finish_topic_icons(&p);
        assert_eq!(count(&d), 0);
        d.icons_ready(ticket, Ok(Reply::CustomEmoji(sample_icons())), &p);
        assert!(d.forum.icons.items.is_empty());
        p.streamer = false;
        let f = d.forum.form.as_mut().unwrap();
        f.choosing = false;
        f.name = "Планы".into();
        f.emoji = Some(943);
        f.name_review();
        d.submit_topic(&p);
        assert!(d.forum.saving.is_none());
        assert!(
            !d.queue
                .iter()
                .any(|(_, q)| matches!(q, Request::ChangeTopic(..)))
        );
    }

    #[test]
    fn create_waits_for_review_and_uses_one_random_id() {
        let (mut d, prefs, ctx) = group();
        d.begin_topic(-201, None, &prefs);
        d.submit_topic(&prefs);
        assert!(d.forum.saving.is_none());
        let f = d.forum.form.as_mut().unwrap();
        f.name_review();
        assert!(f.confirm.is_none() && !f.error.is_empty());
        f.name = "   Работа  ".into();
        f.color = TOPIC_COLORS[5];
        f.name_review();
        assert!(
            matches!(f.confirm.as_ref().map(|c| &c.action),Some(TopicAction::Create{name,random,..}) if name=="Работа"&&*random!=0)
        );
        assert_eq!(d.threads.topics.len(), 5);
        d.submit_topic(&prefs);
        d.submit_topic(&prefs);
        assert_eq!(
            d.queue
                .iter()
                .filter(|(_, r)| matches!(r, Request::ChangeTopic(_)))
                .count(),
            1
        );
        d.dispatch(&ctx, &prefs, None);
        assert!(matches!(d.sheet, Sheet::Topics(-201)));
        assert_eq!(d.threads.topics.len(), 6);
        let t = &d.threads.topics[1];
        assert_eq!(
            (t.id, t.title.as_str(), t.color),
            (801, "Работа", TOPIC_COLORS[5])
        );
        assert!(d.forum.saving.is_none() && d.forum.form.is_none());
    }

    #[test]
    fn topic_editor_rechecks_rights_and_server_title() {
        let (mut d, mut prefs, ctx) = group();
        let t = d.threads.topics[1].clone();
        prefs.streamer = true;
        d.begin_topic(-201, Some(t.clone()), &prefs);
        assert!(d.forum.form.is_none());
        prefs.streamer = false;
        d.begin_topic(-201, Some(t), &prefs);
        let f = d.forum.form.as_mut().unwrap();
        f.name = "Показы".into();
        f.name_review();
        let c = d.chats.get_mut(&-201).unwrap();
        c.staff.owner = false;
        c.staff.topics = false;
        d.submit_topic(&prefs);
        assert!(d.forum.saving.is_none());
        d.chats.get_mut(&-201).unwrap().staff.topics = true;
        d.forum.demo.get_mut(&-201).unwrap()[1].title = "Новости".into();
        d.submit_topic(&prefs);
        d.dispatch(&ctx, &prefs, None);
        assert!(d.forum.form.as_ref().unwrap().error.contains("изменилось"));
        assert_eq!(d.forum.demo[&-201][1].title, "Новости");
        d.reset_topics(-201);
        d.dispatch(&ctx, &prefs, None);
        let current = d.threads.topics[1].clone();
        d.begin_topic(-201, Some(current), &prefs);
        let f = d.forum.form.as_mut().unwrap();
        f.name = "  Показы ".into();
        f.name_review();
        d.submit_topic(&prefs);
        d.dispatch(&ctx, &prefs, None);
        assert_eq!(d.threads.topics[1].title, "Показы");
    }

    #[test]
    fn topic_constraints_and_late_result_do_not_reopen_a_closed_sheet() {
        assert!(topic_title(&"🎨".repeat(128)).is_ok());
        for s in ["", "  ", "а\nб", "а\u{2028}б", &"ю".repeat(129)] {
            assert!(topic_title(s).is_err());
        }
        let (mut d, prefs, ctx) = group();
        let t = d.threads.topics[3].clone();
        d.begin_topic(-201, Some(t.clone()), &prefs);
        let f = d.forum.form.as_mut().unwrap();
        f.review(TopicAction::Hide(true));
        assert!(f.confirm.is_none());
        f.review(TopicAction::Pin(true));
        d.submit_topic(&prefs);
        d.sheet = Sheet::None;
        d.dispatch(&ctx, &prefs, None);
        assert!(matches!(d.sheet, Sheet::None));
        d.reset_topics(-201);
        d.dispatch(&ctx, &prefs, None);
        assert_eq!(d.threads.topics[1].id, t.id);
        assert!(d.threads.topics[1].pinned);
        let general = d.threads.topics[0].clone();
        d.begin_topic(-201, Some(general), &prefs);
        d.forum
            .form
            .as_mut()
            .unwrap()
            .review(TopicAction::Hide(true));
        d.submit_topic(&prefs);
        d.dispatch(&ctx, &prefs, None);
        assert!(d.threads.topics[0].hidden);
    }
}
