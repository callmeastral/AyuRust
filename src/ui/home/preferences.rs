use super::*;
mod appearance;
use appearance::deleted_mark_editor;
mod buttons;
mod catalog;
pub(super) use catalog::wrong_layout;
mod controls;
mod emoji_install;
mod finder;
pub(super) use controls::Form;
pub(super) use emoji_install::EmojiInstall;
pub(super) use finder::Finder;

const PANELS: [(SettingsPage, Icon, &str); 8] = [
    (SettingsPage::Appearance, Icon::Sun, "Оформление"),
    (SettingsPage::Motion, Icon::Sliders, "Прокрутка"),
    (SettingsPage::Chat, Icon::Chat, "Сообщения"),
    (SettingsPage::Privacy, Icon::Shield, "Приватность"),
    (SettingsPage::Filters, Icon::Filter, "Папки и фильтры"),
    (SettingsPage::Buttons, Icon::Window, "Кнопки и меню"),
    (SettingsPage::Profiles, Icon::User, "Профили"),
    (SettingsPage::About, Icon::Info, "О приложении"),
];

impl Desk {
    pub(super) fn settings(&mut self, page: SettingsPage) {
        self.settings_find = Finder::default();
        self.settings_page = page;
        self.sheet = Sheet::Settings;
        self.settings_scroll.jump(0.);
    }
    pub(super) fn preferences(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        prefs: &mut Prefs,
        t: Theme,
        perf: &Perf,
    ) {
        let p = ui.painter().clone();
        let wide = r.width() >= 645. && r.height() >= 504.;
        let nav_width = if wide { 194. } else { 0. };
        let xx = r.left() + nav_width;
        let top = r.top();
        let page = self.settings_page;
        let title = PANELS
            .iter()
            .find(|v| v.0 == page)
            .map_or("Настройки", |v| v.2);
        if wide {
            let rail = xy(r.left(), top, nav_width, r.height());
            p.rect_filled(
                rail,
                CornerRadius {
                    nw: 19,
                    sw: 19,
                    ne: 0,
                    se: 0,
                },
                t.rail,
            );
            text(
                &p,
                rail.left_top() + vec2(20., 34.),
                Align2::LEFT_CENTER,
                "Настройки",
                bold(19.),
                t.text,
            );
            for (i, (section, g, title)) in PANELS.iter().enumerate() {
                let row = xy(
                    rail.left() + 10.,
                    top + 74. + i as f32 * 47.,
                    nav_width - 20.,
                    42.,
                );
                let res = hit(ui, ("page", i), row);
                if res.hovered() || *section == page {
                    p.rect_filled(
                        row,
                        10,
                        if *section == page {
                            t.selected
                        } else {
                            t.hover
                        },
                    );
                }
                let color = if *section == page { t.accent } else { t.soft };
                icon(&p, *g, row.left_center() + vec2(22., 0.), 19., color);
                text(
                    &p,
                    row.left_center() + vec2(42., 0.),
                    Align2::LEFT_CENTER,
                    title,
                    if page == *section {
                        bold(14.)
                    } else {
                        normal(14.)
                    },
                    color,
                );
                if res.clicked() {
                    self.settings(*section);
                }
            }
            let note = if self.offline() {
                "Деморежим"
            } else {
                "Telegram API"
            };
            text(
                &p,
                rail.left_bottom() + vec2(21., -28.),
                Align2::LEFT_CENTER,
                note,
                normal(12.),
                t.dim,
            );
        }
        let center_y = r.top() + 32.;
        let area = Rect::from_min_max(pos2(xx, top + 65.), r.max - vec2(0., 12.));
        p.hline(area.x_range(), area.top() - 1., Stroke::new(1., t.border));
        if icon_button(
            ui,
            "exit",
            pos2(r.right() - 29., center_y),
            Icon::Close,
            "Закрыть",
            t,
        )
        .clicked()
        {
            self.sheet = Sheet::None;
        }
        if self.finder(ui, r, area, t, prefs, wide) {
            return;
        }
        line(
            &p,
            pos2(xx + 23., center_y),
            area.width() - if wide { 216. } else { 163. },
            title,
            bold(21.),
            t.text,
        );
        if !wide {
            let menu = icon_button(
                ui,
                "pages",
                pos2(r.right() - 72., center_y),
                Icon::Menu,
                "Разделы настроек",
                t,
            );
            Popup::menu(&menu).show(|ui| {
                for (section, g, label) in PANELS {
                    if super::sidebar::menu_item(ui, g, label, false) {
                        self.settings(section);
                    }
                }
            });
        }
        let mut inner = child(ui, ("settings-page", page as u8), area);
        if !Popup::is_any_open(ui.ctx()) {
            scroll_input(
                &inner,
                area,
                &mut self.settings_scroll,
                prefs.motion(),
                true,
            );
        }
        let y = area.top() - self.settings_scroll.offset() as f32;
        let mut form = Form::new(&mut inner, area, y, t);
        form.anchor = self.settings_find.anchor();
        match page {
            SettingsPage::Appearance => self.appearance(&mut form, prefs),
            SettingsPage::Motion => self.motion_form(&mut form, prefs),
            SettingsPage::Chat => self.chat_form(&mut form, prefs),
            SettingsPage::Buttons => self.button_form(&mut form, prefs),
            SettingsPage::Privacy => self.privacy_form(&mut form, prefs),
            SettingsPage::Filters => self.filter_form(&mut form, prefs),
            SettingsPage::Profiles => self.profiles_form(&mut form, prefs, perf.opts.demo),
            SettingsPage::About => self.about_form(&mut form, perf),
        }
        let extent = (form.y - y + 16.).max(0.);
        let found = form.found.or(form.parent);
        let old = self.settings_scroll.offset();
        self.settings_scroll
            .resize(extent as f64, area.height() as f64);
        self.settings_find
            .locate(inner.painter(), area, found, &mut self.settings_scroll, t);
        if old != self.settings_scroll.offset() {
            ui.ctx().request_repaint();
        }
        scrollbar(&inner, "prefs-bar", area, &mut self.settings_scroll, t);
    }

