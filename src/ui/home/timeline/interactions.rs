use super::*;
pub(super) enum Action {
    Activity(MsgId),
    StickerPack(MsgId),
    EmojiSources(MsgId),
    Wallpaper(MsgId),
    StarSticker(MsgId),
    Thread(MsgId),
    OpenTopic(MsgId),
    Movie(MsgId),
    Listen(MsgId),
    Scrub(MsgId, f32),
    Poll(MsgId),
    Bot(MsgId, BotKey),
    Jump(MsgId),
    LocalCopy(MsgId),
    Outside(ChatId, MsgId),
    Reply(MsgId),
    Quote(MsgId),
    AnswerElsewhere(MsgId, bool),
    Copy(MsgId),
    CopyLink(MsgId),
    Forward(MsgId),
    Select(MsgId),
    SelectGroup(Vec<MsgId>),
    Edit(MsgId),
    Versions(MsgId),
    Remove(MsgId),
    QuickReact(MsgId),
    React(MsgId, ReactionKey),
    MoreReactions(MsgId),
    Pin(MsgId, bool),
    OpenInfo(MsgId),
    Repeat(MsgId),
    Hide(MsgId),
    AddFilter(MsgId),
    Author(ChatId),
    Rights(MsgId),
    Translate(MsgId),
    FlipTranslation(MsgId),
    Shot(MsgId),
    Save(MsgId),
    Photo(MsgId),
    Reveal(MsgId),
    Retry(Ticket),
    Time(timecodes::Cue),
    Link(String),
    Reload,
    Bookmark(MsgId),
}

