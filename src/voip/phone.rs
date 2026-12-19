//! Asynchronous control plane for one-to-one calls. All updates, the
//! requestCall result and the accept/confirm responses share one state machine.
use super::{
    VoiceCall, VoiceControl, VoiceEvent, VoicePhase as Phase, VoiceRequest,
    agreement::{Exchange, Shared},
    engine::{Engine, Update},
    network::{self, Endpoint},
    verification,
};
use crate::{model::ChatId, session::Vault};
use anyhow::{Context, Result, bail, ensure};
use grammers_client::{
    Client, InvocationError,
    tl::{
        enums::{self as te, PhoneCall as Call, PhoneCallDiscardReason as Reason},
        functions as tf, types as tt,
    },
};
use grammers_session::{
    Session,
    types::{PeerId, PeerInfo},
};
use std::{
    collections::VecDeque,
    sync::{
        Arc,
        atomic::{
            AtomicBool,
            Ordering::{Acquire, Release},
        },
    },
    time::{Duration, Instant},
};
use tokio::{
    sync::mpsc,
    task::JoinHandle,
    time::{MissedTickBehavior, interval, timeout},
};
use zeroize::Zeroizing;

const VERSION: &str = "10.0.0";
const RPC_LIMIT: Duration = Duration::from_secs(14);
const RING: Duration = Duration::from_secs(45);
const SETUP: Duration = Duration::from_secs(38);
type Display = Arc<dyn Fn(VoiceEvent) + Send + Sync>;
fn protocol() -> te::PhoneCallProtocol {
    tt::PhoneCallProtocol {
        udp_p2p: true,
        udp_reflector: true,
        min_layer: 65,
        max_layer: 92,
        library_versions: vec![VERSION.into()],
    }
    .into()
}
fn compatible(p: &te::PhoneCallProtocol) -> bool {
    let te::PhoneCallProtocol::Protocol(p) = p;
    p.min_layer <= 92 && p.max_layer >= 65 && p.library_versions.iter().any(|v| v == VERSION)
}
fn selected(p: &te::PhoneCallProtocol) -> bool {
    let te::PhoneCallProtocol::Protocol(x) = p;
    compatible(p) && x.library_versions.len() == 1
}
fn unpack(c: te::phone::PhoneCall) -> Call {
    let te::phone::PhoneCall::Call(c) = c;
    c.phone_call
}
#[derive(Clone, Copy, PartialEq, Eq)]
struct Id {
    i: i64,
    hash: i64,
}
impl Id {
    fn input(self) -> te::InputPhoneCall {
        tt::InputPhoneCall {
            id: self.i,
            access_hash: self.hash,
        }
        .into()
    }
}
trait SessionAudio: Send {
    fn process(&self, data: Vec<u8>);
    fn finished(&self) -> bool;
}
impl SessionAudio for Engine {
    fn process(&self, data: Vec<u8>) {
        Engine::process(self, data)
    }
    fn finished(&self) -> bool {
        Engine::finished(self)
    }
}
trait Api: Send + Sync {
    async fn exchange(&self) -> Result<Exchange>;
    async fn request(&self, to: ChatId, hash: [u8; 32], control: &VoiceControl) -> Result<Call>;
    async fn received(&self, id: Id) -> Result<()>;
    async fn accept(&self, id: Id, public: [u8; 256]) -> Result<Call>;
    async fn confirm(&self, id: Id, public: [u8; 256], fingerprint: i64) -> Result<Call>;
    async fn discard(&self, id: Id, reason: Reason, duration: i32, route: i64, video: bool);
    fn audio(
        &self,
        shared: Shared,
        call: &VoiceCall,
        servers: Vec<Endpoint>,
        output: mpsc::Sender<Update>,
    ) -> Result<Box<dyn SessionAudio>>;
    fn signal(&self, id: Id, data: Vec<u8>);
}

