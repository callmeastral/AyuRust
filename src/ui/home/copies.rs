//! Text retained after an ordinary deletion update is deliberately kept
//! outside of histories, network actions, desktop notifications and global search.
use super::*;

impl Desk {
    pub(super) fn can_browse_copies(&self, chat: ChatId, prefs: &Prefs) -> bool {
        !prefs.streamer
            && !self.obscured
            && self
                .chats
                .get(&chat)
                .is_some_and(|c| !c.protected && !c.left)
            && (self.local.copies.enabled || self.local.copies.iter().any(|v| v.chat == chat))
    }

    pub(super) fn shortcut_copies(&mut self, ctx: &Context, prefs: &Prefs) {
        if self.sheet.open()
            || prefs.streamer
            || self.obscured
            || self.checking_out
            || self.accounts.parked
        {
            return;
        }
        // A blocked or protected chat must never fall back to profile-wide results.
        let scope = self.active.or_else(|| self.forum.pane_chat());
        if let Some(chat) = scope
            && !self
                .chats
                .get(&chat)
                .is_some_and(|c| !c.protected && !c.left)
        {
            self.notify("Копии в этом чате недоступны");
            return;
        }
        if !self.local.copies.enabled
            && !self
                .local
                .copies
                .iter()
                .any(|v| scope.is_none_or(|chat| v.chat == chat))
        {
            self.jump_setting(SettingsPage::Privacy, "Сохранять удалённый текст");
            return;
        }
        self.copy_browser.clear(ctx);
        self.copy_browser.pending_focus = true;
        self.sheet = Sheet::Copies(scope, None);
    }

    /// Target a topic from its context menu without opening its history,
    /// replacing the current composer, or sending a read acknowledgement.
    pub(super) fn topic_copies(
        &mut self,
        ctx: &Context,
        chat: ChatId,
        topic: MsgId,
        prefs: &Prefs,
    ) {
        if self.sheet.open()
            || !self.can_browse_copies(chat, prefs)
            || self.forum.pane_chat() != Some(chat)
            || self.forum.list_chat != Some(chat)
            || !self.chats.get(&chat).is_some_and(|c| c.forum)
            || !self
                .threads
                .topics
                .iter()
                .any(|v| v.id == topic && !v.hidden)
        {
            return;
        }
        self.copy_browser.clear(ctx);
        self.copy_browser.list = Some(Some(chat));
        self.copy_browser.topic = Some(topic);
        self.copy_browser.reset_scroll = true;
        self.sheet = Sheet::Copies(Some(chat), None);
    }

    pub(super) fn consume_copy_choice(&mut self) {
        if self.storage_error {
            return;
        }
        if let Some(media) = self.profile.as_ref().and_then(|p| p.take_copy_choice()) {
            self.local.copies.enabled = true;
            self.local.copies.media |= media;
            self.changed();
            self.notify(
                "Локальные копии включены. Изменить можно в разделе «Настройки → Приватность».",
            );
        }
    }
    pub(super) fn remember_removed(&mut self, chat: ChatId, ids: &[MsgId], prefs: &Prefs) {
        if !self.retention_allowed(chat, prefs) {
            return;
        }
        let Some(c) = self.chats.get(&chat) else {
            return;
        };
        let history = self.histories.get(&chat);
        let mut updated = false;
        let now = chrono::Utc::now().timestamp();
        let instant = Instant::now();
        for &id in ids {
            // A currently loaded message always wins, including when it has
            // become protected or carries a spoiler since the page was read.
            let Some(mut copy) = (if let Some(m) = history.and_then(|h| h.get(id)) {
                CopyText::capture(m, c, now, self.local.copies.media)
            } else {
                self.recent_text.take(chat, id, instant)
            }) else {
                continue;
            };
            let own_delete = self.pending.values().chain(self.queue.iter().map(|(_,r)|r)).any(|r| {
                matches!(r, Request::Delete {chat:dest,ids:own} if *dest==chat && own.contains(&id))
            });
            if own_delete
                || !self.valid_copy_author(copy.sender)
                || !copy.visible(c, &self.local, prefs)
            {
                continue;
            }
            copy.removed = now;
            if self.active == Some(chat)
                && history.is_some_and(|h| h.visible().position(id).is_some())
                && prefs.fade_deleted
                && prefs.animate
            {
                copy.fade_started = Some(instant);
            }
            if !self.local.copies.media {
                copy.attachment = None;
                if copy.body.trim().is_empty() {
                    continue;
                }
            }
            if matches!(copy.attachment, Some(CopyKind::Photo | CopyKind::Video))
                && let Some(h) = history
            {
                copy.tile_order = timeline::removed_tile_order(h, id, c, &self.local, prefs);
            }
            let preview = copy.attachment.is_some_and(|kind| {
                matches!(
                    kind,
                    CopyKind::Photo
                        | CopyKind::Video
                        | CopyKind::Round
                        | CopyKind::Sticker
                        | CopyKind::Animation
                )
            }) && history.is_some_and(|h| h.get(id).is_some());
            if self.local.copies.record(copy) {
                updated = true;
                if preview
                    && let Some(texture) = self.images.cached_preview(chat, id)
                    && let Some(entry) = self.local.copies.iter().next_back()
                    && self.copy_images.insert(entry, texture)
                {
                    self.viewport.invalidate();
                }
            }
        }
        if updated {
            if self.copy_images.sync(&self.local.copies) {
                self.viewport.invalidate();
            }
            self.changed()
        }
    }
}

