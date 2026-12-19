//! Video runs separately from WebRTC and audio. The UI only takes the most
//! recent frame. Consent belongs to one call and one camera activation.
use super::{VoiceControl, media::Media};
use eframe::egui::ColorImage;
use std::{
    sync::{
        Arc, Mutex,
        atomic::{
            AtomicBool, AtomicU32, AtomicU64,
            Ordering::{AcqRel, Acquire, Release},
        },
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Default)]
struct Frame(Mutex<Option<Arc<ColorImage>>>);
impl Frame {
    fn put(&self, value: ColorImage) {
        if let Ok(mut slot) = self.0.lock() {
            *slot = Some(Arc::new(value));
        }
    }
    fn take(&self) -> Option<Arc<ColorImage>> {
        self.0.try_lock().ok()?.take()
    }
    fn clear(&self) {
        if let Ok(mut slot) = self.0.lock() {
            *slot = None
        }
    }
}
#[derive(Default)]
pub(super) struct State {
    // Even generations are off. Old capture jobs cannot post frames to a
    // new activation, even if the user toggles faster than a network tick.
    epoch: AtomicU64,
    local: Frame,
    remote: Frame,
    showing: AtomicBool,
    rotation: AtomicU32,
}
impl State {
    pub fn clear(&self) {
        self.switch(false);
        self.showing.store(false, Release);
        self.local.clear();
        self.remote.clear()
    }
    fn switch(&self, on: bool) {
        let _ = self.epoch.try_update(AcqRel, Acquire, |epoch| {
            ((epoch & 1 != 0) != on).then_some(epoch.wrapping_add(1))
        });
        if !on {
            self.local.clear()
        }
    }
}
impl VoiceControl {
    pub fn video(&self) -> bool {
        self.0.video
    }
    pub fn camera(&self) -> bool {
        self.video() && !self.stopped() && self.0.pictures.epoch.load(Acquire) & 1 != 0
    }
    pub fn set_camera(&self, on: bool) {
        self.0
            .pictures
            .switch(on && self.video() && !self.stopped())
    }
    pub fn showing(&self) -> bool {
        self.video() && !self.stopped() && self.0.pictures.showing.load(Acquire)
    }
    pub fn rotation(&self) -> u32 {
        self.0.pictures.rotation.load(Acquire)
    }
    pub fn take_preview(&self) -> Option<Arc<ColorImage>> {
        if !self.camera() {
            return None;
        }
        self.0.pictures.local.take()
    }
    pub fn take_remote(&self) -> Option<Arc<ColorImage>> {
        if !self.showing() {
            return None;
        }
        self.0.pictures.remote.take()
    }
    fn permits(&self, epoch: u64) -> bool {
        self.accepted()
            && self.video()
            && epoch & 1 == 1
            && self.0.pictures.epoch.load(Acquire) == epoch
    }
    pub(super) fn broadcast_frame(&self, frame: ColorImage, rotation: u16) {
        if !self.video() || !self.accepted() {
            return;
        }
        self.0.pictures.remote.put(frame);
        self.peer_camera(true, rotation);
        if self.stopped() {
            self.0.pictures.remote.clear();
        }
    }
    pub(crate) fn peer_camera(&self, on: bool, rotation: u16) {
        let s = &self.0.pictures;
        s.rotation.store(rotation as u32, Release);
        s.showing
            .store(on && self.video() && !self.stopped(), Release);
        if !on {
            s.remote.clear()
        }
    }
}
struct CameraJob {
    epoch: u64,
    packets: mpsc::Receiver<(Instant, Vec<u8>)>,
    key: Arc<AtomicBool>,
    stopped: Arc<AtomicBool>,
}
impl Drop for CameraJob {
    fn drop(&mut self) {
        self.stopped.store(true, Release)
    }
}
impl CameraJob {
    #[cfg(windows)]
    fn spawn(
        control: VoiceControl,
        epoch: u64,
        open: impl FnOnce() -> anyhow::Result<crate::video::CallCamera> + Send + 'static,
    ) -> Option<Self> {
        use crate::video::H264Encoder;
        if !control.permits(epoch) {
            return None;
        }
        let (tx, packets) = mpsc::sync_channel(2);
        let key = Arc::new(AtomicBool::new(false));
        let stopped = Arc::new(AtomicBool::new(false));
        let force_key = key.clone();
        let halt = stopped.clone();
        thread::Builder::new()
            .name("ayu-camera-call".into())
            .stack_size(6 * 1024 * 1024)
            .spawn(move || {
                let permitted = || control.permits(epoch) && !halt.load(Acquire);
                if !permitted() {
                    return;
                }
                let mut encoder: Option<([usize; 2], H264Encoder)> = None;
                let Ok(camera) = open() else { return };
                let mut last = Instant::now();
                let mut due = last;
                while permitted() && last.elapsed() < Duration::from_secs(5) {
                    let remaining = due.saturating_duration_since(Instant::now());
                    if !remaining.is_zero() {
                        thread::park_timeout(remaining.min(Duration::from_millis(12)));
                        continue;
                    }
                    let Ok(frame) = camera.next(Duration::from_millis(25)) else {
                        break;
                    };
                    let Some(image) = frame else { continue };
                    let now = Instant::now();
                    last = now;
                    if !permitted() {
                        continue;
                    }
                    let step = Duration::from_nanos(1_000_000_000 / 30);
                    due = if now.duration_since(due) > step {
                        now + step
                    } else {
                        due + step
                    };
                    let force = force_key.swap(false, AcqRel);
                    let Ok(image) = crate::video::camera_frame::fit(image) else {
                        break;
                    };
                    let size = image.resolution();
                    if encoder.as_ref().is_none_or(|(shape, _)| *shape != size) {
                        let Ok(instance) = H264Encoder::new(size) else {
                            break;
                        };
                        encoder = Some((size, instance));
                    }
                    if !permitted() {
                        break;
                    }
                    let Ok(packet) = encoder.as_mut().unwrap().1.frame(&image, force) else {
                        break;
                    };
                    if !permitted() {
                        break;
                    }
                    control.0.pictures.local.put(image);
                    if let Some(packet) = packet {
                        match tx.try_send((now, packet)) {
                            Ok(()) => {}
                            Err(mpsc::TrySendError::Disconnected(_)) => break,
                            Err(mpsc::TrySendError::Full(_)) => force_key.store(true, Release),
                        }
                    }
                }
            })
            .ok()?;
        Some(Self {
            epoch,
            packets,
            key,
            stopped,
        })
    }
    fn start(control: VoiceControl, epoch: u64) -> Option<Self> {
        #[cfg(windows)]
        {
            Self::spawn(control, epoch, crate::video::CallCamera::open)
        }
        #[cfg(not(windows))]
        {
            let _ = (control, epoch);
            None
        }
    }
}

