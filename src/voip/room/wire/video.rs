//! A selected participant can advertise a simulcast group and one or more
//! primary/repair pairs. Each layer gets an independent RTP sequence space.
use super::*;
use crate::voip::room::Track;
use serde_json::json;
use str0m::{
    channel::{ChannelConfig, ChannelId},
    media::{KeyframeRequestKind, MediaData},
    rtp::VideoOrientation,
};

pub(in crate::voip::room) struct Picture {
    pub slot: usize,
    pub mid: Mid,
    pub key: bool,
    pub contiguous: bool,
    pub rotation: Option<u16>,
    pub bytes: Arc<[u8]>,
}
struct Binding {
    slot: usize,
    source: i32,
    repair: Option<i32>,
}
#[derive(Default)]
pub(super) struct Video {
    pub enabled: bool,
    pub member: bool,
    channel: Option<ChannelId>,
    open: bool,
    streams: HashMap<Mid, Binding>,
    send: Option<Camera>,
    pending: Option<Vec<u8>>,
}
fn subscription(tracks: &[Track]) -> Vec<u8> {
    let mut interests = serde_json::Map::new();
    let mut stage = Vec::new();
    for t in tracks {
        let max = if tracks.len() == 1 {
            stage.push(&t.endpoint);
            720
        } else {
            360
        };
        interests.insert(t.endpoint.clone(), json!({"minHeight":180,"maxHeight":max}));
    }
    json!({
        "colibriClass":"ReceiverVideoConstraints",
        "defaultConstraints":{"maxHeight":0},
        "onStageEndpoints":stage,
        "constraints":interests
    })
    .to_string()
    .into_bytes()
}
impl Video {
    pub(super) fn control_channel(&mut self, rtc: &mut Rtc) {
        if !self.member || self.channel.is_some() {
            return;
        }
        // Stream zero uses an in-band open from the member. Sending the
        // initial SCTP packet before DTLS is writable can cost a full RTO.
        rtc.direct_api().start_sctp(true);
        let channel = rtc.direct_api().create_data_channel(ChannelConfig {
            label: "data".to_string(),
            ..Default::default()
        });
        self.channel = Some(channel);
        self.pending.get_or_insert_with(|| subscription(&[]));
    }
    pub(super) fn own_mid(&self) -> Option<Mid> {
        self.send.as_ref().map(|o| o.mid)
    }
    pub(super) fn publish(&mut self, rtc: &mut Rtc, ids: [i32; 2], codec: H264) {
        let mut api = rtc.direct_api();
        let mid = Mid::new();
        api.declare_media(mid, MediaKind::Video);
        api.declare_stream_tx(
            (ids[0] as u32).into(),
            codec.rtx.map(|_| (ids[1] as u32).into()),
            mid,
            None,
        );
        self.send = Some(Camera {
            mid,
            ids,
            pt: codec.pt,
            active: false,
        });
    }
    pub(super) fn owns(&self, id: i32) -> bool {
        self.send.as_ref().is_some_and(|s| s.ids.contains(&id))
            || self
                .streams
                .values()
                .any(|b| b.source == id || b.repair == Some(id))
    }
    pub(super) fn ready(&mut self, id: ChannelId, open: bool) {
        if self.channel == Some(id) {
            self.open = open;
        }
    }
    pub(super) fn flush(&mut self, rtc: &mut Rtc) {
        if self.open
            && let Some(msg) = &self.pending
            && let Some(mut ch) = self.channel.and_then(|id| rtc.channel(id))
            && ch.buffered_amount() <= 16384
            && matches!(ch.write(false, msg), Ok(true))
        {
            self.pending = None;
        }
    }
    pub(super) fn packet(&self, d: MediaData) -> Option<Picture> {
        if d.data.len() > 768 * 1024 || d.data.is_empty() {
            return None;
        }
        let stream = self.streams.get(&d.mid)?;
        let rotation = d.ext_vals.video_orientation.map(|v| match v {
            VideoOrientation::Deg0 => 0,
            VideoOrientation::Deg90 => 90,
            VideoOrientation::Deg180 => 180,
            VideoOrientation::Deg270 => 270,
        });
        Some(Picture {
            slot: stream.slot,
            mid: d.mid,
            key: d.is_keyframe(),
            contiguous: d.contiguous,
            rotation,
            bytes: d.data,
        })
    }
}
impl Peer {
    pub fn video_enabled(&self) -> bool {
        self.video.enabled
    }
    pub fn tune(&mut self, tracks: &[Track]) -> bool {
        let mut api = self.rtc.direct_api();
        for (mid, _) in self.video.streams.drain() {
            api.remove_media(mid);
        }
        if !self.video.enabled {
            return tracks.is_empty();
        }
        self.video.pending = Some(subscription(&[]));
        if tracks.len() > 4 {
            return false;
        }
        let mut used: HashSet<i32> = self.incoming.values().copied().collect();
        used.insert(self.source);
        if let Some(send) = &self.video.send {
            used.extend(send.ids);
        }
        for track in tracks {
            if !track.valid() {
                return false;
            }
            for &(source, repair) in &track.layers {
                if !used.insert(source) || repair.is_some_and(|v| !used.insert(v)) {
                    return false;
                }
            }
        }
        for (slot, track) in tracks.iter().enumerate() {
            for &(source, repair) in &track.layers {
                let mid = Mid::new();
                api.declare_media(mid, MediaKind::Video);
                let rx = api.expect_stream_rx(
                    (source as u32).into(),
                    repair.map(|s| (s as u32).into()),
                    mid,
                    None,
                );
                rx.request_keyframe(KeyframeRequestKind::Pli);
                self.video.streams.insert(
                    mid,
                    Binding {
                        slot,
                        source,
                        repair,
                    },
                );
            }
        }
        self.video.pending = Some(subscription(tracks));
        true
    }
    pub fn refresh_picture(&mut self, mid: Mid) {
        if let Some(v) = self.video.streams.get(&mid)
            && let Some(rx) = self.rtc.direct_api().stream_rx(&(v.source as u32).into())
        {
            rx.request_keyframe(KeyframeRequestKind::Pli);
        }
    }
}

struct Camera {
    mid: Mid,
    ids: [i32; 2],
    pt: u8,
    active: bool,
}
impl Peer {
    pub fn can_publish(&self) -> bool {
        self.video.send.is_some()
    }
}
impl crate::voip::picture::Uplink for Peer {
    fn connected(&self) -> bool {
        self.connected
    }
    fn lost(&self) -> bool {
        self.lost
    }
    fn supports_video(&mut self) -> bool {
        self.can_publish()
    }
    fn camera(&mut self, on: bool) {
        if let Some(s) = &mut self.video.send {
            s.active = on;
        }
    }
    fn transmit_picture(&mut self, now: Instant, stamp: u64, frame: Vec<u8>) -> Result<()> {
        let send = self
            .video
            .send
            .as_ref()
            .context("Канал камеры не согласован")?;
        if !self.connected || self.lost || !send.active {
            return Ok(());
        }
        ensure!(
            !frame.is_empty() && frame.len() <= 768 * 1024,
            "Кадр слишком большой"
        );
        let writer = self
            .rtc
            .writer(send.mid)
            .context("Канал камеры недоступен")?;
        writer.video_orientation(VideoOrientation::Deg0).write(
            send.pt.into(),
            now,
            MediaTime::new(stamp, Frequency::NINETY_KHZ),
            frame,
        )?;
        Ok(())
    }
}