pub(super) mod media;
pub(super) use media::Thumbnails;
mod mark;
pub(super) use mark::DeletedMark;
mod recent;
mod timers;
pub(super) use recent::Recent;

mod destination;
mod filter;
use filter::Filter;
mod navigation;
mod nearby;
mod pages;
mod search;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Removal {
    One(ChatId, MsgId),
    Topic(ChatId, MsgId),
    Chat(ChatId),
    Profile,
}
impl Removal {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::One(..) => "эту копию",
            Self::Topic(..) => "все копии этой темы",
            Self::Chat(_) => "все копии этого чата, включая другие темы",
            Self::Profile => "все копии этого профиля",
        }
    }
    pub(super) fn previous(self) -> Sheet {
        match self {
            Self::One(chat, id) => Sheet::Copies(Some(chat), Some(id)),
            Self::Topic(chat, _) | Self::Chat(chat) => Sheet::Copies(Some(chat), None),
            Self::Profile => Sheet::Copies(None, None),
        }
    }
}

#[derive(Default)]
pub(super) struct Browser {
    query: zeroize::Zeroizing<String>,
    input: Option<Id>,
    list: Option<Option<ChatId>>,
    topic: Option<MsgId>,
    filter: Filter,
    pending_focus: bool,
    show_hit: Option<(ChatId, MsgId)>,
    reset_scroll: bool,
    nav: navigation::Navigation,
    scan: search::Matches,
    lookup: Option<destination::Lookup>,
    opening: Option<destination::Opening>,
    nearby: Option<nearby::Pending>,
}
impl Browser {
    #[cfg(test)]
    pub(super) fn selection(&self) -> (Option<MsgId>, &str) {
        (self.topic, self.query.as_str())
    }

    #[cfg(test)]
    pub(super) fn keyboard_row(&self) -> (Option<(ChatId, MsgId)>, f32) {
        (self.nav.selected, self.nav.offset)
    }

    pub(super) fn clear(&mut self, ctx: &Context) {
        if let Some(id) = self.input.take() {
            ctx.memory_mut(|m| m.surrender_focus(id));
            TextEdit::store_state(ctx, id, Default::default());
        }
        if self.list.is_some()
            || !self.query.is_empty()
            || self.lookup.is_some()
            || self.opening.is_some()
            || self.nearby.is_some()
        {
            *self = Self::default();
        }
    }
    fn reset_query(&mut self) {
        use zeroize::Zeroize;
        self.query.zeroize();
        self.scan = Default::default();
        self.pending_focus = true;
        self.reset_scroll = true;
    }
    fn go_back(&self, chat: Option<ChatId>) -> Sheet {
        Sheet::Copies(self.list.unwrap_or(chat), None)
    }
}

