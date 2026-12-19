use super::*;
pub(super) mod video;
use crate::telegram::{VoiceCall, VoiceControl, VoiceEvent, VoicePhase as Phase, VoiceRequest};

#[derive(Default)]
pub(super) struct PhoneUi {
    call: Option<VoiceCall>,
    contact: Option<Chat>,
    ready: VoiceControl,
    queued: Option<VoiceRequest>,
    receiving: bool,
    pub(super) proxy: bool,
    alert: bool,
    video: video::View,
}
impl PhoneUi {
    #[cfg(test)]
    pub(super) fn current(&self) -> Option<VoiceCall> {
        self.call.clone()
    }
    fn owns(&self, control: &VoiceControl) -> bool {
        self.call
            .as_ref()
            .is_some_and(|call| call.control.same(control))
    }
}

fn elapsed(at: Instant) -> String {
    let n = at.elapsed().as_secs();
    if n >= 3600 {
        format!("{}:{:02}:{:02}", n / 3600, n % 3600 / 60, n % 60)
    } else {
        format!("{:02}:{:02}", n / 60, n % 60)
    }
}
fn phase(call: &VoiceCall) -> String {
    if call.control.stopped() {
        return "Завершение…".into();
    }
    match call.phase {
        Phase::Incoming => "Входящий звонок",
        Phase::Calling => "Вызов…",
        Phase::Ringing => "Ожидание ответа…",
        Phase::Exchanging => "Проверка ключей…",
        Phase::Connecting => "Подключение…",
        Phase::Reconnecting => "Восстановление связи…",
        Phase::Talking => {
            let mut s = call.started.map(elapsed).unwrap_or_default();
            if call.remote_muted {
                s.push_str("  ·  Собеседник без микрофона")
            }
            return s;
        }
    }
    .to_owned()
}
impl Desk {
    pub(in crate::ui) fn take_voice_alert(
        &mut self,
        ctx: &Context,
        prefs: &Prefs,
        locked: bool,
    ) -> Option<String> {
        if !std::mem::take(&mut self.voice.alert)
            || self.offline()
            || locked
            || self.obscured
            || prefs.streamer
            || !prefs.tray_alerts
            || !prefs.incoming_calls
            || ctx.input(|i| i.focused)
        {
            return None;
        }
        let c = self.voice.call.as_ref()?;
        if c.phase != Phase::Incoming || c.control.stopped() {
            return None;
        }
        Some(if prefs.alert_text {
            self.call_title(c.peer, prefs)
        } else {
            "Откройте AyuRust, чтобы ответить".to_owned()
        })
    }
    pub(super) fn in_call(&self) -> bool {
        self.voice.call.is_some() || self.group_audio()
    }
    pub(super) fn can_dial(&self, c: &Chat, prefs: &Prefs) -> bool {
        c.kind == Kind::User
            && c.id > 0
            && c.id != self.me
            && !c.left
            && !prefs.streamer
            && !self.checking_out
            && !self.obscured
            && !self.voice.proxy
            && !self.group_audio()
    }
    pub(super) fn voice_contact(&mut self, chat: Chat, video: bool, prefs: &Prefs) {
        if !self.can_dial(&chat, prefs) {
            return;
        }
        if !self.in_call() {
            self.voice.contact = Some(chat.clone());
        }
        if video {
            self.open_video_call(chat.id, prefs)
        } else {
            self.open_voice(chat.id, prefs)
        }
    }
    fn voice_peer(&self, peer: ChatId) -> Option<&Chat> {
        self.chats
            .get(&peer)
            .or_else(|| self.voice.contact.as_ref().filter(|c| c.id == peer))
    }
    pub(super) fn open_video_call(&mut self, peer: ChatId, prefs: &Prefs) {
        self.open_voice(peer, prefs);
        if !self.in_call() && matches!(self.sheet,Sheet::Voice(id) if id==peer) {
            self.voice.ready = VoiceControl::for_call(prefs.join_muted, true);
            self.voice.ready.set_camera(true);
        }
    }
    pub(super) fn video_sheet(&self) -> bool {
        self.voice
            .call
            .as_ref()
            .map_or_else(|| self.voice.ready.video(), |v| v.control.video())
    }
    pub(super) fn pause_camera(&mut self) {
        if let Some(c) = &self.voice.call {
            c.control.set_camera(false)
        }
        self.voice.video = Default::default();
    }
    pub(super) fn open_voice(&mut self, peer: ChatId, prefs: &Prefs) {
        if let Some(c) = &self.voice.call {
            self.sheet = Sheet::Voice(c.peer);
            return;
        }
        if !self
            .voice_peer(peer)
            .is_some_and(|c| self.can_dial(c, prefs))
        {
            return;
        }
        self.voice.ready = VoiceControl::new(prefs.join_muted);
        self.sheet = Sheet::Voice(peer);
    }
    pub(super) fn stop_voice(&mut self) {
        self.stop_room_audio();
        self.voice.video = Default::default();
        if let Some(call) = self.voice.call.take() {
            call.control.ignore()
        }
        if let Some(VoiceRequest::Dial { control, .. }) = self.voice.queued.take() {
            control.stop()
        }
        if matches!(self.sheet, Sheet::Voice(_)) {
            self.sheet = Sheet::None
        }
        self.voice.alert = false;
    }
    pub(super) fn voice_sync(&mut self, ctx: &Context, prefs: &Prefs, bridge: Option<&Bridge>) {
        let hidden = self.obscured || self.checking_out || prefs.streamer;
        self.sync_room_audio(ctx, prefs, bridge);
        let receive = !hidden && !self.group_audio() && prefs.incoming_calls;
        if hidden || !self.in_call() && !matches!(self.sheet, Sheet::Voice(_)) {
            self.voice.contact = None;
            self.voice.video = Default::default();
        }
        if hidden {
            self.stop_voice()
        }
        if self.offline() {
            return;
        }
        if self.voice.receiving != receive {
            if bridge.is_some_and(|b| b.send(Command::Voice(VoiceRequest::Incoming(receive)))) {
                self.voice.receiving = receive;
            } else {
                ctx.request_repaint_after_secs(0.08)
            }
        }
        if let Some(req) = self.voice.queued.take()
            && bridge.is_none_or(|b| !b.send(Command::Voice(req)))
        {
            self.stop_voice();
            self.notify("Не удалось начать вызов");
        }
    }
    pub(super) fn voice_event(&mut self, event: VoiceEvent, ctx: &Context, prefs: &Prefs) {
        let hidden = self.obscured || self.checking_out || prefs.streamer;
        match event {
            VoiceEvent::State(call) => {
                if call.control.stopped() {
                    return;
                }
                let fresh = !self.voice.owns(&call.control);
                if hidden
                    || fresh
                        && (call.outgoing
                            || self.in_call()
                            || !prefs.incoming_calls
                            || call.phase != Phase::Incoming)
                {
                    call.control.ignore();
                    return;
                }
                if fresh {
                    call.control.mute(prefs.join_muted);
                    if matches!(self.sheet, Sheet::None) {
                        self.sheet = Sheet::Voice(call.peer);
                    }
                    if !ctx.input(|i| i.focused) {
                        ctx.send_viewport_cmd(ViewportCommand::RequestUserAttention(
                            egui::UserAttentionType::Informational,
                        ));
                        self.voice.alert = true;
                    }
                }
                self.voice.call = Some(call);
            }
            VoiceEvent::VideoProblem(c, message) if self.voice.owns(&c) && !hidden => {
                self.notify(message)
            }
            VoiceEvent::MicProblem(c) if self.voice.owns(&c) && !hidden => {
                self.notify("Нет доступа к микрофону. Звук собеседника доступен");
            }
            VoiceEvent::End(c, message) if self.voice.owns(&c) => {
                self.stop_voice();
                if !hidden {
                    self.notify(message)
                }
            }
            VoiceEvent::Proxy => {
                self.voice.proxy = true;
                if !hidden {
                    self.notify("Вызовы недоступны при SOCKS5")
                }
            }
            _ => {}
        }
    }
    fn dial_voice(&mut self, peer: ChatId, prefs: &Prefs) {
        if self.in_call()
            || !self
                .voice_peer(peer)
                .is_some_and(|c| self.can_dial(c, prefs))
        {
            return;
        }
        if !self.offline() && !self.connected {
            self.notify("Нет связи с Telegram");
            return;
        }
        let control = self.voice.ready.clone();
        if !control.accept() {
            return;
        }
        self.stop_audio();
        self.voice.call = Some(VoiceCall {
            peer,
            outgoing: true,
            control: control.clone(),
            phase: Phase::Calling,
            symbols: None,
            started: None,
            remote_muted: false,
        });
        if self.offline() {
            self.demo_connect(false);
        } else {
            self.voice.queued = Some(VoiceRequest::Dial { peer, control });
        }
    }
    fn answer_voice(&mut self) {
        if matches!(self.sheet, Sheet::Record(_) | Sheet::RecordRound(_)) {
            self.notify("Завершите запись перед ответом");
            return;
        }
        if let Some(call) = self.voice.call.as_mut()
            && call.phase == Phase::Incoming
            && call.control.accept()
        {
            call.phase = Phase::Exchanging;
            self.voice.alert = false;
            self.stop_audio();
            if self.offline() {
                self.demo_connect(false)
            }
        }
    }
    fn hangup_voice(&mut self) {
        if let Some(c) = &self.voice.call {
            c.control.stop()
        }
        self.voice.alert = false;
        if self.offline() || self.voice.queued.is_some() {
            self.stop_voice();
        }
    }
    fn demo_connect(&mut self, preview: bool) {
        if !self.offline() {
            return;
        }
        if let Some(c) = &mut self.voice.call {
            c.phase = Phase::Talking;
            if c.control.video() {
                c.control.peer_camera(true, 0);
            }
            c.started = Some(Instant::now() - Duration::from_secs(if preview { 128 } else { 0 }));
            c.symbols = Some(["🎯", "🌙", "🚲", "🍎"]);
        }
    }
    pub(super) fn demo_call(&mut self, scene: &str, prefs: &Prefs) {
        if !self.offline() {
            return;
        }
        self.select(101);
        let video = scene.starts_with("call-video");
        if video {
            self.open_video_call(101, prefs)
        } else {
            self.open_voice(101, prefs)
        }
        if scene == "voice-confirm" || scene == "call-video-confirm" {
            return;
        }
        let incoming = scene == "voice-incoming" || scene == "call-video-incoming";
        let control = VoiceControl::for_call(scene == "voice-muted", video);
        control.set_camera(video && !incoming && scene != "call-video-off");
        if !incoming {
            control.accept();
        }
        self.voice.call = Some(VoiceCall {
            peer: 101,
            outgoing: !incoming,
            control,
            phase: Phase::Incoming,
            symbols: None,
            started: None,
            remote_muted: false,
        });
        if !incoming {
            self.demo_connect(true)
        }
        if scene == "call-video-off" {
            self.voice
                .call
                .as_ref()
                .unwrap()
                .control
                .peer_camera(false, 0);
        }
        if scene == "voice-bar" || scene == "call-video-bar" {
            self.sheet = Sheet::None;
        }
    }
}