    fn appearance(&mut self, f: &mut Form, prefs: &mut Prefs) {
        let mut style = prefs.style();
        self.design_preview(f, &style, prefs);
        let index = if prefs.follow_system {
            2
        } else {
            usize::from(prefs.dark)
        };
        if let Some(choice) = f.choice("Тема", &["Светлая", "Тёмная", "Windows"], index)
        {
            prefs.follow_system = choice == 2;
            if choice < 2 {
                prefs.dark = choice == 1;
            } else if let Some(mode) = f.ui.ctx().system_theme() {
                prefs.dark = mode == egui::Theme::Dark;
            }
        }
        self.design_controls(f, &mut style, prefs);
        prefs.set_style(style);
        f.switch(
            "Темы и фоны Telegram",
            "Показывать оформление, выбранное в чате",
            &mut prefs.shared_themes,
        );
        if f.action(Icon::CodeText, "Шрифт и интервалы", false) {
            self.open_lettering(prefs);
            return;
        }
        f.slider(
            "Размер текста",
            format!("{:.0} пт", prefs.font_size),
            &mut prefs.font_size,
            12.0..=24.,
            1.,
        );
        let mut radius = prefs.bubble_radius as f32;
        f.slider(
            "Скругление сообщений",
            format!("{radius:.0}"),
            &mut radius,
            0.0..=28.,
            1.,
        );
        prefs.bubble_radius = radius.round() as u8;
        f.slider(
            "Ширина сообщений",
            format!("{:.0}%", prefs.max_width * 100.),
            &mut prefs.max_width,
            0.50..=0.96,
            0.01,
        );
        f.slider(
            "Скругление аватаров",
            format!("{:.0}%", prefs.avatar_rounding * 100.),
            &mut prefs.avatar_rounding,
            0.0..=1.,
            0.05,
        );
        f.switch("Хвостики сообщений", "", &mut prefs.tail);
        f.switch(
            "Одинаковые углы",
            "У сообщений одного автора подряд",
            &mut prefs.same_corners,
        );
        use crate::settings::ReplyStyle;
        if let Some(i) = f.choice(
            "Ответы и цитаты",
            &["Кратко", "Карточка", "Цвет"],
            prefs.reply_style as usize,
        ) {
            prefs.reply_style = [
                ReplyStyle::Simple,
                ReplyStyle::Classic,
                ReplyStyle::Colorful,
            ][i];
        }
        f.switch(
            "Значки у времени",
            "Просмотры, закрепление и правки",
            &mut prefs.info_icons,
        );
        f.switch(
            "Только аватары в списке чатов",
            &prefs
                .hotkeys
                .tip(Hotkey::Avatars, "В широком окне · Ctrl+Shift+E"),
            &mut prefs.avatars_only,
        );
        f.switch("Компактный список чатов", "", &mut prefs.compact);
        if !prefs.compact {
            f.slider(
                "Высота строки",
                format!("{:.0} пт", prefs.row_height),
                &mut prefs.row_height,
                54.0..=96.,
                1.,
            );
        }
        f.divider();
        if f.action(Icon::Refresh, "Сбросить настройки", true) {
            self.sheet = Sheet::Confirm(Confirm::ResetPrefs);
        }
    }

