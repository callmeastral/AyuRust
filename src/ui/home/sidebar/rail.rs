use super::*;
use crate::settings::Shortcut;

impl Shortcut {
    pub(in crate::ui::home) fn glyph(self) -> Icon {
        match self {
            Self::Contacts => Icon::User,
            Self::Saved => Icon::Saved,
            Self::Favorites => Icon::Star,
            Self::Archive => Icon::Archive,
            Self::Calls => Icon::Phone,
            Self::Unread => Icon::Bell,
            Self::Bots => Icon::CodeText,
            Self::Search => Icon::Search,
            Self::NewGroup => Icon::People,
            Self::NewChannel => Icon::Plus,
            Self::Profile => Icon::Pen,
        }
    }
}

impl Desk {
    fn shortcut(&mut self, key: Shortcut) {
        match key {
            Shortcut::Contacts => self.open_contacts(),
            Shortcut::Saved => self.select(self.me),
            Shortcut::Favorites => self.choose(Section::Favorites),
            Shortcut::Archive => self.choose(Section::Archive),
            Shortcut::Calls => self.open_calls(None, false),
            Shortcut::Unread => self.choose(Section::Unread),
            Shortcut::Bots => self.choose(Section::Bots),
            Shortcut::Search => self.open_directory(false),
            Shortcut::NewGroup => self.begin_create(false),
            Shortcut::NewChannel => self.begin_create(true),
            Shortcut::Profile => self.edit_personal(),
        }
    }

    fn current_shortcut(&self, key: Shortcut) -> bool {
        match key {
            Shortcut::Contacts => matches!(self.sheet, Sheet::Contacts),
            Shortcut::Saved => self.active == Some(self.me),
            Shortcut::Favorites => self.filter == Section::Favorites,
            Shortcut::Archive => self.filter == Section::Archive,
            Shortcut::Calls => matches!(self.sheet, Sheet::Calls),
            Shortcut::Unread => self.filter == Section::Unread,
            Shortcut::Bots => self.filter == Section::Bots,
            Shortcut::Search => matches!(self.sheet, Sheet::Directory),
            Shortcut::NewGroup => matches!(self.sheet, Sheet::Create(false)),
            Shortcut::NewChannel => matches!(self.sheet, Sheet::Create(true)),
            Shortcut::Profile => false,
        }
    }

    fn nav_menu(&mut self, ui: &mut Ui, prefs: &mut Prefs, skip: usize, compact: bool) {
        let cap = (ui.ctx().content_rect().height() - 106.).max(240.);
        ScrollArea::vertical().max_height(cap).show(ui, |ui| {
            if menu_item(ui, Icon::People, "Аккаунты", false) {
                self.open_profiles();
            }
            if compact && menu_item(ui, Icon::Chat, "Все чаты", false) {
                self.choose(Section::All);
            }
            for key in prefs.buttons.shown(prefs.streamer).skip(skip) {
                if menu_item(ui, key.glyph(), key.label(), false) {
                    self.shortcut(key);
                }
            }
            ui.separator();
            if compact {
                if prefs.buttons.streamer
                    && menu_item(
                        ui,
                        if prefs.streamer {
                            Icon::EyeOff
                        } else {
                            Icon::Eye
                        },
                        "Режим стримера",
                        false,
                    )
                {
                    prefs.streamer = !prefs.streamer;
                }
                if prefs.buttons.theme
                    && menu_item(
                        ui,
                        if prefs.dark { Icon::Sun } else { Icon::Moon },
                        "Сменить тему",
                        false,
                    )
                {
                    prefs.flip_dark();
                }
                if menu_item(ui, Icon::Settings, "Настройки", false) {
                    self.settings(SettingsPage::Appearance);
                }
            }
            if self.virtual_width >= 740.
                && menu_item(
                    ui,
                    if prefs.avatars_only {
                        Icon::ExpandSidebar
                    } else {
                        Icon::CollapseSidebar
                    },
                    if prefs.avatars_only {
                        "Вернуть названия чатов"
                    } else {
                        "Только аватары"
                    },
                    false,
                )
            {
                prefs.avatars_only = !prefs.avatars_only;
                self.end_dialog_search(ui.ctx());
            }
            if self.offline() && menu_item(ui, Icon::Play, "Примеры AyuRust", false) {
                self.sheet = Sheet::Examples;
            }
            if menu_item(ui, Icon::Sliders, "Настроить кнопки", false) {
                self.settings(SettingsPage::Buttons);
            }
        });
    }

    pub(super) fn compact_menu(&mut self, ui: &mut Ui, at: Pos2, prefs: &mut Prefs, t: Theme) {
        let owner = icon_button(ui, "small-menu", at, Icon::Menu, "Главное меню", t);
        Popup::menu(&owner).show(|ui| self.nav_menu(ui, prefs, 0, true));
    }

