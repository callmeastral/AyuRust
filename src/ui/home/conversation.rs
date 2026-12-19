use super::sidebar::menu_item;
use super::*;

impl Desk {
    pub(super) fn conversation(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &mut Prefs,
        perf: &Perf,
        compact: bool,
    ) {
        let p = ui.painter().clone();
        let custom = self
            .active
            .and_then(|id| self.local.styles.get(&id))
            .copied()
            .map(ChatStyle::sanitize);
        let shared = if custom.is_none() && !prefs.streamer && prefs.shared_themes {
            self.active
                .and_then(|chat| self.studio.shared_backdrop(&p, r, chat, t))
        } else {
            None
        };
        let t = shared.unwrap_or_else(|| {
            let t = custom.map_or(t, |s| Theme::styled(prefs.dark, s));
            self.studio.backdrop(
                &p,
                r,
                t,
                custom.unwrap_or_else(|| prefs.style()),
                prefs.streamer,
            );
            t
        });
        self.viewport.set_ink(t);
        let Some(mut c) = self.active.and_then(|id| self.chats.get(&id)).cloned() else {
            if self.forum.pane_chat().is_some() {
                self.topic_prompt(ui, r, t);
                return;
            }
            let center = r.center();
            p.circle_filled(center - vec2(0., 37.), 37., t.selected);
            icon(&p, Icon::Chat, center - vec2(0., 37.), 34., t.accent);
            text(
                &p,
                center + vec2(0., 27.),
                Align2::CENTER_CENTER,
                "Выберите чат",
                bold(22.),
                t.text,
            );
            let help = if self.offline() {
                "Демо работает без подключения к Telegram"
            } else {
                "Найдите собеседника или откройте переписку"
            };
            text(
                &p,
                center + vec2(0., 62.),
                Align2::CENTER_CENTER,
                help,
                normal(13.),
                t.soft,
            );
            if button(
                ui,
                "start",
                centered(center + vec2(0., 116.), 184., 40.),
                "Написать",
                true,
                t,
            )
            .clicked()
            {
                self.open_contacts();
            }
            return;
        };
        let thread = self
            .threads
            .current
            .as_ref()
            .map(|v| (v.title.clone(), v.closed));
        let general_closed =
            thread.is_none() && c.forum && !c.locked && self.forum.blocked(c.id, 1);
        if thread.is_some() || general_closed {
            c.locked = !self.thread_writable(c.id);
        }
        let header = xy(r.left(), r.top(), r.width(), 66.);
        let mut top = header.bottom();
        p.rect_filled(header, 0, t.panel);
        p.hline(header.x_range(), header.bottom(), Stroke::new(1., t.border));
        let cy = header.center().y;
        let mut x = r.left() + 21.;
        if thread.is_some() {
            if icon_button(
                ui,
                "thread-back",
                pos2(x, cy),
                Icon::Back,
                if self.forum.pane_chat() == Some(c.id) {
                    "К списку тем"
                } else {
                    "Назад к чату"
                },
                t,
            )
            .clicked()
            {
                self.thread_back();
                return;
            }
            x += 29.;
        } else if compact {
            if icon_button(ui, "back", pos2(x, cy), Icon::Back, "К диалогам", t).clicked()
            {
                self.close_chat();
                return;
            }
            x += 28.;
        }
        let center = pos2(x + 20., cy);
        if c.forum
            && !prefs.streamer
            && let Some(v) = self
                .threads
                .current
                .as_ref()
                .filter(|v| v.chat == c.id && v.post.is_none())
        {
            let demo = self.offline();
            forum::Badge::from(v).paint(&mut self.images, &p, center, t, prefs, demo);
        } else {
            self.images.avatar(&p, center, 41., &c, prefs, t);
        }
        let mut right = r.right() - 28.;
        let options = icon_button(ui, "chat-tools", pos2(right, cy), Icon::More, "Действия", t);
        Popup::menu(&options).show(|ui| {
            if self.can_browse_copies(c.id, prefs)
                && menu_item(ui, Icon::Trash, "Удалённые сообщения", false)
            {
                self.sheet = Sheet::Copies(Some(c.id), None);
            }
            if self.room_allowed(&c, prefs) && menu_item(ui, Icon::People, rooms::label(&c), false)
            {
                self.open_room(c.id, prefs);
            }
            if self.can_dial(&c, prefs) && menu_item(ui, Icon::VideoCall, "Видеозвонок", false)
            {
                self.open_video_call(c.id, prefs)
            }
            if self.can_dial(&c, prefs) && menu_item(ui, Icon::Phone, "Аудиозвонок", false)
            {
                self.open_voice(c.id, prefs);
            }
            if c.id == self.me
                && !prefs.streamer
                && menu_item(ui, Icon::Folder, "По исходным чатам", false)
            {
                self.open_saved_browser(prefs);
            }
            if c.id == self.me
                && !prefs.streamer
                && menu_item(ui, Icon::Bookmark, "Найти по меткам", false)
            {
                self.open_tags(prefs);
            }
            if c.forum
                && !prefs.streamer
                && let Some(v) = &self.threads.current
                && v.chat == c.id
                && v.post.is_none()
                && !self.forum.removed(c.id, v.top)
                && menu_item(ui, Icon::Bell, "Уведомления темы", false)
            {
                self.sheet = Sheet::TopicMute(c.id, v.top);
            }
            if c.forum && menu_item(ui, Icon::Hash, "Все темы", false) {
                self.reveal_topic_list(c.id);
            }
            if self.local.cloud_drafts
                && thread.is_none()
                && !c.locked
                && !c.left
                && !prefs.streamer
                && menu_item(ui, Icon::Cloud, "Черновик Telegram", false)
            {
                self.sheet = Sheet::Drafts(c.id);
            }
            if menu_item(ui, Icon::Send, "Исходящие", false) {
                self.sheet = Sheet::Outbox;
            }
            if menu_item(ui, Icon::Download, "Загрузки", false) {
                self.sheet = Sheet::Transfers;
            }
            if self.translation_menu(&c, prefs)
                && menu_item(ui, Icon::Language, "Перевод чата", false)
            {
                self.open_translation_settings(c.id, prefs);
            }
            if menu_item(ui, Icon::Sun, "Оформление чата", false) {
                self.style_room(c.id, prefs);
            }
            if menu_item(ui, Icon::Image, "Общие медиа", false) {
                self.open_side(Side::Media);
            }
            if menu_item(ui, Icon::Calendar, "Отложенные", false) {
                self.open_side(Side::Scheduled);
            }
            if menu_item(ui, Icon::Pin, "Закреплённые", false) {
                self.open_side(Side::Media);
                self.find.kind = Some(FindKind::Pinned);
                self.perform_find(false);
            }
            ui.separator();
            self.chat_menu(ui, c.id, prefs);
        });
        if self.active != Some(c.id) {
            return;
        }
        right -= 42.;
        if c.id == self.me && !prefs.streamer && r.width() > 352. {
            if icon_button(
                ui,
                "saved-sources",
                pos2(right, cy),
                Icon::Folder,
                "По исходным чатам",
                t,
            )
            .clicked()
            {
                self.open_saved_browser(prefs);
            }
            right -= 42.;
        }
        if c.forum && r.width() > 435. {
            if icon_button(ui, "all-topics", pos2(right, cy), Icon::Hash, "Темы", t).clicked() {
                self.reveal_topic_list(c.id);
                return;
            }
            right -= 42.;
        }
        if c.forum
            && !prefs.streamer
            && r.width() > 585.
            && let Some(v) = &self.threads.current
            && v.chat == c.id
            && v.post.is_none()
            && !self.forum.removed(c.id, v.top)
        {
            let muted = self
                .alerts
                .topic_rule(&c, Some(v.top))
                .muted(chrono::Utc::now().timestamp());
            if icon_button(
                ui,
                "mute-topic",
                pos2(right, cy),
                if muted { Icon::Mute } else { Icon::Bell },
                "Уведомления темы",
                t,
            )
            .clicked()
            {
                self.sheet = Sheet::TopicMute(c.id, v.top);
            }
            right -= 42.;
        }
        if r.width() > 510. {
            if icon_button(
                ui,
                "chat-info",
                pos2(right, cy),
                Icon::Window,
                &prefs
                    .hotkeys
                    .tip(Hotkey::Info, "Сведения о чате · Ctrl+Shift+H"),
                t,
            )
            .clicked()
            {
                self.open_side(if self.side == Side::Info {
                    Side::None
                } else {
                    Side::Info
                });
            }
            right -= 42.;
        }
        if icon_button(
            ui,
            "find",
            pos2(right, cy),
            Icon::Search,
            &prefs.hotkeys.tip(Hotkey::FindChat, "Поиск в чате · Ctrl+F"),
            t,
        )
        .clicked()
        {
            self.open_side(Side::Search);
        }
        if right - x >= 195. && thread.is_none() && c.room_active && self.room_allowed(&c, prefs) {
            right -= 42.;
            let center = pos2(right, cy);
            if icon_button(ui, "call-room", center, Icon::People, rooms::label(&c), t).clicked() {
                self.open_room(c.id, prefs);
            }
            p.circle_filled(center + vec2(10., -8.), 4.5, t.panel);
            p.circle_filled(center + vec2(10., -8.), 3., t.accent);
        }
        if right - x >= 195. && thread.is_none() && self.can_dial(&c, prefs) {
            right -= 42.;
            if icon_button(
                ui,
                "call-private",
                pos2(right, cy),
                Icon::Phone,
                "Аудиозвонок",
                t,
            )
            .clicked()
            {
                self.open_voice(c.id, prefs)
            }
        }
        if right - x >= 272. && thread.is_none() && self.can_dial(&c, prefs) {
            right -= 42.;
            if icon_button(
                ui,
                "call-video",
                pos2(right, cy),
                Icon::VideoCall,
                "Видеозвонок",
                t,
            )
            .clicked()
            {
                self.open_video_call(c.id, prefs)
            }
        }
        let tx = x + 53.;
        let title = thread
            .as_ref()
            .filter(|_| !prefs.streamer)
            .map_or_else(|| self.title(&c, prefs), |v| v.0.clone());
        if thread.is_some() {
            line(
                &p,
                pos2(tx, cy - 10.),
                right - 22. - tx,
                title,
                bold(16.3),
                t.text,
            );
        } else {
            self.images.title_badge(
                &p,
                xy(tx, cy - 21., right - 22. - tx, 22.),
                title,
                badges::Label::Header(&c),
                prefs,
                t,
            );
        }
        let recovery = self.histories.get(&c.id).and_then(|h| h.recovery.as_ref());
        let retry = recovery.is_some_and(|r| r.failed);
        let info = if !self.connected {
            "Ждём соединение…".to_owned()
        } else if retry {
            "Повторить загрузку пропущенных сообщений".to_owned()
        } else if recovery.is_some() {
            "Обновляем переписку…".into()
        } else if prefs.streamer {
            c.kind.label().to_owned()
        } else if thread.is_some() {
            self.title(&c, prefs)
        } else if self.typing.contains_key(&c.id) {
            "печатает…".into()
        } else if let Some(id) = prefs.peer_id.format(c.id) {
            format!("{}  ·  ID {id}", c.info)
        } else {
            c.info.clone()
        };
        line(
            &p,
            pos2(tx, cy + 11.5),
            right - 22. - tx,
            info,
            normal(12.8),
            if c.online || self.typing.contains_key(&c.id) {
                t.accent
            } else {
                t.dim
            },
        );
        if hit(
            ui,
            "heading",
            xy(x, header.top() + 6., right - 22. - x, header.height() - 12.),
        )
        .clicked()
        {
            if retry
                && let Some(v) = self
                    .histories
                    .get_mut(&c.id)
                    .and_then(|h| h.recovery.as_mut())
            {
                v.failed = false;
                ui.ctx().request_repaint();
            } else {
                self.open_side(Side::Info);
            }
        }
        if self.audio.has_bar() {
            let player = xy(r.left(), top + 1., r.width(), 58.);
            self.player_bar(ui, player, t, prefs);
            top += 59.;
        }
        if thread.is_none()
            && let Some(pin) = self.histories.get(&c.id).and_then(|h| h.pin.as_ref())
        {
            let strip = xy(r.left(), top + 1., r.width(), 49.);
            p.rect_filled(strip, 0, t.panel);
            p.rect_filled(xy(r.left() + 21., strip.top() + 8., 3., 33.), 2, t.accent);
            let label_x = r.left() + 35.;
            line(
                &p,
                pos2(label_x, strip.top() + 14.),
                r.width() - 80.,
                "Закреплённое сообщение",
                bold(12.),
                t.accent,
            );
            line(
                &p,
                pos2(label_x, strip.top() + 32.),
                r.width() - 80.,
                if prefs.streamer {
                    "Скрыто".to_owned()
                } else {
                    pin.preview()
                },
                normal(12.),
                t.soft,
            );
            icon(
                &p,
                Icon::Pin,
                strip.right_center() - vec2(27., 0.),
                19.,
                t.dim,
            );
            if hit(ui, "pinned", strip).clicked() {
                self.follow_message(c.id, pin.id);
            }
            top += 50.;
        }
        if !prefs.streamer
            && thread.is_none()
            && !c.locked
            && let Some(label) = self.draft_warning(c.id)
        {
            let strip = xy(r.left(), top + 1., r.width(), 40.);
            p.rect_filled(strip, 0, t.panel);
            icon(
                &p,
                Icon::Cloud,
                strip.left_center() + vec2(26., 0.),
                19.,
                t.accent,
            );
            line(
                &p,
                strip.left_center() + vec2(46., 0.),
                r.width() - 86.,
                label,
                bold(13.),
                t.accent,
            );
            icon(
                &p,
                Icon::Next,
                strip.right_center() - vec2(25., 0.),
                16.,
                t.dim,
            );
            if hit(ui, "draft-warning", strip).clicked() {
                self.sheet = Sheet::Drafts(c.id);
            }
            top += 41.;
        }
        use crate::settings::ChannelButton;
        let hide_bar = c.kind == Kind::Channel
            && c.locked
            && !c.left
            && prefs.channel_button == ChannelButton::Hidden;
        let bottom = if !self.selected.is_empty() {
            70.
        } else if hide_bar {
            0.
        } else if c.locked {
            62.
        } else {
            self.composer_height(ui, r, prefs)
        };
        let composer_rect = xy(r.left(), r.bottom() - bottom, r.width(), bottom);
        let mut area = xy(
            r.left(),
            top + 1.,
            r.width(),
            (composer_rect.top() - top - 9.).max(12.),
        );
        if area.height() > 174. {
            area.min.y += self.translation_strip(ui, area, &c, t, prefs);
        }
        let ad = self.sponsor_strip(ui, area, &c, t, prefs);
        if c.kind == Kind::Bot {
            area.min.y += ad;
        } else {
            area.max.y -= ad;
        }
        let mut view = child(ui, "timeline", area);
        self.timeline(&mut view, area, &c, prefs, t, perf);
        if !self.selected.is_empty() {
            self.selected_bar(ui, composer_rect, &c, t, prefs);
        } else if c.locked {
            if hide_bar {
                return;
            }
            p.rect_filled(composer_rect, 0, t.panel);
            if general_closed {
                if button(
                    ui,
                    "other-topic",
                    centered(composer_rect.center(), (r.width() - 40.).min(290.), 39.),
                    "Выбрать открытую тему",
                    true,
                    t,
                )
                .clicked()
                {
                    self.reset_topics(c.id);
                }
                return;
            }
            if thread.as_ref().is_some_and(|v| v.1) {
                text(
                    &p,
                    composer_rect.center(),
                    Align2::CENTER_CENTER,
                    if self
                        .threads
                        .current
                        .as_ref()
                        .is_some_and(|v| self.forum.removed(c.id, v.top))
                    {
                        "Тема удалена"
                    } else {
                        "Тема закрыта"
                    },
                    normal(14.),
                    t.dim,
                );
                return;
            }
            if c.kind == Kind::Channel
                && !c.left
                && prefs.channel_button == ChannelButton::Discuss
                && let Some(&id) = self.threads.linked.get(&c.id)
            {
                if button(
                    ui,
                    "channel-group",
                    centered(composer_rect.center(), (r.width() - 40.).min(260.), 39.),
                    "Обсуждение",
                    false,
                    t,
                )
                .clicked()
                {
                    if self.chats.contains_key(&id) {
                        self.select(id);
                    } else {
                        self.request(Request::UserChat(id));
                    }
                }
                return;
            }
            let label = if c.left {
                if c.kind == Kind::Channel {
                    "Подписаться"
                } else {
                    "Вступить в группу"
                }
            } else if c.muted {
                "Включить уведомления"
            } else {
                "Отключить уведомления"
            };
            if button(
                ui,
                "mute-bottom",
                centered(composer_rect.center(), (r.width() - 40.).min(260.), 39.),
                label,
                c.left,
                t,
            )
            .clicked()
            {
                self.request(Request::Dialog(
                    c.id,
                    if c.left {
                        DialogAction::Join
                    } else {
                        DialogAction::Mute(!c.muted)
                    },
                ));
            }
        } else {
            self.composer(ui, composer_rect, &c, t, prefs);
        }
    }

