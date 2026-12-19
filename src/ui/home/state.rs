use super::*;
mod results;

impl Desk {
    pub(super) fn request(&mut self, r: Request) -> Ticket {
        self.next_ticket += 1;
        let ticket = self.next_ticket;
        self.queue.push_back((ticket, r));
        ticket
    }
    pub(super) fn dispatch(&mut self, ctx: &Context, prefs: &Prefs, bridge: Option<&Bridge>) {
        while let Some(&ticket) = self.cancel_reads.front() {
            if bridge.is_some_and(|b| !b.send(Command::CancelRead(ticket))) {
                ctx.request_repaint_after_secs(0.05);
                break;
            }
            self.cancel_reads.pop_front();
        }
        for key in self.images.next() {
            self.request(Request::Image(key));
        }
        for _ in 0..40 {
            let Some((ticket, req)) = self.queue.pop_front() else {
                break;
            };
            let req = match req {
                Request::Stickers(crate::telegram::Shelf::Emoji) if prefs.only_added_sets => {
                    Request::Stickers(crate::telegram::Shelf::InstalledEmoji)
                }
                other => other,
            };
            if self.offline() {
                let result = self.simulate(&req);
                let automatic = matches!(
                    req,
                    Request::Translate {
                        automatic: true,
                        ..
                    }
                );
                self.process(req, ticket, result, ctx, prefs);
                if automatic {
                    crate::ui::launch::request_animation(ctx)
                } else {
                    ctx.request_repaint();
                }
            } else if bridge.is_some_and(|b| b.send(Command::Job(ticket, req.clone()))) {
                self.pending.insert(ticket, req);
            } else {
                self.process(
                    req,
                    ticket,
                    Err("Запрос не отправлен. Проверьте соединение".into()),
                    ctx,
                    prefs,
                );
            }
        }
        if !self.queue.is_empty() {
            ctx.request_repaint();
        }
    }

