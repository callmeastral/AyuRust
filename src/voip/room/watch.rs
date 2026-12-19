//! Receiver selection is a short-lived lease held by the visible room.
use super::*;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Track {
    pub endpoint: String,
    pub layers: Vec<(i32, Option<i32>)>,
}
impl Track {
    pub fn valid(&self) -> bool {
        if !(1..=160).contains(&self.endpoint.len())
            || !self.endpoint.bytes().all(|b| b.is_ascii_graphic())
            || !(1..=4).contains(&self.layers.len())
        {
            return false;
        }
        let mut used = Vec::with_capacity(8);
        for &(main, rtx) in &self.layers {
            for id in [Some(main), rtx].into_iter().flatten() {
                if id == 0 || used.contains(&id) {
                    return false;
                }
                used.push(id);
            }
        }
        true
    }
}
#[derive(Clone)]
pub(super) struct Feed {
    pub track: Track,
    pub output: VoiceControl,
}
#[derive(Default)]
pub(super) struct Selection {
    revision: AtomicU64,
    feeds: Mutex<Vec<Feed>>,
    supported: AtomicBool,
}
impl Selection {
    fn clear(&self, expected: Option<u64>) {
        let mut feeds = self.feeds.lock().unwrap_or_else(|e| e.into_inner());
        if expected.is_some_and(|n| n != self.revision.load(Acquire)) {
            return;
        }
        if !feeds.is_empty() {
            for f in feeds.drain(..) {
                f.output.stop();
            }
            self.revision.fetch_add(1, Release);
        }
    }
    pub(super) fn endpoints(&self) -> Vec<String> {
        self.feeds
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|f| !f.output.stopped())
            .map(|f| f.track.endpoint.clone())
            .collect()
    }
    pub(super) fn updates(&self, version: &mut u64) -> Option<Vec<Feed>> {
        if self.revision.load(Acquire) == *version {
            return None;
        }
        let feeds = self.feeds.lock().unwrap_or_else(|e| e.into_inner());
        *version = self.revision.load(Acquire);
        Some(feeds.clone())
    }
}
pub struct Watching {
    control: Control,
    revision: u64,
    pub views: Vec<VoiceControl>,
}
impl Drop for Watching {
    fn drop(&mut self) {
        self.control.shared.video.clear(Some(self.revision));
    }
}
impl Control {
    pub fn set_video_support(&self, yes: bool) {
        self.shared.video.supported.store(yes, Release);
        if !yes {
            self.stop_display();
            self.request_camera(false);
            self.unwatch();
        }
    }
    pub fn supports_video(&self) -> bool {
        self.shared.video.supported.load(Acquire) && self.phase() == Phase::Live && !self.stopped()
    }
    pub(super) fn unwatch(&self) {
        self.shared.video.clear(None)
    }
    pub fn watch(&self, tracks: &[Track]) -> Option<Watching> {
        if !(1..=4).contains(&tracks.len()) || !tracks.iter().all(Track::valid) {
            return None;
        }
        let mut seen = std::collections::HashSet::new();
        let mut endpoints = std::collections::HashSet::new();
        for track in tracks {
            if !endpoints.insert(&track.endpoint) {
                return None;
            }
            for &(main, rtx) in &track.layers {
                if !seen.insert(main) || rtx.is_some_and(|v| !seen.insert(v)) {
                    return None;
                }
            }
        }
        let shared = &self.shared.video;
        let mut feeds = shared.feeds.lock().unwrap_or_else(|e| e.into_inner());
        // A visible RTMP stage may subscribe while the first second is
        // arriving. It can never select an individual participant.
        if self.unified() {
            if self.stopped()
                || !shared.supported.load(Acquire)
                || !matches!(tracks,[t] if t.endpoint==super::broadcast::UNIFIED)
            {
                return None;
            }
        } else if !self.supports_video() {
            return None;
        }
        for f in feeds.drain(..) {
            f.output.stop();
        }
        let mut views = Vec::with_capacity(tracks.len());
        for t in tracks {
            let output = VoiceControl::for_call(true, true);
            output.accept();
            views.push(output.clone());
            feeds.push(Feed {
                track: t.clone(),
                output,
            });
        }
        let revision = shared.revision.fetch_add(1, Release).wrapping_add(1);
        Some(Watching {
            control: self.clone(),
            revision,
            views,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn viewing_is_tied_to_one_selection_and_never_activates_a_camera() {
        let c = Control::new();
        let t = Track {
            endpoint: "abc".into(),
            layers: vec![(9, Some(-53)), (41, None)],
        };
        assert!(c.watch(std::slice::from_ref(&t)).is_none());
        c.set_phase(Phase::Live);
        c.set_video_support(true);
        assert!(c.watch(&[t.clone(), t.clone()]).is_none());
        let first = c.watch(std::slice::from_ref(&t)).unwrap();
        let second = c.watch(&[t]).unwrap();
        assert!(first.views[0].stopped());
        drop(first);
        let view = second.views[0].clone();
        assert!(!view.camera() && !view.stopped() && !c.wants_mic());
        drop(second);
        assert!(view.stopped());
    }
}

use super::wire::{Peer, Picture};
use crate::voip::picture::Pictures;
use std::time::Duration;
use str0m::media::Mid;
#[derive(Default)]
pub(super) struct Receivers {
    version: u64,
    slots: Vec<Receiver>,
}
struct Receiver {
    decoder: Pictures,
    layer: Option<Mid>,
    last: Instant,
    requested: Option<Instant>,
    angle: u16,
}
impl Receivers {
    pub(super) fn sync(&mut self, c: &Control, now: Instant, peer: &mut Peer) {
        if let Some(new) = c.shared.video.updates(&mut self.version) {
            self.slots.clear();
            let tracks: Vec<_> = new.iter().map(|f| f.track.clone()).collect();
            if !peer.tune(&tracks) {
                c.unwatch();
                c.notice("Не удалось выбрать этот видеопоток");
                return;
            }
            for feed in new {
                self.slots.push(Receiver {
                    decoder: Pictures::new(feed.output, now),
                    layer: None,
                    last: now,
                    requested: None,
                    angle: 0,
                });
            }
        }
        for receiver in &mut self.slots {
            if let Some(id) = receiver.layer
                && now.duration_since(receiver.last) > Duration::from_secs(4)
            {
                receiver.decoder.remote(false, 0);
                receiver.layer = None;
                receiver.requested = Some(now);
                peer.refresh_picture(id);
            }
        }
    }
    pub(super) fn frame(&mut self, c: &Control, now: Instant, peer: &mut Peer, frame: Picture) {
        let Some(r) = self.slots.get_mut(frame.slot) else {
            return;
        };
        if r.layer != Some(frame.mid) {
            if r.layer.is_some() && now.duration_since(r.last) < Duration::from_millis(400) {
                return;
            }
            if !frame.key {
                if r.requested
                    .is_none_or(|v| now.duration_since(v) > Duration::from_millis(650))
                {
                    peer.refresh_picture(frame.mid);
                    r.requested = Some(now);
                }
                return;
            }
            if r.layer.is_some() {
                r.decoder.remote(false, 0);
            }
            r.angle = frame.rotation.unwrap_or(0);
            r.layer = Some(frame.mid);
            r.decoder.remote(true, r.angle);
        }
        if let Some(a) = frame.rotation
            && a != r.angle
        {
            r.angle = a;
            r.decoder.remote(true, a);
        }
        r.last = now;
        if let Some(note) = r.decoder.receive(
            || peer.refresh_picture(frame.mid),
            now,
            frame.bytes,
            frame.key,
            frame.contiguous,
        ) {
            c.notice(note);
        }
    }
}
