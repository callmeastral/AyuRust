//! Keep a few already decoded previews alive only in an unlocked profile.
//! No document ids, file paths, texture bytes or thumbnails enter storage.
use super::*;
use std::sync::{Arc, Weak};

const COUNT: usize = 48;
const BUDGET: usize = 12 * 1024 * 1024;

#[derive(Default)]
pub(in crate::ui::home) struct Thumbnails {
    items: VecDeque<(Weak<CopyText>, TextureHandle)>,
    generation: u64,
    bytes: usize,
}
impl Thumbnails {
    pub(in crate::ui::home) fn clear(&mut self) -> bool {
        let changed = !self.items.is_empty();
        self.items.clear();
        self.bytes = 0;
        changed
    }
    pub(in crate::ui::home) fn sync(&mut self, copies: &Copies) -> bool {
        if !copies.enabled || !copies.media {
            return self.clear();
        }
        if self.generation == copies.generation || self.items.is_empty() {
            return false;
        }
        self.generation = copies.generation;
        let before = self.items.len();
        self.items.retain(|(owner, image)| {
            let present = copies
                .iter()
                .rev()
                .any(|item| std::ptr::eq(Arc::as_ptr(item), owner.as_ptr()));
            if !present {
                self.bytes -= image.byte_size();
            }
            present
        });
        self.items.len() != before
    }
    // Only the preview already associated with the loaded row is eligible.
    // The owner is the exact retained object. A later reuse of that message id
    // can never select an old texture.
    pub(super) fn insert(&mut self, entry: &Arc<CopyText>, image: TextureHandle) -> bool {
        let size = image.byte_size();
        if size == 0 || size > BUDGET || entry.attachment.is_none() {
            return false;
        }
        let mut evicted = false;
        while self.bytes + size > BUDGET || self.items.len() >= COUNT {
            let Some((_, old)) = self.items.pop_front() else {
                break;
            };
            self.bytes -= old.byte_size();
            evicted = true;
        }
        self.items.push_back((Arc::downgrade(entry), image));
        self.bytes += size;
        evicted
    }
    pub(in crate::ui::home) fn get(&self, entry: &CopyText) -> Option<&TextureHandle> {
        entry.attachment?;
        self.items
            .iter()
            .rev()
            .find_map(|(owner, texture)| std::ptr::eq(owner.as_ptr(), entry).then_some(texture))
    }
}

fn glyph(kind: CopyKind) -> Icon {
    match kind {
        CopyKind::Photo => Icon::Image,
        CopyKind::Video | CopyKind::Animation => Icon::Play,
        CopyKind::Sticker => Icon::Emoji,
        CopyKind::Round => Icon::VideoNote,
        CopyKind::Voice => Icon::Mic,
        CopyKind::Music => Icon::Music,
        CopyKind::File => Icon::File,
    }
}
fn detail_size(image: Option<&TextureHandle>, width: f32) -> Vec2 {
    if let Some(texture) = image {
        let fit = pictures::fit(Rect::from_min_size(Pos2::ZERO, vec2(width, 290.)), texture);
        return vec2(fit.width().max(100.).min(width), fit.height().max(54.));
    }
    vec2(width.min(212.), 43.)
}
/// Smaller album cells don't have room for the two-line attachment label.
pub(in crate::ui::home) fn album_tile(
    p: &Painter,
    area: Rect,
    kind: CopyKind,
    image: Option<&TextureHandle>,
    t: Theme,
) {
    if let Some(tex) = image {
        pictures::picture(p, area, tex, 6, true);
        if kind == CopyKind::Video && area.width().min(area.height()) >= 40. {
            let pos = area.left_top() + vec2(15., 15.);
            p.circle_filled(pos, 11., alpha(Color32::BLACK, 120));
            icon(p, Icon::VideoNote, pos, 14., Color32::WHITE);
        }
    } else {
        p.rect_filled(area, 6, alpha(t.accent, 25));
        let space = area.width().min(area.height());
        let label = space >= 78.;
        icon(
            p,
            glyph(kind),
            area.center() - vec2(0., if label { 9. } else { 0. }),
            space.min(24.),
            t.soft,
        );
        if label {
            text(
                p,
                area.center() + vec2(0., 15.),
                Align2::CENTER_CENTER,
                kind.label(),
                normal(12.),
                t.soft,
            );
        }
    }
}

