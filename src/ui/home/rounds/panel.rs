use super::super::sidebar::menu_item;
use super::*;

pub(super) enum Action {
    None,
    Send,
    CancelUpload,
}

fn clock(ms: u32) -> String {
    format!("{}:{:02}", ms / 60000, ms / 1000 % 60)
}
fn ring(p: &Painter, c: Pos2, r: f32, ratio: f32, color: Color32) {
    let n = (ratio * 120.).ceil() as u32;
    if n == 0 {
        return;
    }
    let points = (0..=n)
        .map(|i| c + Vec2::angled((i as f32 / n as f32 * ratio - 0.25) * std::f32::consts::TAU) * r)
        .collect();
    p.add(Shape::line(points, Stroke::new(3., color)));
}

impl Studio {
    pub(super) fn draw(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        to: &str,
        progress: Option<(u64, u64)>,
    ) -> Action {
        let dest = xy(r.left(), r.top(), r.width(), 35.);
        let p = ui.painter();
        p.rect_filled(dest, 10, t.surface);
        icon(
            p,
            if self.reply.id.is_some() {
                Icon::Reply
            } else {
                Icon::Send
            },
            dest.left_center() + vec2(18., 0.),
            16.,
            t.accent,
        );
        let name = if self.reply.id.is_some() && self.reply.id != self.topic {
            format!("Ответ  ·  {to}")
        } else {
            to.into()
        };
        line(
            p,
            dest.left_center() + vec2(35., 0.),
            dest.width() - 48.,
            name,
            bold(13.5),
            t.text,
        );
        let body = Rect::from_min_max(r.min + vec2(0., 45.), r.max);
        if self.recording.is_some() {
            self.live(ui, body, t);
        } else if self.note.is_some() {
            return self.review(ui, body, t, progress);
        } else {
            self.setup(ui, body, t);
        }
        Action::None
    }
    fn setup(&mut self, ui: &mut Ui, r: Rect, t: Theme) {
        let p = ui.painter().clone();
        let row_h = if r.height() >= 420. { 48. } else { 42. };
        let (x, y, w) = (r.left(), r.bottom() - 59. - row_h * 3., r.width());
        let hero = xy(x, r.top(), w, y - r.top());
        let radius = ((hero.height() - 75.) * 0.43).clamp(20., 71.);
        let center = hero.center() - vec2(0., 29.);
        for (k, a) in [(1.04, 0.07), (0.87, 0.1), (0.68, 0.15)] {
            p.circle_filled(center, radius * k, mix(t.panel, t.accent, a));
        }
        icon(&p, Icon::VideoNote, center, 0.95 * radius, t.accent);
        let title = if self.demo {
            "Пробная запись · 3 секунды"
        } else {
            "Кружок до 1 минуты"
        };
        text(
            &p,
            pos2(r.center().x, y - 51.),
            Align2::CENTER_CENTER,
            title,
            bold(16.),
            t.text,
        );
        let info = if self.demo {
            "Камера и микрофон останутся выключены"
        } else if self.sound {
            "Включатся камера и микрофон"
        } else {
            "Включится только камера"
        };
        text(
            &p,
            pos2(r.center().x, y - 27.),
            Align2::CENTER_CENTER,
            info,
            normal(13.),
            t.soft,
        );
        let rows = xy(x, y, w, row_h * 3.);
        p.rect_filled(rows, 13, t.surface);
        let top = xy(x, y, w, row_h);
        let name = if self.demo {
            "Встроенный ролик"
        } else {
            self.selected
                .as_ref()
                .map_or("Первая доступная камера", |d| {
                    d.name.as_str()
                })
        };
        icon(
            &p,
            Icon::Camera,
            top.left_center() + vec2(22., 0.),
            19.,
            t.accent,
        );
        line(
            &p,
            top.left_center() + vec2(43., 0.),
            w - 89.,
            name,
            normal(14.),
            t.text,
        );
        if !self.demo {
            icon(
                &p,
                Icon::Down,
                top.right_center() - vec2(27., 0.),
                17.,
                t.soft,
            );
            let pick = hit(ui, "choose-camera", top);
            if pick.clicked() {
                self.devices(ui.ctx());
            }
            Popup::menu(&pick).show(|ui| {
                if self.looking.is_some() {
                    ui.label("Поиск камер…");
                } else if self.devices.is_empty() {
                    ui.label("Камеры не найдены");
                } else {
                    for (i, d) in self.devices.iter().enumerate() {
                        let glyph = if self.selected.as_ref().map_or(i == 0, |v| v == d) {
                            Icon::Check
                        } else {
                            Icon::Camera
                        };
                        if menu_item(ui, glyph, &d.name, false) {
                            self.selected = Some(d.clone());
                        }
                    }
                }
            });
        }
        for (i, (glyph, title, value)) in [
            (
                Icon::Mic,
                if self.demo {
                    "Звук ролика"
                } else {
                    "Микрофон"
                },
                &mut self.sound,
            ),
            (Icon::Reflect, "Отразить по горизонтали", &mut self.mirror),
        ]
        .into_iter()
        .enumerate()
        {
            let row = top.translate(vec2(0., (i + 1) as f32 * row_h));
            p.hline(
                x + 43. ..=r.right() - 12.,
                row.top(),
                Stroke::new(1., t.border),
            );
            icon(&p, glyph, row.left_center() + vec2(22., 0.), 19., t.accent);
            line(
                &p,
                row.left_center() + vec2(43., 0.),
                w - 115.,
                title,
                normal(14.),
                t.text,
            );
            toggle(
                ui,
                ("round-setting", i),
                centered(row.right_center() - vec2(33., 0.), 57., row_h - 2.),
                value,
                t,
            );
        }
        let start = xy(x, r.bottom() - 44., w, 44.);
        if button(
            ui,
            "begin-round",
            start,
            if self.demo {
                "Запустить демозапись"
            } else {
                "Начать запись"
            },
            true,
            t,
        )
        .clicked()
        {
            self.start(ui.ctx());
        }
        if let Some(e) = &self.error {
            let slot = xy(hero.left(), hero.top(), hero.width(), hero.height() - 69.);
            p.rect_filled(slot, 9, t.panel);
            let g = p.layout(e.clone(), normal(14.), t.red, slot.width() - 16.);
            p.with_clip_rect(slot)
                .galley(slot.center() - g.size() / 2., g, t.red);
        }
    }
}

