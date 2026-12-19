use super::*;
mod examples;

fn gallery_gif(id: i64) -> &'static [u8] {
    match id {
        -2 => include_bytes!("../../../assets/smile0.gif"),
        -3 => include_bytes!("../../../assets/smile1.gif"),
        -4 => include_bytes!("../../../assets/smile2.gif"),
        -5 => include_bytes!("../../../assets/smile3.gif"),
        -6 => include_bytes!("../../../assets/smile4.gif"),
        -7 => include_bytes!("../../../assets/smile5.gif"),
        _ => DEMO_CLIP,
    }
}
pub(super) fn gif_size(id: i64) -> [u16; 2] {
    let bytes = gallery_gif(id);
    [
        u16::from_le_bytes([bytes[6], bytes[7]]),
        u16::from_le_bytes([bytes[8], bytes[9]]),
    ]
}
fn gif_poster(id: i64) -> Result<ColorImage, String> {
    if id == -1 {
        return clip_poster(false);
    }
    let img = image::load_from_memory(gallery_gif(id))
        .map_err(|_| "Не удалось прочитать GIF")?
        .into_rgb8();
    Ok(ColorImage::from_rgb(
        [img.width() as usize, img.height() as usize],
        &img,
    ))
}
const DEMO_CLIP: &[u8] = include_bytes!("../../../assets/demo.gif");
fn clip_poster(flight: bool) -> Result<ColorImage, String> {
    // Keep the two original demo posters ready. Regenerating a procedural
    // landscape for every newly visible GIF blocks the input thread.
    static MOVIE: std::sync::OnceLock<Option<ColorImage>> = std::sync::OnceLock::new();
    static GIF: std::sync::OnceLock<Option<ColorImage>> = std::sync::OnceLock::new();
    let (slot, bytes) = if flight {
        (
            &MOVIE,
            include_bytes!("../../../assets/flight.png").as_slice(),
        )
    } else {
        (&GIF, DEMO_CLIP)
    };
    slot.get_or_init(|| {
        let frame = image::load_from_memory(bytes).ok()?.into_rgb8();
        Some(ColorImage::from_rgb(
            [frame.width() as usize, frame.height() as usize],
            &frame,
        ))
    })
    .clone()
    .ok_or_else(|| "Нет обложки демо".into())
}
const MYSELF: ChatId = 9001;
const FLIGHT: &[u8] = crate::video::round::DEMO;
const START: ChatId = 101;

pub(super) struct Deletion {
    ids: Vec<MsgId>,
    photos: Vec<(MsgId, i64, [u16; 2])>,
    due: Option<f64>,
}

impl Desk {
    /// Deliver one ordinary update after the first second of the offline
    /// example. There is no request path and no way to schedule arbitrary ids.
    pub(super) fn tick_demo_deletion(&mut self, ctx: &Context, prefs: &Prefs, permitted: bool) {
        let Some(mut sample) = self.demo_deletion.take() else {
            return;
        };
        if !permitted
            || !self.offline()
            || self.obscured
            || self.active != Some(START)
            || !self.local.copies.enabled
            || prefs.streamer
        {
            return;
        }
        if prefs.auto_photos {
            for (id, variant, [w, h]) in sample.photos.drain(..) {
                self.images.local(
                    ctx,
                    ImageKey::Preview(START, id),
                    pictures::landscape_at(variant, usize::from(w), usize::from(h)),
                );
            }
        }
        let now = ctx.input(|i| i.time);
        if self.sheet.open() {
            sample.due = None;
            self.demo_deletion = Some(sample);
            return;
        }
        let until = *sample.due.get_or_insert(now + 1.25) - now;
        if until > 0. {
            ctx.request_repaint_after_secs(until as f32);
            self.demo_deletion = Some(sample);
            return;
        }
        self.event(Wire::Deleted(Some(START), sample.ids), ctx, prefs);
        ctx.request_repaint();
    }
}
const CITY: ChatId = -1_000_000_000_401;
const PEOPLE: &[(ChatId, &str, &str, &str, Kind, u32)] = &[
    (
        START,
        "Алиса Соколова",
        "alice_s",
        "Скину точку на карте чуть позже",
        Kind::User,
        0,
    ),
    (
        -201,
        "Студия Север",
        "sever_team",
        "Миша: Выложил новые макеты в папку",
        Kind::Group,
        4,
    ),
    (
        102,
        "Михаил Волков",
        "misha_v",
        "Есть минутка созвониться?",
        Kind::User,
        2,
    ),
    (
        -1000000000401,
        "Культура города",
        "city_arts",
        "Что посмотреть в выходные",
        Kind::Channel,
        0,
    ),
    (103, "Даша Ким", "daria_k", "Вы: До завтра!", Kind::User, 0),
    (
        -202,
        "Походы · выходные",
        "hike_team",
        "Павел: Маршрут на воскресенье готов",
        Kind::Group,
        12,
    ),
    (
        104,
        "Денис Орлов",
        "d_orlov",
        "Вечер у озера",
        Kind::User,
        0,
    ),
    (
        -1000000000402,
        "Мир архитектуры",
        "architect_today",
        "Дом у озера. Часть 2",
        Kind::Channel,
        8,
    ),
    (
        105,
        "Наталья Миронова",
        "mironova_n",
        "Вы: Спасибо за фотографии",
        Kind::User,
        0,
    ),
    (
        106,
        "Пётр Громов",
        "peter_g",
        "Хорошего вечера!",
        Kind::User,
        0,
    ),
    (
        -203,
        "Книжный клуб",
        "reading_club",
        "Встречаемся в четверг?",
        Kind::Group,
        1,
    ),
    (
        107,
        "Алина Чернова",
        "a_chernova",
        "Вы: Супер, принимается",
        Kind::User,
        0,
    ),
    (
        108,
        "Максим Никитин",
        "m_nikitin",
        "Готово, посмотри ещё раз",
        Kind::User,
        0,
    ),
    (
        109,
        "Концерты",
        "concerts_demo_bot",
        "Афиша на декабрь",
        Kind::Bot,
        0,
    ),
    (
        -1000000000403,
        "Технологии",
        "tech_demo",
        "Главное за эту неделю",
        Kind::Channel,
        0,
    ),
    (
        110,
        "Вера Егорова",
        "vera_e",
        "Как проходит поездка?",
        Kind::User,
        1,
    ),
    (
        -204,
        "Рабочий чат",
        "office_demo",
        "Завтра у всех свободный день",
        Kind::Group,
        0,
    ),
    (
        111,
        "Антон Соколов",
        "a_sokol",
        "Вы: На связи",
        Kind::User,
        0,
    ),
    (
        112,
        "Андрей Панов",
        "and_pan",
        "Пойдем на каток?",
        Kind::User,
        0,
    ),
    (113, "Маша Лаврова", "mary_l", "Отлично!", Kind::User, 0),
];
const SAMPLE: &[&str] = &[
    "Посмотрим, какая будет погода к выходным?",
    "Да, давай. Если будет ясно, можно поехать пораньше.",
    "Я вчера была за городом и нашла очень классное место. Оттуда видно и горы, и часть старого города.",
    "Звучит хорошо! Далеко ехать?",
    "Минут сорок от центра, если выехать до обеда.",
    "Скинешь мне маршрут, когда будет время?",
    "Конечно. И захвати, пожалуйста, штатив.",
    "Хорошо, он как раз в багажнике.",
    "Кстати, в субботу открывается новая галерея. Может, зайдём туда после прогулки?",
    "Давай! Там, кажется, будет выставка фотографий с севера.",
    "Точно. Смотрела программу, вход свободный.",
    "Тогда договорились. Я возьму кофе на двоих.",
];

impl Desk {
    pub(in crate::ui) fn demo(options: &Options) -> Self {
        let now = chrono::Local::now().timestamp();
        let me = Chat {
            id: MYSELF,
            kind: Kind::Saved,
            title: "Избранное".into(),
            info: "Личное облако".into(),
            username: "artem_demo".into(),
            time: now - 210,
            preview: "Идеи для поездки на выходных".into(),
            pinned: true,
            ..Default::default()
        }
        .indexed();
        let mut d = Self::new(me, "Артём Левин".into(), None);
        for (i, &(id, title, username, preview, kind, unread)) in PEOPLE.iter().enumerate() {
            let online = matches!(id, 101 | 103 | 107);
            let info = match kind {
                Kind::User if online => "в сети".into(),
                Kind::User => format!("был(а) {} мин назад", i * 3 + 1),
                Kind::Group if id == -201 => "231 участник".into(),
                Kind::Group => format!("{} участников", i * 3 + 9),
                Kind::Channel => format!("{} 320 подписчиков", i * 7),
                _ => kind.label().into(),
            };
            let chat = Chat {
                id,
                inline_hint: (id == 109).then(|| "Поиск концертов".into()),
                title: title.into(),
                username: username.into(),
                kind,
                unread,
                preview: preview.into(),
                time: now - 30 - (i as i64 * i as i64 * 163),
                info,
                online,
                pinned: i == 0,
                muted: i % 4 == 3,
                notify: NotifyRule {
                    until: (i % 4 == 3).then_some(i32::MAX),
                    ..Default::default()
                },
                verified: kind == Kind::Channel,
                archived: i >= PEOPLE.len() - 2,
                forum: id == -201,
                can_invite: kind == Kind::Group,
                can_manage: id == -201,
                staff: Staff {
                    modern: id == -201 || kind == Kind::Channel,
                    admin: id == -201,
                    owner: id == -201,
                    ban: id == -201,
                    promote: id == -201,
                    topics: id == -201,
                },
                contact: kind == Kind::User,
                locked: kind == Kind::Channel,
                read_in: 20_000,
                read_out: 100_000,
                ..Default::default()
            }
            .indexed();
            if kind == Kind::User {
                d.contacts.push(chat.clone());
            }
            d.chats.insert(id, chat);
            d.order.push(id);
        }
        if matches!(
            options.scene.as_str(),
            "deluge" | "typeahead" | "avatars-bench"
        ) {
            d.order.reserve(25_000);
            d.chats.reserve(25_000);
            for i in 0..25_000 {
                let id = 1_000_000 + i;
                let c = Chat {
                    id,
                    title: format!("Диалог {:05}", i + 1),
                    time: now - 490 - i * 7,
                    kind: Kind::User,
                    preview: "Проверка обновления списка".into(),
                    archived: i % 17 == 0,
                    muted: i % 19 == 0,
                    ..Default::default()
                }
                .indexed();
                d.order.push(id);
                d.chats.insert(id, c);
            }
        }
        d.stickers.demo_favorites.extend([1, 3, 7, 12, 17, 21]);
        d.privacy.demo_blocked.extend([108, 109]);
        d.folders.push(CloudFolder {
            id: 2,
            title: "Новое".into(),
            channels: true,
            groups: true,
            skip_read: true,
            skip_archived: true,
            pinned: vec![-201],
            included: HashSet::from([102]),
            ..Default::default()
        });
        d.local.favorites.extend([101, 102, -201]);
        d.local.groups.push(Folder {
            title: "Работа".into(),
            peers: HashSet::from([-201, 102, -204]),
        });
        let count = if options.bench.is_some() || options.scene == "stress" {
            100_000
        } else {
            540
        };
        d.demo_history_at(
            START,
            count,
            if options.scene == "paging" { 10000 } else { 0 },
        );
        if let Some(h) = d.histories.get(&START)
            && let Some(last) = h.latest()
            && let Some(c) = d.chats.get_mut(&START)
        {
            c.apply_preview(last);
            c.read_in = last.id;
            c.read_out = last.id;
        }
        d.active = Some(START);
        d.viewport.to_end = true;
        d
    }

