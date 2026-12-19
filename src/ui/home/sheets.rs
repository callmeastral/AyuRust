use super::*;
mod community;
mod confirm;
mod forms;
mod people;

impl Desk {
    pub(super) fn sheets(&mut self, ctx: &Context, t: Theme, prefs: &mut Prefs, perf: &Perf) {
        let sheet = self.sheet.clone();
        let (title, w, h) = match &sheet {
            Sheet::None => return,
            Sheet::Settings => ("Настройки", 767., 671.),
            Sheet::Examples => (
                "Примеры AyuRust",
                if ctx.content_rect().width() >= 755. {
                    808.
                } else {
                    508.
                },
                664.,
            ),
            Sheet::Wallpaper => ("Фон профиля", 514., 636.),
            Sheet::Lettering => ("Шрифт и интервалы", 550., 703.),
            Sheet::Room(chat) if self.watching_room(*chat) => (
                self.chats.get(chat).map_or("Видеочат", rooms::label),
                968.,
                752.,
            ),
            Sheet::Room(chat) => (
                self.chats.get(chat).map_or("Видеочат", rooms::label),
                496.,
                648.,
            ),
            Sheet::RoomStyle(_) => ("Оформление чата", 533., 685.),
            Sheet::SharedTheme(_) => ("Общая тема Telegram", 542., 678.),
            Sheet::Papers(_) => ("Фон чата в Telegram", 552., 714.),
            Sheet::Playlist => ("Очередь воспроизведения", 522., 670.),
            Sheet::RecordRound(_) => ("Видеосообщение", 466., 619.),
            Sheet::Record(_) => ("Голосовое сообщение", 477., 335.),
            Sheet::Calendar(_) => (
                if self.calendar.filter {
                    "Поиск за день"
                } else {
                    "Перейти к дате"
                },
                443.,
                524.,
            ),
            Sheet::StoryCreate => ("Новая история", 539., 643.),
            Sheet::Story => ("Истории", 522., 880.),
            Sheet::Movie(chat, id)
                if self
                    .histories
                    .get(chat)
                    .and_then(|h| h.get(*id))
                    .is_some_and(|m| m.media.kind == MediaKind::Round) =>
            {
                ("Видеосообщение", 560., 690.)
            }
            Sheet::Movie(..) => ("Видео", 1350., 870.),
            Sheet::Attachments => ("Вложения", 494., 585.),
            Sheet::AdjustPhoto(_) => ("Кадрирование", 708., 686.),
            Sheet::Transfers => ("Передача файлов", 535., 590.),
            Sheet::Outbox => ("Исходящие", 532., 573.),
            Sheet::Copies(_, Some(_)) => (
                if ctx.content_rect().width() < 376. {
                    "Копия"
                } else {
                    "Локальная копия"
                },
                540.,
                499.,
            ),
            Sheet::Copies(..) => ("Удалённые сообщения", 540., 592.),
            Sheet::Revisions(..) => ("История изменений", 558., 600.),
            Sheet::Privacy => ("Приватность Telegram", 501., 664.),
            Sheet::Cloud => ("Папка Telegram", 503., 684.),
            Sheet::Passcode => ("Локальный пароль", 464., 464.),
            Sheet::ManagePacks => ("Управление наборами", 530., 666.),
            Sheet::GroupSets(_) => ("Наборы группы", 526., 653.),
            Sheet::Stickers => (
                if self.stickers.emojis() {
                    "Наборы эмодзи"
                } else {
                    "Стикеры и GIF"
                },
                528.,
                641.,
            ),
            Sheet::StickerReview => ("Предпросмотр", 410., 480.),
            Sheet::SavedTags => (self.tag_heading(), 476., 566.),
            Sheet::SavedDialogs => ("Избранное", 510., 648.),
            Sheet::Topics(_) => ("Темы", 470., 618.),
            Sheet::TopicEditor(_) => (self.forum.heading(), 478., 547.),
            Sheet::NewPoll(_) => ("Новый опрос", 506., 672.),
            Sheet::Vote(..) => (self.poll_heading(), 506., 619.),
            Sheet::Reactions => (self.reaction_title(), 492., 560.),
            Sheet::Activity => ("Активность сообщения", 518., 638.),
            Sheet::BotAnswer => ("Ответ бота", 438., 292.),
            Sheet::Inline => ("Поиск через бота", 548., 685.),
            Sheet::Directory => ("Поиск в Telegram", 535., 663.),
            Sheet::Contacts => ("Контакты", 450., 618.),
            Sheet::Calls => ("Журнал звонков", 518., 675.),
            Sheet::Voice(_) if self.video_sheet() => ("Видеозвонок", 690., 645.),
            Sheet::Voice(_) => ("Аудиозвонок", 382., 472.),
            Sheet::NewChat => ("Новый чат", 449., 268.),
            Sheet::Create(ch) => (
                if *ch {
                    "Новый канал"
                } else {
                    "Новая группа"
                },
                452.,
                322.,
            ),
            Sheet::ContactEdit(_) => ("Контакт Telegram", 439., 322.),
            Sheet::InviteMember(_) => ("Добавить участника", 450., 618.),
            Sheet::InviteLink(_) => ("Пригласительная ссылка", 470., 474.),
            Sheet::Access(_) => ("Заявки и приглашения", 548., 638.),
            Sheet::Moderation => ("Права участника", 510., 650.),
            Sheet::ReactionRules => ("Разрешённые реакции", 516., 634.),
            Sheet::GroupPolicy => ("Разрешения группы", 518., 654.),
            Sheet::CheckInvite(_) => ("Приглашение", 460., 381.),
            Sheet::DraftLink => ("Ссылка", 468., 275.),
            Sheet::WebChoice => ("Предпросмотр ссылки", 512., 649.),
            Sheet::Mute(_) => ("Уведомления", 415., 448.),
            Sheet::TopicMute(..) => ("Уведомления темы", 425., 448.),
            Sheet::Drafts(_) => ("Черновики", 482., 495.),
            Sheet::Forward(..) if self.forwarding.answering() => {
                ("Ответить в другом чате", 481., 632.)
            }
            Sheet::Forward(..) => ("Переслать", 462., 625.),
            Sheet::Details(..) => ("Данные сообщения", 480., 492.),
            Sheet::Confirm(_) => ("Подтверждение", 439., 253.),
            Sheet::Schedule => (self.planner.title(), 478., 540.),
            Sheet::Translation(..) => ("Перевод", 508., 556.),
            Sheet::TranslateChat(..) => ("Перевод чата", 465., 548.),
            Sheet::Portraits(_) => ("Фотографии профиля", 788., 786.),
            Sheet::Photo(..) => ("Просмотр", 1056., 820.),
            Sheet::Folder(i) => (
                if i.is_some() {
                    "Изменить папку"
                } else {
                    "Создать папку"
                },
                494.,
                652.,
            ),
            Sheet::Alias(_) => ("Локальное имя", 448., 251.),
            Sheet::Effects(_) => ("Эффекты сообщений", 476., 640.),
            Sheet::EmojiStatus => ("Эмодзи-статус", 486., 613.),
            Sheet::Accents(_) => ("Цвет имени и профиля", 486., 623.),
            Sheet::ProfileEdit => self.account.header(),
            Sheet::Shortcuts => ("Горячие клавиши", 548., 636.),
            Sheet::Profiles => ("Аккаунты", 438., self.accounts_height()),
            Sheet::AddFilter => ("Добавить фильтр", 441., 265.),
            Sheet::SponsorInfo => ("Об объявлении", 470., 464.),
            Sheet::Export(..) => ("Снимок переписки", 825., 668.),
        };
        let size = ctx.content_rect().size() - vec2(28., 28.);
        let size = vec2(w, h).min(size);
        let modal = Modal::new(Id::unique(("modal", std::mem::discriminant(&sheet))))
            .frame(Frame::NONE)
            .backdrop_color(alpha(Color32::BLACK, if t.dark { 150 } else { 83 }))
            .show(ctx, |ui| {
                let (r, _) = ui.allocate_exact_size(size, Sense::hover());
                let mut u = child(ui, "sheet-interior", r);
                let p = u.painter().clone();
                soft_rect(&p, r, 19, t.panel, t.border);
                if let Sheet::Voice(peer) = sheet {
                    self.voice_panel(&u, r, t, prefs, peer);
                    return;
                }
                if matches!(sheet, Sheet::Story) {
                    self.story_player(&mut u, r, t, prefs);
                    return;
                }
                if matches!(sheet, Sheet::Settings) {
                    self.preferences(&mut u, r, prefs, t, perf);
                    return;
                }
                let heading = xy(r.left(), r.top(), r.width(), 65.);
                text(
                    &p,
                    heading.left_center() + vec2(23., 0.),
                    Align2::LEFT_CENTER,
                    title,
                    bold(19.),
                    t.text,
                );
                if icon_button(
                    &u,
                    "close",
                    heading.right_center() - vec2(29., 0.),
                    Icon::Close,
                    "Закрыть",
                    t,
                )
                .clicked()
                {
                    self.sheet = if matches!(sheet, Sheet::AdjustPhoto(_)) {
                        Sheet::Attachments
                    } else {
                        Sheet::None
                    };
                    return;
                }
                p.hline(r.x_range(), heading.bottom(), Stroke::new(1., t.border));
                let area = Rect::from_min_max(
                    pos2(r.left() + 21., heading.bottom() + 16.),
                    r.max - vec2(21., 20.),
                );
                match sheet.clone() {
                    Sheet::Settings | Sheet::None | Sheet::Story => (),
                    Sheet::Examples => self.demo_examples(&mut u, area, t, perf.opts.demo),
                    Sheet::Shortcuts => self.shortcuts(&mut u, area, t, prefs),
                    Sheet::Profiles => self.accounts_form(&mut u, area, t, prefs),
                    Sheet::Wallpaper => self.wallpaper_form(&mut u, area, t, prefs),
                    Sheet::Lettering => self.typeface_form(&mut u, area, t, prefs),
                    Sheet::Room(chat) => self.room_form(&mut u, area, t, prefs, chat),
                    Sheet::Papers(chat) => self.paper_panel(&mut u, area, t, prefs, chat),
                    Sheet::SharedTheme(chat) => {
                        self.shared_theme_form(&mut u, area, t, prefs, chat)
                    }
                    Sheet::RoomStyle(chat) => self.room_style_form(&mut u, area, t, prefs, chat),
                    Sheet::Playlist => self.playlist_panel(&mut u, area, t, prefs),
                    Sheet::RecordRound(c) => self.round_panel(&mut u, area, t, prefs, c),
                    Sheet::Record(c) => self.record_form(&mut u, area, t, prefs, c),
                    Sheet::StoryCreate => self.story_editor(&mut u, area, t, prefs),
                    Sheet::Movie(c, id) => self.movie_player(&mut u, area, t, prefs, c, id),
                    Sheet::Attachments => self.attachments(&mut u, area, t, prefs),
                    Sheet::AdjustPhoto(id) => self.adjust_photo(&mut u, area, t, prefs, id),
                    Sheet::Transfers => self.transfers(&mut u, area, t, prefs),
                    Sheet::Outbox => self.outbox_sheet(&mut u, area, t, prefs),
                    Sheet::Copies(chat, id) => {
                        self.copies_sheet(&mut u, (area, heading), t, prefs, chat, id)
                    }
                    Sheet::Revisions(chat, id) => {
                        self.revision_sheet(&mut u, area, t, prefs, chat, id)
                    }
                    Sheet::Effects(chat) => self.effects_form(&mut u, area, t, prefs, chat),
                    Sheet::EmojiStatus => self.status_form(&mut u, area, t, prefs),
                    Sheet::Accents(chat) => self.accent_form(&mut u, area, t, prefs, chat),
                    Sheet::ProfileEdit => self.account_sheet(&mut u, area, t, prefs),
                    Sheet::Privacy => self.privacy_sheet(&mut u, area, t, prefs),
                    Sheet::Cloud => self.cloud_form(&mut u, area, t, prefs),
                    Sheet::Passcode => self.passcode_form(&mut u, area, t),
                    Sheet::ManagePacks => self.manage_packs(&mut u, area, t, prefs),
                    Sheet::GroupSets(chat) => self.group_set_panel(&mut u, area, t, prefs, chat),
                    Sheet::Stickers => self.gallery(&mut u, area, t, prefs),
                    Sheet::StickerReview => self.sticker_review(&mut u, area, t, prefs),
                    Sheet::SavedTags => self.tags_panel(&mut u, area, t, prefs),
                    Sheet::SavedDialogs => self.saved_panel(&mut u, area, t, prefs),
                    Sheet::Topics(c) => self.topics_form(&mut u, area, t, prefs, c),
                    Sheet::TopicEditor(c) => self.topic_panel(&mut u, area, t, prefs, c),
                    Sheet::NewPoll(c) => self.new_poll_form(&mut u, area, t, prefs, c),
                    Sheet::Reactions => self.reaction_panel(&mut u, area, t, prefs),
                    Sheet::Activity => self.activity_panel(&mut u, area, t, prefs),
                    Sheet::Vote(c, id) => self.vote_form(&mut u, area, t, c, id, prefs),
                    Sheet::BotAnswer => self.bot_answer(&mut u, area, t),
                    Sheet::Inline => self.inline_panel(&mut u, area, t, prefs),
                    Sheet::Directory => self.search_directory(&mut u, area, prefs, t),
                    Sheet::Create(channel) => self.create_room_sheet(&mut u, area, t, channel),
                    Sheet::ContactEdit(id) => self.contact_sheet(&mut u, area, t, id),
                    Sheet::Calendar(chat) => self.calendar_form(&mut u, area, t, chat),
                    Sheet::Access(chat) => self.access_form(&mut u, area, t, chat, prefs),
                    Sheet::Moderation => self.roles_form(&mut u, area, t, prefs),
                    Sheet::ReactionRules => self.reaction_rules_form(&mut u, area, t, prefs),
                    Sheet::GroupPolicy => self.group_form(&mut u, area, t, prefs),
                    Sheet::InviteLink(chat) => self.link_sheet(&mut u, area, t, chat, prefs),
                    Sheet::CheckInvite(_) => self.join_sheet(&mut u, area, t, prefs),
                    Sheet::Calls => self.call_panel(&mut u, area, t, prefs),
                    Sheet::InviteMember(_) | Sheet::Contacts => {
                        self.people_picker(&mut u, area, t, prefs, None)
                    }
                    Sheet::Schedule => self.schedule_form(&mut u, area, t, prefs),
                    Sheet::DraftLink => self.draft_link_form(&mut u, area, t, prefs),
                    Sheet::WebChoice => self.web_panel(&mut u, area, t, prefs),
                    Sheet::Mute(chat) | Sheet::TopicMute(chat, _) => {
                        self.mute_form(&mut u, area, t, prefs, chat)
                    }
                    Sheet::Drafts(chat) => self.draft_form(&mut u, area, t, prefs, chat),
                    Sheet::Forward(c, ids) if self.forwarding.to.is_some() => {
                        self.forward_review(&mut u, area, t, prefs, c, &ids)
                    }
                    Sheet::Forward(c, ids) => {
                        self.people_picker(&mut u, area, t, prefs, Some((c, ids)))
                    }
                    Sheet::Folder(index) => self.folder_form(&mut u, area, t, prefs, index),
                    Sheet::Confirm(c) => self.confirm(&mut u, area, t, prefs, c),
                    Sheet::Details(c, id) => self.details_form(&mut u, area, t, prefs, c, id),
                    Sheet::Portraits(chat) => self.portraits_form(&mut u, area, t, prefs, chat),
                    Sheet::Photo(c, id) => self.photo(&mut u, area, t, prefs, c, id),
                    Sheet::Export(c, ids) => self.shot(&mut u, area, t, prefs, c, &ids),
                    Sheet::TranslateChat(c) => self.translation_settings(&mut u, area, t, prefs, c),
                    Sheet::Translation(c, id) => {
                        self.translation_panel(&mut u, area, t, prefs, c, id)
                    }
                    Sheet::SponsorInfo => self.sponsor_form(&mut u, area, t),
                    other => self.simple_form(&mut u, area, t, other),
                }
            });
        if modal.should_close()
            && std::mem::discriminant(&self.sheet) == std::mem::discriminant(&sheet)
        {
            if matches!(sheet, Sheet::StickerReview) && self.restore_quick_review(prefs, false) {
                return;
            }
            if self.copies_back() || self.back_from_icons() {
                return;
            }
            if matches!(sheet, Sheet::Shortcuts) && self.tools.key_editor.back() {
                return;
            }
            if matches!(sheet, Sheet::TranslateChat(_)) && self.automatic_back() {
                return;
            }
            if matches!(sheet, Sheet::Translation(..)) && self.translation_back() {
                return;
            }
            if matches!(sheet, Sheet::Room(_)) && self.room_back() {
                return;
            }
            if matches!(sheet, Sheet::Lettering) {
                self.typeface_back();
                return;
            }
            self.sheet = if matches!(sheet, Sheet::AdjustPhoto(_)) {
                Sheet::Attachments
            } else {
                Sheet::None
            };
        }
    }
}
fn paragraph(ui: &Ui, at: Pos2, w: f32, label: &str, t: Theme) -> f32 {
    let p = ui.painter();
    let g = p.layout(label.to_owned(), normal(14.), t.soft, w);
    let h = g.size().y;
    p.galley(at, g, t.soft);
    h
}

fn footer(ui: &Ui, r: Rect, t: Theme, label: &str) -> bool {
    button(
        ui,
        "apply",
        xy(r.left(), r.bottom() - 43., r.width(), 43.),
        label,
        true,
        t,
    )
    .clicked()
}