pub(super) fn context_menu(
    ui: &mut Ui,
    m: &Message,
    chat: &Chat,
    prefs: &Prefs,
    selected: bool,
    selection: bool,
    revisions: &Revisions,
) -> Option<Action> {
    let id = m.id;
    if let Some(ticket) = m.meta.pending {
        if m.failed && menu_item(ui, Icon::Pen, "Вернуть в черновик", false) {
            return Some(Action::Retry(ticket));
        }
        return None;
    }
    let shift = ui.input(|i| i.modifiers.shift);
    let share = m.can_export() && !chat.protected && !prefs.streamer;
    let mut action = None;
    if !prefs.streamer
        && !m.service
        && m.id > 0
        && prefs.buttons.reaction_menu.shows(shift)
        && prefs.show_reactions[chat.kind.reaction_slot()]
    {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.;
            for emoji in ["❤", "👍", "🔥", "😁", "👏"] {
                if ui
                    .add_sized(
                        [33., 32.],
                        Button::new(RichText::new(emoji).size(18.)).selected(
                            m.reactions
                                .iter()
                                .any(|v| v.key.label() == emoji && v.order.is_some()),
                        ),
                    )
                    .clicked()
                {
                    action = Some(Action::React(id, emoji.into()));
                    ui.close();
                }
            }
            if ui
                .add_sized(
                    [33., 32.],
                    Button::new(RichText::new("···").strong().size(19.)),
                )
                .on_hover_text("Все реакции")
                .clicked()
            {
                action = Some(Action::MoreReactions(id));
                ui.close();
            }
        });
        ui.separator();
    }
    let tabs = super::super::activity::tabs(chat, m, prefs);
    if prefs.buttons.activity.shows(shift)
        && let Some(first) = tabs.first()
    {
        let label = if tabs.len() > 1 {
            "Активность сообщения"
        } else {
            match first {
                crate::telegram::ActivityKind::Read => "Кто прочитал",
                crate::telegram::ActivityKind::Votes(_) => "Кто проголосовал",
                crate::telegram::ActivityKind::Reactions(_) => "Кто отреагировал",
            }
        };
        if menu_item(ui, Icon::DoubleCheck, label, false) {
            action = Some(Action::Activity(id));
        }
    }
    if chat.forum
        && chat.kind == Kind::Group
        && !prefs.streamer
        && m.id > 0
        && menu_item(ui, Icon::Hash, "Перейти в тему", false)
    {
        action = Some(Action::OpenTopic(id));
    }
    if (m.comments || !chat.forum && chat.kind == Kind::Group && chat.id < -1_000_000_000_000)
        && menu_item(
            ui,
            Icon::Chat,
            if m.comments {
                "Комментарии"
            } else {
                "Открыть ветку"
            },
            false,
        )
    {
        action = Some(Action::Thread(id));
    }
    if !chat.locked
        && share
        && selection
        && menu_item(ui, Icon::Reply, "Цитировать выделенное", false)
    {
        action = Some(Action::Quote(id));
    }
    if !chat.locked && menu_item(ui, Icon::Reply, "Ответить", false) {
        action = Some(Action::Reply(id));
    }
    if share
        && CrossReply::allowed(m)
        && menu_item(
            ui,
            Icon::Forward,
            if selection {
                "Цитировать в другом чате"
            } else {
                "Ответить в другом чате"
            },
            false,
        )
    {
        action = Some(Action::AnswerElsewhere(id, selection));
    }
    if share
        && m.edit_time.is_some()
        && Revisions::eligible(m, chat)
        && revisions.has(m.chat, id)
        && menu_item(ui, Icon::Clock, "История изменений", false)
    {
        action = Some(Action::Versions(id));
    }
    let caption = CaptionTarget::of(m).is_some();
    if m.outgoing
        && !chat.locked
        && (caption || !m.text.is_empty())
        && menu_item(
            ui,
            Icon::Pen,
            if caption {
                "Изменить подпись"
            } else {
                "Изменить"
            },
            false,
        )
    {
        action = Some(Action::Edit(id));
    }
    if m.media.kind == MediaKind::Sticker
        && m.media.animation_id().is_some()
        && !m.media.expiring
        && !m.media.spoiler
        && menu_item(ui, Icon::Play, "Посмотреть анимацию", false)
    {
        action = Some(Action::Movie(id));
    }
    if share {
        if !stickers::source_ids(m).is_empty() && menu_item(ui, Icon::Emoji, "Наборы эмодзи", false)
        {
            action = Some(Action::EmojiSources(id));
        }
        if m.media.kind == MediaKind::Sticker && menu_item(ui, Icon::Emoji, "Набор стикеров", false)
        {
            action = Some(Action::StickerPack(id));
        }
        if matches!(m.media.kind, MediaKind::Sticker | MediaKind::Animation)
            && menu_item(
                ui,
                Icon::Star,
                if m.media.kind == MediaKind::Animation {
                    "Сохранить GIF"
                } else {
                    "Любимый стикер"
                },
                false,
            )
        {
            action = Some(Action::StarSticker(id));
        }
        if !m.text.is_empty() && menu_item(ui, Icon::Copy, "Копировать текст", false)
        {
            action = Some(Action::Copy(id));
        }
        if post_links::shareable(chat, m, prefs)
            && menu_item(ui, Icon::Link, "Копировать ссылку", false)
        {
            action = Some(Action::CopyLink(id));
        }
        if m.media.is_file() && menu_item(ui, Icon::Download, "Сохранить как…", false)
        {
            action = Some(Action::Save(id));
        }
        if menu_item(ui, Icon::Forward, "Переслать", false) {
            action = Some(Action::Forward(id));
        }
        if chat.kind != Kind::Saved
            && prefs.buttons.save.shows(shift)
            && menu_item(ui, Icon::Bookmark, "В «Избранное»", false)
        {
            action = Some(Action::Bookmark(id));
        }
    }
    if menu_item(
        ui,
        Icon::Pin,
        if m.pinned {
            "Открепить"
        } else {
            "Закрепить"
        },
        false,
    ) {
        action = Some(Action::Pin(id, !m.pinned));
    }
    if menu_item(
        ui,
        Icon::Check,
        if selected {
            "Снять выделение"
        } else {
            "Выбрать"
        },
        false,
    ) {
        action = Some(Action::Select(id));
    }
    if super::super::translation::eligible(m)
        && !chat.protected
        && !prefs.streamer
        && prefs.buttons.translate.shows(shift)
        && menu_item(ui, Icon::Language, "Перевести", false)
    {
        action = Some(Action::Translate(id));
    }
    if prefs.show_details.shows(shift) && menu_item(ui, Icon::Info, "Данные сообщения", false)
    {
        action = Some(Action::OpenInfo(id));
    }
    if share
        && (!m.text.is_empty() || m.media.kind == MediaKind::Photo)
        && prefs.buttons.shot.shows(shift)
        && menu_item(ui, Icon::Camera, "Снимок сообщения", false)
    {
        action = Some(Action::Shot(id));
    }
    if share
        && prefs.show_repeat.shows(shift)
        && !chat.locked
        && !m.text.is_empty()
        && menu_item(ui, Icon::Refresh, "Повторить в черновике", false)
    {
        action = Some(Action::Repeat(id));
    }
    if prefs.show_hide.shows(shift) && menu_item(ui, Icon::EyeOff, "Скрыть у меня", false)
    {
        action = Some(Action::Hide(id));
    }
    if prefs.show_filter.shows(shift) && menu_item(ui, Icon::Filter, "Добавить фильтр", false)
    {
        action = Some(Action::AddFilter(id));
    }
    if chat.kind == Kind::Group
        && m.sender != 0
        && prefs.buttons.author.shows(shift)
        && menu_item(ui, Icon::User, "Сообщения автора", false)
    {
        action = Some(Action::Author(m.sender));
    }
    if !prefs.streamer
        && chat.kind == Kind::Group
        && (chat.staff.ban || chat.staff.promote || chat.staff.owner)
        && !m.outgoing
        && m.sender > 0
        && !m.service
        && prefs.buttons.moderator.shows(shift)
        && menu_item(ui, Icon::Shield, "Права участника", false)
    {
        action = Some(Action::Rights(m.id));
    }
    if m.can_delete(chat) && menu_item(ui, Icon::Trash, "Удалить…", true) {
        action = Some(Action::Remove(id));
    }
    action
}

