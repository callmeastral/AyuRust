use super::{
    VoiceControl,
    agreement::Shared,
    media::{Media, MediaOut},
    network::{Endpoint, Network},
    signal::Signal,
};
use crate::sound::live::Live;
use anyhow::{Context, Result, ensure};
use std::{
    sync::{atomic::Ordering::Release, mpsc as queue},
    thread,
    time::{Duration, Instant},
};
use tokio::sync::mpsc;
use zeroize::Zeroizing;

pub(super) enum Update {
    Data(Vec<u8>),
    Ready,
    Muted(bool),
    Lost(bool),
    MicProblem,
    VideoProblem(&'static str),
    Failure(&'static str),
}

pub(super) struct Engine {
    control: VoiceControl,
    input: queue::SyncSender<Vec<u8>>,
    thread: thread::JoinHandle<()>,
}
impl Engine {
    pub fn start(
        shared: Shared,
        outgoing: bool,
        servers: Vec<Endpoint>,
        control: VoiceControl,
        output: mpsc::Sender<Update>,
    ) -> Result<Self> {
        ensure!(control.accepted() && !servers.is_empty(), "Нет маршрута");
        let (input, packets) = queue::sync_channel(96);
        let ctl = control.clone();
        let thread = thread::Builder::new()
            .name("ayu-voice".into())
            .stack_size(12 * 1024 * 1024)
            .spawn(move || {
                let mut worker = Worker {
                    control: ctl,
                    packets,
                    output,
                    signal: Signal::new(shared.key, outgoing),
                    failure: "Не удалось установить связь. Проверьте доступ к UDP",
                    clock: AudioClock::default(),
                };
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    worker.run(servers, outgoing)
                }));
                if !matches!(result, Ok(Ok(()))) && !worker.control.stopped() {
                    let _ = worker.output.try_send(Update::Failure(worker.failure));
                }
            })?;
        Ok(Self {
            control,
            input,
            thread,
        })
    }
    pub fn process(&self, data: Vec<u8>) {
        if (21..=16_384).contains(&data.len()) && self.input.try_send(data).is_ok() {
            self.thread.thread().unpark();
        }
    }
    pub fn finished(&self) -> bool {
        self.thread.is_finished()
    }
}
impl Drop for Engine {
    fn drop(&mut self) {
        self.control.stop();
        self.thread.thread().unpark();
        // Device cleanup may involve a driver wait. Never block the GUI or a Tokio thread.
    }
}
#[derive(Default)]
pub(super) struct AudioClock {
    base: Option<Instant>,
    next: u64,
}
impl AudioClock {
    pub(super) fn next(&mut self, now: Instant) -> u64 {
        let start = *self.base.get_or_insert(now);
        let target = (now.duration_since(start).as_micros() * 48 / 1000) as u64;
        if target > self.next + 5760 {
            self.next = target / 960 * 960
        }
        let n = self.next;
        self.next += 960;
        n
    }
}
struct Worker {
    control: VoiceControl,
    packets: queue::Receiver<Vec<u8>>,
    output: mpsc::Sender<Update>,
    signal: Signal,
    failure: &'static str,
    clock: AudioClock,
}
impl Worker {
    fn emit(&self, e: Update) -> Result<()> {
        self.output.try_send(e).ok().context("Канал звонка закрыт")
    }
    fn send(&mut self, docs: Vec<Zeroizing<Vec<u8>>>, now: Instant) -> Result<()> {
        for doc in docs {
            let wire = self.signal.send(&doc, now)?;
            self.emit(Update::Data(wire))?;
        }
        Ok(())
    }
    fn signal(&mut self, m: &mut Media, now: Instant) -> Result<()> {
        for _ in 0..24 {
            let Ok(wire) = self.packets.try_recv() else {
                break;
            };
            if let Some(packet) = self.signal.receive(&wire) {
                if let Some(ack) = packet.ack {
                    self.emit(Update::Data(ack))?
                }
                for msg in packet.messages {
                    self.send(m.message(&msg)?, now)?;
                }
            }
        }
        for wire in self.signal.resend(now)? {
            self.emit(Update::Data(wire))?;
        }
        Ok(())
    }
    fn capture(
        &mut self,
        live: &mut Live,
        m: &mut Media,
        now: Instant,
        peak: &mut f32,
    ) -> Result<()> {
        live.set_speaker(self.control.speaker())?;
        let muted = self.control.muted();
        m.mute(muted);
        let control = &self.control;
        let mut transport_error = false;
        let result = live.capture(!muted && !m.lost && control.accepted(), |frame, _| {
            if control.accepted()
                && !control.muted()
                && let Err(e) = m.transmit(now, self.clock.next(now), frame)
            {
                transport_error = true;
                return Err(e);
            }
            Ok(())
        });
        if transport_error {
            return result.map(|_| ());
        }
        if let Ok(level) = result {
            *peak = (*peak * 0.94).max(level.sqrt());
            control
                .0
                .level
                .store(if muted { 0 } else { (*peak * 1000.) as u32 }, Release);
        } else {
            control.mute(true);
            m.mute(true);
            live.capture(false, |_, _| Ok(()))?;
            self.emit(Update::MicProblem)?;
        }
        Ok(())
    }
    fn run(&mut self, servers: Vec<Endpoint>, outgoing: bool) -> Result<()> {
        if !self.control.accepted() {
            return Ok(());
        }
        let start = Instant::now();
        let mut net = Network::new(servers, start)?;
        let mut m = Media::with_video(start, outgoing, self.control.video());
        let mut pictures = super::picture::Pictures::new(self.control.clone(), start);
        let mut audio = None;
        let mut lost = None;
        let mut peak = 0f32;
        let mut ready = false;
        while self.control.accepted() && !self.output.is_closed() {
            let now = Instant::now();
            ensure!(
                m.connected || now.duration_since(start) < Duration::from_secs(28),
                "Долгое ожидание"
            );
            if net.advance(&mut m, now)? {
                ready = true;
                self.send(m.begin()?, now)?;
            }
            if ready {
                self.signal(&mut m, now)?;
            }
            m.step(now)?;
            // A DTLS close can precede phoneCallDiscarded, also while
            // muted. Drop both devices before attempting another write.
            ensure!(m.alive(), "Собеседник завершил соединение");
            if m.lost {
                if lost.is_none() {
                    self.emit(Update::Lost(true))?
                }
                let since = *lost.get_or_insert(now);
                ensure!(
                    now.duration_since(since) < Duration::from_secs(12),
                    "Связь прервалась"
                );
            } else if lost.take().is_some() {
                self.emit(Update::Lost(false))?;
            }
            if let Some(live) = audio.as_mut() {
                self.capture(live, &mut m, now, &mut peak)?;
                if let Some(problem) = pictures.step(&mut m) {
                    self.emit(Update::VideoProblem(problem))?;
                }
            } else {
                m.mute(self.control.muted());
            }
            let mut wait = Duration::from_millis(if m.connected { 5 } else { 9 });
            for _ in 0..256 {
                if self.control.stopped() {
                    return Ok(());
                }
                match m.output()? {
                    MediaOut::Wait(until) => {
                        wait = wait.min(until.saturating_duration_since(Instant::now()));
                        break;
                    }
                    MediaOut::Write(tx) => {
                        net.send(&m, tx, now);
                        self.control.0.route.store(net.last_id, Release);
                    }
                    MediaOut::Ready if audio.is_none() => {
                        self.failure = "Не удалось открыть динамики или наушники";
                        audio = Some(Live::open(self.control.speaker())?);
                        self.failure = "Связь с собеседником прервалась";
                        self.emit(Update::Ready)?;
                    }
                    MediaOut::Ready => {}
                    MediaOut::Keyframe => pictures.keyframe(now),
                    MediaOut::RemoteVideo(active, angle) => pictures.remote(active, angle),
                    MediaOut::Picture {
                        frame,
                        key,
                        contiguous,
                    } => {
                        if let Some(problem) =
                            pictures.receive(|| m.refresh(), now, frame, key, contiguous)
                        {
                            self.emit(Update::VideoProblem(problem))?;
                        }
                    }
                    MediaOut::Muted(value) => self.emit(Update::Muted(value))?,
                    MediaOut::Opus(time, frame) => {
                        if let Some(a) = audio.as_mut() {
                            a.play(time, &frame);
                        }
                    }
                }
            }
            thread::park_timeout(wait.max(Duration::from_micros(500)));
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resume_uses_the_elapsed_clock_and_never_reuses_an_rtp_timestamp() {
        let mut clock = AudioClock::default();
        let at = Instant::now();
        assert_eq!(clock.next(at), 0);
        assert_eq!(clock.next(at), 960);
        assert_eq!(clock.next(at + Duration::from_secs(10)), 480000);
        assert_eq!(clock.next(at + Duration::from_secs(10)), 480960);
    }
    #[test]
    fn controls_are_revoked_for_all_holders_after_a_stop() {
        let c = VoiceControl::new(false);
        let local = c.clone();
        assert!(!c.accepted());
        assert!(local.accept());
        assert!(c.accepted());
        assert!(c.same(&local));
        assert!(!c.same(&VoiceControl::default()));
        c.mute(true);
        c.set_speaker(false);
        assert!(local.muted() && !local.speaker());
        local.stop();
        assert!(!c.accepted() && !c.accept() && c.stopped());
    }
}
