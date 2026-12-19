use super::*;
mod clips;
mod emoji;
mod motion;

const CACHE_BYTES: usize = 96 * 1024 * 1024;
const COLORS: [(u32, u32); 10] = [
    (0xff987e, 0xd84d73),
    (0x56c4e9, 0x2864bc),
    (0xb295f7, 0x7754c5),
    (0xf0b562, 0xca6a35),
    (0x65cdb7, 0x138778),
    (0x7caffc, 0x6254ca),
    (0x80c76c, 0x368565),
    (0xed97be, 0xb4578c),
    (0x7aace2, 0x3a7693),
    (0x5dd4d6, 0x307aaf),
];

struct Entry {
    handle: TextureHandle,
    last: u64,
    bytes: usize,
}
#[derive(Default)]
pub(super) struct Pictures {
    pub(super) effects: effects::Effects,
    pub(super) animations: motion::Animations,
    pub(super) clips: clips::Clips,
    custom: emoji::Bank,
    cache: HashMap<ImageKey, Entry>,
    bytes: usize,
    sequence: u64,
    pending: HashSet<ImageKey>,
    failed: HashMap<ImageKey, Instant>,
    visible: VecDeque<ImageKey>,
}
impl Pictures {
    // Inactive profiles only retain the small, recent thumbnails that
    // make switching back quick. Late image jobs cannot refill the cache.
    pub(super) fn trim_idle(&mut self) {
        const BUDGET: usize = 10 * 1024 * 1024;
        self.visible.clear();
        self.pending.clear();
        self.failed.clear();
        self.animations = Default::default();
        self.clips = Default::default();
        self.effects = Default::default();
        if self.bytes <= BUDGET {
            return;
        }
        let mut recent: Vec<_> = self.cache.iter().map(|(key, e)| (e.last, *key)).collect();
        recent.sort_unstable_by_key(|v| v.0);
        for (_, key) in recent {
            if self.bytes <= BUDGET {
                break;
            }
            if let Some(old) = self.cache.remove(&key) {
                self.bytes = self.bytes.saturating_sub(old.bytes);
            }
        }
    }

