use super::*;
use crate::voip::{agreement, signal::Signal};
use opus_pure::{Application, MAX_PACKET_BYTES, OpusDecoder, OpusEncoder};

fn exchange(a: &mut Media, b: &mut Media) -> Result<()> {
    let ag = agreement::test_exchange();
    let bg = agreement::test_exchange();
    let public = ag.public();
    let commitment = ag.commitment();
    let ash = ag.finish_outgoing(&bg.public())?;
    let bsh = bg.finish_incoming(&public, &commitment, ash.fingerprint)?;
    let mut left = Signal::new(ash.key, true);
    let mut right = Signal::new(bsh.key, false);
    let now = Instant::now();
    let mut answer = vec![];
    // Trickle in reverse order. The first candidate precedes the SDP.
    for document in a.begin()?.into_iter().rev() {
        assert!(
            ["192.168.37.", "192.0.2.", "198.51.100."]
                .iter()
                .all(|ip| !String::from_utf8_lossy(&document).contains(ip))
        );
        let encrypted = left.send(&document, now)?;
        let got = right.receive(&encrypted).unwrap();
        let _ = left.receive(&got.ack.unwrap()).unwrap();
        for msg in got.messages {
            answer.extend(b.message(&msg)?)
        }
    }
    assert!(answer.len() >= 2);
    for document in answer {
        assert!(
            ["192.168.37.", "192.0.2.", "198.51.100."]
                .iter()
                .all(|ip| !String::from_utf8_lossy(&document).contains(ip))
        );
        let encrypted = right.send(&document, now)?;
        let got = left.receive(&encrypted).unwrap();
        let _ = right.receive(&got.ack.unwrap()).unwrap();
        for msg in got.messages {
            assert!(a.message(&msg)?.is_empty())
        }
    }
    Ok(())
}

struct TestPeer {
    media: Media,
    decoder: OpusDecoder,
    encoder: OpusEncoder,
    hz: f32,
    sent: usize,
    frames: usize,
    energy: f64,
    muted: Option<bool>,
    pictures: Vec<Arc<[u8]>>,
    remote: bool,
    refresh: bool,
}
impl TestPeer {
    fn new(now: Instant, port: u16, outgoing: bool, hz: f32) -> Result<Self> {
        Self::configure(now, port, outgoing, hz, false)
    }
    fn configure(now: Instant, port: u16, outgoing: bool, hz: f32, video: bool) -> Result<Self> {
        let mut media = Media::with_video(now, outgoing, video);
        media.simulated = true;
        let address = SocketAddr::from(([127, 0, 0, 1], port));
        media.add_route(Candidate::host(address, "udp")?)?;
        let mut encoder = OpusEncoder::new(48000, 1, Application::Voip)?;
        encoder.bitrate_bps = 32_000;
        Ok(Self {
            media,
            decoder: OpusDecoder::new(48000, 1)?,
            encoder,
            hz,
            sent: 0,
            frames: 0,
            muted: None,
            pictures: vec![],
            remote: false,
            refresh: false,
            energy: 0.,
        })
    }
    fn speak(&mut self, now: Instant) -> Result<()> {
        let mut pcm = [0f32; 960];
        for (i, v) in pcm.iter_mut().enumerate() {
            *v = 0.33
                * (std::f32::consts::TAU * self.hz * ((self.sent * 960 + i) as f32 / 48000.)).sin()
        }
        let mut compressed = vec![0; MAX_PACKET_BYTES];
        let n = self.encoder.encode(&pcm, 960, &mut compressed)?;
        compressed.truncate(n);
        self.media
            .transmit(now, self.sent as u64 * 960, compressed)?;
        self.sent += 1;
        Ok(())
    }
    fn pump(
        &mut self,
        now: Instant,
        mut deliver: impl FnMut(Transmit) -> Result<()>,
    ) -> Result<()> {
        for _ in 0..128 {
            match self.media.output()? {
                MediaOut::Wait(at) => {
                    let _ = at.saturating_duration_since(now);
                    return Ok(());
                }
                MediaOut::Ready => {}
                MediaOut::RemoteVideo(on, rot) => {
                    assert_eq!(rot, 0);
                    self.remote = on;
                }
                MediaOut::Keyframe => self.refresh = true,
                MediaOut::Picture {
                    frame,
                    key,
                    contiguous,
                } => {
                    if self.pictures.is_empty() {
                        assert!(key)
                    } else {
                        assert!(contiguous)
                    }
                    self.pictures.push(frame);
                }
                MediaOut::Write(tx) => deliver(tx)?,
                MediaOut::Muted(value) => self.muted = Some(value),
                MediaOut::Opus(_, frame) => {
                    let mut pcm = [0f32; 960];
                    assert_eq!(self.decoder.decode(&frame, 960, &mut pcm)?, 960);
                    self.energy += pcm.iter().map(|&v| (v as f64).powi(2)).sum::<f64>();
                    self.frames += 1;
                }
            }
        }
        bail!("media did not drain")
    }
}
fn simulate() -> Result<()> {
    let start = Instant::now();
    let mut a = TestPeer::new(start, 51001, true, 440.)?;
    let mut b = TestPeer::new(start, 51002, false, 880.)?;
    exchange(&mut a.media, &mut b.media)?;
    a.media.mute(true);
    for tick in 0..1500 {
        let now = start + Duration::from_millis(tick * 5);
        a.media.step(now)?;
        b.media.step(now)?;
        a.pump(now, |tx| {
            b.media.input(now, tx.source, tx.destination, &tx.contents)
        })?;
        b.pump(now, |tx| {
            a.media.input(now, tx.source, tx.destination, &tx.contents)
        })?;
        if a.media.connected && b.media.connected && tick % 4 == 0 && a.sent < 50 {
            a.speak(now)?;
            b.speak(now)?;
        }
        if a.frames == 50 && b.frames == 50 {
            break;
        }
    }
    println!(
        "in-memory Opus: left {}/{} right {}/{} frames, energy {:.1}/{:.1}",
        a.frames, b.sent, b.frames, a.sent, a.energy, b.energy
    );
    assert!(a.media.connected && b.media.connected);
    assert_eq!(b.muted, Some(true));
    assert_eq!(a.muted, Some(false));
    assert_eq!((a.frames, b.frames), (50, 50));
    assert!(a.energy > 10. && b.energy > 10.);
    Ok(())
}
#[test]
fn in_memory_duplex_webrtc_with_encrypted_signaling_dtls_srtp_opus() {
    std::thread::Builder::new()
        .stack_size(12 * 1024 * 1024)
        .spawn(simulate)
        .unwrap()
        .join()
        .unwrap()
        .unwrap();
}

