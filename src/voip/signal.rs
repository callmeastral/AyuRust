//! Telegram reference protocol 10.0.0. The authenticated signaling channel
//! carries descriptions and ICE candidates, not RTP. See
//! https://core.telegram.org/api/end-to-end/video-calls
use aes::cipher::{KeyIvInit, StreamCipher};
use anyhow::{Result, ensure};
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant};
use subtle::ConstantTimeEq;
use zeroize::{Zeroize, Zeroizing};
type Secret = Zeroizing<[u8; 256]>;
type Clear = Zeroizing<Vec<u8>>;
const ONE: u32 = 1 << 31;
const RELIABLE: u32 = 1 << 30;
const INDEX: u32 = RELIABLE - 1;
const ACK: u8 = 255;
const EMPTY: u8 = 254;
const DATA: u8 = 127;
const MAX_PACKET: usize = 16 * 1024;
const MAX_PAYLOAD: usize = MAX_PACKET - 16 - 5 - 9;
const MAX_PENDING: usize = 48;
const RETRY: Duration = Duration::from_millis(900);

pub(super) struct Received {
    pub messages: Vec<Clear>,
    pub ack: Option<Vec<u8>>,
}
struct Pending {
    serial: u32,
    frame: Clear,
    sent: Instant,
    attempts: u8,
}
#[derive(Default)]
struct Window {
    high: u32,
    seen: u64,
}
impl Window {
    fn take(&mut self, id: u32) -> bool {
        if id == 0 || id.saturating_add(64) <= self.high {
            return false;
        }
        if id > self.high {
            self.seen = self.seen.checked_shl(id - self.high).unwrap_or(0);
            self.high = id;
        }
        let bit = 1_u64 << (self.high - id);
        if self.seen & bit != 0 {
            return false;
        }
        self.seen |= bit;
        true
    }
}

fn tag(key: &[u8; 256], body: &[u8], x: usize) -> [u8; 16] {
    let digest = Sha256::new()
        .chain_update(&key[x + 88..x + 120])
        .chain_update(body)
        .finalize();
    digest[8..24].try_into().unwrap()
}

