//! Fixed navigation at each end keeps the same hit targets during loading.
//! Only covers intersecting the strip can start thumbnail requests.
use super::*;

const CELL: f32 = 39.;
const ARROW: f32 = 22.;

#[derive(Clone, Copy)]
pub(super) struct Window {
    rect: Rect,
    count: usize,
    arrows: bool,
}

impl Window {
    pub(super) fn new(r: Rect, count: usize) -> Self {
        let arrows = count as f32 * CELL > r.width() && r.width() >= 2. * ARROW + CELL;
        let rect = if arrows {
            r.shrink2(vec2(ARROW, 0.))
        } else {
            r
        };
        Self {
            rect,
            count,
            arrows,
        }
    }
    pub(super) fn update(self, scroll: &mut Scroll, reveal: Option<usize>) {
        let width = f64::from(self.rect.width());
        scroll.resize(self.count as f64 * f64::from(CELL), width);
        if let Some(index) = reveal.filter(|&i| i < self.count) {
            let x = index as f64 * f64::from(CELL);
            if x < scroll.offset() {
                scroll.jump(x);
            } else if x + f64::from(CELL) > scroll.offset() + width {
                scroll.jump(x + f64::from(CELL) - width);
            }
        }
    }
    pub(super) fn row(
        self,
        ui: &mut Ui,
        scroll: &mut Scroll,
        t: Theme,
        prefs: &Prefs,
        gif: bool,
    ) -> Ui {
        let p = ui.painter();
        let rail = if self.arrows {
            self.rect.expand2(vec2(ARROW, 0.))
        } else {
            self.rect
        };
        strip_input(ui, rail, scroll, prefs.motion());
        if self.arrows {
            for (forward, x, glyph, tip) in [
                (
                    false,
                    rail.left() + ARROW / 2.,
                    Icon::Back,
                    if gif {
                        "Предыдущие категории"
                    } else {
                        "Предыдущие наборы"
                    },
                ),
                (
                    true,
                    rail.right() - ARROW / 2.,
                    Icon::Next,
                    if gif {
                        "Следующие категории"
                    } else {
                        "Следующие наборы"
                    },
                ),
            ] {
                let cell = centered(pos2(x, rail.center().y), ARROW, rail.height());
                let active = if forward {
                    scroll.remaining()
                } else {
                    scroll.offset()
                } > 0.1;
                let mut color = alpha(t.dim, 100);
                if active {
                    let res = hit(ui, ("step-media", gif, forward), cell).on_hover_text(tip);
                    color = if res.hovered() { t.accent } else { t.soft };
                    if res.clicked() {
                        let delta = (self.rect.width() / CELL).floor().max(1.) * CELL;
                        let to = scroll.offset() + f64::from(if forward { delta } else { -delta });
                        scroll.seek(to, prefs.smooth);
                        ui.ctx().request_repaint();
                    }
                }
                icon(p, glyph, cell.center(), 16., color);
            }
        }
        child(ui, ("quick-media-strip", gif), self.rect)
    }

    pub(super) fn cell(self, index: usize, offset: f32) -> Rect {
        let at = self.rect.left_center() + vec2((index as f32 + 0.5) * CELL - offset, 0.);
        centered(at, CELL - 3., 34.)
    }

    pub(super) fn visible(self, x: f32) -> std::ops::Range<usize> {
        let start = (x / CELL).floor() as usize;
        let end = ((x + self.rect.width()) / CELL).ceil() as usize;
        start.min(self.count)..end.min(self.count)
    }
}