    fn motion_form(&mut self, f: &mut Form, prefs: &mut Prefs) {
        f.switch(
            "Smooth Scroll",
            &prefs.hotkeys.tip(
                Hotkey::Smooth,
                "Плавная прокрутка колесом мыши · Ctrl+Shift+J",
            ),
            &mut prefs.smooth,
        );
        f.note(
            "Тачпад передаёт движение напрямую. Его системная инерция сохраняется в обоих режимах.",
        );
        if prefs.smooth {
            let choice = match prefs.response_ms.round() as i32 {
                90 => 0,
                145 => 1,
                225 => 2,
                _ => 3,
            };
            if let Some(i) = f.choice("Характер движения", &["Быстро", "Баланс", "Мягко"], choice)
            {
                prefs.response_ms = [90., 145., 225.][i];
            }
            f.slider(
                "Время сглаживания",
                format!("{:.0} мс", prefs.response_ms),
                &mut prefs.response_ms,
                60.0..=320.,
                5.,
            );
        }
        f.slider(
            "Скорость колеса",
            format!("{:.2}×", prefs.wheel_scale),
            &mut prefs.wheel_scale,
            0.3..=3.,
            0.05,
        );
        f.divider();
        f.switch(
            "Анимации интерфейса",
            "Подсветка при переходе к сообщению",
            &mut prefs.animate,
        );
        f.switch(
            "Анимированные стикеры",
            "TGS и WebM в чате и при наведении в наборе",
            &mut prefs.animate_stickers,
        );
        f.switch(
            "Эффекты сообщений",
            "Один раз для новых личных сообщений",
            &mut prefs.animate_effects,
        );
        use crate::settings::PeekMode;
        f.divider();
        let current = match prefs.peek {
            PeekMode::Off => 0,
            PeekMode::Hold => 1,
            PeekMode::Alt => 2,
        };
        if let Some(i) = f.choice(
            "Быстрый просмотр",
            &["Выкл.", "Удержание", "Alt + клик"],
            current,
        ) {
            prefs.peek = [PeekMode::Off, PeekMode::Hold, PeekMode::Alt][i];
        }
        if prefs.peek == PeekMode::Hold {
            f.slider(
                "Задержка просмотра",
                format!("{:.0} мс", prefs.peek_delay_ms),
                &mut prefs.peek_delay_ms,
                180.0..=750.,
                10.,
            );
            f.note("Удерживайте левую кнопку на фото, стикере или видео. С зажатым Alt просмотр начнётся сразу.");
        } else if prefs.peek == PeekMode::Alt {
            f.note("Зажмите Alt и удерживайте левую кнопку на фото, стикере или видео.");
        }
        if prefs.peek != PeekMode::Off {
            f.note("В панели стикеров и GIF проведите по соседним вариантам. Отпустите кнопку, чтобы закрыть просмотр без отправки.");
            f.switch(
                "Реакция при просмотре",
                "Перетащите курсор на реакцию и отпустите",
                &mut prefs.peek_react,
            );
        }
        f.divider();
        f.switch(
            "Счётчик кадров",
            "Частота перерисовки во время движения",
            &mut prefs.show_fps,
        );
        f.note("Клиент запрашивает кадры по мере необходимости. На неподвижном экране частота может снижаться.");
        if f.action(Icon::Refresh, "Вернуть исходную прокрутку", false) {
            let p = Prefs::default();
            prefs.smooth = p.smooth;
            prefs.response_ms = p.response_ms;
            prefs.wheel_scale = p.wheel_scale;
        }
    }