struct Telegram {
    client: Client,
    vault: Arc<Vault>,
    signals: mpsc::Sender<(Id, Vec<u8>)>,
}
impl Api for Telegram {
    async fn exchange(&self) -> Result<Exchange> {
        let config = self
            .client
            .invoke(&tf::messages::GetDhConfig {
                version: 0,
                random_length: 256,
            })
            .await?;
        let te::messages::DhConfig::Config(cfg) = config else {
            bail!("Не получены параметры ключа")
        };
        let random = Zeroizing::new(cfg.random);
        tokio::task::spawn_blocking(move || Exchange::generate(&cfg.p, cfg.g, &random)).await?
    }
    async fn request(&self, to: ChatId, hash: [u8; 32], control: &VoiceControl) -> Result<Call> {
        let id = PeerId::user(to).context("Звонить можно только людям")?;
        if let Some(PeerInfo::User { bot, is_self, .. }) = self.vault.peer(id).await? {
            ensure!(
                bot != Some(true) && is_self != Some(true),
                "Звонки недоступны"
            );
        }
        let user = self
            .vault
            .peer_ref(id)
            .await?
            .context("Контакт недоступен")?;
        ensure!(control.accepted(), "Звонок отменён");
        Ok(unpack(
            self.client
                .invoke(&tf::phone::RequestCall {
                    video: control.video(),
                    user_id: user.into(),
                    protocol: protocol(),
                    g_a_hash: hash.to_vec(),
                    random_id: getrandom::u32()
                        .ok()
                        .context("Нет источника случайных чисел")?
                        as i32,
                })
                .await?,
        ))
    }
    async fn received(&self, id: Id) -> Result<()> {
        ensure!(
            self.client
                .invoke(&tf::phone::ReceivedCall { peer: id.input() })
                .await?,
            "Звонок недоступен"
        );
        Ok(())
    }
    async fn accept(&self, id: Id, public: [u8; 256]) -> Result<Call> {
        Ok(unpack(
            self.client
                .invoke(&tf::phone::AcceptCall {
                    peer: id.input(),
                    g_b: public.to_vec(),
                    protocol: protocol(),
                })
                .await?,
        ))
    }
    async fn confirm(&self, id: Id, public: [u8; 256], fingerprint: i64) -> Result<Call> {
        Ok(unpack(
            self.client
                .invoke(&tf::phone::ConfirmCall {
                    peer: id.input(),
                    g_a: public.to_vec(),
                    key_fingerprint: fingerprint,
                    protocol: protocol(),
                })
                .await?,
        ))
    }
    async fn discard(&self, id: Id, reason: Reason, duration: i32, route: i64, video: bool) {
        let _ = timeout(
            Duration::from_secs(4),
            self.client.invoke(&tf::phone::DiscardCall {
                video,
                peer: id.input(),
                duration,
                reason,
                connection_id: route,
            }),
        )
        .await;
    }
    fn signal(&self, id: Id, data: Vec<u8>) {
        let _ = self.signals.try_send((id, data));
    }
    fn audio(
        &self,
        shared: Shared,
        call: &VoiceCall,
        servers: Vec<Endpoint>,
        output: mpsc::Sender<Update>,
    ) -> Result<Box<dyn SessionAudio>> {
        Ok(Box::new(Engine::start(
            shared,
            call.outgoing,
            servers,
            call.control.clone(),
            output,
        )?))
    }
}