struct DecodeJob {
    tx: mpsc::SyncSender<(Arc<[u8]>, bool)>,
    damaged: Arc<AtomicBool>,
    stopped: Arc<AtomicBool>,
    waiting: bool,
}
impl Drop for DecodeJob {
    fn drop(&mut self) {
        self.stopped.store(true, Release)
    }
}
impl DecodeJob {
    #[cfg(windows)]
    fn start(control: VoiceControl) -> Option<Self> {
        use crate::video::H264Decoder;
        let (tx, rx) = mpsc::sync_channel::<(Arc<[u8]>, bool)>(3);
        let damaged = Arc::new(AtomicBool::new(false));
        let retry = damaged.clone();
        let stopped = Arc::new(AtomicBool::new(false));
        let halt = stopped.clone();
        thread::Builder::new()
            .name("ayu-call-video".into())
            .stack_size(6 * 1024 * 1024)
            .spawn(move || {
                let mut decoder = None;
                let mut failures = 0;
                while let Ok((packet, key)) = rx.recv() {
                    if halt.load(Acquire) || !control.accepted() {
                        break;
                    }
                    if decoder.is_none() {
                        if !key {
                            continue;
                        }
                        let Ok(d) = H264Decoder::new() else { break };
                        decoder = Some(d);
                    }
                    match decoder.as_mut().unwrap().frame(&packet) {
                        Ok(Some(image)) => {
                            failures = 0;
                            if !halt.load(Acquire) && control.showing() {
                                control.0.pictures.remote.put(image);
                            }
                        }
                        Ok(None) => {}
                        Err(_) => {
                            decoder = None;
                            failures += 1;
                            if failures >= 4 {
                                break;
                            }
                            retry.store(true, Release)
                        }
                    }
                }
            })
            .ok()?;
        Some(Self {
            tx,
            damaged,
            stopped,
            waiting: true,
        })
    }
    #[cfg(not(windows))]
    fn start(_: VoiceControl) -> Option<Self> {
        None
    }
}
pub(super) trait Uplink {
    fn lost(&self) -> bool;
    fn connected(&self) -> bool;
    fn camera(&mut self, on: bool);
    fn supports_video(&mut self) -> bool;
    fn transmit_picture(&mut self, at: Instant, stamp: u64, data: Vec<u8>) -> anyhow::Result<()>;
}
impl Uplink for Media {
    fn lost(&self) -> bool {
        self.lost
    }
    fn connected(&self) -> bool {
        self.connected
    }
    fn camera(&mut self, on: bool) {
        self.camera(on)
    }
    fn supports_video(&mut self) -> bool {
        self.supports_video()
    }
    fn transmit_picture(&mut self, at: Instant, stamp: u64, data: Vec<u8>) -> anyhow::Result<()> {
        self.transmit_picture(at, stamp, data)
    }
}
pub(super) struct Pictures {
    control: VoiceControl,
    start: Instant,
    last_pli: Option<Instant>,
    last_local: Option<Instant>,
    capture: Option<CameraJob>,
    decoder: Option<DecodeJob>,
    disabled: bool,
    signaled: Option<bool>,
}
impl Pictures {
    pub fn new(control: VoiceControl, start: Instant) -> Self {
        Self {
            control,
            start,
            last_pli: None,
            last_local: None,
            capture: None,
            decoder: None,
            disabled: false,
            signaled: None,
        }
    }
    pub fn remote(&mut self, show: bool, angle: u16) {
        if !self.control.video() {
            return;
        }
        self.signaled = Some(show);
        if !show {
            self.decoder = None
        }
        self.control.peer_camera(show, angle);
    }
    pub fn keyframe(&mut self, now: Instant) {
        if let Some(c) = &self.capture
            && self
                .last_local
                .is_none_or(|t| now.duration_since(t) > Duration::from_millis(300))
        {
            c.key.store(true, Release);
            self.last_local = Some(now);
        }
    }
    pub fn receive(
        &mut self,
        refresh: impl FnOnce(),
        now: Instant,
        data: Arc<[u8]>,
        key: bool,
        contiguous: bool,
    ) -> Option<&'static str> {
        if self.disabled
            || !self.control.video()
            || !self.control.accepted()
            || self.signaled == Some(false)
        {
            return None;
        }
        if self.signaled.is_none() {
            self.control.peer_camera(true, 0)
        }
        if self.decoder.is_none() {
            self.decoder = DecodeJob::start(self.control.clone());
        }
        if let Some(job) = &mut self.decoder {
            if !contiguous || job.damaged.swap(false, AcqRel) {
                job.waiting = true
            }
            if key {
                job.waiting = false
            }
            if !job.waiting {
                match job.tx.try_send((data, key)) {
                    Ok(()) => return None,
                    Err(mpsc::TrySendError::Full(_)) => job.waiting = true,
                    Err(mpsc::TrySendError::Disconnected(_)) => self.disabled = true,
                }
            }
        } else {
            self.disabled = true
        }
        if self.disabled {
            self.decoder = None;
            self.control.peer_camera(false, 0);
            return Some("Не удалось показать видео. Разговор продолжается");
        }
        if self
            .last_pli
            .is_none_or(|t| now.duration_since(t) > Duration::from_millis(700))
        {
            refresh();
            self.last_pli = Some(now)
        }
        None
    }
    fn disable(&mut self, m: &mut impl Uplink) {
        self.capture = None;
        self.control.set_camera(false);
        m.camera(false);
    }
    pub fn step(&mut self, m: &mut impl Uplink) -> Option<&'static str> {
        if !self.control.video() {
            return None;
        }
        let epoch = self.control.0.pictures.epoch.load(Acquire);
        if self.capture.as_ref().is_some_and(|c| c.epoch != epoch)
            || m.lost()
            || !self.control.accepted()
        {
            self.capture = None;
            m.camera(false);
        }
        if m.lost() || !m.connected() || !self.control.permits(epoch) {
            return None;
        }
        if self.capture.is_none() {
            if !m.supports_video() {
                self.disable(m);
                return Some("Нет совместимого видеоканала. Доступен звук");
            }
            self.capture = CameraJob::start(self.control.clone(), epoch);
        }
        if let Some(c) = &self.capture {
            match c.packets.try_recv() {
                Ok((at, packet)) if self.control.permits(epoch) => {
                    m.camera(true);
                    let stamp = (at.duration_since(self.start).as_micros() * 90 / 1000) as u64;
                    if m.transmit_picture(at, stamp, packet).is_err() {
                        self.disable(m);
                        return Some("Не получилось отправить изображение");
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.disable(m);
                    return Some("Камера недоступна. Проверьте разрешения Windows");
                }
                _ => {}
            }
        } else {
            self.disable(m);
            return Some("Не удалось запустить камеру");
        }
        None
    }
}
impl Drop for Pictures {
    fn drop(&mut self) {
        self.control.0.pictures.clear()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn remote_cannot_enable_camera_and_stale_capture_cannot_resume() {
        let audio = VoiceControl::default();
        audio.accept();
        audio.set_camera(true);
        assert!(!audio.camera() && !audio.video());
        let c = VoiceControl::for_call(true, true);
        c.peer_camera(true, 90);
        assert!(c.showing() && !c.camera());
        assert_eq!(c.rotation(), 90);
        c.set_camera(true);
        let first = c.0.pictures.epoch.load(Acquire);
        assert!(!c.permits(first));
        c.accept();
        assert!(c.permits(first));
        c.set_camera(false);
        c.set_camera(true);
        assert!(!c.permits(first));
        let second = c.0.pictures.epoch.load(Acquire);
        assert!(c.permits(second));
        c.stop();
        c.set_camera(true);
        assert!(!c.camera() && !c.showing() && !c.permits(second));
    }

    #[cfg(windows)]
    #[test]
    fn internal_movie_goes_through_the_real_capture_and_decode_workers_without_hardware() {
        let local = VoiceControl::for_call(false, true);
        let peer = VoiceControl::for_call(false, true);
        local.set_camera(true);
        let epoch = local.0.pictures.epoch.load(Acquire);
        assert!(
            CameraJob::spawn(local.clone(), epoch, || panic!("capture before acceptance"))
                .is_none()
        );
        local.accept();
        peer.accept();
        peer.peer_camera(true, 0);
        let source =
            CameraJob::spawn(local.clone(), epoch, crate::video::CallCamera::fixture).unwrap();
        let decoder = DecodeJob::start(peer.clone()).unwrap();
        let (_, frame) = source.packets.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(
            frame
                .windows(4)
                .any(|n| n[..3] == [0, 0, 1] && n[3] & 31 == 5)
        );
        let preview = local.take_preview().unwrap();
        assert_eq!(preview.resolution(), [512, 512]);
        decoder.tx.send((frame.into(), true)).unwrap();
        // A decoder may keep a reference frame until it has the next one.
        // Drive the same continuous source and cadence as a connected call.
        for _ in 0..4 {
            let (_, next) = source.packets.recv_timeout(Duration::from_secs(2)).unwrap();
            decoder.tx.send((next.into(), false)).unwrap();
        }
        let deadline = Instant::now() + Duration::from_secs(3);
        let image = loop {
            if let Some(img) = peer.take_remote() {
                break img;
            }
            assert!(Instant::now() < deadline);
            thread::park_timeout(Duration::from_millis(5));
        };
        assert_eq!(image.resolution(), [512, 512]);
        assert!(image[(200, 130)].r() > 85);
        local.set_camera(false);
        drop(source);
        local.stop();
        peer.stop();
        assert!(local.take_preview().is_none() && peer.take_remote().is_none());
    }
}
