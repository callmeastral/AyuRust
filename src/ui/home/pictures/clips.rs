//! Silent playback for the visible portion of the conversation. Never
//! acknowledges video messages. Full viewing has a separate, explicit path.
use super::*;
use crate::telegram::GifKey;
use crate::{sound::AudioData, ui::launch::request_after, video::AUTO_BYTES};
use movies::Movie;

const DELAY: Duration = Duration::from_millis(220);
const LIMIT: usize = 2;
const BUDGET: usize = 12 * 1024 * 1024;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Key {
    History(ChatId, MsgId, i64),
    Gif(GifKey),
}
impl Key {
    fn of(m: &Message) -> Option<Self> {
        Some(Self::History(m.chat, m.id, m.clip_document()?))
    }
    fn is(self, chat: ChatId, id: MsgId) -> bool {
        matches!(self,Self::History(c,i,_) if c==chat && i==id)
    }
    fn source(self) -> (ChatId, MsgId) {
        match self {
            Self::History(c, i, _) => (c, i),
            Self::Gif(_) => (0, 0),
        }
    }
    fn request(self) -> Request {
        match self {
            Self::History(chat, id, doc) => Request::PreviewClip { chat, id, doc },
            Self::Gif(key) => Request::PreviewGif(key),
        }
    }
}
struct Item {
    key: Key,
    visible: bool,
    since: Instant,
    ticket: Option<Ticket>,
    data: Option<AudioData>,
    film: Option<Movie>,
    reusable: bool,
}

