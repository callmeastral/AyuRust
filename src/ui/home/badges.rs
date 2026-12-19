//! The verification mark and the warning labels only come from peer flags.
//! A user's chosen emoji has no effect on either one.
use super::*;

#[derive(Clone, Copy)]
pub(super) enum Label<'a> {
    Row(&'a Chat),
    Header(&'a Chat),
    Profile(&'a Chat),
}

#[derive(PartialEq, Debug)]
enum Badge {
    Warning(PeerWarning),
    Verified,
    Emoji(i64),
    Premium,
}

fn badge(c: &Chat, prefs: &Prefs, now: i64) -> Option<Badge> {
    if let Some(warning) = c.warning {
        return Some(Badge::Warning(warning));
    }
    if prefs.streamer || c.kind == Kind::Saved {
        return None;
    }
    if c.verified {
        return Some(Badge::Verified);
    }
    if !prefs.show_status_emoji {
        return None;
    }
    if let Some(status) = c.emoji_status.as_ref().filter(|s| s.visible(now)) {
        return Some(Badge::Emoji(status.doc));
    }
    c.premium.then_some(Badge::Premium)
}

fn emblem(p: &Painter, at: Pos2, r: f32, verified: bool) {
    let (n, outer, inner, ratio) = if verified {
        (12, rgb(0x2485ea), rgb(0x2789ef), 0.84)
    } else {
        (5, rgb(0x776bf8), rgb(0xbe68e9), 0.5)
    };
    let mut mesh = Mesh::default();
    mesh.colored_vertex(at, inner);
    for i in 0..2 * n {
        let angle = std::f32::consts::PI * (i as f32 / n as f32 - 0.5);
        let dir = Vec2::angled(angle);
        let radius = if i % 2 == 0 { r } else { r * ratio };
        mesh.colored_vertex(at + dir * radius, mix(outer, inner, (dir.y + 1.) * 0.5));
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % (n * 2));
    }
    p.add(Shape::mesh(mesh));
    if verified {
        icon(p, Icon::Check, at, 1.31 * r, Color32::WHITE);
    }
}

impl pictures::Pictures {
    pub(super) fn title_badge(
        &mut self,
        p: &Painter,
        slot: Rect,
        title: String,
        where_: Label<'_>,
        prefs: &Prefs,
        t: Theme,
    ) {
        if slot.width() < 4. || !slot.intersects(p.clip_rect()) {
            return;
        }
        let (c, size, centered_title) = match where_ {
            Label::Row(chat) => (chat, 14.7, false),
            Label::Header(chat) => (chat, 16.3, false),
            Label::Profile(chat) => (chat, 18., true),
        };
        let now = chrono::Utc::now().timestamp();
        let mark = badge(c, prefs, now);
        let edge = size + 3.;
        let width = match mark {
            Some(Badge::Warning(_)) => 43.,
            Some(_) => edge,
            None => 0.,
        };
        let extra = if width > 0. && slot.width() > width + 12. {
            width + 4.
        } else {
            0.
        };
        if extra == 0. && !centered_title {
            line(
                p,
                slot.left_center(),
                slot.width(),
                title,
                bold(size),
                t.text,
            );
            return;
        }
        let mut job = text::LayoutJob::simple_singleline(title, bold(size), t.text);
        job.wrap.max_width = (slot.width() - extra).max(4.);
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        let g = p.layout_job(job);
        let extent = g.size();
        let x = if centered_title {
            slot.center().x - (extent.x + extra) * 0.5
        } else {
            slot.left()
        };
        p.galley(pos2(x, slot.center().y - extent.y * 0.5), g, t.text);
        if extra == 0. {
            return;
        }
        let at = pos2(
            (x + extent.x + 4. + width / 2.).min(slot.right() - width / 2.),
            slot.center().y,
        );
        match mark {
            Some(Badge::Verified) => emblem(p, at, edge * 0.48, true),
            Some(Badge::Premium) => emblem(p, at, edge * 0.5, false),
            Some(Badge::Warning(warning)) => {
                let r = centered(at, width, 17.);
                p.rect_stroke(r, 5, Stroke::new(1., t.red), StrokeKind::Inside);
                text(
                    p,
                    at,
                    Align2::CENTER_CENTER,
                    warning.label(),
                    bold(10.5),
                    t.red,
                );
            }
            Some(Badge::Emoji(doc)) => {
                if let Some(until) = c.emoji_status.as_ref().and_then(|s| s.until) {
                    p.ctx().request_repaint_after(Duration::from_secs(
                        (i64::from(until) - now).max(1) as u64,
                    ));
                }
                if !self.draw_emoji(p, centered(at, edge, edge), doc, t.accent, prefs) {
                    icon(p, Icon::Emoji, at, edge * 0.88, t.accent);
                }
            }
            None => (),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn peer_flags_cannot_be_emulated_or_hidden_by_emoji_status() {
        let mut c = Chat {
            premium: true,
            kind: Kind::User,
            emoji_status: Some(StatusEmoji {
                doc: 75,
                until: Some(200),
                gift: None,
            }),
            ..Default::default()
        };
        let mut p = Prefs::default();
        assert_eq!(badge(&c, &p, 199), Some(Badge::Emoji(75)));
        assert_eq!(badge(&c, &p, 200), Some(Badge::Premium));
        p.show_status_emoji = false;
        assert_eq!(badge(&c, &p, 198), None);
        c.verified = true;
        assert_eq!(badge(&c, &p, 198), Some(Badge::Verified));
        p.streamer = true;
        assert_eq!(badge(&c, &p, 198), None);
        c.warning = PeerWarning::flags(false, true);
        assert_eq!(badge(&c, &p, 198), Some(Badge::Warning(PeerWarning::Fake)));
        c.warning = PeerWarning::flags(true, true);
        assert_eq!(badge(&c, &p, 198), Some(Badge::Warning(PeerWarning::Scam)));
    }
}