fn stream(key: &[u8; 256], body: &mut [u8], tag: &[u8; 16], x: usize) {
    let mut a = Sha256::new()
        .chain_update(tag)
        .chain_update(&key[x..x + 36])
        .finalize();
    let mut b = Sha256::new()
        .chain_update(&key[x + 40..x + 76])
        .chain_update(tag)
        .finalize();
    let mut session = Zeroizing::new([0u8; 32]);
    session[..8].copy_from_slice(&a[..8]);
    session[8..24].copy_from_slice(&b[8..24]);
    session[24..].copy_from_slice(&a[24..]);
    let mut iv = Zeroizing::new([0u8; 16]);
    iv[..4].copy_from_slice(&b[..4]);
    iv[4..12].copy_from_slice(&a[8..16]);
    iv[12..].copy_from_slice(&b[24..28]);
    a.as_mut_slice().zeroize();
    b.as_mut_slice().zeroize();
    ctr::Ctr128BE::<aes::Aes256>::new((&*session).into(), (&*iv).into()).apply_keystream(body)
}
enum Part<'a> {
    Data(u32, &'a [u8]),
    Confirm(u32),
    Empty,
}
fn parse(mut clear: &[u8]) -> Option<(u32, Vec<Part<'_>>)> {
    let first = u32::from_be_bytes(clear.get(..4)?.try_into().ok()?) & INDEX;
    let mut parts = Vec::new();
    while !clear.is_empty() {
        if parts.len() >= 256 {
            return None;
        }
        let seq = u32::from_be_bytes(clear.get(..4)?.try_into().ok()?);
        let kind = *clear.get(4)?;
        let single = seq & ONE != 0;
        if seq & INDEX == 0 || single && !parts.is_empty() {
            return None;
        }
        clear = &clear[5..];
        let item = match kind {
            EMPTY if parts.is_empty() => Part::Empty,
            ACK if !parts.is_empty() => Part::Confirm(seq),
            DATA => {
                let len = u32::from_be_bytes(clear.get(..4)?.try_into().ok()?) as usize;
                if len == 0 || len > MAX_PACKET {
                    return None;
                }
                let buf = clear.get(4..4 + len)?;
                clear = &clear[4 + len..];
                Part::Data(seq, buf)
            }
            _ => return None,
        };
        if single && !clear.is_empty() {
            return None;
        }
        parts.push(item);
    }
    Some((first, parts))
}
pub(super) struct Signal {
    key: Secret,
    outgoing: bool,
    issued: u32,
    packets: Window,
    delivered: Window,
    pending: Vec<Pending>,
}
impl Signal {
    pub fn new(key: Secret, outgoing: bool) -> Self {
        Self {
            key,
            outgoing,
            issued: 0,
            packets: Window::default(),
            delivered: Window::default(),
            pending: Vec::new(),
        }
    }
    fn serial(&mut self) -> Option<u32> {
        if self.issued >= INDEX {
            return None;
        }
        self.issued += 1;
        Some(self.issued)
    }
    fn seal(&self, plain: &[u8]) -> Vec<u8> {
        let x = if self.outgoing { 128 } else { 136 };
        let mut wire = Vec::with_capacity(plain.len() + 16);
        let mac = tag(&self.key, plain, x);
        wire.extend_from_slice(&mac);
        wire.extend_from_slice(plain);
        stream(&self.key, &mut wire[16..], &mac, x);
        wire
    }
    pub fn send(&mut self, body: &[u8], now: Instant) -> Result<Vec<u8>> {
        ensure!(
            !body.is_empty() && body.len() <= MAX_PAYLOAD,
            "Неверный размер сообщения звонка"
        );
        ensure!(
            self.pending.len() < MAX_PENDING,
            "Не получены подтверждения связи"
        );
        let serial = self
            .serial()
            .ok_or_else(|| anyhow::anyhow!("Исчерпаны номера пакетов"))?
            | RELIABLE;
        let mut frame = Clear::new(Vec::with_capacity(body.len() + 9));
        frame.extend_from_slice(&serial.to_be_bytes());
        frame.push(DATA);
        frame.extend_from_slice(&(body.len() as u32).to_be_bytes());
        frame.extend_from_slice(body);
        let packet = self.seal(&frame);
        self.pending.push(Pending {
            serial,
            frame,
            sent: now,
            attempts: 1,
        });
        Ok(packet)
    }
    pub fn receive(&mut self, wire: &[u8]) -> Option<Received> {
        if !(21..=128 * 1024).contains(&wire.len()) {
            return None;
        }
        let mac = wire[..16].try_into().ok()?;
        let mut clear = Clear::new(wire[16..].to_vec());
        let x = if self.outgoing { 136 } else { 128 };
        stream(&self.key, &mut clear, &mac, x);
        if !bool::from(tag(&self.key, &clear, x).ct_eq(&mac)) {
            return None;
        }
        // Validate the entire packet before it can affect replay and ACK state.
        let (counter, parts) = parse(&clear)?;
        if !self.packets.take(counter) {
            return None;
        }
        let mut messages = Vec::new();
        let mut response = Vec::new();
        for part in parts {
            match part {
                Part::Empty => {}
                Part::Confirm(seq) => self.pending.retain(|p| p.serial != seq),
                Part::Data(seq, bytes) => {
                    if seq & RELIABLE != 0 {
                        if response.is_empty() {
                            response.extend_from_slice(&self.serial()?.to_be_bytes());
                            response.push(EMPTY)
                        }
                        response.extend_from_slice(&seq.to_be_bytes());
                        response.push(ACK);
                    }
                    if self.delivered.take(seq & INDEX) {
                        messages.push(Clear::new(bytes.to_vec()))
                    }
                }
            }
        }
        Some(Received {
            messages,
            ack: (!response.is_empty()).then(|| self.seal(&response)),
        })
    }
    pub fn resend(&mut self, now: Instant) -> Result<Vec<Vec<u8>>> {
        let mut packets = Vec::new();
        for i in 0..self.pending.len() {
            if now.saturating_duration_since(self.pending[i].sent) < RETRY {
                continue;
            }
            ensure!(
                self.pending[i].attempts < 8,
                "Собеседник не подтвердил подключение"
            );
            let serial = self
                .serial()
                .ok_or_else(|| anyhow::anyhow!("Исчерпаны номера пакетов"))?;
            let p = &mut self.pending[i];
            p.sent = now;
            p.attempts += 1;
            let mut body = Clear::new(Vec::with_capacity(p.frame.len() + 5));
            body.extend_from_slice(&serial.to_be_bytes());
            body.push(EMPTY);
            body.extend_from_slice(&p.frame);
            packets.push(self.seal(&body));
        }
        Ok(packets)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pair() -> (Signal, Signal) {
        let key = std::array::from_fn(|i| i as u8);
        (
            Signal::new(Zeroizing::new(key), true),
            Signal::new(Zeroizing::new(key), false),
        )
    }
    fn hex(buf: &[u8]) -> String {
        buf.iter().map(|x| format!("{x:02x}")).collect()
    }
    #[test]
    fn reference_v10_independent_openssl_vectors_for_data_and_ack() {
        let (mut a, mut b) = pair();
        let packet = a.send(b"test payload", Instant::now()).unwrap();
        assert_eq!(
            hex(&packet),
            "1494afceae2a405e0dc388de1a2b04e674685e9274b8e66140b1bae58b3180a6ca93ea09f3"
        );
        let r = b.receive(&packet).unwrap();
        assert_eq!(r.messages[0].as_slice(), b"test payload");
        let ack = r.ack.unwrap();
        assert_eq!(
            hex(&ack),
            "751451120690aeb0becdf15c54012aa6d385839a5592a2ee4703"
        );
        let result = a.receive(&ack).unwrap();
        assert!(result.messages.is_empty() && result.ack.is_none() && a.pending.is_empty());
    }
    #[test]
    fn retransmissions_get_fresh_sequences_and_do_not_apply_media_twice() {
        let (mut a, mut b) = pair();
        let t = Instant::now();
        let first = a.send(b"offer", t).unwrap();
        let retry = a.resend(t + RETRY).unwrap().pop().unwrap();
        assert_ne!(first, retry);
        assert_eq!(b.receive(&retry).unwrap().messages.len(), 1);
        let late = b.receive(&first).unwrap();
        assert!(late.messages.is_empty());
        let _ = a.receive(&late.ack.unwrap()).unwrap();
        assert!(a.resend(t + RETRY * 2).unwrap().is_empty());
        assert!(b.receive(&retry).is_none());
    }
    #[test]
    fn voice_signal_integrity_direction_replay_and_resource_caps() {
        let (mut a, mut b) = pair();
        let t = Instant::now();
        let packet = a.send(b"candidate", t).unwrap();
        assert!(a.receive(&packet).is_none());
        for i in 0..packet.len() {
            let mut bad = packet.clone();
            bad[i] ^= 1;
            assert!(b.receive(&bad).is_none());
        }
        let malformed = a.seal(&[0, 0, 0, 1, DATA, 255, 255, 255, 255]);
        assert!(b.receive(&malformed).is_none());
        assert_eq!(b.receive(&packet).unwrap().messages.len(), 1);
        assert!(b.receive(&packet).is_none());
        assert!(a.send(&vec![0; MAX_PAYLOAD + 1], t).is_err());
        assert!(a.send(&[], t).is_err());
        let mut win = Window::default();
        assert!(win.take(69));
        assert!(win.take(6));
        assert!(!win.take(5));
        assert!(win.take(3200));
        assert!(!win.take(69));
    }
}