    pub(super) fn local(&mut self, ctx: &Context, key: ImageKey, img: ColorImage) {
        self.pending.insert(key);
        self.ready(ctx, key, img);
    }
    pub fn ready(&mut self, ctx: &Context, key: ImageKey, mut img: ColorImage) {
        if !self.pending.remove(&key) {
            return;
        }
        if let ImageKey::Sticker(id) = key
            && self.custom.monochrome(id)
        {
            emoji::mask(&mut img);
        }
        let handle = ctx.load_texture("telegram-media", img, TextureOptions::LINEAR);
        self.store_texture(key, handle);
    }
    pub(super) fn store_texture(&mut self, key: ImageKey, handle: TextureHandle) {
        self.failed.remove(&key);
        self.pending.remove(&key);
        let size = handle.byte_size();
        if let Some(prev) = self.cache.remove(&key) {
            self.bytes = self.bytes.saturating_sub(prev.bytes);
        }
        while self.bytes + size > CACHE_BYTES || self.cache.len() >= 420 {
            let Some(oldest) = self
                .cache
                .iter()
                .min_by_key(|(_, v)| v.last)
                .map(|(&k, _)| k)
            else {
                break;
            };
            if let Some(prev) = self.cache.remove(&oldest) {
                self.bytes = self.bytes.saturating_sub(prev.bytes);
            }
        }
        self.bytes += size;
        self.sequence += 1;
        self.cache.insert(
            key,
            Entry {
                handle,
                last: self.sequence,
                bytes: size,
            },
        );
    }
    /// Cache lookup only. Never enqueue media requests for removed rows.
    pub(super) fn cached_preview(&self, chat: ChatId, id: MsgId) -> Option<TextureHandle> {
        self.cache
            .get(&ImageKey::Preview(chat, id))
            .map(|e| e.handle.clone())
    }
    pub fn remove(&mut self, chat: ChatId, id: MsgId) {
        self.animations.forget(chat, id);
        self.clips.remove(chat, id);
        let pages: Vec<_> = self
            .cache
            .keys()
            .chain(self.pending.iter())
            .chain(self.failed.keys())
            .chain(self.visible.iter())
            .filter(|k| matches!(k,ImageKey::Web(c,i,_) if *c==chat&&*i==id))
            .copied()
            .collect();
        for key in [ImageKey::Preview(chat, id), ImageKey::Photo(chat, id)]
            .into_iter()
            .chain(pages)
        {
            if let Some(entry) = self.cache.remove(&key) {
                self.bytes = self.bytes.saturating_sub(entry.bytes);
            }
            self.pending.remove(&key);
            self.failed.remove(&key);
            self.visible.retain(|k| *k != key);
        }
    }
    pub fn unavailable(&self, key: ImageKey) -> bool {
        self.failed
            .get(&key)
            .is_some_and(|v| v.elapsed() < Duration::from_secs(45))
    }
    pub fn retry(&mut self, key: ImageKey) {
        self.failed.remove(&key);
    }
    pub fn failed(&mut self, key: ImageKey) {
        self.pending.remove(&key);
        if self.failed.len() > 1024 {
            self.failed
                .retain(|_, at| at.elapsed() < Duration::from_secs(60));
        }
        self.failed.insert(key, Instant::now());
    }
    pub fn get(&mut self, key: ImageKey, request: bool) -> Option<TextureHandle> {
        if let Some(v) = self.cache.get_mut(&key) {
            self.sequence += 1;
            v.last = self.sequence;
            return Some(v.handle.clone());
        }
        if request
            && !self.pending.contains(&key)
            && !self
                .failed
                .get(&key)
                .is_some_and(|t| t.elapsed() < Duration::from_secs(45))
            && !self.visible.contains(&key)
        {
            self.visible.push_back(key);
        }
        None
    }
    pub fn next(&mut self) -> Vec<ImageKey> {
        let count = 6usize.saturating_sub(self.pending.len());
        let mut keys = Vec::with_capacity(count);
        let mut desired = std::mem::take(&mut self.visible);
        desired.make_contiguous().sort_by_key(|k| match k {
            ImageKey::Photo(..) => 0,
            ImageKey::Preview(..) | ImageKey::Web(..) => 1,
            _ => 2,
        });
        for key in desired.into_iter().take(count) {
            self.pending.insert(key);
            keys.push(key);
        }
        keys
    }

    pub fn avatar(
        &mut self,
        p: &Painter,
        at: Pos2,
        diameter: f32,
        chat: &Chat,
        prefs: &Prefs,
        t: Theme,
    ) {
        self.portrait(
            p,
            centered(at, diameter, diameter),
            chat,
            prefs,
            t,
            PortraitMode::Status(t.panel),
        );
    }
    pub fn portrait(
        &mut self,
        p: &Painter,
        rect: Rect,
        chat: &Chat,
        prefs: &Prefs,
        t: Theme,
        mode: PortraitMode,
    ) {
        let at = rect.center();
        let diameter = rect.width();
        let story = matches!(mode, PortraitMode::Story);
        let radius =
            (diameter * 0.5 * if story { 1. } else { prefs.avatar_rounding }).round() as u8;
        let loaded = if !prefs.streamer && prefs.auto_avatars && chat.kind != Kind::Saved {
            chat.photo_id
                .and_then(|photo| self.get(ImageKey::Avatar(chat.id, photo), true))
        } else {
            None
        };
        if let Some(image) = loaded {
            picture(p, rect, &image, radius, true);
        } else {
            let base = chat.id.unsigned_abs() as usize;
            let i = (base.wrapping_mul(7) + if chat.id < 0 { base / 100 % 9 + 1 } else { 0 })
                % COLORS.len();
            let (a, b) = if chat.kind == Kind::Saved {
                (0x5fbeff, 0x3d73df)
            } else {
                COLORS[i]
            };
            let fill = if prefs.streamer {
                t.surface
            } else {
                mix(rgb(a), rgb(b), 0.56)
            };
            p.rect_filled(rect, radius, fill);
            if prefs.streamer {
                icon(p, Icon::User, at, diameter * 0.56, t.dim);
            } else if chat.kind == Kind::Saved {
                icon(p, Icon::Bookmark, at, diameter * 0.52, Color32::WHITE);
            } else {
                let initials = chat.initials();
                text(
                    p,
                    at,
                    Align2::CENTER_CENTER,
                    initials,
                    bold(diameter * 0.34),
                    Color32::WHITE,
                );
            }
        }
        if let PortraitMode::Status(bg) = mode
            && chat.online
            && !prefs.streamer
        {
            let point = at + Vec2::splat(diameter * 0.35);
            p.circle_filled(point, diameter * 0.137, bg);
            p.circle_filled(point, diameter * 0.095, t.green);
        }
    }
}