    pub(in crate::ui) fn unread(&self) -> u32 {
        self.badge
    }
    pub(in crate::ui) fn background(
        &mut self,
        ctx: &Context,
        prefs: &Prefs,
        bridge: Option<&Bridge>,
    ) {
        self.update_read = None;
        self.prune_recent(prefs);
        self.stop_post();
        self.stop_typing();
        self.passcode_tick();
        self.viewport.cancel_peek();
        self.stop_animations();
        self.pause_camera();
        self.pause_room_video();
        self.voice_sync(ctx, prefs, bridge);
        if matches!(
            self.sheet,
            Sheet::Record(_) | Sheet::RecordRound(_) | Sheet::Movie(..) | Sheet::Story
        ) {
            self.drop_story();
            self.sheet = Sheet::None;
            self.sync_media();
            self.audio.reset_clip();
        }
        if !self.offline() && self.last_presence.is_none_or(|(active, _)| active) {
            self.request(Request::Status(false));
            self.last_presence = Some((false, Instant::now()));
        }
        let now = chrono::Utc::now().timestamp();
        if self.last_update != now {
            if self.last_update.div_euclid(86400) != now.div_euclid(86400) {
                self.clean_positions();
            }
            self.last_update = now;
            self.mute_tick(ctx, now);
            self.expire_messages(ctx, now);
        }
        if self.list_dirty
            && prefs.counters
            && (self.accounts.parked || (prefs.unread_badge && prefs.tray))
            && !prefs.streamer
        {
            self.rebuild_list();
        }
        self.flush();
        self.audio_tick(ctx, prefs, true);
        if !prefs.streamer {
            self.checkpoint(false);
        }
        self.draft_tick(ctx);
        self.reconcile(ctx);
        if !self.queue.is_empty() || !self.cancel_reads.is_empty() {
            self.dispatch(ctx, prefs, bridge);
        }
    }
    pub(in crate::ui) fn locked_tick(&mut self, ctx: &Context) {
        self.recent_text.clear();
        if self.copy_images.clear() {
            self.viewport.invalidate();
        }
        self.stop_post();
        self.sheet = Sheet::None;
        self.update_read = None;
        self.notice = None;
        self.sync_media();
        let now = chrono::Utc::now().timestamp();
        if self.last_update != now {
            if self.last_update.div_euclid(86400) != now.div_euclid(86400) {
                self.clean_positions();
            }
            self.last_update = now;
            self.mute_tick(ctx, now);
            self.expire_messages(ctx, now);
        }
        if self.dirty.is_some() {
            self.flush();
        }
    }
    pub(super) fn tick(&mut self, ctx: &Context, _prefs: &Prefs) {
        self.transfer_tick(ctx, _prefs);
        self.roster_tick(ctx, _prefs);
        self.draft_tick(ctx);
        self.schedule_tick(ctx);
        self.story_tick(ctx, _prefs);
        while let Ok(ev) = self.io_rx.try_recv() {
            match ev {
                LocalEvent::Notice(msg) => self.notify(msg),
                LocalEvent::Attach(chat, files) => {
                    if self.active == Some(chat) {
                        self.attach(files);
                    } else {
                        self.notify("Чат изменился. Файлы не прикреплены");
                    }
                }
                LocalEvent::Snapshot(revision, path) => self.save_shot(ctx, _prefs, revision, path),
                LocalEvent::Thumbnail(id, image) => self.previews.ready(ctx, id, image),
                LocalEvent::Save(job) => self.queue_save(job, _prefs),
            }
        }
        let now = chrono::Utc::now().timestamp();
        let active = ctx.input(|i| i.focused);
        if now != self.last_update {
            if self.last_update.div_euclid(86400) != now.div_euclid(86400) {
                self.clean_positions();
            }
            self.last_update = now;
            self.mute_tick(ctx, now);
            self.typing
                .retain(|_, at| at.elapsed() < Duration::from_secs(6));
            if !self.typing.is_empty() {
                ctx.request_repaint_after_secs(1.);
            }
            self.expire_messages(ctx, now);
        }
        if !self.offline()
            && self.last_presence.is_none_or(|(old, t)| {
                old != active || active && t.elapsed() > Duration::from_secs(45)
            })
        {
            self.request(Request::Status(active));
            self.last_presence = Some((active, Instant::now()));
        }
        self.reconcile(ctx);
        if self
            .composing
            .is_some_and(|(_, since)| since.elapsed() > Duration::from_secs(5))
            || !active
        {
            self.stop_typing();
        }
        self.report_views(ctx);
        self.content_tick(ctx);
        if let Some((chat, through, since)) = self.update_read {
            if !active
                || self.active != Some(chat)
                || self.sheet.open()
                || self.viewport.locating.is_some()
                || self.viewport.retry.is_some()
            {
                self.update_read = None;
            } else if since.elapsed() >= Duration::from_millis(250) {
                self.update_read = None;
                if self
                    .chats
                    .get(&chat)
                    .is_some_and(|c| c.read_in < through && c.unread > 0)
                {
                    self.request(Request::Read { chat, through });
                }
            } else {
                ctx.request_repaint_after_secs(0.26);
            }
        }
        if let Some(at) = self.find.dirty {
            if at.elapsed() >= Duration::from_millis(300) {
                self.perform_find(false);
            } else {
                ctx.request_repaint_after_secs(0.31);
            }
        }
        if self
            .writer
            .as_ref()
            .is_some_and(crate::storage::Writer::failed)
        {
            self.notify("Не удалось сохранить черновики");
        }
        if let Some(dirty) = self.dirty {
            if dirty.elapsed() > Duration::from_secs(1) {
                self.flush();
            } else {
                ctx.request_repaint_after_secs(1.05);
            }
        }
        if self.list_dirty {
            self.rebuild_list();
        }
        if !self.sheet.open()
            && self.active.is_some()
            && !self.details_visible
            && self.ranking.return_chat.is_none()
        {
            let dropped = ctx.input(|i| {
                i.raw
                    .dropped_files
                    .iter()
                    .map(|file| file.path().to_owned())
                    .collect::<Vec<_>>()
            });
            if !dropped.is_empty() {
                self.attach(dropped);
            }
        }
    }