impl Desk {
    pub(super) fn message_action(&mut self, a: Action, chat: ChatId, ctx: &Context, prefs: &Prefs) {
        use Action::*;
        match a {
            Activity(id) => self.open_activity(chat, id, false, prefs),
            EmojiSources(id) => self.message_emojis(chat, id, prefs),
            Wallpaper(id) => self.open_papers(chat, Some(id), prefs),
            StickerPack(id) => self.open_shelf(crate::telegram::Shelf::FromMessage(chat, id)),
            StarSticker(id) => {
                self.request(Request::FavoriteSticker {
                    source: crate::telegram::StickerSource::Message(chat, id),
                    save: true,
                });
            }
            Thread(id) => self.open_discussion(chat, id),
            OpenTopic(id) => self.open_message_topic(chat, id, prefs),
            Movie(id) => self.watch(chat, id),
            Listen(id) => self.listen(chat, id, prefs),
            Scrub(id, fraction) => self.audio.scrub(chat, id, fraction),
            Poll(id) => self.open_poll(chat, id),
            Bot(id, key) => self.bot_clicked(chat, id, key, ctx),
            Jump(id) => self.follow_message(chat, id),
            LocalCopy(id) => {
                if self.active == Some(chat)
                    && self.local.copies.enabled
                    && !prefs.streamer
                    && !self.obscured
                    && self
                        .viewport
                        .find(id)
                        .is_some_and(|r| self.viewport.local_row(r))
                {
                    self.sheet = Sheet::Copies(Some(chat), Some(id));
                }
            }
            Outside(target, id) => {
                if !prefs.streamer
                    && self.chats.contains_key(&target)
                    && !self.local.hidden.contains(&(target, id))
                    && self
                        .histories
                        .get(&target)
                        .is_none_or(|h| !h.deleted.contains(&id))
                {
                    self.follow_message(target, id);
                } else {
                    self.notify("Исходный чат недоступен");
                }
            }
            Reply(id) | Quote(id) | AnswerElsewhere(id, _) => {
                let elsewhere = matches!(a, AnswerElsewhere(..));
                if !elsewhere && self.draft.edit.is_some() {
                    self.notify("Завершите редактирование");
                    return;
                }
                let quote = if matches!(a, Quote(_) | AnswerElsewhere(_, true)) {
                    let Some(source) = self.histories.get(&chat).and_then(|h| h.get(id)) else {
                        return;
                    };
                    let Some((key, x, y)) = self.viewport.drag else {
                        return;
                    };
                    if prefs.streamer
                        || key != id
                        || !source.can_export()
                        || self.chats.get(&chat).is_some_and(|c| c.protected)
                    {
                        return;
                    }
                    let Some(selected) = &self.viewport.selection else {
                        return;
                    };
                    match Quotation::select(&source.text, x, y, selected) {
                        Ok(q) => Some(q),
                        Err(reason) => {
                            self.notify(reason);
                            return;
                        }
                    }
                } else {
                    None
                };
                if elsewhere {
                    self.begin_external(chat, id, quote, prefs);
                    return;
                }
                self.draft.reply = Some(id);
                self.draft.quote = quote;
                self.viewport.drag = None;
                self.viewport.selection = None;
                self.focus_composer = true;
            }
            Versions(id) => {
                if self.local.revisions.has(chat, id) && !prefs.streamer && !self.obscured {
                    self.sheet = Sheet::Revisions(chat, id);
                }
            }
            Edit(id) | Repeat(id) => {
                if !self.draft.empty() {
                    self.notify("Сначала освободите поле ввода");
                    return;
                }
                if let Some(m) = self.histories.get(&chat).and_then(|h| h.get(id)) {
                    self.draft.text = m.text.clone();
                    self.draft.entities = m
                        .entities
                        .iter()
                        .filter(|e| !matches!(e.kind, EntityType::AutoLink(_)))
                        .cloned()
                        .collect();
                    self.draft.edit = matches!(a, Edit(_)).then_some(id);
                    self.draft.caption_target = self
                        .draft
                        .edit
                        .and_then(|_| CaptionTarget::of(m))
                        .map(Box::new);
                    self.draft.caption_above =
                        self.draft.caption_target.is_some() && m.media.caption_above;
                    self.draft.no_preview = self.draft.caption_target.is_some();
                    self.draft.web_choice = m.media.web.as_ref().map(|c| {
                        Box::new(PreviewChoice {
                            url: c.url.clone(),
                            size: c.size,
                            above: c.above,
                        })
                    });
                    self.draft.check_preview();
                    if self.draft.edit.is_some()
                        && m.media.kind == MediaKind::None
                        && !self.draft.web_links().is_empty()
                    {
                        self.draft.no_preview = true;
                    }
                    self.draft.unreply();
                    self.focus_composer = true;
                }
            }
            CopyLink(id) => self.copy_post(ctx, prefs, (chat, id), None),
            Copy(id) => {
                if let Some(m) = self.histories.get(&chat).and_then(|h| h.get(id)) {
                    let text = self
                        .viewport
                        .selection
                        .as_ref()
                        .filter(|_| {
                            self.viewport
                                .drag
                                .is_some_and(|(source, _, _)| source == id)
                        })
                        .unwrap_or(&m.text);
                    if !prefs.streamer && m.can_export() {
                        ctx.copy_text(text.clone());
                        self.notify("Текст скопирован");
                    }
                }
            }
            Forward(id) => self.begin_forward(chat, vec![id], prefs.silent),
            Bookmark(id) => {
                self.request(Request::Forward {
                    chat,
                    ids: vec![id],
                    to: self.me,
                    options: ForwardOptions::default(),
                });
            }
            SelectGroup(ids) => {
                if ids.iter().all(|id| self.selected.contains(id)) {
                    self.selected.retain(|id| !ids.contains(id));
                } else if self.selected.len()
                    + ids.iter().filter(|id| !self.selected.contains(id)).count()
                    <= 100
                {
                    self.viewport.range_start = ids.last().copied();
                    self.selected.extend(ids);
                    self.viewport.range_base.clone_from(&self.selected);
                } else {
                    self.notify("Можно выбрать до 100 сообщений");
                }
            }
            Select(id) => self.select_message(chat, id, ctx.input(|i| i.modifiers.shift), prefs),
            Remove(id) => self.sheet = Sheet::Confirm(Confirm::Delete(chat, vec![id])),
            QuickReact(id) => self.quick_react(chat, id, prefs),
            React(id, key) => self.toggle_reaction(chat, id, key, false, prefs),
            MoreReactions(id) => self.open_reactions(chat, id, prefs),
            Pin(id, pin) => {
                self.request(Request::Pin { chat, id, pin });
            }
            OpenInfo(id) => self.sheet = Sheet::Details(chat, id),
            Translate(id) => self.open_translation(chat, id, prefs),
            FlipTranslation(id) => self.viewport.flip_translation(id),
            Shot(id) => self.begin_shot(chat, vec![id], prefs),
            Hide(id) => {
                self.local.hidden.insert((chat, id));
                self.remove_tracks(chat, &[id]);
                self.forget_positions(chat, Some(&[id]));
                self.viewport.invalidate();
                self.changed();
                self.notify("Сообщение скрыто. Отменить можно в настройках фильтров");
            }
            AddFilter(id) => {
                self.tools.keyword = self
                    .histories
                    .get(&chat)
                    .and_then(|h| h.get(id))
                    .map(|m| m.text.chars().take(52).collect())
                    .unwrap_or_default();
                self.sheet = Sheet::AddFilter;
            }
            Rights(id) => {
                if !prefs.streamer
                    && let Some(m) = self.histories.get(&chat).and_then(|h| h.get(id))
                {
                    self.edit_role(chat, m.sender, m.author.to_string());
                }
            }
            Author(sender) => {
                self.open_side(Side::Search);
                self.find.from = Some(sender);
                self.perform_find(false);
            }
            Save(id) => self.save_dialog(ctx, chat, id),
            Photo(id) => self.begin_gallery(chat, id, prefs),
            Reveal(id) => {
                self.viewport.revealed.insert(id);
                if let Some(row) = self.viewport.find(id) {
                    self.viewport.cache.remove(&self.viewport.ids[row]);
                }
            }
            Retry(ticket) => self.retry(chat, ticket),
            Time(cue) => self.play_cue(ctx, chat, cue, prefs),
            Link(url) => self.open_link(url),
            Reload => self.load_older(chat),
        }
    }
}

