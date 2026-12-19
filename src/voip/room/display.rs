//! This token can only be created after selecting and confirming a source.
//! Copies share a single cut-off and can take the selected target just once.
use super::*;
use crate::video::screen::Target;

struct State {
    target: Mutex<Option<Target>>,
    live: AtomicBool,
    ended: AtomicBool,
}
#[derive(Clone)]
pub(crate) struct Display(Arc<State>);
impl Display {
    fn new(target: Option<Target>) -> Self {
        Self(Arc::new(State {
            live: AtomicBool::new(target.is_none()),
            target: Mutex::new(target),
            ended: AtomicBool::new(false),
        }))
    }
    pub fn active(&self) -> bool {
        !self.0.ended.load(Acquire)
    }
    pub fn streaming(&self) -> bool {
        self.active() && self.0.live.load(Acquire)
    }
    pub(super) fn mark_started(&self) {
        self.0.live.store(true, Release);
    }
    pub(super) fn take(&self) -> Option<Target> {
        let mut item = self.0.target.lock().unwrap_or_else(|e| e.into_inner());
        if self.active() { item.take() } else { None }
    }
    pub fn stop(&self) {
        self.0.ended.store(true, Release);
        self.0
            .target
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
    }
}
impl Control {
    pub(crate) fn display(&self) -> Option<Display> {
        let mut active = self
            .shared
            .display
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if active.as_ref().is_some_and(|v| !v.active()) {
            *active = None;
        }
        active.clone()
    }
    pub(crate) fn share(&self, picked: Option<Target>, recording: bool) -> bool {
        let mut active = self
            .shared
            .display
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if !self.can_camera()
            || self.recording() != recording
            || active.as_ref().is_some_and(Display::active)
        {
            return false;
        }
        *active = Some(Display::new(picked));
        true
    }
    pub fn stop_display(&self) {
        if let Some(link) = self
            .shared
            .display
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            link.stop();
        }
    }
}
impl Drop for super::State {
    fn drop(&mut self) {
        if let Some(d) = self
            .display
            .get_mut()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            d.stop();
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sharing_loses_consent_on_role_change_recording_reconnect_and_stop() {
        let c = Control::new();
        assert!(!c.share(None, false));
        c.set_phase(Phase::Live);
        c.permission(true);
        c.set_video_support(true);
        c.camera_support(true);
        c.allow_camera(true);
        assert!(c.share(None, false));
        let target = c.display().unwrap();
        assert!(!c.share(None, false));
        assert!(target.streaming() && !c.wants_camera() && !c.wants_mic());
        c.permission(false);
        assert!(!target.active() && c.display().is_none());
        c.permission(true);
        assert!(c.share(None, false));
        c.observe_recording(2, true);
        assert!(c.display().is_none() && !c.share(None, false));
        assert!(c.share(None, true));
        c.set_phase(Phase::Reconnecting);
        assert!(c.display().is_none());
        c.set_phase(Phase::Live);
        assert!(c.share(None, true));
        c.stop();
        assert!(c.display().is_none());
    }
}
