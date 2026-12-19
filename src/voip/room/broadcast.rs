//! Receive-only streamed group calls.
mod av;
mod files;
mod media;
mod parts;
mod ts;

use super::{Acquire, Control, Release};
use anyhow::{Result, ensure};
use zeroize::Zeroizing;
mod audio;
mod pictures;
mod player;
pub(crate) use player::Player;

pub(crate) const UNIFIED: &str = "unified";
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    Mixed,
    Unified,
}

impl Control {
    pub(crate) fn stream_mode(&self) -> Option<Mode> {
        match self.shared.stream_mode.load(Acquire) {
            1 => Some(Mode::Mixed),
            2 => Some(Mode::Unified),
            _ => None,
        }
    }
    pub(crate) fn listening(&self) -> bool {
        self.stream_mode().is_some()
    }
    pub(crate) fn unified(&self) -> bool {
        self.stream_mode() == Some(Mode::Unified)
    }
    pub(crate) fn select_stream(&self, mode: Option<Mode>) {
        let keep_preview = mode == Some(Mode::Unified) && self.unified();
        self.shared.stream_mode.store(
            match mode {
                None => 0,
                Some(Mode::Mixed) => 1,
                Some(Mode::Unified) => 2,
            },
            Release,
        );
        self.permission(false);
        self.raise(false);
        if !keep_preview {
            self.unwatch();
        }
        self.camera_support(false);
        self.set_video_support(mode.is_some());
    }
    pub(crate) fn stream_endpoints(&self) -> Vec<String> {
        self.shared.video.endpoints()
    }
}

pub(crate) use parts::Sources;

#[derive(Default)]
struct PictureSet {
    endpoint: String,
    frames: Vec<(u32, u16, Vec<u8>)>,
}

/// One second of playout. Only encoded video is queued. Decoded frames are
/// produced on demand by workers holding a lease for a visible video tile.
pub(crate) struct Segment {
    samples: audio::Samples,
    pictures: Vec<PictureSet>,
}
impl Segment {
    pub(crate) fn mixed(bytes: Vec<u8>) -> Result<(Self, Sources)> {
        let mapping = Sources::audio(&bytes);
        let samples = audio::decode(bytes)?;
        Ok((
            Self {
                samples,
                pictures: Vec::new(),
            },
            mapping,
        ))
    }
    pub(crate) fn unified(data: &[u8]) -> Result<Self> {
        let mut value = Self {
            samples: Zeroizing::new(Vec::new()),
            pictures: Vec::new(),
        };
        value.attach(UNIFIED, data, true)?;
        ensure!(
            !value.samples.is_empty() || !value.pictures.is_empty(),
            "В эфире нет данных"
        );
        Ok(value)
    }
    pub(crate) fn video(&mut self, endpoint: &str, data: &[u8]) -> Result<()> {
        ensure!(
            self.pictures.len() < 4
                && !endpoint.is_empty()
                && !self.pictures.iter().any(|p| p.endpoint == endpoint),
            "Неверный выбор видеоканала"
        );
        self.attach(endpoint, data, false)
    }
    fn attach(&mut self, endpoint: &str, data: &[u8], unified: bool) -> Result<()> {
        let mut set = PictureSet {
            endpoint: endpoint.to_owned(),
            ..Default::default()
        };
        let mut base = 0u32;
        for part in parts::split(data)? {
            // A channel number may have been reassigned since the Ogg map.
            // Never show another presenter's video in the selected tile.
            if !unified && part.endpoint != endpoint {
                continue;
            }
            let tracks = media::read(&part)?;
            let mut length = 0;
            if unified && !tracks.aac.is_empty() {
                let samples = audio::decode(tracks.aac)?;
                let start = (base as usize + tracks.audio_start as usize) * 48;
                if start < 60_000 {
                    if start > self.samples.len() {
                        self.samples.resize(start, 0.);
                    }
                    let take = samples.len().min(60_000 - self.samples.len());
                    self.samples.extend_from_slice(&samples[..take]);
                }
                length = tracks.audio_start as u32 + samples.len() as u32 / 48;
            }
            let count = tracks.pictures.len();
            ensure!(
                count + set.frames.len() <= 96,
                "Слишком много кадров в эфире"
            );
            for (t, payload) in tracks.pictures {
                let at = t as u32;
                if base + at < 1000 {
                    set.frames.push((base + at, part.rotation, payload));
                }
                length = length.max(at + 33);
            }
            base += length;
            if base >= 1000 {
                break;
            }
        }
        if !set.frames.is_empty() {
            self.pictures.push(set);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voip::room::{Phase, Track};
    #[test]
    fn broadcast_first_visible_frame_is_subscribed_before_media_arrives() {
        let ctl = Control::new();
        let t = Track {
            endpoint: UNIFIED.into(),
            layers: vec![(1, None)],
        };
        assert!(ctl.watch(std::slice::from_ref(&t)).is_none());
        ctl.select_stream(Some(Mode::Unified));
        let watch = ctl.watch(std::slice::from_ref(&t)).unwrap();
        assert!(
            ctl.watch(&[Track {
                endpoint: "camera".into(),
                layers: vec![(1, None)]
            }])
            .is_none()
        );
        ctl.select_stream(Some(Mode::Unified));
        ctl.set_phase(Phase::Live);
        assert_eq!(ctl.stream_endpoints(), [UNIFIED]);
        assert!(!watch.views[0].stopped());
        ctl.set_phase(Phase::Reconnecting);
        assert!(watch.views[0].stopped());
        ctl.stop();
        assert!(ctl.watch(&[t]).is_none())
    }
    #[test]
    fn broadcast_modes_never_accept_publish_commands_or_stale_permissions() {
        let ctl = Control::new();
        ctl.set_phase(Phase::Live);
        ctl.permission(true);
        ctl.speak(true);
        let old = ctl.intent();
        ctl.select_stream(Some(Mode::Unified));
        ctl.acknowledged(old);
        ctl.permission(true);
        ctl.allow_camera(true);
        ctl.camera_support(true);
        ctl.request_camera(true);
        ctl.speak(true);
        ctl.raise(true);
        assert!(ctl.listening() && ctl.unified());
        assert!(
            !ctl.speaking()
                && !ctl.wants_mic()
                && !ctl.can_camera()
                && !ctl.wants_camera()
                && !ctl.hand()
        );
        let w = ctl
            .watch(&[Track {
                endpoint: UNIFIED.into(),
                layers: vec![(1, None)],
            }])
            .unwrap();
        assert_eq!(ctl.stream_endpoints(), [UNIFIED]);
        ctl.select_stream(Some(Mode::Mixed));
        assert!(w.views[0].stopped());
        assert!(!ctl.unified() && ctl.listening());
        ctl.select_stream(None);
        assert!(!ctl.can_speak() && !ctl.listening());
    }
}
