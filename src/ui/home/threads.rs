use super::*;
use crate::{
    history::Lookback,
    telegram::{Topic, TopicOffset},
};

mod reading;

#[derive(Default)]
pub(super) struct Threads {
    places: std::collections::VecDeque<reading::Place>,
    pub current: Option<Visible>,
    pub drafts: HashMap<(ChatId, MsgId), Draft>,
    pub awaiting: Option<Ticket>,
    pub topics: Vec<Topic>,
    pub query: String,
    pub more: Option<TopicOffset>,
    pub loading: Option<Ticket>,
    pub linked: HashMap<ChatId, ChatId>,
    pub counted: HashMap<(ChatId, MsgId), Instant>,
    pub seen: Vec<MsgId>,
    pub batch: Option<(ChatId, Instant)>,
}

pub(super) struct Visible {
    pub chat: ChatId,
    pub top: MsgId,
    pub origin: ChatId,
    pub post: Option<MsgId>,
    pub read: MsgId,
    pub alerts: AlertCounts,
    pub title: String,
    pub emoji: Option<i64>,
    pub color: u32,
    pub closed: bool,
    pub previous: Draft,
    pub last_attempt: Option<Instant>,
}
impl Visible {
    pub fn key(&self) -> String {
        format!("{}:{}", self.chat, self.top)
    }
}
impl Desk {
    pub(super) fn save_thread_draft(&mut self) -> bool {
        let Some(thread) = &self.threads.current else {
            return false;
        };
        let key = (thread.chat, thread.top);
        if self.draft.edit.is_none() {
            if self.draft.no_preview && !self.draft.text.trim().is_empty() {
                self.local.no_preview_topics.insert(thread.key());
            } else {
                self.local.no_preview_topics.remove(&thread.key());
            }
            if self.draft.entities.is_empty() || self.draft.text.trim().is_empty() {
                self.local.thread_formats.remove(&thread.key());
            } else {
                self.local
                    .thread_formats
                    .insert(thread.key(), self.draft.entities.clone());
            }
            if self.draft.text.trim().is_empty() {
                self.local.thread_drafts.remove(&thread.key());
            } else {
                self.local
                    .thread_drafts
                    .insert(thread.key(), self.draft.text.clone());
            }
        }
        if self.draft.empty() && self.draft.reply.is_none() {
            self.threads.drafts.remove(&key);
        } else {
            self.threads.drafts.insert(key, self.draft.clone());
        }
        true
    }
    pub(super) fn reply_target(&self, chat: ChatId) -> ReplyTarget {
        let top = self
            .threads
            .current
            .as_ref()
            .filter(|v| v.chat == chat)
            .map(|v| v.top);
        self.draft
            .in_thread(top, self.chats.get(&chat).is_some_and(|c| c.forum))
    }
    pub(super) fn thread_writable(&self, chat: ChatId) -> bool {
        let Some(c) = self.chats.get(&chat) else {
            return false;
        };
        if let Some(v) = self.threads.current.as_ref().filter(|v| v.chat == chat) {
            !v.closed && (!c.locked || v.post.is_some() && c.allow_comments)
        } else {
            !c.locked && (!c.forum || !self.forum.blocked(chat, 1))
        }
    }
    pub(super) fn cancel_thread_pages(&mut self) {
        let Some(v) = &self.threads.current else {
            return;
        };
        let fits = |req: &Request| matches!(req,Request::ThreadPage{chat,top,..}|Request::ThreadWindow{chat,top,..} if *chat==v.chat&&*top==v.top);
        let ids = self
            .queue
            .iter()
            .filter_map(|(t, r)| fits(r).then_some(*t))
            .chain(
                self.pending
                    .iter()
                    .filter_map(|(&t, r)| fits(r).then_some(t)),
            )
            .collect::<Vec<_>>();
        for id in ids {
            self.cancel_read(id);
        }
        if let Some(l) = self
            .histories
            .get_mut(&self.active.unwrap_or_default())
            .and_then(|h| h.lookback.as_mut())
            .filter(|l| l.thread)
        {
            l.newer_pending = false;
            l.history.loading = false;
        }
    }
    pub(super) fn thread_jump(&mut self, chat: ChatId, top: MsgId, id: MsgId) {
        if !self
            .threads
            .current
            .as_ref()
            .is_some_and(|v| v.chat == chat && v.top == top)
            || self.active != Some(chat)
        {
            return;
        }
        if self
            .histories
            .get(&chat)
            .is_some_and(|h| h.visible().get(id).is_some())
        {
            self.jump(chat, id);
            return;
        }
        self.cancel_location();
        self.cancel_thread_pages();
        self.update_read = None;
        self.viewport.to_end = false;
        self.viewport.jump = Some(id);
        self.viewport.restore = None;
        self.travel.pending = Some(self.request(Request::ThreadWindow {
            chat,
            top,
            id,
            newer: false,
        }));
    }
    pub(super) fn reload_thread_tail(&mut self, chat: ChatId) {
        self.cancel_thread_pages();
        if let Some(l) = self
            .histories
            .get_mut(&chat)
            .and_then(|h| h.lookback.as_mut())
            .filter(|l| l.thread && !l.latest)
        {
            l.history = History::default();
            l.latest = true;
            l.newer_failed = false;
            self.viewport = Viewport::default();
            self.selected.clear();
            self.load_older(chat);
        }
    }
    pub(super) fn leave_thread(&mut self) {
        if let Some(ticket) = self.threads.awaiting.take() {
            self.cancel_read(ticket);
        }
        if self.threads.current.is_none() {
            return;
        }
        self.remember_topic_position();
        self.cancel_location();
        self.travel.clear();
        self.cancel_thread_pages();
        self.save_retry();
        self.stop_alert_navigation();
        self.save_thread_draft();
        self.stop_typing();
        let Some(v) = self.threads.current.take() else {
            return;
        };
        self.draft = v.previous;
        self.viewport = Viewport::default();
        self.viewport.restore = self.saved_anchors.get(&v.chat).copied();
        self.viewport.to_end = self.viewport.restore.is_none();
        self.selected.clear();
        self.update_read = None;
        self.new_count = 0;
        if let Some(h) = self.histories.get_mut(&v.chat) {
            h.lookback = None;
        }
    }
    pub(super) fn thread_back(&mut self) {
        let origin = self.threads.current.as_ref().map(|v| (v.origin, v.post));
        if matches!(origin,Some((chat,None)) if self.forum.pane_chat()==Some(chat)) {
            self.close_chat();
            return;
        }
        self.leave_thread();
        if let Some((chat, post)) = origin {
            if self.active != Some(chat) {
                self.select(chat);
            }
            if let Some(id) = post {
                self.jump(chat, id);
            }
        }
    }
    pub(super) fn open_discussion(&mut self, chat: ChatId, id: MsgId) {
        let Some(c) = self.chats.get(&chat) else {
            return;
        };
        if c.kind == Kind::Channel {
            if let Some(old) = self.threads.awaiting.take() {
                self.cancel_read(old);
            }
            self.threads.awaiting = Some(self.request(Request::Discussion {
                origin: chat,
                post: id,
            }));
        } else if c.kind == Kind::Group {
            let top = self
                .histories
                .get(&chat)
                .and_then(|h| h.get(id))
                .and_then(|m| m.thread)
                .unwrap_or(id);
            self.show_thread(
                chat,
                None,
                chat,
                Topic {
                    title: "Ответы".into(),
                    id: top,
                    ..Default::default()
                },
            );
        }
    }
    pub(super) fn show_thread(
        &mut self,
        origin: ChatId,
        post: Option<MsgId>,
        chat: ChatId,
        topic: Topic,
    ) {
        self.enter_thread(origin, post, chat, topic, None, false);
    }
    pub(super) fn linked_topic(&mut self, chat: ChatId, topic: Topic, id: MsgId) {
        self.enter_thread(chat, None, chat, topic, Some(id), true);
    }
    pub(super) fn verified_topic(&mut self, chat: ChatId, topic: Topic) {
        self.enter_thread(chat, None, chat, topic, None, true);
    }
    fn enter_thread(
        &mut self,
        origin: ChatId,
        post: Option<MsgId>,
        chat: ChatId,
        topic: Topic,
        verified_link: Option<MsgId>,
        verified: bool,
    ) {
        if !self.chats.contains_key(&chat) || topic.id <= 0 {
            return;
        }
        self.leave_thread();
        if self.active != Some(chat) {
            self.select(chat);
        }
        self.cancel_location();
        self.travel.clear();
        self.stop_alert_navigation();
        self.sheet = Sheet::None;
        self.stop_typing();
        self.side = Side::None;
        self.selected.clear();
        self.update_read = None;
        self.new_count = 0;
        if let Some(at) = self.viewport.anchor() {
            self.saved_anchors.insert(chat, at);
        } else {
            self.saved_anchors.remove(&chat);
        }
        self.save_draft();
        let top = topic.id;
        let forum = post.is_none() && self.chats.get(&chat).is_some_and(|c| c.forum);
        let unread = forum
            && verified_link.is_none()
            && topic.unread > 0
            && (topic.last == 0 || topic.last > topic.read.max(top));
        if forum {
            if topic.closed || topic.hidden {
                self.forum.observe(chat, &topic);
            }
            if !verified {
                self.inspect_topic(chat, top);
            }
        }
        let tab = Visible {
            chat,
            top,
            origin,
            post,
            read: topic.read,
            alerts: topic.alerts,
            title: topic.title,
            emoji: topic.emoji,
            color: topic.color,
            closed: topic.closed || topic.hidden || post.is_none() && self.forum.blocked(chat, top),
            previous: std::mem::take(&mut self.draft),
            last_attempt: None,
        };
        self.draft = self
            .threads
            .drafts
            .remove(&(chat, top))
            .unwrap_or_else(|| Draft {
                no_preview: self.local.no_preview_topics.contains(&tab.key()),
                web_choice: self
                    .local
                    .preview_choices
                    .get(&tab.key())
                    .cloned()
                    .map(Box::new),
                text: self
                    .local
                    .thread_drafts
                    .get(&tab.key())
                    .cloned()
                    .unwrap_or_default(),
                entities: self
                    .local
                    .thread_formats
                    .get(&tab.key())
                    .cloned()
                    .unwrap_or_default(),
                ..Default::default()
            });
        self.threads.current = Some(tab);
        self.resume_retry(chat, Some(top));
        let h = self.histories.entry(chat).or_default();
        h.lookback = Some(Box::new(Lookback {
            anchor: top,
            thread: true,
            history: History::default(),
            newer_pending: false,
            newer_failed: false,
            latest: true,
        }));
        self.viewport = Viewport::default();
        self.viewport.to_end = true;
        self.focus_composer = true;
        if let Some(id) = verified_link.filter(|&i| i != top) {
            self.thread_jump(chat, top, id);
        } else if forum
            && verified_link.is_none()
            && let Some(place) = self.threads.remembered(chat, top)
            && !self
                .histories
                .get(&chat)
                .is_some_and(|h| h.deleted.contains(&place.id))
        {
            self.thread_jump(chat, top, place.id);
            self.viewport.jump_offset = Some(place.inset);
        } else if unread {
            self.locate(
                chat,
                crate::telegram::Origin::TopicUnread {
                    top,
                    after: topic.read,
                },
            );
        } else {
            self.load_older(chat);
        }
    }

