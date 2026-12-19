use super::super::voice::video::{frame, upload};
use super::*;
use crate::voip::{VoiceControl, room::Control};
use std::sync::Arc;
#[derive(Default)]
pub(super) struct Device {
    pub prompt: Option<bool>,
    pub compact: bool,
    preview: Option<TextureHandle>,
    owner: Option<VoiceControl>,
}
impl Device {
    pub fn update(&mut self, ctx: &Context, gate: &sound::Gate, demo: bool) {
        self.compact = false;
        let live = match gate {
            sound::Gate::Live(c) => c.camera().filter(VoiceControl::camera),
            _ => None,
        };
        let Some(v) = live else {
            self.owner = None;
            self.preview = None;
            return;
        };
        if self.owner.as_ref().is_none_or(|old| !old.same(&v)) {
            self.owner = Some(v.clone());
            self.preview = None;
        }
        let picture = v.take_preview().or_else(|| {
            (demo && self.preview.is_none()).then(|| Arc::new(pictures::landscape_at(2, 320, 180)))
        });
        upload(ctx, &mut self.preview, picture, "group-camera-preview");
        if !demo {
            ctx.request_repaint_after_secs(1. / 24.);
        }
    }
    pub fn active(&self) -> bool {
        self.owner.as_ref().is_some_and(VoiceControl::camera)
    }
    pub fn draw(&self, ui: &Ui, r: Rect) {
        if !self.active() {
            return;
        }
        let p = ui.painter();
        p.rect_filled(r, 12, rgb(0x0a0e17));
        if let Some(tex) = &self.preview {
            frame(ui, tex, r, 0, true);
        } else {
            icon(p, Icon::VideoCall, r.center(), 20., Color32::WHITE);
        }
        p.circle_filled(r.left_top() + vec2(10., 10.), 4., rgb(0x44dfae));
        ui.interact(r, ui.scope_id().with("local-room-camera"), Sense::hover())
            .on_hover_text("Ваше видео. Зеркальное отображение видно только вам");
    }
    pub fn confirm(&mut self, ui: &Ui, r: Rect, t: Theme, c: &Control) -> bool {
        let Some(recording) = self.prompt else {
            return false;
        };
        if !c.can_camera() || c.wants_camera() || recording != c.recording() {
            self.prompt = None;
            return false;
        }
        let p = ui.painter();
        let middle = pos2(r.center().x, r.center().y - 36.);
        let top = middle - vec2(0., 98.);
        p.circle_filled(top, 33., alpha(t.accent, 24));
        icon(p, Icon::VideoCall, top, 32., t.accent);
        center_text(
            p,
            middle - vec2(0., 35.),
            r.width(),
            "Включить камеру?",
            bold(20.),
            t.text,
        );
        center_text(
            p,
            middle - vec2(0., 2.),
            r.width(),
            if recording {
                "Встреча записывается"
            } else {
                "Видео увидят участники встречи"
            },
            bold(14.),
            if recording { t.red } else { t.accent },
        );
        let note = if c.speaking() {
            "Микрофон останется включённым."
        } else {
            "Микрофон останется выключенным."
        };
        let copy = format!(
            "Видео с основной камеры компьютера пойдёт через сервер Telegram. {note} При скрытии окна в трей камера выключится."
        );
        let gal = p.layout(copy, normal(14.), t.soft, r.width().min(395.) - 18.);
        p.galley(middle + vec2(-gal.size().x * 0.5, 24.), gal, t.soft);
        let left = xy(r.left(), r.bottom() - 43., r.width() * 0.36, 43.);
        let right = Rect::from_min_max(left.right_top() + vec2(10., 0.), r.max);
        if button(ui, "video-cancel", left, "Отмена", false, t).clicked() {
            self.prompt = None;
        }
        if button(ui, "video-publish", right, "Включить камеру", true, t).clicked()
            && self.prompt.take() == Some(c.recording())
        {
            c.request_camera(true);
        }
        true
    }
}
pub(super) fn toggle(ui: &Ui, at: Pos2, c: &Control, t: Theme) -> bool {
    let on = c.wants_camera();
    let p = ui.painter();
    let res = hit(ui, "group-camera", centered(at, 39., 39.));
    let color = if on { t.green } else { t.soft };
    if res.hovered() || on {
        p.circle_filled(at, 18., if on { alpha(color, 24) } else { t.hover });
    }
    icon(p, Icon::VideoCall, at, 21., color);
    if !on {
        let d = vec2(9., 8.);
        p.line_segment([at - d, at + d], Stroke::new(4., t.panel));
        p.line_segment([at - d, at + d], Stroke::new(1.7, color));
    }
    if res.clicked() {
        if on {
            c.request_camera(false);
        }
        return !on;
    }
    res.on_hover_text(if on {
        "Выключить камеру"
    } else {
        "Включить камеру…"
    });
    false
}
