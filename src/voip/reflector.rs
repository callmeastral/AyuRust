//! Telegram UDP reflector framing. The authenticated candidate name is a
//! rendezvous token. It is never sent to the OS resolver or used as an IP.
use anyhow::{Context, Result, ensure};
use std::{
    net::SocketAddr,
    time::{Duration, Instant},
};
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;
const SERVICE: [u8; 12] = [0xff; 12];

/// Addresses in TEST-NET-1 and TEST-NET-2 are used only *inside* ICE to
/// distinguish paths on the same port. They cannot pass the socket filter.
#[derive(Clone, Copy)]
pub(super) struct Alias {
    index: u8,
    port: u16,
    own: u32,
    other: Option<u32>,
}
impl Alias {
    pub fn local(&self) -> SocketAddr {
        SocketAddr::from(([192, 0, 2, self.index], self.port))
    }
    pub fn remote(&self) -> SocketAddr {
        SocketAddr::from(([198, 51, 100, self.index], self.port))
    }
    pub fn name(&self) -> String {
        format!("reflector-{}-{}.reflector", self.index, self.own)
    }
    pub fn bind(&mut self, host: &str, port: u16) -> Option<SocketAddr> {
        let (id, token) = host
            .strip_prefix("reflector-")?
            .strip_suffix(".reflector")?
            .split_once('-')?;
        if id.parse::<u8>().ok()? != self.index
            || port != self.port
            || !token.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        let remote = token.parse::<u32>().ok()?;
        if remote == 0 || remote == self.own || self.other.is_some_and(|a| a != remote) {
            return None;
        }
        self.other = Some(remote);
        Some(self.remote())
    }
    pub fn matches(&self, route: &Self) -> bool {
        self.index == route.index && self.own == route.own && self.port == route.port
    }
}
pub(super) struct Reflector {
    pub alias: Alias,
    prefix: Zeroizing<[u8; 12]>,
    pub ready: bool,
    again: Instant,
}
impl Reflector {
    pub fn new(index: u8, port: u16, tag: &[u8], now: Instant) -> Result<Self> {
        ensure!(
            index > 0 && port > 0 && tag.len() == 16,
            "Неверные параметры сервера звонков"
        );
        let own = getrandom::u32()
            .ok()
            .context("Недоступен системный генератор")?
            .max(1);
        let alias = Alias {
            index,
            port,
            own,
            other: None,
        };
        Ok(Self {
            alias,
            prefix: Zeroizing::new(tag[..12].try_into().unwrap()),
            ready: false,
            again: now,
        })
    }
    fn envelope(&self, destination: u32) -> Vec<u8> {
        let mut out = Vec::with_capacity(64);
        out.extend_from_slice(self.prefix.as_ref());
        out.extend_from_slice(&destination.to_le_bytes());
        out
    }
    pub fn poll(&mut self, now: Instant) -> Option<Vec<u8>> {
        if now < self.again {
            return None;
        }
        self.again = now + Duration::from_millis(if self.ready { 10_000 } else { 500 });
        let mut data = self.envelope(self.alias.own);
        data.extend_from_slice(&SERVICE);
        data.extend_from_slice(&[0xfe, 255, 255, 255]);
        data.extend_from_slice(&123_u64.to_be_bytes());
        Some(data)
    }
    pub fn send(&self, alias: &Alias, peer: SocketAddr, frame: &[u8]) -> Option<Vec<u8>> {
        if !self.ready
            || !self.alias.matches(alias)
            || peer != alias.remote()
            || frame.is_empty()
            || frame.len() > 4096
        {
            return None;
        }
        let mut out = self.envelope(alias.other?);
        out.reserve(8 + frame.len() + 3);
        out.extend_from_slice(&alias.own.to_le_bytes());
        out.extend_from_slice(&(frame.len() as u32).to_be_bytes());
        out.extend_from_slice(frame);
        out.resize(out.len().next_multiple_of(4), 0);
        Some(out)
    }
    pub fn receive<'a>(
        &mut self,
        alias: Option<&Alias>,
        data: &'a [u8],
    ) -> Option<(SocketAddr, &'a [u8])> {
        if data.len() < 16
            || data.len() > 8192
            || self.prefix.as_ref().ct_eq(&data[..12]).unwrap_u8() != 1
        {
            return None;
        }
        self.ready = true;
        if data.len() <= 24 || data[16..].starts_with(&SERVICE) {
            return None;
        }
        let alias = alias?;
        let destination = u32::from_le_bytes(data[12..16].try_into().ok()?);
        let sender = u32::from_le_bytes(data[16..20].try_into().ok()?);
        let size = u32::from_be_bytes(data[20..24].try_into().ok()?) as usize;
        if !self.alias.matches(alias)
            || destination != alias.own
            || Some(sender) != alias.other
            || !(1..=4096).contains(&size)
            || data.len() != (24 + size).next_multiple_of(4)
        {
            return None;
        }
        Some((alias.remote(), &data[24..24 + size]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn framing_is_bound_to_route_and_peer_and_strips_padding() {
        let t = Instant::now();
        let mut a = Reflector::new(3, 443, &[9; 16], t).unwrap();
        let mut b = Reflector::new(3, 443, &[9; 16], t).unwrap();
        a.alias.own = 0x78563412;
        b.alias.own = 0x11223344;
        let hello = a.poll(t).unwrap();
        assert_eq!(hello.len(), 40);
        assert_eq!(&hello[12..16], &[0x12, 0x34, 0x56, 0x78]);
        assert!(a.poll(t).is_none());
        a.receive(None, &hello);
        let reply = b.poll(t).unwrap();
        b.receive(None, &reply);
        let mut x = a.alias;
        let mut y = b.alias;
        assert!(x.bind("reflector-3-123.reflector.invalid", 443).is_none());
        assert!(x.bind(&b.alias.name(), 444).is_none());
        assert!(x.bind("reflector-2-1.reflector", 443).is_none());
        let address = x.bind(&b.alias.name(), 443).unwrap();
        y.bind(&a.alias.name(), 443).unwrap();
        let mut tx = a.send(&x, address, &[1, 3, 5]).unwrap();
        assert_eq!(
            &tx[12..],
            &[
                0x44, 0x33, 0x22, 0x11, 0x12, 0x34, 0x56, 0x78, 0, 0, 0, 3, 1, 3, 5, 0
            ]
        );
        assert_eq!(
            b.receive(Some(&y), &tx),
            Some((y.remote(), [1, 3, 5].as_slice()))
        );
        for byte in [0, 12, 16, 21] {
            tx[byte] ^= 1;
            assert!(b.receive(Some(&y), &tx).is_none());
            tx[byte] ^= 1;
        }
        for n in 0..tx.len() {
            assert!(b.receive(Some(&y), &tx[..n]).is_none())
        }
    }
}