fn error(e: &anyhow::Error) -> &'static str {
    if let Some(e) = e.downcast_ref::<InvocationError>() {
        for (reason, text) in [
            (
                "CALL_PROTOCOL_LAYER_INVALID",
                "Версия протокола звонка не поддерживается",
            ),
            (
                "CALL_ALREADY_ACCEPTED",
                "Звонок принят на другом устройстве",
            ),
            ("CALL_ALREADY_DECLINED", "Звонок уже завершён"),
            (
                "USER_PRIVACY_RESTRICTED",
                "Собеседник ограничил входящие звонки",
            ),
            ("USER_IS_BLOCKED", "Звонок этому пользователю недоступен"),
            (
                "PARTICIPANT_VERSION_OUTDATED",
                "Нет общей версии протокола звонков",
            ),
            (
                "USER_NOT_MUTUAL_CONTACT",
                "Звонок доступен только взаимным контактам",
            ),
            ("FLOOD_WAIT", "Лимит звонков Telegram. Попробуйте позже"),
        ] {
            if e.is(reason) {
                return text;
            }
        }
    }
    if e.is::<tokio::time::error::Elapsed>() {
        "Telegram не ответил вовремя"
    } else {
        "Не удалось установить защищённое соединение"
    }
}
struct Active {
    view: VoiceCall,
    id: Option<Id>,
    expires: Instant,
    commitment: Option<[u8; 32]>,
    exchange: Option<Exchange>,
    shared: Option<Shared>,
    audio: Option<Box<dyn SessionAudio>>,
    early: VecDeque<Vec<u8>>,
    remote_closed: bool,
    accepted_here: bool,
}
impl Active {
    fn new(peer: ChatId, outgoing: bool, control: VoiceControl) -> Self {
        let phase = if outgoing {
            Phase::Calling
        } else {
            Phase::Incoming
        };
        Self {
            view: VoiceCall {
                peer,
                outgoing,
                control,
                phase,
                symbols: None,
                started: None,
                remote_muted: false,
            },
            expires: Instant::now() + RING,
            id: None,
            commitment: None,
            exchange: None,
            shared: None,
            audio: None,
            early: VecDeque::new(),
            remote_closed: false,
            accepted_here: false,
        }
    }
    fn matches(&self, me: ChatId, id: Id, caller: ChatId, participant: ChatId) -> bool {
        let pair = if self.view.outgoing {
            (me, self.view.peer)
        } else {
            (self.view.peer, me)
        };
        self.id == Some(id) && (caller, participant) == pair
    }
    fn process(&mut self, call_id: i64, data: Vec<u8>) {
        if self.id.is_none_or(|id| id.i != call_id) || !(21..=16384).contains(&data.len()) {
            return;
        }
        if let Some(media) = &self.audio {
            media.process(data)
        } else if self.early.len() < 48 && self.view.phase == Phase::Exchanging {
            self.early.push_back(data)
        }
    }
}
impl Drop for Active {
    fn drop(&mut self) {
        self.view.control.stop();
    }
}

enum Incoming {
    Phone(Call),
    Data(i64, Vec<u8>),
    Dial(ChatId, VoiceControl),
}
struct Driver<A: Api> {
    api: A,
    me: ChatId,
    ui: Display,
    line: Option<Active>,
    enabled: Arc<AtomicBool>,
    past: VecDeque<i64>,
    media: mpsc::Receiver<Update>,
}
impl<A: Api> Driver<A> {
    fn new(api: A, me: ChatId, ui: Display, enabled: Arc<AtomicBool>) -> Self {
        Self {
            api,
            me,
            ui,
            line: None,
            enabled,
            past: VecDeque::new(),
            media: mpsc::channel(1).1,
        }
    }
    fn show(&self) {
        if let Some(l) = &self.line {
            (self.ui)(VoiceEvent::State(l.view.clone()))
        }
    }
    async fn end(&mut self, reason: Option<Reason>, message: &'static str) {
        let Some(mut line) = self.line.take() else {
            return;
        };
        let ctl = line.view.control.clone();
        ctl.stop();
        line.audio = None;
        self.media = mpsc::channel(1).1;
        (self.ui)(VoiceEvent::End(ctl.clone(), message));
        if let Some(id) = line.id {
            if self.past.len() == 64 {
                self.past.pop_front();
            }
            self.past.push_back(id.i);
            if let Some(reason) = reason
                && !line.remote_closed
            {
                let duration = line
                    .view
                    .started
                    .map(|t| t.elapsed().as_secs().min(i32::MAX as u64) as i32)
                    .unwrap_or_default();
                self.api
                    .discard(id, reason, duration, ctl.0.route.load(Acquire), ctl.video())
                    .await;
            }
        }
    }
}