#[test]
fn dtls_close_is_visible_even_without_an_enabled_microphone() {
    let mut media = Media::new(Instant::now(), true);
    media.mute(true);
    assert!(media.alive());
    media.rtc.disconnect();
    assert!(!media.alive());
}

#[cfg(windows)]
fn video_duplex() -> Result<()> {
    use crate::video::{H264Decoder, H264Encoder};
    use eframe::egui::{Color32, ColorImage};
    let start = Instant::now();
    let mut a = TestPeer::configure(start, 51001, true, 440., true)?;
    let mut b = TestPeer::configure(start, 51002, false, 880., true)?;
    let mut enc = H264Encoder::new([512, 512])?;
    let mut dec = H264Decoder::new()?;
    a.media.camera(true);
    exchange(&mut a.media, &mut b.media)?;
    let mut sent = 0;
    let mut queried = false;
    for tick in 0..1000 {
        let now = start + Duration::from_millis(tick * 10);
        a.media.step(now)?;
        b.media.step(now)?;
        a.pump(now, |tx| {
            b.media.input(now, tx.source, tx.destination, &tx.contents)
        })?;
        b.pump(now, |tx| {
            a.media.input(now, tx.source, tx.destination, &tx.contents)
        })?;
        if a.media.connected && b.media.connected {
            if tick % 2 == 0 && a.sent < 50 {
                a.speak(now)?;
                b.speak(now)?;
            }
            if tick % 3 == 0 && sent < 24 && a.media.supports_video() {
                let image = ColorImage::new(
                    [512, 512],
                    (0..512 * 512)
                        .map(|i| {
                            if i % 512 < 30 + sent * 9 {
                                Color32::RED
                            } else {
                                Color32::BLUE
                            }
                        })
                        .collect(),
                );
                if let Some(frame) = enc.frame(&image, a.refresh)? {
                    a.media.transmit_picture(now, sent * 3000, frame)?;
                    sent += 1;
                }
            }
            if b.pictures.len() >= 4 && !queried {
                b.media.refresh();
                queried = true;
            }
        }
        if b.pictures.len() >= 24 && a.frames == 50 && b.frames == 50 {
            break;
        }
    }
    let mut rendered = 0;
    for packet in &b.pictures {
        if let Some(image) = dec.frame(packet)? {
            assert!(image[(14, 32)].r() > 180 && image[(480, 460)].b() > 175);
            rendered += 1;
        }
    }
    println!(
        "Duplex Opus {}/{} H264 {sent} sent / {} reassembled / {rendered} rendered, PLI {}",
        a.frames,
        b.frames,
        b.pictures.len(),
        a.refresh
    );
    assert_eq!((a.frames, b.frames), (50, 50));
    assert_eq!(sent, 24);
    assert_eq!(b.pictures.len(), 24);
    assert!(rendered >= 20 && b.remote && !a.remote && a.refresh);
    Ok(())
}
#[cfg(windows)]
#[test]
fn webrtc_camera_and_audio_stay_in_separate_tracks_and_honor_pli() {
    std::thread::Builder::new()
        .stack_size(12 * 1024 * 1024)
        .spawn(video_duplex)
        .unwrap()
        .join()
        .unwrap()
        .unwrap();
}
#[test]
fn private_and_link_local_ice_candidates_never_leave_the_parser() {
    let mut m = Media::new(Instant::now(), false);
    for ip in [
        "127.0.0.1",
        "0.0.0.0",
        "192.168.0.1",
        "100.64.0.9",
        "169.254.2.5",
        "::1",
        "fc00::4",
        "::ffff:192.168.0.1",
    ] {
        let addr = SocketAddr::new(ip.parse().unwrap(), 45000);
        assert!(!public(addr));
        m.remote(&format!(
            "candidate:11 1 udp 2113929471 {ip} 45000 typ relay"
        ));
    }
    assert!(m.permitted.is_empty());
    assert!(
        m.description("v=0\r\na=candidate:11 1 udp 2113929471 192.168.0.5 7777 typ relay\r\n")
            .is_err()
    );
    assert!(m.permitted.is_empty());
}

