use super::*;
pub(super) mod preview;

#[derive(Default)]
struct Item {
    base: Option<CloudText>,
    conflict: bool,
    paused: bool,
    error: Option<String>,
    waiting: Option<Ticket>,
    dirty: Option<(CloudText, Instant)>,
    sending: HashSet<Ticket>,
    touched: bool,
}
impl Item {
    fn writable(&self) -> bool {
        !self.paused
            && !self.conflict
            && self.error.is_none()
            && self.sending.is_empty()
            && self.waiting.is_none()
            && self.base.as_ref().is_some_and(|v| !v.advanced)
    }
    fn change(&mut self, text: String, no_preview: bool, effect: Option<EffectId>) {
        self.touched = true;
        let value = CloudText {
            no_preview: !text.is_empty() && no_preview,
            effect: effect.filter(|_| !text.is_empty()),
            text,
            advanced: false,
        };
        if self.base.as_ref() == Some(&value) && self.waiting.is_none() {
            self.dirty = None;
        } else {
            self.dirty = Some((value, Instant::now() + Duration::from_millis(1300)));
        }
    }
    /// Local input is never discarded by the response to a pending save.
    /// A differing server copy stays visible for manual reconciliation.
    fn incoming(
        &mut self,
        remote: CloudText,
        local: Option<&str>,
        effect: Option<EffectId>,
    ) -> bool {
        let previous = self.base.replace(remote.clone());
        self.error = None;
        if remote.advanced {
            self.conflict = true;
            return false;
        }
        if self.paused {
            return false;
        }
        if !self.sending.is_empty() {
            if !remote.text.is_empty() && previous.as_ref() != Some(&remote) {
                self.conflict = true;
            }
            return false;
        }
        let Some(local) = local else {
            self.conflict = true;
            return false;
        };
        if local == remote.text {
            if effect != remote.effect
                && (self.conflict || (previous.is_none() && effect.is_some()))
            {
                self.conflict = true;
                return false;
            }
            if let Some((dirty, _)) = &self.dirty
                && dirty.effect != remote.effect
                && previous.as_ref().is_some_and(|p| p.effect != remote.effect)
            {
                self.conflict = true;
                return false;
            }
            self.conflict = false;
            if self.dirty.as_ref().is_some_and(|(v, _)| v == &remote) {
                self.dirty = None;
            }
            return self.dirty.is_none() && previous.as_ref() != Some(&remote);
        }
        if previous.as_ref().is_some_and(|v| v == &remote) {
            return false;
        }
        if previous.is_none() && remote.text.is_empty() {
            return false;
        }
        let untouched = !self.conflict
            && self.dirty.is_none()
            && previous
                .as_ref()
                .map_or(local.is_empty(), |v| !v.advanced && v.text == local);
        if untouched {
            self.touched = false;
            self.conflict = false;
            return true;
        }
        self.conflict = true;
        false
    }
}