    pub(super) fn stress(&mut self, ctx: &Context, prefs: &mut Prefs, perf: &Perf) {
        let elapsed = perf.elapsed();
        let arrived = (elapsed * 30.) as u32;
        let delta = arrived.saturating_sub(perf.arrivals.get()).min(60);
        for _ in 0..delta {
            // Expiring the oldest 100 items stresses the scroll anchor. The
            // second case removes equally spaced rows across loaded history.
            if matches!(
                perf.opts.scene.as_str(),
                "prune" | "scatter" | "deleted-flood"
            ) && (perf.arrivals.get() + 1).is_multiple_of(5)
                && let Some(h) = self.histories.get(&START)
                && h.len() >= 1000
            {
                let before = h.len();
                let spread = matches!(perf.opts.scene.as_str(), "scatter" | "deleted-flood");
                let ids = std::array::from_fn::<_, 100, _>(|i| {
                    let index = if spread {
                        (i * 2 + 1) * before / 200
                    } else {
                        i
                    };
                    h[index].id
                });
                self.event(Wire::Deleted(Some(START), ids.into()), ctx, prefs);
                let [events, count] = perf.removed.get();
                perf.removed.set([
                    events + 1,
                    count + (before - self.histories[&START].len()) as u64,
                ]);
            }
            let Some(last) = self.histories.get(&START).and_then(History::latest) else {
                return;
            };
            let id = last.id + 1;
            let msg = Message {
                chat: START,
                sender: START,
                author: "Алиса Соколова".into(),
                text: if perf.opts.scene == "translation-bench" {
                    translation::benchmark_pair(id).1.to_owned()
                } else {
                    SAMPLE[id as usize % SAMPLE.len()].to_owned()
                },
                time: chrono::Utc::now().timestamp(),
                id,
                ..Default::default()
            };
            self.event(Wire::New(Box::new(msg)), ctx, prefs);
            if let Some(h) = self.histories.get_mut(&START) {
                let first = h.first().map_or(1, |m| m.id);
                h.update(first, |m| m.views = Some(m.views.unwrap_or_default() + 1));
                if perf.opts.scene == "paging"
                    && (perf.arrivals.get() + 1).is_multiple_of(5)
                    && first > 80
                {
                    let time = h.first().map_or(0, |m| m.time);
                    let page = (first - 80..first)
                        .map(|id| Message {
                            id,
                            time: time - i64::from(first - id) * 56,
                            sender: START,
                            chat: START,
                            author: "Алиса Соколова".into(),
                            text: SAMPLE[id as usize % SAMPLE.len()].to_owned(),
                            ..Default::default()
                        })
                        .collect();
                    h.page(page, false, 0);
                }
            }
            if matches!(
                perf.opts.scene.as_str(),
                "deluge" | "typeahead" | "avatars-bench"
            ) {
                let peer = 1_000_000 + (i64::from(perf.arrivals.get()) * 104729) % 25_000;
                let incoming = Message {
                    chat: peer,
                    id,
                    sender: peer,
                    text: "Новое сообщение".into(),
                    time: chrono::Utc::now().timestamp(),
                    ..Default::default()
                };
                self.event(Wire::New(Box::new(incoming)), ctx, prefs);
            }
            perf.arrivals.set(perf.arrivals.get() + 1);
        }
        if perf.opts.scene == "typeahead" && delta > 0 {
            const INPUTS: [&str; 16] = [
                "д",
                "ди",
                "диа",
                "диалог",
                "диалог 0",
                "диалог 02",
                "диалог 024",
                "диалог 0241",
                "диалог 02412",
                "диалог 02",
                "",
                "250",
                "ми",
                "студия",
                "несуществующий",
                "",
            ];
            self.sidebar_search = INPUTS[perf.arrivals.get() as usize % INPUTS.len()].to_owned();
            self.search_dialogs();
        }
        prefs.sidebar_width = 335. + (elapsed * 2.2).sin() as f32 * 81.;
        if perf.opts.scene == "avatars-bench" {
            prefs.avatars_only = ((elapsed * 3.) as u32).is_multiple_of(2);
            if delta > 0 {
                let direction = if ((elapsed * 0.6) as u32).is_multiple_of(2) {
                    1.
                } else {
                    -1.
                };
                self.sidebar_scroll
                    .wheel(86. * direction, false, prefs.motion());
            }
        }
        if perf.opts.scene == "reflow" {
            prefs.max_width = 0.75 + (elapsed * 2.).sin() as f32 * 0.13;
        }
    }
    pub(super) fn initial_scene(&mut self, o: &Options, prefs: &mut Prefs) {
        if !self.offline() {
            return;
        }
        if o.size.is_some_and(|s| s[0] < 740.) && o.scene == "dialogs" {
            self.active = None;
        }
        match o.scene.as_str() {
            "edit-history" => {
                self.local.revisions.enabled = true;
                let id = self.histories[&START].last_remote().unwrap().id - 3;
                let mut m = self.histories[&START].get(id).unwrap().clone();
                m.edit_time = None;
                self.histories
                    .get_mut(&START)
                    .unwrap()
                    .update(id, |v| v.edit_time = None);
                for (n, body) in [
                    "Давай в 16:30 у кофейни. До озера минут сорок, ещё успеем погулять.",
                    "Давай в 16:30 у входа в парк. До озера минут сорок, ещё успеем погулять. ☕",
                ]
                .iter()
                .enumerate()
                {
                    m.text = (*body).to_owned();
                    m.edit_time = Some(m.time + 34 + 42 * n as i64);
                    self.event(
                        Wire::Edited(Box::new(m.clone())),
                        &Context::default(),
                        prefs,
                    );
                }
                self.sheet = Sheet::Revisions(START, id);
            }
            "emoji-input" => {
                self.draft.text = "Поедем в парк? :скейт".to_owned();
                self.focus_composer = true;
            }
            "large-emoji" | "small-emoji" => {
                prefs.large_emoji = o.scene == "large-emoji";
                let h = self.histories.get_mut(&START).unwrap();
                let last = h.last_remote().map_or(0, |m| m.id);
                for (n, s) in [
                    "😀 Привет! Как настроение?",
                    "🥹",
                    "👍🏽🔥",
                    "🫶🏻👨‍👩‍👧‍👦🇰🇿",
                    "Прекрасно! 😎",
                ]
                .iter()
                .enumerate()
                {
                    let outgoing = n % 2 == 1;
                    h.upsert(Message {
                        chat: START,
                        sender: if outgoing { self.me } else { START },
                        outgoing,
                        id: last + n as i32 + 1,
                        time: chrono::Utc::now().timestamp(),
                        text: (*s).to_owned(),
                        ..Default::default()
                    });
                }
                self.viewport.to_end = true;
            }
            "quick-search" => {
                self.focus_search = true;
                self.sidebar_search = "fkbcf".into();
                self.list_dirty = true;
                if o.size.is_some_and(|s| s[0] < 740.) {
                    self.active = None;
                }
            }
            "settings" | "motion" | "privacy" | "accounts" | "filters" | "chat_settings"
            | "about" => {
                self.settings_page = match o.scene.as_str() {
                    "motion" => SettingsPage::Motion,
                    "privacy" => SettingsPage::Privacy,
                    "accounts" => SettingsPage::Profiles,
                    "filters" => SettingsPage::Filters,
                    "chat_settings" => SettingsPage::Chat,
                    "about" => SettingsPage::About,
                    _ => SettingsPage::Appearance,
                };
                self.sheet = Sheet::Settings;
            }
            "examples" => self.sheet = Sheet::Examples,
            "deleted-settings" => {
                self.local.copies.enabled = true;
                self.jump_setting(SettingsPage::Privacy, "Непрозрачность копий")
            }
            "peek-settings" => self.jump_setting(SettingsPage::Motion, "Быстрый просмотр"),
            "peek-photo" | "peek-round" | "peek-gif" | "peek-sticker" | "peek-reaction"
            | "peek-album" => {
                prefs.peek = crate::settings::PeekMode::Hold;
                prefs.peek_react = true;
                prefs.hover_clips = false;
                prefs.play_gifs = true;
                prefs.play_rounds = true;
                if let Some(h) = self.histories.get_mut(&START)
                    && let Some(id) = h.latest().map(|v| v.id)
                {
                    let album = o.scene == "peek-album";
                    for n in 0..if album { 5 } else { 1 } {
                        h.update(id - n, |m| {
                            m.text.clear();
                            m.entities = Box::default();
                            m.reply = None;
                            m.reactions = Box::default();
                            m.outgoing = false;
                            m.meta.album = album.then_some(720);
                            m.media = match o.scene.as_str() {
                                "peek-round" => Media {
                                    object_id: 8803,
                                    kind: MediaKind::Round,
                                    resolution: [512, 512],
                                    size: FLIGHT.len(),
                                    seconds: Some(3),
                                    ..Default::default()
                                },
                                "peek-gif" => Media {
                                    object_id: 8801,
                                    kind: MediaKind::Animation,
                                    resolution: [432, 244],
                                    size: DEMO_CLIP.len(),
                                    seconds: Some(3),
                                    ..Default::default()
                                },
                                "peek-sticker" => Media {
                                    kind: MediaKind::Sticker,
                                    sample_sticker: Some(3),
                                    resolution: [512, 512],
                                    ..Default::default()
                                },
                                _ => Media {
                                    kind: MediaKind::Photo,
                                    resolution: [640, 400],
                                    ..Default::default()
                                },
                            }
                            .into();
                            if m.media.kind == MediaKind::Round {
                                m.attention.playback = true
                            }
                        });
                    }
                    if o.capture.is_some() {
                        self.viewport.sample_peek(
                            if album { id - 2 } else { id },
                            o.scene == "peek-reaction",
                        )
                    }
                }
            }
            "buttons" => self.settings(SettingsPage::Buttons),
            "menu-settings" => self.jump_setting(SettingsPage::Buttons, "Снимок сообщения"),
            "all-buttons" => {
                for (_, on) in &mut prefs.buttons.shortcuts {
                    *on = true;
                }
                prefs.buttons.microphone = false;
            }
            "settings-search" => {
                self.settings(SettingsPage::Appearance);
                self.find_setting("кнопка");
            }
            "video-link" => self.open_link("https://t.me/c/401/88?t=6m38s".to_owned()),
            "avatars" | "avatars-rail" | "avatars-search" | "avatars-private" => {
                prefs.avatars_only = true;
                prefs.streamer = o.scene == "avatars-private";
                prefs.buttons.rail = o.scene == "avatars-rail";
                if o.scene == "avatars-search" {
                    self.start_dialog_search();
                }
            }
            "timecodes" => self.jump(104, 88),
            "resume" | "long-video" | "chapters" | "mini-chapters" => {
                self.select(104);
                if o.scene == "resume" {
                    self.playback_enabled(true);
                    self.seed_resume(104, 88, 398_000);
                }
                self.watch(104, 88);
                if let Some(m) = self.movie.as_mut() {
                    if o.capture.is_some() && o.scene.ends_with("chapters") {
                        m.demo_player("chapters");
                    }
                    if o.scene == "mini-chapters" {
                        m.demo_player("mini-player");
                    }
                }
            }
            "resume-settings" => {
                self.playback_enabled(true);
                self.jump_setting(SettingsPage::Chat, "Запоминать позицию");
            }
            "emoji-settings" => self.jump_setting(SettingsPage::Chat, "Стиль эмодзи"),
            "player-settings" => self.jump_setting(SettingsPage::Chat, "Скорость музыки"),
            "settings-found" => self.jump_setting(SettingsPage::Chat, "Двойной щелчок"),
            "outbox" => {
                for (chat, s) in [
                    (101, "Раньше десяти вряд ли успею. Давай у входа в парк?"),
                    (
                        -201,
                        "Оставил пару заметок по макету. Посмотрите, пожалуйста.",
                    ),
                    (103, "Скину фотографии вечером."),
                ] {
                    let mut d = Draft {
                        text: s.to_string(),
                        ..Default::default()
                    };
                    d.prepare_delivery(chat, false, true);
                    self.local.outbox.push(d.delivery.unwrap());
                }
                self.sheet = Sheet::Outbox;
            }
            "suggest" => {
                self.select(-201);
                self.draft.text = "Кто поедет в субботу? @ал".into();
            }
            "commands" => {
                self.select(109);
                self.draft.text = "/".into();
            }
            "tags" => {
                let msg = Message {
                    chat: START,
                    id: 541,
                    sender: START,
                    author: "Алиса Соколова".into(),
                    time: chrono::Utc::now().timestamp(),
                    text: "Сохранила подборку для поездки #путешествия #природа #походы".into(),
                    ..Default::default()
                };
                self.histories.entry(START).or_default().upsert(msg);
                self.draft.text = "Скину свои снимки завтра #п".into();
                self.focus_composer = true;
            }
            "unread" => {
                if let Some(chat) = self.chats.get_mut(&START) {
                    chat.read_in = 525;
                    chat.unread = 8;
                    chat.last_id = 540;
                }
                self.viewport.start_unread = true;
            }
            "calendar" => self.open_calendar(START),
            "mountains" | "tides" | "style-room" | "iris" => {
                prefs.palette = if o.scene == "iris" {
                    Palette::Iris
                } else {
                    Palette::Pine
                };
                prefs.accent = if o.scene == "iris" { 1 } else { 2 };
                prefs.strength = 72;
                prefs.background = if o.scene == "tides" {
                    Background::Tides
                } else {
                    Background::Mountains
                };
                if o.scene == "style-room" {
                    self.style_room(START, prefs);
                }
                if o.scene == "iris" {
                    self.settings(SettingsPage::Appearance);
                }
            }
            "requests" => self.open_access(-201, true),
            "links" => self.open_access(-201, false),
            "new-link" => self.new_invite_link(-201),
            "story-create" | "story-confirm" => self.new_story_editor(),
            "stories" | "story" | "story-video" => {
                self.sample_feed(o.scene.as_str());
                if o.size.is_some_and(|s| s[0] < 740.) {
                    self.active = None;
                }
            }
            "portraits" => self.open_portraits(START),
            "link-draft" => {
                self.draft.text = "Вот карта парка https://example.org/map".into();
                self.draft.web_choice = Some(Box::new(PreviewChoice {
                    url: "https://example.org/map".into(),
                    above: true,
                    size: WebSize::Small,
                }));
            }
            "link-picker" | "link-loaded" => {
                self.draft.text="В субботу пройдём по этому маршруту?\nhttps://example.org/map\nhttps://example.org/lake".into();
                self.open_link_options(prefs);
                if o.scene == "link-loaded" {
                    self.move_link(1);
                    self.fetch_link(prefs);
                }
            }
            "web" | "web-small" | "web-hidden" => {
                prefs.streamer = o.scene == "web-hidden";
                if let Some(h) = self.histories.get_mut(&START) {
                    for (id, above) in [(539, true), (540, false)] {
                        h.update(id, |m| {
                            let size = if o.scene == "web-small" {
                                WebSize::Small
                            } else {
                                WebSize::Auto
                            };
                            let url = if above {
                                "https://example.org/map"
                            } else {
                                "https://example.org/lake"
                            };
                            m.outgoing = above;
                            m.text = if above {
                                "Вот карта парка".into()
                            } else {
                                "А как тебе этот маршрут?".into()
                            };
                            m.reply = None;
                            m.entities = Box::default();
                            m.reactions = Box::default();
                            m.edit_time = None;
                            m.media = web::sample(url, size, above).into();
                        });
                    }
                    if let Some(m) = h.latest()
                        && let Some(chat) = self.chats.get_mut(&START)
                    {
                        chat.apply_preview(m);
                    }
                }
            }
            "mosaic" => {
                if let Some(history) = self.histories.get_mut(&START) {
                    for id in 535..=539 {
                        history.update(id, |m| {
                            m.meta.album = Some(20261217);
                            m.reply = None;
                            m.meta.reply_extra = None;
                            m.outgoing = false;
                            m.author = "Алиса Соколова".into();
                            m.sender = START;
                            m.text = if id == 535 {
                                "Один маршрут в разное время года".into()
                            } else {
                                String::new()
                            };
                            m.reactions = Box::default();
                            m.edit_time = None;
                            m.media = Media {
                                kind: MediaKind::Photo,
                                spoiler: id == 538,
                                resolution: [720, 360],
                                ..Default::default()
                            }
                            .into();
                        });
                    }
                }
            }
            "snapshot" => self.begin_shot(START, vec![534, 535, 536], prefs),
            "format" => {
                self.draft.text = "В субботу встречаемся у парка. Маршрут уже готов.".into();
                let a = self.draft.text.find("встречаемся").unwrap();
                let b = self.draft.text.find("Маршрут").unwrap();
                let _ = self.draft.format_range(0..a - 1, Some(EntityType::Bold));
                let _ = self.draft.format_range(
                    b..b + "Маршрут".len(),
                    Some(EntityType::Link("https://example.org".into())),
                );
                self.editor.select_demo = true;
                self.focus_composer = true;
            }
            "mute" => self.sheet = Sheet::Mute(START),
            "saved-tags" | "saved-tag-edit" | "saved-tag-filter" => {
                self.sample_saved_tags(&o.scene, prefs)
            }
            "saved-sources" => {
                self.select(self.me);
                self.open_saved_browser(prefs);
            }
            "saved-results" => {
                self.select(self.me);
                self.browse_source(-201, "Студия Север".into());
            }
            "topic-mute" => self.sample_topic_mute(),
            "drafts" => {
                self.local.cloud_drafts = true;
                self.draft.text =
                    "Суббота подходит. Могу приехать к десяти, захвачу кофе и термос.".into();
                self.synchronizer.demo.insert(
                    START,
                    CloudText {
                        text: "Суббота подходит. Встретимся у входа в парк в 10:30?".into(),
                        ..Default::default()
                    },
                );
                self.sheet = Sheet::Drafts(START);
            }
            "forward" => {
                self.begin_forward(START, vec![534, 535], false);
                self.forwarding.to = Some(103);
            }
            "profile" => self.edit_personal(),
            "crop" => self.edit_photo(self.me),
            "timer" => self.edit_timer(START, 86400),
            "rules" => self.open_privacy(None),
            "lastseen" => self.open_privacy(Some(PrivacyKey::LastSeen)),
            "blocked" => self.open_blocked(0),
            "cloud" => self.edit_cloud(Some(2)),
            "contacts" => self.sheet = Sheet::Contacts,
            "call-video"
            | "call-video-confirm"
            | "call-video-incoming"
            | "call-video-off"
            | "call-video-bar" => self.demo_call(&o.scene, prefs),
            "voice-confirm" | "voice-incoming" | "voice-live" | "voice-bar" | "voice-muted" => {
                self.demo_call(&o.scene, prefs)
            }
            "calls" | "missed" | "peer-calls" => self.sample_calls(&o.scene),
            "invite" => self.open_link("https://t.me/+Demo_Invite".into()),
            "create" => self.begin_create(false),
            "community" => {
                self.select(-201);
                self.open_side(Side::Info);
            }
            "join" => {
                let id = -1000000000401;
                self.chats.get_mut(&id).unwrap().left = true;
                self.select(id);
            }
            "directory" | "people" => {
                self.sidebar_search = if o.scene == "people" {
                    "а"
                } else {
                    "кофе"
                }
                .into();
                self.open_directory(o.scene == "people");
                self.directory.start_now();
            }
            "transfers" => {
                self.demo_downloads();
                self.sheet = Sheet::Transfers;
            }
            "shortcuts" => self.sheet = Sheet::Shortcuts,
            "shortcuts-capture" | "shortcuts-conflict" => {
                self.sheet = Sheet::Shortcuts;
                self.tools.key_editor.demo(o.scene == "shortcuts-conflict");
            }
            "shortcuts-changed" => {
                self.sheet = Sheet::Shortcuts;
                let _ =
                    prefs
                        .hotkeys
                        .assign(Hotkey::Smooth, Some(Hotkey::Theme.default_chord()), true);
                let _ = prefs.hotkeys.assign(Hotkey::Streamer, None, false);
            }
            "translation-bench" if o.bench.is_some() => self.benchmark_translation(prefs),
            "translation-options"
            | "translation-exclusions"
            | "translation-auto"
            | "translation-offer"
            | "translation-confirm"
            | "translation-error" => self.automatic_scene(&o.scene, prefs),
            "translation"
            | "translation-picker"
            | "translation-kk"
            | "translation-spoiler"
            | "translation-inline" => self.translation_scene(o.scene.as_str(), prefs),
            "profiles" | "profiles-six" | "profiles-quiet" => {
                if o.scene == "profiles-six" {
                    self.accounts.example_all()
                }
                if o.scene == "profiles-quiet" {
                    prefs.streamer = true;
                }
                self.open_profiles()
            }
            "info" => self.open_side(Side::Info),
            "look" => {
                self.select(-201);
                self.open_side(Side::Search);
                self.find.from = Some(101);
                self.perform_find(false);
            }
            "search" => {
                self.open_side(Side::Search);
                self.find.query = "погода".into();
                self.perform_find(false);
            }
            "quote" => {
                self.draft.reply = Some(537);
                self.draft.quote = Some(std::sync::Arc::new(Quotation {
                    text: "в 15:30".into(),
                    offset: 6,
                }));
                self.draft.text = "В это время удобно!".into();
            }
            "compose" => {
                self.draft.text = "Хорошо, буду ждать!".into();
                self.draft.reply = Some(540);
            }
            "quiz" | "quiz-results" | "quiz-form" | "poll-settings" | "open-vote" => {
                self.preview_quiz(&o.scene)
            }
            "effects" | "effect-draft" => self.preview_effects(prefs, o.scene == "effects"),
            "reaction-admin" | "reaction-review" => {
                self.select(-201);
                self.preview_reaction_rules(prefs, o.scene == "reaction-review");
            }
            "emoji-status" | "status-gift" => self.preview_status(prefs, o.scene == "status-gift"),
            "badges" | "badges-off" => {
                prefs.show_status_emoji = o.scene == "badges";
                for (id, doc) in [(START, 4009), (102, 0), (103, 4004), (106, 4001)] {
                    if let Some(c) = self.chats.get_mut(&id) {
                        c.premium = true;
                        c.emoji_status = (doc != 0).then_some(StatusEmoji {
                            doc,
                            ..Default::default()
                        });
                    }
                }
                if let Some(c) = self.chats.get_mut(&-202) {
                    c.title = "Копия канала".into();
                    c.warning = Some(PeerWarning::Fake);
                }
                self.open_side(Side::Info);
            }
            "deleted-filter" | "deleted-pages" | "deleted-results" | "deleted-matches" => {
                let searching = matches!(o.scene.as_str(), "deleted-results" | "deleted-matches");
                self.local.copies.enabled = true;
                self.local.copies.media = true;
                if let Some(h) = self.histories.get_mut(&START)
                    && let Some(last) = h.last_remote().map(|v| v.id)
                    && let Some(source) = h.get(last - 3).cloned()
                {
                    let mut ids = Vec::new();
                    for (index, (kind, body)) in [
                        (MediaKind::Photo, "Озеро после заката"),
                        (MediaKind::Voice, ""),
                        (MediaKind::None, "Позвони, когда будешь рядом"),
                        (MediaKind::Photo, "Вечером на набережной"),
                        (MediaKind::Animation, ""),
                        (MediaKind::Video, "Прогулка на катере"),
                        (MediaKind::Photo, "Вид с вершины"),
                        (MediaKind::File, "Маршрут на выходные"),
                        (MediaKind::Photo, "Утренний туман"),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let body = match (searching, index) {
                            (true, 0) => "Фотосъёмка у воды после заката",
                            (true, 2) => "Площадка для съёмки свободна с девяти",
                            (true, 5) => "Прогуляемся по озеру после съёмки?",
                            (true, 8) => {
                                "Съёмка на озере в 17:30. 📷\n\nСначала снимем мост с берега. До съёмки успеем заехать за штативом.\n\nПосле съёмки встретимся у кафе."
                            }
                            _ => body,
                        };
                        let id = last - 9 + index as i32;
                        ids.push(id);
                        h.upsert(Message {
                            chat: START,
                            id,
                            sender: source.sender,
                            author: source.author.clone(),
                            edit_time: h.get(id).and_then(|m| m.edit_time),
                            time: source.time - (last - id) as i64 * 211,
                            text: body.into(),
                            media: Media {
                                kind,
                                ..Default::default()
                            }
                            .into(),
                            ..Default::default()
                        });
                    }
                    self.event(Wire::Deleted(Some(START), ids), &Context::default(), prefs);
                    if searching {
                        self.copy_browser.demo_query(START, "съемк");
                    } else {
                        self.copy_browser.demo_photos(START);
                    }
                    self.sheet = Sheet::Copies(
                        Some(START),
                        match o.scene.as_str() {
                            "deleted-pages" => Some(last - 3),
                            "deleted-matches" => Some(last - 1),
                            _ => None,
                        },
                    );
                }
            }
            "deleted-album" | "deleted-album-still" | "deleted-album-middle" => {
                self.local.copies.enabled = true;
                self.local.copies.media = true;
                if let Some(h) = self.histories.get_mut(&START)
                    && let Some(last) = h.last_remote().map(|v| v.id)
                    && let Some(source) = h.get(last - 3).cloned()
                {
                    let photos = vec![
                        (last - 3, 0, [660, 360]),
                        (last - 2, 2, [480, 360]),
                        (last - 1, 3, [380, 360]),
                    ];
                    for &(id, _, resolution) in &photos {
                        let msg = Message {
                            chat: START,
                            id,
                            sender: source.sender,
                            author: source.author.clone(),
                            edit_time: h.get(id).and_then(|m| m.edit_time),
                            time: source.time,
                            text: if id == last - 2 {
                                "Три дня у озера".into()
                            } else {
                                String::new()
                            },
                            media: Media {
                                kind: MediaKind::Photo,
                                resolution,
                                ..Default::default()
                            }
                            .into(),
                            meta: MessageFields {
                                album: Some(734),
                                ..Default::default()
                            }
                            .into(),
                            ..Default::default()
                        };
                        h.upsert(msg);
                    }
                    self.demo_deletion = Some(Deletion {
                        ids: if o.scene == "deleted-album-middle" {
                            vec![last - 2]
                        } else {
                            vec![last - 1, last - 3, last - 2]
                        },
                        photos,
                        due: (o.scene == "deleted-album-still").then_some(-1.),
                    });
                }
            }
            "deleted-media" | "deleted-media-still" => {
                let last = self.histories[&START].last_remote().map_or(0, |m| m.id);
                self.local.copies.enabled = true;
                self.local.copies.media = true;
                if let Some(h) = self.histories.get_mut(&START) {
                    for (id, kind, body) in [
                        (last - 3, MediaKind::Photo, "Вот отсюда видно весь берег"),
                        (last - 1, MediaKind::Voice, ""),
                    ] {
                        if let Some(mut m) = h.get(id).cloned() {
                            m.text = body.into();
                            m.media = Media {
                                kind,
                                resolution: [720, 360],
                                seconds: (id == last - 1).then_some(8),
                                ..Default::default()
                            }
                            .into();
                            // Keep the existing edit timestamp. History rejects older samples.
                            m.entities = Default::default();
                            h.upsert(m);
                        }
                    }
                }
                self.demo_deletion = Some(Deletion {
                    ids: vec![last - 3, last - 1],
                    photos: vec![(last - 3, 2, [720, 360])],
                    due: (o.scene == "deleted-media-still").then_some(-1.),
                });
            }
            "deleted" | "deleted-live" | "deleted-replies" | "deleted-list" | "deleted-detail"
            | "deleted-bench" | "deleted-stress" | "deleted-flood" => {
                let last = self.histories[&START].last_remote().map_or(0, |m| m.id);
                self.local.copies.enabled = true;
                let ids = if matches!(
                    o.scene.as_str(),
                    "deleted-bench" | "deleted-stress" | "deleted-flood"
                ) {
                    (1..=1000).step_by(2).chain([last - 1, last - 3]).collect()
                } else {
                    vec![last - 1, last - 3]
                };
                if matches!(
                    o.scene.as_str(),
                    "deleted" | "deleted-live" | "deleted-replies" | "deleted-detail"
                ) && let Some(h) = self.histories.get_mut(&START)
                    && let Some(mut m) = h.get(last - 3).cloned()
                {
                    let mut spans = m.entities.into_vec();
                    for (word, kind) in
                        [("15:30", EntityType::Bold), ("кофейни", EntityType::Italic)]
                    {
                        if let Some(start) = m.text.find(word) {
                            spans.push(Entity {
                                start,
                                end: start + word.len(),
                                kind,
                            });
                        }
                    }
                    m.entities = spans.into_boxed_slice();
                    h.upsert(m);
                }
                if o.scene == "deleted-replies"
                    && let Some(h) = self.histories.get_mut(&START)
                {
                    for (id, parent) in [(last - 3, last - 4), (last - 1, last - 3)] {
                        if let Some(mut m) = h.get(id).cloned() {
                            m.reply = Some(parent);
                            h.upsert(m);
                        }
                    }
                }
                if o.scene == "deleted-live" {
                    self.demo_deletion = Some(Deletion {
                        ids,
                        due: None,
                        photos: Vec::new(),
                    });
                } else {
                    self.event(Wire::Deleted(Some(START), ids), &Context::default(), prefs);
                }
                if o.scene == "deleted-list" || o.scene == "deleted-detail" {
                    self.sheet = Sheet::Copies(
                        Some(START),
                        (o.scene == "deleted-detail").then_some(last - 3),
                    );
                }
            }
            "emoji" | "quick-stickers" | "quick-packs" | "quick-gifs" | "quick-gif-search"
            | "quick-emoji-search" | "quick-tones" | "quick-two-tones" | "hold-sticker"
            | "hold-gif" | "dock-stickers" | "dock-emoji" | "dock-gifs" => {
                self.picker_scene(&o.scene, prefs)
            }
            "reaction-sets" | "reaction-custom" | "reaction-recent" | "reaction-top"
            | "reaction-menu" | "reaction-limit" => self.preview_reactions(&o.scene, prefs),
            "receipts" | "reactions" | "voters" => self.preview_activity(&o.scene, prefs),
            "accents" | "profile-color" | "color-confirm" | "colored" | "color-name"
            | "color-group" => self.sample_accent(prefs, &o.scene),
            "papers" | "papers-confirm" | "papers-color" | "papers-photo" | "papers-pattern"
            | "papers-service" | "papered" | "papers-bench" => self.preview_paper(&o.scene, prefs),
            "themes" | "themes-confirm" | "themed" | "themes-bench" => {
                self.preview_theme(&o.scene, prefs)
            }
            "custom-pack" => self.open_shelf(crate::telegram::Shelf::Pack("paperemoji".into())),
            "manage-packs" | "archived-packs" | "order-packs" | "popular-packs" => {
                self.preview_packs(&o.scene, prefs)
            }
            "message-sets" => self.open_shelf(crate::telegram::Shelf::EmojiSources(vec![
                5001, 5002, 5003, 5004, 5005, 5006, 5007, 6001, 6004, 6101, 6102, 6104,
            ])),
            "message-set" => {
                self.open_shelf(crate::telegram::Shelf::EmojiSources(vec![5002, 5005, 5006]))
            }
            "emoji-sets" => self.open_shelf(crate::telegram::Shelf::Emoji),
            "inline-draft" => {
                self.draft.text = "Договорились 😊 До встречи 🪐".into();
                for (icon, id) in [("😊", 5001), ("🪐", 4001)] {
                    let start = self.draft.text.find(icon).unwrap();
                    self.draft.entities.push(Entity {
                        start,
                        end: start + icon.len(),
                        kind: EntityType::CustomEmoji(id),
                    });
                }
                self.focus_composer = true;
            }
            "gif-search" | "gif-category" | "my-gifs" => {
                use crate::telegram::{GifQuery, Shelf};
                let tab = match o.scene.as_str() {
                    "my-gifs" => Shelf::SavedGifs,
                    "gif-category" => Shelf::FindGifs(GifQuery {
                        query: "💗".into(),
                        category: Some(5003),
                        offset: String::new(),
                    }),
                    _ => Shelf::FindGifs(GifQuery {
                        query: "радость".into(),
                        ..Default::default()
                    }),
                };
                self.open_shelf(tab);
            }
            "sticker-hints" | "sticker-no-match" => {
                self.draft.text = if o.scene == "sticker-hints" {
                    "😊"
                } else {
                    "👩🏽‍💻"
                }
                .into();
                self.focus_composer = true;
            }
            "stickers" => self.open_shelf(crate::telegram::Shelf::Recent),
            "typography" | "typography-max" | "type-chat-max" | "font-picker" | "code-font"
            | "font-bench" | "type-chat" => self.demo_type(&o.scene, prefs),
            "room"
            | "room-create"
            | "room-later"
            | "room-new"
            | "room-preview"
            | "room-rename"
            | "room-end"
            | "room-scheduled"
            | "room-stream"
            | "room-reminder"
            | "room-choose"
            | "room-live"
            | "room-bar"
            | "room-listening"
            | "room-record"
            | "room-grid"
            | "room-focus"
            | "room-camera"
            | "room-camera-confirm"
            | "room-camera-bar"
            | "broadcast"
            | "broadcast-join"
            | "broadcast-info"
            | "broadcast-chat"
            | "broadcast-overlay"
            | "room-chat"
            | "broadcast-bar"
            | "room-camera-grid"
            | "room-share"
            | "room-share-bar"
            | "room-share-confirm" => self.demo_room(&o.scene),
            "group-sets" | "group-emoji" | "group-set-apply" | "group-set-remove"
            | "group-set-use" | "group-set-level" => self.demo_group_editor(&o.scene, prefs),
            "glyphs" | "glyphs-static" | "glyphs-bench" => self.demo_glyphs(&o.scene, prefs),
            "round-setup" | "round-review" => {
                self.open_round(START, prefs);
                if o.scene == "round-review" {
                    self.demo_round();
                }
            }
            "round" | "round-view" | "autoplay" | "clips-bench" => {
                let clips = matches!(o.scene.as_str(), "autoplay" | "clips-bench");
                if clips {
                    prefs.play_rounds = true;
                    prefs.play_gifs = true;
                    prefs.play_videos = true;
                    prefs.hover_clips = false;
                }
                if let Some(h) = self.histories.get_mut(&START) {
                    let id = h.last_remote().map_or(1, |m| m.id + 1);
                    if clips {
                        let count = if o.scene == "autoplay" { 1 } else { 240 };
                        for n in 0..count {
                            h.update(id - 1 - 2 * n, |m| {
                                m.reply = None;
                                m.reactions = Box::default();
                                m.text.clear();
                                m.outgoing = n % 2 == 0;
                                m.media = if n % 2 == 0 {
                                    Media {
                                        kind: MediaKind::Animation,
                                        seconds: Some(3),
                                        size: DEMO_CLIP.len(),
                                        resolution: [432, 244],
                                        object_id: 8801,
                                        ..Default::default()
                                    }
                                } else {
                                    Media {
                                        kind: MediaKind::Video,
                                        seconds: Some(3),
                                        size: FLIGHT.len(),
                                        resolution: [512, 512],
                                        object_id: 8802,
                                        ..Default::default()
                                    }
                                }
                                .into();
                            });
                        }
                    }
                    h.upsert(Message {
                        chat: START,
                        id,
                        sender: START,
                        author: "Алиса Соколова".into(),
                        time: chrono::Utc::now().timestamp(),
                        media: Media {
                            kind: MediaKind::Round,
                            object_id: 8803,
                            size: FLIGHT.len(),
                            seconds: Some(3),
                            resolution: [512, 512],
                            ..Default::default()
                        }
                        .into(),
                        attention: Attention {
                            playback: true,
                            ..Default::default()
                        },
                        ..Default::default()
                    });
                    if let Some(chat) = self.chats.get_mut(&START)
                        && let Some(m) = h.get(id)
                    {
                        chat.apply_preview(m);
                    }
                    if o.scene == "round-view" {
                        self.watch(START, id);
                        if let Some(m) = &mut self.movie {
                            m.quiet_preview();
                        }
                    }
                }
            }
            "orbit-bench" | "ribbon-bench" => {
                let ribbon = o.scene == "ribbon-bench";
                if let Some(h) = self.histories.get_mut(&START) {
                    let last = h.last_remote().map_or(0, |v| v.id);
                    for i in 0..320 {
                        h.update(last - i * 2, |m| {
                            m.text.clear();
                            m.reply = None;
                            m.reactions = Box::default();
                            m.outgoing = i % 2 == 0;
                            m.media = Media {
                                kind: MediaKind::Sticker,
                                sample_sticker: Some(if ribbon { 23 } else { 24 }),
                                object_id: if ribbon { 31 } else { 24 } + (i % 5) as i64,
                                animated_sticker: true,
                                ..Default::default()
                            }
                            .into();
                        });
                    }
                }
            }
            "sticker-chat" | "orbit" | "orbit-static" | "ribbon" | "ribbon-static" => {
                if o.scene.ends_with("-static") {
                    prefs.animate_stickers = false;
                }
                self.request(Request::SendSticker {
                    web_nonce: None,
                    chat: START,
                    doc: if o.scene.starts_with("orbit") {
                        24
                    } else if o.scene.starts_with("ribbon") {
                        23
                    } else {
                        3
                    },
                    reply: ReplyTarget::default(),
                    silent: false,
                });
            }
            "streamer" => prefs.streamer = true,
            "replies" | "replies-compact" | "replies-classic" | "replies-settings" => {
                self.sample_replies(prefs, &o.scene)
            }
            "cross-reply" | "cross-pick" => self.sample_external(prefs, &o.scene),
            "group" => self.select(-201),
            "countdown" => self.demo_slow(),
            "permissions" | "slow-mode" => {
                self.select(-201);
                self.open_policy(-201, o.scene == "slow-mode");
            }
            "admin-rights" | "user-rights" | "remove-member" | "member-card" => {
                self.role_scene(&o.scene)
            }
            "members" | "admins" | "restricted" => {
                self.select(-201);
                self.side = Side::Members;
                self.start_roster(match o.scene.as_str() {
                    "admins" => MemberGroup::Admins,
                    "restricted" => MemberGroup::Restricted,
                    _ => MemberGroup::All,
                });
            }
            "channel" => self.select(CITY),
            "thread" => {
                self.select(CITY);
                self.open_discussion(CITY, 90);
            }
            "topic-new" | "topic-general" | "topic-edit" | "topic-confirm" | "topic-icons"
            | "topic-icon-confirm" => self.sample_topic_editor(&o.scene, prefs),
            "forum-link" => {
                self.select(-201);
                self.open_message_topic(-201, 88, prefs);
            }
            "forum-quick" => {
                let Reply::Forum { topics, .. } = self.forum.demo_topics(-201, "") else {
                    unreachable!()
                };
                for v in topics.iter().rev() {
                    self.forum.observe(-201, v);
                }
                self.start_dialog_search();
                self.sidebar_search = "#".to_owned();
                self.search_dialogs();
            }
            "forum-list" | "forum-thread" | "forum-compact" | "forum-unread" | "forum-find"
            | "deleted-topic" => {
                if o.scene == "forum-compact" {
                    prefs.topic_width = Some(254.);
                    prefs.row_height = 62.;
                }
                self.open_dialog(-201);
                if matches!(
                    o.scene.as_str(),
                    "forum-thread" | "forum-compact" | "deleted-topic"
                ) {
                    let Reply::Forum { topics, .. } = self.forum.demo_topics(-201, "") else {
                        unreachable!()
                    };
                    self.show_thread(-201, None, -201, topics[1].clone());
                    if o.scene == "deleted-topic" {
                        self.local.copies.enabled = true;
                        for (id, topic, sender, author, body) in [
                            (
                                815,
                                84,
                                102,
                                "Лев",
                                "Нашёл два билета на субботу, кому нужны?",
                            ),
                            (819, 41, 103, "Мира", "Обновила обложку для печати."),
                            (823, 84, 103, "Мира", "Сбор у северного входа в 11:30."),
                            (835, 1, 101, "Алиса", "В какой теме обсуждаем расписание?"),
                            (
                                842,
                                84,
                                101,
                                "Алиса",
                                "Схему выставочного зала добавлю вечером.",
                            ),
                        ] {
                            let now = chrono::Utc::now().timestamp();
                            let removed = now - 450 - i64::from(842 - id) * 130;
                            self.local.copies.record(CopyText {
                                chat: -201,
                                id,
                                topic: Some(topic),
                                sender,
                                author: author.into(),
                                body: body.into(),
                                time: removed - 92,
                                marks: Vec::new(),
                                reply_to: None,
                                attachment: None,
                                image_aspect: None,
                                caption_above: false,
                                fade_started: None,
                                tile_order: None,
                                removed,
                            });
                        }
                        self.sheet = Sheet::Copies(Some(-201), None);
                    }
                } else if o.scene == "forum-unread" {
                    self.demo_unread_topics()
                } else if o.scene == "forum-list" {
                    self.local
                        .thread_drafts
                        .insert("-201:41".into(), "Покажу новый вариант".into());
                } else if o.scene == "forum-find" {
                    self.demo_topic_find(-201)
                }
            }
            "topics" => {
                self.select(-201);
                self.reset_topics(-201);
            }
            "media-album"
            | "media-spoiler"
            | "media-caption"
            | "media-caption-below"
            | "media-edit" => {
                let movie = Upload::disk("Рассвет над озером.mp4".into());
                let _ = self.io_tx.send(LocalEvent::Thumbnail(
                    movie.id,
                    attachments::Preview {
                        movie: Some(crate::video::mp4::Details {
                            size: [1920, 1080],
                            duration_ms: 18600,
                            codec: "h264",
                            audio: true,
                            streamable: true,
                        }),
                        image: Some(pictures::landscape(2)),
                    },
                ));
                self.draft.files.push(movie);
                for (i, label) in [(0, "Горная тропа.png"), (3, "Сумерки.png")] {
                    let mut item = Upload::clipboard(std::sync::Arc::new(pictures::landscape(i)));
                    item.name = label.into();
                    let _ = self.io_tx.send(LocalEvent::Thumbnail(
                        item.id,
                        attachments::Preview {
                            image: item.paste.as_deref().cloned(),
                            movie: None,
                        },
                    ));
                    self.draft.files.push(item);
                }
                self.draft.text = "Выходные у озера".into();
                self.draft.spoiler = o.scene == "media-spoiler";
                self.draft.caption_above = o.scene != "media-caption-below";
                if o.scene.starts_with("media-caption") {
                    self.send(prefs);
                } else if o.scene == "media-edit" {
                    if let Some(h) = self.histories.get_mut(&START) {
                        let m = Message {
                            id: 541,
                            chat: START,
                            sender: self.me,
                            outgoing: true,
                            time: chrono::Utc::now().timestamp(),
                            text: "Выходные у озера".into(),
                            media: Media {
                                kind: MediaKind::Photo,
                                caption_above: true,
                                resolution: [720, 360],
                                ..Default::default()
                            }
                            .into(),
                            ..Default::default()
                        };
                        self.draft = Draft {
                            edit: Some(m.id),
                            caption_above: true,
                            text: m.text.clone(),
                            caption_target: CaptionTarget::of(&m).map(Box::new),
                            no_preview: true,
                            ..Default::default()
                        };
                        h.upsert(m);
                    }
                } else {
                    self.sheet = Sheet::Attachments;
                }
            }
            "photo-crop" => {
                let mut file =
                    Upload::clipboard(std::sync::Arc::new(pictures::landscape_at(1, 1560, 960)));
                file.name = "Озеро.png".into();
                self.sheet = Sheet::AdjustPhoto(file.id);
                self.draft.files.push(file);
            }
            "album" => {
                self.draft
                    .files
                    .push(Upload::clipboard(std::sync::Arc::new(pictures::lake())));
                self.draft.files.push(Upload::disk("Маршрут.pdf".into()));
                self.sheet = Sheet::Attachments;
            }
            "poll" => self.select(-202),
            "poll-vote" => {
                self.select(-202);
                self.open_poll(-202, 90);
            }
            "poll-editor" => {
                self.select(-202);
                self.new_poll(-202);
            }
            "alerts" => {
                if let Some(h) = self.histories.get_mut(&START) {
                    for (id, target) in [
                        (242, AlertKind::Reaction),
                        (386, AlertKind::Mention),
                        (433, AlertKind::Reaction),
                        (480, AlertKind::Mention),
                        (494, AlertKind::Vote),
                    ] {
                        h.update(id, |m| match target {
                            AlertKind::Mention => {
                                m.outgoing = false;
                                m.text =
                                    "Сможешь взять с собой фотоаппарат? Я возьму термос.".into();
                                m.attention.mention = true;
                            }
                            AlertKind::Reaction => {
                                m.outgoing = true;
                                m.attention.reaction = true;
                                let mut reactions = std::mem::take(&mut m.reactions).into_vec();
                                reactions.push(Reaction {
                                    key: "❤".into(),
                                    count: 1,
                                    order: None,
                                });
                                m.reactions = reactions.into();
                            }
                            AlertKind::Vote => {
                                m.outgoing = true;
                                m.attention.vote = true;
                                m.text.clear();
                                m.media = demo_survey(
                                    &NewSurvey {
                                        question: "Какой день свободен для поездки?".into(),
                                        answers: vec!["Суббота".into(), "Воскресенье".into()],
                                        ..Default::default()
                                    },
                                    id,
                                )
                                .into();
                            }
                        });
                    }
                }
                if let Some(c) = self.chats.get_mut(&START) {
                    c.alerts = AlertCounts::new(2, 2, 1);
                }
            }
            "inline" | "inline-grid" | "inline-review" => {
                self.draft.text = if o.scene == "inline-grid" {
                    "@concerts_demo_bot афиша".into()
                } else {
                    "@concerts_demo_bot суббота".into()
                };
                self.open_inline(START, prefs);
                self.inline.demo_review = o.scene == "inline-review";
                self.run_inline(false);
            }
            "bot" => self.select(109),
            "stream" | "mini-player" | "stream-speed" | "mini-bench" => {
                if o.scene == "mini-bench" && o.bench.is_some() {
                    self.demo_history(104, 90);
                } else {
                    self.select(104);
                }
                self.watch(104, 89);
                if let Some(m) = self.movie.as_mut() {
                    m.demo_player(&o.scene);
                }
            }
            "video" => {
                self.select(104);
                self.watch(104, 90);
            }
            "playlist" => self.sample_playlist(START, prefs),
            "voice" => self.demo_voice(START),
            "voice-draft" => self.prepare_demo_note(START),
            "schedule" => {
                self.draft.text = "Давай встретимся у входа в парк. Я буду к десяти.".into();
                if let Some(c) = self.chats.get_mut(&self.me) {
                    c.premium = true;
                }
                self.schedule_dialog();
            }
            "planned" => {
                self.planner.demo.push(Message {
                    chat: START,
                    id: 27,
                    time: chrono::Utc::now().timestamp() + 7200,
                    text: "Завтра скину маршрут, давай сначала посмотрим прогноз.".into(),
                    meta: crate::model::MessageFields {
                        schedule: Some(std::sync::Arc::new(ScheduleInfo {
                            plain: true,
                            ..Default::default()
                        })),
                        ..Default::default()
                    }
                    .into(),
                    outgoing: true,
                    ..Default::default()
                });
                self.scheduled = self.planner.demo.clone();
                self.side = Side::Scheduled;
                self.edit_planned(START, 27);
            }
            "details" => self.sheet = Sheet::Details(START, 539),
            "dialogs" => self.active = None,
            _ => (),
        }
    }
    pub(super) fn demo_history(&mut self, chat: ChatId, n: usize) {
        self.demo_history_at(chat, n, 0);
    }
    fn demo_history_at(&mut self, chat: ChatId, n: usize, offset: i32) {
        if self.histories.contains_key(&chat) {
            return;
        }
        let Some(c) = self.chats.get(&chat) else {
            return;
        };
        let endtime = c.time;
        let mut messages = Vec::with_capacity(n);
        for i in 0..n {
            let last = n - i;
            let mut outgoing = if c.kind == Kind::Saved {
                true
            } else if c.kind == Kind::Channel {
                false
            } else {
                i % 2 == 1
            };
            let mut s = SAMPLE[i % SAMPLE.len()];
            let mut reply = None;
            let mut reactions = Vec::new();
            let mut media = Media::default();
            let mut edit_time = None;
            if chat == START {
                match last {
                    10 => {
                        s = "Привет! Посмотрела прогноз на субботу. Вечером должно быть ясно.";
                        outgoing = false;
                    }
                    9 => {
                        s = "Отлично! Значит, успеем к закату.";
                        outgoing = true;
                    }
                    8 => {
                        s = "Может, поедем к озеру? Я нашла там новую смотровую площадку.";
                        outgoing = false;
                    }
                    7 => {
                        s = "Посмотри, какой оттуда вид";
                        outgoing = false;
                        media = Media {
                            kind: MediaKind::Photo,
                            title: "У озера".into(),
                            ..Default::default()
                        };
                    }
                    6 => {
                        s = "Красота! Давно хотел туда выбраться.";
                        outgoing = true;
                        reactions.push(Reaction {
                            key: "❤".into(),
                            count: 1,
                            order: None,
                        });
                    }
                    5 => {
                        s = "Во сколько лучше выехать?";
                        outgoing = true;
                    }
                    4 => {
                        s = "Давай в 15:30 у кофейни. До озера минут сорок, ещё успеем погулять.";
                        outgoing = false;
                        edit_time = Some(endtime - 58);
                    }
                    3 => {
                        s = "Договорились. Возьму камеру и термос.";
                        outgoing = true;
                        reply = Some(n as i32 - 3 + offset);
                    }
                    2 => {
                        s = "Тогда с меня булочки к чаю ☕";
                        outgoing = false;
                    }
                    1 => {
                        s = "Скину точку на карте чуть позже";
                        outgoing = false;
                    }
                    _ => {}
                }
            } else if last == 1 {
                s = c.preview.strip_prefix("Вы: ").unwrap_or(&c.preview);
                outgoing = c.preview.starts_with("Вы: ") || c.kind == Kind::Saved;
            }
            let (author, sender) = if outgoing {
                (self.name.clone(), self.me)
            } else if c.kind == Kind::Group {
                let id = [101, 103, 104, 102][i % 4];
                (
                    self.chats
                        .get(&id)
                        .map(|c| c.title.clone())
                        .unwrap_or_default(),
                    id,
                )
            } else {
                (c.title.clone(), chat)
            };
            let time = endtime - ((last - 1) as i64 * 56);
            messages.push(Message {
                chat,
                id: i as i32 + 1 + offset,
                sender,
                author: author.into(),
                text: s.to_owned(),
                time,
                outgoing,
                reply,
                reactions: reactions.into(),
                media: media.into(),
                edit_time,
                views: (c.kind == Kind::Channel).then_some(1500 + i as i32),
                ..Default::default()
            });
        }
        if chat == MYSELF {
            self.saves.seed(&mut messages, self.me, &self.chats);
        }
        if chat == CITY {
            let older = [
                "Воскресная экскурсия по старому городу\n\nСобираемся на площади у фонтана. Пройдём по набережной и заглянем во двор керамической мастерской. Начало в 11:30.",
                "Пять короткометражек о городе\n\nВ пятницу во дворе библиотеки пройдёт показ фильмов местных режиссёров. После сеанса можно будет задать вопросы авторам.",
                "Фестиваль книжных магазинов\n\nВ малом зале откроют читальню, а во дворе проведут обмен книгами. Захватите издание, которое хотите передать другому читателю.",
            ];
            let size = messages.len();
            for (i, m) in messages.iter_mut().enumerate().take(size.saturating_sub(1)) {
                m.text = older[i % older.len()].into();
                m.time = endtime - (size - i - 1) as i64 * 3600;
            }
        }
        if chat == CITY
            && let Some(msg) = messages.last_mut()
        {
            msg.comments = true;
            msg.replies = Some(6);
            msg.text="Открытие выставки «На берегу»\n\nВ субботу встречаемся в городской галерее. В программе — фотографии с озера и разговор с авторами. Начало в 15:00.".into();
            msg.media = Media {
                kind: MediaKind::Photo,
                title: "У берега".into(),
                ..Default::default()
            }
            .into();
        }
        if chat == -201 && messages.len() >= 90 {
            let lines = [
                "Открытие выставки «На берегу»",
                "Кто собирается в галерею?",
                "Я за! Успею к трём.",
                "А где встречаемся?",
                "У главного входа. Там есть кафе.",
                "Тогда я приду на полчаса раньше.",
                "Отлично, до встречи!",
            ];
            for (i, text) in lines.into_iter().enumerate() {
                let m = &mut messages[83 + i];
                m.text = text.into();
                if i > 0 {
                    m.thread = Some(84);
                    m.reply = Some(if i == 4 { 87 } else { 84 });
                } else {
                    m.replies = Some(6);
                    m.author = "Культура города".into();
                    m.sender = CITY;
                    m.outgoing = false;
                }
            }
        }
        if chat == -202
            && let Some(msg) = messages.last_mut()
        {
            let form = NewSurvey {
                question: "Куда пойдём в субботу?".into(),
                answers: ["К озеру", "На вершину", "Вдоль реки"]
                    .map(str::to_owned)
                    .to_vec(),
                public: true,
                multiple: true,
                ..Default::default()
            };
            msg.text.clear();
            msg.outgoing = false;
            msg.sender = 102;
            msg.author = "Миша".into();
            msg.media = demo_survey(&form, msg.id).into();
            if let Some(poll) = msg.media.survey.as_mut() {
                let poll = std::sync::Arc::make_mut(poll);
                poll.creator = false;
                poll.total = 15;
                for (c, n) in poll.choices.iter_mut().zip([9, 4, 2]) {
                    c.votes = Some(n);
                }
            }
        }
        if matches!(chat, 104 | CITY)
            && let Some(m) = messages.iter_mut().find(|m| m.id == 88)
        {
            use crate::telegram::stream_sample::long;
            m.media = Media {
                kind: MediaKind::Video,
                object_id: long::ID,
                resolution: [512, 512],
                seconds: Some(long::MILLIS / 1000),
                size: long::SIZE,
                title: "Полёт · длинная запись".into(),
                ..Default::default()
            }
            .into();
            m.text="Полёт над озером · длинная запись\n0:00 Взлёт\n3:15 Над водой\n6:38 Вечерний свет\n10:00 Облака\n13:45 Посадка".into();
        }
        if chat == 104
            && let Some(m) = messages.iter_mut().find(|m| m.id == 89)
        {
            m.media = Media {
                kind: MediaKind::Video,
                object_id: crate::telegram::stream_sample::ID,
                resolution: [512, 512],
                seconds: Some(3),
                size: crate::telegram::stream_sample::SIZE,
                title: "Полёт · тест перемотки".into(),
                ..Default::default()
            }
            .into();
            m.text = "Потоковое видео · проверка перемотки".into();
        }
        if chat == 104
            && let Some(msg) = messages.last_mut()
        {
            msg.media = Media {
                kind: MediaKind::Animation,
                object_id: 8801,
                seconds: Some(3),
                title: "Вечер у озера".into(),
                size: DEMO_CLIP.len(),
                ..Default::default()
            }
            .into();
        }
        if chat == 109
            && let Some(msg) = messages.last_mut()
        {
            msg.text = "Какие концерты показать? Выбери день или программу на всю неделю.".into();
            msg.outgoing = false;
            let cb = |s: &str| BotKey {
                title: s.into(),
                action: KeyAction::Callback(s.into()),
                color: 0,
            };
            msg.meta.buttons = Some(std::sync::Arc::new(vec![
                vec![cb("Сегодня"), cb("Завтра")],
                vec![BotKey {
                    color: 1,
                    ..cb("Вся неделя")
                }],
                vec![BotKey {
                    title: "Начать заново".into(),
                    action: KeyAction::Draft("/start".into()),
                    color: 0,
                }],
            ]));
        }
        let mut history = History::default();
        history.page(messages, true, endtime);
        self.histories.insert(chat, history);
    }

