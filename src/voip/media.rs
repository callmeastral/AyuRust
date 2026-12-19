//! WebRTC peer. The caller supplies a transport and advances a monotonic clock.
//! No sockets or device handles are owned by this module.
use super::reflector::Alias;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    net::{IpAddr, SocketAddr},
    sync::Arc,
    time::{Duration, Instant},
};
use str0m::{
    Candidate, Event, Input, Output, Rtc,
    change::{SdpAnswer, SdpOffer, SdpPendingOffer},
    format::Codec,
    media::{Direction, Frequency, MediaKind, MediaTime, Mid},
    net::{Protocol, Receive, Transmit},
};
use str0m::{IceConnectionState, channel::ChannelId};
use zeroize::Zeroizing;

#[derive(Serialize, Deserialize)]
#[serde(tag = "@type", rename_all = "lowercase")]
enum Description {
    Offer {
        sdp: String,
    },
    Answer {
        sdp: String,
    },
    Candidate {
        sdp: String,
        mid: String,
        mline: u16,
    },
    #[serde(other)]
    Other,
}
type Document = Zeroizing<Vec<u8>>;
impl Description {
    fn encode(self) -> Result<Document> {
        Ok(Zeroizing::new(serde_json::to_vec(&self)?))
    }
}

pub(super) fn public(addr: SocketAddr) -> bool {
    if addr.port() == 0 {
        return false;
    }
    match addr.ip() {
        IpAddr::V4(v) => {
            let [a, b, c, _] = v.octets();
            !v.is_link_local()
                && !v.is_private()
                && !v.is_loopback()
                && !v.is_documentation()
                && a != 0
                && a < 224
                && !matches!(
                    (a, b, c),
                    (100, 64..=127, _) | (198, 18..=19, _) | (192, 0, 0) | (192, 88, 99)
                )
        }
        IpAddr::V6(v) => {
            let [a, b, ..] = v.segments();
            (0x2000..0x4000).contains(&a)
                && !matches!((a, b), (0x2001, 0xDB8) | (0x2001, 0..=0x1FF) | (0x2002, _))
        }
    }
}

