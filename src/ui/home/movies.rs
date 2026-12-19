use super::*;
use crate::{
    sound::{AudioData, Player},
    video::{Decoder, Packet},
};

mod bar;
mod chapters;
mod stage;
pub(super) use stage::Cinema;

pub(super) struct Movie {
    document: i64,
    requested: Option<stage::Mode>,
    rate: u32,
    preview_speed: bool,
    resume_ms: u32,
    initial_cue: Option<u32>,
    chapters: Vec<timecodes::Chapter>,
    preview_chapters: bool,
    resumed: Option<Instant>,
    source: (ChatId, MsgId),
    ticket: Option<Ticket>,
    data: Option<AudioData>,
    stream: Option<crate::stream::Stream>,
    stalled: Option<Instant>,
    decoder: Option<Decoder>,
    pending: Option<(u32, ColorImage)>,
    texture: Option<TextureHandle>,
    updates: u64,
    error: String,
    duration: u32,
    position: f64,
    clock: Option<Instant>,
    paused: bool,
    done: bool,
    ended: bool,
    looping: bool,
    inline: bool,
    has_sound: bool,
    sound: Option<Player>,
    mute: bool,
    volume: u32,
    sound_warning: Option<String>,
}
pub(super) fn mmss(ms: u32) -> String {
    let seconds = ms / 1000;
    if seconds >= 3600 {
        format!(
            "{}:{:02}:{:02}",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        )
    } else {
        format!("{}:{:02}", seconds / 60, seconds % 60)
    }
}
impl Movie {
    fn open(source: (ChatId, MsgId), ticket: Ticket, duration: u32, looping: bool) -> Self {
        Self {
            source,
            document: 0,
            requested: None,
            rate: 100,
            preview_speed: false,
            resume_ms: 0,
            initial_cue: None,
            chapters: vec![],
            preview_chapters: false,
            resumed: None,
            ticket: Some(ticket),
            data: None,
            stream: None,
            stalled: None,
            decoder: None,
            pending: None,
            texture: None,
            updates: 0,
            error: String::new(),
            duration,
            position: 0.,
            clock: None,
            paused: false,
            done: false,
            ended: false,
            looping,
            inline: false,
            has_sound: false,
            sound: None,
            mute: false,
            volume: 80,
            sound_warning: None,
        }
    }
    pub(super) fn inline(ctx: &Context, source: (ChatId, MsgId), data: AudioData) -> Self {
        let mut v = Self::open(source, 0, 0, true);
        v.ticket = None;
        v.inline = true;
        v.mute = true;
        v.data = Some(data);
        v.seek(ctx, 0);
        v
    }
    pub(super) fn inline_frame(
        &mut self,
        ctx: &Context,
    ) -> Result<(Option<TextureHandle>, bool), ()> {
        let before = self.updates;
        self.advance(ctx);
        if !self.error.is_empty() {
            return Err(());
        }
        Ok((self.texture.clone(), self.updates != before))
    }
    pub(super) fn quiet_preview(&mut self) {
        self.mute = true;
        self.paused = true;
    }
    fn fail(&mut self, error: String) {
        self.decoder = None;
        self.pending = None;
        self.sound = None;
        self.clock = None;
        self.stream = None;
        self.stalled = None;
        self.error = error;
    }
    pub(super) fn sample(&self) -> Option<resume::Sample> {
        if self.clock.is_none()
            || self.texture.is_none()
            || self.inline
            || self.looping
            || !self.error.is_empty()
        {
            return None;
        }
        Some(resume::Sample {
            source: self.source,
            document: self.document,
            position: self.position as u32,
            duration: self.duration,
            paused: self.paused,
        })
    }
    pub(super) fn cue(&mut self, ctx: &Context, cue: timecodes::Cue) {
        if self.source.1 != cue.id || self.document != cue.document || self.duration <= cue.ms {
            return;
        }
        self.paused = false;
        self.resume_ms = 0;
        self.resumed = None;
        if self.data.is_some() || self.stream.is_some() {
            self.seek(ctx, cue.ms);
        } else {
            self.initial_cue = Some(cue.ms)
        }
    }
    fn begin(&mut self, ctx: &Context) {
        let requested = self.initial_cue.take();
        let offset = requested.unwrap_or(self.resume_ms);
        self.seek(ctx, offset);
        if requested.is_none() {
            self.resume_ms = offset;
        }
    }
    fn resume_hint(&mut self, ui: &Ui, area: Rect) {
        let Some(start) = self.resumed else { return };
        if start.elapsed() >= Duration::from_secs(7) || self.ended {
            self.resumed = None;
            self.resume_ms = 0;
            return;
        }
        let label = format!("С {}  ·  Начать заново", mmss(self.resume_ms));
        let p = ui.painter();
        let g = p.layout_no_wrap(label, bold(13.), Color32::WHITE);
        let chip = centered(
            area.center_bottom() - vec2(0., 31.),
            (g.size().x + 32.).min(area.width()),
            37.,
        );
        let reset = hit(ui, "restart-from-zero", chip);
        p.rect_filled(
            chip,
            14,
            alpha(Color32::BLACK, if reset.hovered() { 224 } else { 171 }),
        );
        p.galley(chip.center() - g.size() * 0.5, g, Color32::WHITE);
        if reset.clicked() {
            self.seek(ui.ctx(), 0);
        }
        ui.ctx()
            .request_repaint_after(Duration::from_secs(7).saturating_sub(start.elapsed()));
    }
    fn seek(&mut self, ctx: &Context, time: u32) {
        self.resume_ms = 0;
        self.resumed = None;
        if self.data.is_none() && self.stream.is_none() {
            return;
        }
        self.stalled = None;
        self.sound_warning = None;
        self.sound = None;
        self.clock = None;
        self.pending = None;
        self.error.clear();
        self.position = time as f64;
        self.ended = false;
        self.done = false;
        self.decoder = None;
        let decoder = if let Some(stream) = &self.stream {
            stream.restart();
            Decoder::streaming(ctx, stream.cursor(), time)
        } else if let Some(data) = self.data.clone() {
            if self.inline {
                Decoder::inline(ctx, data)
            } else {
                Decoder::start(ctx, data, time)
            }
        } else {
            return;
        };
        match decoder {
            Ok(decoder) => {
                self.decoder = Some(decoder);
                crate::ui::launch::request_after(ctx, Duration::from_millis(8));
            }
            Err(_) => self.fail("Не удалось запустить просмотр".into()),
        }
    }
    fn toggle(&mut self, ctx: &Context) {
        if self.ended {
            self.paused = false;
            self.seek(ctx, 0);
            return;
        }
        self.paused = !self.paused;
        if self.clock.is_some() {
            self.clock = Some(Instant::now());
        }
        if let Some(audio) = &self.sound {
            if audio.paused() != (self.paused || self.stalled.is_some()) {
                audio.toggle();
            }
        } else {
            self.start_audio(ctx);
        }
        ctx.request_repaint();
    }
    fn start_audio(&mut self, ctx: &Context) {
        if !self.has_sound
            || self.looping
            || self.mute
            || self.paused
            || self.ended
            || self.clock.is_none()
            || self.sound.is_some()
            || self.sound_warning.is_some()
        {
            return;
        }
        let launched = if let Some(stream) = &self.stream {
            Player::streaming(
                ctx,
                stream.cursor(),
                self.duration,
                self.volume,
                self.rate,
                self.position as u32,
            )
        } else if let Some(data) = self.data.clone() {
            Player::play_at(
                ctx,
                data,
                self.duration,
                self.volume,
                self.rate,
                self.position as u32,
            )
        } else {
            return;
        };
        match launched {
            Ok(player) => self.sound = Some(player),
            Err(_) => self.sound_warning = Some("Устройство вывода недоступно".into()),
        }
    }
    fn advance(&mut self, ctx: &Context) {
        if self.decoder.is_none() || self.ended {
            return;
        }
        let now = Instant::now();
        if let Some(last) = self.clock {
            if !self.paused && self.stalled.is_none() {
                self.position += Self::advance_ms(now.saturating_duration_since(last), self.rate);
                if let Some(audio) = &self.sound {
                    let t = audio.elapsed() as f64;
                    if self.stream.is_some() && !audio.played()
                        || t > 0. && (self.position - t).abs() > 55.
                    {
                        self.position = t;
                    }
                }
            }
            self.clock = Some(now);
        }
        if let Some(result) = self.sound.as_ref().and_then(Player::poll) {
            if result.is_err() {
                self.sound_warning = Some("Аудиодорожка не поддерживается".into());
            }
            self.sound = None;
        }
        let mut newest = None;
        for _ in 0..5 {
            if let Some((at, _)) = self.pending.as_ref() {
                if *at as f64 > self.position + 1. && self.clock.is_some() {
                    break;
                }
                if let Some((at, image)) = self.pending.take() {
                    newest = Some(image);
                    if self.clock.is_none() {
                        self.clock = Some(now);
                        if self.resume_ms > 0 {
                            self.resumed = Some(now);
                        }
                        self.position = self.position.max(at as f64);
                        self.start_audio(ctx);
                    }
                }
            }
            let Some(packet) = self.decoder.as_ref().and_then(Decoder::poll) else {
                break;
            };
            match packet {
                Packet::Info { duration, audio } => {
                    if duration > 0 {
                        self.duration = duration;
                    }
                    self.has_sound = audio;
                }
                Packet::Frame { timestamp, image } => self.pending = Some((timestamp, image)),
                Packet::Error(msg) => {
                    if self.resume_ms > 0
                        && self.clock.is_none()
                        && self
                            .stream
                            .as_ref()
                            .is_none_or(|s| s.stats().error.is_none())
                    {
                        self.seek(ctx, 0);
                        return;
                    }
                    self.fail(
                        self.stream
                            .as_ref()
                            .and_then(|s| s.stats().error)
                            .unwrap_or(msg),
                    );
                    return;
                }
                Packet::End { duration } => {
                    self.duration = duration;
                    self.done = true;
                    break;
                }
            }
        }
        if let Some(stream) = &self.stream {
            let stats = stream.stats();
            if let Some(err) = stats.error {
                self.fail(err);
                return;
            }
            if stats.waiting && !self.done && self.pending.is_none() && newest.is_none() {
                self.stalled.get_or_insert(now);
            } else {
                self.stalled = None;
            }
            if let Some(audio) = &self.sound
                && audio.paused() != (self.paused || self.stalled.is_some())
            {
                audio.toggle();
            }
        }
        if let Some(image) = newest {
            self.updates += 1;
            if let Some(handle) = &mut self.texture {
                handle.set(image, TextureOptions::LINEAR);
            } else {
                self.texture = Some(ctx.load_texture("movie-frame", image, TextureOptions::LINEAR));
            }
        }
        if self.done && self.position >= self.duration as f64 {
            if self.looping && self.duration > if self.inline { 190 } else { 30 } {
                self.seek(ctx, 0);
            } else {
                self.ended = true;
                self.sound = None;
                self.paused = true;
                self.position = self.duration as f64;
            }
        } else if !self.paused && self.clock.is_some() {
            let wait = self.pending.as_ref().map_or(24., |(t, _)| {
                ((*t as f64 - self.position) * 100. / self.rate as f64).clamp(1., 35.)
            });
            crate::ui::launch::request_after(ctx, Duration::from_secs_f64(wait / 1000.));
        } else if self.clock.is_none() && self.decoder.is_some() {
            crate::ui::launch::request_after(
                ctx,
                Duration::from_millis(if self.stalled.is_some() { 32 } else { 8 }),
            );
        }
    }
}