pub(super) enum PortraitMode {
    Plain,
    Status(Color32),
    Story,
}

/// A round video with a one-device-pixel transparent fringe. Use the
/// shorter image axis for sampling when a server thumbnail isn't square.
pub(super) fn round(p: &Painter, rect: Rect, image: &TextureHandle) {
    let radius = rect.width().min(rect.height()) * 0.5;
    if radius < 1. || !p.is_visible() || !p.clip_rect().intersects(rect) {
        return;
    }
    let center = rect.center();
    let size = image.resolution_vec2().max(Vec2::splat(1.));
    // Stay inside the encoded matte to avoid black YUV bleed at the edge.
    let uv_scale = Vec2::splat(0.493 * size.x.min(size.y)) / size;
    let uv_center = pos2(0.5, 0.5);
    let mut mesh = Mesh::with_texture(image.id());
    let n = if radius < 100. { 64 } else { 112 };
    let edge = 0.5 / p.ctx().pixels_per_point();
    mesh.vertices.reserve_exact(1 + n * 2);
    mesh.indices.reserve_exact(n * 9);
    mesh.vertices.push(epaint::Vertex {
        pos: center,
        uv: uv_center,
        color: Color32::WHITE,
    });
    for i in 0..n {
        let dir = Vec2::angled(i as f32 * std::f32::consts::TAU / n as f32);
        let uv = uv_center + uv_scale * dir;
        for (r, color) in [
            (radius - edge, Color32::WHITE),
            (radius + edge, Color32::TRANSPARENT),
        ] {
            mesh.vertices.push(epaint::Vertex {
                pos: center + dir * r,
                uv,
                color,
            });
        }
        let a = 1 + 2 * i as u32;
        let b = 1 + 2 * ((i + 1) % n) as u32;
        mesh.indices
            .extend_from_slice(&[0, a, b, a, a + 1, b, b, a + 1, b + 1]);
    }
    p.add(Shape::mesh(mesh));
}

pub(super) fn fit(rect: Rect, handle: &TextureHandle) -> Rect {
    let size = handle.resolution_vec2();
    let k = (rect.width() / size.x.max(1.)).min(rect.height() / size.y.max(1.));
    Rect::from_center_size(rect.center(), size * k)
}

pub(super) fn picture(p: &Painter, rect: Rect, image: &TextureHandle, radius: u8, crop: bool) {
    let mut tex = uv();
    if crop {
        let src = image.resolution_vec2();
        let aspect = (rect.width() / rect.height().max(1.)) / (src.x / src.y.max(1.));
        let size = vec2(aspect.min(1.), (1. / aspect).min(1.));
        tex = Rect::from_center_size(pos2(0.5, 0.5), size);
    }
    p.add(Shape::Rect(
        epaint::RectShape::filled(rect, radius, Color32::WHITE).with_texture(image.id(), tex),
    ));
}

