//! A forum occupies the dialog column. Merely looking at its topics must
//! never select the combined history or send read acknowledgements.
use super::*;
use crate::ui::home::sidebar::menu_item;

mod filter;
mod navigation;

#[derive(Default)]
pub(super) struct Pane {
    chat: Option<ChatId>,
    search: bool,
    filter: filter::Filter,
    focus: bool,
    query: String,
    due: Option<Instant>,
    failed: bool,
    scroll: Scroll,
    keys: navigation::Navigation,
}
impl Control {
    pub(in crate::ui::home) fn pane_chat(&self) -> Option<ChatId> {
        self.pane.chat
    }
    pub(in crate::ui::home) fn begin_fetch(&mut self, chat: ChatId) {
        if self.pane.chat == Some(chat) {
            self.pane.failed = false
        }
    }
    pub(in crate::ui::home) fn fetch_done(&mut self, chat: ChatId, failed: bool) {
        if self.pane.chat == Some(chat) {
            self.pane.failed = failed
        }
    }
}
impl Desk {
    pub(in crate::ui::home) fn open_dialog(&mut self, chat: ChatId) {
        self.stop_topic_search();
        let Some(c) = self.chats.get(&chat) else {
            return;
        };
        if !(c.forum && c.kind == Kind::Group) {
            self.leave_topic_list();
            self.select(chat);
            return;
        }
        self.close_chat();
        self.draft = Draft::default();
        self.focus_search = false;
        self.focus_composer = false;
        self.ranking.cursor = None;
        if self.forum.pane_chat() == Some(chat) {
            return;
        }
        self.forum.pane = Pane {
            chat: Some(chat),
            ..Default::default()
        };
        self.threads.query.clear();
        self.find_topics(chat, false);
    }
    pub(in crate::ui::home) fn reveal_topic_list(&mut self, chat: ChatId) {
        if self.virtual_width < 740. || self.active != Some(chat) {
            self.open_dialog(chat);
            return;
        }
        if self.forum.pane_chat() == Some(chat) {
            self.close_topic_search(chat);
            self.forum.pane.scroll.jump(0.);
            return;
        }
        self.leave_topic_list();
        self.forum.pane = Pane {
            chat: Some(chat),
            ..Default::default()
        };
        self.threads.query.clear();
        self.find_topics(chat, false);
    }
    pub(in crate::ui::home) fn leave_topic_list(&mut self) {
        let Some(chat) = self.forum.pane.chat.take() else {
            return;
        };
        self.forum.pane = Pane::default();
        if self.forum.list_chat == Some(chat)
            && !matches!(
                self.sheet,
                Sheet::Topics(_) | Sheet::Forward(..) | Sheet::TopicEditor(_)
            )
        {
            if let Some(ticket) = self.threads.loading.take() {
                self.cancel_read(ticket);
            }
            self.stop_topic_repairs();
            self.forum.list_chat = None;
            self.forum.start_page();
            self.threads.topics.clear();
            self.threads.more = None;
            self.threads.query.clear();
        }
    }
    pub(in crate::ui::home) fn demo_unread_topics(&mut self) {
        if self.offline() && self.forum.pane_chat() == Some(-201) {
            self.forum.pane.set_filter(true);
            // Seed the source of the pending offline page, before it is
            // delivered through the same request queue as live topic lists.
            for topic in self.forum.demo.entry(-201).or_insert_with(Control::samples) {
                match topic.id {
                    1 => topic.alerts = AlertCounts::new(1, 0, 0),
                    41 => topic.alerts = AlertCounts::new(0, 1, 0),
                    _ => {}
                }
            }
        }
    }
    pub(in crate::ui::home) fn demo_topic_find(&mut self, chat: ChatId) {
        self.forum.pane.search = true;
        self.forum.pane.query = "Дизайн".into();
        self.apply_topic_search(chat);
    }
    fn apply_topic_search(&mut self, chat: ChatId) {
        self.forum.pane.due = None;
        self.forum.pane.filter.forget();
        self.forum.pane.scroll.jump(0.);
        self.forum.pane.keys.reset();
        self.threads.query = self.forum.pane.query.trim().to_owned();
        self.find_topics(chat, false);
    }
    fn close_topic_search(&mut self, chat: ChatId) {
        self.forum.pane.search = false;
        self.forum.pane.keys.field = None;
        self.forum.pane.focus = false;
        self.forum.pane.due = None;
        self.forum.pane.query.clear();
        if !self.threads.query.is_empty() {
            self.apply_topic_search(chat)
        }
    }
    pub(in crate::ui::home) fn topic_list_tick(&mut self, ctx: &Context, prefs: &Prefs) {
        let Some(chat) = self.forum.pane_chat() else {
            return;
        };
        if !self
            .chats
            .get(&chat)
            .is_some_and(|v| v.forum && v.kind == Kind::Group)
        {
            self.leave_topic_list();
            return;
        }
        if matches!(
            self.sheet,
            Sheet::Topics(_) | Sheet::Forward(..) | Sheet::TopicEditor(_)
        ) {
            return;
        }
        if prefs.streamer {
            self.forum.pane.set_filter(false);
            if self.forum.pane.search {
                self.close_topic_search(chat);
            }
        }
        if let Some(at) = self.forum.pane.due {
            let wait = at.saturating_duration_since(Instant::now());
            if !wait.is_zero() {
                ctx.request_repaint_after(wait);
                return;
            }
            self.forum.pane.due = None;
        }
        if self.forum.list_chat != Some(chat) || self.threads.query != self.forum.pane.query.trim()
        {
            self.apply_topic_search(chat);
        }
    }
    fn topic_overview(&mut self, chat: ChatId) {
        self.leave_topic_list();
        self.select(chat);
    }
    pub(in crate::ui::home) fn topic_prompt(&mut self, ui: &mut Ui, r: Rect, t: Theme) {
        let Some(chat) = self.forum.pane_chat() else {
            return;
        };
        let mid = r.center() - vec2(0., 7.);
        let p = ui.painter();
        p.circle_filled(mid - vec2(0., 47.), 33., t.selected);
        icon(p, Icon::Hash, mid - vec2(0., 47.), 34., t.accent);
        text(
            p,
            mid + vec2(0., 20.),
            Align2::CENTER_CENTER,
            "Выберите тему",
            bold(21.),
            t.text,
        );
        if button(
            ui,
            "all-topics",
            centered(mid + vec2(0., 72.), 180., 38.),
            "Все сообщения",
            false,
            t,
        )
        .clicked()
        {
            self.topic_overview(chat);
        }
    }
    pub(in crate::ui::home) fn topic_list(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
    ) {
        let Some(chat) = self.forum.pane_chat() else {
            return;
        };
        let Some(c) = self.chats.get(&chat) else {
            return;
        };
        let title = self.title(c, prefs);
        let info = if prefs.streamer || c.info.trim().is_empty() {
            "Темы группы"
        } else {
            c.info.as_str()
        };
        let p = ui.painter().clone();
        p.rect_filled(r, 0, t.panel);
        p.vline(r.right(), r.y_range(), Stroke::new(1., t.border));
        let head = xy(r.left(), r.top(), r.width(), 66.);
        let cy = head.center().y;
        let tx = r.left() + 47.;
        if icon_button(
            ui,
            "topics-back",
            pos2(r.left() + 23., cy),
            Icon::Back,
            "Вернуться к чатам",
            t,
        )
        .clicked()
        {
            self.leave_topic_list();
            return;
        }
        let end = r.right() - if prefs.streamer { 47. } else { 82. };
        line(&p, pos2(tx, cy - 10.), end - tx, title, bold(15.), t.text);
        line(&p, pos2(tx, cy + 11.), end - tx, info, normal(12.5), t.soft);
        if !prefs.streamer
            && icon_button(
                ui,
                "topic-find",
                pos2(r.right() - 60., cy),
                Icon::Search,
                "Найти тему",
                t,
            )
            .clicked()
        {
            if self.forum.pane.search {
                self.close_topic_search(chat)
            } else {
                self.start_topic_search();
            }
        }
        let menu = icon_button(
            ui,
            "topic-options",
            pos2(r.right() - 24., cy),
            Icon::More,
            "Действия с темами",
            t,
        );
        Popup::menu(&menu).show(|ui| {
            if menu_item(ui, Icon::Chat, "Все сообщения", false) {
                self.topic_overview(chat)
            }
            let unread = self.forum.pane.filter.unread;
            if !prefs.streamer
                && menu_item(
                    ui,
                    Icon::Filter,
                    if unread {
                        "Показать все темы"
                    } else {
                        "Непрочитанные темы"
                    },
                    false,
                )
            {
                self.forum.pane.set_filter(!unread);
            }
            if menu_item(ui, Icon::Refresh, "Обновить темы", false) {
                self.apply_topic_search(chat)
            }
            if self.topic_admin(chat, prefs) {
                if menu_item(ui, Icon::Plus, "Новая тема", false) {
                    self.begin_topic(chat, None, prefs)
                }
                if menu_item(ui, Icon::Pen, "Управление темами", false) {
                    self.reset_topics(chat)
                }
            }
            if menu_item(ui, Icon::Info, "Информация о группе", false) {
                self.topic_overview(chat);
                self.open_side(Side::Info);
            }
        });
        if self.forum.pane_chat() != Some(chat) {
            return;
        }
        let mut top = head.bottom();
        if self.forum.pane.search {
            let rect = xy(r.left() + 11., top, r.width() - 58., 37.);
            let query_input = field(
                ui,
                ("topic-search", chat),
                rect,
                &mut self.forum.pane.query,
                "Поиск по темам",
                false,
                t,
            );
            self.forum.pane.keys.field = Some(query_input.id);
            if std::mem::take(&mut self.forum.pane.focus) {
                query_input.request_focus();
            }
            if query_input.changed() {
                self.forum.pane.keys.reset();
                self.forum.pane.due = Some(Instant::now() + Duration::from_millis(230));
                ui.ctx().request_repaint_after_secs(0.23);
            }
            if query_input.lost_focus()
                && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter))
            {
                self.apply_topic_search(chat);
                query_input.request_focus();
            }
            if icon_button(
                ui,
                "clear-topic-query",
                pos2(r.right() - 24., rect.center().y),
                Icon::Close,
                "Закрыть поиск",
                t,
            )
            .clicked()
            {
                self.close_topic_search(chat);
            }
            top += 46.;
        }
        self.forum.pane.filter_bar(ui, r, t, &mut top);
        p.hline(r.x_range(), top, Stroke::new(1., t.border));
        if self.forum.list_chat != Some(chat)
            || matches!(
                self.sheet,
                Sheet::Topics(_) | Sheet::TopicEditor(_) | Sheet::Forward(..)
            )
        {
            return;
        }
        let body = Rect::from_min_max(pos2(r.left(), top + 4.), r.max);
        if body.height() < 1. {
            return;
        }
        self.topic_rows(ui, body, chat, t, prefs);
    }
}

