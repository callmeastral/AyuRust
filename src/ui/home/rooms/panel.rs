use super::*;
fn counted(n: usize, forms: [&str; 3]) -> String {
    let form = match (n % 100, n % 10) {
        (11..=14, _) => 2,
        (_, 1) => 0,
        (_, 2..=4) => 1,
        _ => 2,
    };
    format!("{} {}", n, forms[form])
}
fn copy(p: &Painter, at: Pos2, w: f32, s: &str, t: Theme) {
    let gal = p.layout(s.into(), normal(14.), t.soft, w);
    p.galley(at, gal, t.soft);
}
fn pair(r: Rect) -> (Rect, Rect) {
    let a = xy(r.left(), r.bottom() - 43., (r.width() - 10.) * 0.5, 43.);
    (a, a.translate(vec2(a.width() + 10., 0.)))
}
fn footer(r: Rect) -> Rect {
    xy(r.left(), r.bottom() - 43., r.width(), 43.)
}

fn mark(p: &Painter, c: Pos2, color: Color32, glyph: Option<Icon>) {
    p.circle_filled(c, 29., alpha(color, 20));
    p.circle_filled(c, 23., color);
    if let Some(icon_id) = glyph {
        icon(p, icon_id, c, 25., Color32::WHITE);
    } else {
        for (idx, h) in [6., 15., 25., 12., 7.].into_iter().enumerate() {
            let shift = (idx as f32 - 2.) * 5.;
            p.rect_filled(centered(c + vec2(shift, 0.), 3., h), 2, Color32::WHITE);
        }
    }
}
fn header(
    ui: &Ui,
    r: Rect,
    t: Theme,
    chat: &Chat,
    page: &RoomPage,
    device: &camera::Device,
) -> Option<RoomAction> {
    let info = page.info.as_ref();
    let date = info.and_then(|v| v.scheduled);
    let live = info.is_some() && date.is_none();
    let recording = live && info.is_some_and(|v| v.recording);
    let color = if recording {
        t.red
    } else if live {
        t.green
    } else {
        t.accent
    };
    let p = ui.painter();
    p.rect_filled(r, 15, mix(t.surface, color, 0.055));
    let center = r.left_center() + vec2(41., 0.);
    if device.active() {
        device.draw(ui, centered(center + vec2(14., 0.), 90., 70.));
    } else {
        mark(
            p,
            center,
            if live && !recording {
                rgb(0x16846e)
            } else if recording {
                t.red
            } else {
                t.action
            },
            if date.is_some() {
                Some(Icon::Calendar)
            } else if !live {
                Some(Icon::People)
            } else {
                None
            },
        );
    }
    let x = r.left() + if device.active() { 110. } else { 79. };
    let y = r.center().y;
    let w = r.right() - x - 44.;
    let heading = if recording {
        "Идёт запись"
    } else if device.active() {
        "Камера включена"
    } else if date.is_some() {
        "Запланировано"
    } else if live {
        "В эфире"
    } else {
        "Сейчас нет эфира"
    };
    p.circle_filled(pos2(x + 3., y - 25.), 3., color);
    line(
        p,
        pos2(x + 12., y - 25.),
        w - 10.,
        heading,
        bold(12.5),
        color,
    );
    let title = info
        .map(|v| v.title.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(&chat.title);
    line(p, pos2(x, y - 2.), w, title, bold(17.), t.text);
    let label = if let Some(at) = date {
        at_time(at)
    } else if let Some(i) = info {
        let mut description = counted(
            i.count,
            if i.rtmp {
                ["зритель", "зрителя", "зрителей"]
            } else {
                ["участник", "участника", "участников"]
            },
        );
        if i.cameras > 0 && r.width() > 380. {
            description.push_str("   ·   ");
            description.push_str(&counted(i.cameras, ["камера", "камеры", "камер"]));
        }
        description
    } else if page.broadcast {
        "Канал".into()
    } else {
        chat.info.clone()
    };
    line(p, pos2(x, y + 23.), w, label, normal(13.5), t.soft);
    if icon_button(
        ui,
        "room-refresh",
        r.right_top() + vec2(-23., 25.),
        Icon::Refresh,
        "Обновить",
        t,
    )
    .clicked()
    {
        Some(RoomAction::Inspect)
    } else {
        None
    }
}

fn guest_text(g: &RoomMember) -> (&'static str, Icon) {
    if g.presenting {
        ("Показывает экран", Icon::ScreenShare)
    } else if g.hand {
        ("Поднята рука", Icon::RaisedHand)
    } else if g.video {
        ("Камера включена", Icon::VideoCall)
    } else if g.muted_here {
        ("Звук выключен для вас", Icon::Mute)
    } else if g.muted && !g.can_unmute {
        ("Слушает", Icon::Volume)
    } else if g.muted {
        ("Микрофон выключен", Icon::Mute)
    } else {
        ("Микрофон включён", Icon::Mic)
    }
}
impl View {
    fn guests(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        t: Theme,
        images: &mut Pictures,
        prefs: &Prefs,
        can_view: bool,
    ) -> Option<RoomAction> {
        let p = self.page.as_ref()?;
        let info = p.info.as_ref()?;
        let area = Rect::from_min_max(area.min + vec2(0., 3.), area.max);
        let heading = if info.rtmp && p.guests.is_empty() {
            "Зрители"
        } else if info.listeners_hidden {
            "Выступающие"
        } else {
            "Участники"
        };
        line(
            ui.painter(),
            area.left_top() + vec2(3., 15.),
            area.width(),
            heading,
            bold(14.),
            t.soft,
        );
        if can_view
            && (info.rtmp
                || p.guests.iter().any(|g| {
                    !g.state.mine && (g.state.camera.is_some() || g.state.screen.is_some())
                }))
        {
            let grid = xy(area.right() - 121., area.top(), 120., 30.);
            let b = hit(ui, "room-gallery", grid);
            ui.painter().rect_filled(
                grid,
                9,
                if b.hovered() {
                    t.hover
                } else {
                    alpha(t.accent, 16)
                },
            );
            icon(
                ui.painter(),
                Icon::VideoCall,
                grid.left_center() + vec2(19., 0.),
                17.,
                t.accent,
            );
            center_text(
                ui.painter(),
                grid.center() + vec2(12., 0.),
                80.,
                "Смотреть",
                bold(13.),
                t.accent,
            );
            if b.clicked() {
                self.stage = Some(stage::Stage::grid());
            }
        }
        let r = Rect::from_min_max(area.min + vec2(0., 32.), area.max);
        if r.height() < 1. {
            return None;
        }
        let pane = child(ui, "room-guests", r);
        let h = 55.;
        let more = !p.next.is_empty();
        self.scroll.resize(
            (p.guests.len() as f32 * h + if more { 49. } else { 0. }) as f64,
            r.height() as f64,
        );
        scroll_input(&pane, r, &mut self.scroll, prefs.motion(), true);
        let top = self.scroll.offset() as f32;
        let first = (top / h).floor() as usize;
        let n = (r.height() / h).ceil() as usize + 1;
        let paint = pane.painter();
        if p.guests.is_empty() && !more {
            center_text(
                paint,
                r.center(),
                r.width(),
                if info.rtmp {
                    "Список зрителей недоступен"
                } else if info.listeners_hidden {
                    "Список слушателей скрыт"
                } else {
                    "Пока никто не подключился"
                },
                normal(14.),
                t.dim,
            );
        }
        for (i, g) in p.guests.iter().enumerate().skip(first).take(n) {
            let a = xy(r.left(), r.top() + i as f32 * h - top, r.width() - 9., h);
            let (hint, glyph) = guest_text(&g.state);
            if can_view
                && !info.rtmp
                && !g.state.mine
                && (g.state.camera.is_some() || g.state.screen.is_some())
            {
                let click = hit(&pane, ("view-video", g.state.peer), a);
                if click.hovered() {
                    paint.rect_filled(a, 11, t.hover);
                }
                if click.clicked() {
                    self.stage = Some(stage::Stage::focus(g.state.peer, g.state.screen.is_some()));
                }
                click.on_hover_text(if g.state.screen.is_some() {
                    "Смотреть демонстрацию"
                } else {
                    "Смотреть видео"
                });
            }
            let accent = if g.state.hand || g.state.presenting {
                t.accent
            } else if g.state.muted_here || g.state.muted {
                t.dim
            } else {
                t.green
            };
            let left = a.left_center() + vec2(23., 0.);
            images.avatar(paint, left, 38., &g.person, prefs, t);
            let title = if g.state.mine {
                format!("{} · вы", g.person.title)
            } else {
                g.person.title.clone()
            };
            line(
                paint,
                left + vec2(31., -10.),
                a.width() - 92.,
                title,
                bold(14.5),
                t.text,
            );
            line(
                paint,
                left + vec2(31., 10.),
                a.width() - 92.,
                hint,
                normal(13.),
                if g.state.hand { accent } else { t.dim },
            );
            icon(paint, glyph, a.right_center() - vec2(15., 0.), 19., accent);
        }
        let load = xy(
            r.left() + 3.,
            r.top() + p.guests.len() as f32 * h - top + 3.,
            r.width() - 16.,
            39.,
        );
        if more
            && load.intersects(r)
            && button(&pane, "room-more", load, "Показать ещё", false, t).clicked()
        {
            return Some(RoomAction::More {
                offset: p.next.clone(),
                version: info.version,
            });
        }
        scrollbar(&pane, "room-list", r, &mut self.scroll, t);
        None
    }
    fn manage(&mut self, ui: &Ui, r: Rect, t: Theme) -> Option<RoomAction> {
        let page = self.page.as_ref()?;
        let info = page.info.as_ref()?;
        let at = info.scheduled;
        let mid = r.center().y;
        let mut x = r.left() + 18.;
        if page.manage {
            if icon_button(
                ui,
                "room-rename",
                pos2(x, mid),
                Icon::Pen,
                "Изменить название",
                t,
            )
            .clicked()
            {
                self.name = info.title.clone();
                self.mode = Mode::Rename;
            }
            x += 42.;
        }
        if page.public {
            if icon_button(
                ui,
                "room-link",
                pos2(x, mid),
                Icon::Link,
                "Скопировать ссылку для слушателя",
                t,
            )
            .clicked()
            {
                return Some(RoomAction::Invite);
            }
            x += 42.;
        }
        if info.change_messages && info.scheduled.is_none() {
            if icon_button(
                ui,
                "room-settings-comments",
                pos2(x, mid),
                Icon::Sliders,
                if info.messages {
                    "Отключить сообщения для всех"
                } else {
                    "Разрешить сообщения в эфире"
                },
                if info.messages {
                    Theme {
                        soft: t.accent,
                        ..t
                    }
                } else {
                    t
                },
            )
            .clicked()
            {
                self.mode = Mode::Confirm(RoomAction::Comments {
                    enabled: !info.messages,
                })
            }
            x += 42.;
        }
        if page.manage {
            let width = (r.right() - x + 18.).min(193.);
            let a = xy(r.right() - width, mid - 20., width, 40.);
            let res = hit(ui, "room-end", a);
            let p = ui.painter();
            if res.hovered() {
                p.rect_filled(a, 11, alpha(t.red, 22));
            }
            center_text(
                p,
                a.center(),
                a.width() - 6.,
                if at.is_some() {
                    "Отменить встречу"
                } else {
                    "Завершить для всех"
                },
                bold(14.),
                t.red,
            );
            if res.clicked() {
                self.mode = Mode::Confirm(RoomAction::End { scheduled: at })
            }
        }
        None
    }
}
mod controls;