impl Desk {
    pub(in crate::ui::home) fn internal_link(&mut self, parsed: &url::Url) -> bool {
        if self.post_link(parsed) {
            return true;
        }
        if !matches!(parsed.scheme(), "http" | "https")
            || !parsed.username().is_empty()
            || parsed.password().is_some()
            || parsed.fragment().is_some()
        {
            return false;
        }
        if !matches!(
            parsed.host_str(),
            Some("t.me" | "telegram.me" | "telegram.dog")
        ) || parsed.query().is_some()
            || parsed.port().is_some()
        {
            return false;
        }
        let mut path = parsed.path().trim_matches('/').split('/');
        let name = path.next().unwrap_or_default();
        if matches!(name, "addstickers" | "addemoji")
            && let Some(slug) = path.next()
            && path.next().is_none()
        {
            if slug.is_empty()
                || slug.len() > 128
                || !slug.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            {
                return false;
            }
            self.open_shelf(crate::telegram::Shelf::Pack(slug.into()));
            return true;
        }
        if name == "joinchat" || name.starts_with('+') {
            let Some(hash) = name.strip_prefix('+').or_else(|| path.next()) else {
                return false;
            };
            if !(5..=128).contains(&hash.len())
                || hash.bytes().all(|b| b.is_ascii_digit())
                || !hash
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
                || path.next().is_some()
            {
                return false;
            }
            self.tools.invite = None;
            let ticket = self.request(Request::CheckInvite(hash.to_owned()));
            self.sheet = Sheet::CheckInvite(ticket);
            return true;
        }
        if !post_links::username(name) || path.next().is_some() {
            return false;
        }
        if let Some(c) = self
            .chats
            .values()
            .find(|v| v.username.eq_ignore_ascii_case(name))
        {
            let chat = c.id;
            self.sheet = Sheet::None;
            self.select(chat);
        } else {
            self.request(Request::Resolve(name.into()));
        }
        true
    }

