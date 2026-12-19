use super::*;

impl Desk {
    pub(in crate::ui::home) fn merge_dialogs(&mut self, rows: Vec<Chat>) {
        let now = chrono::Utc::now().timestamp();
        for mut c in rows {
            if c.protected || c.left {
                self.recent_text.forget(copies::Removal::Chat(c.id));
            }
            if (c.protected || c.left) && self.local.copies.erase(Some(c.id), None) {
                self.changed();
            }
            if (c.protected || c.left) && self.local.revisions.forget(Some(c.id), &[]) {
                self.changed();
            }
            if !c.slowed() {
                self.pace.remove(&c.id);
            } else if self.active == Some(c.id)
                && self.chats.get(&c.id).is_none_or(|old| !old.slowed())
                && !self.offline()
            {
                self.request(Request::Profile(c.id));
            }
            if let Some(old) = self.chats.get(&c.id) {
                if c.pinned && c.pin_slot == 0 && old.pinned {
                    c.pin_slot = old.pin_slot;
                }
                if self
                    .histories
                    .get(&c.id)
                    .is_some_and(|h| h.deleted.contains(&c.last_id))
                {
                    c.time = old.time;
                    c.preview = old.preview.clone();
                    c.preview_source = old.preview_source;
                    c.preview_expires = old.preview_expires;
                    c.last_id = old.last_id;
                }
                c.read_out = c.read_out.max(old.read_out);
                if c.read_in < old.read_in {
                    c.read_in = old.read_in;
                    if c.last_id <= old.read_in && old.unread == 0 {
                        c.unread = 0;
                    }
                }
                if (old.time, old.last_id) > (c.time, c.last_id)
                    && self
                        .histories
                        .get(&c.id)
                        .is_none_or(|h| !h.deleted.contains(&old.last_id))
                {
                    c.time = old.time;
                    c.unread = old.unread;
                    c.preview = old.preview.clone();
                    c.preview_source = old.preview_source;
                    c.preview_expires = old.preview_expires;
                    c.last_id = old.last_id;
                }
            } else if self.list_dirty {
                self.order.push(c.id);
            }
            let id = c.id;
            if !self.offline()
                && let Some(h) = self.histories.get_mut(&id)
                && h.initial
                && c.last_id > h.last_remote().map_or(0, |m| m.id)
                && h.recovery.is_none()
            {
                h.remember_tail();
                if self.active == Some(id) {
                    self.update_read = None;
                }
            }
            self.alerts.evaluate(&mut c, now);
            self.last_update = 0;
            self.index_bot(&c);
            self.chats.insert(id, c);
            self.track_preview(id);
            self.update_dialog(id, false);
        }
    }
    fn track_preview(&mut self, chat: ChatId) {
        if let Some(c) = self.chats.get(&chat)
            && let Some(t) = c.preview_expires
        {
            self.expiring_previews.insert(chat, (c.last_id, t));
            self.last_update = 0;
        } else {
            self.expiring_previews.remove(&chat);
        }
    }
    pub(in crate::ui) fn event(&mut self, e: Wire, ctx: &Context, prefs: &Prefs) {
        match e {
            Wire::TagsChanged => self.tags_dirty(),
            Wire::SavedOrder => self.refresh_saved(),
            Wire::TopicRule(chat, top, rule) => self.incoming_topic_rule(chat, top, rule),
            Wire::Topic(chat, change) => self.topic_notice(chat, change),
            Wire::Story(change) => self.story_event(change, ctx),
            Wire::Web(change) => self.refresh_web(change),
            Wire::JoinRequests(chat, n) => self.join_request_update(chat, n, ctx),
            Wire::Voice(event) => self.voice_event(event, ctx, prefs),
            Wire::Room(change) => self.room_event(*change, ctx, prefs),
            Wire::Notice(s) => self.notify(s),
            Wire::SignedOutFailed(s) => {
                self.checking_out = false;
                self.notify(s);
            }
            Wire::Connected(v) => {
                let old = self.connected;
                self.connected = v;
                if !v {
                    self.update_read = None;
                    for h in self.histories.values_mut() {
                        h.remember_tail();
                    }
                } else if !old {
                    self.refresh_requested = true;
                    self.refresh_stories();
                    if let Some(chat) = self.active {
                        self.sync.pin(chat);
                        self.inspect_topic(chat, 1);
                        if let Some(t) = &self.threads.current {
                            self.inspect_topic(chat, t.top);
                        }
                    }
                }
            }
            Wire::PollChanged { chat, id, poll } => self.refresh_poll(chat, id, poll),
            Wire::DraftChanged(chat, value) => self.draft_arrived(chat, value),
            Wire::FoldersChanged => self.refresh_folders(),
            Wire::Dialogs(rows) => self.merge_dialogs(rows),
            Wire::Progress(ticket, done, total) => {
                if self.pending.contains_key(&ticket) {
                    self.downloads.sample(ticket, done);
                    self.progress.insert(ticket, (done, total));
                }
            }
            Wire::Reply(ticket, mut result) => {
                self.in_flight.apply(ticket, &mut result);
                self.downloads.end(ticket);
                self.progress.remove(&ticket);
                if let Some(req) = self.pending.remove(&ticket) {
                    self.process(req, ticket, result, ctx, prefs);
                }
            }
            Wire::NewCall(m, call) => {
                self.call_arrived(&m, call, prefs);
                self.event(Wire::New(m), ctx, prefs);
            }
            Wire::PaperChanged(chat) => self.theme_notice(chat),
            Wire::TimerChanged {
                chat,
                seconds,
                service,
            } => {
                self.history_timer(chat, seconds, None);
                if let Some(message) = service {
                    self.event(Wire::New(message), ctx, prefs);
                }
            }
            Wire::NewTheme(m) => {
                self.theme_notice(m.chat);
                self.event(Wire::New(m), ctx, prefs);
            }
            Wire::New(mut m) => {
                if m.chat == self.me {
                    self.refresh_saved();
                }
                self.route_forum(&mut m, true);
                let chat = m.chat;
                self.incoming_alert(&m, ctx, prefs);
                self.recent_update(&m, true, prefs);
                self.insert_message(*m, true);
                self.typing.remove(&chat);
            }
            Wire::Edited(mut m) => {
                if m.chat == self.me {
                    self.refresh_saved();
                }
                if m.expires
                    .is_some_and(|t| t <= chrono::Utc::now().timestamp())
                {
                    self.remove_messages(m.chat, &[m.id]);
                    return;
                }
                if self.histories.get(&m.chat).is_some_and(|h| {
                    h.deleted.contains(&m.id)
                        || h.get(m.id).is_some_and(|old| old.edit_time > m.edit_time)
                }) {
                    return;
                }
                self.remember_revision(&m, prefs);
                self.route_forum(&mut m, false);
                self.recent_update(&m, false, prefs);
                self.edited_downloads(&m);
                self.in_flight.edited(&self.pending, &m);
                self.track_edited(&m, prefs);
                self.movie_edited(&m, ctx);
                if self.local.playback.edit(&m) {
                    self.changed();
                }
                if self.active != Some(m.chat) {
                    self.viewport.discard_reply_sources(m.chat, &[m.id]);
                }
                self.shot_changed(m.chat, m.id);
                self.alerts.dismiss(m.chat, &[m.id]);
                self.directory.edit(&m);
                if self.active == Some(m.chat) {
                    self.find.snippets.remove(&m.id);
                    if let Ok(i) = self.find.results.binary_search_by(|row| m.id.cmp(&row.id)) {
                        if self
                            .chats
                            .get(&m.chat)
                            .is_some_and(|c| self.local.accepts(&m, c.kind, prefs))
                        {
                            self.find.results[i].clone_from(&m);
                        } else {
                            self.find.results.remove(i);
                        }
                    }
                    if self
                        .histories
                        .get(&m.chat)
                        .and_then(|h| h.get(m.id))
                        .is_some_and(|old| old.media != m.media || old.protected != m.protected)
                    {
                        self.images.remove(m.chat, m.id);
                        self.gallery.purge(m.chat, &[m.id]);
                        self.viewport.revealed.remove(&m.id);
                    }
                }
                self.insert_message(*m, false);
            }
            Wire::Deleted(chat, ids) => {
                if chat.is_none() {
                    if self.local.revisions.forget_private(&ids) {
                        self.changed();
                    }
                    self.directory.remove_private(&ids);
                    if self.local.playback.remove_private(&ids) {
                        self.changed();
                    }
                    self.calls.remove(&ids);
                    self.in_flight.deleted(&self.pending, None, &ids);
                }
                let targets = if let Some(id) = chat {
                    vec![id]
                } else {
                    self.histories
                        .keys()
                        .copied()
                        .chain(
                            self.chats
                                .values()
                                .filter(|c| ids.contains(&c.last_id))
                                .map(|c| c.id),
                        )
                        .chain(self.find.results.iter().map(|m| m.chat))
                        .chain(self.audio.track_chat())
                        .chain(self.recent_text.targets(&ids))
                        .filter(|id| *id > -1_000_000_000_000)
                        .collect::<HashSet<_>>()
                        .into_iter()
                        .collect()
                };
                for id in targets {
                    self.remember_removed(id, &ids, prefs);
                    self.remove_messages(id, &ids);
                }
            }
            Wire::Read {
                chat,
                through,
                outgoing,
                remaining,
            } => self.read(chat, through, outgoing, remaining),
            Wire::ReadTopic { chat, top, through } => {
                if self.forum.list_chat == Some(chat) && self.threads.loading.is_some() {
                    self.forum.pending_read(top, through);
                }
                if let Some(t) = &mut self.threads.current
                    && t.chat == chat
                    && t.top == top
                {
                    t.read = t.read.max(through);
                }
                if self.forum.list_chat == Some(chat)
                    && let Some(t) = self.threads.topics.iter_mut().find(|t| t.id == top)
                {
                    t.read_through(through, self.histories.get(&chat));
                }
            }
            Wire::NotificationRule { chat, kind, rule } => {
                self.set_notification_rule(chat, kind, rule, ctx)
            }
            Wire::StateChanged(chat, action) => {
                if matches!(action, DialogAction::MarkUnread(_)) {
                    if let Some(c) = self.chats.get_mut(&chat) {
                        if action == DialogAction::MarkUnread(true) {
                            c.unread = c.unread.max(1);
                        } else if c.read_in >= c.last_id {
                            c.unread = 0;
                        }
                        self.update_dialog(chat, false);
                    }
                } else {
                    self.dialog_applied(chat, action);
                }
            }
            Wire::ArchiveChanges(changes) => {
                for (chat, archived) in changes {
                    if let Some(c) = self.chats.get_mut(&chat) {
                        c.archived = archived;
                        self.update_dialog(chat, false);
                    }
                }
            }
            Wire::ScheduledChange { chat, removed } => self.planned_change(chat, removed, ctx),
            Wire::WaitBeforeSend(chat, seconds) => self.slow_error(chat, seconds),
            Wire::PeerChanged(chat) => {
                if self.chats.contains_key(&chat) {
                    self.sync.peer(chat);
                }
            }
            Wire::PinnedMessages(chat, ids, pinned) => {
                if let Some(h) = self.histories.get_mut(&chat) {
                    for &id in &ids {
                        h.update(id, |m| m.pinned = pinned);
                    }
                    if !pinned && h.pin.as_ref().is_some_and(|m| ids.contains(&m.id)) {
                        h.pin = None;
                    }
                    if self.active == Some(chat) {
                        self.sync.pin(chat);
                        self.inspect_topic(chat, 1);
                        if let Some(t) = &self.threads.current {
                            self.inspect_topic(chat, t.top);
                        }
                    }
                }
            }
            Wire::Reordered => self.refresh_requested = true,
            Wire::Typing { chat, active } => {
                if active {
                    self.typing.insert(chat, Instant::now());
                    ctx.request_repaint_after_secs(6.1);
                } else {
                    self.typing.remove(&chat);
                }
            }
            Wire::SavedGifsChanged => self.saved_gifs_changed(prefs),
            Wire::PacksChanged(emojis) => self.packs_changed(emojis, prefs),
            Wire::RecentStatusesChanged => self.refresh_recent_statuses(),
            Wire::EmojiChanged(user, status) => {
                if let Some(c) = self.chats.get_mut(&user) {
                    c.update_emoji_status(status.clone());
                }
                if let Some(c) = self.contacts.iter_mut().find(|v| v.id == user) {
                    c.update_emoji_status(status);
                }
            }
            Wire::Presence { user, online, info } => {
                if let Some(c) = self.chats.get_mut(&user) {
                    c.online = online;
                    c.info = info;
                }
            }
            Wire::ReadContents { chat, ids } => self.contents_read(chat, &ids),
            Wire::Reactions { chat, change } => self.accept_reaction(chat, change),
            _ => (),
        }
    }

