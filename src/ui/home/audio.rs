use super::*;
use crate::sound::{AudioData, Player, Recorder, VoiceNote};

mod panel;
mod queue;
use queue::{After, Playlist, track_name};

type Source = (ChatId, MsgId);
struct Start {
    source: Source,
    document: i64,
    offset: u32,
}
struct Playing {
    source: Option<Source>,
    document: i64,
    title: String,
    player: Player,
    acknowledged: bool,
}

pub(super) struct Sound {
    recorder: Option<Recorder>,
    levels: VecDeque<f32>,
    last_level: Instant,
    clip: Option<VoiceNote>,
    list: Option<Playlist>,
    listening: Option<(Source, Ticket)>,
    pending_cue: Option<(Ticket, timecodes::Cue)>,
    output: Option<Playing>,
}
impl Default for Sound {
    fn default() -> Self {
        Self {
            recorder: None,
            levels: VecDeque::new(),
            last_level: Instant::now(),
            clip: None,
            list: None,
            listening: None,
            pending_cue: None,
            output: None,
        }
    }
}
impl Sound {
    pub fn silence(&mut self) -> Option<Ticket> {
        self.output = None;
        self.pending_cue = None;
        self.listening.take().map(|v| v.1)
    }
    pub fn has_bar(&self) -> bool {
        self.listening.is_some() || self.output.as_ref().is_some_and(|o| o.source.is_some())
    }

    pub(super) fn reset_clip(&mut self) {
        self.recorder = None;
        self.clip = None;
        self.levels.clear();
        if self.output.as_ref().is_some_and(|v| v.source.is_none()) {
            self.output = None;
        }
    }
    fn is_music(&self) -> bool {
        self.list
            .as_ref()
            .is_some_and(|q| q.kind == FindKind::Music)
    }
    fn speed(&self, prefs: &Prefs) -> u32 {
        match &self.list {
            Some(q) if q.kind == FindKind::Music => prefs.music_speed,
            Some(_) => prefs.voice_speed,
            None => 100,
        }
    }
    fn loop_current(&self) -> bool {
        self.list
            .as_ref()
            .is_some_and(|q| q.after == After::One || q.after == After::All && q.items.len() == 1)
    }
    fn play(
        &mut self,
        ctx: &Context,
        item: Option<Start>,
        title: String,
        ms: u32,
        data: AudioData,
        prefs: &Prefs,
    ) -> anyhow::Result<()> {
        self.output = None;
        let speed = self.speed(prefs);
        let offset = item.as_ref().map_or(0, |s| s.offset);
        let player = if offset > 0 {
            Player::play_at(ctx, data, ms, prefs.player_volume, speed, offset)?
        } else {
            Player::play(ctx, data, ms, prefs.player_volume, speed)?
        };
        self.output = Some(Playing {
            source: item.as_ref().map(|v| v.source),
            document: item.as_ref().map_or(0, |v| v.document),
            title,
            player,
            acknowledged: false,
        });
        Ok(())
    }
    pub(super) fn sample(&self) -> Option<resume::Sample> {
        let playing = self.output.as_ref()?;
        if !playing.player.played() {
            return None;
        }
        Some(resume::Sample {
            source: playing.source?,
            document: playing.document,
            position: playing.player.elapsed(),
            duration: playing.player.duration(),
            paused: playing.player.paused(),
        })
    }
}

fn duration(ms: u32) -> String {
    stamp(ms.div_ceil(1000).saturating_mul(1000))
}
fn stamp(ms: u32) -> String {
    movies::mmss(ms)
}
fn bars(p: &Painter, r: Rect, bytes: &[u8], progress: f32, t: Theme, dim: Color32) {
    let n = (r.width() / 4.).clamp(1., 100.) as usize;
    let count = bytes.len() * 8 / 5;
    let step = r.width() / n as f32;
    for i in 0..n {
        let bit = i * count / n * 5;
        let word = bytes.get(bit / 8).copied().unwrap_or_default() as u16
            | (bytes.get(bit / 8 + 1).copied().unwrap_or_default() as u16) << 8;
        let a = ((word >> (bit % 8)) & 31) as f32 / 31.;
        let height = (r.height() * a).max(3.);
        let fill = if (i as f32) < (n as f32 * progress) {
            t.accent
        } else {
            dim
        };
        p.rect_filled(
            centered(
                pos2(r.left() + (i as f32 + 0.5) * step, r.center().y),
                step.min(4.) * 0.6,
                height,
            ),
            1,
            fill,
        );
    }
}

