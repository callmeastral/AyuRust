//! Native audio. No device is opened at startup. Capture and playback each
//! live on a temporary worker and stop when the UI drops its handle.
use anyhow::{Context, Result, bail, ensure};
use cpal::{
    FromSample, SampleFormat, SizedSample,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc,
    },
    time::Duration,
};
use zeroize::Zeroizing;

pub(crate) mod codec;
pub(crate) mod live;
mod player;
mod record;
pub use codec::tone;
pub use player::Player;
pub(crate) use record::Microphone;
pub use record::Recorder;

#[derive(Clone)]
pub struct AudioData(Arc<Zeroizing<Vec<u8>>>);
impl AudioData {
    pub fn new(bytes: Vec<u8>) -> Self {
        Self(Arc::new(Zeroizing::new(bytes)))
    }
}
impl AsRef<[u8]> for AudioData {
    fn as_ref(&self) -> &[u8] {
        self.0.as_slice()
    }
}
impl std::fmt::Debug for AudioData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "AudioData({} bytes)", self.0.len())
    }
}
#[derive(Clone, Debug)]
pub struct VoiceNote {
    pub data: AudioData,
    pub length_ms: u32,
    pub waveform: Vec<u8>,
}
pub const MAX_AUDIO: usize = 64 * 1024 * 1024;

fn failed_stream(e: cpal::Error, flag: &AtomicBool) {
    if !matches!(
        e.kind(),
        cpal::ErrorKind::Xrun | cpal::ErrorKind::RealtimeDenied
    ) {
        flag.store(true, Ordering::Release);
    }
}

fn launch<T, F>(name: &str, ctx: eframe::egui::Context, job: F) -> Result<mpsc::Receiver<Result<T>>>
where
    F: FnOnce() -> Result<T> + Send + 'static,
    T: Send + 'static,
{
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name(name.into())
        .stack_size(10 * 1024 * 1024)
        .spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job))
                .unwrap_or_else(|_| Err(anyhow::anyhow!("Ошибка звукового модуля")));
            let _ = tx.send(r);
            ctx.request_repaint();
        })?;
    Ok(rx)
}