    fn expire_messages(&mut self, ctx: &Context, now: i64) {
        self.in_flight.expire(now);
        // Avoid scanning old message bodies until the earliest deadline.
        let mut due = HashMap::<ChatId, Vec<MsgId>>::new();
        let mut next = None;
        let mut track = |when: i64| {
            next = Some(next.map_or(when, |old: i64| old.min(when)));
        };
        for (&chat, h) in &mut self.histories {
            if h.next_expiry().is_some_and(|t| t <= now) {
                due.entry(chat).or_default().extend(h.expired_ids(now));
            }
            if let Some(at) = h.next_expiry().filter(|t| *t > now) {
                track(at);
            }
        }
        if let Some(chat) = self.forum.list_chat {
            for t in &self.threads.topics {
                if let Some(at) = t.preview.as_ref().and_then(|p| p.expires) {
                    if at <= now {
                        due.entry(chat).or_default().push(t.last);
                    } else {
                        track(at);
                    }
                }
            }
        }
        for (chat, id, at) in self.audio.expiring_tracks() {
            if at <= now {
                due.entry(chat).or_default().push(id);
            } else {
                track(at);
            }
        }
        for (&chat, &(id, at)) in &self.expiring_previews {
            if at <= now {
                due.entry(chat).or_default().push(id);
            } else {
                track(at);
            }
        }
        for m in &self.find.results {
            if let Some(at) = m.expires {
                if at <= now {
                    due.entry(m.chat).or_default().push(m.id);
                } else {
                    track(at);
                }
            }
        }
        for (chat, mut ids) in due {
            ids.sort_unstable();
            ids.dedup();
            if !ids.is_empty() {
                self.remove_messages(chat, &ids);
            }
        }
        if let Some(when) = next {
            ctx.request_repaint_after(Duration::from_secs((when - now).max(1) as u64));
        }
    }

    pub(super) fn save_draft(&mut self) {
        if self.draft.edit.is_none()
            && let Some(chat) = self.active
        {
            self.draft.check_preview();
            let key = outbox::key(chat, self.threads.current.as_ref().map(|t| t.top));
            if let Some(choice) = self.draft.web_choice.as_deref() {
                self.local.preview_choices.insert(key, choice.clone());
            } else {
                self.local.preview_choices.remove(&key);
            }
        }
        self.save_retry();
        if self.save_thread_draft() {
            return;
        }
        if let Some(id) = self.active {
            if self.draft.edit.is_none() {
                if self.draft.entities.is_empty() || self.draft.text.trim().is_empty() {
                    self.local.formats.remove(&id);
                } else {
                    self.local.formats.insert(id, self.draft.entities.clone());
                }
                if let Some(id_effect) = self
                    .draft
                    .effect
                    .filter(|_| !self.draft.text.trim().is_empty())
                {
                    self.local.draft_effects.insert(id, id_effect);
                } else {
                    self.local.draft_effects.remove(&id);
                }
                if self.draft.no_preview && !self.draft.text.trim().is_empty() {
                    self.local.no_preview_drafts.insert(id);
                } else {
                    self.local.no_preview_drafts.remove(&id);
                }
                if self.draft.text.trim().is_empty() {
                    self.local.drafts.remove(&id);
                } else {
                    self.local.drafts.insert(id, self.draft.text.clone());
                }
            }
            if !self.draft.empty() || self.draft.reply.is_some() || self.draft.edit.is_some() {
                self.drafts.insert(id, self.draft.clone());
            } else {
                self.drafts.remove(&id);
            }
        }
    }