    pub(in crate::ui::home) fn open_link(&mut self, url: String) {
        self.stop_post();
        if let Some(user) = url
            .strip_prefix("tg://user?id=")
            .and_then(|s| s.parse::<i64>().ok())
            .filter(|&x| x > 0)
        {
            if self.chats.contains_key(&user) {
                self.select(user);
            } else {
                self.request(Request::UserChat(user));
            }
            return;
        }
        if url.len() <= 2048
            && !url.chars().any(char::is_control)
            && url
                .get(..5)
                .is_some_and(|start| start.eq_ignore_ascii_case("tg://"))
            && let Ok(parsed) = url::Url::parse(&url)
            && self.post_link(&parsed)
        {
            return;
        }
        let Some(parsed) = web_url(&url) else {
            self.notify("Поддерживаются только обычные веб-ссылки");
            return;
        };
        if self.internal_link(&parsed) {
            return;
        }
        self.sheet = Sheet::Confirm(Confirm::External(parsed.to_string()));
    }

    pub(in crate::ui::home) fn save_dialog(&mut self, ctx: &Context, chat: ChatId, id: MsgId) {
        let Some(m) = self.histories.get(&chat).and_then(|h| h.get(id)) else {
            return;
        };
        if !m.can_export() || self.chats.get(&chat).is_none_or(|c| c.protected) {
            self.notify("Сохранение ограничено");
            return;
        }
        if self.offline() {
            self.notify("Файлы из Telegram доступны после входа");
            return;
        }
        let Some(source) = crate::telegram::download::Source::from_message(m) else {
            self.notify("У вложения нет доступного файла");
            return;
        };
        let suggested = safe_filename(
            &m.media.title,
            if m.media.kind == MediaKind::Photo {
                "photo.jpg"
            } else {
                "document.bin"
            },
        );
        let tx = self.io_tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            if let Some(path) = rfd::FileDialog::new()
                .set_title("Сохранить из AyuRust")
                .set_file_name(suggested)
                .save_file()
            {
                let event = match crate::telegram::download::Download::selected(source, path) {
                    Ok(job) => LocalEvent::Save(job),
                    Err(e) => LocalEvent::Notice(e.to_string()),
                };
                let _ = tx.send(event);
                ctx.request_repaint();
            }
        });
    }
}
fn safe_filename(s: &str, fallback: &str) -> String {
    let name = s.rsplit(['/', '\\']).next().unwrap_or_default();
    let value: String = name
        .chars()
        .filter(|c| {
            !c.is_control()
                && !matches!(
                    c,
                    '<' | '>' | ':' | '"' | '|' | '?' | '*' | '\u{202e}' | '\u{202d}'
                )
        })
        .take(150)
        .collect();
    let name = value.trim_matches(['.', ' ']);
    if name.is_empty() {
        fallback.to_owned()
    } else {
        name.to_owned()
    }
}

