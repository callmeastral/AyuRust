use super::*;
use crate::telegram::EmojiDoc;

const CACHE: usize = 512;
const BATCH: usize = 40;
const NEGATIVE_TTL: Duration = Duration::from_secs(60);

#[derive(Default)]
pub(super) struct Bank {
    known: HashMap<i64, (u64, EmojiDoc)>,
    clock: u64,
    wanted: Vec<i64>,
    failed: HashMap<i64, Instant>,
    request: Option<Ticket>,
}
impl Bank {
    pub(super) fn monochrome(&self, id: i64) -> bool {
        self.known.get(&id).is_some_and(|(_, d)| d.monochrome)
    }
    fn descriptor(&mut self, id: i64, allow: bool) -> Option<&EmojiDoc> {
        if let Some((age, d)) = self.known.get_mut(&id) {
            self.clock = self.clock.wrapping_add(1);
            *age = self.clock;
            return Some(d);
        }
        if allow
            && id != 0
            && self.wanted.len() < BATCH
            && !self.wanted.contains(&id)
            && self
                .failed
                .get(&id)
                .is_none_or(|at| at.elapsed() >= NEGATIVE_TTL)
        {
            self.wanted.push(id);
        }
        None
    }
    fn store(&mut self, d: EmojiDoc) {
        if self.known.len() >= CACHE
            && let Some(id) = self.known.iter().min_by_key(|(_, v)| v.0).map(|(k, _)| *k)
        {
            self.known.remove(&id);
        }
        self.clock = self.clock.wrapping_add(1);
        self.failed.remove(&d.id);
        self.known.insert(d.id, (self.clock, d));
    }
}
pub(super) fn mask(image: &mut ColorImage) {
    for pixel in image.pixels_mut() {
        *pixel = Color32::from_white_alpha(pixel.a());
    }
}
impl Pictures {
    pub(in crate::ui::home) fn install_topic_icons(&mut self, items: &[EmojiDoc]) {
        for item in items.iter().take(256) {
            if item.id != 0 {
                self.custom.store(item.clone());
            }
        }
    }
    pub(in crate::ui::home) fn emoji_ready(
        &mut self,
        ticket: Ticket,
        ids: Vec<i64>,
        result: Result<Reply, String>,
    ) {
        let items = &mut self.custom;
        if items.request != Some(ticket) {
            return;
        }
        items.request = None;
        if items.failed.len() > CACHE {
            items.failed.retain(|_, at| at.elapsed() < NEGATIVE_TTL);
        }
        if items.failed.len() > CACHE {
            items.failed.clear();
        }
        let now = Instant::now();
        for &id in &ids {
            items.failed.insert(id, now);
        }
        if let Ok(Reply::CustomEmoji(docs)) = result {
            for meta in docs {
                if ids.contains(&meta.id) && meta.id != 0 {
                    items.store(meta);
                }
            }
        }
    }
    pub(in crate::ui::home) fn emoji_alt(&self, id: i64) -> Option<&str> {
        self.custom.known.get(&id).map(|(_, d)| d.alt.as_str())
    }
    pub(in crate::ui::home) fn draw_emoji(
        &mut self,
        p: &Painter,
        r: Rect,
        id: i64,
        color: Color32,
        prefs: &Prefs,
    ) -> bool {
        !prefs.streamer && self.paint_emoji(p, r, id, color, prefs.auto_photos)
    }
    pub(in crate::ui::home) fn paint_emoji(
        &mut self,
        p: &Painter,
        r: Rect,
        id: i64,
        color: Color32,
        load: bool,
    ) -> bool {
        if !p.clip_rect().intersects(r) {
            return false;
        }
        let Some(meta) = self.custom.descriptor(id, load) else {
            return false;
        };
        if let Some(n) = meta.sample {
            super::super::stickers::demo::paint(p, r, n);
            return true;
        }
        let tint = if meta.monochrome {
            color
        } else {
            Color32::WHITE
        };
        let playing = if meta.inline_animation {
            self.animations.emoji(p.ctx(), id, meta.monochrome)
        } else {
            None
        };
        let Some(tex) = playing.or_else(|| self.get(ImageKey::Sticker(id), load)) else {
            return false;
        };
        p.image(
            tex.id(),
            super::fit(r, &tex),
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            tint,
        );
        true
    }
}
impl Desk {
    pub(in crate::ui::home) fn request_emoji(&mut self, prefs: &Prefs) {
        let ids = std::mem::take(&mut self.images.custom.wanted);
        if self.obscured
            || prefs.streamer
            || (!prefs.auto_photos && !matches!(self.sheet, Sheet::EmojiStatus | Sheet::Accents(_)))
        {
            if let Some(t) = self.images.custom.request.take() {
                self.cancel_read(t);
            }
            return;
        }
        if !ids.is_empty() && self.images.custom.request.is_none() {
            self.images.custom.request = Some(self.request(Request::CustomEmoji(ids)));
        }
    }
    pub(in crate::ui::home) fn reset_emoji(&mut self) {
        if let Some(ticket) = self.images.custom.request.take() {
            self.cancel_read(ticket);
        }
        self.images.custom = Bank::default();
    }
}