impl Desk {
    pub(super) fn discard_copies(&mut self, removal: Removal) {
        self.recent_text.forget(removal);
        let changed = match removal {
            Removal::One(chat, id) => self.local.copies.erase(Some(chat), Some(id)),
            Removal::Topic(chat, top) => self.local.copies.erase_topic(chat, top),
            Removal::Chat(chat) => self.local.copies.erase(Some(chat), None),
            Removal::Profile => self.local.copies.erase(None, None),
        };
        if changed {
            self.copy_images.sync(&self.local.copies);
            self.viewport.invalidate();
            self.changed();
            self.flush();
            self.notify("Локальные копии удалены");
        }
        self.sheet = if let Some(chat) = self.copy_browser.list {
            Sheet::Copies(chat, None)
        } else {
            Sheet::None
        };
    }
    pub(super) fn copies_back(&mut self) -> bool {
        match &self.sheet {
            Sheet::Copies(_, Some(_)) if self.copy_browser.list.is_some() => {
                self.sheet = self.copy_browser.go_back(None);
                true
            }
            Sheet::Copies(_, None) if !self.copy_browser.query.is_empty() => {
                self.copy_browser.reset_query();
                true
            }
            Sheet::Copies(_, None) if self.copy_browser.filter != Filter::All => {
                self.copy_browser.filter_by(Filter::All);
                true
            }
            Sheet::Confirm(Confirm::ClearCopies(which)) => {
                self.sheet = which.previous();
                true
            }
            _ => false,
        }
    }
    pub(super) fn copies_sheet(
        &mut self,
        ui: &mut Ui,
        (r, heading): (Rect, Rect),
        t: Theme,
        prefs: &Prefs,
        chat: Option<ChatId>,
        id: Option<MsgId>,
    ) {
        if prefs.streamer || self.obscured {
            center_text(
                ui.painter(),
                r.center(),
                r.width(),
                "Локальные копии скрыты",
                normal(14.),
                t.soft,
            );
            return;
        }
        let mut browser = std::mem::take(&mut self.copy_browser);
        let next = match (chat, id) {
            (Some(c), Some(id)) => browser.detail(self, ui, (r, heading), t, prefs, (c, id)),
            (_, Some(_)) => Some(Sheet::None),
            (chat, _) => browser.browse(self, ui, r, t, prefs, chat),
        };
        self.copy_browser = browser;
        if let Some(next) = next {
            self.sheet = next;
        }
    }