impl<A: Api> Driver<A> {
    async fn dial(&mut self, peer: ChatId, control: VoiceControl) -> Result<()> {
        if self.line.is_some() || peer <= 0 || peer == self.me || !control.accepted() {
            control.stop();
            (self.ui)(VoiceEvent::End(control, "Звонок недоступен"));
            return Ok(());
        }
        let mut line = Active::new(peer, true, control.clone());
        line.accepted_here = true;
        self.line = Some(line);
        self.show();
        let key = timeout(RPC_LIMIT, self.api.exchange()).await??;
        if !control.accepted() {
            return Ok(());
        }
        let result = timeout(
            RPC_LIMIT,
            self.api.request(peer, key.commitment(), &control),
        )
        .await??;
        let line = self.line.as_mut().unwrap();
        line.exchange = Some(key);
        match &result {
            Call::Waiting(c)
                if c.video == control.video()
                    && (c.admin_id, c.participant_id) == (self.me, peer) =>
            {
                line.id = Some(Id {
                    i: c.id,
                    hash: c.access_hash,
                });
            }
            Call::Accepted(c)
                if c.video == control.video()
                    && (c.admin_id, c.participant_id) == (self.me, peer) =>
            {
                line.id = Some(Id {
                    i: c.id,
                    hash: c.access_hash,
                });
            }
            Call::Discarded(_) => {
                self.end(None, "Звонок отклонён").await;
                return Ok(());
            }
            _ => bail!("Некорректный ответ на звонок"),
        }
        line.expires = Instant::now() + RING;
        self.remote(result).await
    }
    async fn offer(&mut self, c: tt::PhoneCallRequested) -> Result<()> {
        let age = chrono::Utc::now().timestamp() - i64::from(c.date);
        if self.line.is_some()
            || !self.enabled.load(Acquire)
            || c.participant_id != self.me
            || c.admin_id == self.me
            || c.admin_id <= 0
            || !(-20..45).contains(&age)
            || self.past.contains(&c.id)
            || c.g_a_hash.len() != 32
            || !compatible(&c.protocol)
        {
            return Ok(());
        }
        let id = Id {
            i: c.id,
            hash: c.access_hash,
        };
        let mut line = Active::new(c.admin_id, false, VoiceControl::for_call(false, c.video));
        line.id = Some(id);
        line.expires = Instant::now() + RING.saturating_sub(Duration::from_secs(age.max(0) as u64));
        line.commitment = Some(c.g_a_hash.try_into().unwrap());
        // A ring on another device must not be cancelled by a locally expired
        // or ignored invitation. Only the explicit reject button sends busy.
        if !matches!(timeout(RPC_LIMIT, self.api.received(id)).await, Ok(Ok(()))) {
            return Ok(());
        }
        if self.enabled.load(Acquire) && line.expires > Instant::now() {
            self.line = Some(line);
            self.show();
        }
        Ok(())
    }
    async fn accept(&mut self) -> Result<()> {
        let line = self.line.as_mut().unwrap();
        let id = line.id.context("Нет вызова")?;
        ensure!(
            !line.view.outgoing
                && line.view.phase == Phase::Incoming
                && line.view.control.accepted(),
            "Звонок недоступен"
        );
        line.view.phase = Phase::Exchanging;
        line.expires = Instant::now() + SETUP;
        self.show();
        let key = timeout(RPC_LIMIT, self.api.exchange()).await??;
        let line = self.line.as_mut().unwrap();
        if !line.view.control.accepted() {
            return Ok(());
        }
        let public = key.public();
        line.exchange = Some(key);
        let response = timeout(RPC_LIMIT, self.api.accept(id, public)).await??;
        line.accepted_here = true;
        self.remote(response).await
    }
    async fn remote(&mut self, call: Call) -> Result<()> {
        let Some(line) = self.line.as_mut() else {
            return Ok(());
        };
        if line.view.control.stopped() {
            return Ok(());
        }
        let Some(id) = line.id else { return Ok(()) };
        match call {
            Call::Discarded(c) if id.i == c.id => {
                line.remote_closed = true;
                let message = match c.reason {
                    Some(Reason::Busy) => "Собеседник занят",
                    Some(Reason::Missed) => "Нет ответа",
                    Some(Reason::Disconnect) => "Соединение прервано",
                    _ if !line.view.outgoing && !line.accepted_here => "Входящий звонок завершён",
                    _ => "Звонок завершён",
                };
                self.end(None, message).await
            }
            Call::Waiting(c) if id.i == c.id => {
                ensure!(
                    c.video == line.view.control.video()
                        && line.matches(
                            self.me,
                            Id {
                                i: c.id,
                                hash: c.access_hash
                            },
                            c.admin_id,
                            c.participant_id
                        ),
                    "Неверный участник"
                );
                if line.view.outgoing
                    && line.view.phase == Phase::Calling
                    && c.receive_date.is_some()
                {
                    line.view.phase = Phase::Ringing;
                    line.expires = Instant::now() + RING;
                    self.show();
                }
            }
            Call::Accepted(c)
                if id.i == c.id
                    && line.view.outgoing
                    && matches!(line.view.phase, Phase::Calling | Phase::Ringing) =>
            {
                ensure!(
                    c.video == line.view.control.video()
                        && selected(&c.protocol)
                        && line.matches(
                            self.me,
                            Id {
                                i: c.id,
                                hash: c.access_hash
                            },
                            c.admin_id,
                            c.participant_id
                        ),
                    "Неверное подтверждение звонка"
                );
                let key = line.exchange.take().context("Нет ключа")?;
                let public = key.public();
                line.view.phase = Phase::Exchanging;
                line.expires = Instant::now() + SETUP;
                self.show();
                let shared =
                    tokio::task::spawn_blocking(move || key.finish_outgoing(&c.g_b)).await??;
                if !self.line.as_ref().unwrap().view.control.accepted() {
                    return Ok(());
                }
                let confirmed =
                    timeout(RPC_LIMIT, self.api.confirm(id, public, shared.fingerprint)).await??;
                self.line.as_mut().unwrap().shared = Some(shared);
                match confirmed {
                    Call::Call(full) => self.establish(full).await?,
                    Call::Discarded(c) if c.id == id.i => self.end(None, "Звонок завершён").await,
                    _ => bail!("Неверное подтверждение звонка"),
                }
            }
            Call::Call(c)
                if c.id == id.i && line.view.phase == Phase::Exchanging && line.accepted_here =>
            {
                self.establish(c).await?
            }
            _ => {}
        }
        Ok(())
    }
    async fn establish(&mut self, c: tt::PhoneCall) -> Result<()> {
        let line = self.line.as_mut().context("Нет вызова")?;
        if !line.view.control.accepted() {
            return Ok(());
        }
        ensure!(
            c.video == line.view.control.video()
                && selected(&c.protocol)
                && line.audio.is_none()
                && line.matches(
                    self.me,
                    Id {
                        i: c.id,
                        hash: c.access_hash
                    },
                    c.admin_id,
                    c.participant_id
                ),
            "Получен другой вызов"
        );
        let shared = if line.view.outgoing {
            let shared = line.shared.take().context("Нет подтверждения")?;
            ensure!(
                shared.fingerprint == c.key_fingerprint,
                "Не совпадает ключ звонка"
            );
            shared
        } else {
            let key = line.exchange.take().context("Нет ключа")?;
            let hash = line.commitment.take().context("Нет подписи")?;
            tokio::task::spawn_blocking(move || {
                key.finish_incoming(&c.g_a_or_b, &hash, c.key_fingerprint)
            })
            .await??
        };
        if !line.view.control.accepted() {
            return Ok(());
        }
        // This transport negotiates standard DTLS/SRTP. Do not silently
        // change modes if the server selected an incompatible media transport.
        if let Some(te::DataJson::Json(extra)) = c.custom_parameters
            && let Ok(data) = serde_json::from_str::<serde_json::Value>(&extra.data)
            && data.get("network_use_mtproto").and_then(|v| v.as_bool()) == Some(true)
        {
            self.end(
                Some(Reason::Disconnect),
                "Для звонка требуется другой режим передачи звука",
            )
            .await;
            return Ok(());
        }
        let servers = network::endpoints(c.connections);
        if servers.is_empty() {
            self.end(
                Some(Reason::Disconnect),
                "Telegram не выдал совместимый UDP-ретранслятор",
            )
            .await;
            return Ok(());
        }
        line.view.symbols = Some(verification::symbols(&shared.check));
        let (tx, rx) = mpsc::channel(128);
        let audio = self.api.audio(shared, &line.view, servers, tx)?;
        while let Some(packet) = line.early.pop_front() {
            audio.process(packet);
        }
        self.media = rx;
        line.audio = Some(audio);
        line.view.phase = Phase::Connecting;
        line.expires = Instant::now() + SETUP;
        self.show();
        Ok(())
    }
    async fn tick(&mut self) -> Result<()> {
        let Some(line) = self.line.as_ref() else {
            return Ok(());
        };
        let view = &line.view;
        if view.control.stopped() {
            let reason = match view.phase {
                Phase::Incoming
                    if !self.enabled.load(Acquire) || view.control.0.ignored.load(Acquire) =>
                {
                    None
                }
                Phase::Incoming => Some(Reason::Busy),
                Phase::Calling | Phase::Ringing => Some(Reason::Missed),
                _ => Some(Reason::Hangup),
            };
            self.end(reason, "Звонок завершён").await;
        } else if view.started.is_none() && Instant::now() >= line.expires {
            let reason = if view.outgoing || line.accepted_here {
                Some(Reason::Missed)
            } else {
                None
            };
            self.end(reason, "Нет ответа").await;
        } else if view.phase == Phase::Incoming {
            if !self.enabled.load(Acquire) {
                self.end(None, "Входящий звонок скрыт").await
            } else if view.control.accepted() {
                self.accept().await?
            }
        } else if let Some(media) = line.audio.as_ref()
            && media.finished()
            && self.media.is_empty()
        {
            self.end(Some(Reason::Disconnect), "Звуковой канал закрыт")
                .await;
        }
        Ok(())
    }
    async fn media_event(&mut self, update: Option<Update>) {
        let Some(line) = &mut self.line else { return };
        match update {
            None => {
                self.end(Some(Reason::Disconnect), "Связь потеряна").await;
                return;
            }
            Some(Update::Failure(s)) => {
                self.end(Some(Reason::Disconnect), s).await;
                return;
            }
            Some(Update::Data(bytes)) => {
                if let Some(id) = line.id
                    && !line.view.control.stopped()
                {
                    self.api.signal(id, bytes);
                }
                return;
            }
            Some(Update::VideoProblem(message)) => {
                (self.ui)(VoiceEvent::VideoProblem(line.view.control.clone(), message));
                return;
            }
            Some(Update::MicProblem) => {
                (self.ui)(VoiceEvent::MicProblem(line.view.control.clone()));
                return;
            }
            Some(Update::Ready) => {
                line.view.started.get_or_insert_with(Instant::now);
                line.view.phase = Phase::Talking;
            }
            Some(Update::Lost(lost)) => {
                line.view.phase = if lost {
                    Phase::Reconnecting
                } else {
                    Phase::Talking
                }
            }
            Some(Update::Muted(muted)) => {
                if line.view.remote_muted == muted {
                    return;
                }
                line.view.remote_muted = muted;
            }
        }
        self.show();
    }
    async fn dispatch(&mut self, input: Incoming) -> Result<()> {
        match input {
            Incoming::Dial(peer, control) => self.dial(peer, control).await?,
            Incoming::Phone(Call::Requested(c)) => self.offer(c).await?,
            Incoming::Phone(call) => self.remote(call).await?,
            Incoming::Data(id, data) => {
                if let Some(line) = self.line.as_mut() {
                    line.process(id, data)
                }
            }
        }
        Ok(())
    }
    async fn listen(mut self, mut rx: mpsc::Receiver<Incoming>) {
        let mut timer = interval(Duration::from_millis(50));
        timer.set_missed_tick_behavior(MissedTickBehavior::Skip);
        loop {
            let result = tokio::select! {
                next=rx.recv()=>match next{Some(input)=>self.dispatch(input).await,None=>break},
                update=self.media.recv(),if self.line.as_ref().is_some_and(|l|l.audio.is_some())=>{
                    self.media_event(update).await;Ok(())
                }
                _=timer.tick(),if self.line.is_some()=>self.tick().await,
            };
            if let Err(e) = result {
                let why = self
                    .line
                    .as_ref()
                    .filter(|l| l.accepted_here)
                    .map(|_| Reason::Disconnect);
                self.end(why, error(&e)).await;
            }
        }
    }
}