    pub(super) fn select(&mut self, id: ChatId) {
        self.ranking.return_chat = None;
        if !self.chats.contains_key(&id) {
            return;
        }
        if self.forum.pane_chat().is_some_and(|chat| chat != id) {
            self.leave_topic_list();
        }
        self.stop_alert_navigation();
        self.leave_thread();
        self.cancel_location();
        self.travel.clear();
        if self.active == Some(id) {
            self.latest(id);
            self.side = Side::None;
            return;
        }
        self.stop_typing();
        self.save_draft();
        if let Some(old) = self.active {
            if let Some(anchor) = self.viewport.anchor() {
                self.saved_anchors.insert(old, anchor);
            } else {
                self.saved_anchors.remove(&old);
            }
        }
        self.clear_suggestions();
        self.active = Some(id);
        self.inspect_topic(id, 1);
        self.sponsored.opened = false;
        if self.chats.get(&id).is_some_and(|c| c.kind == Kind::Channel)
            && !self.threads.linked.contains_key(&id)
        {
            self.request(Request::Profile(id));
        }
        if !self.offline()
            && self
                .chats
                .get(&id)
                .is_some_and(|c| matches!(c.kind, Kind::Channel | Kind::Bot))
            && self.sponsored.should_load(id)
            && !self
                .pending
                .values()
                .any(|r| matches!(r,Request::Sponsored(c)if *c==id))
        {
            self.request(Request::Sponsored(id));
        }
        self.draft = self.drafts.remove(&id).unwrap_or_else(|| Draft {
            text: self.local.drafts.get(&id).cloned().unwrap_or_default(),
            entities: self.local.formats.get(&id).cloned().unwrap_or_default(),
            effect: self.local.draft_effects.get(&id).copied(),
            no_preview: self.local.no_preview_drafts.contains(&id),
            web_choice: self
                .local
                .preview_choices
                .get(&outbox::key(id, None))
                .cloned()
                .map(Box::new),
            ..Default::default()
        });
        self.viewport = Viewport::default();
        self.resume_retry(id, None);
        self.viewport.restore = self.saved_anchors.get(&id).copied();
        self.viewport.start_unread = self.viewport.restore.is_none()
            && self
                .chats
                .get(&id)
                .is_some_and(|c| c.unread > 0 && c.read_in < c.last_id);
        self.viewport.to_end = self.viewport.restore.is_none();
        self.side = Side::None;
        self.info = None;
        self.members.clear();
        self.stop_roster();
        self.reset_find();
        self.selected.clear();
        self.emoji_open = false;
        self.new_count = 0;
        self.focus_composer = true;
        self.update_read = None;
        if self.offline() {
            self.demo_history(id, 90);
        } else {
            let h = self.histories.entry(id).or_default();
            if !h.initial && !h.loading && !h.load_failed {
                self.load_older(id);
            }
            self.request(Request::Pinned(id));
            if self.chats.get(&id).is_some_and(Chat::slowed) {
                self.request(Request::Profile(id));
            }
        }
        if self.histories.len() > 32 && !self.offline() {
            let old = self
                .histories
                .iter()
                .filter(|(key, h)| {
                    **key != id && !h.loading && !h.iter().any(|m| m.meta.pending.is_some())
                })
                .min_by_key(|(key, _)| self.chats.get(key).map_or(0, |c| c.time))
                .map(|(&k, _)| k);
            if let Some(k) = old {
                self.histories.remove(&k);
                self.saved_anchors.remove(&k);
            }
        }
    }
    pub(super) fn latest(&mut self, chat: ChatId) {
        self.cancel_location();
        self.travel.clear();
        if self.threads.current.is_some()
            && self
                .histories
                .get(&chat)
                .and_then(|h| h.lookback.as_ref())
                .is_some_and(|v| !v.latest)
        {
            self.reload_thread_tail(chat);
        }
        if self.threads.current.is_none()
            && self
                .histories
                .get_mut(&chat)
                .and_then(|h| h.lookback.take())
                .is_some()
        {
            self.viewport = Viewport::default();
            self.selected.clear();
        }
        self.viewport.to_end = true;
        self.viewport.jump = None;
        self.new_count = 0;
    }
    pub(super) fn load_newer(&mut self, chat: ChatId) {
        let Some(l) = self
            .histories
            .get_mut(&chat)
            .and_then(|h| h.lookback.as_mut())
        else {
            return;
        };
        if self.profile.is_none() || l.newer_pending || l.latest {
            return;
        }
        let offset = l.history.latest().map_or(l.anchor, |m| m.id);
        l.newer_pending = true;
        l.newer_failed = false;
        let anchor = l.anchor;
        if l.thread {
            self.request(Request::ThreadWindow {
                chat,
                top: anchor,
                id: offset,
                newer: true,
            });
            return;
        }
        self.request(Request::InWindow {
            chat,
            anchor,
            offset,
            newer: true,
        });
    }
    pub(super) fn load_older(&mut self, chat: ChatId) {
        let h = self.histories.entry(chat).or_default();
        if let Some(l) = &mut h.lookback {
            if l.history.loading || l.history.end || self.profile.is_none() && !l.thread {
                return;
            }
            l.history.loading = true;
            l.history.load_failed = false;
            let offset = l.history.cursor;
            let anchor = l.anchor;
            if l.thread {
                self.request(Request::ThreadPage {
                    chat,
                    top: anchor,
                    before: offset,
                });
            } else {
                self.request(Request::InWindow {
                    chat,
                    anchor,
                    offset,
                    newer: false,
                });
            }
            return;
        }
        if h.loading || h.end || self.profile.is_none() {
            return;
        }
        h.load_failed = false;
        h.loading = true;
        let before = h.cursor;
        self.request(Request::History { chat, before });
    }