impl Desk {
    pub(super) fn watch(&mut self, chat: ChatId, id: MsgId) {
        if self.restore_movie(chat, id) {
            return;
        }
        self.stop_audio();
        let Some(msg) = self.histories.get(&chat).and_then(|h| h.get(id)) else {
            return;
        };
        if msg.media.expiring
            || msg
                .expires
                .is_some_and(|at| at <= chrono::Utc::now().timestamp())
        {
            return;
        }
        let looping = matches!(msg.media.kind, MediaKind::Animation | MediaKind::Sticker);
        let ms = msg.media.seconds.unwrap_or_default().saturating_mul(1000);
        let document = msg.media.object_id;
        let resume_ms = self.resume_at(msg);
        let chapters = timecodes::chapters(msg);
        let cached = self.images.clips.cached(msg);
        let ticket = if cached.is_some() {
            None
        } else {
            Some(self.request(Request::Movie { chat, id }))
        };
        let mut player = Movie::open((chat, id), ticket.unwrap_or_default(), ms, looping);
        player.document = document;
        player.resume_ms = resume_ms;
        player.chapters = chapters;
        player.ticket = ticket;
        player.data = cached;
        player.mute =
            self.offline() && matches!(chat, 104 | -1_000_000_000_401) && matches!(id, 88 | 89);
        self.movie = Some(player);
        self.sheet = Sheet::Movie(chat, id);
    }
    pub(super) fn sync_media(&mut self) {
        if !matches!(self.sheet,Sheet::RecordRound(c) if Some(c)==self.active) || self.obscured {
            self.round = None;
        }
        if !matches!(self.sheet, Sheet::AdjustPhoto(_)) {
            self.cropper = None;
        }
        if let Some(m) = &self.movie
            && !matches!(self.sheet,Sheet::Movie(c,id) if m.source==(c,id))
        {
            let ticket = m.ticket;
            self.checkpoint(true);
            self.movie = None;
            if let Some(ticket) = ticket {
                self.cancel_read(ticket);
            }
        }
    }
    pub(super) fn movie_ready(
        &mut self,
        ctx: &Context,
        ticket: Ticket,
        result: Result<Reply, String>,
    ) {
        let Some(m) = self.movie.as_mut().filter(|m| m.ticket == Some(ticket)) else {
            return;
        };
        m.ticket = None;
        if self
            .histories
            .get(&m.source.0)
            .and_then(|h| h.get(m.source.1))
            .is_none_or(|msg| {
                msg.media.object_id != m.document
                    || msg.media.expiring
                    || (m.initial_cue.is_some() && (msg.expires.is_some() || msg.media.spoiler))
            })
        {
            m.fail("Вложение изменилось".into());
            return;
        }
        match result {
            Ok(Reply::Stream(stream)) => {
                if m.document != stream.document {
                    m.fail("Вложение изменилось".into());
                    return;
                }
                m.stream = Some(stream);
                m.begin(ctx)
            }
            Ok(Reply::Movie(data)) => {
                m.data = Some(data);
                m.begin(ctx);
            }
            Err(e) => m.fail(e),
            _ => m.fail("Неверный формат видео".into()),
        }
    }
    pub(super) fn movie_player(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
        chat: ChatId,
        id: MsgId,
    ) {
        let Some(msg) = self.histories.get(&chat).and_then(|h| h.get(id)) else {
            self.sheet = Sheet::None;
            return;
        };
        if prefs.streamer
            || msg.media.expiring
            || msg
                .expires
                .is_some_and(|at| at <= chrono::Utc::now().timestamp())
        {
            self.sheet = Sheet::None;
            return;
        }
        let allow = msg.can_export()
            && self.chats.get(&chat).is_some_and(|c| !c.protected)
            && !self.offline();
        let Some(m) = &mut self.movie else {
            return;
        };
        if m.document != msg.media.object_id
            || m.stream
                .as_ref()
                .is_some_and(|s| s.document != msg.media.object_id)
        {
            self.sheet = Sheet::None;
            return;
        }
        let area = Rect::from_min_max(r.min, r.max - vec2(0., 65.));
        let p = ui.painter().clone();
        let round = msg.media.kind == MediaKind::Round;
        if round {
            p.circle_filled(
                area.center(),
                0.5 * area.width().min(area.height()),
                Color32::BLACK,
            );
        } else {
            p.rect_filled(area, 11, Color32::BLACK);
        }
        if let Some(ticket) = m.ticket {
            let (n, total) = self.progress.get(&ticket).copied().unwrap_or_default();
            let label = match n.saturating_mul(100).checked_div(total) {
                Some(percent) => format!("Загрузка  ·  {}%", percent.min(100)),
                None => "Загружаем видео…".into(),
            };
            text(
                &p,
                area.center(),
                Align2::CENTER_CENTER,
                label,
                normal(14.),
                Color32::WHITE,
            );
            if button(
                ui,
                "cancel-movie",
                centered(area.center() + vec2(0., 52.), 143., 36.),
                "Отменить",
                false,
                t,
            )
            .clicked()
            {
                self.sheet = Sheet::None;
            }
            return;
        }
        if m.decoder.is_none() && m.data.is_some() && !m.ended && m.error.is_empty() {
            m.begin(ui.ctx());
        }
        m.advance(ui.ctx());
        if !m.error.is_empty() {
            let g = p.layout(
                m.error.clone(),
                normal(14.),
                Color32::WHITE,
                area.width() - 34.,
            );
            p.galley(area.center() - g.size() / 2., g, Color32::WHITE);
            if button(
                ui,
                "retry-movie",
                centered(area.center() + vec2(0., 66.), 156., 37.),
                "Повторить",
                false,
                t,
            )
            .clicked()
            {
                self.watch(chat, id);
                return;
            }
        } else if m.texture.is_some() {
            if msg.attention.playback && !m.paused && m.position > 0. && ui.input(|i| i.focused) {
                self.inbox.saw(ui.ctx(), chat, id);
            }
            m.paint(&p, area, round);
            let click = hit(ui, "movie-toggle", area);
            if self
                .chats
                .get(&chat)
                .is_some_and(|c| post_links::shareable(c, msg, prefs))
                && let Some(duration) = timecodes::playable(msg)
            {
                let now = (m.position as u32).min(duration - 1);
                if let Some(ms) = post_links::copy_menu(&click, now, true) {
                    let doc = m.document;
                    self.copy_post(ui.ctx(), prefs, (chat, id), Some((doc, ms)));
                    return;
                }
            }
            if click.clicked() {
                m.toggle(ui.ctx());
            }
            m.keyboard(ui);
            m.resume_hint(ui, area);
            if msg.expires.is_none() {
                let y = r.top() - 48.5;
                let mini = icon_button(
                    ui,
                    "mini-player",
                    pos2(r.right() - 96., y),
                    Icon::PictureInPicture,
                    "Поверх окон   P",
                    t,
                )
                .clicked()
                    || bar::pressed(ui, Key::P);
                let full = icon_button(
                    ui,
                    "full-player",
                    pos2(r.right() - 51., y),
                    Icon::FullView,
                    "На весь экран   F",
                    t,
                )
                .clicked()
                    || bar::pressed(ui, Key::F)
                    || click.double_clicked();
                if mini {
                    m.requested = Some(stage::Mode::Mini);
                }
                if full {
                    m.requested = Some(stage::Mode::Full);
                }
                if let Some(mode) = m.requested.take() {
                    self.undock(ui.ctx(), mode, round);
                    return;
                }
            }
        } else {
            text(
                &p,
                area.center(),
                Align2::CENTER_CENTER,
                if m.stalled.is_some() {
                    "Буферизация…"
                } else {
                    "Открываем видео…"
                },
                normal(14.),
                Color32::WHITE,
            );
        }
        m.controls(ui, r, t, allow);
        if allow
            && icon_button(
                ui,
                "save-movie",
                pos2(r.right() - 18., r.bottom() - 18.),
                Icon::Download,
                "Сохранить как…",
                t,
            )
            .clicked()
        {
            self.save_dialog(ui.ctx(), chat, id);
        }
    }
}