impl Desk {
    pub(in crate::ui::home) fn select_message(
        &mut self,
        chat: ChatId,
        id: MsgId,
        shift: bool,
        prefs: &Prefs,
    ) {
        if self.active != Some(chat) {
            return;
        }
        let Some(c) = self.chats.get(&chat) else {
            return;
        };
        let Some(h) = self.histories.get(&chat).map(History::visible) else {
            return;
        };
        let now = chrono::Utc::now().timestamp();
        let selectable = |m: &Message| {
            m.id > 0
                && m.meta.pending.is_none()
                && !m.service
                && m.expires.is_none_or(|t| t > now)
                && self.local.accepts(m, c.kind, prefs)
        };
        let Some(last) = h.position(id).filter(|&i| selectable(&h[i])) else {
            return;
        };
        if shift
            && let Some(first) = self
                .viewport
                .range_start
                .filter(|v| self.selected.contains(v))
                .and_then(|v| h.position(v))
        {
            let mut range = self.viewport.range_base.clone();
            range.retain(|&v| h.get(v).is_some_and(selectable));
            for m in h.range(first.min(last), first.abs_diff(last) + 1) {
                if selectable(m) {
                    range.insert(m.id);
                }
                if range.len() > 100 {
                    break;
                }
            }
            if range.len() > 100 {
                self.notify("Можно выбрать до 100 сообщений");
                return;
            }
            self.selected = range;
        } else {
            if !self.selected.remove(&id) {
                if self.selected.len() >= 100 {
                    self.notify("Можно выбрать до 100 сообщений");
                    return;
                }
                self.selected.insert(id);
            }
            self.viewport.range_start = self.selected.contains(&id).then_some(id);
            self.viewport.range_base.clone_from(&self.selected);
        }
    }
}
