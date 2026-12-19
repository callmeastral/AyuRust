use super::*;

const STEP: f32 = 64.;
impl Desk {
    pub(in crate::ui::home) fn accounts_height(&self) -> f32 {
        let n = (0..MAX_PROFILES).filter(|&i| self.known_slot(i)).count();
        257. + n as f32 * STEP
            + if n < COUNT && !self.offline() {
                52.
            } else {
                0.
            }
    }

    pub(in crate::ui::home) fn accounts_form(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
    ) {
        if prefs
            .hotkeys
            .take(ui.ctx(), Some(Hotkey::Profiles))
            .is_some()
        {
            self.sheet = Sheet::None;
            return;
        }
        if self.account_keys(ui.ctx()) {
            return;
        }
        let mut rows: Vec<u8> = (0..MAX_PROFILES).filter(|&i| self.known_slot(i)).collect();
        let free = (!self.offline())
            .then(|| (0..MAX_PROFILES).find(|i| !rows.contains(i)))
            .flatten();
        if let Some(i) = free {
            rows.push(i);
        }
        let mut activate = None;
        let input = |key| ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        let dir = if input(Key::ArrowUp) {
            -1
        } else if input(Key::ArrowDown) {
            1
        } else {
            0
        };
        if dir != 0 {
            let n = rows.len() as i32;
            let current = rows
                .iter()
                .position(|v| *v == self.accounts.cursor)
                .unwrap_or(0) as i32;
            self.accounts.cursor = rows[(current + dir).rem_euclid(n) as usize];
            self.accounts.reveal = true;
        }
        if input(Key::Enter) && rows.contains(&self.accounts.cursor) {
            activate = Some(self.accounts.cursor)
        }
        let list = Rect::from_min_max(r.min, r.max - vec2(0., 151.));
        let step = (list.height() / rows.len().max(1) as f32).clamp(46., STEP);
        let mut body = child(ui, "account-list", list);
        body.spacing_mut().item_spacing.y = 0.;
        let reveal = std::mem::take(&mut self.accounts.reveal);
        ScrollArea::vertical()
            .id_salt("choose-account")
            .show(&mut body, |u| {
                for i in rows {
                    let add = free == Some(i);
                    let (rect, _) = u.allocate_exact_size(
                        vec2(u.available_width(), if add { step.min(52.) } else { step }),
                        Sense::hover(),
                    );
                    let row = rect.shrink2(vec2(1., 2.));
                    let resp = hit(u, ("account-row", i), row);
                    if resp.clicked() {
                        activate = Some(i);
                    }
                    if i == self.accounts.cursor && reveal {
                        u.scroll_to_rect(rect, None);
                    }
                    let hot = resp.hovered() || i == self.accounts.cursor;
                    let p = u.painter();
                    if add {
                        if hot {
                            p.rect_filled(row, 12, t.hover);
                        }
                        icon(
                            p,
                            Icon::Plus,
                            row.left_center() + vec2(31., 0.),
                            21.,
                            t.accent,
                        );
                        text(
                            p,
                            row.left_center() + vec2(63., 0.),
                            Align2::LEFT_CENTER,
                            "Добавить аккаунт",
                            bold(14.),
                            t.accent,
                        );
                        continue;
                    }
                    self.profile_row(p, i, row, hot, t, prefs);
                }
            });
        if let Some(i) = activate {
            self.go_to_account(i);
            return;
        }
        let p = ui.painter().clone();
        let y = r.bottom() - 143.;
        p.hline(r.x_range(), y, Stroke::new(1., t.border));
        let locked = self.profile.as_ref().is_some_and(Profile::unlocked);
        let offline = self.offline();
        let label = if offline {
            "Демонстрационные профили"
        } else if locked {
            "Профиль с паролем"
        } else {
            "Оставлять на связи"
        };
        let desc = if offline {
            "У каждого свои чаты и черновики. Переключайтесь с помощью Ctrl+Shift+1…6."
        } else if locked {
            "При смене аккаунта соединение закроется. Для возврата понадобится локальный пароль."
        } else {
            "При смене аккаунта чаты останутся в памяти до выхода. Уведомления продолжат приходить, звонки приостановятся."
        };
        let header = xy(r.left(), y + 7., r.width(), 32.);
        text(
            &p,
            header.left_center() + vec2(4., 0.),
            Align2::LEFT_CENTER,
            label,
            bold(14.5),
            t.text,
        );
        if !offline
            && !locked
            && toggle(
                ui,
                "keep-connected",
                centered(header.right_center() - vec2(23., 0.), 46., 32.),
                &mut self.local.stay_connected,
                t,
            )
        {
            self.changed();
        }
        let galley = p.layout(desc.into(), normal(13.), t.soft, r.width() - 9.);
        p.galley(pos2(r.left() + 4., y + 43.), galley, t.soft);
        if button(
            ui,
            "profiles-settings",
            xy(r.left(), r.bottom() - 40., r.width(), 40.),
            "Настройки профиля",
            false,
            t,
        )
        .clicked()
        {
            self.settings(SettingsPage::Profiles)
        }
    }

