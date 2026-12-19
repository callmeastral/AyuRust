//! Press and slide in a media grid. Data is borrowed again from the visible
//! cells each frame. A preview never dispatches a send or favourite action.
use super::*;
use crate::{settings::PeekMode, telegram::GifKey};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Grid {
    Picker,
    Catalogue,
    Hints,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Cell {
    grid: Grid,
    key: GifKey,
    index: usize,
}
struct Press {
    source: Cell,
    origin: Pos2,
    deadline: f64,
    active: bool,
    selected: Cell,
    start_seen: bool,
    current: Option<(Rect, Rect)>,
    target: (Option<ChatId>, Option<MsgId>),
}
#[derive(Default)]
pub(in crate::ui::home) struct Hold {
    press: Option<Press>,
    suppress: bool,
    released: Option<Cell>,
    start: Option<f64>,
    pointer: Option<Pos2>,
    target: (Option<ChatId>, Option<MsgId>),
    sample: Option<usize>,
}
impl Hold {
    pub(in crate::ui::home) fn sample(&mut self, at: usize) {
        self.sample = Some(at);
    }
    fn cancel(&mut self) {
        self.suppress |= self.press.take().is_some();
        self.sample = None;
        self.start = None;
    }
    pub(in crate::ui::home) fn escape(&mut self, ctx: &Context) -> bool {
        if (self.press.is_some() || self.sample.is_some())
            && ctx.input_mut(|i| {
                i.consume_key(Modifiers::NONE, Key::Escape)
                    || i.consume_key(Modifiers::ALT, Key::Escape)
            })
        {
            self.cancel();
            ctx.request_repaint();
            return true;
        }
        false
    }
    pub(in crate::ui::home) fn begin(
        &mut self,
        ctx: &Context,
        prefs: &Prefs,
        target: (Option<ChatId>, Option<MsgId>),
        hidden: bool,
    ) {
        self.start = None;
        self.released = None;
        self.pointer = None;
        self.target = target;
        if hidden || prefs.streamer || prefs.peek == PeekMode::Off {
            self.cancel();
            if !ctx.input(|i| i.pointer.primary_down() || i.pointer.primary_released()) {
                self.suppress = false;
            }
            return;
        }
        if self.press.is_none()
            && self.sample.is_none()
            && !self.suppress
            && !ctx.input(|i| i.pointer.primary_pressed())
        {
            return;
        }
        ctx.input(|i| {
            let mouse = &i.pointer;
            let down = mouse.primary_down();
            let released = mouse.primary_released();
            if mouse.primary_pressed() || mouse.secondary_pressed() {
                self.sample = None;
            }
            if self.sample.is_some() {
                self.press = None;
                self.suppress = true;
                return;
            }
            if mouse.primary_pressed() {
                self.press = None;
                self.suppress = false;
            } else if !down && !released && !mouse.secondary_pressed() {
                self.suppress = false;
            }
            if !i.focused
                || mouse.secondary_pressed()
                || mouse.button_pressed(PointerButton::Middle)
                || i.events
                    .iter()
                    .any(|e| matches!(e, Event::MouseWheel { .. } | Event::PointerGone))
                || i.modifiers.command
                || i.modifiers.ctrl
                || i.modifiers.shift
                || i.modifiers.mac_cmd
            {
                self.cancel();
                return;
            }
            self.pointer = mouse.interact_pos();
            let Some(at) = self.pointer else {
                self.cancel();
                return;
            };
            if mouse.primary_pressed() && released && i.modifiers.alt {
                self.suppress = true;
                return;
            }
            if mouse.primary_pressed() && down && (i.modifiers.alt || prefs.peek == PeekMode::Hold)
            {
                self.start = Some(
                    i.time
                        + if i.modifiers.alt {
                            0.
                        } else {
                            f64::from(prefs.peek_delay_ms) / 1000.
                        },
                );
                return;
            }
            let Some(p) = self.press.as_mut() else { return };
            if p.target != target || (!p.active && p.origin.distance(at) > 8.) {
                self.cancel();
                return;
            }
            p.start_seen = false;
            p.current = None;
            if i.time >= p.deadline {
                p.active = true;
                self.suppress = true;
            }
            if released || !down {
                // egui can still report a click when a short preview delay elapsed.
                // Retain suppression until all cells have processed this release.
                if !released {
                    self.cancel();
                } else {
                    self.released = Some(p.source);
                    self.press = None;
                }
            }
        });
    }
    pub(super) fn tile(
        &mut self,
        r: &Response,
        bounds: Rect,
        grid: Grid,
        index: usize,
        item: &StickerItem,
    ) -> bool {
        if item.custom.is_some() {
            return !self.suppress;
        }
        let cell = Cell {
            grid,
            index,
            key: item.key(),
        };
        let area = r.interact_rect.intersect(bounds);
        let sample = grid == Grid::Picker && self.sample == Some(index);
        if self.press.is_none() && (sample || self.start.is_some() && r.is_pointer_button_down_on())
        {
            let origin = if sample {
                area.center()
            } else {
                self.pointer.unwrap_or(Pos2::ZERO)
            };
            if area.is_positive() && area.contains(origin) {
                let deadline = self.start.take().unwrap_or_default();
                let now = r.ctx.input(|i| i.time);
                let active = sample || now >= deadline;
                self.suppress = active;
                self.press = Some(Press {
                    source: cell,
                    origin,
                    deadline,
                    active,
                    selected: cell,
                    start_seen: true,
                    current: None,
                    target: self.target,
                });
            }
        }
        if let Some(p) = &mut self.press {
            if p.source == cell && area.is_positive() && area.contains(p.origin) {
                p.start_seen = true;
            }
            if p.active && p.source.grid == grid && area.is_positive() {
                if !sample && self.pointer.is_some_and(|at| area.contains(at)) {
                    p.selected = cell;
                }
                if p.selected == cell {
                    p.current = Some((bounds, area));
                }
            }
        }
        !self.suppress && self.released.is_none_or(|expected| expected == cell)
    }
    #[cfg(test)]
    pub(in crate::ui::home) fn showing(&self) -> Option<i64> {
        self.press
            .as_ref()
            .filter(|p| p.active && p.current.is_some())
            .map(|p| p.selected.key.id)
    }
}

impl Desk {
    pub(in crate::ui::home) fn show_media_hold(&mut self, ctx: &Context, t: Theme, prefs: &Prefs) {
        let Some(p) = &self.media_hold.press else {
            return;
        };
        let target = (self.active, self.threads.current.as_ref().map(|v| v.top));
        let valid = match p.source.grid {
            Grid::Picker => self.stickers.live && self.emoji_open && !self.sheet.open(),
            Grid::Catalogue => self.stickers.live && matches!(self.sheet, Sheet::Stickers),
            Grid::Hints => !self.sheet.open() && !self.emoji_open,
        };
        if !p.start_seen || !valid || target != p.target || prefs.streamer || self.obscured {
            self.media_hold.cancel();
            return;
        }
        if !p.active {
            let delay = (p.deadline - ctx.input(|i| i.time)).clamp(0., 1.);
            ctx.request_repaint_after(Duration::from_secs_f64(delay));
            return;
        }
        let offline = self.offline();
        let items = if p.selected.grid == Grid::Hints {
            &self.sticker_hints.visible
        } else {
            &self.stickers.data.items
        };
        let Some((item, (bounds, tile))) = items
            .get(p.selected.index)
            .filter(|v| v.key() == p.selected.key)
            .zip(p.current)
        else {
            self.media_hold.cancel();
            return;
        };
        let paint = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::unique("sticker-hold")));
        paint.rect_stroke(tile, 10, Stroke::new(2., t.accent), StrokeKind::Inside);
        let Some(card) = placement(ctx.content_rect(), bounds, tile, item.gif) else {
            return;
        };
        paint.rect_filled(
            card.translate(vec2(0., 4.)).expand(3.),
            20,
            alpha(Color32::BLACK, 31),
        );
        soft_rect(&paint, card, 17, t.panel, t.border);
        let area = Rect::from_min_max(card.min + vec2(10., 10.), card.max - vec2(10., 37.));
        if item.gif {
            let key = if item.web {
                ImageKey::WebGif(item.id)
            } else {
                ImageKey::Sticker(item.id)
            };
            if let Some(texture) = self
                .images
                .clips
                .gif(&paint, area, item.key(), None)
                .or_else(|| self.images.get(key, true))
            {
                pictures::picture(&paint, pictures::fit(area, &texture), &texture, 10, false);
            } else {
                icon(&paint, Icon::Image, area.center(), 26., t.soft);
            }
        } else {
            draw(
                &mut self.images,
                &paint,
                area,
                item,
                t,
                offline,
                prefs.animate_stickers,
            );
        }
        let title = if card.width() >= 214. {
            "Отпустите, чтобы закрыть"
        } else {
            "Отпустите для выхода"
        };
        center_text(
            &paint,
            card.center_bottom() - vec2(0., 20.),
            card.width() - 12.,
            title,
            normal(13.),
            t.soft,
        );
    }
}