#[derive(Default)]
pub(in crate::ui::home) struct Clips {
    can_play: [bool; 3],
    gallery: bool,
    play_gifs: bool,
    hover: bool,
    now: Option<Instant>,
    force: bool,
    playing: Vec<Item>,
    cached: VecDeque<(Key, AudioData)>,
    broken: VecDeque<(Key, Instant)>,
    cancel: Vec<Ticket>,
    waiting: bool,
    pub(in crate::ui::home) metrics: [u64; 5],
}
impl Clips {
    pub(in crate::ui::home) fn begin(
        &mut self,
        ctx: &Context,
        sheet: &Sheet,
        prefs: &Prefs,
        force: bool,
    ) {
        self.force = force;
        self.now = Some(Instant::now());
        self.hover = prefs.hover_clips;
        self.gallery = matches!(sheet, Sheet::Stickers | Sheet::StickerReview)
            && !prefs.streamer
            && (force || ctx.input(|i| i.focused));
        self.play_gifs = prefs.play_gifs && prefs.auto_photos;
        self.can_play = if !sheet.open()
            && !prefs.streamer
            && prefs.auto_photos
            && (force || ctx.input(|i| i.focused))
        {
            [prefs.play_gifs, prefs.play_videos, prefs.play_rounds]
        } else {
            [false; 3]
        };
        self.waiting = false;
        for item in &mut self.playing {
            item.visible = false;
        }
        while self
            .broken
            .front()
            .is_some_and(|(_, t)| t.elapsed() > Duration::from_secs(45))
        {
            self.broken.pop_front();
        }
    }
    fn failed(&mut self, key: Key) {
        self.broken.retain(|(k, _)| *k != key);
        self.broken.push_back((key, Instant::now()));
        if self.broken.len() > 48 {
            self.broken.pop_front();
        }
        self.cached.retain(|(k, _)| *k != key);
        self.playing.retain(|item| item.key != key);
    }
    pub(super) fn remove(&mut self, chat: ChatId, id: MsgId) {
        self.cached.retain(|(k, _)| !k.is(chat, id));
        self.playing.retain(|item| {
            if !item.key.is(chat, id) {
                return true;
            }
            if let Some(t) = item.ticket {
                self.cancel.push(t);
            }
            false
        });
    }
    pub(in crate::ui::home) fn get(
        &mut self,
        p: &Painter,
        rect: Rect,
        m: &Message,
    ) -> Option<TextureHandle> {
        let active = match m.media.kind {
            MediaKind::Animation => self.can_play[0],
            MediaKind::Video => self.can_play[1],
            MediaKind::Round => self.can_play[2],
            _ => false,
        };
        if !active
            || !p.is_visible()
            || rect.area() < 1400.
            || rect.intersect(p.clip_rect()).area() < rect.area() * 0.45
        {
            return None;
        }
        let key = Key::of(m)?;
        let ctx = p.ctx();
        if self.hover
            && !ctx.input(|i| {
                i.pointer.hover_pos().is_some_and(|pos| {
                    p.clip_rect().contains(pos)
                        && rect.contains(pos)
                        && (m.media.kind != MediaKind::Round
                            || pos.distance(rect.center()) <= rect.width() * 0.5)
                })
            })
        {
            return None;
        }
        self.track(ctx, key, !m.protected)
    }
    pub(in crate::ui::home) fn gif(
        &mut self,
        p: &Painter,
        rect: Rect,
        key: GifKey,
        playback: Option<bool>,
    ) -> Option<TextureHandle> {
        if !self.gallery
            || !playback.unwrap_or(self.play_gifs)
            || !p.is_visible()
            || rect.intersect(p.clip_rect()).area() < rect.area() * 0.45
        {
            return None;
        }
        self.track(p.ctx(), Key::Gif(key), true)
    }
    pub(in crate::ui::home) fn gif_failed(&self, item: GifKey) -> bool {
        self.broken.iter().any(|(k, _)| *k == Key::Gif(item))
    }
    fn track(&mut self, ctx: &Context, key: Key, reusable: bool) -> Option<TextureHandle> {
        let now = self.now?;
        if let Some(item) = self.playing.iter_mut().find(|v| v.key == key) {
            item.visible = true;
            let player = item.film.as_mut()?;
            return match player.inline_frame(ctx) {
                Ok((frame, updated)) => {
                    self.metrics[1] += u64::from(updated);
                    frame
                }
                Err(()) => {
                    self.failed(key);
                    None
                }
            };
        }
        if self.broken.iter().any(|(k, _)| *k == key) {
            return None;
        }
        if self.playing.len() >= LIMIT {
            self.waiting = true;
            return None;
        }
        self.playing.push(Item {
            key,
            since: now,
            ticket: None,
            data: None,
            film: None,
            visible: true,
            reusable,
        });
        None
    }
    // Reuse the active silent decoder. A hold must never start a second
    // download or promote a voice/video message to played.
    pub(in crate::ui::home) fn enlarged(
        &mut self,
        ctx: &Context,
        m: &Message,
    ) -> Option<TextureHandle> {
        let key = Key::of(m)?;
        if !self
            .playing
            .iter()
            .any(|v| v.key == key && v.film.is_some())
        {
            return None;
        }
        self.track(ctx, key, !m.protected)
    }
    pub(in crate::ui::home) fn cached(&self, m: &Message) -> Option<AudioData> {
        let key = Key::of(m)?;
        self.playing
            .iter()
            .find(|v| v.key == key)
            .and_then(|v| v.data.clone())
            .or_else(|| {
                self.cached
                    .iter()
                    .find(|(k, _)| *k == key)
                    .map(|(_, data)| data.clone())
            })
    }
    fn keep(&mut self, key: Key, data: AudioData) {
        self.cached.retain(|(k, _)| *k != key);
        let mut bytes = data.as_ref().len()
            + self
                .cached
                .iter()
                .map(|(_, data)| data.as_ref().len())
                .sum::<usize>();
        while bytes > BUDGET || self.cached.len() >= 16 {
            let Some((_, old)) = self.cached.pop_front() else {
                return;
            };
            bytes -= old.as_ref().len();
        }
        self.cached.push_back((key, data));
        self.metrics[3] = self.metrics[3].max(bytes as u64);
    }
    pub(in crate::ui::home) fn receive(
        &mut self,
        ctx: &Context,
        ticket: Ticket,
        result: Result<Reply, String>,
    ) {
        let Some(item) = self.playing.iter_mut().find(|v| v.ticket == Some(ticket)) else {
            return;
        };
        let key = item.key;
        item.ticket = None;
        if let Ok(Reply::Movie(data)) = result
            && (1..=AUTO_BYTES).contains(&data.as_ref().len())
        {
            item.film = Some(Movie::inline(ctx, key.source(), data.clone()));
            item.data = Some(data.clone());
            if item.reusable {
                self.keep(key, data);
            }
        } else {
            self.failed(key);
        }
        request_after(ctx, Duration::from_millis(5));
    }
}
impl Desk {
    pub(in crate::ui::home) fn stop_clips(&mut self) {
        let clips = std::mem::take(&mut self.images.clips);
        for id in clips
            .cancel
            .into_iter()
            .chain(clips.playing.into_iter().filter_map(|v| v.ticket))
        {
            self.cancel_read(id);
        }
    }
    pub(in crate::ui::home) fn update_clips(&mut self, ctx: &Context, prefs: &Prefs) {
        if self.obscured
            || prefs.streamer
            || (!self.images.clips.gallery
                && (!prefs.auto_photos
                    || !(prefs.play_gifs || prefs.play_videos || prefs.play_rounds)))
        {
            if !self.images.clips.playing.is_empty()
                || !self.images.clips.cached.is_empty()
                || !self.images.clips.cancel.is_empty()
            {
                self.stop_clips();
            }
            return;
        }
        let clips = &mut self.images.clips;
        let mut requests = Vec::new();
        clips.playing.retain_mut(|item| {
            let key = item.key;
            let inactive = match key {
                Key::History(chat, _, _) => self.sheet.open() || self.active != Some(chat),
                Key::Gif(_) => {
                    !(matches!(self.sheet, Sheet::Stickers | Sheet::StickerReview)
                        || self.emoji_open && self.picker.shows_gallery())
                }
            };
            if !item.visible || inactive {
                if let Some(id) = item.ticket {
                    clips.cancel.push(id);
                }
                return false;
            }
            if item.ticket.is_none() && item.film.is_none() {
                let wait = DELAY.saturating_sub(item.since.elapsed());
                if !wait.is_zero() && !clips.force {
                    request_after(ctx, wait);
                } else if let Some(i) = clips.cached.iter().position(|(k, _)| *k == key) {
                    let (_, data) = clips.cached.remove(i).unwrap();
                    clips.metrics[2] += 1;
                    item.film = Some(Movie::inline(ctx, key.source(), data.clone()));
                    item.data = Some(data.clone());
                    clips.cached.push_back((key, data));
                    request_after(ctx, Duration::from_millis(5));
                } else {
                    requests.push(key);
                }
            }
            true
        });
        clips.metrics[0] += requests.len() as u64;
        clips.metrics[4] = clips.metrics[4].max(clips.playing.len() as u64);
        if clips.waiting && clips.playing.len() < LIMIT {
            request_after(ctx, Duration::from_millis(5));
        }
        for id in std::mem::take(&mut clips.cancel) {
            self.cancel_read(id);
        }
        for key in requests {
            let ticket = self.request(key.request());
            if let Some(item) = self.images.clips.playing.iter_mut().find(|v| v.key == key) {
                item.ticket = Some(ticket);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (Desk, Context, Prefs) {
        let desk = Desk::demo(&Options::parse(["--demo".into()].into_iter()));
        let prefs = Prefs {
            play_gifs: true,
            play_rounds: true,
            play_videos: true,
            ..Default::default()
        };
        (desk, Context::default(), prefs)
    }
    fn message(id: i32) -> Message {
        Message {
            chat: 101,
            id,
            media: Media {
                kind: MediaKind::Animation,
                object_id: 900 + i64::from(id),
                size: 12000,
                seconds: Some(3),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        }
    }
    fn frame(d: &mut Desk, ctx: &Context, prefs: &Prefs, messages: &[Message]) {
        d.images.clips.begin(ctx, &d.sheet, prefs, true);
        let area = xy(0., 0., 200., 170.);
        let painter = ctx
            .layer_painter(LayerId::background())
            .with_clip_rect(area);
        for msg in messages {
            d.images.clips.get(&painter, area, msg);
        }
        d.update_clips(ctx, prefs);
    }
    #[test]
    fn gif_motion_requires_opt_in_or_explicit_play_and_cancels_after_close() {
        let (mut d, ctx, mut prefs) = fixture();
        d.sheet = Sheet::Stickers;
        let area = xy(0., 0., 190., 160.);
        let p = ctx
            .layer_painter(LayerId::background())
            .with_clip_rect(area);
        let key = GifKey { id: 32, web: true };
        prefs.play_gifs = false;
        d.images.clips.begin(&ctx, &d.sheet, &prefs, true);
        d.images.clips.gif(&p, area, key, None);
        d.update_clips(&ctx, &prefs);
        assert!(d.queue.is_empty());
        d.sheet = Sheet::StickerReview;
        d.images.clips.begin(&ctx, &d.sheet, &prefs, true);
        d.images.clips.gif(&p, area, key, Some(true));
        d.update_clips(&ctx, &prefs);
        assert!(matches!(d.queue.front(),Some((_,Request::PreviewGif(k))) if *k==key));
        d.sheet = Sheet::None;
        frame(&mut d, &ctx, &prefs, &[]);
        assert!(d.queue.is_empty());
        prefs.streamer = true;
        d.sheet = Sheet::StickerReview;
        d.images.clips.begin(&ctx, &d.sheet, &prefs, true);
        d.images.clips.gif(&p, area, key, Some(true));
        d.update_clips(&ctx, &prefs);
        assert!(d.queue.is_empty());
    }
    #[test]
    fn opt_in_visibility_and_hover_precede_any_automatic_media_request() {
        let (mut d, ctx, mut prefs) = fixture();
        let messages = [message(30)];
        frame(&mut d, &ctx, &Prefs::default(), &messages);
        assert!(d.queue.is_empty());
        prefs.auto_photos = false;
        frame(&mut d, &ctx, &prefs, &messages);
        assert!(d.queue.is_empty());
        prefs.auto_photos = true;
        prefs.streamer = true;
        frame(&mut d, &ctx, &prefs, &messages);
        assert!(d.queue.is_empty());
        prefs.streamer = false;
        prefs.hover_clips = true;
        frame(&mut d, &ctx, &prefs, &messages);
        assert!(d.queue.is_empty());
        ctx.run_ui(
            RawInput {
                events: vec![Event::PointerMoved(pos2(90., 50.))],
                ..Default::default()
            },
            |_| {},
        )
        .textures_delta
        .clear();
        frame(&mut d, &ctx, &prefs, &messages);
        assert_eq!(d.queue.len(), 1);
        d.sheet = Sheet::Settings;
        frame(&mut d, &ctx, &prefs, &messages);
        assert!(d.queue.is_empty() && d.images.clips.playing.is_empty());
    }
    #[test]
    fn fast_scroll_delays_clips_and_visibility_limits_cancel_obsolete_downloads() {
        let (mut d, ctx, prefs) = fixture();
        let area = xy(0., 0., 200., 180.);
        let p = ctx
            .layer_painter(LayerId::background())
            .with_clip_rect(area);
        d.images.clips.begin(&ctx, &Sheet::None, &prefs, true);
        d.images.clips.force = false;
        d.images
            .clips
            .get(&p, area.translate(vec2(0., 135.)), &message(9));
        assert!(d.images.clips.playing.is_empty());
        d.images.clips.get(&p, area, &message(1));
        d.update_clips(&ctx, &prefs);
        assert!(d.queue.is_empty());
        frame(
            &mut d,
            &ctx,
            &prefs,
            &[message(1), message(1), message(2), message(3)],
        );
        assert_eq!(d.queue.len(), LIMIT);
        let (ticket, req) = d.queue.pop_front().unwrap();
        let result = d.simulate(&req);
        d.pending.insert(ticket, req);
        frame(&mut d, &ctx, &prefs, &[]);
        assert!(!d.pending.contains_key(&ticket) && d.queue.is_empty());
        d.images.clips.receive(&ctx, ticket, result);
        assert!(d.images.clips.cached.is_empty());
    }
    #[test]
    fn deleted_expiring_large_and_spoiler_clips_never_reuse_a_preview() {
        let (mut d, ctx, prefs) = fixture();
        let m = message(17);
        frame(&mut d, &ctx, &prefs, std::slice::from_ref(&m));
        d.dispatch(&ctx, &prefs, None);
        assert!(d.images.clips.cached(&m).is_some());
        frame(&mut d, &ctx, &prefs, &[]);
        for mode in 0..8 {
            let mut item = m.clone();
            match mode {
                0 => item.media.expiring = true,
                1 => item.expires = Some(i64::MAX),
                2 => item.media.spoiler = true,
                3 => item.media.size = AUTO_BYTES + 1,
                4 => item.media.size = 0,
                5 => item.media.seconds = Some(61),
                6 => item.media.resolution = [4096, 4096],
                _ => item.media.kind = MediaKind::Sticker,
            }
            frame(&mut d, &ctx, &prefs, std::slice::from_ref(&item));
            assert!(d.queue.is_empty() && d.images.clips.playing.is_empty());
            assert!(d.images.clips.cached(&item).is_none());
        }
        frame(&mut d, &ctx, &prefs, std::slice::from_ref(&m));
        assert_eq!(d.images.clips.metrics[2], 1);
        d.images.remove(101, m.id);
        assert!(d.images.clips.cached(&m).is_none() && d.images.clips.playing.is_empty());
    }
    #[test]
    fn silent_round_preview_does_not_acknowledge_or_download_twice_on_manual_open() {
        let (mut d, ctx, prefs) = fixture();
        let mut m = message(541);
        m.media.kind = MediaKind::Round;
        m.attention.playback = true;
        d.histories.get_mut(&m.chat).unwrap().upsert(m.clone());
        frame(&mut d, &ctx, &prefs, std::slice::from_ref(&m));
        d.dispatch(&ctx, &prefs, None);
        let now = Instant::now();
        while d.images.clips.metrics[1] < 2 {
            frame(&mut d, &ctx, &prefs, std::slice::from_ref(&m));
            assert!(now.elapsed() < Duration::from_secs(6));
            std::thread::park_timeout(Duration::from_millis(6));
        }
        assert!(
            d.histories[&m.chat].get(m.id).unwrap().attention.playback
                && !d.inbox.queued(m.chat, m.id)
        );
        assert!(d.queue.is_empty());
        d.watch(m.chat, m.id);
        assert!(matches!(d.sheet, Sheet::Movie(101, 541)) && d.movie.is_some());
        assert!(d.queue.is_empty());
        d.sheet = Sheet::None;
        d.sync_media();
        d.stop_clips();
        assert!(d.images.clips.playing.is_empty() && d.images.clips.cached.is_empty());
    }
    #[test]
    fn compressed_budget_and_protected_clip_lifetimes_are_independent() {
        let (mut d, ctx, prefs) = fixture();
        for id in 1..=5 {
            d.images.clips.keep(
                Key::History(101, id, 777),
                AudioData::new(vec![0; AUTO_BYTES]),
            );
        }
        assert_eq!(d.images.clips.cached.len(), BUDGET / AUTO_BYTES);
        assert_eq!(d.images.clips.metrics[3], BUDGET as u64);
        d.stop_clips();
        let mut item = message(70);
        item.protected = true;
        frame(&mut d, &ctx, &prefs, std::slice::from_ref(&item));
        d.dispatch(&ctx, &prefs, None);
        frame(&mut d, &ctx, &prefs, &[]);
        assert!(d.images.clips.cached.is_empty());
    }
}
