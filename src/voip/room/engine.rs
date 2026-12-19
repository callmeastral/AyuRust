use super::{
    Control, Phase, Server,
    wire::{Offer, OutputEvent, Peer},
};
use crate::{
    sound::live::{GroupMix, Live},
    voip::{
        VoiceControl,
        engine::AudioClock,
        picture::{Pictures, Uplink},
    },
};
use anyhow::{Context, Result, ensure};
use std::{
    collections::{HashMap, HashSet},
    io::ErrorKind,
    net::{SocketAddr, UdpSocket},
    sync::{atomic::Ordering::Release, mpsc as queue},
    thread,
    time::{Duration, Instant},
};
use tokio::sync::mpsc;
mod presentation;
pub(crate) use presentation::Presentation;
use zeroize::Zeroizing;

#[derive(Clone, Copy)]
pub(crate) struct Source {
    pub id: i32,
    pub enabled: bool,
    pub gain: f32,
}
pub(crate) enum Feedback {
    Ready,
    Link(bool),
    Missing(i32),
    MicProblem,
}
struct Path {
    local: SocketAddr,
    socket: UdpSocket,
}
impl Path {
    fn for_route(remote: SocketAddr) -> Result<Self> {
        ensure!(
            crate::voip::media::public(remote),
            "Неверный адрес голосового сервера"
        );
        let probe = UdpSocket::bind(if remote.is_ipv4() {
            "0.0.0.0:0"
        } else {
            "[::]:0"
        })?;
        probe.connect(remote)?;
        let socket = UdpSocket::bind(SocketAddr::new(probe.local_addr()?.ip(), 0))?;
        socket.set_nonblocking(true)?;
        Ok(Self {
            local: socket.local_addr()?,
            socket,
        })
    }
}
struct Paths {
    sockets: Vec<Path>,
    allowed: HashSet<SocketAddr>,
}
impl Paths {
    fn open(server: &mut Server) -> Result<Self> {
        let mut sockets: Vec<Path> = vec![];
        server.routes.retain(|remote| {
            if sockets
                .iter()
                .any(|p| p.local.is_ipv4() == remote.is_ipv4())
            {
                return true;
            }
            if let Ok(path) = Path::for_route(*remote) {
                sockets.push(path);
                true
            } else {
                false
            }
        });
        ensure!(!sockets.is_empty(), "Нет маршрута к голосовому серверу");
        Ok(Self {
            sockets,
            allowed: server.routes.iter().copied().collect(),
        })
    }
    fn send(&self, from: SocketAddr, to: SocketAddr, data: &[u8]) -> Result<()> {
        ensure!(self.allowed.contains(&to), "Сменился адрес сервера");
        let p = self
            .sockets
            .iter()
            .find(|p| p.local == from)
            .context("Сменился сетевой интерфейс")?;
        match p.socket.send_to(data, to) {
            Ok(_) => Ok(()),
            Err(e) if e.kind() == ErrorKind::WouldBlock => Ok(()),
            Err(e) => Err(e.into()),
        }
    }
}
pub(crate) struct Engine {
    sender: queue::SyncSender<Source>,
    pub rx: mpsc::Receiver<Feedback>,
    handle: thread::JoinHandle<Result<()>>,
}
impl Engine {
    pub fn prepare(camera: bool) -> Result<(Offer, Zeroizing<String>)> {
        let peer = Offer::new(camera)?;
        let payload = peer.offer()?;
        Ok((peer, payload))
    }
    pub fn start(
        offer: Offer,
        mut server: Server,
        control: Control,
        sources: Vec<Source>,
    ) -> Result<Self> {
        let (feedback, rx) = mpsc::channel(64);
        let (sender, input) = queue::sync_channel(1024);
        let handle = thread::Builder::new()
            .name("ayu-room-audio".into())
            .stack_size(12 * 1024 * 1024)
            .spawn(move || {
                let paths = Paths::open(&mut server)?;
                let mut peer = Peer::new(Instant::now(), offer, &server);
                let local: Vec<_> = paths.sockets.iter().map(|p| p.local).collect();
                peer.connect(&local, server)?;
                control.set_video_support(peer.video_enabled());
                control.camera_support(peer.can_publish());
                let mut worker = Worker {
                    control,
                    media: peer,
                    paths,
                    feedback,
                    input,
                    gain: Default::default(),
                    mix: Default::default(),
                    clock: Default::default(),
                    discovery: Default::default(),
                    discovery_after: Instant::now(),
                };
                for s in sources {
                    worker.source(s);
                }
                worker.run()
            })?;
        Ok(Self { rx, sender, handle })
    }
    pub fn source(&self, data: Source) -> bool {
        let sent = self.sender.try_send(data).is_ok();
        if sent {
            self.handle.thread().unpark();
        }
        sent
    }
}
impl Drop for Engine {
    fn drop(&mut self) {
        self.rx.close();
        self.handle.thread().unpark();
    }
}
struct Worker {
    control: Control,
    media: Peer,
    paths: Paths,
    feedback: mpsc::Sender<Feedback>,
    input: queue::Receiver<Source>,
    gain: HashMap<i32, f32>,
    mix: GroupMix,
    clock: AudioClock,
    discovery: HashSet<i32>,
    discovery_after: Instant,
}
impl Worker {
    fn source(&mut self, s: Source) {
        if s.id == 0 || s.id == self.media.source {
            return;
        }
        if !s.enabled || s.gain <= 0. {
            self.gain.remove(&s.id);
            self.media.speaker(s.id, false);
            self.mix.remove(s.id);
        } else if self.gain.len() < 192 || self.gain.contains_key(&s.id) {
            self.gain.insert(s.id, s.gain);
            self.media.speaker(s.id, true);
        }
    }
    fn emit(&self, v: Feedback) -> Result<()> {
        self.feedback
            .try_send(v)
            .map_err(|_| anyhow::anyhow!("Обработка видеочата прервана"))
    }
    fn receive(&mut self, now: Instant) -> Result<()> {
        let mut buf = [0; 4097];
        if now >= self.discovery_after {
            self.discovery_after = now + Duration::from_secs(5);
            self.discovery.clear();
        }
        for path in &self.paths.sockets {
            for _ in 0..96 {
                let (len, remote) = match path.socket.recv_from(&mut buf) {
                    Ok(v) => v,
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
                if len > 4096 || !self.paths.allowed.contains(&remote) {
                    continue;
                }
                // A source outside the first page is looked up through Telegram.
                // The header alone can never create a decoder or authorize audio.
                if self.media.connected
                    && len >= 22
                    && buf[0] >> 6 == 2
                    && buf[1] & 127 == 111
                    && self.discovery.len() < 12
                {
                    let s = i32::from_be_bytes([buf[8], buf[9], buf[10], buf[11]]);
                    if s != 0
                        && s != self.media.source
                        && !self.gain.contains_key(&s)
                        && self.discovery.insert(s)
                    {
                        let _ = self.feedback.try_send(Feedback::Missing(s));
                    }
                }
                self.media.input(now, remote, path.local, &buf[..len])?;
            }
        }
        Ok(())
    }
}

impl Worker {
    fn capture(&mut self, live: &mut Live, now: Instant, peak: &mut f32) -> Result<()> {
        let ctl = &self.control;
        let mut failure = false;
        let result = live.capture(ctl.speaking() && !self.media.lost, |data, level| {
            if ctl.speaking()
                && !self.feedback.is_closed()
                && let Err(err) = self.media.send(now, self.clock.next(now), data, level)
            {
                failure = true;
                return Err(err);
            }
            Ok(())
        });
        if failure {
            return result.map(|_| ());
        }
        if let Ok(level) = result {
            *peak = (*peak * 0.94).max(level.sqrt());
            ctl.audio.0.level.store(
                if ctl.speaking() {
                    (*peak * 1000.) as u32
                } else {
                    0
                },
                Release,
            );
        } else {
            ctl.speak(false);
            live.capture(false, |_, _| Ok(()))?;
            self.emit(Feedback::MicProblem)?;
        }
        Ok(())
    }
    fn run(&mut self) -> Result<()> {
        let start = Instant::now();
        let mut sound: Option<Live> = None;
        let mut receivers = super::watch::Receivers::default();
        let mut broadcast: Option<(VoiceControl, Pictures)> = None;
        let mut peak = 0.;
        while !self.control.stopped() && !self.feedback.is_closed() {
            let now = Instant::now();
            ensure!(
                self.media.connected || now.duration_since(start) < Duration::from_secs(25),
                "Видеочат не отвечает"
            );
            for _ in 0..160 {
                let Ok(s) = self.input.try_recv() else { break };
                self.source(s);
            }
            receivers.sync(&self.control, now, &mut self.media);
            self.receive(now)?;
            self.media.step(now)?;
            let current = self.control.camera();
            if broadcast
                .as_ref()
                .is_some_and(|(old, _)| current.as_ref().is_none_or(|n| !n.same(old)))
            {
                self.media.camera(false);
                broadcast = None;
            }
            if let Some(v) = current {
                let (_, session) =
                    broadcast.get_or_insert_with(|| (v.clone(), Pictures::new(v, start)));
                if let Some(problem) = session.step(&mut self.media) {
                    self.control.request_camera(false);
                    self.control.notice(problem);
                }
            }
            if let Some(live) = sound.as_mut() {
                live.set_speaker(self.control.speaker())?;
                self.capture(live, now, &mut peak)?;
            }
            let mut wait = Duration::from_millis(if self.media.connected { 5 } else { 10 });
            for _ in 0..512 {
                if self.control.stopped() || self.feedback.is_closed() {
                    return Ok(());
                }
                match self.media.output()? {
                    OutputEvent::Wait(deadline) => {
                        wait = wait.min(deadline.saturating_duration_since(now));
                        break;
                    }
                    OutputEvent::Packet(tx) => {
                        self.paths.send(tx.source, tx.destination, &tx.contents)?
                    }
                    OutputEvent::Ready => {
                        if sound.is_none() {
                            sound = Some(Live::open(self.control.speaker())?);
                        }
                        self.emit(Feedback::Ready)?;
                    }
                    OutputEvent::Link(up) => {
                        if !up {
                            self.control.set_phase(Phase::Reconnecting);
                            self.mix.clear();
                        }
                        self.emit(Feedback::Link(up))?;
                    }
                    OutputEvent::Keyframe => {
                        if let Some((_, v)) = &mut broadcast {
                            v.keyframe(now);
                        }
                    }
                    OutputEvent::Picture(frame) => {
                        receivers.frame(&self.control, now, &mut self.media, frame)
                    }
                    OutputEvent::Voice(id, time, bytes) => {
                        if self.control.speaker()
                            && let Some(gain) = self.gain.get(&id)
                        {
                            self.mix.receive(now, id, time, &bytes, *gain);
                        }
                    }
                }
            }
            if let Some(live) = sound.as_mut() {
                live.play_group(&mut self.mix, now)?;
            }
            thread::park_timeout(wait.max(Duration::from_micros(500)));
        }
        Ok(())
    }
}
