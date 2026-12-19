//! Distribute each visible trio using its GIF metadata. A constant row pitch
//! keeps the keyboard, page loading and scroll position independent of network
//! timing. Actual decoded frames are always fitted inside these slots.
use super::*;

#[derive(Clone, Copy)]
pub(super) struct Row {
    fractions: [f32; 4],
}
impl Row {
    pub(super) fn layout(width: f32, items: &[StickerItem]) -> Self {
        const FALLBACK: f32 = 4. / 3.;
        let min = 0.55_f32.max(68. / width.max(1.)).min(1.);
        let mut weights = [FALLBACK; 3];
        for (weight, item) in weights.iter_mut().zip(items) {
            let [w, h] = item.resolution;
            if w > 0 && h > 0 {
                *weight = (f32::from(w) / f32::from(h)).clamp(0.5, 2.6);
            }
        }
        let mut room = 3.;
        let mut units = weights.iter().sum::<f32>();
        let mut sized = [0.; 3];
        // Clamp each slot once, then distribute the remaining space.
        for _ in 0..2 {
            for (slot, weight) in sized.iter_mut().zip(weights) {
                if *slot == 0. && weight * room < min * units {
                    *slot = min;
                    room -= min;
                    units -= weight;
                }
            }
        }
        for (slot, weight) in sized.iter_mut().zip(weights) {
            if *slot == 0. {
                *slot = weight * room / units.max(0.01);
            }
        }
        Self {
            fractions: [0., sized[0], sized[0] + sized[1], 3.],
        }
    }
    pub(super) fn tile(self, base: Pos2, column: usize, width: f32, height: f32) -> Rect {
        let left = base.x + self.fractions[column] * width;
        let right = base.x + self.fractions[column + 1] * width;
        xy(left, base.y, right - left, height)
    }
}

pub(super) fn paint(p: &Painter, area: Rect, tex: &TextureHandle, t: Theme) {
    let fit = pictures::fit(area, tex);
    if area.width() - fit.width() > 1. || area.height() - fit.height() > 1. {
        p.rect_filled(area, 9, alpha(t.rail, 104));
    }
    pictures::picture(p, fit, tex, 9, false);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(resolution: [u16; 2]) -> StickerItem {
        StickerItem {
            resolution,
            gif: true,
            ..Default::default()
        }
    }
    #[test]
    fn proportional_slots_fill_the_row_with_an_accessible_minimum_for_any_order() {
        let sizes = [
            [0, 0],
            [1, 0],
            [0, 1],
            [200, 400],
            [280, 320],
            [120, 120],
            [356, 208],
            [u16::MAX, 1],
            [1, u16::MAX],
        ];
        let origin = pos2(4.5, 80.);
        for base in [56., 68., 76., 96., 123.5, 188., 221., 331.] {
            for a in sizes {
                for b in sizes {
                    for c in sizes {
                        let row = Row::layout(base, &[item(a), item(b), item(c)]);
                        let mut end = origin.x;
                        for i in 0..3 {
                            let r = row.tile(origin, i, base, 88.);
                            assert!((r.left() - end).abs() < 0.001);
                            assert!(
                                r.width() + 0.001 >= base.min(68.).max(base * 0.55),
                                "{base} {a:?} {b:?} {c:?} {r:?}"
                            );
                            assert_eq!(r.height(), 88.);
                            end = r.right();
                        }
                        assert!((end - origin.x - 3. * base).abs() < 0.001);
                    }
                }
            }
        }
    }

    #[test]
    fn empty_or_missing_sizes_use_equal_slots_and_portrait_is_narrower() {
        for items in [
            vec![],
            vec![item([0, 128])],
            vec![item([0, 0]), item([400, 300])],
            vec![item([128, 64]); 3],
        ] {
            let row = Row::layout(130., &items);
            for i in 0..3 {
                let w = row.tile(Pos2::ZERO, i, 130., 100.).width();
                assert!((w - 130.).abs() < 0.001);
            }
        }
        let row = Row::layout(
            130.,
            &[item([240, 380]), item([312, 312]), item([312, 176])],
        );
        let width = |i| row.tile(Pos2::ZERO, i, 130., 100.).width();
        assert!(width(0) < width(1) && width(1) < width(2));
    }
}