    fn chat_form(&mut self, f: &mut Form, p: &mut Prefs) {
        if let Some(i) = f.choice(
            "Отправлять сообщение",
            &["Enter", "Ctrl + Enter"],
            usize::from(!p.send_enter),
        ) {
            p.send_enter = i == 0;
        }
        f.switch("Без звука", "По умолчанию отправлять тихо", &mut p.silent);
        if f.switch(
            "Черновики в Telegram",
            "Только обычный текст в основном чате",
            &mut self.local.cloud_drafts,
        ) {
            self.update_draft_setting();
        }
        f.switch("Предпросмотр ссылок", "", &mut p.link_preview);
        f.switch(
            "Подсказки при вводе",
            "Упоминания, хештеги, эмодзи и команды ботов",
            &mut p.suggest,
        );
        f.switch(
            "Панель форматирования",
            "Показывать при выделении текста",
            &mut p.format_bar,
        );
        f.switch(
            "Разметка Markdown",
            "Только для текста без ручного оформления",
            &mut p.send_markdown,
        );
        f.switch("Время с секундами", "", &mut p.seconds);
        if let Some(i) = f.choice(
            "Кнопка внизу канала",
            &["Скрыть", "Уведомления", "Обсуждение"],
            p.channel_button as usize,
        ) {
            use crate::settings::ChannelButton::*;
            p.channel_button = [Hidden, Mute, Discuss][i];
        }
        if let Some(i) = f.choice(
            "Показывать ID собеседника",
            &["Нет", "Telegram", "Bot API"],
            p.peer_id as usize,
        ) {
            p.peer_id = [IdFormat::Hidden, IdFormat::Telegram, IdFormat::BotApi][i];
        }
        f.header("Пометка изменённого сообщения");
        let r = f.row(41.);
        if field(
            f.ui,
            "edit-label",
            r,
            &mut p.edited_mark,
            "изм.",
            false,
            f.t,
        )
        .changed()
        {
            p.edited_mark = p.edited_mark.chars().take(18).collect();
        }
        f.header("Продолжение воспроизведения");
        let mut enabled = self.local.playback.enabled;
        if f.switch(
            "Запоминать позицию",
            "Только на этом устройстве",
            &mut enabled,
        ) {
            self.playback_enabled(enabled);
        }
        f.note("Для видео и голосовых от минуты, музыки и подкастов от 10 минут. При отключении сохранённые позиции удаляются.");
        if enabled && !p.streamer {
            let count = self.local.playback.count();
            f.note("До 128 позиций на 30 дней. Защищённые и временные вложения пропускаются.");
            if count > 0 && f.action(Icon::Trash, &format!("Очистить позиции · {count}"), true)
            {
                self.local.playback.clear();
                self.changed();
                self.notify("Сохранённые позиции удалены");
            }
        }
        f.header("Аудиоплеер");
        for (title, speed) in [
            ("Скорость голосовых", &mut p.voice_speed),
            ("Скорость музыки", &mut p.music_speed),
        ] {
            let mut v = *speed as f32;
            f.slider(title, format!("{}×", v / 100.), &mut v, 50.0..=200., 5.);
            *speed = v.round() as u32;
        }
        let mut volume = p.player_volume as f32;
        f.slider(
            "Громкость плеера",
            format!("{}%", p.player_volume),
            &mut volume,
            0.0..=100.,
            1.,
        );
        p.player_volume = volume.round() as u32;
        f.header("Стикеры и эмодзи");
        self.emoji_picker_style(f, p);
        f.switch(
            "Панель при наведении",
            "Наведите на смайлик. Щелчок оставит панель открытой",
            &mut p.hover_picker,
        );
        f.switch(
            "Стикеры по эмодзи",
            "Показывать недавние и любимые для одного эмодзи",
            &mut p.sticker_hints,
        );
        f.switch(
            "Поиск при вводе",
            "Искать стикеры и GIF через полсекунды после ввода",
            &mut p.media_search_as_you_type,
        );
        if p.media_search_as_you_type {
            f.note("Слова из поиска увидит Telegram, а для GIF — ещё и поисковый бот. Вставка из буфера сама по себе поиск не запускает.");
        }
        f.switch(
            "Крупные эмодзи",
            "Если в сообщении от одного до трёх эмодзи",
            &mut p.large_emoji,
        );
        f.switch(
            "Только мои наборы",
            "Скрывать рекомендации в панели и реакциях",
            &mut p.only_added_sets,
        );
        if !p.streamer && f.action(Icon::Emoji, "Управление наборами", false) {
            self.open_packs(false, p);
        }
        f.header("Подтверждение перед отправкой");
        f.switch(
            "Быстрая панель",
            "Предпросмотр стикеров и GIF перед отправкой",
            &mut p.confirm_quick_media,
        );
        f.switch("Стикеры в каталоге", "", &mut p.confirm_stickers);
        f.switch("GIF в каталоге", "", &mut p.confirm_gifs);
        f.header("Реакции");
        if let Some(id) = self.local.quick_custom {
            let label = format!(
                "Из набора {} · сбросить",
                self.images.emoji_alt(id).unwrap_or("✦")
            );
            if f.action(Icon::Emoji, &label, false) {
                self.local.quick_custom = None;
                self.changed();
            }
        }
        let mut emoji = vec!["❤", "👍", "🔥", "😁", "👏", "🎉"];
        if !emoji.contains(&p.quick_reaction.as_str()) {
            emoji.push(&p.quick_reaction);
        }
        let quick = emoji
            .iter()
            .position(|s| *s == p.quick_reaction)
            .unwrap_or_default();
        if let Some(i) = f.choice(
            if self.local.quick_custom.is_some() {
                "Обычная реакция"
            } else {
                "Двойной щелчок"
            },
            &emoji,
            quick,
        ) {
            p.quick_reaction = emoji[i].into();
            if self.local.quick_custom.take().is_some() {
                self.changed();
            }
        }
        for (i, name) in ["Личные чаты", "Группы", "Каналы"].iter().enumerate()
        {
            f.switch(name, "", &mut p.show_reactions[i]);
        }
        f.divider();
        if f.action(Icon::Window, "Кнопки и меню", false) {
            self.settings(SettingsPage::Buttons);
        }
    }