pub(super) struct Media {
    rtc: Rtc,
    audio: Option<Mid>,
    video: Option<Mid>,
    video_allowed: bool,
    camera: bool,
    pending: Option<SdpPendingOffer>,
    outgoing: bool,
    described: bool,
    waiting: Vec<Candidate>,
    local: Vec<Candidate>,
    pub connected: bool,
    channel: Option<ChannelId>,
    muted: bool,
    camera_state: Option<(bool, u16)>,
    pub lost: bool,
    pub permitted: Vec<SocketAddr>,
    pub aliases: Vec<Alias>,
    #[cfg(test)]
    simulated: bool,
}
pub(super) enum MediaOut {
    Wait(Instant),
    Write(Transmit),
    Ready,
    Opus(u64, Arc<[u8]>),
    Muted(bool),
    Keyframe,
    Picture {
        frame: Arc<[u8]>,
        key: bool,
        contiguous: bool,
    },
    RemoteVideo(bool, u16),
}
impl Media {
    #[cfg(test)]
    pub fn new(now: Instant, outgoing: bool) -> Self {
        Self::with_video(now, outgoing, false)
    }
    pub fn with_video(now: Instant, outgoing: bool, video: bool) -> Self {
        let mut builder = Rtc::builder()
            .clear_codecs()
            .enable_opus(true, false)
            .set_fingerprint_verification(true)
            .set_sctp_max_buffered_amount(32768)
            .set_sctp_max_message_size(8192)
            .set_reordering_size_audio(5)
            .set_reordering_timeout_audio(Some(Duration::from_millis(45)))
            .set_reordering_size_video(40)
            .set_send_buffer_video(768);
        if video {
            // RFC 6184 non-interleaved mode. Constrain negotiation to the
            // baseline profiles emitted by the Windows video worker.
            builder
                .codec_config()
                .add_h264(108.into(), Some(109.into()), true, 0x42e01f);
            builder
                .codec_config()
                .add_h264(127.into(), Some(121.into()), true, 0x42001f);
        }
        let rtc = builder.build(now);
        Self {
            rtc,
            audio: None,
            video: None,
            video_allowed: video,
            camera: false,
            pending: None,
            outgoing,
            described: false,
            waiting: Vec::new(),
            local: Vec::new(),
            connected: false,
            channel: None,
            muted: false,
            camera_state: None,
            lost: false,
            permitted: Vec::new(),
            aliases: Vec::new(),
            #[cfg(test)]
            simulated: false,
        }
    }
    pub fn add_route(&mut self, c: Candidate) -> Result<()> {
        ensure!(
            self.local.len() < 8 && c.proto() == Protocol::Udp,
            "Неверный маршрут звонка"
        );
        let candidate = self
            .rtc
            .add_local_candidate(c)
            .context("Не удалось создать маршрут звонка")?
            .clone();
        self.local.push(candidate);
        Ok(())
    }
    pub fn add_reflector(&mut self, alias: Alias) -> Result<()> {
        let addr = alias.local();
        self.add_route(Candidate::relayed(addr, addr, "udp")?)?;
        self.aliases.push(alias);
        Ok(())
    }
    fn accept_address(&self, a: SocketAddr) -> bool {
        #[cfg(test)]
        if self.simulated && a.ip().is_loopback() {
            return true;
        }
        public(a) && a.port() >= 1024
    }
    fn remote(&mut self, s: &str) {
        if s.len() > 1200 || self.permitted.len() >= 48 || s.contains(['\r', '\n']) {
            return;
        }
        let raw = s.strip_prefix("a=").unwrap_or(s);
        let mut parts: Vec<&str> = raw.split_ascii_whitespace().collect();
        if parts.len() < 8 || parts[1] != "1" || !parts[2].eq_ignore_ascii_case("udp") {
            return;
        }
        let mapped;
        let mut selected = None;
        let raw = if parts[4].ends_with(".reflector") {
            if parts[6] != "typ" || parts[7] != "relay" {
                return;
            }
            let Ok(port) = parts[5].parse() else { return };
            let Some((slot, alias, addr)) =
                self.aliases
                    .iter()
                    .copied()
                    .enumerate()
                    .find_map(|(i, mut alias)| {
                        let addr = alias.bind(parts[4], port)?;
                        Some((i, alias, addr))
                    })
            else {
                return;
            };
            selected = Some((slot, alias, addr));
            let ip = addr.ip().to_string();
            parts[4] = &ip;
            mapped = parts[..8].join(" ");
            mapped.as_str()
        } else {
            raw
        };
        let Ok(candidate) = Candidate::from_sdp_string(raw) else {
            return;
        };
        let addr = candidate.addr();
        if candidate.proto() != Protocol::Udp || self.permitted.contains(&addr) {
            return;
        }
        if let Some((slot, alias, expected)) = selected {
            if addr != expected {
                return;
            }
            self.aliases[slot] = alias;
        } else if !self.accept_address(addr) {
            return;
        }
        self.permitted.push(addr);
        if self.described {
            self.rtc.add_remote_candidate(candidate)
        } else {
            self.waiting.push(candidate)
        }
    }
    /// ICE is always handled separately so embedded SDP candidates cannot
    /// bypass address checks, and related local addresses stay private.
    fn description(&mut self, sdp: &str) -> Result<String> {
        ensure!(
            sdp.len() < 16000 && sdp.lines().count() <= 300 && !sdp.contains('\0'),
            "Слишком длинное описание звонка"
        );
        let mut answer = String::new();
        let mut audio = 0;
        let mut cert = false;
        let mut sections = 0;
        for line in sdp.lines() {
            ensure!(
                line.len() <= 2100 && !line.contains('\r'),
                "Повреждённое описание звонка"
            );
            if let Some(value) = line.strip_prefix("a=candidate:") {
                self.remote(&format!("candidate:{value}"));
            } else if line != "a=end-of-candidates" && !line.starts_with("a=remote-candidates:") {
                if line.starts_with("m=") {
                    sections += 1
                }
                if line.starts_with("m=audio ") {
                    audio += 1
                }
                if line.starts_with("a=fingerprint:sha-256 ") {
                    cert = true
                }
                answer.push_str(line);
                answer.push_str("\r\n");
            }
        }
        ensure!(
            audio == 1
                && sections <= 8
                && cert
                && answer.to_ascii_lowercase().contains(" opus/48000"),
            "Собеседник не поддерживает защищённое аудио Opus"
        );
        Ok(answer)
    }
    fn documents(&self, sdp: &str, offer: bool) -> Result<Vec<Document>> {
        let mut clean = String::new();
        let mut mid = None;
        for line in sdp.lines() {
            if line.starts_with("a=candidate:") || line == "a=end-of-candidates" {
                continue;
            }
            if mid.is_none() {
                mid = line.strip_prefix("a=mid:")
            }
            clean.push_str(line);
            clean.push_str("\r\n");
        }
        let description = if offer {
            Description::Offer { sdp: clean }
        } else {
            Description::Answer { sdp: clean }
        };
        let mut out = vec![description.encode()?];
        for c in &self.local {
            let line = c.to_sdp_string();
            let mut parts = line.split_whitespace().take(8).collect::<Vec<_>>();
            ensure!(parts.len() == 8, "Ошибка формирования маршрута");
            let hostname;
            if let Some(a) = self.aliases.iter().find(|a| a.local() == c.addr()) {
                hostname = a.name();
                parts[4] = &hostname;
            }
            let sdp = parts.join(" ");
            out.push(
                Description::Candidate {
                    sdp,
                    mid: mid.unwrap_or("0").into(),
                    mline: 0,
                }
                .encode()?,
            );
        }
        Ok(out)
    }
    pub fn begin(&mut self) -> Result<Vec<Document>> {
        ensure!(!self.local.is_empty(), "Нет маршрута для звонка");
        if !self.outgoing {
            return Ok(vec![]);
        }
        ensure!(
            self.pending.is_none() && !self.described,
            "Звонок уже запущен"
        );
        let mut plan = self.rtc.sdp_api();
        self.audio = Some(plan.add_media(
            MediaKind::Audio,
            Direction::SendRecv,
            Some("voice".into()),
            Some("audio".into()),
            None,
        ));
        if self.video_allowed {
            self.video = Some(plan.add_media(
                MediaKind::Video,
                Direction::SendRecv,
                Some("voice".into()),
                Some("camera".into()),
                None,
            ));
        }
        plan.add_channel("data".into());
        let (offer, pending) = plan.apply().context("Не удалось создать описание звонка")?;
        self.pending = Some(pending);
        self.documents(&offer.to_sdp_string(), true)
    }
    pub fn message(&mut self, data: &[u8]) -> Result<Vec<Document>> {
        ensure!(data.len() <= 16384, "Слишком большой пакет связи");
        let msg: Description = serde_json::from_slice(data)
            .ok()
            .context("Некорректные настройки связи")?;
        let mut response = vec![];
        match msg {
            Description::Candidate { sdp, .. } => self.remote(&sdp),
            Description::Offer { sdp }
                if self.pending.is_none() && (!self.outgoing || self.described) =>
            {
                let clean = self.description(&sdp)?;
                let offer = SdpOffer::from_sdp_string(&clean)
                    .ok()
                    .context("Не удалось прочитать параметры аудио")?;
                let answer = self
                    .rtc
                    .sdp_api()
                    .accept_offer(offer)
                    .ok()
                    .context("Неподдерживаемые параметры звонка")?;
                self.described = true;
                response = self.documents(&answer.to_sdp_string(), false)?;
            }
            Description::Answer { sdp } if self.outgoing && self.pending.is_some() => {
                let clean = self.description(&sdp)?;
                let answer = SdpAnswer::from_sdp_string(&clean)
                    .ok()
                    .context("Ошибка ответа на звонок")?;
                self.rtc
                    .sdp_api()
                    .accept_answer(self.pending.take().unwrap(), answer)
                    .ok()
                    .context("Не удалось согласовать параметры звонка")?;
                self.described = true;
            }
            _ => {}
        }
        if self.described {
            for c in self.waiting.drain(..) {
                self.rtc.add_remote_candidate(c)
            }
        }
        Ok(response)
    }
    pub fn alive(&self) -> bool {
        self.rtc.is_alive()
    }
    pub fn step(&mut self, now: Instant) -> Result<()> {
        self.rtc.handle_input(Input::Timeout(now))?;
        Ok(())
    }
    pub fn input(
        &mut self,
        now: Instant,
        source: SocketAddr,
        destination: SocketAddr,
        packet: &[u8],
    ) -> Result<()> {
        if !self.permitted.contains(&source) || packet.len() > 4096 {
            return Ok(());
        }
        if let Ok(r) = Receive::new(Protocol::Udp, source, destination, packet) {
            self.rtc.handle_input(Input::Receive(now, r))?;
        }
        Ok(())
    }
    fn update_state(&mut self) {
        if let Some(mut channel) = self.channel.and_then(|id| self.rtc.channel(id)) {
            let packet = serde_json::json!({"@type":"MediaState","muted":self.muted,"videoState":if self.camera{"active"}else{"inactive"},"screencastState":"inactive","lowBattery":false,"videoRotation":0});
            let _ = channel.write(false, packet.to_string().as_bytes());
        }
    }
    pub fn camera(&mut self, active: bool) {
        let active = active && self.video_allowed;
        if self.camera != active {
            self.camera = active;
            self.update_state();
        }
    }
    pub fn supports_video(&mut self) -> bool {
        let Some(mid) = self.video else { return false };
        if !self.connected
            || !self
                .rtc
                .media(mid)
                .is_some_and(|m| matches!(m.direction(), Direction::SendOnly | Direction::SendRecv))
        {
            return false;
        }
        self.rtc
            .writer(mid)
            .is_some_and(|w| w.payload_params().any(|p| p.spec().codec == Codec::H264))
    }
    pub fn transmit_picture(&mut self, now: Instant, timestamp: u64, data: Vec<u8>) -> Result<()> {
        if !self.connected || !self.camera {
            return Ok(());
        }
        let mid = self.video.context("Нет канала видео")?;
        let writer = self.rtc.writer(mid).context("Канал видео закрыт")?;
        let pt = writer
            .payload_params()
            .find(|p| p.spec().codec == Codec::H264)
            .map(|p| p.pt())
            .context("Не согласован H.264")?;
        writer.write(
            pt,
            now,
            MediaTime::new(timestamp, Frequency::NINETY_KHZ),
            data,
        )?;
        Ok(())
    }
    pub fn refresh(&mut self) {
        if let Some(mut writer) = self.video.and_then(|mid| self.rtc.writer(mid)) {
            let _ = writer.request_keyframe(None, str0m::media::KeyframeRequestKind::Pli);
        }
    }
    pub fn mute(&mut self, value: bool) {
        if self.muted != value {
            self.muted = value;
            self.update_state();
        }
    }
    pub fn output(&mut self) -> Result<MediaOut> {
        if let Some((on, angle)) = self.camera_state.take() {
            return Ok(MediaOut::RemoteVideo(on, angle));
        }
        for _ in 0..256 {
            match self.rtc.poll_output()? {
                Output::Timeout(at) => return Ok(MediaOut::Wait(at)),
                Output::Transmit(tx) if self.permitted.contains(&tx.destination) => {
                    return Ok(MediaOut::Write(tx));
                }
                Output::Event(Event::Connected) => {
                    self.connected = true;
                    self.lost = false;
                    return Ok(MediaOut::Ready);
                }
                Output::Event(Event::IceConnectionStateChange(state)) if self.connected => {
                    self.lost = state == IceConnectionState::Disconnected;
                }
                Output::Event(Event::ChannelOpen(id, label))
                    if label == "data" && self.channel.is_none() =>
                {
                    self.channel = Some(id);
                    self.update_state();
                }
                Output::Event(Event::ChannelData(msg))
                    if Some(msg.id) == self.channel && msg.data.len() <= 1024 =>
                {
                    if let Ok(doc) = serde_json::from_slice::<serde_json::Value>(&msg.data)
                        && doc.get("@type").and_then(|x| x.as_str()) == Some("MediaState")
                        && let Some(muted) = doc.get("muted").and_then(|x| x.as_bool())
                    {
                        if self.video_allowed
                            && let Some(state) = doc.get("videoState").and_then(|v| v.as_str())
                        {
                            let rotation = match doc.get("videoRotation").and_then(|v| v.as_u64()) {
                                Some(v @ (90 | 180 | 270)) => v as u16,
                                _ => 0,
                            };
                            self.camera_state = Some((state == "active", rotation));
                        }
                        return Ok(MediaOut::Muted(muted));
                    }
                }
                Output::Event(Event::MediaAdded(m))
                    if self.video_allowed && m.kind == MediaKind::Video && self.video.is_none() =>
                {
                    self.video = Some(m.mid)
                }
                Output::Event(Event::KeyframeRequest(req)) if Some(req.mid) == self.video => {
                    return Ok(MediaOut::Keyframe);
                }
                Output::Event(Event::MediaData(d))
                    if self.connected
                        && Some(d.mid) == self.video
                        && d.params.spec().codec == Codec::H264
                        && d.data.len() <= 768 * 1024 =>
                {
                    return Ok(MediaOut::Picture {
                        key: d.is_keyframe(),
                        contiguous: d.contiguous,
                        frame: d.data,
                    });
                }
                Output::Event(Event::MediaAdded(m)) if m.kind == MediaKind::Audio => {
                    self.audio = Some(m.mid)
                }
                Output::Event(Event::MediaData(d))
                    if self.connected
                        && Some(d.mid) == self.audio
                        && d.params.spec().codec == Codec::Opus
                        && d.data.len() <= 1275 =>
                {
                    return Ok(MediaOut::Opus(
                        d.time.rebase(Frequency::FORTY_EIGHT_KHZ).numer(),
                        d.data,
                    ));
                }
                _ => {}
            }
        }
        bail!("Слишком много событий звонка")
    }
    pub fn transmit(&mut self, now: Instant, timestamp: u64, data: Vec<u8>) -> Result<()> {
        if !self.connected {
            return Ok(());
        }
        let mut_writer = self
            .rtc
            .writer(self.audio.context("Нет канала для голоса")?)
            .context("Канал звука закрыт")?;
        let pt = mut_writer
            .payload_params()
            .find(|p| p.spec().codec == Codec::Opus)
            .map(|p| p.pt())
            .context("Не согласован Opus")?;
        mut_writer.write(
            pt,
            now,
            MediaTime::new(timestamp, Frequency::FORTY_EIGHT_KHZ),
            data,
        )?;
        Ok(())
    }
}
impl Drop for Media {
    fn drop(&mut self) {
        self.rtc.disconnect()
    }
}

#[cfg(test)]
mod tests;
