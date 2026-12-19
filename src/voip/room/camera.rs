//! An explicit camera request and a matching server acknowledgement are
//! required. A delayed reply cannot create a fresh activation token.
use super::*;

#[derive(Default)]
pub(super) struct Publisher {
    state: Mutex<Camera>,
    available: AtomicBool,
    permitted: AtomicBool,
}
#[derive(Default)]
struct Camera {
    token: u64,
    live: Option<VoiceControl>,
}
impl Camera {
    fn set(&mut self, on: bool) {
        if on != (self.token & 1 == 1) {
            self.token = self.token.wrapping_add(1);
        }
        if !on && let Some(old) = self.live.take() {
            old.stop();
        }
    }
}
impl Publisher {
    fn guard(&self) -> std::sync::MutexGuard<'_, Camera> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}
impl Control {
    pub fn camera_support(&self, enabled: bool) {
        self.shared.publisher.available.store(enabled, Release);
        if !enabled {
            self.stop_display();
            self.request_camera(false);
        }
    }
    pub fn allow_camera(&self, allowed: bool) {
        self.shared.publisher.permitted.store(allowed, Release);
        if !allowed {
            self.stop_display();
            self.request_camera(false);
        }
    }
    pub fn can_camera(&self) -> bool {
        self.supports_video()
            && self.can_speak()
            && self.shared.publisher.available.load(Acquire)
            && self.shared.publisher.permitted.load(Acquire)
    }
    pub fn request_camera(&self, on: bool) {
        let mut camera = self.shared.publisher.guard();
        camera.set(on && self.can_camera());
    }
    pub fn camera_intent(&self) -> u64 {
        self.shared.publisher.guard().token
    }
    pub fn wants_camera(&self) -> bool {
        self.camera_intent() & 1 != 0
    }
    pub fn camera(&self) -> Option<VoiceControl> {
        self.shared.publisher.guard().live.clone()
    }
    pub fn confirm_camera(&self, token: u64) {
        let mut camera = self.shared.publisher.guard();
        if token & 1 == 1 && camera.token == token && camera.live.is_none() && self.can_camera() {
            let ctl = VoiceControl::for_call(true, true);
            ctl.accept();
            ctl.set_camera(true);
            camera.live = Some(ctl);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn publishing_requires_consent_and_a_fresh_ack_and_loses_consent_on_reconnect() {
        let ctl = Control::new();
        ctl.permission(true);
        ctl.set_video_support(true);
        ctl.camera_support(true);
        ctl.set_phase(Phase::Live);
        ctl.request_camera(true);
        assert!(!ctl.wants_camera());
        ctl.allow_camera(true);
        assert!(ctl.can_camera() && ctl.camera().is_none());
        ctl.request_camera(true);
        let old = ctl.camera_intent();
        ctl.request_camera(false);
        ctl.request_camera(true);
        ctl.confirm_camera(old);
        assert!(ctl.camera().is_none());
        ctl.confirm_camera(ctl.camera_intent());
        let first = ctl.camera().unwrap();
        assert!(first.camera() && !ctl.speaking());
        ctl.set_phase(Phase::Reconnecting);
        assert!(first.stopped() && !ctl.wants_camera());
        ctl.set_phase(Phase::Live);
        ctl.request_camera(true);
        ctl.confirm_camera(ctl.camera_intent());
        let second = ctl.camera().unwrap();
        ctl.observe_recording(4, true);
        assert!(second.stopped() && !ctl.wants_camera() && !second.same(&first));
        ctl.request_camera(true);
        let pending = ctl.camera_intent();
        ctl.permission(false);
        ctl.permission(true);
        ctl.confirm_camera(pending);
        assert!(ctl.camera().is_none() && !ctl.wants_camera());
    }
}
