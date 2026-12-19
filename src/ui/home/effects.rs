//! The catalog is shared across the profile. A message can own at most
//! one burst, and a burst only exists while its anchor is visible.
use super::*;
use crate::{
    sound::AudioData,
    ui::launch::request_after,
    video::{Decoder, Packet},
};
use std::sync::Arc;
mod picker;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Key(ChatId, MsgId, Option<i64>);
impl Key {
    fn of(m: &Message) -> Self {
        Self(
            m.chat,
            if m.meta.album.is_some() { 0 } else { m.id },
            m.meta.album,
        )
    }
}
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
struct Target {
    key: Option<Key>,
    id: EffectId,
}
struct Anchor {
    target: Target,
    slot: Rect,
    p: Painter,
    manual: bool,
}

struct Film {
    decoder: Decoder,
    started: Option<Instant>,
    next: Option<(u32, ColorImage)>,
    texture: Option<TextureHandle>,
    duration: u32,
    ended: bool,
}
impl Film {
    fn new(ctx: &Context, data: AudioData) -> Result<Self, String> {
        let decoder = Decoder::sticker(ctx, data, 320).map_err(|e| e.to_string())?;
        Ok(Self {
            decoder,
            started: None,
            next: None,
            texture: None,
            duration: 0,
            ended: false,
        })
    }
    fn draw(&mut self, anchor: &Anchor) -> Result<bool, String> {
        let p = &anchor.p;
        let now = Instant::now();
        let ms = self.started.map_or(0, |t| {
            now.saturating_duration_since(t)
                .as_millis()
                .min(u32::MAX as u128) as u32
        });
        if self.duration > 0 && ms >= self.duration || ms >= 8000 {
            return Ok(false);
        }
        let mut last = None;
        for _ in 0..6 {
            if let Some((stamp, _)) = &self.next {
                if *stamp > ms && self.started.is_some() {
                    break;
                }
                last = self.next.take().map(|(_, im)| im);
            }
            if self.ended {
                break;
            }
            match self.decoder.poll() {
                Some(Packet::Info { duration, .. }) => self.duration = duration,
                Some(Packet::Frame { timestamp, image }) => {
                    self.started.get_or_insert(now);
                    self.next = Some((timestamp, image));
                }
                Some(Packet::End { duration }) => {
                    self.duration = duration;
                    self.ended = true;
                }
                Some(Packet::Error(e)) => return Err(e),
                None => break,
            }
        }
        if let Some(image) = last {
            if let Some(tex) = &mut self.texture {
                tex.set(image, TextureOptions::LINEAR);
            } else {
                self.texture = Some(p.ctx().load_texture(
                    "message-effect",
                    image,
                    TextureOptions::LINEAR,
                ));
            }
        }
        if let Some(tex) = &self.texture {
            p.image(
                tex.id(),
                pictures::fit(anchor.slot, tex),
                uv(),
                Color32::WHITE,
            );
        }
        let wait = if let Some((ms_next, _)) = &self.next {
            ms_next.saturating_sub(ms)
        } else if self.ended {
            self.duration.saturating_sub(ms)
        } else {
            7
        };
        request_after(
            p.ctx(),
            Duration::from_millis(u64::from(wait.clamp(1, 100))),
        );
        Ok(true)
    }
}