    pub(in crate::ui::home) fn rail(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        prefs: &mut Prefs,
        t: Theme,
        logo: &TextureHandle,
    ) {
        let p = ui.painter().clone();
        p.rect_filled(r, 0, t.rail);
        let center = r.center().x;
        let mark = centered(pos2(center, r.top() + 35.), 36., 36.);
        p.image(logo.id(), mark, uv(), Color32::WHITE);
        let home = hit(ui, "home", mark).on_hover_text("AyuRust · ПКМ для меню");
        if home.clicked() {
            self.choose(Section::All);
        }
        home.context_menu(|ui| self.nav_menu(ui, prefs, 0, true));

        let mut bottom = r.bottom() - 43.;
        if icon_button(
            ui,
            "rail-settings",
            pos2(center, bottom),
            Icon::Settings,
            &prefs.hotkeys.tip(Hotkey::Settings, "Настройки · Ctrl+,"),
            t,
        )
        .clicked()
        {
            self.settings(SettingsPage::Appearance);
        }
        if prefs.buttons.theme {
            bottom -= 48.;
            if icon_button(
                ui,
                "rail-theme",
                pos2(center, bottom),
                if t.dark { Icon::Sun } else { Icon::Moon },
                &prefs
                    .hotkeys
                    .tip(Hotkey::Theme, "Сменить тему · Ctrl+Shift+L"),
                t,
            )
            .clicked()
            {
                prefs.flip_dark();
            }
        }
        if prefs.buttons.streamer {
            bottom -= 48.;
            if icon_button(
                ui,
                "rail-stream",
                pos2(center, bottom),
                if prefs.streamer {
                    Icon::EyeOff
                } else {
                    Icon::Eye
                },
                &prefs
                    .hotkeys
                    .tip(Hotkey::Streamer, "Режим стримера · Ctrl+Shift+S"),
                t,
            )
            .clicked()
            {
                prefs.streamer = !prefs.streamer;
            }
        }
        let start = r.top() + 104.;
        let total = prefs.buttons.shown(prefs.streamer).count();
        // When the rail already overflows, keep the More menu in its
        // usual position. Accounts is always its first entry.
        if self.has_others() && (bottom - start - 48.) >= total as f32 * 46. {
            bottom -= 48.;
            let c = pos2(center, bottom);
            if icon_button(
                ui,
                "accounts-button",
                c,
                Icon::People,
                &prefs
                    .hotkeys
                    .tip(Hotkey::Profiles, "Аккаунты · Ctrl+Shift+A"),
                t,
            )
            .clicked()
            {
                self.open_profiles();
            }
            if !prefs.streamer && prefs.counters && self.accounts.other_unread() > 0 {
                let at = c + vec2(10., -10.);
                p.circle_filled(at, 6., t.rail);
                p.circle_filled(at, 4., t.accent);
            }
        }
        let available = (bottom - start - 48.).max(46.);
        let limit = (available / 46.).floor() as usize;
        let visible = if total > limit {
            limit.saturating_sub(1)
        } else {
            total
        };
        let step = (available / total.min(limit).max(1) as f32).min(54.);
        for (i, item) in std::iter::once(None)
            .chain(prefs.buttons.shown(prefs.streamer).take(visible).map(Some))
            .enumerate()
        {
            let (g, tip, selected) = item.map_or(
                (
                    Icon::Chat,
                    "Чаты",
                    self.filter == Section::All && self.active != Some(self.me),
                ),
                |key| (key.glyph(), key.label(), self.current_shortcut(key)),
            );
            let c = pos2(center, start + i as f32 * step);
            let tile = centered(c, 44., 44.);
            let resp = hit(ui, ("rail-button", item), tile).on_hover_text(tip);
            if selected || resp.hovered() {
                p.rect_filled(tile, 13, if selected { t.selected } else { t.hover });
            }
            icon(
                &p,
                g,
                c,
                23.,
                if selected {
                    t.accent
                } else if resp.hovered() {
                    t.text
                } else {
                    t.dim
                },
            );
            if i == 0 && self.badge > 0 && prefs.unread_badge && !prefs.streamer {
                let at = c + vec2(11., -10.);
                p.circle_filled(at, 5., t.rail);
                p.circle_filled(at, 3.7, t.accent);
            }
            if resp.clicked() {
                if let Some(key) = item {
                    self.shortcut(key);
                } else {
                    self.choose(Section::All);
                }
            }
        }
        if visible < total {
            let more = icon_button(
                ui,
                "rail-more",
                pos2(center, start + (visible + 1) as f32 * step),
                Icon::More,
                "Ещё",
                t,
            );
            Popup::menu(&more).show(|ui| self.nav_menu(ui, prefs, visible, false));
        }
    }
}