    // In a forum, a post addressed to the topic opener has only a reply id.
    // A reply inside the topic also carries a separate top id. Resolve both
    // from the request so switching the active thread cannot redirect a post.
    fn demo_post_thread(&self, chat: ChatId, target: &ReplyTarget) -> Option<MsgId> {
        if !self.chats.get(&chat).is_some_and(|c| c.forum) {
            return target.topic;
        }
        let opener = target.id.filter(|&id| {
            self.forum.demo_root(chat, id)
                || self.forum.list_chat == Some(chat)
                    && self.threads.topics.iter().any(|t| t.id == id)
                || self
                    .threads
                    .current
                    .as_ref()
                    .is_some_and(|t| t.chat == chat && t.top == id)
        });
        Some(target.topic.or(opener).unwrap_or(1))
    }

    fn demo_thread_messages(&self, chat: ChatId, top: MsgId) -> impl Iterator<Item = &Message> {
        let forum = self.chats.get(&chat).is_some_and(|c| c.forum);
        self.histories
            .get(&chat)
            .into_iter()
            .flat_map(History::iter)
            .filter(move |m| {
                if m.id == top {
                    return true;
                }
                if forum {
                    return m.forum_topic() == top && !self.forum.demo_root(chat, m.id);
                }
                m.thread == Some(top) || m.reply == Some(top) || top == 1 && m.thread.is_none()
            })
    }