impl Picker {
    pub(super) fn sticker_tabs(
        &self,
        d: &mut Desk,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
    ) -> Option<Shelf> {
        d.warm_sticker_bar();
        let p = ui.painter();
        let mut next = None;
        for (x, name, glyph, shelf) in [
            (
                r.left() + 20.,
                "Недавние стикеры",
                Icon::Clock,
                Shelf::Recent,
            ),
            (
                r.left() + 58.,
                "Любимые стикеры",
                Icon::Heart,
                Shelf::Favorites,
            ),
            (r.right() - 19., "Все мои наборы", Icon::Menu, Shelf::Packs),
        ] {
            let cell = centered(pos2(x, r.center().y), 35., 34.);
            let res = hit(ui, ("sticker-view", name), cell).on_hover_text(name);
            let current = d.stickers.tab == shelf;
            if current || res.hovered() {
                p.rect_filled(cell, 10, if current { t.selected } else { t.hover });
            }
            icon(
                p,
                glyph,
                cell.center(),
                20.,
                if current { t.accent } else { t.soft },
            );
            if res.clicked() && !current {
                next = Some(shelf);
            }
        }
        let space = r.shrink2(vec2(0., 1.));
        let rail = Rect::from_min_max(space.min + vec2(84., 0.), space.max - vec2(40., 0.));
        p.vline(
            rail.left() - 4.,
            rail.top() + 7. ..=rail.bottom() - 7.,
            Stroke::new(1., t.border),
        );
        let bar = &mut d.stickers.shortcuts;
        if bar.packs.is_empty() {
            let caption = if bar.waiting.is_some() {
                "Загрузка…"
            } else {
                "Мои наборы"
            };
            let resp = hit(ui, "all-packs-shortcut", rail);
            if resp.hovered() {
                p.rect_filled(rail, 10, t.hover);
            }
            text(
                p,
                rail.center(),
                Align2::CENTER_CENTER,
                caption,
                bold(13.),
                t.soft,
            );
            return next.or_else(|| {
                (resp.clicked() && d.stickers.tab != Shelf::Packs).then_some(Shelf::Packs)
            });
        }

        let window = Window::new(rail, bar.packs.len());
        let reveal = bar
            .reveal
            .take()
            .and_then(|slug| bar.packs.iter().position(|p| p.slug == slug));
        window.update(&mut bar.scroll, reveal);
        let row = window.row(ui, &mut bar.scroll, t, prefs, false);
        let p = row.painter();
        let offset = bar.scroll.offset() as f32;
        let active = if let Shelf::Pack(slug) = &d.stickers.tab {
            Some(slug.as_str())
        } else {
            None
        };
        for i in window.visible(offset) {
            let set = &bar.packs[i];
            let cell = window.cell(i, offset);
            let at = cell.center();
            let res = hit(&row, ("sticker-cover", set.id), cell).on_hover_text(&set.title);
            let current = active == Some(&set.slug);
            if current || res.hovered() {
                p.rect_filled(cell, 10, if current { t.selected } else { t.hover });
            }
            if set.art.is_none()
                && let Some(c) = set.title.trim().chars().next()
            {
                p.circle_filled(at, 12., t.selected);
                text(
                    p,
                    at,
                    Align2::CENTER_CENTER,
                    c.to_uppercase().to_string(),
                    bold(13.),
                    t.accent,
                );
            } else {
                d.images.cover(p, centered(at, 27., 27.), set, t, prefs);
            }
            if res.clicked() && !current {
                next = Some(Shelf::Pack(set.slug.clone()));
            }
        }
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_strip_renders_only_intersecting_covers_and_reveals_the_last() {
        for width in [114., 140., 246., 360.] {
            let w = Window::new(xy(0., 0., width, 34.), 2_000);
            let mut scroll = Scroll::default();
            w.update(&mut scroll, Some(1_999));
            assert!(w.arrows);
            assert!(scroll.at_end());
            let visible = w.visible(scroll.offset() as f32);
            assert!(visible.len() <= 10);
            assert_eq!(visible.end, 2_000);
            w.update(&mut scroll, Some(0));
            assert_eq!(scroll.offset(), 0.);
            assert_eq!(w.visible(0.).start, 0);
            w.update(&mut scroll, Some(424));
            assert!(w.visible(scroll.offset() as f32).contains(&424));
        }
    }
    #[test]
    fn resizing_to_a_small_collection_clamps_old_scroll_and_drops_arrows() {
        let r = xy(0., 0., 260., 34.);
        let mut s = Scroll::default();
        Window::new(r, 70).update(&mut s, Some(69));
        assert!(s.offset() > 0.);
        let w = Window::new(r, 3);
        w.update(&mut s, Some(69));
        assert!(!w.arrows);
        assert_eq!(w.visible(s.offset() as f32), 0..3);
        assert_eq!(s.offset(), 0.);
    }
}