/// Small original illustration for the local sample conversation.
pub(super) fn lake() -> ColorImage {
    landscape(0)
}
pub(super) fn landscape(variant: i64) -> ColorImage {
    landscape_at(variant, 720, 360)
}
pub(super) fn portrait_sample(variant: i64, edge: usize) -> ColorImage {
    landscape_at(variant, edge * 2, edge).region_by_pixels([edge / 2, 0], [edge, edge])
}
pub(super) fn landscape_at(variant: i64, w: usize, h: usize) -> ColorImage {
    let mut pixels = Vec::with_capacity(w * h);
    let horizon = 0.628;
    let slot = if (0..=3).contains(&variant) {
        variant
    } else if (4..=7).contains(&variant) {
        variant - 4
    } else {
        variant.rem_euclid(8)
    };
    let sun = match slot {
        1 => 0.40,
        2 => 0.75,
        3 => 0.71,
        4 => 0.27,
        5 => 0.52,
        6 => 0.23,
        7 => 0.77,
        _ => 0.64,
    };
    let colors = match slot {
        1 => (0x235482, 0xb5eceb, 0xe2fff7),
        2 => (0x3d4079, 0xf38da8, 0xffbf8f),
        3 => (0x26426d, 0x9678b9, 0xedc8c0),
        4 => (0x7593ac, 0xdde3ea, 0xffddc7),
        5 => (0x2d5482, 0x6bcfb2, 0xffefce),
        6 => (0x244585, 0xb598d3, 0xd9edfe),
        7 => (0x25214f, 0xc95e6e, 0xfea568),
        _ => (0x799ddd, 0xffbd9c, 0xffdfae),
    };
    let sky = |x: f32, y: f32| {
        let glow = ((x - sun) * 2.0).hypot(y - 0.43);
        let mut color = mix(rgb(colors.0), rgb(colors.1), y * 1.8);
        color = mix(color, rgb(colors.2), (0.52 - glow) * 1.6);
        if glow < 0.093 {
            color = rgb(0xfff6d7);
        }
        let x = x + slot as f32 * 0.17;
        let jag =
            |x: f32| ((x * 97.).sin() + 0.6 * (x * 177.).sin() + 0.5 * (x * 257.).cos()) * 0.006;
        let ridge = |x: f32| {
            0.415 - 0.075 * (x * 9.8).sin() - 0.065 * (x * 17.4).cos() - 0.045 * (x * 32.7).sin()
                + jag(x)
        };
        let high = ridge(x);
        if y > high {
            color = if y < high + (0.42 - high).max(0.) * 0.28 && x < 0.5 {
                rgb(0xffdbcf)
            } else if ridge(x - 0.006) > high {
                rgb(0x927f9f)
            } else {
                rgb(0x83769c)
            };
        }
        let mid = 0.44 + 0.08 * (x * 6.5 - 2.).sin() + 0.048 * (x * 15.).sin() + jag(x * 2.);
        if y > mid {
            color = rgb(0x615f86);
        }
        let front = 0.30
            + 0.35 * (1. - (x - 0.59).abs() * 1.85).max(0.)
            + 0.045 * (x * 12.).cos()
            + jag(x * 3.4);
        if y > front {
            color = rgb(0x354968);
        }
        if y > 0.55 + 0.12 * (x * 4.9 - 1.).sin() + jag(x * 4.) {
            color = rgb(0x243b55);
        }
        color
    };
    for row in 0..h {
        let y = row as f32 / h as f32;
        for col in 0..w {
            let x = col as f32 / w as f32;
            let n = ((col * 13837 + row * 7591 + (row ^ col) * 17) % 127) as f32 / 127.;
            let color = if y < horizon {
                sky(x, y)
            } else {
                let distortion =
                    (y * 466.).sin() * (0.004 + 0.008 * (x * 63.).cos()) + (n - 0.5) * 0.005;
                let reflect = sky(x + distortion, 2. * horizon - y + distortion);
                let base = mix(reflect, rgb(0x508eb8), 0.32 + 0.3 * (y - horizon));
                let streak = ((0.09 - (x - sun + distortion).abs()) * 10.).clamp(0., 1.)
                    * (0.47 + 0.4 * (y * 600.).cos());
                mix(base, rgb(0xffdb9d), streak)
            };
            pixels.push(mix(
                color,
                if n > 0.5 {
                    Color32::WHITE
                } else {
                    Color32::BLACK
                },
                (n - 0.5).abs() * 0.028,
            ));
        }
    }
    ColorImage::new([w, h], pixels)
}