    pub(super) fn simulate(&mut self, req: &Request) -> Result<Reply, String> {
        let now = chrono::Utc::now().timestamp();
        match req {
            Request::UnreadAlerts { target, before } => Ok(self.demo_alerts(*target, *before)),
            Request::Accents(chat) => self.demo_accents(*chat, None),
            Request::ApplyAccent(c) => self.demo_accents(Some(c.chat), Some(c)),
            Request::ChatThemes { chat, .. } => self.demo_themes(*chat, None),
            Request::Papers(chat) => self.demo_papers(*chat, None),
            Request::PaperPixels(file, thumb) => self.demo_paper_pixels(*file, *thumb),
            Request::ApplyPaper(change) => self.demo_papers(change.chat, Some(change)),
            Request::ApplyTheme(change) => self.demo_themes(change.chat, Some(change)),
            Request::ReactionChoices(group) => {
                Ok(Reply::ReactionChoices(reactions::sample_choices(*group)))
            }
            Request::ReactionMenu(chat) => Ok(Reply::ReactionMenu(std::sync::Arc::new(
                self.demo_reactions(*chat),
            ))),
            Request::Reaction { chat, id, change } => self.demo_react(*chat, *id, change),
            Request::Calls(q) => Ok(Reply::Calls(Box::new(self.demo_calls(*q)))),
            Request::Activity(q) => Ok(Reply::Activity(self.demo_activity(q))),
            Request::InlineSearch(q) => Ok(Reply::Inline(Box::new(self.inline_demo(q)))),
            Request::InlineSend(send) => {
                let id = self
                    .histories
                    .entry(send.chat)
                    .or_default()
                    .last_remote()
                    .map_or(1, |m| m.id + 1);
                let message = Message {
                    id,
                    chat: send.chat,
                    time: now,
                    sender: self.me,
                    author: self.name.as_str().into(),
                    outgoing: true,
                    meta: crate::model::MessageFields {
                        via_bot: Some(109),
                        ..Default::default()
                    }
                    .into(),
                    text: format!("Концерт · {}", send.result_id),
                    reply: send.reply.id,
                    thread: self.demo_post_thread(send.chat, &send.reply),
                    ..Default::default()
                };
                Ok(Reply::Delivered {
                    chat: send.chat,
                    messages: vec![message],
                    missing: vec![],
                })
            }
            Request::DeliveryDetails(chat, ids) => Ok(Reply::Messages(
                ids.iter()
                    .filter_map(|id| self.histories.get(chat)?.get(*id).cloned())
                    .collect(),
            )),
            Request::Story(op) => self.sample_story(op, DEMO_CLIP),
            Request::Identity => {
                let data = self.account.demo.get_or_insert_with(|| Identity {
                    first: "Артём".into(),
                    last: "Левин".into(),
                    username: "artem_demo".into(),
                    bio: "Фотографирую город и ищу новые маршруты.".into(),
                    ..Default::default()
                });
                Ok(Reply::Identity(data.clone()))
            }
            Request::UpdateProfile { next, .. } => {
                self.account.demo = Some(next.as_ref().clone());
                Ok(Reply::Identity(next.as_ref().clone()))
            }
            Request::Username { next, .. } => {
                let data = self.account.demo.get_or_insert_with(Identity::default);
                data.username = next.clone();
                Ok(Reply::Identity(data.clone()))
            }
            Request::SetPhoto { chat, .. } => {
                let id = Some(self.next_ticket as i64 + 100);
                if *chat == self.me
                    && let Some(data) = &mut self.account.demo
                {
                    data.photo = id;
                }
                Ok(Reply::PhotoChanged(id))
            }
            Request::ChangeChat { chat, change } => {
                match change {
                    ChatChange::About(about) => {
                        self.account.about.insert(*chat, about.clone());
                    }
                    ChatChange::Timer(ttl) => {
                        self.account.ttl.insert(*chat, *ttl);
                    }
                    ChatChange::Title(_) => (),
                }
                Ok(Reply::Done)
            }
            Request::Privacy(k) => Ok(self.demo_privacy(*k, None)),
            Request::SetPrivacy { key, next, .. } => Ok(self.demo_privacy(*key, Some(next))),
            Request::Blocked(_) => Ok(Reply::Blocked {
                users: self
                    .order
                    .iter()
                    .filter(|id| self.privacy.demo_blocked.contains(id))
                    .filter_map(|id| self.chats.get(id).cloned())
                    .collect(),
                more: None,
            }),
            Request::Dialog(id, DialogAction::Block(v)) => {
                if *v {
                    self.privacy.demo_blocked.insert(*id);
                } else {
                    self.privacy.demo_blocked.remove(id);
                }
                Ok(Reply::Done)
            }
            Request::Portraits { chat, .. } => {
                let pictures = (0..4)
                    .map(|i| {
                        let mut item = crate::telegram::Portrait::current(*chat, 4 + i);
                        item.time = now - (1 + i * 23) * 86400;
                        item.tiny =
                            Some(std::sync::Arc::new(pictures::portrait_sample(item.id, 48)));
                        item
                    })
                    .collect();
                Ok(Reply::Portraits {
                    pictures,
                    more: None,
                })
            }
            Request::Portrait(item) => Ok(Reply::Portrait(pictures::portrait_sample(item.id, 360))),
            Request::Card {
                chat,
                ids,
                photos,
                reveal,
            } => {
                let messages: Vec<_> = ids
                    .iter()
                    .filter_map(|&id| self.histories.get(chat)?.get(id).cloned())
                    .collect();
                let images = messages
                    .iter()
                    .filter(|m| {
                        *photos && m.media.kind == MediaKind::Photo && (*reveal || !m.media.spoiler)
                    })
                    .map(|m| (m.id, std::sync::Arc::new(super::pictures::lake())))
                    .collect();
                Ok(Reply::Card(crate::telegram::CardData { messages, images }))
            }
            Request::NotificationDefaults => {
                Ok(Reply::NotificationDefaults([NotifyRule::default(); 3]))
            }
            Request::Folders => Ok(Reply::Folders(self.folders.clone())),
            Request::SetFolder { base, next } => {
                let mut folders = self.folders.clone();
                if let Some(old) = base {
                    let index = folders
                        .iter()
                        .position(|f| f == old.as_ref())
                        .ok_or("Папка изменилась")?;
                    if let Some(v) = next {
                        folders[index] = v.as_ref().clone();
                    } else {
                        folders.remove(index);
                    }
                } else if let Some(v) = next {
                    let mut new = v.as_ref().clone();
                    new.id = CloudFolder::next_id(&folders).ok_or("Нет свободных папок")?;
                    folders.push(new);
                }
                Ok(Reply::Folders(folders))
            }
            Request::Stickers(
                tab @ (crate::telegram::Shelf::FindGifs(_) | crate::telegram::Shelf::SavedGifs),
            ) => Ok(Reply::Stickers(self.stickers.fake_gifs(tab))),
            Request::Stickers(crate::telegram::Shelf::Attached(key)) => self.demo_attached(*key),
            Request::Stickers(tab) => Ok(Reply::Stickers(
                self.packs.collection(tab, &self.stickers.demo_favorites),
            )),
            Request::Packs(op) => self.packs.demo(op),
            Request::GroupSets(cmd) => self.demo_group_command(cmd),
            Request::Room(cmd) => self.demo_room_command(cmd),
            Request::InstallPack(p) => {
                self.packs
                    .demo(&crate::telegram::PackCmd::Change((**p).clone(), p.toggle()))?;
                Ok(Reply::PackChanged(0))
            }
            Request::FavoriteSticker { source, save } => {
                let id = match source {
                    crate::telegram::StickerSource::Document(id) => Some(*id),
                    crate::telegram::StickerSource::Message(c, i) => {
                        self.histories.get(c).and_then(|h| h.get(*i)).and_then(|m| {
                            m.media.sample_sticker.or_else(|| {
                                (m.media.kind == MediaKind::Animation)
                                    .then_some(m.media.object_id.clamp(-7, -1))
                            })
                        })
                    }
                };
                if let Some(id) = id {
                    if id < 0 {
                        let saved = self.stickers.demo_gif_ids();
                        saved.retain(|v| *v != id);
                        if *save {
                            saved.insert(0, id);
                        }
                    } else if *save {
                        self.stickers.demo_favorites.insert(id);
                    } else {
                        self.stickers.demo_favorites.remove(&id);
                    }
                }
                Ok(Reply::Done)
            }
            Request::SendSticker {
                chat, doc, reply, ..
            } => {
                let id = self
                    .histories
                    .get(chat)
                    .and_then(History::last_remote)
                    .map_or(1, |v| v.id + 1);
                let media = if *doc > 0 {
                    Media {
                        kind: MediaKind::Sticker,
                        sample_sticker: Some(*doc),
                        object_id: *doc,
                        animated_sticker: matches!(*doc, 23 | 24),
                        ..Default::default()
                    }
                } else {
                    Media {
                        kind: MediaKind::Animation,
                        size: gallery_gif(*doc).len(),
                        resolution: gif_size(*doc),
                        object_id: *doc,
                        seconds: Some(2),
                        ..Default::default()
                    }
                };
                let m = Message {
                    chat: *chat,
                    id,
                    author: self.name.as_str().into(),
                    sender: self.me,
                    time: now,
                    outgoing: true,
                    media: media.into(),
                    reply: reply.id,
                    meta: crate::model::MessageFields {
                        reply_extra: ReplyExtra::quoted(&reply.quote),
                        ..Default::default()
                    }
                    .into(),
                    thread: self.demo_post_thread(*chat, reply),
                    ..Default::default()
                };
                Ok(Reply::Delivered {
                    chat: *chat,
                    missing: Vec::new(),
                    messages: vec![m],
                })
            }
            Request::Discussion { .. } => Ok(Reply::Discussion {
                target: self.chats[&(-201)].clone(),
                top: 84,
                read: 84,
            }),
            Request::Profile(id) if *id == CITY => Ok(Reply::Profile(Info {
                chat: *id,
                linked: Some(-201),
                ..Default::default()
            })),
            Request::ForumLink { chat, id, top } => {
                let top = top
                    .or_else(|| {
                        self.histories
                            .get(chat)
                            .and_then(|h| h.get(*id))
                            .map(Message::forum_topic)
                    })
                    .unwrap_or(*id);
                let Reply::Forum { topics, .. } = self.forum.demo_topics(*chat, "") else {
                    unreachable!()
                };
                Ok(Reply::TopicInfo(topics.into_iter().find(|t| t.id == top)))
            }
            Request::TopicSummaries(chat, ids) => {
                let Reply::Forum { mut topics, .. } = self.forum.demo_topics(*chat, "") else {
                    unreachable!()
                };
                topics.retain(|t| ids.contains(&t.id));
                Ok(Reply::Forum { topics, next: None })
            }
            Request::TopicInfo(chat, top) => {
                let Reply::Forum { topics, .. } = self.forum.demo_topics(*chat, "") else {
                    unreachable!()
                };
                Ok(Reply::TopicInfo(topics.into_iter().find(|t| t.id == *top)))
            }
            Request::Forum { chat, query, .. } => Ok(self.forum.demo_topics(*chat, query)),
            Request::SetTopicMute { chat, top, until } => self.forum.demo_mute(*chat, *top, *until),
            Request::ChangeTopic(change) => self.forum.demo_change(change),
            Request::ThreadWindow {
                chat,
                top,
                id,
                newer,
            } => {
                let messages = self
                    .demo_thread_messages(*chat, *top)
                    .filter(|m| !*newer || m.id > *id)
                    .cloned()
                    .collect();
                if *newer {
                    Ok(Reply::History {
                        messages,
                        end: true,
                    })
                } else {
                    Ok(Reply::Around {
                        messages,
                        older_end: true,
                        newer_end: true,
                    })
                }
            }
            Request::ThreadPage { chat, top, .. } => {
                let messages = self.demo_thread_messages(*chat, *top).cloned().collect();
                Ok(Reply::History {
                    messages,
                    end: true,
                })
            }
            Request::CheckInvite(_) => Ok(Reply::Invite(crate::telegram::Invitation {
                title: "Клуб путешественников".into(),
                about: "Обсуждаем маршруты и делимся фотографиями из поездок.".into(),
                members: 124,
                request: false,
                ..Default::default()
            })),
            Request::AcceptInvite(_) => Ok(Reply::Joined(Some(
                Chat {
                    id: -304,
                    title: "Клуб путешественников".into(),
                    kind: Kind::Group,
                    info: "125 участников".into(),
                    time: now,
                    ..Default::default()
                }
                .indexed(),
            ))),
            Request::LookupPhone(_) => Err("В демо нет поиска по номеру".into()),
            Request::Access(chat, op) => self.demo_access(*chat, op),
            Request::MakeLink {
                chat,
                approval,
                hours,
                title,
                limit,
            } => self.demo_link(*chat, *approval, *hours, title, *limit),
            Request::CreateRoom { title, channel, .. } => {
                let id = -1000000000999 - (self.next_ticket as i64);
                self.histories
                    .entry(id)
                    .or_default()
                    .page(Vec::new(), true, now);
                Ok(Reply::Joined(Some(
                    Chat {
                        id,
                        title: title.clone(),
                        time: now,
                        kind: if *channel { Kind::Channel } else { Kind::Group },
                        info: "1 участник".into(),
                        can_invite: true,
                        can_manage: true,
                        ..Default::default()
                    }
                    .indexed(),
                )))
            }
            Request::StatusChoices(group) => {
                Ok(Reply::StatusChoices(emoji_status::sample_statuses(*group)))
            }
            Request::SetStatusEmoji { next, .. } => Ok(Reply::StatusUpdated(next.clone())),
            Request::TopicIcons => Ok(Reply::CustomEmoji(forum::sample_icons())),
            Request::CustomEmoji(ids) => Ok(Reply::CustomEmoji(
                ids.iter()
                    .map(|&id| crate::telegram::EmojiDoc {
                        id,
                        alt: if id == 4009 { "🎗️" } else { "🪐" }.into(),
                        inline_animation: true,
                        monochrome: id % 2 == 0,
                        sample: if (5001..=5023).contains(&id) {
                            Some(id - 5000)
                        } else {
                            None
                        },
                        free: true,
                    })
                    .collect(),
            )),
            Request::Effects(_) => Ok(Reply::Effects(effects::sample_effects())),
            Request::EffectAnimation(id) => Ok(Reply::Movie(crate::sound::AudioData::new(
                burst(id.get(), false).to_vec(),
            ))),
            Request::PreviewGif(key) => Ok(Reply::Movie(crate::sound::AudioData::new(
                gallery_gif(key.id).to_vec(),
            ))),
            Request::AnimatedSticker { doc, .. } => Ok(Reply::Movie(crate::sound::AudioData::new(
                sample_clip(*doc).to_vec(),
            ))),
            Request::Movie {
                chat: 104 | CITY,
                id: 88,
            } => crate::telegram::stream_sample::long::play()
                .map(Reply::Stream)
                .map_err(|e| e.to_string()),
            Request::Movie { chat: 104, id: 89 } => crate::telegram::stream_sample::play()
                .map(Reply::Stream)
                .map_err(|e| e.to_string()),
            Request::PreviewClip { chat, id, .. } | Request::Movie { chat, id }
                if self
                    .histories
                    .get(chat)
                    .and_then(|h| h.get(*id))
                    .is_some_and(|m| {
                        m.media.kind == MediaKind::Round
                            || matches!(
                                m.media.object_id,
                                8802 | crate::telegram::stream_sample::ID
                                    | crate::telegram::stream_sample::long::ID
                            )
                    }) =>
            {
                Ok(Reply::Movie(
                    self.local_audio
                        .get(&(*chat, *id))
                        .cloned()
                        .unwrap_or_else(|| crate::sound::AudioData::new(FLIGHT.to_vec())),
                ))
            }
            Request::PreviewClip { chat, id, .. } | Request::Movie { chat, id } => {
                let bytes =
                    self.histories
                        .get(chat)
                        .and_then(|h| h.get(*id))
                        .map_or(DEMO_CLIP, |m| {
                            if m.media.kind == MediaKind::Animation {
                                gallery_gif(m.media.object_id)
                            } else {
                                m.media.animation_id().map_or(DEMO_CLIP, sample_clip)
                            }
                        });
                Ok(Reply::Movie(crate::sound::AudioData::new(bytes.to_vec())))
            }
            Request::Audio { chat, id, .. } => {
                if let Some(data) = self.local_audio.get(&(*chat, *id)) {
                    Ok(Reply::Audio(data.clone()))
                } else {
                    Err("Нет аудиозаписи".into())
                }
            }
            Request::SendRound {
                chat,
                note,
                reply,
                silent,
                ..
            } => {
                if !note.valid() {
                    return Err("Запись повреждена".into());
                }
                let id = self
                    .histories
                    .get(chat)
                    .and_then(History::last_remote)
                    .map_or(1, |m| m.id + 1);
                let thumb = crate::video::mp4::thumbnail((*note.cover).clone())
                    .map_err(|e| e.to_string())?;
                self.local_audio.insert((*chat, id), note.data.clone());
                let media = Media {
                    kind: MediaKind::Round,
                    object_id: 8804 + i64::from(id),
                    resolution: [512, 512],
                    seconds: Some(note.duration.div_ceil(1000)),
                    size: note.data.as_ref().len(),
                    thumb: Some(thumb.into()),
                    ..Default::default()
                };
                let msg = Message {
                    chat: *chat,
                    id,
                    author: self.name.as_str().into(),
                    time: now,
                    outgoing: true,
                    sender: self.me,
                    media: media.into(),
                    reply: reply.id,
                    meta: crate::model::MessageFields {
                        reply_extra: ReplyExtra::quoted(&reply.quote),
                        ..Default::default()
                    }
                    .into(),
                    thread: self.demo_post_thread(*chat, reply),
                    silent_delivery: *silent,
                    ..Default::default()
                };
                Ok(Reply::Delivered {
                    chat: *chat,
                    missing: Vec::new(),
                    messages: vec![msg],
                })
            }
            Request::SendVoice {
                chat, note, reply, ..
            } => {
                let id = self
                    .histories
                    .get(chat)
                    .and_then(History::last_remote)
                    .map_or(1, |m| m.id + 1);
                self.local_audio.insert((*chat, id), note.data.clone());
                let media = Media {
                    kind: MediaKind::Voice,
                    waveform: Some(note.waveform.clone().into()),
                    seconds: Some(note.length_ms.div_ceil(1000)),
                    ..Default::default()
                };
                let msg = Message {
                    chat: *chat,
                    id,
                    author: self.name.as_str().into(),
                    time: now,
                    outgoing: true,
                    sender: self.me,
                    media: media.into(),
                    reply: reply.id,
                    meta: crate::model::MessageFields {
                        reply_extra: ReplyExtra::quoted(&reply.quote),
                        ..Default::default()
                    }
                    .into(),
                    thread: self.demo_post_thread(*chat, reply),
                    ..Default::default()
                };
                Ok(Reply::Delivered {
                    chat: *chat,
                    missing: Vec::new(),
                    messages: vec![msg],
                })
            }
            Request::PostPoll {
                chat, poll, reply, ..
            } => {
                poll.validate().map_err(str::to_owned)?;
                let id = self
                    .histories
                    .get(chat)
                    .and_then(History::last_remote)
                    .map_or(1, |v| v.id + 1);
                let m = Message {
                    chat: *chat,
                    id,
                    sender: self.me,
                    author: self.name.as_str().into(),
                    outgoing: true,
                    time: now,
                    media: demo_survey(poll, id).into(),
                    reply: reply.id,
                    meta: crate::model::MessageFields {
                        reply_extra: ReplyExtra::quoted(&reply.quote),
                        ..Default::default()
                    }
                    .into(),
                    thread: self.demo_post_thread(*chat, reply),
                    ..Default::default()
                };
                Ok(Reply::Delivered {
                    chat: *chat,
                    missing: Vec::new(),
                    messages: vec![m],
                })
            }
            Request::PollEdit {
                chat,
                id,
                poll,
                change,
            } => {
                let mut msg = self
                    .histories
                    .get(chat)
                    .and_then(|h| h.get(*id))
                    .cloned()
                    .ok_or("Опрос недоступен")?;
                let data =
                    std::sync::Arc::make_mut(msg.media.survey.as_mut().ok_or("Опрос недоступен")?);
                if data.id != *poll {
                    return Err("Опрос изменился".into());
                }
                data.validate_edit(change, self.me, now)
                    .map_err(str::to_string)?;
                match change {
                    PollEdit::Stop => data.closed = true,
                    PollEdit::Add(s) => {
                        let k = (0..=u8::MAX)
                            .find(|i| data.choices.iter().all(|v| v.key != [*i]))
                            .ok_or("Слишком много вариантов")?;
                        data.choices.push(PollOption {
                            text: s.trim().to_owned(),
                            key: vec![k],
                            added_by: Some(self.me),
                            added_at: Some(now),
                            votes: Some(0),
                            ..Default::default()
                        });
                    }
                    PollEdit::Remove(k) => {
                        let voted = data.voted();
                        data.choices.retain(|c| c.key != *k);
                        if voted && !data.voted() {
                            data.total = (data.total - 1).max(0);
                        }
                    }
                }
                Ok(Reply::Messages(vec![msg]))
            }
            Request::Vote { chat, id, options } => {
                let mut msg = self
                    .histories
                    .get(chat)
                    .and_then(|h| h.get(*id))
                    .cloned()
                    .ok_or("Опрос недоступен")?;
                let poll =
                    std::sync::Arc::make_mut(msg.media.survey.as_mut().ok_or("Опрос не найден")?);
                poll.validate_vote(options, now).map_err(str::to_string)?;
                poll.total += i32::from(!options.is_empty()) - i32::from(poll.voted());
                for opt in &mut poll.choices {
                    let selected = options.contains(&opt.key);
                    opt.votes = Some(
                        (opt.votes.unwrap_or(0) + i32::from(selected) - i32::from(opt.chosen))
                            .max(0),
                    );
                    opt.chosen = selected;
                }
                Ok(Reply::Messages(vec![msg]))
            }
            Request::Callback { data, .. } => Ok(Reply::Callback {
                text: format!(
                    "{} · джаз в 19:00 и акустика в 21:30",
                    String::from_utf8_lossy(data)
                ),
                alert: true,
                url: None,
            }),
            Request::WebPreview { url, photo } => {
                let media = web::sample(url, WebSize::Auto, false);
                let picture = (*photo && media.web.as_ref().is_some_and(|p| p.photo.is_some()))
                    .then(|| {
                        if url.ends_with("/map") {
                            web::demo_map()
                        } else {
                            pictures::lake()
                        }
                    });
                Ok(Reply::WebPreview(media.into(), picture))
            }
            Request::Send {
                chat,
                draft,
                preview,
                ..
            } => {
                let history = self.histories.entry(*chat).or_default();
                let id = draft
                    .edit
                    .unwrap_or_else(|| history.last_remote().map_or(1, |m| m.id + 1));
                if let Some(target) = &draft.caption_target {
                    let mut edited = history
                        .get(id)
                        .filter(|m| target.matches(m))
                        .cloned()
                        .ok_or("Вложение изменилось")?;
                    edited.text = draft.text.clone();
                    edited.entities = draft.visible_entities().map_err(str::to_owned)?.into();
                    edited.edit_time = Some(now.max(edited.edit_time.unwrap_or_default() + 1));
                    edited.media.caption_above = draft.caption_first();
                    return Ok(Reply::Messages(vec![edited]));
                }
                let media = draft
                    .chosen_preview()
                    .filter(|_| *preview)
                    .map(|c| web::sample(&c.url, c.size, c.above))
                    .unwrap_or_default();
                let mut msg = Message {
                    chat: *chat,
                    id,
                    sender: self.me,
                    author: self.name.as_str().into(),
                    text: draft.text.clone(),
                    entities: draft.visible_entities().map_err(str::to_owned)?.into(),
                    time: draft
                        .scheduled
                        .or_else(|| history.get(id).map(|m| m.time))
                        .unwrap_or(now),
                    outgoing: true,
                    reply: draft.target().id,
                    meta: crate::model::MessageFields {
                        reply_extra: ReplyExtra::quoted(&draft.quote),
                        effect: draft
                            .effect
                            .or_else(|| draft.edit.and_then(|id| history.get(id)?.meta.effect)),
                        ..Default::default()
                    }
                    .into(),
                    thread: draft.thread,
                    edit_time: draft.edit.map(|_| now),
                    media: media.into(),
                    ..Default::default()
                };
                let online = draft.scheduled == Some(WHEN_ONLINE)
                    && self.chats.get(chat).is_some_and(|c| c.online);
                let scheduled = draft.scheduled.is_some() && !online;
                if online {
                    msg.time = now;
                }
                if scheduled {
                    msg.id = self
                        .planner
                        .demo
                        .iter()
                        .filter(|m| m.chat == *chat)
                        .map(|m| m.id)
                        .max()
                        .unwrap_or(0)
                        + 1;
                    msg.meta.schedule = Some(std::sync::Arc::new(ScheduleInfo {
                        plain: draft.files.is_empty(),
                        period: draft.repeat,
                        ..Default::default()
                    }));
                }
                let messages = if draft.files.is_empty() {
                    vec![msg]
                } else {
                    let media = draft.send_media();
                    let album = (draft.files.len() > 1).then_some(i64::from(msg.id));
                    draft
                        .files
                        .iter()
                        .enumerate()
                        .map(|(i, file)| {
                            let mut entry = msg.clone();
                            entry.id += i as i32;
                            entry.meta.album = album;
                            if i != 0 {
                                entry.text.clear();
                                entry.entities = Box::default();
                            }
                            let (mut data, texture) =
                                self.previews.demo_media(file, media, draft.spoiler);
                            data.caption_above = i == 0 && draft.caption_first();
                            if media
                                && !scheduled
                                && let Some(texture) = texture
                            {
                                self.images.store_texture(
                                    ImageKey::Preview(*chat, entry.id),
                                    texture.clone(),
                                );
                                if data.kind == MediaKind::Photo {
                                    self.images
                                        .store_texture(ImageKey::Photo(*chat, entry.id), texture);
                                }
                            }
                            entry.media = data.into();
                            entry
                        })
                        .collect()
                };
                if online {
                    Ok(Reply::Delivered {
                        chat: *chat,
                        missing: Vec::new(),
                        messages,
                    })
                } else if scheduled {
                    self.planner.demo.extend(messages);
                    Ok(Reply::Done)
                } else {
                    Ok(Reply::Messages(messages))
                }
            }
            Request::Directory { query, people, .. } => {
                use crate::telegram::DirectoryRow;
                let q = query.trim_start_matches('@').to_lowercase();
                let mut rows = Vec::new();
                for peer in self.chats.values() {
                    if *people {
                        if peer.search_key.contains(&q) {
                            rows.push(DirectoryRow {
                                peer: peer.clone(),
                                ..Default::default()
                            });
                        }
                    } else if let Some(h) = self.histories.get(&peer.id) {
                        rows.extend(
                            h.iter()
                                .rev()
                                .filter(|m| m.text.to_lowercase().contains(&q))
                                .take(60)
                                .map(|m| DirectoryRow {
                                    peer: peer.clone(),
                                    message: Some(Box::new(m.clone())),
                                    sponsor: None,
                                }),
                        );
                    }
                }
                rows.sort_by_key(|r| {
                    (
                        std::cmp::Reverse(r.message.as_ref().map(|m| m.time)),
                        r.peer.id,
                    )
                });
                Ok(Reply::Directory { rows, more: false })
            }
            Request::SavedTags(peer) => self.demo_tags(*peer),
            Request::RenameTag { key, title } => self.demo_tag_name(key, title),
            Request::SavedDialogs(offset) => self.demo_saved_dialogs(*offset),
            Request::SavedPin(id, on) => self.saves.demo_pin(*id, *on),
            Request::Find(spec) => {
                let q = spec.query.to_lowercase();
                let rows = self
                    .histories
                    .get(&spec.chat)
                    .into_iter()
                    .flat_map(|h| h.iter().rev())
                    .filter(|m| {
                        spec.accepts(m.id, m.time)
                            && spec.from.is_none_or(|v| v == m.sender)
                            && (spec.tags.is_empty()
                                || m.reactions_as_tags
                                    && spec.tags.iter().all(|tag| {
                                        m.reactions
                                            .iter()
                                            .any(|r| r.key == *tag && r.order.is_some())
                                    }))
                            && spec.saved.is_none_or(|v| {
                                spec.chat == self.me && self.saves.demo_peer(m.id, self.me) == v
                            })
                            && (m.text.to_lowercase().contains(&q)
                                || m.media.title.to_lowercase().contains(&q))
                            && match spec.kind {
                                FindKind::Text => true,
                                FindKind::Pinned => m.pinned,
                                FindKind::Photos => m.media.kind == MediaKind::Photo,
                                FindKind::Files => m.media.kind == MediaKind::File,
                                FindKind::Links => m.text.contains("https://"),
                                FindKind::Videos => m.media.kind == MediaKind::Video,
                                FindKind::Music => m.media.kind == MediaKind::Music,
                                FindKind::Voice => m.media.kind == MediaKind::Voice,
                                FindKind::Animations => m.media.kind == MediaKind::Animation,
                                FindKind::Polls => m.media.kind == MediaKind::Poll,
                                FindKind::Contacts => m.media.kind == MediaKind::Contact,
                                FindKind::Places => m.media.kind == MediaKind::Location,
                                FindKind::Round => m.media.kind == MediaKind::Round,
                                FindKind::Mentions => false,
                            }
                    })
                    .take(60)
                    .cloned()
                    .collect::<Vec<_>>();
                let next = if rows.len() == 60 { rows[59].id } else { 0 };
                Ok(Reply::Found { rows, next })
            }
            Request::Profile(chat) => Ok(Reply::Profile(Info {
                chat: *chat,
                commands: if *chat == 109 {
                    [
                        ("/start", "Открыть главное меню"),
                        ("/events", "Концерты этой недели"),
                        ("/city", "Выбрать город"),
                        ("/favorites", "Сохранённые события"),
                        ("/help", "Помощь"),
                    ]
                    .into_iter()
                    .map(|(a, b)| (a.to_owned(), b.to_owned()))
                    .collect()
                } else {
                    Vec::new()
                },
                ttl: self.account.ttl.get(chat).copied().unwrap_or_default(),
                blocked: self.privacy.demo_blocked.contains(chat),
                bio: if let Some(b) = self.account.about.get(chat) {
                    b.as_str()
                } else if *chat == START {
                    "Собираю маршруты, снимаю на плёнку. Люблю горы и кофе."
                } else {
                    "Демонстрационный профиль"
                }
                .into(),
                common: Some(3),
                ..Default::default()
            })),
            Request::Roster(q) => Ok(Reply::Roster(self.demo_roster(q))),
            Request::Moderation(op) => self.demo_moderate(op),
            Request::ReactionRules(chat) => self.demo_rules(*chat, None),
            Request::SetReactionRules(v) => self.demo_rules(v.chat, Some(v)),
            Request::Policy(op) => self.demo_policy(*op),
            Request::Members(_) | Request::Mentions { .. } | Request::Contacts => {
                Ok(Reply::People(self.contacts.clone()))
            }
            Request::Reschedule(req) => {
                let m = self
                    .planner
                    .demo
                    .iter_mut()
                    .find(|v| v.chat == req.chat && v.id == req.id)
                    .ok_or("Сообщение недоступно")?;
                req.check(m, now)?;
                m.time = req.date;
                if let Some((body, entities)) = &req.text {
                    m.text = body.clone();
                    m.entities = entities.clone().into();
                }
                Ok(Reply::Done)
            }
            Request::Scheduled(chat) => Ok(Reply::Scheduled(
                self.planner
                    .demo
                    .iter()
                    .filter(|m| m.chat == *chat)
                    .cloned()
                    .collect(),
            )),
            Request::DeleteScheduled(chat, ids) | Request::SendScheduled(chat, ids) => {
                if matches!(req, Request::SendScheduled(..)) {
                    for mut m in self
                        .planner
                        .demo
                        .iter()
                        .filter(|m| m.chat == *chat && ids.contains(&m.id))
                        .cloned()
                    {
                        let h = self.histories.entry(*chat).or_default();
                        m.id = h.last_remote().map_or(1, |v| v.id + 1);
                        m.time = now;
                        h.upsert(m);
                    }
                }
                self.planner
                    .demo
                    .retain(|m| m.chat != *chat || !ids.contains(&m.id));
                Ok(Reply::Done)
            }
            Request::Resolve(s) | Request::OpenPost { username: s, .. } => self
                .chats
                .values()
                .find(|c| c.username.eq_ignore_ascii_case(s.trim_start_matches('@')))
                .cloned()
                .map(Reply::Peer)
                .ok_or_else(|| "Демо ищет только среди вымышленных диалогов".to_owned()),
            Request::FetchDraft(chat) => Ok(Reply::CloudText(
                self.synchronizer
                    .demo
                    .get(chat)
                    .cloned()
                    .unwrap_or_default(),
            )),
            Request::SyncDraft {
                chat,
                expected,
                value,
            } => {
                let remote = self.synchronizer.demo.entry(*chat).or_default();
                if remote == expected {
                    *remote = value.clone();
                }
                Ok(Reply::CloudText(remote.clone()))
            }
            Request::CrossReply(item) => self.demo_external(item),
            Request::Forward {
                chat,
                ids,
                to,
                options,
            } => {
                options.check(ids)?;
                self.demo_history(*to, 40);
                let mut list = Vec::new();
                let start = self
                    .histories
                    .get(to)
                    .and_then(History::last_remote)
                    .map_or(1, |m| m.id + 1);
                for id in ids {
                    if let Some(mut m) = self.histories.get(chat).and_then(|h| h.get(*id)).cloned()
                    {
                        if options.remove_captions && ForwardOptions::can_remove_caption(&m) {
                            m.text.clear();
                            m.entities = Box::default();
                        }
                        m.forward = if options.anonymous {
                            Default::default()
                        } else {
                            m.author
                        };
                        m.thread = options.topic;
                        m.views = None;
                        m.reactions = Box::default();
                        m.reactions_as_tags = false;
                        m.pinned = false;
                        m.replies = None;
                        m.author = self.name.as_str().into();
                        m.sender = self.me;
                        m.outgoing = true;
                        m.time = now;
                        m.id = start + list.len() as i32;
                        if *to == self.me {
                            self.saves
                                .demo_add(m.id, if options.anonymous { self.me } else { *chat });
                        }
                        m.chat = *to;
                        m.reply = None;
                        m.meta.reply_extra = None;
                        list.push(m);
                    }
                }
                Ok(Reply::Messages(list))
            }
            Request::Image(
                key @ (ImageKey::Sticker(id @ -7..=-2) | ImageKey::WebGif(id @ -7..=-2)),
            ) => Ok(Reply::Picture(*key, gif_poster(*id)?)),
            Request::Image(key @ ImageKey::Preview(chat, id))
                if self
                    .histories
                    .get(chat)
                    .and_then(|h| h.get(*id))
                    .is_some_and(|m| {
                        m.media.kind == MediaKind::Animation
                            && (-7..=-1).contains(&m.media.object_id)
                    }) =>
            {
                Ok(Reply::Picture(
                    *key,
                    gif_poster(self.histories[chat].get(*id).unwrap().media.object_id)?,
                ))
            }
            Request::Image(key @ ImageKey::Preview(chat, id))
                if self
                    .histories
                    .get(chat)
                    .and_then(|h| h.get(*id))
                    .is_some_and(|m| m.media.object_id == 8801) =>
            {
                Ok(Reply::Picture(*key, clip_poster(false)?))
            }
            Request::Image(key @ ImageKey::Preview(chat, id))
                if self
                    .histories
                    .get(chat)
                    .and_then(|h| h.get(*id))
                    .is_some_and(|m| {
                        m.media.kind == MediaKind::Round
                            || matches!(
                                m.media.object_id,
                                8802 | crate::telegram::stream_sample::ID
                                    | crate::telegram::stream_sample::long::ID
                            )
                    }) =>
            {
                let Some(source) = self
                    .histories
                    .get(chat)
                    .and_then(|h| h.get(*id))
                    .and_then(|m| m.media.thumb.as_deref())
                else {
                    return Ok(Reply::Picture(*key, clip_poster(true)?));
                };
                let frame = image::load_from_memory(source)
                    .map_err(|_| "Нет обложки")?
                    .into_rgb8();
                Ok(Reply::Picture(
                    *key,
                    ColorImage::from_rgb([frame.width() as usize, frame.height() as usize], &frame),
                ))
            }
            Request::Image(key @ ImageKey::Web(_, _, 616)) => {
                Ok(Reply::Picture(*key, web::demo_map()))
            }
            Request::Image(key @ ImageKey::Sticker(doc @ 5101..=5118)) => {
                let frame = image::load_from_memory(burst(*doc - 5000, true))
                    .map_err(|_| "Нет миниатюры эффекта")?
                    .to_rgba8();
                Ok(Reply::Picture(
                    *key,
                    ColorImage::from_rgba_unmultiplied(
                        [frame.width() as usize, frame.height() as usize],
                        &frame,
                    ),
                ))
            }
            Request::Image(key @ ImageKey::Sticker(doc @ 4001..=4009)) => {
                let bytes: &[u8] = if *doc == 4009 {
                    include_bytes!("../../../assets/ribbon.png")
                } else {
                    include_bytes!("../../../assets/orbit.png")
                };
                let image = image::load_from_memory(bytes)
                    .map_err(|_| "Нет эмодзи")?
                    .to_rgba8();
                Ok(Reply::Picture(
                    *key,
                    ColorImage::from_rgba_unmultiplied(
                        [image.width() as usize, image.height() as usize],
                        &image,
                    ),
                ))
            }
            Request::Image(key @ (ImageKey::Preview(104, 90) | ImageKey::Sticker(-1))) => {
                let frame = image::load_from_memory(DEMO_CLIP)
                    .map_err(|_| "Файл демо повреждён")?
                    .into_rgba8();
                Ok(Reply::Picture(
                    *key,
                    ColorImage::from_rgba_unmultiplied(
                        [frame.width() as usize, frame.height() as usize],
                        &frame,
                    ),
                ))
            }
            Request::Image(key @ (ImageKey::Preview(START, id) | ImageKey::Photo(START, id)))
                if (535..=539).contains(id) =>
            {
                Ok(Reply::Picture(
                    *key,
                    pictures::landscape(i64::from(*id) - 527),
                ))
            }
            Request::Image(key) => Ok(Reply::Picture(*key, super::pictures::lake())),
            Request::Translate {
                chat,
                ids,
                lang,
                automatic,
            } => self.demo_translation(*chat, ids, lang, *automatic),
            Request::TranslationHints { .. } => Ok(Reply::Done),
            Request::Save(_) => Err("Для этого действия подключите Telegram".into()),
            Request::Locate(chat, crate::telegram::Origin::TopicUnread { top, after }) => self
                .simulate(&Request::ThreadWindow {
                    chat: *chat,
                    top: *top,
                    id: (*after).max(*top),
                    newer: false,
                }),
            Request::Locate(chat, origin) => {
                let h = self.histories.get(chat).ok_or("Пустая переписка")?;
                let h = match origin.topic() {
                    Some(top) => {
                        &h.lookback
                            .as_ref()
                            .filter(|l| l.thread && l.anchor == top)
                            .ok_or("Тема закрыта")?
                            .history
                    }
                    None => h,
                };
                let i = h.iter().position(|m| origin.includes(m)).unwrap_or(h.len());
                let first = i.saturating_sub(18);
                let items = h
                    .iter()
                    .skip(first)
                    .take(i - first + 64)
                    .cloned()
                    .collect::<Vec<_>>();
                Ok(Reply::Around {
                    older_end: first == 0,
                    newer_end: first + items.len() == h.len(),
                    messages: items,
                })
            }
            Request::Around { chat, id } => {
                let messages = self
                    .histories
                    .get(chat)
                    .into_iter()
                    .flat_map(History::iter)
                    .filter(|m| m.id.abs_diff(*id) < 36)
                    .cloned()
                    .collect();
                Ok(Reply::Around {
                    messages,
                    older_end: true,
                    newer_end: true,
                })
            }
            _ => Ok(Reply::Done),
        }
    }
}