    pub(super) fn reset_topics(&mut self, chat: ChatId) {
        self.threads.query.clear();
        self.sheet = Sheet::Topics(chat);
        self.find_topics(chat, false);
    }
    pub(super) fn find_topics(&mut self, chat: ChatId, append: bool) {
        if !append || self.forum.list_chat != Some(chat) {
            self.stop_topic_repairs();
        }
        self.forum.list_chat = Some(chat);
        self.forum.begin_fetch(chat);
        self.forum.start_page();
        if let Some(t) = self.threads.loading.take() {
            self.cancel_read(t);
        }
        if !append {
            self.threads.topics.clear();
            self.threads.more = None;
        }
        let ticket = self.request(Request::Forum {
            chat,
            offset: self.threads.more,
            query: self.threads.query.clone(),
        });
        self.threads.loading = Some(ticket);
    }
    pub(super) fn topics_form(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
        chat: ChatId,
    ) {
        let demo = self.offline();
        let admin =
            matches!(self.sheet,Sheet::Topics(id) if id==chat) && self.topic_admin(chat, prefs);
        let gap = if admin { 95. } else { 51. };
        let entry = xy(r.left(), r.top(), r.width() - gap, 41.);
        if admin
            && icon_button(
                ui,
                "new-topic",
                pos2(r.right() - 18., entry.center().y),
                Icon::Plus,
                "Создать тему",
                t,
            )
            .clicked()
        {
            self.begin_topic(chat, None, prefs);
            return;
        }
        let resp = field(
            ui,
            "topic-search",
            entry,
            &mut self.threads.query,
            "Поиск темы",
            false,
            t,
        );
        if icon_button(
            ui,
            "get-topics",
            entry.right_center() + vec2(27., 0.),
            Icon::Search,
            "Поиск",
            t,
        )
        .clicked()
            || resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
        {
            self.find_topics(chat, false);
        }
        let body = Rect::from_min_max(r.min + vec2(0., 53.), r.max);
        let mut list = child(ui, "topics", body);
        let mut choice = None;
        let mut edit = None;
        let mut more = false;
        let visible: Vec<_> = self
            .threads
            .topics
            .iter()
            .filter(|v| !v.hidden || admin)
            .collect();
        let extra =
            self.threads.loading.is_some() || self.threads.more.is_some() || visible.is_empty();
        ScrollArea::vertical()
            .id_salt(("topics-list", chat, &self.threads.query))
            .show_rows(
                &mut list,
                56.,
                visible.len() + usize::from(extra),
                |ui, range| {
                    for i in range {
                        let Some(&v) = visible.get(i) else {
                            if self.threads.loading.is_some() {
                                ui.label("Загружаем темы…");
                            } else if self.threads.more.is_some() {
                                more = ui.button("Показать ещё").clicked();
                            } else {
                                ui.label("Темы не найдены");
                            }
                            continue;
                        };
                        let (row, _) =
                            ui.allocate_exact_size(vec2(ui.available_width(), 56.), Sense::hover());
                        let main = Rect::from_min_max(
                            row.min,
                            row.max - vec2(if admin { 41. } else { 0. }, 0.),
                        );
                        let res = hit(ui, ("topic", chat, v.id), main);
                        let p = ui.painter();
                        if res.hovered() {
                            p.rect_filled(row, 10, t.hover);
                        }
                        let pos = row.left_center() + vec2(24., 0.);
                        forum::Badge::from(v).paint(&mut self.images, p, pos, t, prefs, demo);
                        let mut marks = Vec::new();
                        if !prefs.streamer {
                            if v.hidden {
                                marks.push("Скрыта");
                            }
                            if v.closed {
                                marks.push("Закрыта");
                            }
                            if self.chats.get(&chat).is_some_and(|c| {
                                self.alerts
                                    .topic_rule(c, Some(v.id))
                                    .muted(chrono::Utc::now().timestamp())
                            }) {
                                marks.push("Без звука");
                            }
                            if v.pinned {
                                marks.push("Закреплена");
                            }
                            if v.id == 1 {
                                marks.push("Общая тема");
                            }
                        }
                        let mut end = main.right() - 4.;
                        if v.unread > 0 && prefs.counters && !prefs.streamer {
                            let at = pos2(end - 21., pos.y);
                            p.rect_filled(centered(at, 42., 23.), 12, t.action);
                            text(
                                p,
                                at,
                                Align2::CENTER_CENTER,
                                v.unread.min(999),
                                bold(12.),
                                Color32::WHITE,
                            );
                            end -= 51.;
                        }
                        let x = pos.x + 31.;
                        let name = if prefs.streamer {
                            "Тема"
                        } else if v.title.trim().is_empty() {
                            "Без названия"
                        } else {
                            v.title.as_str()
                        };
                        line(
                            p,
                            pos2(x, pos.y - if marks.is_empty() { 0. } else { 9. }),
                            end - x,
                            name,
                            bold(14.),
                            t.text,
                        );
                        if !marks.is_empty() {
                            line(
                                p,
                                pos2(x, pos.y + 11.),
                                end - x,
                                marks.join(" · "),
                                normal(12.),
                                t.soft,
                            );
                        }
                        if admin
                            && (icon_button(
                                ui,
                                ("topic-options", v.id),
                                row.right_center() - vec2(20., 0.),
                                Icon::More,
                                "Управление темой",
                                t,
                            )
                            .clicked()
                                || res.secondary_clicked()
                                || v.hidden && res.clicked())
                        {
                            edit = Some(v.clone());
                        } else if res.clicked() && !v.hidden {
                            choice = Some(v.clone());
                        }
                    }
                },
            );
        if let Some(topic) = edit {
            self.begin_topic(chat, Some(topic), prefs);
            return;
        }
        if more {
            self.find_topics(chat, true);
        }
        if let Some(v) = choice {
            if matches!(self.sheet, Sheet::Forward(..)) {
                self.forward_topic(v);
            } else {
                self.show_thread(chat, None, chat, v);
            }
        }
    }
}

