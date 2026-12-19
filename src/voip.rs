//! Independent Rust media transport for personal calls.
mod agreement;

mod signal;

mod verification;

mod media;

mod relay;

mod reflector;

mod network;
pub(crate) mod room;

mod engine;
mod picture;
use crate::model::ChatId;
use std::sync::{
    Arc,
    atomic::{
        AtomicBool, AtomicI64, AtomicU8, AtomicU32,
        Ordering::{Acquire, Release},
    },
};
use std::time::Instant;

/// Shared cut-off. Neither a full network queue nor a slow signaling RPC
/// can keep the microphone enabled after a local hangup or passcode lock.
#[derive(Default)]
struct Switches {
    video: bool,
    pictures: picture::State,
    ignored: AtomicBool,
    decision: AtomicU8,
    muted: AtomicBool,
    silent: AtomicBool,
    level: AtomicU32,
    route: AtomicI64,
}

#[derive(Clone, Default)]
pub struct VoiceControl(Arc<Switches>);
impl VoiceControl {
    pub fn new(muted: bool) -> Self {
        Self::for_call(muted, false)
    }
    pub fn for_call(muted: bool, video: bool) -> Self {
        let c = Self(Arc::new(Switches {
            video,
            ..Default::default()
        }));
        c.mute(muted);
        c
    }
    pub fn accept(&self) -> bool {
        self.0
            .decision
            .compare_exchange(0, 1, std::sync::atomic::Ordering::AcqRel, Acquire)
            .is_ok()
    }
    pub fn ignore(&self) {
        self.0.ignored.store(true, Release);
        self.stop()
    }
    pub fn stop(&self) {
        self.0.decision.store(2, Release);
        self.0.pictures.clear();
        self.0.level.store(0, Release)
    }
    pub fn stopped(&self) -> bool {
        self.0.decision.load(Acquire) == 2
    }
    pub fn accepted(&self) -> bool {
        self.0.decision.load(Acquire) == 1
    }
    pub fn muted(&self) -> bool {
        self.0.muted.load(Acquire)
    }
    pub fn mute(&self, mute: bool) {
        self.0.muted.store(mute, Release);
        if mute {
            self.0.level.store(0, Release)
        }
    }
    pub fn speaker(&self) -> bool {
        !self.0.silent.load(Acquire)
    }
    pub fn set_speaker(&self, on: bool) {
        self.0.silent.store(!on, Release)
    }
    pub fn level(&self) -> f32 {
        self.0.level.load(Acquire) as f32 / 1000.
    }
    pub fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone)]
pub enum VoiceRequest {
    Incoming(bool),
    Dial { peer: ChatId, control: VoiceControl },
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum VoicePhase {
    Incoming,
    Calling,
    Ringing,
    Exchanging,
    Connecting,
    Talking,
    Reconnecting,
}
#[derive(Clone)]
pub struct VoiceCall {
    pub peer: ChatId,
    pub outgoing: bool,
    pub phase: VoicePhase,
    pub control: VoiceControl,
    pub symbols: Option<[&'static str; 4]>,
    pub started: Option<Instant>,
    pub remote_muted: bool,
}
pub enum VoiceEvent {
    State(VoiceCall),
    End(VoiceControl, &'static str),
    MicProblem(VoiceControl),
    VideoProblem(VoiceControl, &'static str),
    Proxy,
}

mod phone;
pub(crate) use phone::Phone;