pub(super) fn demo_survey(form: &NewSurvey, id: MsgId) -> Media {
    let choices = form
        .answers
        .iter()
        .enumerate()
        .map(|(i, s)| PollOption {
            text: s.clone(),
            key: vec![i as u8],
            correct: form.quiz && form.correct.contains(&i),
            votes: Some(0),
            ..Default::default()
        })
        .collect();
    let poll = Survey {
        id: id.into(),
        question: form.question.clone(),
        choices,
        public: form.public,
        multiple: form.multiple,
        creator: true,
        quiz: form.quiz,
        hidden: form.hidden,
        open_answers: form.open_answers,
        explanation: if form.quiz {
            form.solution.clone()
        } else {
            String::new()
        },
        closes_at: form
            .period
            .map(|s| chrono::Utc::now().timestamp() + i64::from(s)),
        change_allowed: !form.quiz && !form.once,
        ..Default::default()
    };
    Media {
        kind: MediaKind::Poll,
        title: form.question.clone(),
        survey: Some(std::sync::Arc::new(poll)),
        ..Default::default()
    }
}

impl Desk {
    fn demo_glyphs(&mut self, scene: &str, prefs: &mut Prefs) {
        let bench = scene == "glyphs-bench";
        if scene == "glyphs-static" {
            prefs.animate_stickers = false;
        }
        if let Some(h) = self.histories.get_mut(&START) {
            let last = h.last_remote().map_or(0, |m| m.id);
            for i in 0..if bench { 500 } else { 5 } {
                h.update(last - i, |m| {
                    m.text = match i % 5 {
                        4 => "🪐 Сегодня открывают новый планетарий",
                        3 => "Два билета на вечерний сеанс 🪐",
                        2 => "Там будет зал про Сатурн 🪐 и его кольца?",
                        1 => "Да! А после сеанса обещают показать, как меняется ночное небо 🪐",
                        _ => "🪐 Тогда встречаемся в семь 🪐",
                    }
                    .into();
                    m.media = MessageMedia::default();
                    m.forward = Default::default();
                    m.reply = None;
                    m.meta.reply_extra = None;
                    m.outgoing = i % 2 == 1;
                    m.entities = m
                        .text
                        .match_indices('🪐')
                        .enumerate()
                        .map(|(j, (start, g))| Entity {
                            start,
                            end: start + g.len(),
                            kind: EntityType::CustomEmoji(
                                4001 + (i64::from(i) + j as i64) % if bench { 8 } else { 2 },
                            ),
                        })
                        .collect();
                    m.reactions = if i % 5 == 0 {
                        vec![
                            Reaction {
                                key: ReactionKey::Custom(4001),
                                count: 3,
                                order: Some(1),
                            },
                            Reaction {
                                key: "🔥".into(),
                                count: 1,
                                order: None,
                            },
                        ]
                        .into()
                    } else {
                        Box::default()
                    };
                });
            }
        }
    }
}