fn stage(r: Rect) -> (Rect, Rect, Rect) {
    let room = Rect::from_min_max(r.min + vec2(8., 9.), r.max - vec2(8., 112.));
    let edge = room.width().min(room.height()).max(35.);
    let circle = centered(room.center(), edge, edge);
    let row = xy(r.left(), r.bottom() - 94., r.width(), 37.);
    let footer = xy(r.left(), r.bottom() - 44., r.width(), 44.);
    (circle, row, footer)
}
impl Studio {
    fn live(&mut self, ui: &Ui, r: Rect, t: Theme) {
        let Some(rec) = &self.recording else {
            return;
        };
        let p = ui.painter();
        let (circle, row, footer) = stage(r);
        let c = circle.center();
        let radius = circle.width() * 0.5;
        p.circle_filled(c, radius, t.surface);
        if let Some(image) = &self.image {
            pictures::round(p, circle, image);
        } else {
            icon(p, Icon::VideoNote, c - vec2(0., 13.), 40., t.accent);
            text(
                p,
                c + vec2(0., 26.),
                Align2::CENTER_CENTER,
                if self.demo {
                    "Загрузка…"
                } else {
                    "Включаем камеру…"
                },
                normal(14.),
                t.soft,
            );
        }
        let ms = rec.length();
        let end = if self.demo { 3000 } else { 60000 };
        p.circle_stroke(c, radius + 5., Stroke::new(3., t.border));
        ring(p, c, radius + 5., (ms as f32 / end as f32).min(1.), t.red);
        p.circle_filled(row.left_center() + vec2(10., 0.), 4.4, t.red);
        text(
            p,
            row.left_center() + vec2(23., 0.),
            Align2::LEFT_CENTER,
            format!("{} / {}", clock(ms), clock(end)),
            bold(14.),
            t.text,
        );
        if self.sound {
            let level = rec.meter();
            for i in 0..20 {
                let at = row.right_center() - vec2((19 - i) as f32 * 5. + 6., 0.);
                let active = i as f32 / 20. < level;
                p.rect_filled(
                    centered(at, 3., 7. + i as f32 * 0.55),
                    2,
                    if active { t.green } else { t.border },
                );
            }
            icon(
                p,
                Icon::Mic,
                row.right_center() - vec2(120., 0.),
                18.,
                t.soft,
            );
        } else {
            icon(
                p,
                Icon::Mute,
                row.right_center() - vec2(15., 0.),
                19.,
                t.soft,
            );
        }
        let cancel = xy(footer.left(), footer.top(), footer.width() * 0.34, 44.);
        let stop = Rect::from_min_max(cancel.right_top() + vec2(11., 0.), footer.max);
        let discard = button(ui, "discard-round", cancel, "Отменить", false, t).clicked();
        if rec.finishing() || ms < 500 {
            p.rect_filled(stop, 11, t.surface);
            text(
                p,
                stop.center(),
                Align2::CENTER_CENTER,
                if rec.finishing() {
                    "Завершение…"
                } else {
                    "Остановить"
                },
                bold(14.),
                t.dim,
            );
        } else if button(ui, "stop-round", stop, "Остановить", true, t).clicked()
            || ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Space))
        {
            rec.finish();
        }
        if discard {
            self.reset();
            ui.ctx().request_repaint();
        }
    }
    fn review(&mut self, ui: &Ui, r: Rect, t: Theme, progress: Option<(u64, u64)>) -> Action {
        let Some(note) = &self.note else {
            return Action::None;
        };
        let p = ui.painter();
        let (circle, row, footer) = stage(r);
        let c = circle.center();
        let radius = circle.width() * 0.5;
        let poster = self.image.get_or_insert_with(|| {
            ui.ctx()
                .load_texture("round-cover", note.cover.clone(), TextureOptions::LINEAR)
        });
        let mut frame = None;
        let mut fraction = 0.;
        if let Some(movie) = &mut self.preview {
            match movie.story_frame(ui.ctx(), !self.playing, self.muted) {
                Ok((image, ratio, ended)) => {
                    frame = image;
                    fraction = ratio;
                    if ended {
                        self.preview = None;
                        self.playing = false;
                    }
                }
                Err(e) => {
                    self.error = Some(e);
                    self.preview = None;
                    self.playing = false;
                }
            }
        }
        pictures::round(p, circle, frame.as_ref().unwrap_or(poster));
        if let Some((done, total)) = progress {
            let ratio = if total == 0 {
                0.
            } else {
                (done as f32 / total as f32).min(1.)
            };
            p.circle_stroke(c, radius + 5., Stroke::new(3., t.border));
            ring(p, c, radius + 5., ratio, t.accent);
            let label = if total == 0 {
                "Подготовка…".into()
            } else if done >= total {
                "Подтверждение отправки…".into()
            } else {
                format!("Отправка · {:.0}%", ratio * 100.)
            };
            text(
                p,
                row.center(),
                Align2::CENTER_CENTER,
                label,
                bold(14.),
                t.soft,
            );
            if (total == 0 || done < total)
                && button(
                    ui,
                    "cancel-round-upload",
                    footer,
                    "Отменить загрузку",
                    false,
                    t,
                )
                .clicked()
            {
                return Action::CancelUpload;
            }
            return Action::None;
        }
        ring(p, c, radius + 5., fraction, t.accent);
        let toggle = hit(ui, "check-round", circle);
        if !self.playing || toggle.hovered() {
            p.circle_filled(c, 25., alpha(Color32::BLACK, 132));
            icon(
                p,
                if self.playing {
                    Icon::Pause
                } else {
                    Icon::Play
                },
                c,
                24.,
                Color32::WHITE,
            );
        }
        if toggle.clicked() || ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Space)) {
            if self.preview.is_none() {
                self.error = None;
                self.preview = Some(movies::Movie::preview(
                    ui.ctx(),
                    (self.chat, 0),
                    note.data.clone(),
                    note.duration,
                    self.muted,
                ));
            }
            self.playing = !self.playing;
            ui.ctx().request_repaint();
        }
        if let Some(error) = &self.error {
            line(p, row.left_center(), row.width(), error, normal(13.), t.red);
        } else {
            let label = if self.preview.is_some() {
                format!(
                    "{} / {}",
                    clock((fraction * note.duration as f32) as u32),
                    clock(note.duration)
                )
            } else {
                format!(
                    "{}   ·   {} КБ",
                    clock(note.duration.div_ceil(1000) * 1000),
                    note.data.as_ref().len().div_ceil(1024)
                )
            };
            line(
                p,
                row.left_center() + vec2(3., 0.),
                row.width() - 64.,
                label,
                bold(14.),
                t.soft,
            );
            if note.sound {
                if icon_button(
                    ui,
                    "round-sound",
                    row.right_center() - vec2(18., 0.),
                    if self.muted { Icon::Mute } else { Icon::Volume },
                    "Звук предпросмотра",
                    t,
                )
                .clicked()
                {
                    self.muted = !self.muted;
                }
            } else {
                text(
                    p,
                    row.right_center() - vec2(4., 0.),
                    Align2::RIGHT_CENTER,
                    "Без звука",
                    normal(13.),
                    t.dim,
                );
            }
        }
        let again = xy(footer.left(), footer.top(), footer.width() * 0.4, 44.);
        let send = Rect::from_min_max(again.right_top() + vec2(11., 0.), footer.max);
        if button(ui, "round-again", again, "Перезаписать", false, t).clicked() {
            self.reset();
            ui.ctx().request_repaint();
        } else if button(
            ui,
            "round-send",
            send,
            if self.demo {
                "В демочат"
            } else {
                "Отправить"
            },
            true,
            t,
        )
        .clicked()
        {
            return Action::Send;
        }
        Action::None
    }
}
