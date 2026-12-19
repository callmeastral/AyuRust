//! UDP TURN. All network writes use the connected server socket. Peers
//! negotiate addresses for TURN permissions and never control the UDP target.
use super::media::public;
use anyhow::{Result, bail, ensure};
use std::{
    collections::VecDeque,
    net::{IpAddr, SocketAddr},
    time::Instant,
};
use turn_client_proto::{
    api::{Transmit, TurnClientApi, TurnConfig, TurnEvent, TurnPollRet, TurnRecvRet},
    stun::Instant as Tick,
    types::{TransportType::Udp, TurnCredentials},
    udp::TurnClientUdp,
};
use zeroize::Zeroizing;

// sans-io-time::from_std measures *elapsed since* the argument, not
// a timestamp. Use an epoch shared by the client and test server.
pub(super) fn clock(now: Instant) -> Tick {
    static EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    Tick::ZERO + now.saturating_duration_since(*EPOCH.get_or_init(|| now))
}

pub(super) struct Server {
    pub addr: SocketAddr,
    pub user: Zeroizing<String>,
    pub password: Zeroizing<String>,
}
pub(super) struct Relay {
    turn: TurnClientUdp,
    pub address: Option<SocketAddr>,
    allowed: Vec<SocketAddr>,
    requested: Vec<IpAddr>,
    early: VecDeque<(SocketAddr, Vec<u8>)>,
    server_out: VecDeque<Vec<u8>>,
    peer_in: VecDeque<(SocketAddr, Vec<u8>)>,
}
impl Relay {
    pub fn new(local: SocketAddr, server: &Server) -> Result<Self> {
        ensure!(
            public(server.addr)
                && !server.user.is_empty()
                && !server.password.is_empty()
                && server.user.len() <= 512
                && server.password.len() <= 512,
            "Неверные параметры ретранслятора"
        );
        let config = TurnConfig::new(TurnCredentials::new(&server.user, &server.password));
        let turn = TurnClientUdp::allocate(local, server.addr, config);
        Ok(Self {
            turn,
            address: None,
            allowed: vec![],
            requested: vec![],
            early: VecDeque::new(),
            server_out: VecDeque::new(),
            peer_in: VecDeque::new(),
        })
    }
    pub fn accept(&mut self, candidates: &[SocketAddr], now: Instant) {
        let Some(address) = self.address else { return };
        for &peer in candidates.iter().take(48) {
            if !public(peer)
                || peer.port() < 1024
                || address.is_ipv4() != peer.is_ipv4()
                || self.allowed.len() >= 48
                || self.allowed.contains(&peer)
                || peer == address
            {
                continue;
            }
            let ip = peer.ip();
            if !self.requested.contains(&ip) {
                if self.turn.create_permission(Udp, ip, clock(now)).is_err() {
                    continue;
                }
                self.requested.push(ip);
            }
            self.allowed.push(peer);
        }
    }
    fn forward(&mut self, peer: SocketAddr, data: &[u8], now: Tick) {
        if self.server_out.len() >= 128 {
            return;
        }
        if let Ok(Some(tx)) = self.turn.send_to(Udp, peer, data, now) {
            let tx = tx.build();
            if tx.to == self.turn.remote_addr() {
                self.server_out.push_back(tx.data);
            }
        }
    }
    pub fn send(&mut self, peer: SocketAddr, data: &[u8], now: Instant) {
        if !self.allowed.contains(&peer) || data.len() > 4096 {
            return;
        }
        if self.turn.have_permission(Udp, peer.ip()) {
            self.forward(peer, data, clock(now));
        } else if self.early.len() < 48 {
            self.early.push_back((peer, data.to_vec()));
        }
    }
    fn payload(&mut self, peer: SocketAddr, bytes: &[u8]) {
        if self.peer_in.len() < 128 && bytes.len() <= 4096 && self.allowed.contains(&peer) {
            self.peer_in.push_back((peer, bytes.to_vec()));
        }
    }
    pub fn receive(&mut self, packet: &[u8], now: Instant) {
        if packet.len() > 8192 {
            return;
        }
        let now = clock(now);
        let tx = Transmit {
            transport: Udp,
            from: self.turn.remote_addr(),
            to: self.turn.local_addr(),
            data: packet,
        };
        if let TurnRecvRet::PeerData(body) = self.turn.recv(tx, now) {
            self.payload(body.peer, body.as_ref());
        }
        for _ in 0..64 {
            let Some(body) = self.turn.poll_recv(now) else {
                break;
            };
            self.payload(body.peer, body.as_ref());
        }
    }
    pub fn pull(&mut self) -> Option<(SocketAddr, Vec<u8>)> {
        self.peer_in.pop_front()
    }
    pub fn pop(&mut self) -> Option<Vec<u8>> {
        self.server_out.pop_front()
    }
    pub fn step(&mut self, now: Instant) -> Result<()> {
        let now = clock(now);
        match self.turn.poll(now) {
            TurnPollRet::WaitUntil(_) => {}
            _ => bail!("Ретранслятор завершил соединение"),
        }
        for _ in 0..64 {
            let Some(e) = self.turn.poll_event() else {
                break;
            };
            match e {
                TurnEvent::AllocationCreated(Udp, addr) => {
                    ensure!(
                        public(addr) && addr.port() >= 1024,
                        "Получен недопустимый адрес ретранслятора"
                    );
                    self.address = Some(addr);
                }
                TurnEvent::PermissionCreated(Udp, ip) => {
                    for _ in 0..self.early.len() {
                        let Some((dest, data)) = self.early.pop_front() else {
                            break;
                        };
                        if dest.ip() == ip {
                            self.forward(dest, &data, now)
                        } else {
                            self.early.push_back((dest, data))
                        }
                    }
                }
                TurnEvent::PermissionCreateFailed(_, ip) => {
                    self.early.retain(|(a, _)| a.ip() != ip)
                }
                TurnEvent::AllocationCreateFailed(_) => {
                    bail!("Сервер отклонил запрос ретрансляции")
                }
                _ => {}
            }
        }
        for _ in 0..128 {
            let Some(tx) = self.turn.poll_transmit(now) else {
                break;
            };
            ensure!(
                tx.to == self.turn.remote_addr() && self.server_out.len() < 128,
                "Ошибка маршрутизации звонка"
            );
            self.server_out.push_back(tx.data.as_ref().to_vec());
        }
        Ok(())
    }
    pub fn close(&mut self, now: Instant) {
        self.server_out.clear();
        self.early.clear();
        if self.turn.delete(clock(now)).is_ok() {
            let _ = self.step(now);
        }
    }
}
