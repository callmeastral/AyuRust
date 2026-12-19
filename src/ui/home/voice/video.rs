use super::*;
use std::sync::Arc;
#[derive(Default)]
pub(super) struct View {
    preview: Option<TextureHandle>,
    picture: Option<TextureHandle>,
}
pub(in crate::ui::home) fn upload(
    ctx: &Context,
    slot: &mut Option<TextureHandle>,
    frame: Option<Arc<ColorImage>>,
    label: &str,
) {
    if let Some(frame) = frame {
        if let Some(texture) = slot {
            texture.set(frame, TextureOptions::LINEAR)
        } else {
            *slot = Some(ctx.load_texture(label, frame, TextureOptions::LINEAR))
        }
    }
}
impl View {
    fn update(&mut self, ctx: &Context, ctl: &VoiceControl, demo: bool) {
        if ctl.camera() && ctl.accepted() {
            let image = ctl.take_preview().or_else(|| {
                if demo && self.preview.is_none() {
                    Some(Arc::new(pictures::landscape_at(5, 320, 180)))
                } else {
                    None
                }
            });
            upload(ctx, &mut self.preview, image, "camera-preview");
        } else {
            self.preview = None;
        }
        if ctl.showing() {
            let image = ctl.take_remote().or_else(|| {
                (demo && self.picture.is_none())
                    .then(|| Arc::new(pictures::landscape_at(1, 840, 520)))
            });
            upload(ctx, &mut self.picture, image, "remote-video");
        } else {
            self.picture = None;
        }
    }
}
pub(in crate::ui::home) fn frame(
    ui: &Ui,
    texture: &TextureHandle,
    area: Rect,
    angle: u32,
    mirror: bool,
) {
    let size = texture.resolution_vec2();
    let dim = if matches!(angle, 90 | 270) {
        vec2(size.y, size.x)
    } else {
        size
    };
    let scale = (area.width() / dim.x).min(area.height() / dim.y);
    let rect = Rect::from_center_size(area.center(), size * scale);
    let mut image = egui::Image::new((texture.id(), rect.size()));
    if mirror {
        image = image.uv(Rect {
            min: pos2(1., 0.),
            max: pos2(0., 1.),
        });
    }
    let image = if angle != 0 {
        image.rotate((angle as f32).to_radians(), vec2(0.5, 0.5))
    } else {
        image.corner_radius(12)
    };
    image.paint_at(ui, rect);
}
impl Desk {
    pub(super) fn video_call_panel(
        &mut self,
        ui: &Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
        peer: ChatId,
    ) {
        let p = ui.painter();
        let call = self.voice.call.clone();
        let ctl = call
            .as_ref()
            .map_or(&self.voice.ready, |c| &c.control)
            .clone();
        let incoming = call.as_ref().is_some_and(|c| c.phase == Phase::Incoming);
        let live = call.as_ref().is_some_and(|c| c.phase == Phase::Talking);
        let name = self.call_title(peer, prefs);
        let demo = self.offline();
        self.voice.video.update(ui.ctx(), &ctl, demo);
        let action = if call.is_some() {
            (Icon::Down, "Свернуть звонок")
        } else {
            (Icon::Close, "Отмена")
        };
        if icon_button(
            ui,
            "video-collapse",
            r.right_top() + vec2(-30., 34.),
            action.0,
            action.1,
            t,
        )
        .clicked()
        {
            self.sheet = Sheet::None;
            return;
        }
        let x = r.center().x;
        let head = r.left_top() + vec2(24., 24.);
        let scope = if demo {
            "Видеозвонок  ·  Демо"
        } else {
            "Видеозвонок"
        };
        let caption = if incoming {
            if demo {
                "Входящий видеозвонок  ·  Демо".to_owned()
            } else {
                "Входящий видеозвонок".to_owned()
            }
        } else if let Some(c) = &call {
            format!("{scope}  ·  {}", phase(c))
        } else {
            scope.to_owned()
        };
        line(p, head, r.width() - 84., name, bold(18.), t.text);
        line(
            p,
            head + vec2(0., 22.),
            r.width() - 84.,
            caption,
            normal(13.),
            if live { t.green } else { t.soft },
        );
        let area = Rect::from_min_max(
            r.left_top() + vec2(14., 70.),
            r.right_bottom() - vec2(14., 148.),
        );
        let base = Color32::from_rgb(16, 25, 40);
        p.rect_filled(area, 14, base);
        if let Some(remote) = self.voice.video.picture.as_ref() {
            frame(ui, remote, area, ctl.rotation(), false);
        } else {
            let center = area.center() - vec2(0., 21.);
            let d = (area.height() * 0.35).clamp(76., 117.);
            p.circle_filled(center, d * 0.5 + 11., mix(base, t.accent, 0.12));
            if let Some(chat) = self
                .chats
                .get(&peer)
                .or_else(|| self.voice.contact.as_ref().filter(|v| v.id == peer))
            {
                self.images.avatar(p, center, d, chat, prefs, t);
            } else {
                icon(p, Icon::User, center, 56., Color32::WHITE)
            }
            let info = if incoming {
                "Входящий видеозвонок"
            } else if call.is_none() {
                "Начать видеозвонок?"
            } else if ctl.showing() {
                "Ожидание видео…"
            } else if live {
                "Камера собеседника выключена"
            } else {
                "Устанавливаем связь…"
            };
            center_text(
                p,
                center + vec2(0., d * 0.5 + 42.),
                area.width() - 24.,
                info,
                bold(15.5),
                Color32::WHITE,
            );
        }
        if let Some(preview) = &self.voice.video.preview {
            let edge = (area.width() * 0.22)
                .clamp(76., 134.)
                .min(area.height() * 0.4);
            let size = preview.resolution_vec2();
            let size = size * (edge / size.x.max(size.y));
            let origin = if self.voice.video.picture.is_some() {
                area.right_bottom() - size - Vec2::splat(13.)
            } else {
                area.right_top() + vec2(-size.x - 12., 12.)
            };
            let tiny = Rect::from_min_size(origin, size);
            p.rect_filled(tiny.expand(2.), 13, alpha(Color32::WHITE, 210));
            frame(ui, preview, tiny, 0, true);
        }
        let y = area.bottom() + 21.;
        if let Some(symbols) = call.as_ref().and_then(|c| c.symbols) {
            let label = "Сверьте с собеседником";
            let run = if r.width() > 480. { 333. } else { 294. };
            icon(p, Icon::Shield, pos2(x - run * 0.5 + 7., y), 17., t.green);
            text(
                p,
                pos2(x - run * 0.5 + 22., y),
                Align2::LEFT_CENTER,
                label,
                normal(12.5),
                t.soft,
            );
            for (i, symbol) in symbols.into_iter().enumerate() {
                center_text(
                    p,
                    pos2(x + run * 0.5 - 12. - (3 - i) as f32 * 29., y),
                    29.,
                    symbol,
                    normal(18.),
                    t.text,
                );
            }
        } else {
            let tip = if demo {
                "Демо без доступа к камере и микрофону"
            } else if ctl.camera() {
                "Камера включится после соединения"
            } else {
                "Ваша камера выключена"
            };
            center_text(p, pos2(x, y), r.width() - 24., tip, normal(13.), t.soft);
        }
        let gap = (r.width() * 0.232).min(112.);
        let y = r.bottom() - 70.;
        let keys = if incoming {
            [
                (Action::Hangup, "Отклонить"),
                (Action::Mic, "Микрофон"),
                (Action::Camera, "Камера"),
                (Action::Answer, "Принять"),
            ]
        } else if call.is_none() {
            [
                (Action::Mic, "Микрофон"),
                (Action::Camera, "Камера"),
                (Action::Speaker, "Звук"),
                (Action::Answer, "Позвонить"),
            ]
        } else {
            [
                (Action::Mic, "Микрофон"),
                (Action::Camera, "Камера"),
                (Action::Speaker, "Звук"),
                (Action::Hangup, "Завершить"),
            ]
        };
        for (i, (key, caption)) in keys.into_iter().enumerate() {
            let at = pos2(x + (i as f32 - 1.5) * gap, y);
            let clicked = key.button(ui, at, &ctl, false, t);
            center_text(
                p,
                at + vec2(0., 46.),
                gap - 2.,
                caption,
                normal(12.5),
                t.soft,
            );
            if clicked {
                match key {
                    Action::Answer if incoming => self.answer_voice(),
                    Action::Answer => self.dial_voice(peer, prefs),
                    Action::Hangup => self.hangup_voice(),
                    _ => {}
                }
            }
        }
        if call.is_some() {
            ui.ctx()
                .request_repaint_after_secs(if !demo && live { 1. / 30. } else { 0.33 })
        }
    }
}
