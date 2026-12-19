use super::*;
use std::f32::consts::{FRAC_PI_2, TAU};

fn ring(p: &Painter, c: Pos2, peer: &StoryPeer, t: Theme, palette: Option<[Color32; 2]>) {
    let count = peer.posts.len().clamp(1, 24);
    let arc = TAU / count as f32;
    let gap = if count == 1 { 0. } else { 0.087 };
    let points = (60 / count).max(4);
    for (i, mark) in peer.posts.iter().rev().take(count).rev().enumerate() {
        let start = arc * i as f32 + gap * 0.5 - FRAC_PI_2;
        let line: Vec<Pos2> = (0..=points)
            .map(|step| c + Vec2::angled(start + (arc - gap) * step as f32 / points as f32) * 23.5)
            .collect();
        let seen = mark.id <= peer.seen;
        if !seen
            && !mark.close
            && let Some([a, b]) = palette
        {
            let mut mesh = Mesh::default();
            for (i, pos) in line.iter().enumerate() {
                let dir = (*pos - c).normalized();
                let color = mix(a, b, (dir.y + 1.) * 0.5);
                mesh.colored_vertex(*pos - dir * 1.25, color);
                mesh.colored_vertex(*pos + dir * 1.25, color);
                if i > 0 {
                    let n = i as u32 * 2;
                    mesh.add_triangle(n - 2, n - 1, n);
                    mesh.add_triangle(n, n - 1, n + 1);
                }
            }
            p.add(Shape::mesh(mesh));
            continue;
        }
        let color = if seen {
            alpha(t.dim, 125)
        } else if mark.close {
            t.green
        } else {
            t.accent
        };
        p.add(Shape::line(
            line,
            Stroke::new(if seen { 1.5 } else { 2.5 }, color),
        ));
    }
}

impl Desk {
    pub(in crate::ui::home) fn story_strip(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        prefs: &Prefs,
        t: Theme,
    ) -> f32 {
        if !prefs.stories
            || prefs.streamer
            || !matches!(self.filter, Section::All | Section::Archive)
        {
            return 0.;
        }
        let index = self.feed_index();
        let feed = &mut self.stories.feeds[index];
        if feed.peers.is_empty() {
            return 0.;
        }
        let p = ui.painter().with_clip_rect(r);
        let paged = feed.peers.len() > (r.width() / 61.).floor() as usize;
        let margin = if paged { 22. } else { 0. };
        let visible = ((r.width() - margin * 2.) / 61.).floor().max(1.) as usize;
        let step = ((r.width() - margin * 2.) / visible as f32).min(82.);
        let max = feed.peers.len().saturating_sub(visible);
        feed.offset = feed.offset.min(max);
        if paged {
            let mut move_by = 0i32;
            for (dir, at, glyph) in [
                (-1, r.left() + 11., Icon::Back),
                (1, r.right() - 11., Icon::Next),
            ] {
                if dir < 0 && feed.offset == 0 || dir > 0 && feed.offset == max {
                    continue;
                }
                let c = pos2(at, r.top() + 30.);
                let a = hit(ui, ("stories", dir), centered(c, 21., 52.));
                icon(
                    &p,
                    glyph,
                    c,
                    18.,
                    if a.hovered() { t.accent } else { t.soft },
                );
                if a.clicked() {
                    move_by = dir * visible as i32;
                }
            }
            if ui.rect_contains_pointer(r) {
                let d = crate::ui::widgets::take_panel_delta(ui.ctx());
                feed.wheel += d.y + d.x;
                if feed.wheel.abs() >= 36. {
                    move_by = -(feed.wheel / 36.) as i32;
                    feed.wheel %= 36.;
                }
            }
            feed.offset = (feed.offset as i32 + move_by).clamp(0, max as i32) as usize;
        }
        let mut open = None;
        for (i, item) in feed
            .peers
            .iter()
            .skip(feed.offset)
            .take(visible)
            .enumerate()
        {
            let center = pos2(r.left() + margin + step * (0.5 + i as f32), r.top() + 29.);
            let button = hit(
                ui,
                ("story", item.peer.id),
                centered(center + vec2(0., 8.), step - 2., 72.),
            )
            .on_hover_text(format!("{} · Истории", item.peer.title));
            if button.hovered() {
                p.rect_filled(button.rect, 11, t.hover);
            }
            self.images.portrait(
                &p,
                centered(center, 39., 39.),
                &item.peer,
                prefs,
                t,
                PortraitMode::Story,
            );
            let palette = if prefs.streamer {
                None
            } else {
                self.accents.ring(&item.peer, t.dark)
            };
            ring(&p, center, item, t, palette);
            let first = item
                .peer
                .title
                .split_whitespace()
                .next()
                .unwrap_or("История");
            let galley = p.layout_no_wrap(first.to_owned(), normal(11.5), t.soft);
            let width = galley.size().x.min(step - 7.);
            line(
                &p,
                center + vec2(-width * 0.5, 36.),
                step - 7.,
                first,
                normal(11.5),
                t.soft,
            );
            if button.clicked()
                && let Some(mark) = item
                    .posts
                    .iter()
                    .find(|s| s.id > item.seen)
                    .or_else(|| item.posts.first())
            {
                open = Some(StoryKey {
                    chat: item.peer.id,
                    id: mark.id,
                });
            }
        }
        if let Some(key) = open {
            self.open_story(key);
        }
        r.height() + 5.
    }
}