    fn profile_row(&self, p: &Painter, i: u8, row: Rect, hot: bool, t: Theme, prefs: &Prefs) {
        let current = i == self.accounts.slot;
        let item = self.accounts.cards[i as usize].as_ref();
        let connected = if current {
            self.connected
        } else {
            item.is_some_and(|c| c.connected)
        };
        let fallback = format!("Профиль {}", i + 1);
        let title = if prefs.streamer {
            fallback.as_str()
        } else if current {
            &self.name
        } else {
            item.map_or(fallback.as_str(), |c| c.name.as_ref())
        };
        let count = if prefs.streamer || !prefs.counters {
            0
        } else if current {
            self.unread()
        } else {
            item.map_or(0, |c| c.unread)
        };
        let caption = if current {
            "Сейчас открыт"
        } else if item.is_none() {
            "Открыть профиль"
        } else if self.offline() {
            "Деморежим"
        } else if connected {
            "На связи"
        } else {
            "Соединение…"
        };
        let fill = if hot {
            t.selected
        } else if current {
            mix(t.panel, t.selected, 0.6)
        } else {
            t.panel
        };
        p.rect_filled(row, 13, fill);
        let center = row.left_center() + vec2(31., 0.);
        let hues = [0x367bd6, 0xc35e90, 0x209783, 0xd17a41, 0x7760c7, 0x398da6];
        let radius = (row.height() * 0.42).min(20.5);
        p.circle_filled(center, radius, rgb(hues[i as usize]));
        if prefs.streamer || !current && item.is_none() {
            icon(p, Icon::User, center, 20., Color32::WHITE);
        } else {
            text(
                p,
                center,
                Align2::CENTER_CENTER,
                initials(title),
                bold(14.),
                Color32::WHITE,
            );
        }
        if connected && !self.offline() && !prefs.streamer {
            let c = center + Vec2::splat(radius * 0.70);
            p.circle_filled(c, 6., fill);
            p.circle_filled(c, 4.3, t.green);
        }
        let right = row.right_center() - vec2(23., 0.);
        if current {
            icon(p, Icon::Check, right, 20., t.accent);
        } else {
            let key = centered(right, 23., 23.);
            soft_rect(p, key, 6, t.surface, t.border);
            text(
                p,
                right,
                Align2::CENTER_CENTER,
                (i + 1).to_string(),
                bold(12.),
                t.soft,
            );
        }
        let mut end = right.x - 19.;
        if count > 0 {
            let n = if count > 99 {
                "99+".into()
            } else {
                count.to_string()
            };
            let w = if n.len() > 2 {
                36.
            } else if n.len() == 2 {
                28.
            } else {
                22.
            };
            let b = centered(pos2(end - w * 0.5, right.y), w, 22.);
            p.rect_filled(b, 11, t.action);
            text(
                p,
                b.center(),
                Align2::CENTER_CENTER,
                n,
                bold(12.),
                Color32::WHITE,
            );
            end -= w + 4.;
        }
        let left = row.left_center() + vec2(63., 0.);
        let width = end - left.x - 3.;
        line(p, left - vec2(0., 10.), width, title, bold(14.5), t.text);
        let status = if title == fallback {
            caption.into()
        } else {
            format!("{fallback}  ·  {caption}")
        };
        line(
            p,
            left + vec2(0., 11.),
            width,
            status,
            normal(12.5),
            if current { t.accent } else { t.soft },
        );
    }
}