    fn privacy_form(&mut self, f: &mut Form, p: &mut Prefs) {
        f.header("Защита профиля");
        if let Some(profile) = &self.profile {
            let locked = profile.unlocked();
            if f.action(
                Icon::Lock,
                if locked {
                    "Изменить локальный пароль"
                } else {
                    "Задать локальный пароль"
                },
                false,
            ) {
                self.sheet = Sheet::Passcode;
            }
            if locked {
                if f.action(Icon::Shield, "Заблокировать  ·  Ctrl+L", false) {
                    self.navigation = Navigation::Lock;
                }
                let times = [0, 1, 5, 15, 60];
                if let Some(n) = f.choice(
                    "Автоблокировка при бездействии",
                    &["Нет", "1 м", "5 м", "15 м", "1 ч"],
                    times
                        .iter()
                        .position(|n| *n == p.auto_lock_minutes)
                        .unwrap_or(2),
                ) {
                    p.auto_lock_minutes = times[n];
                }
            }
        } else {
            f.note("Локальный пароль можно установить после входа в Telegram.");
        }
        f.header("Удалённые сообщения");
        if self.storage_error {
            f.note("Хранилище профиля недоступно. Сохранение выключено.");
        } else {
            if f.switch(
                "Сохранять удалённый текст",
                "Виден в чате только на этом компьютере",
                &mut self.local.copies.enabled,
            ) {
                self.prune_recent(p);
                self.viewport.invalidate();
                self.changed();
                self.flush();
            }
            if self.local.copies.enabled
                && f.switch(
                    "Показывать удалённые вложения",
                    "Тип вложения и миниатюра из памяти",
                    &mut self.local.copies.media,
                )
            {
                self.recent_text.clear();
                self.prune_recent(p);
                self.viewport.invalidate();
                self.changed();
                self.flush();
            }
            if self.local.copies.enabled && self.local.copies.media {
                f.note("В историю попадут тип вложения и подпись. Уже загруженные миниатюры останутся в памяти до блокировки, смены профиля или закрытия клиента. Файлы не сохраняются.");
            }
            f.switch(
                "Полупрозрачные копии",
                "Приглушать удалённые сообщения в чате",
                &mut p.fade_deleted,
            );
            if p.fade_deleted {
                let mut percent = f32::from(p.deleted_opacity);
                f.slider(
                    "Непрозрачность копий",
                    format!("{percent:.0} %"),
                    &mut percent,
                    35.0..=95.,
                    5.,
                );
                p.deleted_opacity = percent.round() as u8;
            }
            deleted_mark_editor(f, p);
            self.deleted_preview(f, p);
            f.note("Только полученные входящие сообщения без таймеров, спойлеров и защиты. До 512 копий и 2 МБ на профиль. При выключении копии остаются в списке.");
            if self.local.copies.enabled && !p.streamer {
                f.note("Недавний текст из тем и неоткрытых чатов до 10 минут остаётся в памяти. Блокировка и выключение записи очищают буфер.");
            }
            if p.streamer {
                f.note("В режиме стримера запись и просмотр копий приостановлены.");
            } else {
                if f.action(Icon::Trash, "Посмотреть или очистить копии", false)
                {
                    self.sheet = Sheet::Copies(None, None);
                }
                if let Some(keys) = p.hotkeys.get(Hotkey::DeletedCopies) {
                    f.note(&format!(
                        "{} открывает поиск в копиях текущего чата или темы.",
                        keys.label()
                    ));
                }
            }
        }
        if !self.storage_error {
            f.header("История изменений");
            if f.switch(
                "Сохранять правки",
                "Предыдущий текст входящих сообщений",
                &mut self.local.revisions.enabled,
            ) {
                self.changed();
                self.flush();
            }
            f.note("Правой кнопкой по сообщению → История изменений. До 20 версий сообщения, 256 записей и 1 МБ на профиль. При удалении сообщения предыдущие версии стираются.");
            if !p.streamer
                && !self.local.revisions.is_empty()
                && f.action(Icon::Trash, "Очистить историю изменений", false)
            {
                self.sheet = Sheet::Confirm(Confirm::ClearRevisions(None));
            }
        }
        f.header("В Telegram");
        if f.action(Icon::Shield, "Кто видит мои данные", false) {
            self.open_privacy(None);
        }
        if f.action(Icon::User, "Заблокированные пользователи", false) {
            self.open_blocked(0);
        }
        f.header("Личные звонки");
        f.switch(
            "Входящие звонки",
            "Принимать вызовы на этом компьютере",
            &mut p.incoming_calls,
        );
        f.switch(
            "Начинать без микрофона",
            "Включить его можно во время разговора",
            &mut p.join_muted,
        );
        f.note("Экспериментальная связь через серверы Telegram. Отключена при SOCKS5, блокировке и в режиме стримера.");
        f.header("Отображение");
        f.switch(
            "Режим стримера",
            &p.hotkeys
                .tip(Hotkey::Streamer, "Быстрое переключение · Ctrl+Shift+S"),
            &mut p.streamer,
        );
        f.note("Скрывает имена, аватары и содержимое переписки в окне. Перед трансляцией закройте открытые формы и черновики.");
        f.switch(
            "Текст в списке чатов",
            "Показывать последнее сообщение",
            &mut p.show_previews,
        );
        f.switch(
            "Эмодзи-статусы и Premium",
            "Рядом с именами в чате и профиле",
            &mut p.show_status_emoji,
        );
        f.switch("Счётчики непрочитанного", "", &mut p.counters);
        f.switch(
            "Индикатор на панели",
            "Точка на значке чатов",
            &mut p.unread_badge,
        );
        f.switch(
            "Сигнал о сообщении",
            "Подсветить окно на панели задач",
            &mut p.notify,
        );
        #[cfg(windows)]
        {
            f.header("Область уведомлений Windows");
            f.switch(
                "Значок в трее",
                "Быстрый доступ к клиенту и смене темы",
                &mut p.tray,
            );
            if p.tray {
                f.switch(
                    "Сворачивать при закрытии",
                    "Выйти можно через меню значка",
                    &mut p.close_to_tray,
                );
                f.switch(
                    "Баннеры Windows",
                    "Когда окно не в фокусе",
                    &mut p.tray_alerts,
                );
                if p.tray_alerts {
                    f.switch(
                        "Имя и текст в уведомлении",
                        "Могут остаться в центре уведомлений",
                        &mut p.alert_text,
                    );
                    f.switch(
                        "Системный звук",
                        "Кроме сообщений без звука",
                        &mut p.alert_sound,
                    );
                }
            }
        }
        f.header("Автозагрузка");
        f.switch(
            "Аватары",
            "Загружать только для видимых чатов",
            &mut p.auto_avatars,
        );
        f.switch(
            "Истории",
            "Показывать над списком чатов и в архиве",
            &mut p.stories,
        );
        f.switch(
            "Миниатюры и фотографии",
            "Загружать в видимой части переписки",
            &mut p.auto_photos,
        );
        f.header("Автовоспроизведение");
        f.switch(
            "GIF в ленте",
            "Анимации GIF и MP4 без звука",
            &mut p.play_gifs,
        );
        f.switch(
            "Видео в ленте",
            "Обычные ролики и видео в альбомах",
            &mut p.play_videos,
        );
        f.switch(
            "Кружки в ленте",
            "Без звука и отметки о просмотре",
            &mut p.play_rounds,
        );
        f.switch(
            "Только при наведении",
            "Запускать под указателем мыши",
            &mut p.hover_clips,
        );
        f.note("Автовоспроизведение требует включённых миниатюр. В фокусе загружаются до двух видимых роликов по 4 МБ и до 60 секунд каждый. Временные вложения и спойлеры пропускаются.");
        f.note("Предпросмотр хранится в памяти. Для сохранения оригинала выберите «Сохранить как…» в меню сообщения.");
    }