impl Pictures {
    pub(in crate::ui::home) fn remember_icon(&mut self, doc: EmojiDoc) {
        self.custom.store(doc);
    }
    pub(in crate::ui::home) fn paint_inline(
        &mut self,
        p: &Painter,
        pos: Pos2,
        g: &Galley,
        items: &[super::super::rich::InlineEmoji],
        prefs: &Prefs,
        color: Color32,
    ) {
        if prefs.streamer {
            return;
        }
        for span in items {
            let mut a = egui::text::CCursor::new(span.range.start);
            a.prefer_next_row = true;
            let mut b = egui::text::CCursor::new(span.range.end);
            b.prefer_next_row = false;
            let start = g.pos_from_cursor(a);
            let end = g.pos_from_cursor(b);
            let size = prefs.font_size * 1.24;
            let right = if (end.center().y - start.center().y).abs() < 1. {
                end.center().x
            } else {
                start.center().x + size
            };
            let at = pos + vec2((start.center().x + right) * 0.5, start.center().y);
            let rect = centered(at, size, size);
            if p.clip_rect().intersects(rect) && !self.draw_emoji(p, rect, span.id, color, prefs) {
                text(
                    p,
                    at,
                    Align2::CENTER_CENTER,
                    &span.alt,
                    normal(prefs.font_size),
                    color,
                );
            }
        }
    }
}

impl Pictures {
    /// Use a static mask even if the source is animated. Every repeated
    /// stamp shares the same texture and won't wake up the render loop.
    pub(in crate::ui::home) fn stamp(
        &mut self,
        p: &Painter,
        r: Rect,
        id: i64,
        color: Color32,
        load: bool,
    ) -> bool {
        if !p.clip_rect().intersects(r) {
            return false;
        }
        let Some(meta) = self.custom.descriptor(id, load) else {
            return false;
        };
        if let Some(n) = meta.sample {
            super::super::studio::motif::sample(p, r, n.saturating_sub(1) as usize, color);
            return true;
        }
        if let Some(tex) = self.get(ImageKey::Sticker(id), load) {
            p.image(
                tex.id(),
                super::fit(r, &tex),
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                color,
            );
            return true;
        }
        false
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn doc(id: i64) -> EmojiDoc {
        EmojiDoc {
            sample: None,
            id,
            alt: "🪐".into(),
            inline_animation: true,
            free: true,
            monochrome: true,
        }
    }
    #[test]
    fn batch_dedup_and_suppression_after_a_failure() {
        let mut p = Pictures::default();
        for id in 1..=90 {
            p.custom.descriptor(id, true);
            p.custom.descriptor(id, true);
        }
        assert_eq!(p.custom.wanted.len(), BATCH);
        p.custom.request = Some(8);
        let ids = std::mem::take(&mut p.custom.wanted);
        p.emoji_ready(7, ids.clone(), Ok(Reply::CustomEmoji(vec![doc(1)])));
        assert_eq!(p.custom.request, Some(8));
        p.emoji_ready(8, ids, Ok(Reply::CustomEmoji(vec![doc(1), doc(200)])));
        assert!(p.custom.monochrome(1));
        assert!(!p.custom.monochrome(200));
        assert!(p.custom.descriptor(2, true).is_none());
        assert!(p.custom.descriptor(51, false).is_none());
        assert!(p.custom.wanted.is_empty());
        assert!(p.custom.descriptor(51, true).is_none());
        assert_eq!(p.custom.wanted, vec![51]);
        for id in 1..=620 {
            p.custom.store(doc(id));
        }
        assert_eq!(p.custom.known.len(), CACHE);
        assert!(!p.custom.monochrome(1));
    }
    #[test]
    fn color_mask_preserves_alpha_even_on_dark_pixels() {
        let mut image = ColorImage::new(
            [2, 1],
            vec![Color32::from_black_alpha(63), Color32::TRANSPARENT],
        );
        mask(&mut image);
        assert_eq!(
            image.pixels(),
            [Color32::from_white_alpha(63), Color32::TRANSPARENT]
        );
    }
}