impl Sound {
    fn player_for(&self, source: Source) -> Option<&Player> {
        self.output
            .as_ref()
            .filter(|p| p.source == Some(source))
            .map(|p| &p.player)
    }
    pub(super) fn scrub(&self, chat: ChatId, id: MsgId, fraction: f32) {
        if let Some(player) = self.player_for((chat, id))
            && player.duration() > 0
        {
            player.seek((player.duration() as f32 * fraction.clamp(0., 1.)) as u32);
        }
    }
    pub(super) fn preview(
        &self,
        p: &Painter,
        r: Rect,
        msg: &Message,
        t: Theme,
        dim: Color32,
    ) -> Option<Rect> {
        let m = &msg.media;
        let source = (msg.chat, msg.id);
        let playing = self.player_for(source);
        let loading = self.listening.is_some_and(|(src, _)| src == source);
        p.rect_filled(r, 10, alpha(t.rail, 75));
        let center = r.left_center() + vec2(28., 0.);
        p.circle_filled(center, 19., t.action);
        let g = if loading {
            Icon::Clock
        } else if playing.is_some_and(|p| !p.paused()) {
            Icon::Pause
        } else {
            Icon::Play
        };
        icon(
            p,
            g,
            center + vec2(if g == Icon::Play { 1. } else { 0. }, 0.),
            17.,
            Color32::WHITE,
        );
        let at = center + vec2(29., -9.);
        let width = (r.width() - 68.).max(8.);
        let mut seek = None;
        if let Some(v) = &m.waveform
            && !v.is_empty()
        {
            let track = xy(at.x, at.y - 11., width, 22.);
            let progress = if let Some(player) = playing.filter(|p| p.duration() > 0) {
                seek = Some(track);
                player.elapsed() as f32 / player.duration() as f32
            } else {
                0.
            };
            bars(p, track, v, progress, t, dim);
        } else {
            line(p, at, width, m.label(), bold(13.), t.text);
        }
        let text = if loading {
            "Загрузка…".to_owned()
        } else if let Some(player) = playing {
            format!(
                "{} / {}",
                stamp(player.elapsed()),
                duration(player.duration())
            )
        } else if let Some(s) = m.seconds {
            format!("{}  ·  {}", stamp(s.saturating_mul(1000)), m.kind.label())
        } else {
            m.size_text()
        };
        line(p, at + vec2(0., 20.), width, text, normal(12.), dim);
        seek
    }
}

