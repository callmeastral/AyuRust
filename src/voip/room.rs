//! Audio over the Telegram group-call SFU. Independent of personal call
//! signaling, which negotiates a peer rather than a server.
pub(crate) mod broadcast;
pub(crate) mod comments;
mod watch;
mod wire;
pub use watch::{Track, Watching};

mod camera;
mod display;
pub(crate) use display::Display;
mod engine;
use super::{Acquire, AtomicBool, AtomicU8, Release, VoiceControl};
use crate::model::ChatId;
pub(crate) use engine::{Engine, Feedback, Presentation, Source};
use std::sync::{
    Arc, Mutex, OnceLock,
    atomic::{AtomicU64, Ordering::AcqRel},
};
use std::time::Instant;
pub(crate) use wire::{Offer as RoomOffer, Server};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Connecting,
    Live,
    Reconnecting,
}
#[derive(Default)]
struct State {
    phase: AtomicU8,
    stream_mode: AtomicU8,
    comments: comments::Panel,
    can_speak: AtomicBool,
    request: AtomicU64,
    confirmed: AtomicU64,
    recording: AtomicU64,
    video: watch::Selection,
    publisher: camera::Publisher,
    display: Mutex<Option<Display>>,
    hand: AtomicBool,
    started: OnceLock<Instant>,
    message: Mutex<Option<&'static str>>,
}
#[derive(Clone)]
pub struct Control {
    audio: VoiceControl,
    shared: Arc<State>,
}
impl Control {
    pub fn new() -> Self {
        let audio = VoiceControl::new(true);
        audio.accept();
        Self {
            audio,
            shared: Default::default(),
        }
    }
    pub fn phase(&self) -> Phase {
        match self.shared.phase.load(Acquire) {
            1 => Phase::Live,
            2 => Phase::Reconnecting,
            _ => Phase::Connecting,
        }
    }
    pub fn set_phase(&self, value: Phase) {
        if value == Phase::Live {
            self.shared.started.get_or_init(Instant::now);
        }
        self.shared.phase.store(
            match value {
                Phase::Connecting => 0,
                Phase::Live => 1,
                Phase::Reconnecting => 2,
            },
            Release,
        );
        if value != Phase::Live {
            self.speak(false);
            self.stop_display();
            self.request_camera(false);
            self.unwatch();
        }
    }
    pub fn recording(&self) -> bool {
        self.shared.recording.load(Acquire) & 1 == 1
    }
    pub fn observe_recording(&self, version: i32, recording: bool) {
        let revision = (version.max(0) as u64) << 1;
        let next = revision | u64::from(recording);
        let Ok(previous) = self.shared.recording.try_update(AcqRel, Acquire, |old| {
            (old != next && (old & !1) <= revision).then_some(next)
        }) else {
            return;
        };
        if recording
            && previous & 1 == 0
            && (self.wants_mic() || self.wants_camera() || self.display().is_some())
        {
            self.speak(false);
            self.stop_display();
            self.request_camera(false);
            self.notice("Началась запись. Микрофон, камера и показ экрана отключены");
        }
    }
    pub fn started(&self) -> Option<Instant> {
        self.shared.started.get().copied()
    }
    pub fn speaker(&self) -> bool {
        self.audio.speaker()
    }
    pub fn set_speaker(&self, on: bool) {
        self.audio.set_speaker(on)
    }
    pub fn level(&self) -> f32 {
        self.audio.level()
    }
    pub fn stopped(&self) -> bool {
        self.audio.stopped()
    }
    pub fn stop(&self) {
        self.audio.stop();
        self.panel().clear();
        self.stop_display();
        self.request_camera(false);
        self.unwatch();
        self.speak(false);
        self.audio.mute(true);
        self.audio.set_speaker(false);
    }
    pub fn can_speak(&self) -> bool {
        !self.listening() && self.shared.can_speak.load(Acquire)
    }
    pub fn permission(&self, allowed: bool) {
        self.shared.can_speak.store(allowed, Release);
        if !allowed {
            self.stop_display();
            self.request_camera(false);
            self.speak(false);
        }
    }
    pub fn hand(&self) -> bool {
        self.shared.hand.load(Acquire)
    }
    pub fn raise(&self, on: bool) {
        self.shared.hand.store(on && !self.listening(), Release)
    }
    pub fn intent(&self) -> u64 {
        self.shared.request.load(Acquire)
    }
    pub fn wants_mic(&self) -> bool {
        self.intent() & 1 == 1
    }
    pub fn speaking(&self) -> bool {
        let token = self.intent();
        self.audio.accepted()
            && !self.audio.muted()
            && token & 1 != 0
            && self.shared.confirmed.load(Acquire) == token
            && self.can_speak()
            && self.phase() == Phase::Live
    }
    pub fn speak(&self, on: bool) {
        if on && (self.stopped() || !self.can_speak() || self.phase() != Phase::Live) {
            return;
        }
        if !on {
            self.audio.mute(true);
        }
        let _ = self.shared.request.try_update(AcqRel, Acquire, |v| {
            ((v & 1 == 1) != on).then(|| v.wrapping_add(1))
        });
        if on && (self.stopped() || !self.can_speak() || self.phase() != Phase::Live) {
            self.speak(false);
        }
    }
    pub fn acknowledged(&self, intent: u64) {
        // The RPC can complete after mute, loss of permission, hangup,
        // or another unmute request. Never grant the latter using an old reply.
        if !self.stopped()
            && self.can_speak()
            && self.phase() == Phase::Live
            && intent & 1 == 1
            && self.intent() == intent
        {
            self.shared.confirmed.store(intent, Release);
            self.audio.mute(false);
            if self.intent() != intent || !self.can_speak() || self.stopped() {
                self.audio.mute(true);
            }
        }
    }
    pub fn notice(&self, s: &'static str) {
        *self
            .shared
            .message
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(s);
    }
    pub fn take_notice(&self) -> Option<&'static str> {
        self.shared
            .message
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
    }
}
impl Default for Control {
    fn default() -> Self {
        Self::new()
    }
}
#[derive(Clone)]
pub struct Join {
    pub chat: ChatId,
    pub id: i64,
    pub actor: ChatId,
    pub control: Control,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn starting_a_recording_mutes_the_microphone_even_while_waiting_for_an_ack() {
        let ctl = Control::new();
        ctl.set_phase(Phase::Live);
        ctl.permission(true);
        ctl.speak(true);
        let n = ctl.intent();
        ctl.observe_recording(24, true);
        ctl.acknowledged(n);
        assert!(ctl.recording() && !ctl.wants_mic() && !ctl.speaking());
        assert!(ctl.take_notice().is_some());
        ctl.observe_recording(23, false);
        assert!(ctl.recording());
        ctl.speak(true);
        ctl.acknowledged(ctl.intent());
        ctl.observe_recording(25, true);
        assert!(ctl.speaking());
        ctl.observe_recording(26, false);
        ctl.observe_recording(27, true);
        assert!(!ctl.speaking());
    }
    #[test]
    fn joining_is_silent_and_stale_unmute_cannot_open_a_device() {
        let control = Control::new();
        control.speak(true);
        assert!(!control.wants_mic());
        control.set_phase(Phase::Live);
        control.permission(true);
        assert!(!control.speaking());
        control.speak(true);
        let first = control.intent();
        assert!(!control.speaking());
        control.speak(false);
        control.speak(true);
        control.acknowledged(first);
        assert!(!control.speaking());
        control.acknowledged(control.intent());
        assert!(control.speaking());
        control.set_phase(Phase::Reconnecting);
        assert!(!control.speaking() && !control.wants_mic());
        control.set_phase(Phase::Live);
        control.speak(true);
        let pending = control.intent();
        control.permission(false);
        control.permission(true);
        control.acknowledged(pending);
        assert!(!control.speaking());
        control.stop();
        control.speak(true);
        assert!(!control.speaker() && !control.speaking());
    }
}