#[derive(Default)]
pub(super) struct Drafts {
    states: HashMap<ChatId, Item>,
    active: Option<ChatId>,
    pub demo: HashMap<ChatId, CloudText>,
}
fn plain(d: &Draft) -> bool {
    d.edit.is_none()
        && d.web_choice.is_none()
        && d.entities.is_empty()
        && d.files.is_empty()
        && d.reply.is_none()
        && d.thread.is_none()
        && d.scheduled.is_none()
}
impl Desk {
    fn local_effect(&self, chat: ChatId) -> Option<EffectId> {
        if self.active == Some(chat) {
            self.threads
                .current
                .as_ref()
                .map_or(self.draft.effect, |t| t.previous.effect)
        } else {
            self.drafts.get(&chat).map_or_else(
                || self.local.draft_effects.get(&chat).copied(),
                |d| d.effect,
            )
        }
    }
    fn local_text(&self, chat: ChatId) -> Option<&str> {
        let source = if self.active == Some(chat) {
            self.threads
                .current
                .as_ref()
                .map(|t| &t.previous)
                .or(Some(&self.draft))
        } else {
            self.drafts.get(&chat)
        };
        if let Some(d) = source {
            return plain(d).then_some(&d.text);
        }
        if self.local.formats.contains_key(&chat)
            || self
                .local
                .preview_choices
                .contains_key(&outbox::key(chat, None))
        {
            return None;
        }
        Some(self.local.drafts.get(&chat).map_or("", String::as_str))
    }
    fn replace_local_text(&mut self, chat: ChatId, value: CloudText) {
        let CloudText {
            text,
            no_preview,
            effect,
            ..
        } = value;
        self.local.formats.remove(&chat);
        self.local.preview_choices.remove(&outbox::key(chat, None));
        if let Some(id) = effect {
            self.local.draft_effects.insert(chat, id);
        } else {
            self.local.draft_effects.remove(&chat);
        }
        if no_preview {
            self.local.no_preview_drafts.insert(chat);
        } else {
            self.local.no_preview_drafts.remove(&chat);
        }
        if text.is_empty() {
            self.local.drafts.remove(&chat);
        } else {
            self.local.drafts.insert(chat, text.clone());
        }
        if self.active == Some(chat) {
            if let Some(t) = &mut self.threads.current {
                t.previous.text = text;
                t.previous.no_preview = no_preview;
                t.previous.effect = effect;
                t.previous.web_choice = None;
            } else {
                self.draft.text = text;
                self.draft.no_preview = no_preview;
                self.draft.effect = effect;
                self.draft.web_choice = None;
            }
        } else if let Some(d) = self.drafts.get_mut(&chat) {
            d.text = text;
            d.no_preview = no_preview;
            d.effect = effect;
            d.web_choice = None;
        }
        self.changed();
    }
    pub(super) fn update_draft_setting(&mut self) {
        self.synchronizer.states.clear();
        self.synchronizer.active = None;
        self.queue
            .retain(|(_, r)| !matches!(r, Request::SyncDraft { .. } | Request::FetchDraft(_)));
        self.changed();
    }
    pub(super) fn draft_arrived(&mut self, chat: ChatId, value: CloudText) {
        if !self.local.cloud_drafts
            || self.local.paused_drafts.contains(&chat)
            || !self.synchronizer.states.contains_key(&chat)
        {
            return;
        }
        let mut state = self.synchronizer.states.remove(&chat).unwrap_or_default();
        if let Some(ticket) = state.waiting {
            if let Some(Request::SyncDraft { value: ours, .. }) = self.pending.get(&ticket) {
                if ours == &value {
                    self.synchronizer.states.insert(chat, state);
                    return;
                }
                if state.base.as_ref() != Some(&value) {
                    state.base = Some(value);
                    state.conflict = true;
                }
                self.synchronizer.states.insert(chat, state);
                return;
            }
            // An update is newer than the in-flight initial read.
            if self
                .pending
                .get(&ticket)
                .is_some_and(|r| matches!(r, Request::FetchDraft(_)))
            {
                state.waiting = None;
            }
        }
        if state.incoming(
            value.clone(),
            self.local_text(chat),
            self.local_effect(chat),
        ) {
            self.replace_local_text(chat, value);
        }
        self.synchronizer.states.insert(chat, state);
    }
    fn fetch_draft(&mut self, chat: ChatId) {
        let s = self.synchronizer.states.entry(chat).or_default();
        if self.local.paused_drafts.contains(&chat) {
            s.paused = true;
            return;
        }
        if s.waiting.is_some() || s.paused {
            return;
        }
        let id = self.request(Request::FetchDraft(chat));
        self.synchronizer.states.entry(chat).or_default().waiting = Some(id);
    }
    pub(super) fn draft_input(&mut self, ctx: &Context, prefs: &Prefs) {
        if !self.local.cloud_drafts || self.threads.current.is_some() || self.obscured {
            return;
        }
        let Some(chat) = self.active else {
            return;
        };
        if self.local.paused_drafts.contains(&chat) {
            return;
        }
        if !plain(&self.draft) || self.draft.text.chars().count() > 4096 {
            if let Some(s) = self.synchronizer.states.get_mut(&chat) {
                s.dirty = None;
            }
            return;
        }
        if !self.synchronizer.states.contains_key(&chat) {
            self.fetch_draft(chat);
        }
        let state = self.synchronizer.states.entry(chat).or_default();
        if !state.paused {
            state.change(
                self.draft.text.clone(),
                !prefs.link_preview || self.draft.no_preview,
                self.draft.effect,
            );
            ctx.request_repaint_after_secs(1.32);
        }
    }
    pub(super) fn draft_tick(&mut self, ctx: &Context) {
        if !self.local.cloud_drafts || self.obscured || self.checking_out {
            return;
        }
        let id = self
            .active
            .filter(|id| self.chats.get(id).is_some_and(|c| !c.locked && !c.left));
        if id != self.synchronizer.active {
            self.synchronizer.active = id;
            if let Some(chat) = id {
                self.fetch_draft(chat);
            }
            if self.synchronizer.states.len() > 80 {
                self.synchronizer.states.retain(|&k, v| {
                    Some(k) == id
                        || v.waiting.is_some()
                        || v.dirty.is_some()
                        || v.paused
                        || !v.sending.is_empty()
                });
            }
        }
        let now = Instant::now();
        let mut ready = Vec::new();
        for (&chat, item) in &self.synchronizer.states {
            if !item.writable() {
                continue;
            }
            if let Some((_, at)) = &item.dirty {
                if *at <= now {
                    ready.push(chat);
                } else {
                    ctx.request_repaint_after(*at - now);
                }
            }
        }
        for chat in ready {
            let current = self.local_text(chat).map(str::to_owned);
            let Some(s) = self.synchronizer.states.get_mut(&chat) else {
                continue;
            };
            let (Some(expected), Some((value, _))) = (s.base.clone(), s.dirty.take()) else {
                continue;
            };
            if expected == value || current.as_ref() != Some(&value.text) {
                continue;
            }
            let ticket = self.request(Request::SyncDraft {
                chat,
                expected,
                value,
            });
            self.synchronizer.states.entry(chat).or_default().waiting = Some(ticket);
        }
    }
    pub(super) fn draft_sent(&mut self, chat: ChatId, d: &Draft, ticket: Ticket) {
        if !self.local.cloud_drafts || !plain(d) || self.threads.current.is_some() {
            return;
        }
        let Some(s) = self.synchronizer.states.get_mut(&chat) else {
            return;
        };
        if s.paused || s.conflict {
            s.dirty = None;
            return;
        }
        let Some(base) = &s.base else {
            s.dirty = None;
            s.conflict = true;
            return;
        };
        if base.advanced || (!s.touched && (base.text != d.text || base.effect != d.effect)) {
            return;
        }
        s.dirty = None;
        s.sending.insert(ticket);
    }
    pub(super) fn draft_result(
        &mut self,
        req: &Request,
        ticket: Ticket,
        result: &Result<Reply, String>,
    ) -> bool {
        if let Request::Send { chat, .. } = req {
            if let Some(s) = self.synchronizer.states.get_mut(chat)
                && s.sending.remove(&ticket)
                && result.is_ok()
                && s.dirty.is_none()
                && s.sending.is_empty()
            {
                s.dirty = Some((CloudText::default(), Instant::now()));
            }
            return true;
        }
        let chat = match req {
            Request::FetchDraft(k) | Request::SyncDraft { chat: k, .. } => *k,
            _ => return true,
        };
        let Some(s) = self.synchronizer.states.get_mut(&chat) else {
            return false;
        };
        if s.waiting != Some(ticket) || !self.local.cloud_drafts {
            return false;
        }
        s.waiting = None;
        match result {
            Ok(Reply::CloudText(v)) => {
                if let Request::SyncDraft { value, .. } = req {
                    if s.conflict {
                        self.fetch_draft(chat);
                    } else {
                        s.base = Some(v.clone());
                        s.conflict = v != value;
                        if !s.conflict && s.dirty.is_none() {
                            s.touched = false;
                        }
                        s.error = None;
                    }
                } else {
                    self.draft_arrived(chat, v.clone());
                }
            }
            Err(e) => {
                s.error = Some(e.clone());
                if let Request::SyncDraft { value, .. } = req
                    && s.dirty.is_none()
                {
                    s.dirty = Some((value.clone(), Instant::now()));
                }
            }
            _ => (),
        }
        false
    }
}

