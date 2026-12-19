//! One playing and one prepared second. Receive-only audio never calls
//! capture. A blocked network request cannot keep a stopped stream audible.
use super::{
    Control, Segment,
    audio::{BLOCK, Playout},
    pictures::Screens,
};
use crate::sound::live::Live;
use anyhow::{Result, ensure};
use std::{
    sync::{
        Arc,
        atomic::{
            AtomicBool,
            Ordering::{Acquire, Release},
        },
    },
    thread,
    time::{Duration, Instant},
};
use tokio::sync::mpsc;

pub(crate) struct Player {
    queue: mpsc::Sender<Segment>,
    stop: Arc<AtomicBool>,
    worker: thread::JoinHandle<()>,
}
impl Player {
    pub(crate) fn start(ctl: Control) -> Result<Self> {
        Self::open(ctl, Live::open)
    }
    fn open<S: Output>(
        ctl: Control,
        open: impl FnOnce(bool) -> Result<S> + Send + 'static,
    ) -> Result<Self> {
        let (queue, rx) = mpsc::channel(1);
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let worker = thread::Builder::new()
            .name("ayu-broadcast-audio".into())
            .stack_size(6 * 1024 * 1024)
            .spawn(move || {
                if play(&ctl, &stopped, rx, open).is_err()
                    && !stopped.load(Acquire)
                    && !ctl.stopped()
                {
                    ctl.notice("Звук эфира недоступен. Проверьте динамики");
                    ctl.stop();
                }
                stopped.store(true, Release);
            })?;
        Ok(Self {
            queue,
            stop,
            worker,
        })
    }
    pub(crate) async fn enqueue(&self, part: Segment) -> Result<()> {
        ensure!(!self.stop.load(Acquire), "Просмотр эфира остановлен");
        self.queue
            .send(part)
            .await
            .map_err(|_| anyhow::anyhow!("Эфир остановлен"))?;
        self.worker.thread().unpark();
        Ok(())
    }
    // No periodic wakeups while the next second is already buffered.
    // There is only one producer and it owns the player.
    pub(crate) async fn writable(&self) -> Result<()> {
        let permit = self
            .queue
            .reserve()
            .await
            .map_err(|_| anyhow::anyhow!("Эфир остановлен"))?;
        drop(permit);
        ensure!(!self.ended(), "Просмотр эфира остановлен");
        Ok(())
    }
    #[cfg(test)]
    pub(crate) fn ready(&self) -> bool {
        self.queue.capacity() > 0 && !self.stop.load(Acquire)
    }
    pub(crate) fn ended(&self) -> bool {
        self.worker.is_finished() || self.stop.load(Acquire)
    }
}
impl Drop for Player {
    fn drop(&mut self) {
        self.stop.store(true, Release);
        self.worker.thread().unpark();
    }
}
trait Output {
    fn send(&mut self, block: &[f32], enabled: bool) -> Result<()>;
}
impl Output for Live {
    fn send(&mut self, block: &[f32], enabled: bool) -> Result<()> {
        self.play_pcm(block, enabled)
    }
}

fn play<S: Output>(
    ctl: &Control,
    stop: &Arc<AtomicBool>,
    mut rx: mpsc::Receiver<Segment>,
    open: impl FnOnce(bool) -> Result<S>,
) -> Result<()> {
    let active = || !stop.load(Acquire) && !ctl.stopped();
    let mut create = Some(open);
    let mut output = None;
    let mut previous = None;
    let mut screens = Screens::default();
    let mut pending = Playout::default();
    while active() {
        let segment = match rx.try_recv() {
            Ok(v) => v,
            Err(mpsc::error::TryRecvError::Disconnected) => return Ok(()),
            Err(mpsc::error::TryRecvError::Empty) => {
                thread::park_timeout(Duration::from_millis(80));
                continue;
            }
        };
        if let Some(open) = create.take() {
            output = Some(open(ctl.speaker())?);
        }
        let Some(speaker) = output.as_mut() else {
            break;
        };
        let now = Instant::now();
        let base = match previous {
            Some(next) if now.saturating_duration_since(next) < Duration::from_millis(60) => next,
            _ => {
                pending.clear();
                now
            }
        };
        previous = Some(base + Duration::from_secs(1));
        let samples = pending.second(&segment.samples);
        screens.submit(
            ctl,
            stop,
            base + Duration::from_millis(40),
            segment.pictures,
        );
        for (i, block) in samples.as_chunks::<BLOCK>().0.iter().enumerate() {
            let when = base + Duration::from_millis(10 * i as u64);
            while active() {
                let remaining = when.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    break;
                }
                thread::park_timeout(remaining.min(Duration::from_millis(10)));
            }
            if !active() {
                return Ok(());
            }
            if when.elapsed() < Duration::from_millis(80) {
                speaker.send(block, ctl.speaker())?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    struct Sink(Arc<AtomicUsize>, Arc<AtomicUsize>);
    impl Output for Sink {
        fn send(&mut self, block: &[f32], enabled: bool) -> Result<()> {
            assert_eq!(block.len(), BLOCK);
            self.0.fetch_add(1, Release);
            if enabled {
                self.1.fetch_add(1, Release);
            }
            Ok(())
        }
    }
    #[tokio::test]
    async fn broadcast_worker_stops_while_waiting_for_the_next_chunk() {
        let ctl = Control::new();
        let calls = Arc::new(AtomicUsize::new(0));
        let audible = Arc::new(AtomicUsize::new(0));
        let sink = Sink(calls.clone(), audible.clone());
        ctl.set_speaker(false);
        let player = Player::open(ctl.clone(), move |_| Ok(sink)).unwrap();
        assert!(player.ready());
        let part = || Segment {
            samples: zeroize::Zeroizing::new(vec![0.5; 48000]),
            pictures: Vec::new(),
        };
        player.enqueue(part()).await.unwrap();
        player.enqueue(part()).await.unwrap();
        assert!(!player.ready());
        for _ in 0..100 {
            if calls.load(Acquire) >= 3 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert_eq!(audible.load(Acquire), 0);
        ctl.set_speaker(true);
        for _ in 0..100 {
            if audible.load(Acquire) >= 3 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert!(audible.load(Acquire) >= 3);
        ctl.stop();
        for _ in 0..100 {
            if player.ended() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert!(player.ended());
        assert!(player.enqueue(part()).await.is_err());
    }
}