impl Desk {
    pub(super) fn audio_tick(&mut self, ctx: &Context, prefs: &Prefs, background: bool) {
        if prefs.streamer && self.audio.list.is_some() {
            self.stop_audio();
        }
        if !matches!(self.sheet, Sheet::Record(_)) {
            self.audio.reset_clip();
        }
        if let Some(rec) = &self.audio.recorder {
            if let Some(result) = rec.poll() {
                self.audio.recorder = None;
                match result {
                    Ok(clip) => self.audio.clip = Some(clip),
                    Err(err) => {
                        self.sheet = Sheet::None;
                        self.notify(err.to_string());
                    }
                }
            } else {
                if self.audio.last_level.elapsed() > Duration::from_millis(48) {
                    self.audio.levels.push_back(rec.meter());
                    self.audio.last_level = Instant::now();
                    if self.audio.levels.len() > 75 {
                        self.audio.levels.pop_front();
                    }
                }
                ctx.request_repaint_after_secs(0.048);
            }
        }
        let mut ack = None;
        let mut ended = false;
        let speed = self.audio.speed(prefs);
        let repeat = self.audio.loop_current();
        if let Some(playing) = &mut self.audio.output {
            playing.player.speed(speed);
            playing.player.volume(prefs.player_volume);
            playing.player.repeat(repeat);
            if !playing.acknowledged && playing.player.played() {
                playing.acknowledged = true;
                ack = playing.source;
            }
            if let Some(result) = playing.player.poll() {
                ended = result.is_ok() && playing.source.is_some();
                self.audio.output = None;
                if let Err(e) = result {
                    self.notify(e.to_string());
                }
            } else if !playing.player.paused() && !background {
                ctx.request_repaint_after_secs(if prefs.animate { 0.045 } else { 0.25 });
            }
        }
        if let Some((chat, id)) = ack
            && self
                .histories
                .get(&chat)
                .and_then(|h| h.get(id))
                .or_else(|| self.audio.playing_track(chat, id))
                .is_some_and(|m| {
                    !m.outgoing && m.media.kind == MediaKind::Voice && m.attention.playback
                })
        {
            self.inbox.saw(ctx, chat, id);
        }
        if ended {
            if let Some(q) = &self.audio.list {
                self.forget_positions(q.chat, Some(&[q.current]));
            }
            self.finish_track(prefs);
        }
        if !self.audio.has_bar()
            && self.audio.list.is_some()
            && !matches!(self.sheet, Sheet::Playlist)
        {
            self.stop_audio();
        }
    }

    pub(super) fn record(&mut self, ctx: &Context, chat: ChatId) {
        if self.in_call() {
            self.notify("Сначала завершите звонок");
            return;
        }
        if !self.check_posting(chat, Limit::Voice, false) {
            return;
        }
        if self
            .pending
            .values()
            .any(|r| matches!(r, Request::SendVoice { .. }))
        {
            self.notify("Дождитесь отправки предыдущего голосового сообщения");
            return;
        }
        self.stop_audio();
        self.audio.reset_clip();
        if self.offline() {
            self.prepare_demo_note(chat);
            return;
        }
        match Recorder::start(ctx) {
            Ok(rec) => {
                self.audio.recorder = Some(rec);
                self.sheet = Sheet::Record(chat);
                ctx.request_repaint_after_secs(0.05);
            }
            Err(_) => self.notify("Не получилось включить микрофон"),
        }
    }

    pub(super) fn audio_cue(&mut self, chat: ChatId, cue: timecodes::Cue, prefs: &Prefs) {
        if let Some(playing) = self
            .audio
            .output
            .as_ref()
            .filter(|p| p.source == Some((chat, cue.id)))
        {
            if playing.document == cue.document {
                playing.player.seek(cue.ms);
                if playing.player.paused() {
                    playing.player.toggle();
                }
                return;
            }
            self.stop_audio();
        }
        self.listen(chat, cue.id, prefs);
        if let Some((source, ticket)) = self.audio.listening
            && source == (chat, cue.id)
        {
            self.audio.pending_cue = Some((ticket, cue));
        }
    }

    pub(super) fn playback_ready(
        &mut self,
        ctx: &Context,
        chat: ChatId,
        id: MsgId,
        ticket: Ticket,
        result: Result<Reply, String>,
        prefs: &Prefs,
    ) {
        if self.audio.listening != Some(((chat, id), ticket)) {
            return;
        }
        self.audio.listening = None;
        let cue = self.audio.pending_cue.take().filter(|(t, _)| *t == ticket);
        let data = match result {
            Ok(Reply::Audio(data)) => data,
            Err(e) => {
                self.notify(e);
                return;
            }
            _ => return,
        };
        let Some(m) = self.available_track(id, prefs).filter(|m| m.chat == chat) else {
            self.stop_audio();
            return;
        };
        let ms = m.media.seconds.unwrap_or_default().saturating_mul(1000);
        let title = track_name(m).to_owned();
        let offset = if let Some((_, cue)) = cue {
            if cue.id != id
                || cue.document != m.media.object_id
                || cue.ms >= ms
                || m.media.spoiler
                || m.expires.is_some()
            {
                self.stop_audio();
                return;
            }
            cue.ms
        } else {
            self.resume_at(m)
        };
        let item = Start {
            source: (chat, id),
            document: m.media.object_id,
            offset,
        };
        if let Err(e) = self.audio.play(ctx, Some(item), title, ms, data, prefs) {
            self.notify(e.to_string());
        } else if offset > 0 {
            self.notify(format!("Продолжаем с {}", stamp(offset)));
        }
    }