impl Threads {
    pub(super) fn viewed(&mut self, ctx: &Context, chat: ChatId, id: MsgId) {
        if id <= 0 || self.counted.contains_key(&(chat, id)) {
            return;
        }
        if self.batch.is_some_and(|(current, _)| current != chat) {
            return;
        }
        let now = Instant::now();
        self.counted.insert((chat, id), now);
        self.seen.push(id);
        if self.batch.is_none() {
            self.batch = Some((chat, now));
            ctx.request_repaint_after_secs(0.42);
        }
    }
}
impl Desk {
    pub(super) fn report_views(&mut self, ctx: &Context) {
        let Some((chat, since)) = self.threads.batch else {
            return;
        };
        if self.threads.seen.len() < 90 && since.elapsed() < Duration::from_millis(400) {
            ctx.request_repaint_after_secs(0.41);
            return;
        }
        self.threads.batch = None;
        let t = &mut self.threads;
        if t.counted.len() > 20_000 {
            t.counted
                .retain(|_, when| when.elapsed() < Duration::from_secs(12 * 3600));
        }
        let seen = std::mem::take(&mut t.seen);
        if self.offline() {
            return;
        }
        for group in seen.chunks(100) {
            self.request(Request::Views {
                chat,
                ids: group.to_vec(),
            });
        }
    }
    pub(super) fn read_thread(&mut self, ctx: &Context, through: MsgId) {
        let Some(tab) = &mut self.threads.current else {
            return;
        };
        if through <= tab.read || through <= 0 {
            return;
        }
        if tab
            .last_attempt
            .is_some_and(|t| t.elapsed() < Duration::from_secs(2))
        {
            ctx.request_repaint_after_secs(2.05);
            return;
        }
        let (chat, top) = (tab.chat, tab.top);
        tab.last_attempt = Some(Instant::now());
        self.request(Request::ReadThread { chat, top, through });
    }
}
