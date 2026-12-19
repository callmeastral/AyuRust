use super::*;

fn time(c: &Control) -> String {
    match c.phase() {
        Phase::Connecting => "Подключение…".into(),
        Phase::Reconnecting => "Восстановление связи…".into(),
        Phase::Live => {
            let n = c.started().map_or(0, |a| a.elapsed().as_secs());
            if n >= 3600 {
                format!("{}:{:02}:{:02}", n / 3600, n / 60 % 60, n % 60)
            } else {
                format!("{:02}:{:02}", n / 60, n % 60)
            }
        }
    }
}
fn mic_text(c: &Control) -> &'static str {
    if c.listening() {
        if !c.speaker() {
            "Звук выключен"
        } else if c.unified() {
            "Смотрите эфир"
        } else {
            "Слушаете эфир"
        }
    } else if c.speaking() {
        "Микрофон включён"
    } else if c.wants_mic() {
        "Включаем микрофон…"
    } else if !c.can_speak() {
        "Слушаете"
    } else {
        "Микрофон выключен"
    }
}
fn draw_mic(p: &Painter, at: Pos2, c: &Control, t: Theme) {
    let color = if c.speaking() { t.green } else { t.soft };
    icon(p, Icon::Mic, at, 20., color);
    if !c.speaking() {
        let d = vec2(8., 8.);
        p.line_segment([at - d, at + d], Stroke::new(4., t.panel));
        p.line_segment([at - d, at + d], Stroke::new(1.7, color));
    }
}
fn mic(ui: &Ui, at: Pos2, c: &Control, t: Theme) {
    let enabled = c.phase() == Phase::Live && c.can_speak();
    let p = ui.painter();
    let r = centered(at, 39., 39.);
    if c.speaking() {
        let level = c.level().min(1.);
        p.circle_filled(at, 20. + 4. * level, alpha(t.green, 30));
        ui.ctx().request_repaint_after_secs(0.05);
    }
    if enabled {
        let res = hit(ui, "group-mic", r);
        if res.hovered() {
            p.circle_filled(at, 19., t.hover);
        }
        if res.clicked() {
            c.speak(!c.wants_mic())
        }
        res.on_hover_text(if c.wants_mic() {
            "Выключить микрофон"
        } else {
            "Включить микрофон"
        });
    } else {
        ui.interact(r, ui.scope_id().with("group-mic-locked"), Sense::hover())
            .on_hover_text("Чтобы говорить, дождитесь разрешения");
    }
    draw_mic(p, at, c, t);
}
fn leave(ui: &Ui, at: Pos2, c: &Control) {
    let res = hit(ui, "leave-room", centered(at, 42., 40.)).on_hover_text(if c.listening() {
        "Покинуть эфир"
    } else {
        "Покинуть видеочат"
    });
    ui.painter().circle_filled(
        at,
        18.,
        if res.hovered() {
            rgb(0xcc3446)
        } else {
            rgb(0xe24c5d)
        },
    );
    icon(ui.painter(), Icon::Hangup, at, 20., Color32::WHITE);
    if res.clicked() {
        c.stop();
    }
}
fn sound(ui: &Ui, at: Pos2, c: &Control, t: Theme) {
    if icon_button(
        ui,
        "group-sound",
        at,
        if c.speaker() {
            Icon::Volume
        } else {
            Icon::VolumeOff
        },
        if c.speaker() {
            "Выключить звук"
        } else {
            "Включить звук"
        },
        t,
    )
    .clicked()
    {
        c.set_speaker(!c.speaker())
    }
}
impl Gate {
    pub(in crate::ui::home::rooms) fn height(&self) -> f32 {
        if matches!(self, Self::Live(_)) {
            61.
        } else {
            43.
        }
    }
    pub(in crate::ui::home::rooms) fn bar(
        &self,
        ui: &Ui,
        r: Rect,
        t: Theme,
        info: &RoomInfo,
        device: &mut camera::Device,
        notes: &mut comments::Overlay,
    ) -> bool {
        let p = ui.painter();
        let message = match self {
            Self::Open => {
                return button(
                    ui,
                    "group-join",
                    r,
                    if info.rtmp {
                        "Смотреть эфир"
                    } else {
                        "Войти в разговор"
                    },
                    true,
                    t,
                )
                .clicked();
            }
            Self::Reason(msg) => Some(*msg),
            Self::Live(c) => {
                p.hline(r.x_range(), r.top(), Stroke::new(1., t.border));
                let at = r.left_center() + vec2(3., 1.);
                let right = r.right() - 23.;
                if info.rtmp || c.listening() {
                    let w = r.width() - 100. - notes.toggle(ui, pos2(right - 86., at.y), t, c);
                    line(p, at - vec2(0., 10.), w, time(c), bold(14.), t.text);
                    line(
                        p,
                        at + vec2(0., 10.),
                        w,
                        if c.phase() == Phase::Connecting {
                            "Ждём начало эфира"
                        } else {
                            mic_text(c)
                        },
                        normal(12.5),
                        t.soft,
                    );
                    sound(ui, pos2(right - 43., at.y), c, t);
                    leave(ui, pos2(right, at.y), c);
                    ui.ctx().request_repaint_after_secs(0.5);
                    return false;
                }
                let camera = c.can_camera() || c.wants_camera();
                if camera && camera::toggle(ui, pos2(right - 172., at.y), c, t) {
                    device.prompt = Some(c.recording());
                }
                let extra = notes.toggle(
                    ui,
                    pos2(right - if camera { 215. } else { 172. }, at.y),
                    t,
                    c,
                );
                let mut w = r.width() - if camera { 231. } else { 188. } - extra;
                let mut at = at;
                if device.active() && device.compact {
                    let preview = xy(at.x, at.y - 20., 66., 40.);
                    device.draw(ui, preview);
                    at.x += 76.;
                    w = (w - 76.).max(0.);
                }
                if w < 102. {
                    line(p, at, w, time(c), normal(12.), t.text);
                } else {
                    line(p, at - vec2(0., 10.), w, time(c), bold(14.), t.text);
                    line(
                        p,
                        at + vec2(0., 10.),
                        w,
                        if w < 142. && c.can_speak() {
                            if c.speaking() {
                                "Говорите"
                            } else if c.wants_mic() {
                                "Включение…"
                            } else {
                                "Без микрофона"
                            }
                        } else {
                            mic_text(c)
                        },
                        normal(12.5),
                        if c.speaking() { t.green } else { t.soft },
                    );
                }
                mic(ui, pos2(right - 129., at.y), c, t);
                let hand = pos2(right - 86., at.y);
                if c.hand() {
                    p.circle_filled(hand, 17., alpha(t.accent, 24));
                }
                let hv = if c.hand() {
                    Theme {
                        soft: t.accent,
                        ..t
                    }
                } else {
                    t
                };
                if icon_button(
                    ui,
                    "group-hand",
                    hand,
                    Icon::RaisedHand,
                    if c.hand() {
                        "Опустить руку"
                    } else {
                        "Поднять руку"
                    },
                    hv,
                )
                .clicked()
                    && c.phase() == Phase::Live
                {
                    c.raise(!c.hand());
                }
                sound(ui, pos2(right - 43., at.y), c, t);
                leave(ui, pos2(right, at.y), c);
                ui.ctx().request_repaint_after_secs(0.5);
                None
            }
        };
        if let Some(s) = message {
            p.rect_filled(r, 11, t.surface);
            center_text(p, r.center(), r.width() - 12., s, normal(13.), t.dim);
        }
        false
    }
}
impl Desk {
    pub(in crate::ui::home) fn group_banner(
        &mut self,
        ui: &Ui,
        outer: &mut Rect,
        t: Theme,
        prefs: &Prefs,
    ) {
        let Some(live) = &self.rooms.live else {
            return;
        };
        let c = live.join.control.clone();
        let chat = live.join.chat;
        if self.obscured
            || prefs.streamer
            || c.stopped()
            || matches!(self.sheet,Sheet::Room(id) if id==chat)
                && self.rooms.view.as_ref().is_some_and(|v| {
                    v.mode == Mode::List
                        && !v.stale
                        && self.rooms.writing.is_none()
                        && v.page.as_ref().and_then(RoomPage::id) == Some(live.join.id)
                })
        {
            return;
        }
        let p = ui.painter();
        let r = xy(outer.left(), outer.top(), outer.width(), 51.);
        outer.min.y = r.bottom();
        p.rect_filled(
            r,
            0,
            mix(t.panel, t.green, if t.dark { 0.12 } else { 0.07 }),
        );
        p.hline(r.x_range(), r.bottom(), Stroke::new(1., t.border));
        let x = r.left() + 27.;
        let y = r.center().y;
        p.circle_filled(pos2(x, y), 16., rgb(0x16846e));
        icon(p, Icon::People, pos2(x, y), 19., Color32::WHITE);
        if c.recording() {
            let dot = pos2(x + 11., y + 11.);
            p.circle_filled(dot, 6., t.panel);
            p.circle_filled(dot, 4.5, t.red);
        }
        let right = r.right() - 28.;
        let camera = c.wants_camera();
        let display = c.display();
        let reserved = if camera { 122. } else { 80. };
        if display.is_some() {
            let at = pos2(right - reserved - 20., y);
            p.circle_filled(at, 17., alpha(t.red, 24));
            if icon_button(
                ui,
                "banner-stop-display",
                at,
                Icon::ScreenStop,
                "Остановить показ экрана",
                Theme { soft: t.red, ..t },
            )
            .clicked()
            {
                c.stop_display();
            }
        }
        let a = Rect::from_min_max(
            r.min,
            pos2(
                right - reserved - if display.is_some() { 47. } else { 0. },
                r.bottom(),
            ),
        );
        let go = hit(ui, "live-room", a).on_hover_text("Вернуться в видеочат");
        let title = self
            .chats
            .get(&chat)
            .map_or("Видеочат", |c| c.title.as_str());
        line(
            p,
            pos2(x + 26., y - 9.),
            a.width() - 57.,
            if let Some(screen) = display {
                if c.recording() {
                    "Запись · Показ экрана".into()
                } else if screen.streaming() {
                    "Вы показываете экран".into()
                } else {
                    "Запускаем показ…".into()
                }
            } else if c.recording() {
                format!("Запись   ·   {title}   ·   {}", time(&c))
            } else {
                format!("{title}   ·   {}", time(&c))
            },
            bold(14.),
            t.text,
        );
        line(
            p,
            pos2(x + 26., y + 10.),
            a.width() - 57.,
            format!("{}   ·   {}", mic_text(&c), live.name),
            normal(12.5),
            t.soft,
        );
        if camera {
            camera::toggle(ui, pos2(right - 96., y), &c, t);
        }
        if c.listening() {
            sound(ui, pos2(right - 48., y), &c, t);
        } else {
            mic(ui, pos2(right - 48., y), &c, t);
        }
        leave(ui, pos2(right, y), &c);
        if go.clicked() && !self.sheet.open() {
            if self.active != Some(chat) {
                self.select(chat);
            }
            self.open_room(chat, prefs);
        }
        ui.ctx().request_repaint_after_secs(0.5);
    }
}