impl Movie {
    fn advance_ms(d: Duration, rate: u32) -> f64 {
        d.as_secs_f64() * rate as f64 * 10.
    }
    fn paint(&self, p: &Painter, area: Rect, round: bool) {
        let m = self;
        if let Some(texture) = &m.texture {
            if round {
                pictures::round(p, area, texture);
            } else {
                let dim = texture.resolution_vec2();
                let scale = (area.width() / dim.x).min(area.height() / dim.y);
                pictures::picture(
                    p,
                    Rect::from_center_size(area.center(), dim * scale),
                    texture,
                    2,
                    false,
                );
            }
            if m.paused {
                p.circle_filled(area.center(), 28., alpha(Color32::BLACK, 145));
                icon(
                    p,
                    if m.ended { Icon::Refresh } else { Icon::Play },
                    area.center(),
                    27.,
                    Color32::WHITE,
                );
            }
        }
        if m.texture.is_some()
            && (!m.paused || m.clock.is_none())
            && m.stalled
                .is_some_and(|since| since.elapsed() >= Duration::from_millis(190))
        {
            let pill = centered(area.center(), 171., 43.);
            p.rect_filled(pill, 16, alpha(Color32::BLACK, 178));
            text(
                p,
                pill.center(),
                Align2::CENTER_CENTER,
                "Буферизация…",
                bold(14.),
                Color32::WHITE,
            );
        }
    }
    pub(super) fn for_story(
        ctx: &Context,
        key: crate::telegram::StoryKey,
        data: AudioData,
        ms: u32,
        muted: bool,
    ) -> Self {
        Self::preview(ctx, (key.chat, key.id), data, ms, muted)
    }
    pub(super) fn preview(
        ctx: &Context,
        source: (ChatId, MsgId),
        data: AudioData,
        ms: u32,
        muted: bool,
    ) -> Self {
        let mut v = Self::open(source, 0, ms, false);
        v.ticket = None;
        v.data = Some(data);
        v.mute = muted;
        v.seek(ctx, 0);
        v
    }
    pub(super) fn story_frame(
        &mut self,
        ctx: &Context,
        pause: bool,
        mute: bool,
    ) -> Result<(Option<TextureHandle>, f32, bool), String> {
        if self.mute != mute {
            self.mute = mute;
            if let Some(s) = &self.sound {
                s.volume(if mute { 0 } else { self.volume });
            } else {
                self.start_audio(ctx);
            }
        }
        if !self.ended && self.paused != pause {
            self.toggle(ctx);
        }
        self.advance(ctx);
        if !self.error.is_empty() {
            return Err(self.error.clone());
        }
        let fraction = (self.position / self.duration.max(1) as f64).clamp(0., 1.) as f32;
        Ok((self.texture.clone(), fraction, self.ended))
    }
}

#[cfg(test)]
impl Movie {
    pub(super) fn stream_state(&self) -> (bool, bool, bool) {
        (self.stream.is_some(), self.texture.is_some(), self.paused)
    }
}
#[cfg(test)]
#[test]
fn movie_timecode_distinguishes_hours() {
    assert_eq!(mmss(59300), "0:59");
    assert_eq!(mmss(3599999), "59:59");
    assert_eq!(mmss(3601000), "1:00:01");
    assert_eq!(mmss(36_125_010), "10:02:05");
}