#[derive(Clone, Copy)]
enum Action {
    Camera,
    Mic,
    Speaker,
    Hangup,
    Answer,
}
impl Action {
    fn button(self, ui: &Ui, center: Pos2, c: &VoiceControl, small: bool, t: Theme) -> bool {
        let p = ui.painter();
        let (glyph, label, off, fill, ink) = match self {
            Self::Mic => (
                Icon::Mic,
                if c.muted() {
                    "Включить микрофон"
                } else {
                    "Выключить микрофон"
                },
                c.muted(),
                t.surface,
                t.text,
            ),
            Self::Camera => (
                Icon::VideoCall,
                if c.camera() {
                    "Выключить камеру"
                } else {
                    "Включить камеру"
                },
                !c.camera(),
                mix(t.panel, t.green, 0.15),
                t.green,
            ),
            Self::Speaker => (
                Icon::Volume,
                if c.speaker() {
                    "Выключить звук"
                } else {
                    "Включить звук"
                },
                !c.speaker(),
                t.surface,
                t.text,
            ),
            Self::Hangup => (
                Icon::Hangup,
                "Завершить звонок",
                false,
                Color32::from_rgb(224, 65, 80),
                Color32::WHITE,
            ),
            Self::Answer => (
                Icon::Phone,
                "Принять звонок",
                false,
                Color32::from_rgb(23, 157, 106),
                Color32::WHITE,
            ),
        };
        let d = if small { 33. } else { 58. };
        let response = hit(ui, ("voice-key", glyph), centered(center, d, d)).on_hover_text(label);
        let ink = if off { t.red } else { ink };
        let mut bg = if off { mix(t.panel, ink, 0.14) } else { fill };
        if response.hovered() {
            bg = mix(bg, ink, 0.10)
        }
        let radius = d * 0.5
            - if response.is_pointer_button_down_on() {
                2.
            } else {
                0.
            };
        p.circle_filled(center, radius, bg);
        let size = if small { 18. } else { 25. };
        icon(p, glyph, center, size, ink);
        if off {
            let v = vec2(size * 0.398, size * 0.398);
            p.line_segment([center - v, center + v], Stroke::new(4., bg));
            p.line_segment([center - v, center + v], Stroke::new(1.8, ink));
        }
        if response.clicked() {
            match self {
                Self::Camera => c.set_camera(!c.camera()),
                Self::Mic => c.mute(!c.muted()),
                Self::Speaker => c.set_speaker(!c.speaker()),
                _ => {}
            }
            return true;
        }
        false
    }
}