    pub(super) fn close_chat(&mut self) {
        self.ranking.return_chat = None;
        self.stop_alert_navigation();
        self.clear_suggestions();
        self.reset_find();
        self.cancel_location();
        self.travel.clear();
        self.leave_thread();
        self.stop_typing();
        self.save_draft();
        self.active = None;
        self.stop_roster();
        self.side = Side::None;
        self.emoji_open = false;
        self.selected.clear();
        self.viewport = Viewport::default();
    }
    pub(super) fn stop_typing(&mut self) {
        if let Some((chat, _)) = self.composing.take()
            && !self.offline()
        {
            self.request(Request::Typing {
                chat,
                top: self.threads.current.as_ref().map(|v| v.top),
                cancel: true,
            });
        }
    }
    pub(super) fn typed(&mut self, chat: ChatId, ctx: &Context) {
        self.sticker_hints.edited();
        self.changed();
        if self.draft.text.is_empty() {
            self.stop_typing();
            return;
        }
        if !self.offline()
            && self.draft.edit.is_none()
            && self
                .composing
                .is_none_or(|(peer, at)| peer != chat || at.elapsed() >= Duration::from_secs(4))
        {
            self.request(Request::Typing {
                chat,
                top: self.threads.current.as_ref().map(|v| v.top),
                cancel: false,
            });
            self.composing = Some((chat, Instant::now()));
            ctx.request_repaint_after_secs(5.1);
        }
    }

