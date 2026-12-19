//! A bounded pool shared by identical stickers. Only visible documents own
//! players. Frames stay in CPU memory for looping, with one GPU texture each.
use super::*;
use crate::ui::launch::request_after;
use crate::{
    telegram::StickerSource,
    video::{Decoder, Packet},
};
use std::sync::Arc;

const ACTIVE: usize = 3;
const EDGE: u32 = 192;
const WARM_UP: Duration = Duration::from_millis(105);
const MAX_FRAMES: usize = 181;

#[derive(Default)]
struct Loop {
    monochrome: bool,
    decoder: Option<Decoder>,
    frames: Vec<(u32, Arc<ColorImage>)>,
    duration: u32,
    start: Option<Instant>,
    texture: Option<TextureHandle>,
    frame: Option<usize>,
}
impl Loop {
    fn advance(&mut self, ctx: &Context, now: Instant) -> bool {
        // A sticker passing through a scrolling viewport often stays for only
        // a fraction of its loop. Apply backpressure beyond a few frames.
        let horizon = self
            .start
            .map(|at| now.saturating_duration_since(at).as_millis() + 66);
        for _ in 0..4 {
            if let Some(deadline) = horizon
                && self
                    .frames
                    .last()
                    .is_some_and(|(ms, _)| u128::from(*ms) > deadline)
            {
                break;
            }
            let Some(packet) = self.decoder.as_ref().and_then(Decoder::poll) else {
                break;
            };
            match packet {
                Packet::Error(_) => return false,
                Packet::Info { duration, .. } => self.duration = duration,
                Packet::Frame {
                    timestamp,
                    mut image,
                } => {
                    if self.frames.len() >= MAX_FRAMES
                        || image.width() > EDGE as usize
                        || image.height() > EDGE as usize
                    {
                        return false;
                    }
                    if self.monochrome {
                        super::emoji::mask(&mut image);
                    }
                    self.frames.push((timestamp, Arc::new(image)));
                }
                Packet::End { duration } => {
                    self.duration = duration;
                    self.decoder = None;
                    if self.frames.is_empty() {
                        return false;
                    }
                    break;
                }
            }
        }
        if self.frames.is_empty() {
            if self.decoder.is_some() {
                request_after(ctx, Duration::from_millis(8));
            }
            return true;
        }
        let start = *self.start.get_or_insert(now);
        let ms = now.saturating_duration_since(start).as_millis() as u64;
        let duration = u64::from(self.duration.max(1));
        let cursor = if self.decoder.is_some() {
            ms.min(duration - 1)
        } else {
            ms % duration
        } as u32;
        let i = self
            .frames
            .partition_point(|(t, _)| *t <= cursor)
            .saturating_sub(1);
        if self.frame != Some(i) {
            let image = Arc::clone(&self.frames[i].1);
            if let Some(handle) = self.texture.as_mut() {
                handle.set(image, TextureOptions::LINEAR);
            } else {
                self.texture = Some(ctx.load_texture("sticker", image, TextureOptions::LINEAR));
            }
            self.frame = Some(i);
        }
        if let Some(&(at, _)) = self.frames.get(i + 1) {
            request_after(
                ctx,
                Duration::from_millis(u64::from(at.saturating_sub(cursor).max(1))),
            );
        } else if self.decoder.is_none() && self.frames.len() > 1 {
            request_after(ctx, Duration::from_millis(duration - u64::from(cursor)));
        } else if self.decoder.is_some() {
            request_after(ctx, Duration::from_millis(8));
        }
        true
    }
}
struct Entry {
    edge: u32,
    source: StickerSource,
    since: Instant,
    request: Option<Ticket>,
    film: Loop,
    failed: bool,
    visible: bool,
}

