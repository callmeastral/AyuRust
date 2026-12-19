use super::*;
use opus_pure::{Application, MAX_PACKET_BYTES, OpusDecoder, OpusEncoder};
use serde_json::json;

fn description(p: &Offer, addr: SocketAddr) -> Result<Value> {
    let local: Value = serde_json::from_str(&p.offer()?)?;
    assert_eq!(local["ssrc"], p.source);
    assert_ne!(p.source, 0);
    assert_eq!(local["fingerprints"][0]["setup"], "passive");
    assert!(local.get("candidates").is_none());
    assert!(local.get("ssrc-groups").is_none());
    Ok(json!({"transport":{
        "ufrag":local["ufrag"],"pwd":local["pwd"],"fingerprints":local["fingerprints"],
        "candidates":[{"ip":addr.ip().to_string(),"port":addr.port().to_string(),
            "protocol":"udp","component":"1","type":"host","priority":"126"}]
    }}))
}
#[test]
fn media_server_requires_a_digest_and_public_udp_routes() -> Result<()> {
    let peer = Offer::new(false)?;
    for ip in [
        "127.0.0.1",
        "192.168.0.1",
        "::1",
        "::ffff:127.0.0.1",
        "169.254.169.254",
        "224.0.0.1",
        "0.0.0.0",
    ] {
        let v = description(&peer, SocketAddr::new(ip.parse()?, 8443))?;
        assert!(Server::parse(&v.to_string()).is_err());
    }
    let mut value = description(&peer, "149.154.167.50:8443".parse()?)?;
    assert!(Server::parse(&value.to_string()).is_ok());
    value["transport"]["candidates"][0]["protocol"] = json!("tcp");
    assert!(Server::parse(&value.to_string()).is_err());
    value["transport"]["candidates"][0]["protocol"] = json!("udp");
    value["transport"]["fingerprints"][0]["hash"] = json!("sha-1");
    assert!(Server::parse(&value.to_string()).is_err());
    assert!(Server::parse(r#"{"stream":true}"#).is_err());
    Ok(())
}
fn simulated(now: Instant, wrong_certificate: bool) -> Result<(usize, usize)> {
    // No OS sockets. These addresses only label datagrams in memory.
    let la: SocketAddr = "149.154.167.50:49834".parse()?;
    let ra: SocketAddr = "149.154.167.51:8443".parse()?;
    let first = Offer::new(false)?;
    let second = Offer::new(false)?;
    let client = Server::parse(&description(&first, la)?.to_string())?;
    let mut server = Server::parse(&description(&second, ra)?.to_string())?;
    if wrong_certificate {
        server.fingerprint.bytes[2] ^= 0x80;
    }
    let mut left = Peer::new(now, first, &server);
    let mut right = Peer::new(now, second, &client);
    left.speaker(right.source, true);
    right.speaker(left.source, true);
    left.connect(&[la], server)?;
    right.negotiate(&[ra], client, true)?;
    let local_source = left.source;
    let remote_source = right.source;
    let mut clients = [left, right];
    let mut frames = [0, 0];
    let mut enc = OpusEncoder::new(48_000, 1, Application::Voip)?;
    let mut dec = [OpusDecoder::new(48_000, 1)?, OpusDecoder::new(48_000, 1)?];
    let mut pcm = [0f32; 960];
    let mut encoded = [0u8; MAX_PACKET_BYTES];
    let mut voice = 0u64;
    let mut energy = [0f32; 2];
    for tick in 0..2500u64 {
        let time = now + Duration::from_millis(2 * tick);
        if clients.iter().all(|c| c.connected) && tick % 10 == 0 {
            if wrong_certificate {
                panic!("A peer was accepted with the wrong DTLS certificate");
            }
            for (i, x) in pcm.iter_mut().enumerate() {
                *x = 0.23 * ((voice + i as u64) as f32 * 0.064).sin();
            }
            let n = enc.encode(&pcm, 960, &mut encoded)?;
            for peer in &mut clients {
                peer.send(time, voice, encoded[..n].to_vec(), 0.22)?;
            }
            voice += 960;
        }
        for i in 0..2 {
            let c = &mut clients[i];
            c.step(time)?;
            loop {
                match clients[i].output()? {
                    OutputEvent::Wait(at) => {
                        assert!(at >= time);
                        break;
                    }
                    OutputEvent::Packet(packet) => {
                        assert_eq!(packet.destination, if i == 0 { ra } else { la });
                        clients[1 - i].input(
                            time,
                            packet.source,
                            packet.destination,
                            &packet.contents,
                        )?;
                    }
                    OutputEvent::Ready => (),
                    OutputEvent::Keyframe | OutputEvent::Picture(_) => {
                        panic!("audio-only call received video")
                    }
                    OutputEvent::Link(up) => assert!(up),
                    OutputEvent::Voice(source, _, bytes) => {
                        assert_eq!(source, if i == 0 { remote_source } else { local_source });
                        let n = dec[i].decode(&bytes, 960, &mut pcm)?;
                        assert_eq!(n, 960);
                        energy[i] += pcm.iter().map(|x| x * x).sum::<f32>();
                        frames[i] += 1;
                    }
                }
            }
        }
        if frames[0] >= 25 && frames[1] >= 25 {
            break;
        }
    }
    if !wrong_certificate {
        assert!(energy.iter().all(|&v| v > 42.), "{frames:?} {energy:?}");
    }
    Ok((frames[0], frames[1]))
}
#[test]
fn sfu_audio_handshake_and_duplex_voice_without_devices() -> Result<()> {
    let (a, b) = simulated(Instant::now(), false)?;
    assert!(a >= 25 && b >= 25, "{a} {b}");
    Ok(())
}
#[test]
fn a_different_dtls_identity_never_opens_the_audio_path() {
    if let Ok(bytes) = simulated(Instant::now(), true) {
        assert_eq!(bytes, (0, 0));
    }
}

#[test]
fn dynamic_h264_and_retransmission_mapping_do_not_alias_opus() {
    let caps = |pt: u8, mode: u8| {
        json!({"payload-types":[
            {"id":100,"name":"VP8","clockrate":90000},
            {"id":pt,"name":"h264","clockrate":90000,"parameters":{"profile-level-id":"42E01F","packetization-mode":mode}},
            {"id":119,"name":"rtx","parameters":{"apt":pt.to_string()}}
        ]})
    };
    assert_eq!(
        H264::parse(&caps(113, 1)),
        Some(H264 {
            pt: 113,
            profile: 0x42e01f,
            rtx: Some(119)
        })
    );
    for pt in [20, 100, 111, 119, 157] {
        assert!(H264::parse(&caps(pt, 1)).is_none());
    }
    assert!(H264::parse(&caps(104, 0)).is_none());
    let mut payload = caps(104, 1);
    payload["payload-types"][2]["parameters"]["apt"] = json!(107);
    assert_eq!(H264::parse(&payload).unwrap().rtx, None);
}
#[test]
fn a_subscription_cannot_override_an_audio_stream_or_pair_with_it() -> Result<()> {
    use crate::voip::room::Track;
    let own = Offer::new(false)?;
    let mut server = Server::parse(
        &description(&Offer::new(false)?, "149.154.167.51:443".parse()?)?.to_string(),
    )?;
    server.video = Some(H264 {
        pt: 104,
        profile: 0x42e01f,
        rtx: Some(105),
    });
    let mut p = Peer::new(Instant::now(), own, &server);
    let speaker = p.source.wrapping_add(3).max(1);
    p.speaker(speaker, true);
    let mut feed = Track {
        endpoint: "movie".into(),
        layers: vec![(p.source, None)],
    };
    assert!(!p.tune(std::slice::from_ref(&feed)));
    feed.layers = vec![(1234, Some(speaker))];
    assert!(!p.tune(&[feed]));
    assert_eq!(p.incoming.len(), 1);
    Ok(())
}