    fn selected_bar(&mut self, ui: &mut Ui, r: Rect, c: &Chat, t: Theme, prefs: &Prefs) {
        let p = ui.painter();
        p.rect_filled(r, 0, t.panel);
        let now = chrono::Utc::now().timestamp();
        self.selected.retain(|&id| {
            self.histories
                .get(&c.id)
                .and_then(|h| h.visible().get(id))
                .is_some_and(|m| {
                    id > 0
                        && m.meta.pending.is_none()
                        && m.expires.is_none_or(|t| t > now)
                        && self.local.accepts(m, c.kind, prefs)
                })
        });
        if self.selected.is_empty() {
            ui.ctx().request_repaint();
            return;
        }
        let mut ids: Vec<_> = self.selected.iter().copied().collect();
        ids.sort_unstable();
        let cy = r.center().y;
        if icon_button(
            ui,
            "cancel-select",
            pos2(r.left() + 26., cy),
            Icon::Close,
            "Снять выделение",
            t,
        )
        .clicked()
        {
            self.selected.clear();
            return;
        }
        let label = if r.width() >= 352. {
            format!("Выбрано · {}", ids.len())
        } else {
            ids.len().to_string()
        };
        line(
            p,
            pos2(r.left() + 53., cy),
            r.width() - 235.,
            label,
            bold(14.),
            t.text,
        );
        let keys = !self.sheet.open()
            && !self.emoji_open
            && !ui.ctx().egui_wants_keyboard_input()
            && !Popup::is_any_open(ui.ctx());
        let messages: Vec<_> = ids
            .iter()
            .filter_map(|id| self.histories.get(&c.id)?.get(*id))
            .collect();
        let delete = messages.len() == ids.len() && messages.iter().all(|m| m.can_delete(c));
        let allowed = messages.len() == ids.len()
            && messages.iter().all(|m| m.can_export())
            && !c.protected
            && !prefs.streamer;
        if allowed
            && ids.len() <= 12
            && icon_button(
                ui,
                "shot-selected",
                pos2(r.right() - 165., cy),
                Icon::Camera,
                "Снимок переписки",
                t,
            )
            .clicked()
        {
            self.begin_shot(c.id, ids.clone(), prefs);
            return;
        }
        if allowed
            && (icon_button(
                ui,
                "copy-selected",
                pos2(r.right() - 119., cy),
                Icon::Copy,
                "Скопировать · Ctrl+C",
                t,
            )
            .clicked()
                || keys && ui.input(|i| i.events.iter().any(|e| matches!(e, Event::Copy))))
        {
            ui.ctx().copy_text(
                messages
                    .iter()
                    .map(|m| {
                        if m.text.is_empty() {
                            m.media.label()
                        } else {
                            m.text.as_str()
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("\n"),
            );
            self.selected.clear();
            return;
        }
        if allowed
            && icon_button(
                ui,
                "share-selected",
                pos2(r.right() - 73., cy),
                Icon::Forward,
                "Переслать",
                t,
            )
            .clicked()
        {
            self.begin_forward(c.id, ids.clone(), prefs.silent);
        }
        if delete
            && (icon_button(
                ui,
                "delete-selected",
                pos2(r.right() - 27., cy),
                Icon::Trash,
                "Удалить · Del",
                t,
            )
            .clicked()
                || keys && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Delete)))
        {
            self.sheet = Sheet::Confirm(Confirm::Delete(c.id, ids));
        }
    }
}