    pub(super) fn player_bar(&mut self, ui: &Ui, r: Rect, t: Theme, prefs: &mut Prefs) {
        let p = ui.painter();
        p.rect_filled(r, 0, t.panel);
        p.hline(r.x_range(), r.bottom(), Stroke::new(1., t.border));
        let cy = r.center().y;
        if icon_button(
            ui,
            "stop-sound",
            r.right_center() - vec2(24., 0.),
            Icon::Close,
            "Остановить",
            t,
        )
        .clicked()
        {
            self.stop_audio();
            return;
        }
        let mut right = r.right() - 48.;
        if icon_button(
            ui,
            "playlist",
            pos2(right - 16., cy),
            Icon::Playlist,
            "Очередь воспроизведения",
            t,
        )
        .clicked()
        {
            if let Some(q) = &mut self.audio.list {
                q.focus = true;
            }
            self.sheet = Sheet::Playlist;
            return;
        }
        right -= 42.;
        let skip = r.width() >= 562. && self.audio.list.as_ref().is_some_and(|q| q.items.len() > 1);
        if skip {
            for (x, forward, g, tip) in [
                (24., false, Icon::SkipBack, "Предыдущая запись"),
                (103., true, Icon::SkipForward, "Следующая запись"),
            ] {
                if icon_button(ui, ("skip", forward), pos2(r.left() + x, cy), g, tip, t).clicked()
                    && let Some(id) = self.audio.list.as_ref().and_then(|q| q.neighbor(forward))
                {
                    self.select_track(id, prefs);
                    return;
                }
            }
        }
        let Some(playing) = &self.audio.output else {
            text(
                p,
                r.left_center() + vec2(if skip { 129. } else { 20. }, 0.),
                Align2::LEFT_CENTER,
                "Загрузка аудио…",
                normal(13.),
                t.dim,
            );
            return;
        };
        let player = &playing.player;
        if icon_button(
            ui,
            "play",
            r.left_center() + vec2(if skip { 63. } else { 28. }, 0.),
            if player.paused() {
                Icon::Play
            } else {
                Icon::Pause
            },
            "Воспроизведение или пауза",
            t,
        )
        .clicked()
        {
            player.toggle();
            ui.ctx().request_repaint();
        }
        let x = r.left() + if skip { 129. } else { 53. };
        let speed = xy(right - 48., cy - 14., 48., 28.);
        p.rect_filled(speed, 9, t.selected);
        let s = self.audio.speed(prefs);
        text(
            p,
            speed.center(),
            Align2::CENTER_CENTER,
            format!("{}×", s as f32 / 100.),
            bold(12.),
            t.accent,
        );
        let control = hit(ui, "speed", speed)
            .on_hover_text("Нажмите, чтобы сменить скорость. Правая кнопка открывает список");
        let value = if self.audio.is_music() {
            &mut prefs.music_speed
        } else {
            &mut prefs.voice_speed
        };
        if control.clicked() {
            *value = [75, 100, 125, 150, 175, 200]
                .into_iter()
                .find(|v| *v > s)
                .unwrap_or(75);
        }
        control.context_menu(|ui| {
            for choice in [50, 75, 100, 110, 125, 150, 175, 200] {
                if ui
                    .selectable_label(choice == *value, format!("{}×", choice as f32 / 100.))
                    .clicked()
                {
                    *value = choice;
                    ui.close();
                }
            }
        });
        if *value != s {
            player.speed(*value);
        }
        right -= 62.;
        if r.width() > 462. {
            let volume = icon_button(
                ui,
                "volume",
                pos2(right - 14., cy),
                Icon::Volume,
                "Громкость в AyuRust",
                t,
            );
            Popup::menu(&volume).show(|ui| {
                ui.label("Громкость плеера");
                if ui
                    .add(Slider::new(&mut prefs.player_volume, 0..=100).suffix("%"))
                    .changed()
                {
                    player.volume(prefs.player_volume);
                }
            });
            right -= 42.;
        }
        let title = if prefs.streamer {
            "Аудио"
        } else {
            &playing.title
        };
        let duration = player.duration();
        let clock = if duration == 0 || right - x < 174. {
            stamp(player.elapsed())
        } else {
            format!("{} / {}", stamp(player.elapsed()), self::duration(duration))
        };
        let label = text(
            p,
            pos2(right, cy - 10.),
            Align2::RIGHT_CENTER,
            clock,
            normal(11.5),
            t.soft,
        );
        line(
            p,
            pos2(x, cy - 10.),
            label.left() - x - 5.,
            title,
            bold(13.),
            t.text,
        );
        if let Some((chat, id)) = playing.source
            && let Some(m) = self.histories.get(&chat).and_then(|h| h.get(id))
            && m.media.object_id == playing.document
            && self
                .chats
                .get(&chat)
                .is_some_and(|c| post_links::shareable(c, m, prefs))
            && let Some(limit) = timecodes::playable(m)
        {
            let rect = xy(x, cy - 21., right - x, 20.);
            let bar = hit(ui, "track-title", rect)
                .on_hover_text("К сообщению · правая кнопка для ссылки с текущим временем");
            if bar.clicked() {
                self.follow_message(chat, id);
                return;
            }
            if let Some(ms) = post_links::copy_menu(&bar, player.elapsed().min(limit - 1), false) {
                let doc = playing.document;
                self.copy_post(ui.ctx(), prefs, (chat, id), Some((doc, ms)));
                return;
            }
        }
        let track = xy(x, cy + 6., (right - x).max(10.), 5.);
        let fraction = (player.elapsed() as f32 / duration.max(1) as f32).min(1.);
        p.rect_filled(track, 3, t.surface);
        p.rect_filled(
            xy(x, track.top(), track.width() * fraction, track.height()),
            3,
            t.action,
        );
        p.circle_filled(
            pos2(x + track.width() * fraction, track.center().y),
            4.5,
            t.accent,
        );
        let seek = ui
            .interact(
                track.expand(6.),
                ui.scope_id().with("seek"),
                Sense::click_and_drag(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        if duration > 0
            && (seek.clicked() || seek.drag_stopped())
            && let Some(at) = seek.interact_pointer_pos()
        {
            player.seek((((at.x - x) / track.width()).clamp(0., 1.) * duration as f32) as u32);
        }
    }

    pub(super) fn record_form(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
        chat: ChatId,
    ) {
        let p = ui.painter().clone();
        let x = r.center().x;
        let y = r.top();
        let name = self
            .chats
            .get(&chat)
            .map(|c| self.title(c, prefs))
            .unwrap_or_default();
        line(
            &p,
            r.min + vec2(0., 9.),
            r.width(),
            format!("Получатель · {name}"),
            normal(13.),
            t.soft,
        );
        let bottom = r.bottom() - 43.;
        let pending = self
            .pending
            .values()
            .any(|r| matches!(r, Request::SendVoice { .. }));
        let w = (r.width() - 12.) / 2.;
        if button(
            ui,
            "discard-record",
            xy(r.left(), bottom, w, 42.),
            if pending {
                "Закрыть"
            } else {
                "Отменить"
            },
            false,
            t,
        )
        .clicked()
        {
            self.audio.reset_clip();
            self.sheet = Sheet::None;
            return;
        }
        let main = xy(r.left() + w + 12., bottom, w, 42.);
        if let Some(rec) = &self.audio.recorder {
            let ms = rec.length();
            p.circle_filled(pos2(x - 56., y + 55.), 5., t.red);
            text(
                &p,
                pos2(x, y + 55.),
                Align2::CENTER_CENTER,
                format!("{}.{:01}", stamp(ms), ms / 100 % 10),
                bold(24.),
                t.text,
            );
            let step = (r.width() - 22.) / 75.;
            for (i, &amp) in self.audio.levels.iter().rev().enumerate() {
                let center = pos2(r.right() - 11. - step * i as f32, y + 115.);
                p.rect_filled(centered(center, 3., (amp * 55.).max(3.)), 2, t.accent);
            }
            text(
                &p,
                pos2(x, y + 160.),
                Align2::CENTER_CENTER,
                "После остановки можно прослушать запись",
                normal(13.),
                t.soft,
            );
            if button(
                ui,
                "finish-record",
                main,
                if rec.finishing() {
                    "Обработка…"
                } else {
                    "Остановить"
                },
                true,
                t,
            )
            .clicked()
            {
                rec.finish();
            }
        } else if let Some(note) = self.audio.clip.clone() {
            let playing = self
                .audio
                .output
                .as_ref()
                .filter(|v| v.source.is_none())
                .map(|v| &v.player);
            let ms = playing.map_or(0, Player::elapsed);
            let title = if self.offline() {
                "Демонстрационный звук · микрофон выключен"
            } else {
                "Запись готова"
            };
            line(
                &p,
                r.left_top() + vec2(0., 51.),
                r.width(),
                title,
                bold(14.),
                t.text,
            );
            let rect = xy(r.left(), y + 76., r.width(), 71.);
            p.rect_filled(rect, 14, t.surface);
            let play = icon_button(
                ui,
                "play-clip",
                rect.left_center() + vec2(27., 0.),
                if playing.is_some_and(|p| !p.paused()) {
                    Icon::Pause
                } else {
                    Icon::Play
                },
                "Прослушать",
                t,
            );
            bars(
                &p,
                xy(rect.left() + 55., rect.top() + 13., rect.width() - 75., 27.),
                &note.waveform,
                ms as f32 / note.length_ms.max(1) as f32,
                t,
                t.dim,
            );
            text(
                &p,
                rect.left_bottom() + vec2(55., -17.),
                Align2::LEFT_CENTER,
                format!("{} / {}", stamp(ms), duration(note.length_ms)),
                normal(12.),
                t.soft,
            );
            if play.clicked() {
                if let Some(p) = playing {
                    p.toggle();
                    ui.ctx().request_repaint();
                } else if let Err(e) = self.audio.play(
                    ui.ctx(),
                    None,
                    String::new(),
                    note.length_ms,
                    note.data.clone(),
                    prefs,
                ) {
                    self.notify(e.to_string());
                }
            }
            if !pending
                && button(
                    ui,
                    "send-clip",
                    main,
                    if self.offline() {
                        "В демочат"
                    } else {
                        "Отправить"
                    },
                    true,
                    t,
                )
                .clicked()
            {
                if !self.check_posting(chat, Limit::Voice, true) {
                    return;
                }
                self.audio.output = None;
                self.request(Request::SendVoice {
                    chat,
                    note,
                    reply: self.reply_target(chat),
                    silent: prefs.silent || self.draft.silent,
                });
            } else if pending {
                text(
                    &p,
                    main.center(),
                    Align2::CENTER_CENTER,
                    "Отправка…",
                    normal(14.),
                    t.dim,
                );
            }
        }
    }

    pub(super) fn prepare_demo_note(&mut self, chat: ChatId) {
        if !self.offline() {
            return;
        }
        let tone = std::thread::Builder::new()
            .name("ayu-demo-tone".into())
            .stack_size(10 * 1024 * 1024)
            .spawn(crate::sound::tone)
            .ok()
            .and_then(|h| h.join().ok())
            .and_then(Result::ok);
        if let Some(note) = tone {
            self.audio.clip = Some(note);
            self.sheet = Sheet::Record(chat);
        } else {
            self.notify("Демонстрационный звук недоступен");
        }
    }

    pub(super) fn demo_voice(&mut self, chat: ChatId) {
        self.prepare_demo_note(chat);
        if let Some(note) = self.audio.clip.take() {
            self.sheet = Sheet::None;
            self.request(Request::SendVoice {
                chat,
                note,
                reply: ReplyTarget::default(),
                silent: false,
            });
        }
    }
}
