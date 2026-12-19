//! Only Telegram-provided endpoints can open a socket. Candidate strings
//! supplied by the other caller are never used with bind/connect/send_to.
use super::{
    media::{Media, public},
    reflector::Reflector,
    relay::{Relay, Server},
};
use anyhow::{Context, Result, ensure};
use grammers_client::tl::enums::PhoneConnection;
use std::{
    io::ErrorKind,
    net::{IpAddr, SocketAddr, UdpSocket},
    time::{Duration, Instant},
};
use str0m::{Candidate, net::Transmit};
use zeroize::Zeroizing;

pub(super) struct Endpoint {
    id: i64,
    addr: SocketAddr,
    kind: Kind,
}
enum Kind {
    Standard(Server),
    Tagged(u8, Zeroizing<Vec<u8>>),
}
pub(super) fn endpoints(list: Vec<PhoneConnection>) -> Vec<Endpoint> {
    if list.len() > 128 {
        return vec![];
    }
    let mut ids = list
        .iter()
        .filter_map(|c| match c {
            PhoneConnection::Connection(x) => Some(x.id),
            _ => None,
        })
        .collect::<Vec<_>>();
    ids.sort_unstable();
    ids.dedup();
    let mut turns = vec![];
    let mut reflectors = vec![];
    let mut known = vec![];
    for entry in list {
        let (id, ipv4, ipv6, port) = match &entry {
            PhoneConnection::Webrtc(x)
                if x.turn
                    && x.username != "reflector"
                    && !x.username.is_empty()
                    && !x.password.is_empty()
                    && x.username.len() <= 512
                    && x.password.len() <= 512 =>
            {
                (x.id, &x.ip, &x.ipv6, x.port)
            }
            PhoneConnection::Connection(x) if !x.tcp && x.peer_tag.len() == 16 => {
                (x.id, &x.ip, &x.ipv6, x.port)
            }
            _ => continue,
        };
        let Ok(port) = u16::try_from(port) else {
            continue;
        };
        let Some(addr) = [ipv4, ipv6]
            .into_iter()
            .filter_map(|s| s.parse::<IpAddr>().ok())
            .map(|ip| SocketAddr::new(ip, port))
            .find(|a| public(*a))
        else {
            continue;
        };
        if known.contains(&addr) {
            continue;
        }
        known.push(addr);
        match entry {
            PhoneConnection::Webrtc(x) => {
                let kind = Kind::Standard(Server {
                    addr,
                    user: Zeroizing::new(x.username),
                    password: Zeroizing::new(x.password),
                });
                turns.push(Endpoint { id, addr, kind });
            }
            PhoneConnection::Connection(x) => {
                let Some(idx) = ids.iter().position(|&v| v == id) else {
                    continue;
                };
                let kind = Kind::Tagged((idx + 1) as u8, Zeroizing::new(x.peer_tag));
                reflectors.push(Endpoint { id, addr, kind });
            }
        }
    }
    // Keep entries of both kinds when there are many addresses.
    turns.truncate(4);
    turns.extend(reflectors.into_iter().take(4));
    turns
}