pub(crate) struct Phone {
    tx: mpsc::Sender<Incoming>,
    proxy: bool,
    enabled: Arc<AtomicBool>,
    ui: Display,
    driver: JoinHandle<()>,
    signaling: JoinHandle<()>,
}
impl Phone {
    pub fn new(
        client: Client,
        vault: Arc<Vault>,
        me: ChatId,
        proxy: bool,
        display: impl Fn(VoiceEvent) + Send + Sync + 'static,
    ) -> Self {
        let (tx, rx) = mpsc::channel(160);
        let (sender, mut signals) = mpsc::channel::<(Id, Vec<u8>)>(128);
        let ui: Display = Arc::new(display);
        let enabled = Arc::new(AtomicBool::new(false));
        let api = Telegram {
            client: client.clone(),
            vault,
            signals: sender,
        };
        let driver = tokio::spawn(Driver::new(api, me, ui.clone(), enabled.clone()).listen(rx));
        let signaling = tokio::spawn(async move {
            let mut tasks = tokio::task::JoinSet::new();
            while let Some((id, data)) = signals.recv().await {
                while tasks.try_join_next().is_some() {}
                if tasks.len() >= 6 {
                    let _ = tasks.join_next().await;
                }
                let client = client.clone();
                tasks.spawn(async move {
                    let _ = timeout(
                        Duration::from_secs(5),
                        client.invoke(&tf::phone::SendSignalingData {
                            peer: id.input(),
                            data,
                        }),
                    )
                    .await;
                });
            }
        });
        Self {
            tx,
            ui,
            proxy,
            enabled,
            driver,
            signaling,
        }
    }
    pub fn request(&self, request: VoiceRequest) {
        match request {
            VoiceRequest::Incoming(enabled) => {
                self.enabled.store(enabled && !self.proxy, Release);
                if enabled && self.proxy {
                    (self.ui)(VoiceEvent::Proxy)
                }
            }
            VoiceRequest::Dial { peer, control } => {
                if self.proxy {
                    control.stop();
                    (self.ui)(VoiceEvent::End(
                        control,
                        "Звонки отключены при подключении через SOCKS5",
                    ));
                } else if self
                    .tx
                    .try_send(Incoming::Dial(peer, control.clone()))
                    .is_err()
                {
                    control.stop();
                    (self.ui)(VoiceEvent::End(control, "Служба звонков недоступна"));
                }
            }
        }
    }
    pub fn incoming(&self, update: &te::Update) {
        if self.proxy {
            return;
        }
        match update {
            te::Update::PhoneCall(c) => {
                if matches!(c.phone_call, Call::Requested(_)) && !self.enabled.load(Acquire) {
                    return;
                }
                let _ = self.tx.try_send(Incoming::Phone(c.phone_call.clone()));
            }
            te::Update::PhoneCallSignalingData(c) if (21..=16384).contains(&c.data.len()) => {
                let _ = self
                    .tx
                    .try_send(Incoming::Data(c.phone_call_id, c.data.clone()));
            }
            _ => {}
        }
    }
}
impl Drop for Phone {
    fn drop(&mut self) {
        self.enabled.store(false, Release);
        self.driver.abort();
        self.signaling.abort();
    }
}

#[cfg(test)]
mod tests;