#[derive(Default)]
pub(in crate::ui::home) struct Animations {
    playing: HashMap<i64, Entry>,
    // At most 2 MiB of compressed documents, kept only in this window.
    encoded: VecDeque<(i64, StickerSource, crate::sound::AudioData)>,
    start: Option<Instant>,
    allow_chat: bool,
    allow_shelf: bool,
    allow_emoji: bool,
    force: bool,
    metrics: [u64; 4],
    used: usize,
    waiting: bool,
}
impl Animations {
    pub(in crate::ui::home) fn stats(&self) -> [u64; 4] {
        self.metrics
    }
    pub(super) fn forget(&mut self, chat: ChatId, id: MsgId) {
        self.encoded
            .retain(|(_, source, _)| *source != StickerSource::Message(chat, id));
        self.playing
            .retain(|_, v| v.source != StickerSource::Message(chat, id));
    }
    pub(in crate::ui::home) fn begin(
        &mut self,
        ctx: &Context,
        sheet: &Sheet,
        prefs: &Prefs,
        capture: bool,
    ) {
        self.start = Some(Instant::now());
        // Reserve the existing players until all visible rows were visited.
        // Otherwise an item entering at the top displaces one still in view
        // just because it was painted earlier.
        self.used = self.playing.values().filter(|v| !v.failed).count();
        self.waiting = false;
        self.force = capture;
        let active =
            prefs.animate_stickers && !prefs.streamer && (capture || ctx.input(|i| i.focused));
        self.allow_chat = active && prefs.auto_photos && !sheet.open();
        self.allow_emoji = active
            && prefs.auto_photos
            && matches!(
                sheet,
                Sheet::None
                    | Sheet::Reactions
                    | Sheet::Activity
                    | Sheet::Stickers
                    | Sheet::ManagePacks
                    | Sheet::EmojiStatus
            );
        self.allow_shelf = active
            && matches!(
                sheet,
                Sheet::Stickers | Sheet::StickerReview | Sheet::Effects(_) | Sheet::ManagePacks
            );
        for v in self.playing.values_mut() {
            v.visible = false;
        }
    }
    pub(in crate::ui::home) fn get(
        &mut self,
        ctx: &Context,
        doc: i64,
        source: StickerSource,
    ) -> Option<TextureHandle> {
        self.load(ctx, doc, source, None)
    }
    pub(super) fn emoji(&mut self, ctx: &Context, doc: i64, mono: bool) -> Option<TextureHandle> {
        self.load(ctx, doc, StickerSource::Document(doc), Some(mono))
    }
    fn load(
        &mut self,
        ctx: &Context,
        doc: i64,
        source: StickerSource,
        emoji: Option<bool>,
    ) -> Option<TextureHandle> {
        let now = self.start?;
        let permitted = match source {
            _ if emoji.is_some() => self.allow_emoji,
            StickerSource::Message(..) => self.allow_chat,
            StickerSource::Document(..) => self.allow_shelf,
        };
        if !permitted {
            return None;
        }
        if let Some(v) = self.playing.get(&doc) {
            if v.visible {
                return v.film.texture.clone();
            }
        } else if self.used >= ACTIVE {
            self.waiting = true;
            return None;
        } else {
            self.used += 1;
        }
        let v = self.playing.entry(doc).or_insert_with(|| Entry {
            source,
            edge: if emoji.is_some() { 64 } else { EDGE },
            since: now,
            request: None,
            film: Loop {
                monochrome: emoji.unwrap_or(false),
                ..Default::default()
            },
            failed: false,
            visible: true,
        });
        v.visible = true;
        if v.failed {
            return None;
        }
        let previous = v.film.frame;
        if !v.film.advance(ctx, now) {
            v.failed = true;
            v.film = Loop::default();
            return None;
        }
        self.metrics[1] += u64::from(previous != v.film.frame);
        v.film.texture.clone()
    }
    pub(in crate::ui::home) fn receive(
        &mut self,
        ticket: Ticket,
        doc: i64,
        r: Result<Reply, String>,
        ctx: &Context,
    ) {
        let Some(v) = self
            .playing
            .get_mut(&doc)
            .filter(|v| v.request == Some(ticket))
        else {
            return;
        };
        v.request = None;
        if let Ok(Reply::Movie(data)) = r
            && crate::video::valid_sticker(data.as_ref())
            && let Ok(decoder) = Decoder::sticker(ctx, data.clone(), v.edge)
        {
            self.metrics[0] += 1;
            self.encoded.retain(|(key, _, _)| *key != doc);
            let mut bytes = data.as_ref().len()
                + self
                    .encoded
                    .iter()
                    .map(|(_, _, data)| data.as_ref().len())
                    .sum::<usize>();
            while self.encoded.len() >= 32 || bytes > 2 * 1024 * 1024 {
                if let Some((_, _, old)) = self.encoded.pop_front() {
                    bytes -= old.as_ref().len();
                } else {
                    break;
                }
            }
            self.encoded.push_back((doc, v.source, data));
            v.film.decoder = Some(decoder);
        } else {
            v.failed = true;
        }
        request_after(ctx, Duration::from_millis(4));
    }
}
impl Desk {
    pub(in crate::ui::home) fn stop_animations(&mut self) {
        self.stop_clips();
        let old = std::mem::take(&mut self.images.animations);
        for (_, v) in old.playing {
            if let Some(ticket) = v.request {
                self.cancel_read(ticket);
            }
        }
    }
    pub(in crate::ui::home) fn animate_stickers(&mut self, ctx: &Context) {
        let state = &mut self.images.animations;
        if state.playing.is_empty() {
            return;
        }
        let mut cancelled = Vec::new();
        let mut downloads = Vec::new();
        state.playing.retain(|&doc, v| {
            if !v.visible {
                if let Some(t) = v.request {
                    cancelled.push(t);
                }
                return false;
            }
            if v.request.is_none()
                && !v.failed
                && v.film.decoder.is_none()
                && v.film.frames.is_empty()
            {
                let wait = WARM_UP.saturating_sub(v.since.elapsed());
                if wait.is_zero() || state.force {
                    if let Some(index) = state.encoded.iter().position(|(id, _, _)| *id == doc) {
                        state.metrics[2] += 1;
                        let entry = state.encoded.remove(index).unwrap();
                        v.film.decoder = Decoder::sticker(ctx, entry.2.clone(), v.edge).ok();
                        v.failed = v.film.decoder.is_none();
                        request_after(ctx, Duration::from_millis(4));
                        state.encoded.push_back(entry);
                    } else {
                        downloads.push((v.source, doc));
                    }
                } else {
                    request_after(ctx, wait);
                }
            }
            true
        });
        if state.waiting && state.playing.values().filter(|v| !v.failed).count() < ACTIVE {
            request_after(ctx, Duration::from_millis(4));
        }
        let allocated = state
            .playing
            .values()
            .map(|v| v.film.frames.len() as u64 * 4 * (v.edge as u64).pow(2))
            .sum::<u64>();
        state.metrics[3] = state.metrics[3].max(allocated);
        for ticket in cancelled {
            self.cancel_read(ticket);
        }
        for (source, doc) in downloads {
            let ticket = self.request(Request::AnimatedSticker { source, doc });
            if let Some(v) = self.images.animations.playing.get_mut(&doc) {
                v.request = Some(ticket);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(d: &mut Desk, ctx: &Context, prefs: &Prefs, docs: &[i64]) {
        d.images.animations.begin(ctx, &Sheet::None, prefs, true);
        for &doc in docs {
            let _ = d
                .images
                .animations
                .get(ctx, doc, StickerSource::Message(101, doc as i32));
        }
        d.animate_stickers(ctx);
    }
    #[test]
    fn tgs_limits_visible_documents_deduplicates_and_cancels_stale_downloads() {
        let ctx = Context::default();
        let prefs = Prefs::default();
        let mut d = Desk::demo(&Options::parse(["--demo".to_owned()].into_iter()));
        frame(&mut d, &ctx, &prefs, &[8, 8, 10, 10, 11, 12, 14]);
        let queued = d
            .queue
            .iter()
            .filter(|(_, r)| matches!(r, Request::AnimatedSticker { .. }))
            .count();
        assert_eq!(queued, 3);
        let (ticket, r) = d.queue.pop_front().unwrap();
        let Request::AnimatedSticker { doc, .. } = r else {
            panic!()
        };
        let result = d.simulate(&r);
        d.pending.insert(ticket, r);
        frame(&mut d, &ctx, &prefs, &[]);
        assert!(d.images.animations.playing.is_empty());
        assert!(!d.pending.contains_key(&ticket));
        assert!(d.queue.is_empty());
        d.images.animations.receive(ticket, doc, result, &ctx);
        assert!(d.images.animations.encoded.is_empty());
    }
    #[test]
    fn existing_visible_players_are_not_displaced_by_paint_order() {
        let ctx = Context::default();
        let prefs = Prefs::default();
        let mut d = Desk::demo(&Options::parse(["--demo".to_owned()].into_iter()));
        frame(&mut d, &ctx, &prefs, &[1, 2, 3, 4]);
        let first = d.images.animations.playing[&3].request;
        frame(&mut d, &ctx, &prefs, &[4, 1, 2, 3]);
        assert_eq!(d.images.animations.playing[&3].request, first);
        assert!(!d.images.animations.playing.contains_key(&4));
        frame(&mut d, &ctx, &prefs, &[4, 2, 3]);
        assert!(d.images.animations.waiting);
        frame(&mut d, &ctx, &prefs, &[4, 2, 3]);
        assert_eq!(d.images.animations.playing.len(), 3);
        assert!(d.images.animations.playing.contains_key(&4));
        assert!(!d.images.animations.playing.contains_key(&1));
    }
    #[test]
    fn tgs_reuses_encoded_data_then_releases_on_lock_or_delete() {
        let ctx = Context::default();
        let mut prefs = Prefs::default();
        let mut d = Desk::demo(&Options::parse(["--demo".to_owned()].into_iter()));
        frame(&mut d, &ctx, &prefs, &[24]);
        d.dispatch(&ctx, &prefs, None);
        assert_eq!(d.images.animations.encoded.len(), 1);
        assert!(d.images.animations.playing[&24].film.decoder.is_some());
        frame(&mut d, &ctx, &prefs, &[]);
        assert!(d.images.animations.playing.is_empty());
        frame(&mut d, &ctx, &prefs, &[24]);
        assert_eq!(d.images.animations.stats()[2], 1);
        assert!(d.queue.is_empty());
        d.images.remove(101, 24);
        assert!(d.images.animations.encoded.is_empty());
        prefs.streamer = true;
        frame(&mut d, &ctx, &prefs, &[24]);
        assert!(d.queue.is_empty());
        prefs.streamer = false;
        prefs.animate_stickers = false;
        frame(&mut d, &ctx, &prefs, &[24]);
        assert!(d.queue.is_empty());
        prefs.animate_stickers = true;
        frame(&mut d, &ctx, &prefs, &[24]);
        d.dispatch(&ctx, &prefs, None);
        assert_eq!(d.images.animations.encoded.len(), 1);
        d.stop_animations();
        assert!(d.images.animations.encoded.is_empty());
    }
    #[test]
    fn webm_cache_is_evicted_by_bytes_and_animation_respects_privacy() {
        let ctx = Context::default();
        let prefs = Prefs::default();
        let mut d = Desk::demo(&Options::parse(["--demo".to_owned()].into_iter()));
        let data = crate::sound::AudioData::new(vec![0; crate::video::MAX_WEBM]);
        for id in 100..108 {
            d.images
                .animations
                .encoded
                .push_back((id, StickerSource::Document(id), data.clone()));
        }
        frame(&mut d, &ctx, &prefs, &[23, 23]);
        d.dispatch(&ctx, &prefs, None);
        let state = &d.images.animations;
        assert_eq!(state.playing.len(), 1);
        assert!(state.playing[&23].film.decoder.is_some());
        assert_eq!(state.encoded.len(), 8);
        assert_eq!(state.encoded.front().unwrap().0, 101);
        let total: usize = state
            .encoded
            .iter()
            .map(|(_, _, data)| data.as_ref().len())
            .sum();
        assert!(total <= 2 * 1024 * 1024);
        let mut media = Media {
            kind: MediaKind::Sticker,
            object_id: 23,
            animated_sticker: true,
            ..Default::default()
        };
        assert_eq!(media.animation_id(), Some(23));
        media.spoiler = true;
        assert_eq!(media.animation_id(), None);
        media.spoiler = false;
        media.expiring = true;
        assert_eq!(media.animation_id(), None);
        d.stop_animations();
    }
    #[test]
    fn tgs_reuses_texture_and_wraps_time_without_a_new_decoder() {
        let ctx = Context::default();
        let pixel = Arc::new(ColorImage::new([1, 1], vec![Color32::WHITE]));
        let mut clip = Loop {
            duration: 100,
            frames: vec![(0, pixel.clone()), (50, pixel)],
            ..Default::default()
        };
        let now = Instant::now();
        assert!(clip.advance(&ctx, now));
        let texture = clip.texture.as_ref().unwrap().id();
        assert_eq!(clip.frame, Some(0));
        assert!(clip.advance(&ctx, now + Duration::from_millis(51)));
        assert_eq!(clip.frame, Some(1));
        assert!(clip.advance(&ctx, now + Duration::from_millis(113)));
        assert_eq!(clip.frame, Some(0));
        assert_eq!(clip.texture.as_ref().unwrap().id(), texture);
    }
}