/// Keep the grid available for scrubbing. On narrow windows, float above or
/// below the pointed tile rather than covering it with a full-screen overlay.
fn placement(screen: Rect, bounds: Rect, tile: Rect, gif: bool) -> Option<Rect> {
    let screen = screen.shrink(10.);
    let gap = 14.;
    let left = bounds.left() - screen.left() - gap;
    let right = screen.right() - bounds.right() - gap;
    let top = tile.top() - screen.top() - gap;
    let bottom = screen.bottom() - tile.bottom() - gap;
    let beside = left.max(right) >= 232.;
    let width = if beside {
        left.max(right)
    } else {
        screen.width()
    };
    let height = if beside {
        screen.height()
    } else {
        top.max(bottom)
    };
    let ratio = if gif { 1.32 } else { 1. };
    let art = (width - 20.)
        .min((height - 47.) * ratio)
        .min(if gif { 320. } else { 248. });
    if art < 78. {
        return None;
    }
    let w = (art + 20.).max(198.).min(width);
    let h = art / ratio + 47.;
    let (x, y) = if beside {
        let x = if left >= right {
            bounds.left() - gap - w
        } else {
            bounds.right() + gap
        };
        let y = (bounds.center().y - h / 2.)
            .clamp(screen.top(), (screen.bottom() - h).max(screen.top()));
        (x, y)
    } else {
        let y = if top > bottom {
            tile.top() - gap - h
        } else {
            tile.bottom() + gap
        };
        (screen.center().x - w / 2., y)
    };
    Some(xy(x.round(), y.round(), w, h))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compact_and_wide_previews_leave_the_active_tile_uncovered() {
        for (w, h) in [
            (320., 440.),
            (420., 560.),
            (432., 620.),
            (900., 676.),
            (1777., 950.),
        ] {
            let screen = xy(0., 0., w, h);
            for bounds in [
                xy(w - 388., 35., 380., h - 70.),
                centered(screen.center(), w.min(480.), h - 60.),
            ] {
                for anchor in [bounds.top(), bounds.center().y - 43., bounds.bottom() - 86.] {
                    let tile = xy(bounds.center().x - 44., anchor, 88., 86.);
                    for gif in [false, true] {
                        let card = placement(screen, bounds, tile, gif).unwrap();
                        assert!(screen.contains_rect(card));
                        assert!(!tile.intersects(card));
                        assert!(card.width() >= 190. && card.height() >= 120.);
                    }
                }
            }
        }
    }
}