mod through_turn {
    use super::*;
    use crate::voip::relay::{Relay, Server, clock};
    use std::collections::VecDeque;
    use turn_server_proto::{
        api::{Transmit as Datagram, TurnServerApi, TurnServerPollRet},
        server::TurnServer,
        types::TransportType::Udp,
    };
    struct Path {
        local: SocketAddr,
        public: SocketAddr,
        client: Relay,
        server: TurnServer,
        wire: VecDeque<Datagram<Vec<u8>>>,
        forwarded: usize,
        lose_first: bool,
    }
    impl Path {
        fn new(id: u8) -> Result<Self> {
            // Synthetic addresses for a virtual network. No sockets or name resolution.
            let addr = SocketAddr::from(([45, 31, 67, id], 3478));
            let local = SocketAddr::from(([192, 168, 37, id], 45000));
            let public = SocketAddr::new(addr.ip(), 40000 + id as u16);
            let mut server = TurnServer::new(Udp, addr, "test.invalid".into());
            server.add_user("fixture".into(), "example".into());
            let client = Relay::new(
                local,
                &Server {
                    addr,
                    user: Zeroizing::new("fixture".into()),
                    password: Zeroizing::new("example".into()),
                },
            )?;
            Ok(Self {
                local,
                public,
                client,
                server,
                wire: VecDeque::new(),
                forwarded: 0,
                lose_first: id == 2,
            })
        }
        fn deliver(&mut self, tx: Datagram<Vec<u8>>, to: &mut Path, now: Instant) {
            if tx.to == self.local {
                assert_eq!(tx.from, self.server.listen_address());
                self.client.receive(&tx.data, now);
            } else {
                assert_eq!(tx.from, self.public);
                assert_eq!(tx.to, to.public);
                to.wire.push_back(tx);
                self.forwarded += 1;
            }
        }
        fn step(&mut self, to: &mut Path, now: Instant) -> Result<()> {
            self.client.step(now)?;
            while let Some(data) = self.client.pop() {
                if std::mem::take(&mut self.lose_first) {
                    continue;
                }
                self.wire.push_back(Datagram {
                    transport: Udp,
                    from: self.local,
                    to: self.server.listen_address(),
                    data,
                });
            }
            while let Some(tx) = self.wire.pop_front() {
                if let Some(reply) = self.server.recv(tx, clock(now)) {
                    self.deliver(reply.build(), to, now);
                }
            }
            for _ in 0..16 {
                match self.server.poll(clock(now)) {
                    TurnServerPollRet::AllocateSocket {
                        transport,
                        listen_addr,
                        client_addr,
                        allocation_transport,
                        family,
                    } => {
                        self.server.allocated_socket(
                            transport,
                            listen_addr,
                            client_addr,
                            allocation_transport,
                            family,
                            Ok(self.public),
                            clock(now),
                        );
                    }
                    TurnServerPollRet::WaitUntil(_) => break,
                    TurnServerPollRet::SocketClose { .. } => {}
                    _ => bail!("unexpected stream"),
                }
            }
            while let Some(tx) = self.server.poll_transmit(clock(now)) {
                self.deliver(tx, to, now)
            }
            Ok(())
        }
        fn open(&mut self, peer: &mut TestPeer) -> Result<()> {
            assert_eq!(self.client.address, Some(self.public));
            peer.media = Media::new(Instant::now(), peer.media.outgoing);
            peer.media
                .add_route(Candidate::relayed(self.public, self.local, "udp")?)
        }
        fn pump(&mut self, peer: &mut TestPeer, to: &mut Path, now: Instant) -> Result<()> {
            self.client.accept(&peer.media.permitted, now);
            self.step(to, now)?;
            while let Some((source, data)) = self.client.pull() {
                peer.media.input(now, source, self.public, &data)?;
            }
            peer.media.step(now)?;
            peer.pump(now, |tx| {
                assert_eq!(tx.source, self.public);
                self.client.send(tx.destination, &tx.contents, now);
                Ok(())
            })
        }
    }
    fn run() -> Result<()> {
        let start = Instant::now();
        let mut x = Path::new(1)?;
        let mut y = Path::new(2)?;
        let mut a = TestPeer::new(start, 10000, true, 600.)?;
        let mut b = TestPeer::new(start, 10001, false, 1200.)?;
        let mut active = false;
        for i in 0..2200 {
            let now = start + Duration::from_millis(i * 5);
            if !active {
                x.step(&mut y, now)?;
                y.step(&mut x, now)?;
                if x.client.address.is_some() && y.client.address.is_some() {
                    x.open(&mut a)?;
                    y.open(&mut b)?;
                    exchange(&mut a.media, &mut b.media)?;
                    active = true;
                }
                continue;
            }
            x.pump(&mut a, &mut y, now)?;
            y.pump(&mut b, &mut x, now)?;
            if a.media.connected && b.media.connected && i % 4 == 0 && a.sent < 50 {
                a.speak(now)?;
                b.speak(now)?;
            }
            if a.frames == 50 && b.frames == 50 {
                break;
            }
        }
        let end = start + Duration::from_secs(12);
        x.client.close(end);
        y.client.close(end);
        println!(
            "TURN synthetic delivered {}/{} audio frames, relay sends {}/{}",
            a.frames, b.frames, x.forwarded, y.forwarded
        );
        assert!(active && x.forwarded > 50 && y.forwarded > 50);
        assert_eq!((a.frames, b.frames), (50, 50));
        assert!(a.energy > 10. && b.energy > 10.);
        Ok(())
    }
    #[test]
    fn authenticated_duplex_relays_recover_from_lost_allocation() {
        std::thread::Builder::new()
            .stack_size(12 * 1024 * 1024)
            .spawn(run)
            .unwrap()
            .join()
            .unwrap()
            .unwrap();
    }
}

