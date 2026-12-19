//! While the palette owns the input, leave the original grid behind it.
//! Keep layout independent of the animation or the currently active atlas.
use super::*;

fn card(view: Rect, source: Rect, dual: bool) -> Rect {
    let gap = 4.;
    let w = (view.width() - gap * 2.).clamp(1., if dual { 284. } else { 324. });
    let h = (view.height() - gap * 2.).clamp(1., if dual { 292. } else { 61. });
    let x = (source.center().x - w / 2.).clamp(
        view.left() + gap,
        (view.right() - w - gap).max(view.left() + gap),
    );
    let top = view.top() + gap;
    let bottom = (view.bottom() - gap - h).max(top);
    let below = source.bottom() + gap;
    let above = source.top() - gap - h;
    let y = if below <= bottom {
        below
    } else if above >= top {
        above
    } else {
        source.center().y - h / 2.
    };
    xy(x, y.clamp(top, bottom), w, h)
}

impl Picker {
    pub(super) fn palette(
        &self,
        local: &Local,
        ui: &Ui,
        area: Rect,
        base: usize,
        t: Theme,
        literal: bool,
    ) -> Option<Rect> {
        let all = emoji::entries();
        let w = (area.width() - 8.) / 9.;
        let h = w.min(42.);
        let offset = self.before_tones.offset() as f32;
        let start = (offset / h).floor() as usize;
        let end = start + (area.height() / h).ceil() as usize + 1;
        let p = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
        let mut source = Rect::from_center_size(area.center(), vec2(w, h));
        for (i, &id) in self
            .visible
            .iter()
            .enumerate()
            .take(end * 9)
            .skip(start * 9)
        {
            let v = all[id];
            let slot = xy(
                area.left() + w * (i % 9) as f32,
                (area.top() + h * (i / 9) as f32 - offset).round(),
                w,
                h,
            );
            if v.base == base {
                source = slot;
                p.rect_filled(slot.shrink(1.), 10, t.selected);
            }
            let idx = if literal {
                id
            } else {
                local.preferred_tone(v.base).unwrap_or(id)
            };
            text(
                &p,
                slot.center(),
                Align2::CENTER_CENTER,
                all[idx].value,
                emoji_font((w * 0.61).clamp(18., 28.)),
                t.text,
            );
            if all[v.base].variants > 0 {
                p.circle_filled(slot.right_bottom() - vec2(5., 5.), 1.75, t.dim);
            }
        }
        p.rect_filled(area, 0, alpha(t.panel, 97));
        let r = card(area, source, all[base].variants > 5);
        if ui.input(|i| {
            i.pointer.any_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|pos| area.contains(pos) && !r.contains(pos))
        }) {
            return None;
        }
        p.rect_filled(
            r.translate(vec2(0., 2.)).expand(2.),
            16,
            alpha(Color32::BLACK, 30),
        );
        soft_rect(&p, r, 15, t.panel, t.border);
        Some(r.shrink(6.))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn palette_stays_on_screen_and_avoids_its_source_when_space_allows() {
        for w in [244., 318., 374., 491.] {
            for h in [42., 61., 94., 288., 360., 480.] {
                for x in [0., 0.3, 0.9] {
                    for y in [-0.07, 0., 0.42, 0.72, 1.] {
                        let view = xy(41., 80., w, h);
                        let source = xy(41. + x * w, 80. + y * h, 38., 38.);
                        for dual in [false, true] {
                            let rect = card(view, source, dual);
                            assert!(view.contains_rect(rect));
                            if !dual && h > 220. {
                                assert!(!source.intersects(rect));
                            }
                        }
                    }
                }
            }
        }
    }
}