    fn copy_topic(&self, chat: ChatId, top: MsgId) -> std::borrow::Cow<'_, str> {
        if let Some(v) = &self.threads.current
            && v.chat == chat
            && v.top == top
            && !v.title.is_empty()
        {
            return (&v.title).into();
        }
        if self.forum.list_chat == Some(chat)
            && let Some(v) = self
                .threads
                .topics
                .iter()
                .find(|v| v.id == top && !v.title.is_empty())
        {
            return (&v.title).into();
        }
        if top == 1 {
            "Общая".into()
        } else {
            format!("Тема #{top}").into()
        }
    }
    fn copy_chat(&self, v: &CopyText, prefs: &Prefs) -> Option<&Chat> {
        self.chats
            .get(&v.chat)
            .filter(|chat| v.visible(chat, &self.local, prefs))
    }
    fn copy_title(&self, v: &CopyText) -> String {
        let c = &self.chats[&v.chat];
        let mut title = if v.author.is_empty() || v.author == c.title {
            c.title.clone()
        } else {
            format!("{}  ·  {}", v.author, c.title)
        };
        if c.forum
            && let Some(top) = v.topic
        {
            title.push_str("  /  ");
            title.push_str(&self.copy_topic(c.id, top));
        }
        title
    }
}
impl Browser {
    fn topic_menu(
        &mut self,
        d: &Desk,
        ui: &Ui,
        area: Rect,
        t: Theme,
        chat: ChatId,
        options: &[MsgId],
    ) {
        let label = self
            .topic
            .map(|id| d.copy_topic(chat, id))
            .unwrap_or_else(|| "Все темы".into());
        let hit = hit(ui, "copies-topic", area).on_hover_cursor(CursorIcon::PointingHand);
        let p = ui.painter();
        p.rect_filled(area, 10, if hit.hovered() { t.hover } else { t.surface });
        icon(
            p,
            Icon::Hash,
            area.left_center() + vec2(17., 0.),
            16.,
            t.accent,
        );
        line(
            p,
            area.left_center() + vec2(32., 0.),
            area.width() - 64.,
            label,
            bold(13.5),
            t.text,
        );
        icon(
            p,
            Icon::Down,
            area.right_center() - vec2(18., 0.),
            14.,
            t.soft,
        );
        Popup::menu(&hit).show(|ui| {
            ui.set_width(area.width().min(330.) - 16.);
            ScrollArea::vertical().max_height(218.).show(ui, |ui| {
                for top in std::iter::once(None).chain(options.iter().copied().map(Some)) {
                    let title = top
                        .map(|id| d.copy_topic(chat, id))
                        .unwrap_or_else(|| "Все темы".into());
                    let (row, act) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 34.), Sense::click());
                    if act.hovered() {
                        ui.painter().rect_filled(row, 8, t.hover);
                    }
                    if top == self.topic {
                        icon(
                            ui.painter(),
                            Icon::Check,
                            row.left_center() + vec2(14., 0.),
                            15.,
                            t.accent,
                        );
                    }
                    line(
                        ui.painter(),
                        row.left_center() + vec2(30., 0.),
                        row.width() - 34.,
                        title,
                        normal(14.),
                        t.text,
                    );
                    if act.clicked() {
                        self.topic = top;
                        self.reset_scroll = true;
                        ui.close();
                    }
                }
            });
        });
    }
    fn browse(
        &mut self,
        d: &Desk,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
        chat: Option<ChatId>,
    ) -> Option<Sheet> {
        let forum = chat.filter(|id| {
            d.chats
                .get(id)
                .is_some_and(|c| c.forum && !c.left && !c.protected)
        });
        if self.list != Some(chat) {
            self.clear(ui.ctx());
            self.list = Some(chat);
            self.topic = d
                .threads
                .current
                .as_ref()
                .filter(|v| Some(v.chat) == forum && v.post.is_none())
                .map(|v| v.top);
            self.reset_scroll = true;
        }
        let mut y = r.top();
        let key = navigation::read_key(ui.ctx(), ui.scope_id().with("copy-query"));
        let input = field(
            ui,
            "copy-query",
            xy(r.left(), y, r.width() - 80., 38.),
            &mut self.query,
            if r.width() > 325. {
                "Текст, автор, чат или тема"
            } else {
                "Поиск в копиях"
            },
            false,
            t,
        );
        self.input = Some(input.id);
        if let Some(mut state) = TextEdit::load_state(ui.ctx(), input.id) {
            state.clear_undoer();
            TextEdit::store_state(ui.ctx(), input.id, state);
        }
        if input.changed() {
            if let Some((at, _)) = self.query.char_indices().nth(128) {
                self.query.truncate(at);
            }
            self.reset_scroll = true;
        }
        let focus = std::mem::take(&mut self.pending_focus)
            || ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F));
        let filter_at = pos2(r.right() - 18., y + 19.);
        let at = filter_at - vec2(39., 0.);
        let mut want_focus = focus;
        if self.query.is_empty() {
            want_focus |= icon_button(
                ui,
                "copy-search",
                at,
                Icon::Search,
                "Искать в копиях · Ctrl+F",
                t,
            )
            .clicked();
        } else if icon_button(ui, "copy-reset", at, Icon::Close, "Сбросить поиск · Esc", t)
            .clicked()
        {
            self.reset_query();
            want_focus = true;
        }
        if want_focus {
            input.request_focus();
        }
        y += 47.;
        self.scan.begin(&self.query, d.local.copies.generation);
        self.scan.filters(&d.local.keywords);
        let mut options = Vec::new();
        let mut available = Vec::new();
        let mut any = false;
        for v in d
            .local
            .copies
            .iter()
            .rev()
            .filter(|v| chat.is_none_or(|id| id == v.chat))
        {
            any = true;
            if let Some(c) = d.chats.get(&v.chat)
                && self.scan.eligible(v, c, &d.local, prefs)
            {
                if forum.is_some()
                    && let Some(top) = v.topic
                {
                    options.push(top);
                }
                available.push((v.as_ref(), c));
            }
        }
        if let Some(id) = forum {
            if let Some(top) = self.topic {
                options.push(top);
            }
            if let Some(thread) = &d.threads.current
                && thread.chat == id
                && thread.post.is_none()
            {
                options.push(thread.top);
            }
            options.sort_unstable();
            options.dedup();
            if !options.is_empty() {
                self.topic_menu(d, ui, xy(r.left(), y, r.width(), 36.), t, id, &options);
                y += 44.;
            }
        }
        let mut shown = Vec::new();
        let mut in_scope = 0;
        for (v, c) in available {
            if self.topic.is_some() && self.topic != v.topic {
                continue;
            }
            in_scope += 1;
            if let Some(at) = self.scan.hit(d, c, v) {
                shown.push((v, at));
            }
        }
        self.choose_filter(ui, filter_at, t, &shown);
        shown.retain(|(v, _)| self.filter.includes(v.attachment));
        let filtered = !self.query.trim().is_empty() || self.filter != Filter::All;
        let bar = xy(r.left(), y, r.width(), 34.);
        let area = Rect::from_min_max(bar.left_bottom() + vec2(0., 7.), r.max);
        if std::mem::take(&mut self.reset_scroll) {
            self.nav = Default::default();
        }
        let spacing = ui.spacing().item_spacing.y;
        let mut next = self
            .nav
            .navigate(&shown, key, area.height(), spacing, self.scan.pending);
        let can_clear = !self.scan.pending
            && !filtered
            && if self.topic.is_some() {
                in_scope > 0
            } else {
                any
            };
        let label = if self.scan.pending {
            ui.ctx().request_repaint();
            format!("Поиск… · {}", shown.len())
        } else if let Some(n) = self.nav.ordinal(&shown) {
            format!("{n} из {} · Enter", shown.len())
        } else if filtered {
            format!("Найдено · {}", shown.len())
        } else if d.local.copies.enabled {
            format!("На компьютере · {}", shown.len())
        } else {
            format!("Запись выключена · {}", shown.len())
        };
        let width = if can_clear { 128. } else { 0. };
        let inset = self.filter_chip(ui, bar, t);
        #[cfg(test)]
        ui.ctx()
            .data_mut(|s| s.insert_temp(Id::unique("copy-filter-count"), (shown.len(), can_clear)));
        line(
            ui.painter(),
            bar.left_center() + vec2(inset, 0.),
            bar.width() - width - inset,
            label,
            normal(13.),
            t.soft,
        );
        if can_clear {
            let (label, which) = match (chat, self.topic) {
                (Some(c), Some(top)) => ("Очистить тему", Removal::Topic(c, top)),
                (Some(c), None) => ("Очистить чат", Removal::Chat(c)),
                _ => ("Очистить всё", Removal::Profile),
            };
            let clear = hit(
                ui,
                "discard-copies",
                xy(bar.right() - width, bar.top(), width, bar.height()),
            );
            if clear.hovered() {
                ui.painter().rect_filled(clear.rect, 9, t.hover);
            }
            text(
                ui.painter(),
                bar.right_center() - vec2(6., 0.),
                Align2::RIGHT_CENTER,
                label,
                bold(13.),
                t.red,
            );
            if clear.clicked() {
                return Some(Sheet::Confirm(Confirm::ClearCopies(which)));
            }
        }
        let mut list = child(ui, ("deleted-local", chat, self.topic), area);
        if shown.is_empty() {
            let description = if self.scan.pending {
                "Проверяем локальные записи…"
            } else if filtered {
                "Совпадений нет. Измените запрос или сбросьте фильтр."
            } else if !d.local.copies.enabled {
                "Включите сохранение в настройках приватности. Уже удалённый текст получить заново нельзя."
            } else if self.topic.is_some() {
                "В этой теме пока нет копий. Выберите «Все темы», чтобы посмотреть остальные записи."
            } else if any {
                "Нет доступных записей. Чат может быть скрыт фильтром или ещё не загружен."
            } else {
                "Пока пусто. Здесь появится входящий текст, который AyuRust успел получить до удаления."
            };
            list.add(
                Label::new(RichText::new(description).size(14.).color(t.soft))
                    .wrap()
                    .selectable(false),
            );
            return None;
        }
        let scroll = ScrollArea::vertical()
            .id_salt(("copies", chat, self.topic))
            .vertical_scroll_offset(self.nav.offset);
        let result = scroll.show_rows(&mut list, navigation::HEIGHT, shown.len(), |ui, rows| {
            for idx in rows {
                let (v, at) = shown[idx];
                let (row, res) = ui.allocate_exact_size(
                    vec2(ui.available_width() - 1., navigation::HEIGHT),
                    Sense::click(),
                );
                let p = ui.painter();
                let selected = self.nav.selected == Some((v.chat, v.id));
                let bg = if selected {
                    t.selected
                } else if res.hovered() {
                    t.hover
                } else {
                    t.surface
                };
                soft_rect(
                    p,
                    row.shrink(1.),
                    12,
                    bg,
                    if selected { t.accent } else { t.border },
                );
                let x = row.left() + 13.;
                self.scan.draw_line(
                    p,
                    pos2(x, row.top() + 19.),
                    row.width() - 40.,
                    d.copy_title(v),
                    true,
                    t,
                );
                self.scan.draw_line(
                    p,
                    pos2(x, row.top() + 45.),
                    row.width() - 39.,
                    search::preview(v, at),
                    false,
                    t,
                );
                line(
                    p,
                    pos2(x, row.bottom() - 19.),
                    row.width() - 33.,
                    format!(
                        "Удалено  {}",
                        local_time(v.removed).format("%d.%m.%Y   %H:%M")
                    ),
                    normal(12.5),
                    t.red,
                );
                icon(
                    p,
                    Icon::Next,
                    row.right_center() - vec2(17., 0.),
                    14.,
                    t.dim,
                );
                if res.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    self.nav.select(v, idx);
                    next = self.nav.selected;
                }
            }
        });
        self.nav.scrolled(
            &shown,
            result.state.clamped_offset().y,
            area.height(),
            spacing,
            self.scan.pending,
        );
        if let Some((chat, id)) = next {
            self.pending_focus = input.has_focus();
            self.show_hit = (!self.query.trim().is_empty()).then_some((chat, id));
            return Some(Sheet::Copies(Some(chat), Some(id)));
        }
        None
    }
    fn detail(
        &mut self,
        d: &mut Desk,
        ui: &mut Ui,
        (r, heading): (Rect, Rect),
        t: Theme,
        prefs: &Prefs,
        key: (ChatId, MsgId),
    ) -> Option<Sheet> {
        let (chat, id) = key;
        if button(
            ui,
            "to-copy-list",
            xy(r.left(), r.top(), 91., 35.),
            "К списку",
            false,
            t,
        )
        .clicked()
        {
            return Some(self.go_back(Some(chat)));
        }
        let Some(v) = d
            .local
            .copies
            .iter()
            .find(|v| v.chat == chat && v.id == id)
            .filter(|v| d.copy_chat(v, prefs).is_some())
            .cloned()
        else {
            line(
                ui.painter(),
                r.min + vec2(0., 64.),
                r.width(),
                "Копия недоступна",
                normal(14.),
                t.soft,
            );
            return None;
        };
        let controls = Rect::from_min_max(
            heading.min + vec2(if heading.width() < 348. { 101. } else { 203. }, 0.),
            heading.max - vec2(53., 0.),
        );
        if let Some(next) = self.pages(d, ui, controls, t, prefs, &v) {
            return Some(next);
        }
        let jump = xy(
            r.left() + 98.,
            r.top(),
            (r.width() - 240.).clamp(1., 116.),
            35.,
        );
        if self.navigate(d, ui, jump, t, &v, prefs) {
            return Some(Sheet::None);
        }
        if button(
            ui,
            "discard-copy",
            xy(r.right() - 135., r.top(), 135., 35.),
            "Удалить копию",
            false,
            t,
        )
        .clicked()
        {
            return Some(Sheet::Confirm(Confirm::ClearCopies(Removal::One(chat, id))));
        }
        let mut area = Rect::from_min_max(r.min + vec2(0., 48.), r.max);
        let mut reveal = self.show_hit.take() == Some((chat, id));
        let mut body = (!v.body.trim().is_empty()).then(|| rich::copy_job(&v, r.width(), prefs, t));
        let hit = body.as_mut().and_then(|job| {
            self.scan.mark_card(
                ui,
                &mut area,
                job,
                (chat, id, prefs.filter_zalgo),
                t,
                &mut reveal,
            )
        });
        let mut inside = child(ui, ("deleted-copy", chat, id), area);
        ScrollArea::vertical()
            .id_salt(("copy", chat, id))
            .show(&mut inside, |ui| {
                let (row, _) =
                    ui.allocate_exact_size(vec2(ui.available_width() - 1., 81.), Sense::hover());
                let p = ui.painter();
                soft_rect(p, row.shrink(1.), 12, t.surface, t.border);
                let at = row.min + vec2(12., 18.);
                self.scan
                    .draw_line(p, at, row.width() - 24., d.copy_title(&v), true, t);
                line(
                    p,
                    at + vec2(0., 23.),
                    row.width() - 24.,
                    format!(
                        "Отправлено  {}",
                        local_time(v.time).format("%d.%m.%Y   %H:%M")
                    ),
                    normal(12.5),
                    t.soft,
                );
                line(
                    p,
                    at + vec2(0., 44.),
                    row.width() - 24.,
                    format!(
                        "Удалено  {}",
                        local_time(v.removed).format("%d.%m.%Y   %H:%M")
                    ),
                    normal(12.5),
                    t.red,
                );
                ui.add_space(10.);
                media::detail(ui, &v, &d.copy_images, t);
                if let Some(mut job) = body {
                    job.wrap.max_width = ui.available_width();
                    let galley = ui.painter().layout_job(job);
                    let rect = ui
                        .add(Label::new(galley.clone()).wrap().selectable(false))
                        .rect;
                    if let Some(at) = hit {
                        let caret = galley
                            .pos_from_cursor(text::CCursor::new(at))
                            .translate(rect.min.to_vec2());
                        #[cfg(test)]
                        ui.ctx().data_mut(|d| {
                            d.insert_temp(Id::unique(("copy-hit", chat, id)), (caret, area))
                        });
                        if reveal {
                            ui.scroll_to_rect_animation(
                                caret.expand(10.),
                                None,
                                egui::style::ScrollAnimation::none(),
                            );
                            ui.ctx().request_repaint();
                        }
                    }
                }
            });
        None
    }
}