#[derive(Default)]
pub(super) struct Effects {
    list: Arc<[Effect]>,
    by_id: HashMap<EffectId, usize>,
    fetched: Option<Instant>,
    miss: Option<EffectId>,
    loading: Option<Ticket>,
    error: Option<String>,
    focused: bool,
    auto: bool,
    menu: bool,
    needed: Option<EffectId>,
    fresh: VecDeque<(Key, Instant)>,
    played: VecDeque<Key>,
    pick: picker::Pick,
    anchor: Option<Anchor>,
    target: Option<Target>,
    manual: bool,
    fetching: Option<Ticket>,
    film: Option<Film>,
    cache: VecDeque<(EffectId, AudioData)>,
}
impl Effects {
    pub(super) fn arrived(&mut self, m: &Message) {
        let key = Key::of(m);
        if m.id > 0
            && m.meta.effect.is_some()
            && !self.played.contains(&key)
            && !self.fresh.iter().any(|v| v.0 == key)
        {
            if self.fresh.len() >= 64 {
                self.fresh.pop_front();
            }
            self.fresh.push_back((key, Instant::now()));
        }
    }
    pub(super) fn begin(&mut self, ctx: &Context, sheet: &Sheet, prefs: &Prefs, capture: bool) {
        self.focused = !prefs.streamer && (capture || ctx.input(|i| i.focused));
        self.auto = matches!(sheet, Sheet::None)
            && self.focused
            && prefs.animate_effects
            && prefs.auto_photos;
        self.menu = matches!(sheet, Sheet::Effects(_)) && !prefs.streamer;
        self.anchor = None;
        self.needed = None;
        if !prefs.animate_effects || !prefs.auto_photos || prefs.streamer {
            self.fresh.clear();
        }
        while self
            .fresh
            .front()
            .is_some_and(|v| v.1.elapsed().as_secs() > 180)
        {
            self.fresh.pop_front();
        }
    }
    pub(super) fn item(&self, id: EffectId) -> Option<&Effect> {
        self.by_id.get(&id).and_then(|&i| self.list.get(i))
    }
    pub(super) fn stamp(&mut self, m: &Message, id: EffectId, at: Pos2, p: &Painter, click: bool) {
        if !self.focused || self.menu {
            return;
        }
        let key = Key::of(m);
        let target = Target { key: Some(key), id };
        let fresh = self.auto && self.fresh.iter().any(|v| v.0 == key);
        if !click && !fresh && self.target != Some(target) {
            return;
        }
        if self.anchor.as_ref().is_some_and(|s| s.manual) && !click {
            return;
        }
        if click || fresh {
            self.fresh.retain(|v| v.0 != key);
            if self.played.len() >= 128 {
                self.played.pop_front();
            }
            self.played.push_back(key);
        }
        let a = p.clip_rect();
        let size = a.width().min(a.height()).min(303.);
        if size < 48. {
            return;
        }
        let radius = size * 0.5;
        let centered_at = at - vec2(if m.outgoing { 0.51 } else { 0.14 } * radius, 0.40 * radius);
        let c = a.shrink((radius - 0.1).max(0.)).clamp(centered_at);
        self.anchor = Some(Anchor {
            target,
            slot: centered(c, size, size),
            p: p.clone(),
            manual: click,
        });
    }
}
impl pictures::Pictures {
    pub(super) fn effect_icon(
        &mut self,
        p: &Painter,
        r: Rect,
        id: EffectId,
        color: Color32,
        prefs: &Prefs,
    ) {
        if prefs.streamer || !p.clip_rect().intersects(r) {
            return;
        }
        let load = prefs.auto_photos || self.effects.menu;
        let known = self.effects.item(id);
        let icon_doc = known.and_then(|e| e.icon);
        if load && known.is_none() {
            self.effects.needed = Some(id);
        }
        if let Some(doc) = icon_doc
            && let Some(tex) = self.get(ImageKey::Sticker(doc), load)
        {
            p.image(tex.id(), pictures::fit(r, &tex), uv(), Color32::WHITE);
        } else if let Some(entry) = self.effects.item(id) {
            text(
                p,
                r.center(),
                Align2::CENTER_CENTER,
                &entry.emoji,
                normal(r.width() * 0.83),
                color,
            );
        } else {
            icon(p, Icon::Star, r.center(), r.width() * 0.84, color);
        }
    }
}