impl Desk {
    #[cfg(test)]
    pub(super) fn due_draft(&mut self, chat: ChatId) {
        if let Some(s) = self.synchronizer.states.get_mut(&chat)
            && let Some((_, deadline)) = &mut s.dirty
        {
            *deadline = Instant::now();
        }
    }
    pub(super) fn draft_warning(&self, chat: ChatId) -> Option<&'static str> {
        let s = self.synchronizer.states.get(&chat)?;
        if !self.local.cloud_drafts || s.paused {
            return None;
        }
        if s.error.is_some() {
            return Some("Не удалось обновить черновик");
        }
        if s.base.as_ref().is_some_and(|v| v.advanced) {
            return Some("Сложный черновик остался в Telegram");
        }
        if s.conflict {
            return Some("Версии черновика различаются");
        }
        None
    }
    pub(super) fn use_remote(&mut self, chat: ChatId) {
        if self.local_text(chat).is_none() {
            return;
        }
        let Some(s) = self.synchronizer.states.get_mut(&chat) else {
            return;
        };
        let Some(v) = s.base.clone() else {
            return;
        };
        if v.advanced || s.waiting.is_some() || s.error.is_some() || !s.sending.is_empty() {
            return;
        }
        *s = Item {
            base: Some(v.clone()),
            ..Default::default()
        };
        self.replace_local_text(chat, v);
        self.sheet = Sheet::None;
        self.focus_composer = true;
    }
    pub(super) fn use_local(&mut self, chat: ChatId, prefs: &Prefs) {
        if self.active != Some(chat)
            || self.threads.current.is_some()
            || self.local.paused_drafts.contains(&chat)
            || !plain(&self.draft)
            || self.draft.text.chars().count() > 4096
        {
            return;
        }
        let Some(s) = self.synchronizer.states.get_mut(&chat) else {
            return;
        };
        if s.base.as_ref().is_none_or(|v| v.advanced)
            || s.waiting.is_some()
            || !s.sending.is_empty()
            || s.error.is_some()
        {
            return;
        }
        s.conflict = false;
        s.paused = false;
        s.change(
            self.draft.text.clone(),
            !prefs.link_preview || self.draft.no_preview,
            self.draft.effect,
        );
        if let Some((_, when)) = &mut s.dirty {
            *when = Instant::now();
        }
        self.sheet = Sheet::None;
    }
    pub(super) fn draft_form(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
        chat: ChatId,
    ) {
        if self.active != Some(chat)
            || !self.local.cloud_drafts
            || self.threads.current.is_some()
            || prefs.streamer
        {
            self.sheet = Sheet::None;
            return;
        }
        let p = ui.painter().clone();
        let Some(s) = self.synchronizer.states.get(&chat) else {
            self.fetch_draft(chat);
            ui.ctx().request_repaint();
            return;
        };
        let local_effect = self.local_effect(chat);
        let remote_effect = s.base.as_ref().and_then(|v| v.effect);
        if let Some(id) = remote_effect.or(local_effect) {
            self.effects_list(Some(id), false);
        }
        let s = &self.synchronizer.states[&chat];
        let local = self.local_text(chat);
        let remote = s.base.as_ref();
        let paused = s.paused;
        let failed = s.error.is_some();
        let busy = s.waiting.is_some() || !s.sending.is_empty();
        let advanced = remote.is_some_and(|v| v.advanced);
        let same = remote.is_some_and(|v| {
            !v.advanced
                && local == Some(v.text.as_str())
                && (v.text.is_empty()
                    || (v.effect == local_effect
                        && v.no_preview == (!prefs.link_preview || self.draft.no_preview)))
        });
        let caption = if busy {
            "Обновляем данные…"
        } else if failed {
            "Не удалось связаться с Telegram"
        } else if paused {
            "Синхронизация этого чата на паузе"
        } else if advanced {
            "В Telegram есть черновик с дополнительными данными"
        } else if local.is_none() {
            "В поле ввода есть дополнительные данные"
        } else if same {
            "Черновики совпадают"
        } else {
            "Выберите, какой черновик оставить"
        };
        line(
            &p,
            r.left_top() + vec2(0., 10.),
            r.width(),
            caption,
            normal(14.),
            t.soft,
        );
        let resolve = !busy
            && !failed
            && !paused
            && remote.is_some()
            && !advanced
            && !same
            && local.is_some();
        let bh = if resolve { 98. } else { 51. };
        let h = ((r.height() - 46. - bh) * 0.5).max(46.);
        for (i, (title, symbol, body)) in [
            (
                "На этом компьютере",
                Icon::Window,
                local.unwrap_or("Вложение, ответ или редактирование останутся на компьютере."),
            ),
            (
                "В Telegram",
                Icon::Cloud,
                if advanced {
                    "Откройте исходный черновик на другом устройстве. Этот клиент не изменяет его."
                } else {
                    remote.map_or("Нет данных", |v| v.text.as_str())
                },
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let row = xy(r.left(), r.top() + 32. + (h + 10.) * i as f32, r.width(), h);
            p.rect_filled(row, 11, t.surface);
            icon(&p, symbol, row.left_top() + vec2(23., 20.), 18., t.accent);
            line(
                &p,
                row.left_top() + vec2(40., 20.),
                r.width() - 52.,
                {
                    let (effect, no_preview) = if i == 0 {
                        (local_effect, !prefs.link_preview || self.draft.no_preview)
                    } else {
                        (remote_effect, remote.is_some_and(|v| v.no_preview))
                    };
                    let suffix = if no_preview && !body.is_empty() {
                        " · Без превью"
                    } else {
                        ""
                    };
                    let icon = effect.map_or("", |id| {
                        self.images
                            .effects
                            .item(id)
                            .map_or("✦", |e| e.emoji.as_str())
                    });
                    format!("{title} {icon}{suffix}")
                },
                bold(13.5),
                t.accent,
            );
            let mut view = child(
                ui,
                ("draft-row", i),
                Rect::from_min_max(row.left_top() + vec2(15., 37.), row.max - vec2(10., 8.)),
            );
            ScrollArea::vertical().id_salt(i).show(&mut view, |u| {
                let (body, color) = if body.is_empty() {
                    ("Пустой черновик", t.dim)
                } else {
                    (body, t.text)
                };
                u.add(
                    Label::new(RichText::new(body).font(normal(14.)).color(color))
                        .wrap()
                        .selectable(true),
                );
            });
        }
        if busy {
            return;
        }
        let bottom = xy(r.left(), r.bottom() - 41., r.width(), 41.);
        if paused || failed {
            let label = if paused {
                "Возобновить синхронизацию"
            } else {
                "Повторить запрос"
            };
            if button(ui, "retry", bottom, label, true, t).clicked() {
                if paused {
                    self.local.paused_drafts.remove(&chat);
                    self.changed();
                }
                if let Some(s) = self.synchronizer.states.get_mut(&chat)
                    && paused
                {
                    *s = Item::default();
                }
                self.fetch_draft(chat);
            }
            return;
        }
        if resolve {
            let w = (r.width() - 10.) / 2.;
            let y = r.bottom() - 90.;
            let upload = if local == Some("") {
                "Очистить в Telegram"
            } else {
                "Сохранить в Telegram"
            };
            let pull = if remote.is_some_and(|v| v.text.is_empty()) {
                "Очистить на ПК"
            } else {
                "Взять из Telegram"
            };
            if local.is_some_and(|v| v.chars().count() <= 4096)
                && button(ui, "to-server", xy(r.left(), y, w, 41.), upload, true, t).clicked()
            {
                self.use_local(chat, prefs);
                return;
            }
            if button(
                ui,
                "from-server",
                xy(r.right() - w, y, w, 41.),
                pull,
                true,
                t,
            )
            .clicked()
            {
                self.use_remote(chat);
                return;
            }
        }
        let label = if resolve {
            "Оставить обе версии и приостановить"
        } else {
            "Приостановить для этого чата"
        };
        if button(ui, "pause", bottom, label, false, t).clicked() {
            self.local.paused_drafts.insert(chat);
            self.changed();
            if let Some(s) = self.synchronizer.states.get_mut(&chat) {
                s.paused = true;
                s.dirty = None;
            }
            self.sheet = Sheet::None;
        }
    }
}