impl Desk {
    /// Bounded, synthetic list benchmark with a filter and six queries a second.
    pub(super) fn bench_copy_search(&mut self, prefs: &mut Prefs, perf: &Perf) {
        if !self.offline() || !perf.opts.isolated || !perf.active() {
            return;
        }
        if self.local.copies.is_empty() {
            let Some(chat) = self.active else { return };
            self.local.copies.enabled = true;
            prefs.filters_enabled = true;
            prefs.filter_private = true;
            self.local.add_keyword("скрытое слово");
            let now = chrono::Utc::now().timestamp();
            for i in 0..512 {
                let mut body = "Пример текста в чате. ".repeat(105);
                body.truncate(body.floor_char_boundary(4016));
                body.push_str(["выставка", "печать", "зал", "билет"][i % 4]);
                let id = 200001 + i as i32;
                self.local.copies.record(CopyText {
                    chat,
                    id,
                    topic: None,
                    marks: Vec::new(),
                    reply_to: None,
                    attachment: None,
                    image_aspect: None,
                    caption_above: false,
                    fade_started: None,
                    tile_order: None,
                    sender: chat,
                    author: "Алиса".into(),
                    body,
                    time: now - 2000,
                    removed: now - 1200,
                });
            }
            self.sheet = Sheet::Copies(Some(chat), None);
            let bytes = self.local.copies.iter().map(|v| v.body.len() as u64).sum();
            perf.copy_scan.set([0, 0, 0, 0, bytes]);
        } else if self.copy_browser.list.is_some() {
            let now = (perf.elapsed() * 1_000_000.) as u64;
            let mut stats = perf.copy_scan.get();
            if stats[3] > 0 && !self.copy_browser.scan.pending {
                stats[1] += 1;
                stats[2] = stats[2].max(now.saturating_sub(stats[3]));
                stats[3] = 0;
            }
            let terms = [
                "в",
                "вы",
                "выс",
                "выст",
                "выста",
                "выстав",
                "зал",
                "билет",
                "печать",
                "отсутствует",
                "",
            ];
            let term = terms[(perf.elapsed() * 6.) as usize % terms.len()];
            if self.copy_browser.query.as_str() != term {
                self.copy_browser.query.clear();
                self.copy_browser.query.push_str(term);
                self.copy_browser.reset_scroll = true;
                stats[0] += 1;
                stats[3] = now.max(1);
            }
            perf.copy_scan.set(stats);
        }
    }
}