    pub(super) fn send(&mut self, prefs: &Prefs) {
        let Some(chat) = self.active else {
            return;
        };
        if !self.thread_writable(chat) {
            return;
        }
        if let Some(target) = &self.draft.caption_target
            && (target.chat != chat
                || self
                    .histories
                    .get(&chat)
                    .and_then(|h| h.get(target.id))
                    .is_none_or(|m| !target.matches(m)))
        {
            self.notify("Сообщение изменилось. Откройте подпись заново");
            return;
        }
        if let Some(effect) = self.draft.effect
            && !self.validate_effect(chat, effect, prefs)
        {
            return;
        }
        let immediate = self.draft.edit.is_none() && self.draft.scheduled.is_none();
        if !Limit::for_draft(&self.draft).all(|kind| self.check_posting(chat, kind, immediate)) {
            return;
        }
        if let Some(quote) = &self.draft.quote
            && let Some(id) = self.draft.reply
            && let Some(src) = self.histories.get(&chat).and_then(|h| h.get(id))
            && (!src.can_export() || !quote.matches(&src.text))
        {
            self.notify("Исходное сообщение изменено. Выделите цитату заново");
            return;
        }
        if let Err(e) = self.draft.validate(chrono::Utc::now().timestamp()) {
            self.notify(e);
            return;
        }
        self.stop_typing();
        let mut draft = std::mem::take(&mut self.draft);
        self.editor = Default::default();
        draft.silent |= prefs.silent;
        if let Some(topic) = &self.threads.current {
            draft.thread = Some(topic.top);
            draft.forum = self.chats.get(&chat).is_some_and(|c| c.forum);
        }
        let preview = prefs.link_preview
            && !draft.no_preview
            && !self
                .chats
                .get(&chat)
                .is_some_and(|c| c.denies(Limit::Links));
        draft.check_preview();
        if !preview {
            draft.web_choice = None;
        }
        draft.prepare_delivery(chat, prefs.send_markdown, preview);
        let ticket = self.request(Request::Send {
            chat,
            draft: draft.clone(),
            markdown: prefs.send_markdown,
            preview,
        });
        self.draft_sent(chat, &draft, ticket);
        if draft.edit.is_none() && draft.scheduled.is_none() {
            let media = draft
                .files
                .first()
                .map(|path| Media {
                    kind: MediaKind::File,
                    title: path.label(),
                    ..Default::default()
                })
                .unwrap_or_default();
            let message = Message {
                chat,
                id: -(ticket.min(i32::MAX as u64) as i32),
                sender: self.me,
                author: self.name.as_str().into(),
                outgoing: true,
                time: chrono::Utc::now().timestamp(),
                text: draft.text.clone(),
                entities: draft.entities.clone().into(),
                media: media.into(),
                reply: draft.target().id,
                meta: crate::model::MessageFields {
                    reply_extra: ReplyExtra::quoted(&draft.quote),
                    effect: draft.effect,
                    pending: Some(ticket),
                    ..Default::default()
                }
                .into(),
                thread: draft.thread,
                ..Default::default()
            };
            self.latest(chat);
            self.histories.entry(chat).or_default().upsert(message);
        }
        if let Some(topic) = &self.threads.current {
            self.threads.drafts.remove(&(chat, topic.top));
            self.local.thread_drafts.remove(&topic.key());
            self.local.thread_formats.remove(&topic.key());
            self.local.no_preview_topics.remove(&topic.key());
            self.local.preview_choices.remove(&topic.key());
        } else {
            self.local.drafts.remove(&chat);
            self.local.formats.remove(&chat);
            self.drafts.remove(&chat);
            self.local.no_preview_drafts.remove(&chat);
            self.local.draft_effects.remove(&chat);
            self.local.preview_choices.remove(&outbox::key(chat, None));
        }
        self.remember_delivery(chat, &draft);
        self.focus_composer = true;
        self.clear_suggestions();
        self.emoji_open &= self.emoji_dock.is_some();
        self.changed();
    }

    pub(super) fn retry(&mut self, chat: ChatId, ticket: Ticket) {
        if self.active != Some(chat)
            || self
                .failures
                .get(&ticket)
                .and_then(|d| d.delivery.as_ref())
                .is_some_and(|p| p.chat != chat)
        {
            return;
        }
        if !self.draft.empty() || self.draft.reply.is_some() || self.draft.edit.is_some() {
            self.notify("Освободите поле ввода, чтобы восстановить сообщение");
            return;
        }
        if self
            .failures
            .get(&ticket)
            .is_some_and(|d| d.thread != self.threads.current.as_ref().map(|t| t.top))
        {
            self.notify("Откройте исходную ветку для повтора");
            return;
        }
        if let Some(mut draft) = self.failures.remove(&ticket) {
            draft.scheduled = None;
            draft.repeat = None;
            let key = draft.delivery.as_ref().and_then(|v| v.ids.first()).copied();
            self.draft = draft;
            self.focus_composer = true;
            if let Some(h) = self.histories.get_mut(&chat) {
                h.discard_pending(ticket);
            }
            if let Some(id) = key {
                self.forget_delivery(id);
            }
            self.changed();
        }
    }