    fn read(&mut self, chat: ChatId, through: MsgId, outgoing: bool, remaining: Option<u32>) {
        if let Some(c) = self.chats.get_mut(&chat) {
            if outgoing {
                c.read_out = c.read_out.max(through);
            } else {
                if through < c.read_in {
                    return;
                }
                if let Some(count) = remaining {
                    c.unread = count;
                } else if through >= c.last_id {
                    c.unread = 0;
                } else if through > c.read_in
                    && let Some(h) = self.histories.get(&chat)
                {
                    // Count only known incoming messages. IDs may have gaps.
                    let source = if h.visible().position(through).is_some() {
                        h.visible()
                    } else {
                        h
                    };
                    let count = source
                        .after(c.read_in)
                        .take_while(|m| m.id > 0 && m.id <= through)
                        .filter(|m| !m.outgoing)
                        .take(c.unread as usize)
                        .count();
                    c.unread = c.unread.saturating_sub(count as u32);
                }
                c.read_in = through;
                self.update_dialog(chat, false);
            }
        }
    }
    fn confirmed_message(&mut self, chat: ChatId, mut msg: Message) {
        if msg.chat != chat
            || msg
                .expires
                .is_some_and(|at| at <= chrono::Utc::now().timestamp())
            || self
                .histories
                .get(&chat)
                .and_then(|h| h.get(msg.id))
                .is_some_and(|old| old.edit_time > msg.edit_time)
        {
            return;
        }
        if msg.sender == self.me && msg.author.is_empty() {
            msg.author = self.name.as_str().into();
        }
        self.route_forum(&mut msg, true);
        self.insert_message(msg, true);
    }

