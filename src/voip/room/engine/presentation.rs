//! Separate presentation connection. It has a fresh DTLS identity and its
//! own transport, emits no audio and never touches the input/output devices.
use super::*;
use crate::voip::room::Display;
use std::sync::{
    Arc,
    atomic::{
        AtomicBool,
        Ordering::{AcqRel, Acquire},
    },
};

pub(crate) struct Presentation {
    token: Display,
    thread: thread::JoinHandle<Result<()>>,
}
impl Drop for Presentation {
    fn drop(&mut self) {
        self.token.stop();
        self.thread.thread().unpark();
    }
}
impl Presentation {
    pub fn start(offer: Offer, server: Server, token: Display) -> Result<Self> {
        ensure!(token.active(), "Показ отменён");
        let live = token.clone();
        let thread = thread::Builder::new()
            .name("ayu-presentation".into())
            .stack_size(8 * 1024 * 1024)
            .spawn(move || run(offer, server, &live))?;
        Ok(Self { token, thread })
    }
    pub fn finished(&self) -> bool {
        self.thread.is_finished()
    }
}
type Packet = (Instant, Vec<u8>);
struct Frames {
    rx: queue::Receiver<Packet>,
    sync: Arc<AtomicBool>,
}
fn frames(display: &Display) -> Result<Frames> {
    let source = display.take().context("Окно не выбрано")?;
    let signal = display.clone();
    let (sender, rx) = queue::sync_channel(2);
    let sync = Arc::new(AtomicBool::new(true));
    let flag = sync.clone();
    thread::Builder::new()
        .name("ayu-selected-window".into())
        .stack_size(7 * 1024 * 1024)
        .spawn(move || capture(source, signal, flag, sender))?;
    Ok(Frames { rx, sync })
}
#[cfg(windows)]
fn capture(
    source: crate::video::screen::Target,
    signal: Display,
    force: Arc<AtomicBool>,
    sender: queue::SyncSender<Packet>,
) -> Result<()> {
    use crate::video::screen;
    if !signal.active() {
        return Ok(());
    }
    let mut stream = screen::Stream::open(source)?;
    encode(signal, force, sender, || stream.next())
}
#[cfg(windows)]
fn encode(
    signal: Display,
    force: Arc<AtomicBool>,
    sender: queue::SyncSender<Packet>,
    mut image: impl FnMut() -> Result<crate::video::screen::Sample>,
) -> Result<()> {
    use crate::video::{H264Encoder, screen::Sample};
    let mut codec: Option<([usize; 2], H264Encoder)> = None;
    let mut last = None;
    let mut due = Instant::now();
    let mut last_content = due;
    let mut refresh = due;
    let step = Duration::from_micros(66_667);
    while signal.active() {
        let now = Instant::now();
        if now < due {
            thread::park_timeout((due - now).min(Duration::from_millis(14)));
            continue;
        }
        due = now + step;
        let changed = match image()? {
            Sample::Fresh(pixels) => {
                last = Some(pixels);
                last_content = now;
                true
            }
            Sample::Idle => false,
            Sample::Resize => {
                // Recreate the codec too, even if alignment gives both
                // resolutions the same size. No stale IDR on a resize.
                last = None;
                codec = None;
                last_content = now;
                force.store(true, Release);
                continue;
            }
        };
        if !signal.active() {
            break;
        }
        if last.is_none() {
            ensure!(
                now.duration_since(last_content) < Duration::from_secs(8),
                "Окно не даёт изображение"
            );
            continue;
        }
        if !changed && !force.load(Acquire) && now < refresh {
            continue;
        }
        let frame = last.as_ref().unwrap();
        let size = frame.resolution();
        if codec.as_ref().is_none_or(|(dims, _)| *dims != size) {
            codec = Some((size, H264Encoder::share(size)?));
            force.store(true, Release);
        }
        let key = force.swap(false, AcqRel) || now >= refresh;
        if key {
            refresh = now + Duration::from_secs(2);
        }
        let bytes = codec.as_mut().unwrap().1.frame(frame, key)?;
        if !signal.active() {
            break;
        }
        if let Some(packet) = bytes {
            match sender.try_send((now, packet)) {
                Ok(()) => (),
                Err(queue::TrySendError::Disconnected(_)) => break,
                Err(queue::TrySendError::Full(_)) => force.store(true, Release),
            }
        }
    }
    Ok(())
}
#[cfg(not(windows))]
fn capture(
    _: crate::video::screen::Target,
    _: Display,
    _: Arc<AtomicBool>,
    _: queue::SyncSender<Packet>,
) -> Result<()> {
    anyhow::bail!("Нужна Windows")
}
fn run(offer: Offer, mut server: Server, live: &Display) -> Result<()> {
    let paths = Paths::open(&mut server)?;
    transmit(paths, offer, server, live, frames)
}
fn transmit(
    paths: Paths,
    offer: Offer,
    server: Server,
    live: &Display,
    open: impl Fn(&Display) -> Result<Frames>,
) -> Result<()> {
    let local: Vec<_> = paths.sockets.iter().map(|path| path.local).collect();
    let start = Instant::now();
    let mut peer = Peer::new(start, offer, &server);
    ensure!(peer.can_publish(), "Нет совместимого видеоканала");
    peer.connect(&local, server)?;
    let mut rx: Option<Frames> = None;
    let mut buf = [0u8; 4097];
    let mut next_request = start;
    while live.active() {
        let now = Instant::now();
        ensure!(
            live.streaming() || now.duration_since(start) < Duration::from_secs(24),
            "Нет изображения"
        );
        for path in &paths.sockets {
            for _ in 0..96 {
                let (count, remote) = match path.socket.recv_from(&mut buf) {
                    Ok(pkt) => pkt,
                    Err(e)
                        if matches!(
                            e.kind(),
                            ErrorKind::WouldBlock | ErrorKind::ConnectionReset
                        ) =>
                    {
                        break;
                    }
                    Err(e) => return Err(e.into()),
                };
                if count <= 4096 && paths.allowed.contains(&remote) {
                    peer.input(now, remote, path.local, &buf[..count])?;
                }
            }
        }
        peer.step(now)?;
        if let Some(frames) = &rx {
            match frames.rx.try_recv() {
                Ok((at, bytes)) if live.active() => {
                    let time = (at.duration_since(start).as_micros() * 90 / 1000) as u64;
                    peer.transmit_picture(now, time, bytes)?;
                    live.mark_started();
                }
                Err(queue::TryRecvError::Disconnected) => anyhow::bail!("Окно недоступно"),
                _ => (),
            }
        }
        let mut wait = Duration::from_millis(9);
        for _ in 0..512 {
            if !live.active() {
                return Ok(());
            }
            match peer.output()? {
                OutputEvent::Wait(until) => {
                    wait = wait.min(until.saturating_duration_since(now));
                    break;
                }
                OutputEvent::Packet(tx) => paths.send(tx.source, tx.destination, &tx.contents)?,
                OutputEvent::Ready if rx.is_none() => {
                    if live.active() {
                        rx = Some(open(live)?);
                        peer.camera(true);
                    }
                }
                OutputEvent::Link(false) => anyhow::bail!("Показ экрана прерван"),
                OutputEvent::Keyframe if now >= next_request => {
                    if let Some(frames) = &rx {
                        frames.sync.store(true, Release);
                    }
                    next_request = now + Duration::from_millis(350);
                }
                _ => (),
            }
        }
        thread::park_timeout(wait.max(Duration::from_micros(500)));
    }
    Ok(())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::video::screen::Sample;
    use eframe::egui::{Color32, ColorImage};
    #[test]
    fn old_screen_is_never_resent_when_a_keyframe_is_requested_during_resize() -> Result<()> {
        let ctl = Control::new();
        ctl.permission(true);
        ctl.set_phase(Phase::Live);
        ctl.allow_camera(true);
        ctl.camera_support(true);
        ctl.set_video_support(true);
        assert!(ctl.share(None, false));
        let signal = ctl.display().unwrap();
        let (tx, rx) = queue::sync_channel(6);
        let force = Arc::new(AtomicBool::new(true));
        let mut iteration = 0;
        let mut previous = 0;
        encode(signal.clone(), force.clone(), tx, || {
            iteration += 1;
            Ok(match iteration {
                1..=3 => Sample::Fresh(ColorImage::filled(
                    [1280, 720],
                    Color32::from_rgb(20, 50, 186),
                )),
                4 => {
                    previous = rx.try_iter().count();
                    Sample::Resize
                }
                5 => {
                    force.store(true, Release);
                    Sample::Idle
                }
                6..=8 => {
                    if iteration == 6 {
                        assert!(rx.try_recv().is_err());
                    }
                    Sample::Fresh(ColorImage::filled(
                        [640, 368],
                        Color32::from_rgb(132, 189, 40),
                    ))
                }
                _ => {
                    signal.stop();
                    Sample::Idle
                }
            })
        })?;
        assert!(previous >= 1);
        let (_, packet) = rx.try_recv()?;
        assert!(
            packet
                .windows(4)
                .any(|bytes| bytes[..3] == [0, 0, 1] && bytes[3] & 31 == 5)
        );
        assert!(ctl.display().is_none());
        Ok(())
    }
}
