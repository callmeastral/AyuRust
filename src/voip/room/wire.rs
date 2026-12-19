//! The group-call server supplies credentials and routes through the
//! authenticated account connection. There is no arbitrary SDP or peer list.
use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    net::{IpAddr, SocketAddr},
    sync::Arc,
    time::{Duration, Instant},
};
use str0m::{
    Candidate, Event, IceConnectionState, IceCreds, Input, Output, Rtc,
    config::Fingerprint,
    format::Codec,
    media::{Frequency, MediaKind, MediaTime, Mid},
    net::{Protocol, Receive, Transmit},
    rtp::Extension,
};
use zeroize::Zeroizing;
const MAX_SOURCES: usize = 192;

mod offer;
mod video;
use offer::H264;
pub(crate) use offer::Offer;
pub(super) use video::Picture;
pub(crate) struct Server {
    ice: IceCreds,
    fingerprint: Fingerprint,
    pub routes: Vec<SocketAddr>,
    video: Option<H264>,
}
fn number(v: &Value) -> Option<u16> {
    if let Some(n) = v.as_u64() {
        u16::try_from(n).ok()
    } else {
        v.as_str()?.parse().ok()
    }
}
fn route(v: &Value) -> Option<SocketAddr> {
    if !v["protocol"].as_str()?.eq_ignore_ascii_case("udp") || number(&v["component"]) != Some(1) {
        return None;
    }
    let ip = v["ip"].as_str()?.parse::<IpAddr>().ok()?;
    let port = number(&v["port"])?;
    let addr = SocketAddr::new(ip, port);
    crate::voip::media::public(addr).then_some(addr)
}
fn ice_field(t: &Value, key: &str, min: usize) -> Result<String> {
    let s = t[key].as_str().context("Нет параметров ICE")?;
    ensure!(
        (min..=256).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_graphic()),
        "Не удалось прочитать параметры ICE"
    );
    Ok(s.to_owned())
}
impl Server {
    pub fn parse(raw: &str) -> Result<Self> {
        ensure!(raw.len() <= 131072, "Слишком большой ответ видеочата");
        let data: Value = serde_json::from_str(raw).context("Некорректный ответ видеочата")?;
        if data["stream"] == true {
            bail!("Трансляция использует потоковый режим");
        }
        let t = &data["transport"];
        let ice = IceCreds {
            ufrag: ice_field(t, "ufrag", 4)?,
            pass: ice_field(t, "pwd", 22)?,
        };
        let fingerprint = t["fingerprints"]
            .as_array()
            .context("Нет отпечатка сервера")?
            .iter()
            .filter(|v| {
                v["hash"]
                    .as_str()
                    .is_some_and(|a| a.eq_ignore_ascii_case("sha-256"))
            })
            .find_map(|v| {
                let s = v["fingerprint"].as_str()?;
                if s.len() != 95 || !s.split(':').all(|part| part.len() == 2) {
                    return None;
                }
                format!("sha-256 {s}")
                    .parse::<Fingerprint>()
                    .ok()
                    .filter(|f| f.bytes.len() == 32)
            })
            .context("Не удалось проверить отпечаток сервера")?;
        let mut routes = vec![];
        for addr in t["candidates"]
            .as_array()
            .context("Нет адресов сервера")?
            .iter()
            .filter_map(route)
        {
            if !routes.contains(&addr) {
                routes.push(addr);
            }
            if routes.len() == 16 {
                break;
            }
        }
        ensure!(!routes.is_empty(), "Нет доступных UDP-адресов");
        Ok(Self {
            ice,
            fingerprint,
            routes,
            video: H264::parse(&data["video"]),
        })
    }
}
pub(super) enum OutputEvent {
    Wait(Instant),
    Packet(Transmit),
    Ready,
    Link(bool),
    Voice(i32, u64, Arc<[u8]>),
    Picture(Picture),
    Keyframe,
}
pub(crate) struct Peer {
    rtc: Rtc,
    mid: Mid,
    pub source: i32,
    permitted: HashSet<SocketAddr>,
    incoming: HashMap<Mid, i32>,
    video: video::Video,
    pub connected: bool,
    pub lost: bool,
}
impl Peer {
    pub fn new(now: Instant, offer: Offer, server: &Server) -> Self {
        let mut builder = Rtc::builder()
            .clear_codecs()
            .set_dtls_cert(offer.cert)
            .set_local_ice_credentials(offer.ice)
            .enable_opus(true, false)
            .set_fingerprint_verification(true)
            .clear_extension_map()
            .set_extension(1, Extension::AudioLevel)
            .set_extension(2, Extension::AbsoluteSendTime)
            .set_extension(3, Extension::TransportSequenceNumber)
            .set_extension(13, Extension::VideoOrientation)
            .set_reordering_size_audio(6)
            .set_reordering_timeout_audio(Some(Duration::from_millis(50)))
            .set_reordering_size_video(50)
            .set_send_buffer_video(768)
            .set_sctp_max_buffered_amount(65536)
            .set_sctp_max_message_size(16384);
        if let Some(format) = server.video {
            builder.codec_config().add_h264(
                format.pt.into(),
                format.rtx.map(Into::into),
                true,
                format.profile,
            );
        }
        let mut rtc = builder.build(now);
        let mid = Mid::new();
        let mut api = rtc.direct_api();
        let source = offer.source;
        api.declare_media(mid, MediaKind::Audio);
        api.declare_stream_tx((source as u32).into(), None, mid, None);
        let mut video = video::Video::default();
        video.enabled = server.video.is_some();
        if let (Some(ids), Some(codec)) = (offer.camera, server.video) {
            video.publish(&mut rtc, ids, codec);
        }
        Self {
            rtc,
            mid,
            source,
            video,
            permitted: HashSet::new(),
            incoming: HashMap::new(),
            connected: false,
            lost: false,
        }
    }
    pub fn connect(&mut self, local: &[SocketAddr], server: Server) -> Result<()> {
        self.negotiate(local, server, false)
    }
    fn negotiate(&mut self, local: &[SocketAddr], server: Server, server_side: bool) -> Result<()> {
        ensure!(
            self.permitted.is_empty() && !local.is_empty(),
            "Ошибка инициализации соединения"
        );
        for addr in local {
            self.rtc
                .add_local_candidate(Candidate::host(*addr, Protocol::Udp)?)
                .context("Нет сетевого интерфейса")?;
        }
        let mut api = self.rtc.direct_api();
        api.set_ice_controlling(server_side);
        api.set_remote_ice_credentials(server.ice);
        api.set_remote_fingerprint(server.fingerprint);
        api.start_dtls(server_side)?;
        api.enable_twcc_feedback();
        if self.video.enabled && !server_side {
            self.video.member = true;
        } else {
            api.start_sctp(server_side && !self.video.enabled);
        }
        for route in server.routes {
            if local.iter().any(|c| c.is_ipv4() == route.is_ipv4()) {
                self.permitted.insert(route);
                self.rtc
                    .add_remote_candidate(Candidate::host(route, Protocol::Udp)?);
            }
        }
        ensure!(
            !self.permitted.is_empty(),
            "Нет совместимых адресов видеочата"
        );
        Ok(())
    }
    pub fn speaker(&mut self, source: i32, active: bool) {
        if source == 0 || source == self.source || self.video.owns(source) {
            return;
        }
        if let Some(&mid) = self
            .incoming
            .iter()
            .find_map(|(m, id)| (*id == source).then_some(m))
        {
            if !active {
                self.incoming.remove(&mid);
                self.rtc.direct_api().remove_media(mid);
            }
            return;
        }
        if active && self.incoming.len() < MAX_SOURCES {
            let mut api = self.rtc.direct_api();
            let mid = Mid::new();
            api.declare_media(mid, MediaKind::Audio);
            api.expect_stream_rx((source as u32).into(), None, mid, None);
            self.incoming.insert(mid, source);
        }
    }
    pub fn step(&mut self, now: Instant) -> Result<()> {
        self.rtc.handle_input(Input::Timeout(now))?;
        self.video.flush(&mut self.rtc);
        ensure!(self.rtc.is_alive(), "Видеочат отключился");
        Ok(())
    }
    pub fn input(
        &mut self,
        now: Instant,
        remote: SocketAddr,
        local: SocketAddr,
        bytes: &[u8],
    ) -> Result<()> {
        if self.permitted.contains(&remote)
            && bytes.len() <= 4096
            && let Ok(rx) = Receive::new(Protocol::Udp, remote, local, bytes)
        {
            self.rtc.handle_input(Input::Receive(now, rx))?;
        }
        Ok(())
    }
    pub fn send(&mut self, now: Instant, time: u64, frame: Vec<u8>, level: f32) -> Result<()> {
        if !self.connected || self.lost {
            return Ok(());
        }
        let volume = (20. * level.clamp(0.000001, 1.).log10())
            .round()
            .clamp(-127., 0.) as i8;
        let writer = self.rtc.writer(self.mid).context("Нет звукового канала")?;
        writer.audio_level(volume, volume > -49).write(
            111.into(),
            now,
            MediaTime::new(time, Frequency::FORTY_EIGHT_KHZ),
            frame,
        )?;
        Ok(())
    }
    pub(super) fn output(&mut self) -> Result<OutputEvent> {
        for _ in 0..512 {
            match self.rtc.poll_output()? {
                Output::Timeout(at) => return Ok(OutputEvent::Wait(at)),
                Output::Transmit(tx) if self.permitted.contains(&tx.destination) => {
                    return Ok(OutputEvent::Packet(tx));
                }
                Output::Event(Event::Connected) => {
                    self.video.control_channel(&mut self.rtc);
                    self.connected = true;
                    self.lost = false;
                    return Ok(OutputEvent::Ready);
                }
                Output::Event(Event::IceConnectionStateChange(state)) if self.connected => {
                    let lost = state == IceConnectionState::Disconnected;
                    if self.lost != lost {
                        self.lost = lost;
                        return Ok(OutputEvent::Link(!lost));
                    }
                }
                Output::Event(Event::KeyframeRequest(req))
                    if self.video.own_mid() == Some(req.mid) =>
                {
                    return Ok(OutputEvent::Keyframe);
                }
                Output::Event(Event::ChannelOpen(id, _)) => {
                    self.video.ready(id, true);
                    self.video.flush(&mut self.rtc);
                }
                Output::Event(Event::ChannelClose(id)) => self.video.ready(id, false),
                Output::Event(Event::MediaData(d))
                    if self.connected && d.params.spec().codec == Codec::H264 =>
                {
                    if let Some(p) = self.video.packet(d) {
                        return Ok(OutputEvent::Picture(p));
                    }
                }
                Output::Event(Event::MediaData(d))
                    if self.connected
                        && d.params.spec().codec == Codec::Opus
                        && d.data.len() <= 1275 =>
                {
                    if let Some(source) = self.incoming.get(&d.mid) {
                        return Ok(OutputEvent::Voice(
                            *source,
                            d.time.rebase(Frequency::FORTY_EIGHT_KHZ).numer(),
                            d.data,
                        ));
                    }
                }
                _ => (),
            }
        }
        bail!("Слишком много событий соединения")
    }
}
impl Drop for Peer {
    fn drop(&mut self) {
        self.rtc.disconnect()
    }
}
#[cfg(test)]
mod tests;