impl Desk {
    fn topic_rows(&mut self, ui: &mut Ui, body: Rect, chat: ChatId, t: Theme, prefs: &Prefs) {
        let list = child(ui, ("topic-rows", chat), body);
        let previewing = prefs.streamer;
        let demo = self.offline();
        let can_browse = self.can_browse_copies(chat, prefs);
        let can_edit = self.topic_admin(chat, prefs);
        let height = if prefs.compact {
            53.
        } else {
            prefs.row_height.clamp(58., 68.)
        };
        let now = chrono::Local::now();
        let loading = self.threads.loading.is_some() || self.forum.pane.due.is_some();
        let failed = self.forum.pane.failed;
        let extra = loading || failed || self.threads.more.is_some();
        let pending_query = self.forum.pane.due.is_some();
        let cursor = self.forum.pane.keys.cursor.filter(|_| {
            self.active.is_none()
                || self
                    .forum
                    .pane
                    .keys
                    .field
                    .is_some_and(|id| ui.memory(|m| m.has_focus(id)))
        });
        let mut row = None;
        let mut count = 0usize;
        let track = cursor.or_else(|| self.forum.pane.keys.reveal_id());
        let unread = self.forum.pane.filter.unread;
        let mut next_expiry = None;
        for v in &mut self.threads.topics {
            if let Some(at) = v.preview.as_ref().and_then(|p| p.expires) {
                if at <= now.timestamp() {
                    v.preview = None;
                } else {
                    next_expiry = Some(next_expiry.map_or(at, |soon: i64| soon.min(at)));
                }
            }
            if !filter::listed(v, unread) {
                continue;
            }
            if Some(v.id) == track {
                row = Some(count);
            }
            count += 1;
        }
        if let Some(at) = next_expiry {
            let ms = at
                .saturating_mul(1000)
                .saturating_sub(now.timestamp_millis());
            ui.ctx()
                .request_repaint_after(Duration::from_millis(ms.max(1) as u64));
        }
        let scroll = &mut self.forum.pane.scroll;
        scroll.resize(
            (count + usize::from(extra)) as f64 * f64::from(height),
            f64::from(body.height()),
        );
        self.forum.pane.filter.restore(scroll);
        self.forum
            .pane
            .keys
            .layout(row, scroll, height, body.height(), prefs.smooth);
        scroll_input(&list, body, scroll, prefs.motion(), false);
        let offset = scroll.offset() as f32;
        let start = (offset / height).floor() as usize;
        let rows = (body.height() / height).ceil() as usize + 1;
        let mut pick = None;
        let mut edit = None;
        let mut mute = None;
        let mut pin = None;
        let mut copies = None;
        let mut copied = false;
        let current = self
            .threads
            .current
            .as_ref()
            .filter(|v| v.chat == chat && v.post.is_none())
            .map(|v| v.top);
        for (i, v) in self
            .threads
            .topics
            .iter()
            .filter(|v| filter::listed(v, unread))
            .enumerate()
            .skip(start)
            .take(rows)
        {
            let r = xy(
                body.left() + 6.,
                (body.top() + i as f32 * height - offset).round(),
                body.width() - 12.,
                height,
            );
            let resp = hit(&list, ("topic", chat, v.id), r);
            let p = list.painter();
            let active = current == Some(v.id);
            if active || resp.hovered() {
                p.rect_filled(
                    r.shrink2(vec2(0., 1.)),
                    12,
                    if active { t.selected } else { t.hover },
                );
            }
            if !pending_query && cursor == Some(v.id) {
                p.rect_stroke(
                    r.shrink2(vec2(0., 1.)),
                    12,
                    Stroke::new(1.5, t.accent),
                    StrokeKind::Inside,
                );
            }
            let center = r.left_center() + vec2(23., 0.);
            Badge::from(v).paint(&mut self.images, p, center, t, prefs, demo);
            let x = r.left() + 46.;
            let y = r.center().y;
            let right = r.right() - 10.;
            let mut bound = right;
            if !previewing && v.date > 0 {
                let date = local_time(i64::from(v.date));
                let fmt = if date.date_naive() == now.date_naive() {
                    "%H:%M"
                } else {
                    "%d.%m"
                };
                let stamp = text(
                    p,
                    pos2(bound, y - 10.),
                    Align2::RIGHT_CENTER,
                    date.format(fmt).to_string(),
                    normal(11.8),
                    if active { t.accent } else { t.dim },
                );
                bound = stamp.left() - 7.;
            }
            let muted = !previewing
                && self
                    .chats
                    .get(&chat)
                    .is_some_and(|c| self.alerts.topic_rule(c, Some(v.id)).muted(now.timestamp()));
            if !previewing && (v.closed || muted) {
                icon(
                    p,
                    if v.closed { Icon::Lock } else { Icon::Mute },
                    pos2(bound - 7., y - 10.),
                    13.,
                    t.dim,
                );
                bound -= 17.;
            }
            let title = if previewing {
                "Тема"
            } else if v.title.is_empty() {
                "Без названия"
            } else {
                &v.title
            };
            line(p, pos2(x, y - 10.), bound - x, title, bold(14.), t.text);
            bound = right;
            if !previewing && v.unread > 0 && prefs.counters {
                let label = if v.unread > 999 {
                    "999+".to_owned()
                } else {
                    v.unread.to_string()
                };
                let width = (label.len() as f32 * 7. + 11.).max(21.);
                let pill = centered(pos2(right - width / 2., y + 11.), width, 20.);
                p.rect_filled(pill, 10, if muted { t.dim } else { t.action });
                text(
                    p,
                    pill.center(),
                    Align2::CENTER_CENTER,
                    label,
                    bold(12.),
                    Color32::WHITE,
                );
                bound -= width + 7.;
            } else if v.pinned && !previewing {
                icon(p, Icon::Pin, pos2(right - 7., y + 11.), 14., t.dim);
                bound -= 20.;
            }
            if prefs.counters
                && !previewing
                && let Some(k) = AlertKind::ALL.into_iter().find(|&k| v.alerts.get(k) > 0)
            {
                icon(
                    p,
                    attention::symbol(k),
                    pos2(bound - 8., y + 11.),
                    16.,
                    if k == AlertKind::Reaction {
                        t.red
                    } else {
                        t.accent
                    },
                );
                bound -= 22.;
            }
            let policy = previews::Filter {
                local: &self.local,
                prefs,
                history: self.histories.get(&chat),
                now: now.timestamp(),
            };
            let preview = v.preview.as_deref().filter(|m| {
                policy.allows((chat, Kind::Group), v.last, m.source, &m.body, m.expires)
            });
            let draft = drafts::preview::summary(
                &self.local,
                self.threads.drafts.get(&(chat, v.id)),
                chat,
                Some(v.id),
                active,
                prefs,
            );
            let mut sx = x;
            let subtitle = if previewing || !prefs.show_previews {
                "Содержимое скрыто"
            } else if let Some(text) = draft.as_deref() {
                text
            } else if let Some(msg) = preview {
                if !msg.author.is_empty() {
                    let name = format!("{}: ", msg.author);
                    let width = p
                        .layout_no_wrap(name.clone(), normal(13.2), t.accent)
                        .size()
                        .x
                        .min((bound - x) * 0.55);
                    line(
                        p,
                        pos2(sx, y + 11.),
                        width + 1.,
                        name,
                        normal(13.2),
                        t.accent,
                    );
                    sx += width + 1.;
                }
                &msg.body
            } else if v.closed {
                "Тема закрыта"
            } else if v.id == 1 {
                "Общая тема"
            } else {
                "Открыть тему"
            };
            line(
                p,
                pos2(sx, y + 11.),
                bound - sx,
                subtitle,
                normal(13.2),
                if draft.is_some() { t.red } else { t.soft },
            );
            if resp.clicked() && !pending_query {
                pick = Some(v.clone());
            }
            if !pending_query && !prefs.streamer {
                resp.context_menu(|ui| {
                    if menu_item(
                        ui,
                        if muted { Icon::Mute } else { Icon::Bell },
                        "Уведомления темы",
                        false,
                    ) {
                        mute = Some(v.id);
                    }
                    if can_browse && menu_item(ui, Icon::Trash, "Удалённые сообщения", false)
                    {
                        copies = Some(v.id);
                    }
                    if can_edit
                        && menu_item(
                            ui,
                            Icon::Pin,
                            if v.pinned {
                                "Открепить тему"
                            } else {
                                "Закрепить тему"
                            },
                            false,
                        )
                    {
                        pin = Some(v.id);
                    }
                    if let Some(url) = self
                        .chats
                        .get(&chat)
                        .and_then(|c| post_links::topic_link(c, v.id, prefs))
                        && menu_item(ui, Icon::Link, "Копировать ссылку на тему", false)
                    {
                        ui.ctx().copy_text(url);
                        copied = true;
                    }
                    if can_edit && menu_item(ui, Icon::Pen, "Управление темой", false)
                    {
                        edit = Some(v.clone())
                    }
                });
            }
        }
        let bottom = body.top() + count as f32 * height - offset;
        let foot = xy(body.left() + 14., bottom + 6., body.width() - 28., 38.);
        let mut more = false;
        if failed {
            more = button(&list, "topic-retry", foot, "Загрузить ещё раз", false, t).clicked();
        } else if loading {
            text(
                list.painter(),
                foot.center(),
                Align2::CENTER_CENTER,
                "Загружаем темы…",
                normal(13.),
                t.soft,
            );
        } else if self.threads.more.is_some() {
            more = if unread {
                button(
                    &list,
                    "topic-unread-more",
                    foot,
                    "Загрузить ещё темы",
                    false,
                    t,
                )
                .clicked()
            } else {
                scroll.remaining() < f64::from(height * 1.5)
            };
        } else if count == 0 {
            text(
                list.painter(),
                foot.center(),
                Align2::CENTER_CENTER,
                if unread {
                    "Нет непрочитанных тем"
                } else if self.threads.query.is_empty() {
                    "Пока нет тем"
                } else {
                    "Темы не найдены"
                },
                normal(13.),
                t.soft,
            );
            let all = foot.translate(vec2(0., 52.));
            if button(
                &list,
                "topic-list-reset",
                all,
                if unread {
                    "Показать все темы"
                } else if self.threads.query.is_empty() {
                    "Все сообщения"
                } else {
                    "Сбросить поиск"
                },
                false,
                t,
            )
            .clicked()
            {
                if unread {
                    self.forum.pane.set_filter(false);
                } else if self.threads.query.is_empty() {
                    self.topic_overview(chat)
                } else {
                    self.close_topic_search(chat)
                }
                return;
            }
        }
        scrollbar(&list, "topic-scroll", body, scroll, t);
        if copied {
            self.notify("Ссылка на тему скопирована");
        }
        if let Some(top) = copies {
            self.topic_copies(ui.ctx(), chat, top, prefs);
        } else if let Some(top) = mute {
            self.sheet = Sheet::TopicMute(chat, top);
        } else if let Some(top) = pin {
            self.review_topic_pin(chat, top, prefs);
        } else if let Some(topic) = pick {
            self.open_pane_topic(chat, topic, ui.ctx(), false);
        } else if let Some(topic) = edit {
            self.begin_topic(chat, Some(topic), prefs);
        } else if more && !loading {
            self.find_topics(chat, self.threads.more.is_some());
        }
    }
}