    fn filter_form(&mut self, f: &mut Form, p: &mut Prefs) {
        f.header("Папки Telegram");
        let mut selected = None;
        for folder in &self.folders {
            let title = if p.streamer {
                "Папка"
            } else {
                folder.title.as_str()
            };
            let label = if folder.shared {
                format!("{title} · общая")
            } else {
                title.into()
            };
            if f.item(
                if folder.shared {
                    Icon::People
                } else {
                    Icon::Folder
                },
                &label,
                false,
            ) {
                selected = Some(folder.id);
            }
        }
        if let Some(id) = selected {
            self.edit_cloud(Some(id));
        }
        if f.action(Icon::Plus, "Создать папку Telegram", false) {
            self.edit_cloud(None);
        }
        if !self.offline() && f.action(Icon::Refresh, "Обновить папки", false) {
            self.refresh_folders();
        }
        f.note(
            "Папки Telegram видны на всех ваших устройствах. Общие папки доступны для просмотра.",
        );
        f.header("Локальные папки");
        let mut edit = None;
        for (i, folder) in self.local.groups.iter().enumerate() {
            let label = format!(
                "{} · {}",
                if p.streamer {
                    "Папка"
                } else {
                    &folder.title
                },
                folder.peers.len()
            );
            if f.item(Icon::Folder, &label, false) {
                edit = Some(i);
            }
        }
        if let Some(i) = edit {
            self.tools.query = self.local.groups[i].title.clone();
            self.tools.peers = self.local.groups[i].peers.clone();
            self.sheet = Sheet::Folder(Some(i));
        }
        if f.action(Icon::Plus, "Создать локальную папку", false) {
            self.tools.query.clear();
            self.tools.peers.clear();
            self.sheet = Sheet::Folder(None);
        }
        f.divider();
        if f.switch(
            "Фильтр по словам",
            "Скрыть совпадения в группах и каналах",
            &mut p.filters_enabled,
        ) {
            self.viewport.invalidate();
        }
        if f.switch("Фильтровать личные чаты", "", &mut p.filter_private) {
            self.viewport.invalidate();
        }
        f.switch(
            "Фильтр Zalgo",
            "Убирать повторяющиеся надстрочные знаки",
            &mut p.filter_zalgo,
        );
        let mut del = None;
        for (i, keyword) in self.local.keywords.iter().enumerate() {
            if f.item(Icon::Trash, keyword, false) {
                del = Some(i);
            }
        }
        if let Some(i) = del {
            self.local.keywords.remove(i);
            self.viewport.invalidate();
            self.changed();
        }
        if f.action(Icon::Plus, "Добавить слово или фразу", false) {
            self.tools.keyword.clear();
            self.sheet = Sheet::AddFilter;
        }
        let n = self.local.hidden.len();
        if n > 0
            && f.action(
                Icon::Eye,
                &format!("Вернуть скрытые сообщения · {n}"),
                false,
            )
        {
            self.sheet = Sheet::Confirm(Confirm::ClearHidden);
        }
    }