pub(in crate::ui::home) fn paint(
    p: &Painter,
    rect: Rect,
    kind: CopyKind,
    image: Option<&TextureHandle>,
    t: Theme,
) {
    if let Some(image) = image {
        let sticker = kind == CopyKind::Sticker;
        let target = if sticker {
            pictures::fit(rect, image)
        } else {
            rect
        };
        let radius = match kind {
            CopyKind::Sticker => 0,
            CopyKind::Round => (target.width().min(target.height()) * 0.5).min(255.) as u8,
            _ => 10,
        };
        pictures::picture(p, target, image, radius, !sticker);
        return;
    }
    let hint = rect.height() >= 54. && rect.width() > 175.;
    let at = rect.left_center() + vec2(18., 0.);
    p.circle_filled(at, 17., alpha(t.accent, 30));
    icon(p, glyph(kind), at, 18., t.accent);
    line(
        p,
        rect.left_center() + vec2(44., if hint { -9. } else { 0. }),
        (rect.width() - 44.).max(1.),
        kind.label(),
        bold(13.5),
        t.accent,
    );
    if hint {
        line(
            p,
            rect.left_center() + vec2(44., 11.),
            rect.width() - 44.,
            "Файл не сохранён",
            normal(12.),
            t.soft,
        );
    }
}

pub(super) fn detail(ui: &mut Ui, entry: &CopyText, images: &Thumbnails, t: Theme) {
    let Some(kind) = entry.attachment else { return };
    let image = images.get(entry);
    let bounds = detail_size(image, ui.available_width().max(1.));
    let (area, _) = ui.allocate_exact_size(bounds, Sense::hover());
    paint(ui.painter(), area, kind, image, t);
    let note = if image.is_some() {
        format!(
            "{} · Миниатюра из памяти. Оригинал не сохранён.",
            kind.label()
        )
    } else {
        "Сохранён только тип вложения. Оригинала в копии нет.".to_owned()
    };
    ui.add_space(4.);
    ui.label(RichText::new(note).size(12.5).color(t.soft));
    ui.add_space(6.);
}

#[cfg(test)]
mod tests {
    use super::*;
    fn entry(id: i32) -> CopyText {
        let chat = Chat {
            id: 55,
            ..Default::default()
        };
        let m = Message {
            id,
            chat: 55,
            sender: 55,
            time: 1234,
            media: Media {
                kind: MediaKind::Sticker,
                ..Default::default()
            }
            .into(),
            ..Default::default()
        };
        CopyText::capture(&m, &chat, 1235, true).unwrap()
    }
    #[test]
    fn oldest_texture_is_evicted_by_count_or_bytes_and_detached_owners_are_pruned() {
        let ctx = Context::default();
        for (edge, capacity) in [(4, COUNT), (512, 12)] {
            let texture = ctx.load_texture(
                "test",
                ColorImage::filled([edge, edge], Color32::BLUE),
                TextureOptions::LINEAR,
            );
            let mut previews = Thumbnails::default();
            let mut copies = Copies::default();
            copies.enabled = true;
            copies.media = true;
            for n in 1..=capacity + 2 {
                assert!(copies.record(entry(n as i32)));
                let added = copies.iter().next_back().unwrap();
                assert_eq!(previews.insert(added, texture.clone()), n > capacity);
                assert!(previews.bytes <= BUDGET && previews.items.len() <= COUNT);
            }
            let old = copies.iter().nth(2).unwrap().clone();
            assert!(previews.get(&old).is_some());
            assert!(previews.get(copies.iter().nth(1).unwrap()).is_none());
            assert!(previews.get(&entry(old.id)).is_none());
            assert!(copies.erase(Some(55), Some(old.id)));
            assert!(copies.record(entry(old.id)));
            assert!(previews.sync(&copies));
            assert!(previews.get(&old).is_none());
            assert!(previews.get(copies.iter().next_back().unwrap()).is_none());
            assert_eq!(previews.bytes, texture.byte_size() * (capacity - 1));
            assert!(!previews.sync(&copies));
            assert!(previews.clear());
            assert_eq!(previews.bytes, 0);
        }
    }
}