enum Transport {
    Turn(Box<Relay>),
    Telegram(Reflector),
}
struct Route {
    socket: UdpSocket,
    transport: Transport,
    id: i64,
    linked: bool,
    last_allowed: usize,
}
fn write(socket: &UdpSocket, data: &[u8]) -> std::io::Result<()> {
    match socket.send(data) {
        Err(e) if e.kind() == ErrorKind::WouldBlock => Ok(()),
        other => other.map(|_| ()),
    }
}
impl Route {
    fn open(e: Endpoint, now: Instant) -> Result<Self> {
        ensure!(public(e.addr), "Недопустимый адрес сервера звонков");
        let socket = UdpSocket::bind(if e.addr.is_ipv4() {
            "0.0.0.0:0"
        } else {
            "[::]:0"
        })?;
        socket.connect(e.addr)?;
        socket.set_nonblocking(true)?;
        let transport = match e.kind {
            Kind::Standard(server) => {
                Transport::Turn(Box::new(Relay::new(socket.local_addr()?, &server)?))
            }
            Kind::Tagged(id, tag) => {
                Transport::Telegram(Reflector::new(id, e.addr.port(), &tag, now)?)
            }
        };
        Ok(Self {
            socket,
            transport,
            id: e.id,
            linked: false,
            last_allowed: 0,
        })
    }
    fn ready(&self) -> bool {
        match &self.transport {
            Transport::Turn(t) => t.address.is_some(),
            Transport::Telegram(t) => t.ready,
        }
    }
    fn link(&mut self, media: &mut Media) -> Result<()> {
        match &self.transport {
            Transport::Turn(t) => {
                let public = t.address.context("Нет ответа от ретранслятора")?;
                media.add_route(Candidate::relayed(
                    public,
                    self.socket.local_addr()?,
                    "udp",
                )?)?;
            }
            Transport::Telegram(t) => media.add_reflector(t.alias)?,
        }
        self.linked = true;
        Ok(())
    }
    fn advance(&mut self, media: &mut Media, now: Instant) -> Result<()> {
        let mut buf = [0; 8192];
        for _ in 0..48 {
            let len = match self.socket.recv(&mut buf) {
                Ok(n) => n,
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) => return Err(e.into()),
            };
            match &mut self.transport {
                Transport::Turn(t) => t.receive(&buf[..len], now),
                Transport::Telegram(t) => {
                    let alias = media.aliases.iter().find(|a| a.matches(&t.alias));
                    if let Some((source, data)) = t.receive(alias, &buf[..len]) {
                        media.input(now, source, t.alias.local(), data)?;
                    }
                }
            }
        }
        match &mut self.transport {
            Transport::Turn(t) => {
                if self.linked && self.last_allowed != media.permitted.len() {
                    t.accept(&media.permitted, now);
                    self.last_allowed = media.permitted.len();
                }
                t.step(now)?;
                if let Some(address) = t.address {
                    while let Some((source, data)) = t.pull() {
                        media.input(now, source, address, &data)?;
                    }
                }
                while let Some(data) = t.pop() {
                    write(&self.socket, &data)?;
                }
            }
            Transport::Telegram(t) => {
                if let Some(packet) = t.poll(now) {
                    write(&self.socket, &packet)?;
                }
            }
        }
        Ok(())
    }
    fn transmit(&mut self, media: &Media, tx: &Transmit, now: Instant) -> Result<bool> {
        match &mut self.transport {
            Transport::Turn(t) if Some(tx.source) == t.address && public(tx.destination) => {
                t.send(tx.destination, &tx.contents, now);
                while let Some(data) = t.pop() {
                    write(&self.socket, &data)?;
                }
            }
            Transport::Telegram(t) if tx.source == t.alias.local() => {
                let Some(alias) = media.aliases.iter().find(|a| a.matches(&t.alias)) else {
                    return Ok(false);
                };
                let Some(wire) = t.send(alias, tx.destination, &tx.contents) else {
                    return Ok(false);
                };
                write(&self.socket, &wire)?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}
impl Drop for Route {
    fn drop(&mut self) {
        if let Transport::Turn(t) = &mut self.transport {
            t.close(Instant::now());
            while let Some(data) = t.pop() {
                let _ = write(&self.socket, &data);
            }
        }
    }
}
pub(super) struct Network {
    routes: Vec<Route>,
    start: Instant,
    first: Option<Instant>,
    paired: bool,
    pub last_id: i64,
}
impl Network {
    pub fn new(endpoints: Vec<Endpoint>, now: Instant) -> Result<Self> {
        let routes = endpoints
            .into_iter()
            .filter_map(|endpoint| Route::open(endpoint, now).ok())
            .collect::<Vec<_>>();
        ensure!(!routes.is_empty(), "Нет совместимых UDP-ретрансляторов");
        Ok(Self {
            routes,
            start: now,
            first: None,
            paired: false,
            last_id: 0,
        })
    }
    /// Returns true exactly once, when at least one relay is ready for SDP.
    pub fn advance(&mut self, m: &mut Media, now: Instant) -> Result<bool> {
        self.routes.retain_mut(|r| r.advance(m, now).is_ok());
        ensure!(
            !self.routes.is_empty(),
            "Потеряна связь с серверами звонков"
        );
        if self.paired {
            return Ok(false);
        }
        ensure!(
            now.duration_since(self.start) < Duration::from_secs(8),
            "Нет ответа от сервера звонков"
        );
        if self.routes.iter().any(Route::ready) {
            let first = *self.first.get_or_insert(now);
            if self.routes.iter().all(Route::ready)
                || now.duration_since(first) >= Duration::from_millis(350)
            {
                self.routes.retain_mut(|r| r.ready() && r.link(m).is_ok());
                ensure!(
                    !self.routes.is_empty(),
                    "Не удалось согласовать маршрут звонка"
                );
                self.paired = true;
                return Ok(true);
            }
        }
        Ok(false)
    }
    pub fn send(&mut self, media: &Media, tx: Transmit, now: Instant) {
        for r in &mut self.routes {
            if r.transmit(media, &tx, now).unwrap_or(false) {
                self.last_id = r.id;
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use grammers_client::tl::types as tt;
    fn tagged(id: i64, ip: &str, tcp: bool, n: usize) -> PhoneConnection {
        PhoneConnection::Connection(tt::PhoneConnection {
            tcp,
            id,
            ip: ip.into(),
            ipv6: String::new(),
            port: 443,
            peer_tag: vec![11; n],
        })
    }
    fn turn(id: i64, ip: &str, port: i32, turn: bool) -> PhoneConnection {
        PhoneConnection::Webrtc(tt::PhoneConnectionWebrtc {
            turn,
            stun: true,
            id,
            ip: ip.into(),
            ipv6: String::new(),
            port,
            username: "fixture".into(),
            password: "fixture".into(),
        })
    }
    #[test]
    fn untrusted_candidates_cannot_nominate_servers_and_original_slot_numbers_survive_filtering() {
        let servers = endpoints(vec![
            tagged(10, "45.39.49.59", false, 16),
            tagged(-1, "192.168.0.1", false, 16),
            tagged(7, "127.0.0.1", false, 16),
            tagged(0, "45.39.49.60", true, 16),
            tagged(2, "45.39.49.61", false, 11),
            turn(3, "localhost", 3478, true),
            turn(4, "::1", 3478, true),
            turn(8, "45.39.49.70", -1, true),
            turn(6, "45.39.49.71", 3478, false),
            turn(11, "45.39.49.72", 3478, true),
            turn(12, "45.39.49.72", 3478, true),
        ]);
        assert_eq!(servers.len(), 2);
        assert!(matches!(servers[0].kind, Kind::Standard(_)));
        assert!(matches!(servers[1].kind, Kind::Tagged(5, _)));
        assert_eq!(servers[1].id, 10);
    }
}
