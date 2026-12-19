use super::*;
use crate::{
    video::screen::{Picker, Target},
    voip::room::Control,
};
impl Desk {
    #[cfg(windows)]
    pub(in crate::ui) fn room_host(&mut self, frame: &eframe::Frame) {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if self.offline() {
            return;
        }
        if let Some(v) = self.rooms.view.as_mut() {
            v.host = match frame.window_handle().ok().map(|h| h.as_raw()) {
                Some(RawWindowHandle::Win32(w)) => w.hwnd.get(),
                _ => 0,
            };
        }
    }
}
#[derive(Default)]
pub(super) enum Select {
    #[default]
    Idle,
    Choosing(Picker),
    Confirm {
        item: Option<Target>,
        name: String,
        recording: bool,
    },
    Failed,
}
impl Select {
    pub fn cancel(&mut self) -> bool {
        !matches!(std::mem::take(self), Self::Idle)
    }
    pub fn demo(recording: bool) -> Self {
        Self::Confirm {
            item: None,
            name: "План съёмки · Сентябрь".to_owned(),
            recording,
        }
    }
    pub fn open(&mut self, host: isize, demo: bool, recording: bool) {
        *self = if demo {
            Self::demo(recording)
        } else {
            Picker::start(host)
                .map(Self::Choosing)
                .unwrap_or(Self::Failed)
        };
    }
    pub fn show(&mut self, ui: &mut Ui, r: Rect, t: Theme, c: &Control, demo: bool) -> bool {
        if matches!(self, Self::Idle) {
            return false;
        }
        if !c.can_camera() || c.display().is_some() {
            self.cancel();
            return false;
        }
        if let Self::Choosing(operation) = self {
            match operation.poll() {
                Ok(None) => {
                    center_text(
                        ui.painter(),
                        r.center(),
                        r.width(),
                        "Выберите окно или экран в Windows",
                        normal(14.),
                        t.soft,
                    );
                    ui.ctx().request_repaint_after_secs(0.08);
                    return true;
                }
                Ok(Some(item)) => {
                    let name = item.label();
                    *self = Self::Confirm {
                        item: Some(item),
                        name,
                        recording: c.recording(),
                    };
                }
                Err(_) => {
                    self.cancel();
                    return false;
                }
            }
        }
        let p = ui.painter();
        let mid = r.center() - vec2(0., 29.);
        if matches!(self, Self::Failed) {
            center_text(
                p,
                mid,
                r.width(),
                "Выбор экрана недоступен в Windows",
                bold(15.),
                t.text,
            );
            if button(
                ui,
                "share-failed",
                centered(mid + vec2(0., 54.), 168., 40.),
                "К участникам",
                false,
                t,
            )
            .clicked()
            {
                self.cancel();
            }
            return true;
        }
        let Self::Confirm {
            recording, name, ..
        } = self
        else {
            return false;
        };
        if *recording != c.recording() {
            self.cancel();
            return false;
        }
        let glyph = mid - vec2(0., 109.);
        p.circle_filled(glyph, 31., alpha(t.accent, 24));
        icon(p, Icon::ScreenShare, glyph, 30., t.accent);
        center_text(
            p,
            mid - vec2(0., 51.),
            r.width(),
            "Начать показ?",
            bold(20.),
            t.text,
        );
        let tile = centered(mid - vec2(0., 3.), r.width().min(415.), 44.);
        p.rect_filled(tile, 11, t.surface);
        center_text(
            p,
            tile.center(),
            tile.width() - 24.,
            name.as_str(),
            bold(14.5),
            t.text,
        );
        center_text(
            p,
            mid + vec2(0., 47.),
            r.width(),
            if *recording {
                "Встреча записывается"
            } else {
                "Участники увидят выбранный источник"
            },
            bold(14.),
            if *recording { t.red } else { t.accent },
        );
        let message = "Закройте личные данные и уведомления. Системный звук не передаётся. При уходе в трей показ остановится.";
        let gal = p.layout(
            message.into(),
            normal(14.),
            t.soft,
            r.width().min(395.) - 12.,
        );
        p.galley(mid + vec2(-gal.size().x * 0.5, 67.), gal, t.soft);
        let a = xy(r.left(), r.bottom() - 43., r.width() * 0.36, 43.);
        let b = Rect::from_min_max(a.right_top() + vec2(9., 0.), r.max);
        if button(ui, "share-cancel", a, "Отмена", false, t).clicked() {
            self.cancel();
        }
        if button(ui, "share-confirm", b, "Начать показ", true, t).clicked()
            && let Self::Confirm {
                recording, item, ..
            } = std::mem::take(self)
            && item.is_none() == demo
        {
            c.share(item, recording);
        }
        true
    }
}
pub(super) fn strip(ui: &Ui, r: Rect, t: Theme, c: &Control) -> Rect {
    let Some(link) = c.display() else {
        return r;
    };
    let area = xy(r.left(), r.top(), r.width(), 40.);
    let p = ui.painter();
    p.rect_filled(area, 10, alpha(t.red, 22));
    let at = area.left_center() + vec2(19., 0.);
    icon(p, Icon::ScreenShare, at, 18., t.red);
    line(
        p,
        at + vec2(17., 0.),
        area.width() - 167.,
        if link.streaming() {
            "Вы показываете экран"
        } else {
            "Запускаем показ…"
        },
        bold(13.5),
        t.text,
    );
    let stop = xy(area.right() - 119., area.top() + 3., 116., 34.);
    if button(
        ui,
        "screen-stop",
        stop,
        "Остановить",
        true,
        Theme {
            action: rgb(0xcb3e52),
            ..t
        },
    )
    .clicked()
    {
        c.stop_display();
    }
    ui.ctx().request_repaint_after_secs(0.3);
    Rect::from_min_max(r.min + vec2(0., 49.), r.max)
}