use crate::voip::reflector::Reflector;
fn loop_reflector() -> Result<()> {
    let now = Instant::now();
    let mut a = TestPeer::new(now, 51001, true, 220.)?;
    let mut b = TestPeer::new(now, 51002, false, 440.)?;
    let mut x = Reflector::new(1, 443, &[4; 16], now)?;
    let mut y = Reflector::new(1, 443, &[4; 16], now)?;
    for (p, r) in [(&mut a, &mut x), (&mut b, &mut y)] {
        let hello = r.poll(now).unwrap();
        r.receive(None, &hello);
        p.media = Media::new(now, p.media.outgoing);
        p.media.add_reflector(r.alias)?;
    }
    exchange(&mut a.media, &mut b.media)?;
    for tick in 0..1000 {
        let now = now + Duration::from_millis(tick * 5);
        a.media.step(now)?;
        b.media.step(now)?;
        {
            let (p, q, src, dst) = (&mut a, &mut b, &x, &mut y);
            let local = p.media.aliases[0];
            let remote = q.media.aliases[0];
            p.pump(now, |tx| {
                let wire = src.send(&local, tx.destination, &tx.contents).unwrap();
                let (from, body) = dst.receive(Some(&remote), &wire).unwrap();
                q.media.input(now, from, remote.local(), body)
            })?;
        }
        let local = b.media.aliases[0];
        let remote = a.media.aliases[0];
        b.pump(now, |tx| {
            let wire = y.send(&local, tx.destination, &tx.contents).unwrap();
            let (from, body) = x.receive(Some(&remote), &wire).unwrap();
            a.media.input(now, from, remote.local(), body)
        })?;
        if a.media.connected && b.media.connected && tick % 4 == 0 && a.sent < 50 {
            a.speak(now)?;
            b.speak(now)?;
        }
        if a.frames == 50 && b.frames == 50 {
            break;
        }
    }
    println!(
        "Telegram UDP framing synthetic: {}/{} audio frames",
        a.frames, b.frames
    );
    assert_eq!((a.frames, b.frames), (50, 50));
    assert!(a.energy > 10. && b.energy > 10.);
    Ok(())
}
#[test]
fn reflected_voice_never_needs_hostname_lookup_or_public_ice() {
    std::thread::Builder::new()
        .stack_size(12 * 1024 * 1024)
        .spawn(loop_reflector)
        .unwrap()
        .join()
        .unwrap()
        .unwrap();
}