    fn profiles_form(&mut self, f: &mut Form, prefs: &Prefs, standalone: bool) {
        if !prefs.streamer && f.action(Icon::Emoji, "Эмодзи-статус", false) {
            self.open_status(prefs, None);
        }
        if !prefs.streamer && f.action(Icon::Sun, "Цвет имени и профиля", false) {
            self.open_accents(self.me, prefs);
        }
        if f.action(
            Icon::People,
            &prefs
                .hotkeys
                .tip(Hotkey::Profiles, "Аккаунты · Ctrl+Shift+A"),
            false,
        ) {
            self.open_profiles();
        }
        if self.offline() {
            f.header("Деморежим");
            f.note(
                if standalone {"Чаты вымышлены. Чтобы войти в Telegram, закройте демо и откройте обычный AyuRust. Изменения в демо не сохраняются."} else {"Чаты вымышлены. При выходе из демо вы вернётесь к экрану входа со своими настройками."},
            );
            if f.action(Icon::Play, "Примеры AyuRust", false) {
                self.sheet = Sheet::Examples;
            }
            if f.action(Icon::LogOut, "Выйти из деморежима", false) {
                self.navigation = Navigation::Login;
            }
            return;
        }
        if !prefs.streamer {
            f.header(&self.name);
            if f.action(Icon::Pen, "Изменить профиль", false) {
                self.edit_personal();
            }
        }
        if self.profile.as_ref().is_some_and(Profile::unlocked) {
            f.note("Профиль с локальным паролем закрывается при смене аккаунта.");
        } else if f.switch(
            "Оставлять на связи",
            "Фоновые чаты и уведомления до закрытия AyuRust",
            &mut self.local.stay_connected,
        ) {
            self.changed();
        }
        f.header("Сменить профиль");
        for i in 0..crate::storage::MAX_PROFILES {
            let current = i == prefs.profile;
            let stored = self.slots[i as usize];
            let suffix = if current {
                " · активен"
            } else if self.accounts.cards[i as usize].is_some() {
                " · в фоне"
            } else if stored {
                " · сохранён"
            } else {
                " · войти"
            };
            if f.action(
                if current { Icon::Check } else { Icon::User },
                &format!("Профиль {}{suffix}", i + 1),
                false,
            ) && !current
            {
                self.navigation = Navigation::Switch(i);
            }
        }
        f.note("У каждого аккаунта отдельные сессия, черновики и папки. В фоновом профиле звонки приостановлены, новые сообщения остаются непрочитанными.");
        f.divider();
        if f.action(Icon::LogOut, "Выйти из аккаунта", true) {
            self.sheet = Sheet::Confirm(Confirm::Logout);
        }
    }
    fn about_form(&mut self, f: &mut Form, perf: &Perf) {
        f.header(concat!("AyuRust ", env!("CARGO_PKG_VERSION")));
        f.note("Независимый клиент Telegram на Rust. Идеи настроек и сценарии взаимодействия взяты из AyuGram Desktop.");
        f.header("Отрисовка");
        f.note(&perf.renderer);
        f.note(
            "Интерфейс использует egui и wgpu. Протокол Telegram реализует библиотека grammers.",
        );
        f.divider();
        if f.action(Icon::Hash, "Горячие клавиши", false) {
            self.sheet = Sheet::Shortcuts;
        }
        if f.action(Icon::Link, "AyuGram Desktop на GitHub", false) {
            self.open_link("https://github.com/AyuGram/AyuGramDesktop".into());
        }
        if f.action(Icon::Link, "Условия Telegram API", false) {
            self.open_link("https://core.telegram.org/api/terms".into());
        }
    }
}