impl Desk {
    pub(super) fn reset_effects(&mut self) {
        let state = &mut self.images.effects;
        let pending = [state.loading.take(), state.fetching.take()];
        *state = Effects::default();
        for id in pending.into_iter().flatten() {
            self.cancel_read(id);
        }
    }
    fn stop_effect(&mut self) {
        let state = &mut self.images.effects;
        state.target = None;
        state.film = None;
        state.manual = false;
        if let Some(ticket) = state.fetching.take() {
            self.cancel_read(ticket);
        }
    }
    pub(super) fn effects_list(&mut self, missing: Option<EffectId>, retry: bool) {
        let state = &mut self.images.effects;
        if state.loading.is_some() || (!retry && state.error.is_some()) {
            return;
        }
        if state.fetched.is_some_and(|t| t.elapsed().as_secs() < 3600)
            && !retry
            && (missing.is_none()
                || missing == state.miss
                || missing.is_some_and(|id| state.item(id).is_some()))
        {
            return;
        }
        state.error = None;
        state.miss = missing;
        self.images.effects.loading = Some(self.request(Request::Effects(missing)));
    }
    pub(super) fn effects_ready(&mut self, ticket: Ticket, result: Result<Reply, String>) {
        let state = &mut self.images.effects;
        if state.loading != Some(ticket) {
            return;
        }
        state.loading = None;
        match result {
            Ok(Reply::Effects(list)) => {
                state.list = list;
                state.by_id = state
                    .list
                    .iter()
                    .enumerate()
                    .map(|(i, v)| (v.id, i))
                    .collect();
                state.fetched = Some(Instant::now());
                state.error = None;
            }
            _ => state.error = Some("Список эффектов недоступен".into()),
        }
    }
    fn effect_error(&mut self) {
        let state = &mut self.images.effects;
        state.target = None;
        if state.manual {
            if state.menu {
                state.pick.error = true;
            } else {
                self.notify("Не удалось воспроизвести эффект");
            }
        }
    }
    fn play_effect(&mut self, ctx: &Context, data: AudioData) {
        if let Ok(movie) = Film::new(ctx, data) {
            self.images.effects.film = Some(movie);
        } else {
            self.effect_error();
        }
        ctx.request_repaint();
    }
    pub(super) fn effect_ready(
        &mut self,
        ticket: Ticket,
        result: Result<Reply, String>,
        ctx: &Context,
    ) {
        let state = &mut self.images.effects;
        if state.fetching != Some(ticket) {
            return;
        }
        state.fetching = None;
        let Some(target) = state.target else {
            return;
        };
        if let Ok(Reply::Movie(bytes)) = result {
            if state.cache.len() >= 8 {
                state.cache.pop_front();
            }
            state.cache.push_back((target.id, bytes.clone()));
            self.play_effect(ctx, bytes);
        } else {
            self.effect_error();
        }
    }
    pub(super) fn update_effects(&mut self, ctx: &Context, prefs: &Prefs) {
        if self.obscured || prefs.streamer {
            let state = &self.images.effects;
            if state.fetched.is_some()
                || state.loading.is_some()
                || state.target.is_some()
                || !state.cache.is_empty()
            {
                self.reset_effects();
            }
            return;
        }
        let menu = matches!(self.sheet, Sheet::Effects(_));
        if !menu {
            self.images.effects.pick.clear();
        }
        if let Some(id) = self.images.effects.needed {
            self.effects_list(Some(id), false);
        }
        let Some(anchor) = self.images.effects.anchor.take().filter(|a| {
            a.target.key.map_or(menu, |k| {
                self.active == Some(k.0) && matches!(self.sheet, Sheet::None)
            })
        }) else {
            if self.images.effects.target.is_some() {
                self.stop_effect();
            }
            return;
        };
        if anchor.manual || Some(anchor.target) != self.images.effects.target {
            self.stop_effect();
            let state = &mut self.images.effects;
            state.target = Some(anchor.target);
            state.manual = anchor.manual;
            state.pick.error = false;
            let id = anchor.target.id;
            if let Some((_, bytes)) = state.cache.iter().find(|(v, _)| *v == id) {
                let data = bytes.clone();
                self.play_effect(ctx, data);
            } else {
                self.images.effects.fetching = Some(self.request(Request::EffectAnimation(id)));
            }
        }
        let state = &mut self.images.effects;
        if let Some(film) = &mut state.film {
            match film.draw(&anchor) {
                Ok(true) => (),
                Ok(false) => {
                    state.film = None;
                    state.target = None;
                }
                Err(_) => {
                    state.film = None;
                    state.target = None;
                    self.effect_error();
                }
            }
        }
    }
    pub(super) fn validate_effect(&mut self, chat: ChatId, id: EffectId, prefs: &Prefs) -> bool {
        if prefs.streamer
            || self.threads.current.is_some()
            || !self
                .chats
                .get(&chat)
                .is_some_and(|c| c.allows_effects(self.me))
        {
            self.notify("Уберите эффект или вернитесь в личный чат");
            return false;
        }
        if self.images.effects.item(id).is_some_and(|e| e.premium) && !self.has_effect_premium() {
            self.notify("Для этого эффекта нужен Telegram Premium");
            return false;
        }
        true
    }
    fn has_effect_premium(&self) -> bool {
        self.chats.get(&self.me).is_some_and(|c| c.premium)
    }
}

pub(super) fn sample_effects() -> Arc<[Effect]> {
    [
        "🎉", "❤️", "🔥", "👍", "⭐", "🎈", "🍓", "💫", "😍", "🍿", "🎂", "🥂", "🏆", "👋", "👑",
        "✨", "🚀", "🐰",
    ]
    .into_iter()
    .enumerate()
    .map(|(i, s)| Effect {
        id: EffectId::new(i as i64 + 101).unwrap(),
        emoji: s.into(),
        premium: i >= 6,
        preview: 5101 + i as i64,
        icon: None,
    })
    .collect()
}

#[cfg(test)]
impl Effects {
    pub(super) fn stats(&self) -> (bool, usize, usize, usize) {
        (
            self.target.is_some(),
            self.cache.len(),
            self.played.len(),
            self.fresh.len(),
        )
    }
}
