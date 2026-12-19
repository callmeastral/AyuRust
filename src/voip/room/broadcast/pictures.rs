//! A bounded worker per visible feed. Decode only one picture ahead and
//! replace the UI slot if the window missed a refresh.
use super::{Control, PictureSet};
use crate::{video::H264Decoder, voip::VoiceControl};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Acquire},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

struct Batch {
    at: Instant,
    data: PictureSet,
}
struct Channel {
    endpoint: String,
    sink: mpsc::SyncSender<Batch>,
}
#[derive(Default)]
pub(super) struct Screens {
    version: u64,
    active: Vec<Channel>,
}
impl Screens {
    pub(super) fn submit(
        &mut self,
        ctl: &Control,
        stop: &Arc<AtomicBool>,
        start: Instant,
        images: Vec<PictureSet>,
    ) {
        if let Some(selection) = ctl.shared.video.updates(&mut self.version) {
            self.active.clear();
            for item in selection {
                let output = item.output;
                let (sink, receive) = mpsc::sync_channel(1);
                let stopped = stop.clone();
                if thread::Builder::new()
                    .name("ayu-broadcast-picture".into())
                    .stack_size(4 * 1024 * 1024)
                    .spawn(move || show(output, stopped, receive))
                    .is_ok()
                {
                    self.active.push(Channel {
                        endpoint: item.track.endpoint,
                        sink,
                    });
                }
            }
        }
        for data in images {
            if let Some(v) = self.active.iter().find(|v| v.endpoint == data.endpoint) {
                let _ = v.sink.try_send(Batch { at: start, data });
            }
        }
    }
}

fn show(output: VoiceControl, stop: Arc<AtomicBool>, receive: mpsc::Receiver<Batch>) {
    let alive = || !stop.load(Acquire) && output.accepted();
    let mut decoder = None;
    let mut last = None;
    while alive() {
        let batch = match receive.recv_timeout(Duration::from_millis(50)) {
            Ok(v) => v,
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if last.is_some_and(|at: Instant| at.elapsed() > Duration::from_millis(1400)) {
                    output.peer_camera(false, 0);
                    last = None;
                    decoder = None;
                }
                continue;
            }
        };
        if decoder.is_none() {
            decoder = H264Decoder::new().ok();
        }
        let Some(worker) = decoder.as_mut() else {
            continue;
        };
        // Access units are in decode order. The transform returns images
        // in display order, including when a sender uses B-frames.
        let mut times: Vec<_> = batch
            .data
            .frames
            .iter()
            .map(|(t, angle, _)| (*t, *angle))
            .collect();
        times.sort_unstable_by_key(|v| v.0);
        let mut display = times.into_iter();
        for (_, _, raw) in batch.data.frames {
            if !alive() {
                break;
            }
            let frame = match worker.frame(&raw) {
                Ok(Some(frame)) => frame,
                Ok(None) => continue,
                Err(_) => {
                    decoder = None;
                    break;
                }
            };
            let Some((ms, angle)) = display.next() else {
                break;
            };
            let at = batch.at + Duration::from_millis(ms as u64);
            while alive() {
                let wait = at.saturating_duration_since(Instant::now());
                if wait.is_zero() {
                    break;
                }
                thread::park_timeout(wait.min(Duration::from_millis(10)));
            }
            if alive() && at.elapsed() <= Duration::from_millis(150) {
                output.broadcast_frame(frame, angle);
                last = Some(Instant::now());
            }
        }
    }
    output.peer_camera(false, 0);
}