impl Desk {
    fn call_title(&self, id: ChatId, prefs: &Prefs) -> String {
        self.voice_peer(id)
            .map(|c| self.title(c, prefs))
            .unwrap_or_else(|| format!("Пользователь {id}"))
    }
    pub(super) fn voice_banner(&mut self, ui: &Ui, outer: &mut Rect, t: Theme, prefs: &Prefs) {
        if self.obscured || prefs.streamer || matches!(self.sheet, Sheet::Voice(_)) {
            return;
        }
        let Some(call) = self.voice.call.clone() else {
            return;
        };
        let incoming = call.phase == Phase::Incoming;
        let p = ui.painter();
        let r = xy(outer.left(), outer.top(), outer.width(), 50.);
        outer.min.y = r.bottom();
        let color = if call.phase == Phase::Talking {
            t.green
        } else {
            t.accent
        };
        p.rect_filled(r, 0, mix(t.panel, color, if t.dark { 0.17 } else { 0.10 }));
        p.hline(r.x_range(), r.bottom(), Stroke::new(1., t.border));
        let y = r.center().y;
        let right = r.right() - 30.;
        let c = &call.control;
        let key = if incoming {
            Action::Answer
        } else {
            Action::Mic
        };
        if Action::Hangup.button(ui, pos2(right, y), c, true, t) {
            self.hangup_voice();
            return;
        }
        if key.button(ui, pos2(right - 45., y), c, true, t) && incoming {
            self.answer_voice();
        }
        Action::Speaker.button(ui, pos2(right - 90., y), c, true, t);
        let extra = if c.video() {
            Action::Camera.button(ui, pos2(right - 135., y), c, true, t);
            45.
        } else {
            0.
        };
        let content = Rect::from_min_max(r.min, pos2(right - 116. - extra, r.bottom()));
        let button = hit(ui, "voice-switch", content).on_hover_text("Развернуть звонок");
        if button.hovered() {
            p.rect_filled(content, 0, alpha(color, 16));
        }
        let mark = pos2(content.left() + 26., y);
        icon(
            p,
            if c.video() {
                Icon::VideoCall
            } else {
                Icon::Phone
            },
            mark,
            22.,
            color,
        );
        let x = mark.x + 24.;
        let name = self.call_title(call.peer, prefs);
        let status = phase(&call);
        let w = (content.right() - x - 25.).max(20.);
        line(p, pos2(x, y - 9.), w, name, bold(14.), t.text);
        line(
            p,
            pos2(x, y + 9.),
            w,
            if self.offline() {
                format!("Демо  ·  {status}")
            } else {
                status
            },
            normal(12.2),
            t.soft,
        );
        icon(
            p,
            Icon::Up,
            content.right_center() - vec2(12., 0.),
            18.,
            t.soft,
        );
        if button.clicked() && matches!(self.sheet, Sheet::None) {
            self.sheet = Sheet::Voice(call.peer)
        }
        ui.ctx().request_repaint_after_secs(0.45);
    }
    pub(super) fn voice_panel(&mut self, ui: &Ui, r: Rect, t: Theme, prefs: &Prefs, peer: ChatId) {
        if self.obscured || prefs.streamer {
            self.stop_voice();
            return;
        }
        let p = ui.painter();
        let x = r.center().x;
        let y = r.top();
        let call = self.voice.call.clone();
        if call.as_ref().is_some_and(|v| v.peer != peer) {
            self.sheet = Sheet::None;
            return;
        }
        let ctl = call
            .as_ref()
            .map_or(&self.voice.ready, |c| &c.control)
            .clone();
        if ctl.video() {
            self.video_call_panel(ui, r, t, prefs, peer);
            return;
        }
        let incoming = call.as_ref().is_some_and(|c| c.phase == Phase::Incoming);
        let talking = call.as_ref().is_some_and(|c| c.phase == Phase::Talking);
        let status = call
            .as_ref()
            .map_or_else(|| "Позвонить этому пользователю?".to_owned(), phase);
        let name = self.call_title(peer, prefs);
        let demo = self.offline();
        let color = if talking { t.green } else { t.accent };
        let top = pos2(x, y + 29.);
        let heading = if demo {
            "Аудиозвонок  ·  Демо"
        } else {
            "Аудиозвонок"
        };
        center_text(p, top, r.width() - 108., heading, bold(14.), t.soft);
        let (glyph, tip) = if call.is_some() {
            (Icon::Down, "Свернуть вызов")
        } else {
            (Icon::Close, "Отмена")
        };
        if icon_button(
            ui,
            "call-collapse",
            pos2(r.right() - 29., top.y),
            glyph,
            tip,
            t,
        )
        .clicked()
        {
            self.sheet = Sheet::None;
            return;
        }
        let avatar = pos2(x, y + 119.);
        let peak = if talking && !ctl.muted() {
            ctl.level()
        } else {
            0.
        };
        p.circle_filled(avatar, 63. + peak * 8., mix(t.panel, color, 0.07));
        p.circle_filled(avatar, 55. + peak * 7., mix(t.panel, color, 0.17));
        p.circle_filled(avatar, 49., t.panel);
        if let Some(c) = self
            .chats
            .get(&peer)
            .or_else(|| self.voice.contact.as_ref().filter(|c| c.id == peer))
        {
            self.images.avatar(p, avatar, 90., c, prefs, t);
        } else {
            p.circle_filled(avatar, 45., t.action);
            icon(p, Icon::User, avatar, 46., Color32::WHITE);
        }
        center_text(
            p,
            pos2(x, y + 207.),
            r.width() - 30.,
            name,
            bold(23.),
            t.text,
        );
        let status = &status;
        center_text(
            p,
            pos2(x, y + 236.),
            r.width() - 24.,
            status,
            normal(15.),
            if talking { color } else { t.soft },
        );
        if let Some(symbols) = call.as_ref().and_then(|c| c.symbols) {
            let area = centered(pos2(x, y + 283.), 186., 43.);
            p.rect_filled(area, 15, t.surface);
            for (i, glyph) in symbols.iter().enumerate() {
                center_text(
                    p,
                    pos2(x - 64.5 + 43. * i as f32, area.center().y),
                    42.,
                    *glyph,
                    normal(23.),
                    t.text,
                );
            }
            center_text(
                p,
                pos2(x, y + 324.),
                r.width() - 24.,
                "Сверьте эти эмодзи с собеседником",
                normal(13.),
                t.soft,
            );
        } else {
            let title = if demo {
                "Микрофон и сеть не используются"
            } else {
                "Через серверы Telegram"
            };
            let width = p
                .layout_no_wrap(title.into(), normal(13.5), t.soft)
                .size()
                .x;
            let at = pos2(x - (width + 23.) * 0.5, y + 281.);
            icon(p, Icon::Shield, at + vec2(8., 0.), 17., color);
            text(
                p,
                at + vec2(23., 0.),
                Align2::LEFT_CENTER,
                title,
                normal(13.5),
                t.soft,
            );
            let caption = if demo {
                "Можно попробовать управление звонком"
            } else {
                "Для разговора лучше надеть наушники"
            };
            center_text(
                p,
                pos2(x, y + 306.),
                r.width() - 28.,
                caption,
                normal(13.),
                t.soft,
            );
        }
        let slots: &[(Action, &str)] = if incoming {
            &[
                (Action::Hangup, "Отклонить"),
                (Action::Mic, "Микрофон"),
                (Action::Answer, "Принять"),
            ]
        } else if call.is_some() {
            &[
                (Action::Mic, "Микрофон"),
                (Action::Hangup, "Завершить"),
                (Action::Speaker, "Звук"),
            ]
        } else {
            &[
                (Action::Mic, "Микрофон"),
                (Action::Answer, "Позвонить"),
                (Action::Speaker, "Звук"),
            ]
        };
        let dy = r.bottom() - 82.;
        for (i, &(action, label)) in slots.iter().enumerate() {
            let at = pos2(x + (i as f32 - 1.) * (r.width() * 0.285), dy);
            let clicked = action.button(ui, at, &ctl, false, t);
            center_text(
                p,
                at + vec2(0., 49.),
                r.width() * 0.28,
                label,
                normal(13.),
                t.soft,
            );
            if clicked {
                match action {
                    Action::Answer if incoming => self.answer_voice(),
                    Action::Answer => self.dial_voice(peer, prefs),
                    Action::Hangup => self.hangup_voice(),
                    _ => {}
                }
            }
        }
        if call.is_some() {
            ui.ctx()
                .request_repaint_after_secs(if talking && !ctl.muted() && !demo {
                    1. / 30.
                } else {
                    0.35
                });
        }
    }
}