pub(super) fn burst(id: i64, thumb: bool) -> &'static [u8] {
    let index = match id {
        101 | 110 | 111 | 112 => 0,
        102 | 107 | 109 => 1,
        103 | 117 => 2,
        104 | 108 | 114 | 116 => 3,
        105 | 113 | 115 => 4,
        _ => 5,
    };
    let samples: [(&[u8], &[u8]); 6] = [
        (
            include_bytes!("../../../assets/burst0.tgs"),
            include_bytes!("../../../assets/burst0.png"),
        ),
        (
            include_bytes!("../../../assets/burst1.tgs"),
            include_bytes!("../../../assets/burst1.png"),
        ),
        (
            include_bytes!("../../../assets/burst2.tgs"),
            include_bytes!("../../../assets/burst2.png"),
        ),
        (
            include_bytes!("../../../assets/burst3.tgs"),
            include_bytes!("../../../assets/burst3.png"),
        ),
        (
            include_bytes!("../../../assets/burst4.tgs"),
            include_bytes!("../../../assets/burst4.png"),
        ),
        (
            include_bytes!("../../../assets/burst5.tgs"),
            include_bytes!("../../../assets/burst5.png"),
        ),
    ];
    if thumb {
        samples[index].1
    } else {
        samples[index].0
    }
}
fn sample_clip(doc: i64) -> &'static [u8] {
    if (5101..=5118).contains(&doc) {
        return burst(doc - 5000, false);
    }
    if matches!(doc, 23 | 31..=35 | 4009) {
        include_bytes!("../../../assets/ribbon.webm")
    } else {
        include_bytes!("../../../assets/orbit.tgs")
    }
}