    fn insert_message(&mut self, m: Message, new: bool) {
        let chat = m.chat;
        if m.expires
            .is_some_and(|v| v <= chrono::Utc::now().timestamp())
            || self
                .histories
                .get(&chat)
                .is_some_and(|h| h.deleted.contains(&m.id))
        {
            return;
        }
        if m.expires.is_some() {
            self.last_update = 0;
        }
        let active = self.active == Some(chat);
        let old = self
            .histories
            .get(&chat)
            .and_then(|h| h.get(m.id))
            .map(|old| old.attention);
        if new && old.is_none() && m.meta.effect.is_some() && !self.obscured {
            self.images.effects.arrived(&m);
        }
        if let Some(old) = old.or_else(|| {
            (new && self.chats.get(&chat).is_some_and(|c| m.id > c.last_id))
                .then(Attention::default)
        }) {
            self.attention_changed(chat, m.thread, old, m.attention);
        }
        let relevant = self
            .threads
            .current
            .as_ref()
            .filter(|v| v.chat == chat)
            .is_none_or(|v| {
                m.in_thread(v.top, |r| {
                    self.histories
                        .get(&chat)
                        .is_some_and(|h| h.visible().position(r).is_some())
                })
            });
        let at_end = self.viewport.scroll.at_end()
            && self.histories.get(&chat).is_none_or(|h| {
                h.lookback
                    .as_ref()
                    .is_none_or(|l| l.thread && l.latest && relevant)
            });
        if let Some(c) = self.chats.get_mut(&chat) {
            if new && m.id > c.last_id && !m.outgoing && m.id > c.read_in {
                c.unread = c.unread.saturating_add(1);
                if active && relevant && !at_end {
                    self.new_count = self.new_count.saturating_add(1);
                }
            }
            let changed = new && m.id > c.last_id && m.time >= c.time;
            c.apply_preview(&m);
            self.track_preview(chat);
            self.update_dialog(chat, changed);
        } else {
            self.sync.peer(chat);
        }
        if active || self.histories.contains_key(&chat) {
            if active && new && at_end {
                self.viewport.to_end = true;
            }
            let h = self.histories.entry(chat).or_default();
            if new {
                h.upsert(m);
            } else {
                h.edit_loaded(m);
            }
        }
    }
    pub(super) fn remove_messages(&mut self, chat: ChatId, ids: &[MsgId]) {
        self.recent_text.purge(chat, ids);
        if !ids.is_empty() && self.local.revisions.forget(Some(chat), ids) {
            self.changed();
        }
        self.removed_downloads(chat, ids);
        if chat > 0 {
            self.calls.remove(ids)
        }
        if chat == self.me {
            self.refresh_saved();
        }
        self.forum_deletions(chat, ids);
        self.in_flight.deleted(&self.pending, Some(chat), ids);
        self.travel.removed(chat, ids);
        self.viewport.discard_reply_sources(chat, ids);
        self.discard_attention(chat, ids);
        self.alerts.dismiss(chat, ids);
        self.gallery.purge(chat, ids);
        let affects_chat = self.chats.get(&chat).is_some_and(|c| {
            ids.contains(&c.last_id)
                || c.unread > 0
                    && ids.iter().any(|&id| id > c.read_in && id <= c.last_id)
                    && self
                        .histories
                        .get(&chat)
                        .is_some_and(|h| ids.iter().any(|id| h.get(*id).is_some()))
        });
        if affects_chat {
            self.sync.peer(chat);
        }
        if let Some(h) = self.histories.get_mut(&chat) {
            if h.pin.as_ref().is_some_and(|m| ids.contains(&m.id)) {
                self.sync.pin(chat);
            }
            h.remove(ids);
        }
        if let Some(c) = self.chats.get_mut(&chat)
            && ids.contains(&c.last_id)
        {
            c.time = 0;
            c.last_id = 0;
            c.preview.clear();
            c.preview_source = Default::default();
            c.preview_expires = None;
            if let Some(m) = self.histories.get(&chat).and_then(History::latest) {
                c.apply_preview(m);
            }
            self.track_preview(chat);
            self.update_dialog(chat, false);
        }
        if let Some(d) = self.drafts.get_mut(&chat)
            && d.reply.is_some_and(|id| ids.contains(&id))
        {
            d.unreply();
        }
        for (&(room, _), d) in &mut self.threads.drafts {
            if room == chat && d.reply.is_some_and(|id| ids.contains(&id)) {
                d.unreply();
            }
        }
        self.find
            .results
            .retain(|m| m.chat != chat || !ids.contains(&m.id));
        if self.active == Some(chat) {
            for id in ids {
                self.find.snippets.remove(id);
            }
            if self.find.chosen.is_some_and(|id| ids.contains(&id)) {
                self.find.chosen = None;
            }
        }
        self.directory.remove(chat, ids);
        self.remove_tracks(chat, ids);
        self.forget_positions(chat, Some(ids));
        for id in ids {
            self.local_audio.remove(&(chat, *id));
        }
        if self.active == Some(chat) {
            self.selected.retain(|id| !ids.contains(id));
            if self.draft.reply.is_some_and(|id| ids.contains(&id)) {
                self.draft.unreply();
            }
            if self.draft.edit.is_some_and(|id| ids.contains(&id)) {
                self.draft = Draft::default();
            }
            if matches!(self.sheet,Sheet::Details(c,id)|Sheet::Photo(c,id)|Sheet::Translation(c,id)|Sheet::Vote(c,id)|Sheet::Movie(c,id) if c==chat && ids.contains(&id))
                || matches!(&self.sheet,Sheet::Forward(c,items)|Sheet::Export(c,items) if *c==chat && items.iter().any(|id|ids.contains(id)))
            {
                self.sheet = Sheet::None;
                self.stop_translation();
            }
            self.viewport.removed(ids);
        }
        for id in ids {
            self.images.remove(chat, *id);
        }
    }