    pub(super) fn open_side(&mut self, side: Side) {
        let Some(chat) = self.active else {
            return;
        };
        self.side = side;
        self.emoji_open = false;
        self.reset_find();
        match side {
            Side::None => (),
            Side::Info => {
                self.info = None;
                self.request(Request::Profile(chat));
            }
            Side::Search => self.focus_find = true,
            Side::Media => {
                self.find.kind = Some(FindKind::Photos);
                self.perform_find(false);
            }
            Side::Members => self.start_roster(MemberGroup::All),
            Side::Scheduled => {
                self.scheduled.clear();
                self.load_planned(chat);
            }
        }
    }
    pub(super) fn jump(&mut self, chat: ChatId, id: MsgId) {
        if self.active != Some(chat) {
            self.select(chat);
        }
        self.cancel_location();
        if self.active != Some(chat) {
            return;
        }
        if self.threads.current.is_some()
            && !self
                .histories
                .get(&chat)
                .is_some_and(|h| h.visible().get(id).is_some())
        {
            self.leave_thread();
        }
        let h = self.histories.entry(chat).or_default();
        if h.lookback.is_some() && h.position(id).is_some() && h.visible().position(id).is_none() {
            h.lookback = None;
            self.viewport = Viewport::default();
        }
        self.update_read = None;
        self.viewport.to_end = false;
        self.viewport.jump = Some(id);
        self.viewport.restore = None;
        if h.visible().get(id).is_none() {
            self.travel.pending = Some(self.request(Request::Around { chat, id }));
        }
        if self.details_visible {
            self.side = Side::None;
        }
    }

    pub(super) fn keys(&mut self, ctx: &Context, prefs: &mut Prefs) {
        if !matches!(self.sheet, Sheet::Directory) {
            self.directory.clear();
        }
        if matches!(self.sheet, Sheet::Shortcuts) {
            self.tools.key_editor.read(ctx)
        }
        if self.sheet.open() || Popup::is_any_open(ctx) {
            return;
        }
        if !ctx.input(|i| {
            i.focused
                && i.events
                    .iter()
                    .any(|e| matches!(e, egui::Event::Key { pressed: true, .. }))
        }) {
            return;
        }
        if self.media_hold.escape(ctx) || self.viewport.peek_escape(ctx) {
            return;
        }
        if self.topic_list_keys(ctx) || self.account_keys(ctx) || self.dialog_keys(ctx, prefs) {
            return;
        }
        self.style_keys(ctx, prefs);
        if self.sheet.open() {
            return;
        }
        let consume = |mods, key| crate::settings::shortcuts::fixed(ctx, mods, key);
        if consume(Modifiers::NONE, Key::Escape) {
            if self.emoji_open {
                if self.picker.escape_tones() {
                    ctx.request_repaint();
                    return;
                }
                self.emoji_open = false;
                self.focus_composer = true;
            } else if self.sticker_hints.dismiss() || self.dismiss_suggestions() {
                self.focus_composer = true;
                ctx.request_repaint();
                return;
            } else if !self.selected.is_empty() {
                self.selected.clear();
            } else if self.side != Side::None {
                self.reset_find();
                self.side = Side::None;
            } else if let Some(side) = self.find.return_to_results.take() {
                self.side = side;
            } else if self.draft.edit.is_some() {
                self.draft = Draft::default();
            } else if self.draft.reply.is_some() {
                self.draft.unreply();
            } else if let Some(point) = self
                .viewport
                .locating
                .map(|(_, v)| v)
                .or(self.viewport.retry)
            {
                match point {
                    crate::telegram::Origin::Unread(_) => self.close_chat(),
                    crate::telegram::Origin::TopicUnread { .. } => self.thread_back(),
                    crate::telegram::Origin::Date(_)
                    | crate::telegram::Origin::TopicDate { .. } => self.cancel_location(),
                }
            } else if self.travel.can_back() {
                self.move_in_history(false);
            } else if self.threads.current.is_some() {
                self.thread_back();
            } else if self.forum.pane_chat().is_some() {
                self.leave_topic_list();
            } else if !self.sidebar_search.is_empty() {
                self.sidebar_search.clear();
                self.search_dialogs();
            } else {
                self.close_chat();
            }
        }

        if matches!(self.side, Side::Search | Side::Media) || self.find.return_to_results.is_some()
        {
            if consume(Modifiers::SHIFT, Key::F3) {
                self.search_step(-1);
                return;
            }
            if consume(Modifiers::NONE, Key::F3) {
                self.search_step(1);
                return;
            }
        }
        if let Some(action) = prefs.hotkeys.take(ctx, None) {
            self.run_hotkey(action, ctx, prefs);
        }
    }
}