    pub(super) fn process(
        &mut self,
        req: Request,
        ticket: Ticket,
        result: Result<Reply, String>,
        ctx: &Context,
        prefs: &Prefs,
    ) {
        if let Request::Save(job) = req {
            return self.save_result(ticket, job, result, prefs);
        }
        if matches!(req, Request::CrossReply(_)) {
            self.external_result(ticket, result.is_ok());
        }
        if result.is_ok()
            && let Some(chat) = req.posting_to()
        {
            self.sent_now(chat);
        }
        match req {
            Request::Translate {
                automatic: true, ..
            } => return self.automatic_result(ticket, result, prefs, ctx),
            Request::Translate { .. } => return self.translation_result(ticket, result, prefs),
            Request::TranslationHints { chat, disabled } => {
                return self.translation_hint_result(chat, disabled, result);
            }
            Request::ReactionChoices(_) => return self.reaction_page_ready(ticket, result),
            Request::Stickers(_) if self.reading_pack(ticket) => {
                return self.pack_details_ready(ticket, result, prefs);
            }
            Request::Stickers(_) if self.reaction_ticket(ticket) => {
                return self.reaction_page_ready(ticket, result);
            }
            Request::Calls(q) => return self.calls_ready(q, ticket, result, prefs),
            Request::Accents(target) => return self.accents_ready(target, ticket, result, prefs),
            Request::ApplyAccent(change) => {
                return self.accent_saved(*change, ticket, result, prefs);
            }
            Request::ChatThemes { chat, browse } => {
                return self.themes_ready(chat, browse, ticket, result, prefs);
            }
            Request::ApplyTheme(change) => return self.theme_saved(*change, ticket, result, prefs),
            Request::Papers(chat) => return self.papers_ready(chat, ticket, result, prefs),
            Request::PaperPixels(file, thumb) => {
                return self.paper_loaded(file, thumb, ticket, result, ctx, prefs);
            }
            Request::ApplyPaper(change) => {
                return self.paper_saved(change.chat, ticket, result, prefs);
            }
            Request::Packs(cmd) => return self.pack_result(ticket, *cmd, result, prefs),
            Request::GroupSets(cmd) => return self.group_set_result(ticket, *cmd, result, prefs),
            Request::Room(cmd) => return self.room_result(ticket, *cmd, result, ctx, prefs),
            Request::Effects(_) => return self.effects_ready(ticket, result),
            Request::EffectAnimation(_) => return self.effect_ready(ticket, result, ctx),
            Request::StatusChoices(_) => return self.status_choices_ready(ticket, result),
            Request::SetStatusEmoji { before, .. } => {
                return self.status_saved(ticket, before, result, prefs);
            }
            Request::SavedTags(peer) => return self.tags_ready(ticket, peer, result),
            Request::RenameTag { key, title } => {
                return self.tag_renamed(ticket, key, title, result);
            }
            Request::SavedDialogs(_) => return self.saved_ready(ticket, result, prefs),
            Request::SavedPin(..) => return self.saved_pin_ready(ticket, result),
            Request::ForumLink { chat, id, top } => {
                return self.forum_link_ready(ticket, chat, id, top, result, prefs);
            }
            Request::TopicSummaries(chat, tops) => {
                return self.topic_rows_ready(chat, &tops, ticket, result);
            }
            Request::TopicIcons => return self.icons_ready(ticket, result, prefs),
            Request::TopicInfo(chat, top) => {
                if self
                    .forum
                    .finder
                    .pending
                    .as_ref()
                    .is_some_and(|v| v.ticket == ticket)
                {
                    return self.found_topic_ready((chat, top), ticket, result, prefs, ctx);
                }
                if self.copy_browser.wants_topic(ticket) {
                    return self.copy_topic_ready(chat, top, ticket, result, prefs);
                }
                return self.topic_info_ready(chat, top, ticket, result);
            }
            Request::SetTopicMute { chat, top, until } => {
                return self.topic_muted(chat, top, until, ticket, result);
            }
            Request::ChangeTopic(change) => return self.topic_changed(ticket, change, result),
            Request::WebPreview { url, .. } => {
                return self.link_preview_ready(ctx, prefs, ticket, &url, result);
            }
            Request::UnreadAlerts { target, before } => {
                return self.alert_page(ticket, target, before, result, prefs);
            }
            Request::ClearAlerts(target) => return self.alerts_cleared(target, result),
            Request::ReadContents { chat, ref ids } => {
                return self.content_reply(
                    ticket,
                    chat,
                    ids,
                    matches!(result, Ok(Reply::Done)),
                    ctx,
                );
            }
            _ => {}
        }
        if matches!(
            &req,
            Request::ReactionMenu(_) | Request::ReactionCheck { .. } | Request::Reaction { .. }
        ) {
            self.handle_reactions(ticket, req, result);
            return;
        }
        if matches!(
            req,
            Request::ReactionRules(_) | Request::SetReactionRules(_)
        ) {
            return self.reaction_rules_ready(
                ticket,
                result,
                matches!(req, Request::SetReactionRules(_)),
                prefs,
            );
        }
        if let Request::Policy(op) = req {
            self.policy_result(op, ticket, result);
            return;
        }
        if let Request::Moderation(op) = req {
            self.role_result(op, ticket, result);
            return;
        }
        if let Request::Roster(q) = req {
            self.roster_ready(ticket, q, result);
            return;
        }
        if let Request::Activity(q) = req {
            self.activity_ready(ticket, q, result, prefs);
            return;
        }
        if matches!(req, Request::InlineSearch(_) | Request::InlineThumb(_)) {
            self.inline_response(ticket, result, ctx);
            return;
        }
        if let Request::InlineSend(s) = &req {
            self.inline_sent(ticket, s, &result, ctx, prefs);
        }
        if let Request::Mentions { .. } = req {
            self.suggest.receive(ticket, result);
            return;
        }
        if matches!(
            req,
            Request::Members(_) | Request::Contacts | Request::Profile(_)
        ) {
            self.suggest.dirty = true;
        }
        if let Request::RefreshPeers(ref ids) = req {
            self.sync.finish(ids, result.is_err());
        }
        if let Request::Around { .. } | Request::ThreadWindow { newer: false, .. } = req {
            if self.travel.pending.is_some_and(|v| v != ticket) {
                return;
            }
            self.travel.pending = None;
        }
        if let Request::Locate(chat, origin) = req {
            if self.copy_browser.wants_nearby(ticket) {
                self.nearby_ready(chat, origin, ticket, result, prefs, ctx);
                return;
            }
            self.location_ready(chat, origin, ticket, result, ctx, prefs);
            return;
        }
        if let Request::Access(chat, op) = req {
            self.access_result(chat, op, ticket, result, ctx, prefs);
            return;
        }
        if let Request::Story(op) = req {
            self.story_result(op, ticket, result, ctx, prefs);
            return;
        }
        if matches!(req, Request::Portraits { .. } | Request::Portrait(_)) {
            self.portrait_result(&req, ticket, result, ctx, prefs);
            return;
        }
        if let Request::Card { .. } = req {
            self.shot_result(ticket, result, prefs);
            return;
        }
        if !self.scheduled_result(&req, ticket, &result) {
            return;
        }
        if !self.draft_result(&req, ticket, &result) {
            return;
        }
        if !self.edit_result(&req, ticket, &result, ctx) {
            return;
        }
        if !self.folder_result(ticket, &req, &result)
            || !self.privacy_response(&req, ticket, &result)
        {
            return;
        }
        if let Request::OpenPost { id, .. } = req {
            return self.post_ready(ticket, id, result);
        }
        let failed = result.is_err();
        if self.obscured && matches!(req, Request::Callback { .. } | Request::Discussion { .. }) {
            return;
        }
        if let Request::CustomEmoji(ids) = req {
            self.images.emoji_ready(ticket, ids, result);
            return;
        }
        if let Request::AnimatedSticker { doc, .. } = req {
            self.images.animations.receive(ticket, doc, result, ctx);
            return;
        }
        if let Request::PreviewClip { .. } | Request::PreviewGif(_) = req {
            self.images.clips.receive(ctx, ticket, result);
            return;
        }
        if let Request::Movie { .. } = req {
            self.movie_ready(ctx, ticket, result);
            return;
        }
        if self.audio.track_query() == Some(ticket)
            && let Request::Find(spec) = req
        {
            return self.tracks_ready(ticket, spec, result, prefs);
        }
        if let Request::Audio { chat, id, .. } = req {
            self.playback_ready(ctx, chat, id, ticket, result, prefs);
            return;
        }
        if let Request::Image(key) = req {
            if let Ok(Reply::Picture(key, img)) = result {
                self.images.ready(ctx, key, img);
            } else {
                self.images.failed(key);
                if matches!(key, ImageKey::Photo(..)) {
                    self.notify("Не удалось открыть изображение");
                }
            }
            return;
        }
        if let Request::Send { chat, draft, .. } = &req {
            let h = self.histories.entry(*chat).or_default();
            if failed {
                if draft.edit.is_some() || draft.scheduled.is_some() {
                    let mut recovery = draft.clone();
                    recovery.scheduled = None;
                    recovery.repeat = None;
                    let active = self.active == Some(*chat)
                        && self.threads.current.as_ref().map(|t| t.top) == draft.thread;
                    if active && self.draft.empty() {
                        self.draft = recovery;
                    } else if let Some(top) = draft.thread {
                        self.threads.drafts.entry((*chat, top)).or_insert(recovery);
                    } else {
                        self.drafts.entry(*chat).or_insert(recovery);
                    }
                    self.changed();
                } else {
                    h.failed(ticket);
                    self.failures.insert(ticket, draft.clone());
                }
            } else {
                h.discard_pending(ticket);
                self.delivered(draft);
                if draft.scheduled.is_some() {
                    if matches!(&result, Ok(Reply::Done)) {
                        self.notify("Сообщение запланировано");
                    }
                    self.load_planned(*chat);
                }
            }
        }
        if matches!(req, Request::SendSticker { .. }) {
            self.finish_sticker_hint(
                ticket,
                matches!(&result, Ok(Reply::Delivered { .. })),
                ctx,
                prefs,
            );
        }
        if let Request::Stickers(ref shelf) = req {
            if matches!(shelf, crate::telegram::Shelf::Packs)
                && self.sticker_bar_reply(ticket, &result, prefs)
            {
                ctx.request_repaint();
                return;
            }
            if self.sticker_hints.received(
                ticket,
                shelf,
                &result,
                self.stickers.pending == Some(ticket)
                    && prefs.sticker_hints
                    && !prefs.streamer
                    && !self.obscured,
            ) {
                ctx.request_repaint();
                return;
            }
            if self.stickers.pending != Some(ticket) {
                return;
            }
            self.stickers.pending = None;
            if let Err(e) = &result {
                self.stickers.error = e.clone();
            }
        }
        if matches!(req, Request::Discussion { .. }) {
            if self.threads.awaiting != Some(ticket) {
                return;
            }
            self.threads.awaiting = None;
        }
        if matches!(req, Request::Forum { .. }) {
            if self.threads.loading != Some(ticket) {
                return;
            }
            self.threads.loading = None;
            if let Request::Forum { chat, .. } = &req {
                self.forum.fetch_done(*chat, result.is_err());
            }
        }
        if matches!(req, Request::CheckInvite(_)) {
            if !matches!(self.sheet,Sheet::CheckInvite(t) if t==ticket) {
                return;
            }
            if result.is_err() {
                self.sheet = Sheet::None;
            }
        }
        let reply = match result {
            Ok(v) => v,
            Err(e) => {
                if let Request::CatchUp { chat, .. } = req {
                    if let Some(r) = self
                        .histories
                        .get_mut(&chat)
                        .and_then(|h| h.recovery.as_mut())
                        .filter(|r| r.waiting == Some(ticket))
                    {
                        r.waiting = None;
                        r.failed = true;
                        if self.active == Some(chat) {
                            self.notify(e);
                        }
                    }
                    return;
                }
                if let Request::DeliveryDetails(chat, _) = req {
                    self.sync.peer(chat);
                    return;
                }
                if let Request::History { chat, .. } = req
                    && let Some(h) = self.histories.get_mut(&chat)
                {
                    h.loading = false;
                    h.load_failed = true;
                }
                if let Request::Directory { .. } = req
                    && !self.directory.failed(ticket, e.clone())
                {
                    return;
                }
                if let Request::Find(spec) = &req {
                    if self.find.waiting != Some(ticket) {
                        return;
                    }
                    self.find.waiting = None;
                    self.find.select_after = None;
                    self.find.failed = true;
                    self.find.error_append = spec.before != 0;
                }
                if let Request::Around { chat, id }
                | Request::ThreadWindow {
                    chat,
                    id,
                    newer: false,
                    ..
                } = req
                {
                    if self.active != Some(chat) || self.viewport.jump != Some(id) {
                        return;
                    }
                    self.missing_topic_position(chat, id);
                }
                if let Request::ThreadWindow {
                    chat,
                    top,
                    newer: true,
                    ..
                } = req
                    && let Some(l) = self
                        .histories
                        .get_mut(&chat)
                        .and_then(|h| h.lookback.as_mut())
                        .filter(|l| l.thread && l.anchor == top)
                {
                    l.newer_failed = true;
                    l.newer_pending = false;
                }
                if let Request::ThreadPage { chat, top, .. } = req {
                    let Some(h) = self
                        .histories
                        .get_mut(&chat)
                        .and_then(|h| h.lookback.as_mut())
                        .filter(|v| v.thread && v.anchor == top)
                    else {
                        return;
                    };
                    h.history.loading = false;
                    h.history.load_failed = true;
                }
                if let Request::InWindow {
                    chat,
                    anchor,
                    newer,
                    ..
                } = req
                {
                    let Some(l) = self
                        .histories
                        .get_mut(&chat)
                        .and_then(|h| h.lookback.as_mut())
                        .filter(|l| l.anchor == anchor)
                    else {
                        return;
                    };
                    if newer {
                        l.newer_failed = true;
                        l.newer_pending = false;
                    } else {
                        l.history.load_failed = true;
                        l.history.loading = false;
                    }
                }
                if !req.background() && !matches!(req, Request::Pinned(_)) {
                    self.notify(e);
                }
                return;
            }
        };
        // Local results such as cached images do not prove Telegram is reachable.
        // The connection monitor emits one Connected edge for actual recovery.
        match reply {
            Reply::Accents(..)
            | Reply::AccentSaved
            | Reply::ThemePage(_)
            | Reply::Papers(..)
            | Reply::PaperPixels(..)
            | Reply::PackPage(_)
            | Reply::Room(_)
            | Reply::RoomApplied
            | Reply::RoomActors(..)
            | Reply::RoomInvite(_)
            | Reply::GroupSets(_)
            | Reply::PacksUpdated(_)
            | Reply::Effects(_)
            | Reply::StatusChoices(_)
            | Reply::StatusUpdated(_)
            | Reply::StatusConflict(_)
            | Reply::CustomEmoji(_)
            | Reply::ReactionChoices(_)
            | Reply::ReactionMenu(_)
            | Reply::ReactionList(_)
            | Reply::Calls(_)
            | Reply::Activity(_)
            | Reply::Roster(_)
            | Reply::MemberAccess(_)
            | Reply::ReactionConfig(_)
            | Reply::GroupPolicy(_)
            | Reply::Alerts { .. }
            | Reply::Inline(_)
            | Reply::InlineThumb(_)
            | Reply::WebPreview(..)
            | Reply::Access(_)
            | Reply::Story(_)
            | Reply::CloudText(_)
            | Reply::Card(_)
            | Reply::Portraits { .. }
            | Reply::Portrait(_) => (),
            Reply::Stickers(collection) => self.shelf_ready(collection),
            Reply::PackChanged(count) => {
                if let Request::InstallPack(pack) = req {
                    if !pack.emojis {
                        self.clear_sticker_bar();
                    }
                    let install = !pack.installed;
                    if let Some(info) = &mut self.stickers.data.info
                        && info.id == pack.id
                        && info.slug == pack.slug
                    {
                        info.archived = false;
                        info.installed = install;
                    }
                    if count > 0 {
                        self.notify(format!(
                            "Набор добавлен. Telegram перенёс в архив ещё {count}"
                        ));
                    } else {
                        self.notify(if install {
                            "Набор добавлен"
                        } else {
                            "Набор удалён"
                        });
                    }
                }
            }
            Reply::Discussion { target, top, read } => {
                if let Request::Discussion { origin, post } = req
                    && self.active == Some(origin)
                    && !self.sheet.open()
                {
                    let chat = target.id;
                    self.threads.linked.insert(origin, chat);
                    if !self.chats.contains_key(&chat) {
                        self.merge_dialogs(vec![target]);
                    }
                    self.show_thread(
                        origin,
                        Some(post),
                        chat,
                        crate::telegram::Topic {
                            title: "Комментарии".into(),
                            id: top,
                            read,
                            ..Default::default()
                        },
                    );
                }
            }
            Reply::SavedTags(_) | Reply::SavedDialogs { .. } | Reply::TopicInfo(_) => {}
            Reply::Forum { mut topics, next } => {
                if matches!(req,Request::Forum{chat,..} if self.forum.list_chat==Some(chat) && (self.forum.pane_chat()==Some(chat)||matches!(self.sheet,Sheet::Topics(id) if id==chat)||matches!(self.sheet,Sheet::Forward(..))&&self.forwarding.choosing&&self.forwarding.to==Some(chat)))
                {
                    if let Request::Forum { chat, query, .. } = &req {
                        self.forum
                            .apply_page(*chat, query, &mut topics, self.histories.get(chat));
                        for t in &topics {
                            self.alerts.observe_topic(*chat, t.id, t.notify, ticket);
                        }
                    }
                    if let Some(current) = self.threads.current.as_mut()
                        && let Request::Forum { chat, .. } = &req
                        && current.chat == *chat
                        && current.post.is_none()
                        && let Some(t) = topics.iter().find(|t| t.id == current.top)
                    {
                        current.read = current.read.max(t.read);
                        current.title.clone_from(&t.title);
                        current.closed = t.closed || t.hidden;
                    }
                    let mut known: HashSet<_> = self.threads.topics.iter().map(|t| t.id).collect();
                    self.threads
                        .topics
                        .extend(topics.into_iter().filter(|v| known.insert(v.id)));
                    self.threads.more = next;
                }
            }
            Reply::Views(counts) => {
                if let Request::Views { chat, .. } = req
                    && let Some(h) = self.histories.get_mut(&chat)
                {
                    for (id, n) in counts {
                        if h.get(id).and_then(|m| m.views) != Some(n) {
                            h.update(id, |m| m.views = Some(n));
                        }
                    }
                }
            }
            Reply::Invite(v) => {
                if let Request::CheckInvite(hash) = req {
                    self.tools.invite = Some((hash, v));
                }
            }
            Reply::InviteLink(url) => {
                if let Request::MakeLink { chat, .. } = req {
                    if !prefs.streamer
                        && self.tools.link_ticket == Some(ticket)
                        && matches!(self.sheet,Sheet::InviteLink(id) if id==chat)
                    {
                        self.tools.link = url;
                    } else {
                        self.notify("Ссылка создана. Она доступна в разделе «Заявки и ссылки»");
                    }
                }
            }
            Reply::Joined(chat) => {
                self.refresh_requested = true;
                let created = matches!(req, Request::CreateRoom { .. });
                if let Some(mut c) = chat {
                    let id = c.id;
                    if let Some(old) = self.chats.get(&id) {
                        c.read_in = old.read_in;
                        c.read_out = old.read_out;
                        c.alerts = old.alerts;
                        c.muted = old.muted;
                        c.notify = old.notify;
                        c.pinned = old.pinned;
                        c.pin_slot = old.pin_slot;
                        c.archived = old.archived;
                    }
                    self.merge_dialogs(vec![c]);
                    if !self.sheet.open()
                        && (created
                            || matches!(req, Request::AcceptInvite(_))
                            || self.active == Some(id))
                    {
                        self.select(id);
                        if created {
                            self.open_side(Side::Info);
                        }
                    }
                }
                self.notify(if created {
                    "Чат создан"
                } else {
                    "Вы присоединились к чату"
                });
            }
            Reply::Dialogs(rows) => {
                if let Request::RefreshPeers(ref ids) = req
                    && ids
                        .iter()
                        .any(|k| !self.chats.contains_key(k) && !rows.iter().any(|v| v.id == *k))
                {
                    self.refresh_requested = true;
                }
                self.merge_dialogs(rows);
            }
            Reply::Callback { text, alert, url } => {
                if let Request::Callback { chat, .. } = req
                    && self.active == Some(chat)
                {
                    self.show_bot_answer(text, alert, url);
                }
            }
            Reply::Audio(_) | Reply::Movie(_) | Reply::Stream(_) => (),
            Reply::Delivered {
                chat,
                messages,
                missing,
            } => {
                if let Request::SendSticker {
                    ref reply,
                    doc,
                    web_nonce,
                    ..
                } = req
                {
                    if matches!(self.sheet, Sheet::StickerReview | Sheet::Stickers)
                        && self.stickers.review_send == Some(ticket)
                        && self.stickers.is_current(doc)
                        && self.stickers.web_selected() == web_nonce.is_some()
                        && !self.restore_quick_review(prefs, true)
                    {
                        self.sheet = Sheet::None;
                    }
                    if self.active == Some(chat) && self.reply_target(chat) == *reply {
                        self.draft.unreply();
                        self.focus_composer = true;
                    }
                }
                if let Request::PostPoll { ref reply, .. } = req
                    && self.active == Some(chat)
                    && self.reply_target(chat) == *reply
                {
                    self.draft.unreply();
                }
                if let Request::SendRound {
                    ref reply, nonce, ..
                } = req
                {
                    if matches!(self.sheet,Sheet::RecordRound(c) if c==chat)
                        && self.round.as_ref().is_some_and(|s| s.matches(nonce))
                    {
                        self.round = None;
                        self.sheet = Sheet::None;
                    }
                    if self.active == Some(chat) && self.reply_target(chat) == *reply {
                        self.draft.unreply();
                        if self.draft.empty() {
                            self.draft.silent = false;
                        }
                        self.focus_composer = true;
                        self.changed();
                    }
                }
                if let Request::SendVoice { ref reply, .. } = req {
                    if matches!(self.sheet,Sheet::Record(c)if c==chat) {
                        self.sheet = Sheet::None;
                    }
                    if self.active == Some(chat) && self.reply_target(chat) == *reply {
                        self.draft.unreply();
                        self.draft.silent = false;
                    }
                    self.changed();
                }
                if !missing.is_empty() {
                    self.request(Request::DeliveryDetails(chat, missing));
                } else if messages.is_empty() {
                    self.sync.peer(chat);
                }
                // A late receipt updates the topic that owns the post. It must
                // not scroll another topic in the same group to the bottom.
                let here = self
                    .threads
                    .current
                    .as_ref()
                    .filter(|t| t.chat == chat && self.chats.get(&chat).is_some_and(|c| c.forum))
                    .is_none_or(|t| {
                        messages
                            .iter()
                            .any(|m| m.chat == chat && m.forum_topic() == t.top)
                    });
                for msg in messages {
                    self.confirmed_message(chat, msg);
                }
                if let Request::Forward { to, .. } = req {
                    self.notify(if to == self.me {
                        "Сохранено в «Избранном»"
                    } else {
                        "Сообщение переслано"
                    });
                } else if here && self.active == Some(chat) && !matches!(req, Request::Send { .. })
                {
                    if matches!(self.sheet,Sheet::NewPoll(c) if c==chat) {
                        self.sheet = Sheet::None;
                    }
                    self.latest(chat);
                }
            }
            Reply::Directory { rows, more } => self.directory.receive(ticket, rows, more),
            Reply::Privacy(..)
            | Reply::Blocked { .. }
            | Reply::Identity(..)
            | Reply::PhotoChanged(..) => (),
            Reply::NotificationDefaults(rules) => self.notification_defaults(rules, ctx),
            Reply::Folders(folders) => {
                self.folders = folders;
                if matches!(self.filter,Section::Cloud(id) if !self.folders.iter().any(|f|f.id==id))
                {
                    self.filter = Section::All;
                }
                self.list_dirty = true;
            }
            Reply::Sponsored(cards) => {
                if let Request::Sponsored(chat) = req {
                    self.sponsored.received(chat, cards, ctx);
                }
            }
            Reply::SponsoredReported(options) => {
                if let Request::SponsoredReport { key, .. } = req {
                    if let Some(options) = options {
                        self.sponsored.report = Some((key, options));
                        self.sheet = Sheet::SponsorInfo;
                    } else {
                        self.sponsored.dismiss(&key);
                        self.sheet = Sheet::None;
                        self.notify("Telegram принял ответ");
                    }
                }
            }
            Reply::History { messages, end } => match req {
                Request::History { chat, before } => {
                    let h = self.histories.entry(chat).or_default();
                    h.page(messages, end, chrono::Utc::now().timestamp());
                    if h.next_expiry().is_some() {
                        self.last_update = 0;
                    }
                    if self.active == Some(chat)
                        && before == 0
                        && self.viewport.jump.is_none()
                        && h.lookback.is_none()
                    {
                        self.viewport.to_end = true;
                    }
                }
                Request::CatchUp { chat, after } => {
                    let Some(h) = self.histories.get_mut(&chat) else {
                        return;
                    };
                    h.recover(ticket, after, messages, end, chrono::Utc::now().timestamp());
                    if h.next_expiry().is_some() {
                        self.last_update = 0;
                    }
                    if self.active == Some(chat) {
                        ctx.request_repaint();
                    }
                }
                Request::ThreadWindow {
                    chat,
                    top,
                    newer: true,
                    ..
                } => {
                    if let Some(h) = self.accept_window(chat, top, true, &messages, prefs) {
                        h.extend_window(top, true, messages, end, chrono::Utc::now().timestamp());
                        self.last_update = 0;
                    }
                }
                Request::ThreadPage { chat, top, before } => {
                    if let Some(h) = self.accept_window(chat, top, true, &messages, prefs) {
                        h.extend_window(top, false, messages, end, chrono::Utc::now().timestamp());
                        if h.next_expiry().is_some() {
                            self.last_update = 0;
                        }
                        if self.active == Some(chat) && before == 0 {
                            self.viewport.to_end = true;
                        }
                    }
                }
                Request::InWindow {
                    chat,
                    anchor,
                    newer,
                    ..
                } => {
                    if let Some(h) = self.accept_window(chat, anchor, false, &messages, prefs) {
                        h.extend_window(
                            anchor,
                            newer,
                            messages,
                            end,
                            chrono::Utc::now().timestamp(),
                        );
                        if h.next_expiry().is_some() {
                            self.last_update = 0;
                        }
                    }
                }
                _ => (),
            },
            Reply::Around {
                messages,
                older_end,
                newer_end,
            } => {
                if let Request::Around { chat, id }
                | Request::ThreadWindow {
                    chat,
                    id,
                    newer: false,
                    ..
                } = req
                    && self.active == Some(chat)
                    && self.viewport.jump == Some(id)
                {
                    let thread_top = match req {
                        Request::ThreadWindow { top, .. }
                            if self
                                .threads
                                .current
                                .as_ref()
                                .is_some_and(|v| v.chat == chat && v.top == top) =>
                        {
                            Some(top)
                        }
                        Request::Around { .. } if self.threads.current.is_none() => None,
                        _ => return,
                    };
                    self.cancel_thread_pages();
                    if messages.iter().any(|m| m.id == id && m.chat == chat) {
                        self.recent_window(chat, &messages, prefs);
                    }
                    let h = self.histories.entry(chat).or_default();
                    if h.show_around(
                        id,
                        messages,
                        older_end,
                        newer_end,
                        chrono::Utc::now().timestamp(),
                    ) {
                        if let Some(top) = thread_top
                            && let Some(l) = h.lookback.as_mut()
                        {
                            l.thread = true;
                            l.anchor = top;
                        }
                        let offset = self.viewport.jump_offset;
                        let marker = self.viewport.marker;
                        self.viewport = Viewport::default();
                        self.viewport.jump = Some(id);
                        self.viewport.jump_offset = offset;
                        self.viewport.marker = marker;
                        self.selected.clear();
                        self.last_update = 0;
                    } else {
                        self.missing_topic_position(chat, id);
                        self.notify("Сообщение больше недоступно");
                    }
                }
            }
            Reply::Found { rows, next } => {
                if let Request::Find(spec) = req {
                    self.search_ready(ticket, spec, rows, next, prefs);
                }
            }
            Reply::Peer(_) if self.obscured => (),
            Reply::Peer(c) => {
                let id = c.id;
                if !self.chats.contains_key(&id) {
                    self.merge_dialogs(vec![c]);
                }
                self.sheet = Sheet::None;
                self.select(id);
            }
            Reply::Messages(mut msgs) => {
                let now = chrono::Utc::now().timestamp();
                msgs.retain(|m| {
                    m.expires.is_none_or(|at| at > now)
                        && !self
                            .histories
                            .get(&m.chat)
                            .is_some_and(|h| h.deleted.contains(&m.id))
                });
                if msgs.iter().any(|m| m.expires.is_some()) {
                    self.last_update = 0;
                }
                match req {
                    Request::Vote { chat, id, .. }
                    | Request::PollEdit { chat, id, .. }
                    | Request::RefreshPoll { chat, id } => {
                        self.poll_changed(chat, id, &req, msgs);
                    }
                    Request::Pinned(chat) => {
                        self.histories.entry(chat).or_default().pin = msgs.into_iter().next();
                    }
                    Request::DeliveryDetails(chat, _) => {
                        for m in msgs {
                            self.confirmed_message(chat, m);
                        }
                    }
                    Request::Forward { to, .. } => {
                        if msgs.is_empty() {
                            self.sync.peer(to);
                        }
                        for m in msgs {
                            self.insert_message(m, true);
                        }
                        self.notify(if to == self.me {
                            "Сохранено в «Избранном»"
                        } else {
                            "Сообщение переслано"
                        });
                    }
                    _ => {
                        for m in msgs {
                            self.insert_message(m, true);
                        }
                    }
                }
            }
            Reply::People(people) => match req {
                Request::Members(chat) if self.active == Some(chat) => self.members = people,
                Request::Contacts => self.contacts = people,
                _ => (),
            },
            Reply::Profile(mut info) => {
                info.ttl = self.history_timer(info.chat, info.ttl, Some(ticket));
                self.slow_ready(&info);
                if self.active == Some(info.chat) {
                    if let Some(id) = info.linked {
                        self.threads.linked.insert(info.chat, id);
                    }
                    self.info = Some(info);
                }
            }
            Reply::Translated(_) => (),
            Reply::Saved(path) => self.notify(format!(
                "Сохранено · {}",
                path.file_name().unwrap_or_default().to_string_lossy()
            )),
            Reply::Scheduled(msgs) => {
                if matches!(req,Request::Scheduled(c) if self.active==Some(c)) {
                    self.scheduled = msgs;
                    self.scheduled.sort_by_key(|m| (m.time, m.id));
                }
            }
            Reply::Done => match req {
                Request::ReadThread { chat, top, through } => {
                    self.event(Wire::ReadTopic { chat, top, through }, ctx, prefs);
                }
                Request::FavoriteSticker { source, save } => {
                    self.favorite_applied(ticket, source, save, prefs);
                }
                Request::SetContact { chat, name } => {
                    let added = name.is_some();
                    self.contacts.retain(|c| c.id != chat);
                    if let Some(c) = self.chats.get_mut(&chat) {
                        c.contact = added;
                        if let Some((first, last)) = name {
                            c.title = format!("{first} {last}").trim().to_owned();
                            *c = c.clone().indexed();
                            self.contacts.push(c.clone());
                        }
                    }
                    self.list_dirty = true;
                    self.refresh_requested = true;
                    self.request(Request::Contacts);
                    self.notify(if added {
                        "Контакт сохранён"
                    } else {
                        "Контакт удалён"
                    });
                }
                Request::InviteMember { chat, .. } => {
                    self.notify("Участник добавлен");
                    if self.active == Some(chat) {
                        self.request(Request::Profile(chat));
                        if self.side == Side::Members {
                            self.start_roster(MemberGroup::All);
                        } else {
                            self.request(Request::Members(chat));
                        }
                    }
                }
                Request::Dialog(chat, a) => self.dialog_applied(chat, a),
                Request::Delete { chat, ids } => self.remove_messages(chat, &ids),
                Request::Read { chat, through } => self.read(chat, through, false, None),

                Request::Pin { chat, id, pin } => {
                    if let Some(h) = self.histories.get_mut(&chat) {
                        h.update(id, |m| m.pinned = pin);
                        h.pin = if pin { h.get(id).cloned() } else { None };
                    }
                }
                Request::DeleteScheduled(chat, _) | Request::SendScheduled(chat, _) => {
                    self.load_planned(chat)
                }
                _ => (),
            },
            Reply::Picture(..) => (),
        }
        let _ = prefs;
    }
    fn dialog_applied(&mut self, chat: ChatId, a: DialogAction) {
        if let Some(c) = self.chats.get_mut(&chat) {
            match a {
                DialogAction::Pin(v) => {
                    c.pinned = v;
                    c.pin_slot = 0;
                    self.refresh_requested = true;
                }
                DialogAction::Archive(v) => c.archived = v,
                DialogAction::Mute(_) | DialogAction::MuteUntil(_) => {
                    c.notify.until = Some(match a {
                        DialogAction::Mute(true) => i32::MAX,
                        DialogAction::MuteUntil(t) => t,
                        _ => 0,
                    });
                    self.alerts.evaluate(c, chrono::Utc::now().timestamp());
                    self.last_update = 0;
                }
                DialogAction::MarkUnread(v) => {
                    c.unread = u32::from(v);
                    if !v {
                        c.read_in = c.last_id;
                    }
                }
                DialogAction::Block(v) => {
                    if let Some(info) = &mut self.info
                        && info.chat == chat
                    {
                        info.blocked = v;
                    }
                }
                DialogAction::Join => {
                    c.left = false;
                    c.locked = c.kind == Kind::Channel;
                    self.refresh_requested = true;
                    self.notify("Вы присоединились к чату");
                }
                DialogAction::Leave => {
                    if self.active == Some(chat) {
                        self.close_chat();
                    }
                    self.chats.remove(&chat);
                    if self.local.revisions.forget(Some(chat), &[]) {
                        self.changed();
                    }
                    self.history_timers.remove(&chat);
                    self.recent_text.forget(copies::Removal::Chat(chat));
                    if self.local.copies.erase(Some(chat), None) {
                        self.changed();
                    }
                    self.forget_positions(chat, None);
                    self.order.retain(|id| *id != chat);
                    self.histories.remove(&chat);
                }
            }
            self.list_dirty = true;
        }
    }
}

impl Desk {
    /// A late page from the previous conversation must not enter either
    /// the current history or the temporary text buffer.
    fn accept_window(
        &mut self,
        chat: ChatId,
        anchor: MsgId,
        thread: bool,
        messages: &[Message],
        prefs: &Prefs,
    ) -> Option<&mut History> {
        let window = self.histories.get(&chat)?.lookback.as_deref()?;
        if window.thread != thread || window.anchor != anchor {
            return None;
        }
        self.recent_window(chat, messages, prefs);
        self.histories.get_mut(&chat)
    }
}
