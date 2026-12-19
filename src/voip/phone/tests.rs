use super::*;
use crate::voip::agreement::test_exchange;
use std::sync::Mutex;
const A: i64 = 101;
const B: i64 = 202;
const ID: Id = Id { i: 123, hash: 567 };
#[derive(Default)]
struct Log {
    offered: Option<[u8; 32]>,
    accepted: Option<[u8; 256]>,
    confirmed: Option<([u8; 256], i64)>,
    received: usize,
    signaled: usize,
    ended: Vec<Reason>,
    starts: Vec<[u8; 32]>,
    packets: Vec<Vec<u8>>,
    phases: Vec<Phase>,
}
type Tape = Arc<Mutex<Log>>;
struct NullAudio(Tape, mpsc::Sender<Update>);
impl SessionAudio for NullAudio {
    fn process(&self, data: Vec<u8>) {
        self.0.lock().unwrap().packets.push(data)
    }
    fn finished(&self) -> bool {
        self.1.is_closed()
    }
}
struct Mock(Tape);
fn wait() -> Call {
    Call::Waiting(tt::PhoneCallWaiting {
        video: false,
        id: ID.i,
        access_hash: ID.hash,
        date: 0,
        admin_id: A,
        participant_id: B,
        protocol: protocol(),
        receive_date: Some(1),
    })
}
fn offer(hash: [u8; 32]) -> tt::PhoneCallRequested {
    tt::PhoneCallRequested {
        video: false,
        id: ID.i,
        access_hash: ID.hash,
        date: chrono::Utc::now().timestamp() as i32,
        admin_id: A,
        participant_id: B,
        g_a_hash: hash.to_vec(),
        protocol: protocol(),
    }
}
fn full(public: [u8; 256], key_fingerprint: i64) -> tt::PhoneCall {
    tt::PhoneCall {
        id: ID.i,
        access_hash: ID.hash,
        admin_id: A,
        participant_id: B,
        start_date: 0,
        date: 0,
        protocol: protocol(),
        p2p_allowed: true,
        video: false,
        conference_supported: false,
        custom_parameters: None,
        g_a_or_b: public.to_vec(),
        key_fingerprint,
        connections: vec![te::PhoneConnection::Connection(tt::PhoneConnection {
            tcp: false,
            id: 9,
            ip: "45.22.19.33".into(),
            ipv6: String::new(),
            port: 443,
            peer_tag: vec![33; 16],
        })],
    }
}
impl Api for Mock {
    async fn exchange(&self) -> Result<Exchange> {
        Ok(test_exchange())
    }
    async fn request(&self, to: ChatId, hash: [u8; 32], control: &VoiceControl) -> Result<Call> {
        assert_eq!(to, B);
        assert!(control.accepted());
        self.0.lock().unwrap().offered = Some(hash);
        Ok(wait())
    }
    async fn received(&self, id: Id) -> Result<()> {
        assert!(id == ID);
        self.0.lock().unwrap().received += 1;
        Ok(())
    }
    async fn accept(&self, id: Id, public: [u8; 256]) -> Result<Call> {
        assert!(id == ID);
        self.0.lock().unwrap().accepted = Some(public);
        Ok(wait())
    }
    async fn confirm(&self, id: Id, public: [u8; 256], fingerprint: i64) -> Result<Call> {
        assert!(id == ID);
        self.0.lock().unwrap().confirmed = Some((public, fingerprint));
        Ok(Call::Call(full(public, fingerprint)))
    }
    async fn discard(&self, id: Id, reason: Reason, _duration: i32, _route: i64, _video: bool) {
        assert!(id == ID);
        self.0.lock().unwrap().ended.push(reason)
    }
    fn signal(&self, id: Id, _data: Vec<u8>) {
        assert!(id == ID);
        self.0.lock().unwrap().signaled += 1
    }
    fn audio(
        &self,
        shared: Shared,
        call: &VoiceCall,
        servers: Vec<Endpoint>,
        output: mpsc::Sender<Update>,
    ) -> Result<Box<dyn SessionAudio>> {
        assert!(call.control.accepted() && !servers.is_empty());
        self.0.lock().unwrap().starts.push(shared.check);
        Ok(Box::new(NullAudio(self.0.clone(), output)))
    }
}
fn mock(me: i64) -> (Driver<Mock>, Tape) {
    let log = Tape::default();
    let ui = log.clone();
    (
        Driver::new(
            Mock(log.clone()),
            me,
            Arc::new(move |event| {
                if let VoiceEvent::State(s) = event {
                    ui.lock().unwrap().phases.push(s.phase)
                }
            }),
            Arc::new(AtomicBool::new(true)),
        ),
        log,
    )
}
fn view(driver: &Driver<Mock>) -> &VoiceCall {
    &driver.line.as_ref().unwrap().view
}

#[tokio::test]
async fn two_sides_only_activate_after_consent_and_confirm_and_share_symbols() -> Result<()> {
    let (mut a, x) = mock(A);
    let (mut b, y) = mock(B);
    let caller = VoiceControl::new(true);
    assert!(caller.accept());
    a.dispatch(Incoming::Dial(B, caller.clone())).await?;
    assert_eq!(view(&a).phase, Phase::Ringing);
    let hash = x.lock().unwrap().offered.unwrap();
    b.dispatch(Incoming::Phone(Call::Requested(offer(hash))))
        .await?;
    let receiver = view(&b).control.clone();
    assert_eq!(view(&b).phase, Phase::Incoming);
    b.tick().await?;
    assert_eq!(y.lock().unwrap().received, 1);
    assert!(y.lock().unwrap().accepted.is_none());
    assert!(y.lock().unwrap().starts.is_empty());
    assert!(receiver.accept());
    b.tick().await?;
    let g_b = y.lock().unwrap().accepted.unwrap().to_vec();
    assert_eq!(view(&b).phase, Phase::Exchanging);
    b.dispatch(Incoming::Data(91, vec![2; 32])).await?;
    b.dispatch(Incoming::Data(ID.i, vec![3; 32])).await?;
    a.dispatch(Incoming::Phone(Call::Accepted(tt::PhoneCallAccepted {
        video: false,
        id: ID.i,
        access_hash: ID.hash,
        date: 0,
        admin_id: A,
        participant_id: B,
        g_b,
        protocol: protocol(),
    })))
    .await?;
    let (public, fingerprint) = x.lock().unwrap().confirmed.unwrap();
    b.dispatch(Incoming::Phone(Call::Call(full(public, fingerprint))))
        .await?;
    assert_eq!(view(&a).symbols, view(&b).symbols);
    assert!(view(&a).symbols.is_some());
    assert_eq!(view(&b).phase, Phase::Connecting);
    assert_eq!(x.lock().unwrap().starts, y.lock().unwrap().starts);
    assert_eq!(y.lock().unwrap().packets, vec![vec![3; 32]]);
    b.dispatch(Incoming::Phone(Call::Call(full(public, fingerprint))))
        .await?;
    assert_eq!(y.lock().unwrap().starts.len(), 1);
    a.media_event(Some(Update::Ready)).await;
    a.media_event(Some(Update::Data(vec![5; 75]))).await;
    assert_eq!(x.lock().unwrap().signaled, 1);
    let started = view(&a).started;
    a.media_event(Some(Update::Lost(true))).await;
    assert_eq!(view(&a).phase, Phase::Reconnecting);
    a.media_event(Some(Update::Lost(false))).await;
    assert_eq!(view(&a).started, started);
    b.media_event(Some(Update::Ready)).await;
    b.media_event(Some(Update::Muted(true))).await;
    assert!(view(&b).remote_muted);
    caller.stop();
    a.tick().await?;
    assert!(matches!(
        x.lock().unwrap().ended.as_slice(),
        [Reason::Hangup]
    ));
    b.remote(Call::Discarded(tt::PhoneCallDiscarded {
        need_debug: false,
        need_rating: false,
        video: false,
        id: ID.i,
        reason: Some(Reason::Hangup),
        duration: Some(1),
    }))
    .await?;
    assert!(receiver.stopped() && a.line.is_none() && b.line.is_none());
    assert!(y.lock().unwrap().ended.is_empty());
    b.offer(offer(hash)).await?;
    assert!(b.line.is_none());
    Ok(())
}
#[tokio::test]
async fn ignore_stale_disabled_unrelated_and_incompatible_and_only_reject_explicitly() -> Result<()>
{
    let (mut b, log) = mock(B);
    let base = offer([7; 32]);
    b.enabled.store(false, Release);
    b.offer(base.clone()).await?;
    b.enabled.store(true, Release);
    for index in 0..6 {
        let mut c = base.clone();
        match index {
            0 => c.admin_id = -1,
            1 => c.admin_id = B,
            2 => c.participant_id = 0,
            3 => c.date -= 120,
            4 => {
                let te::PhoneCallProtocol::Protocol(p) = &mut c.protocol;
                p.library_versions = vec!["11.0.0".into()];
            }
            _ => c.g_a_hash.clear(),
        }
        b.offer(c).await?;
        assert!(b.line.is_none());
    }
    assert_eq!(log.lock().unwrap().received, 0);
    b.offer(base.clone()).await?;
    b.line.as_mut().unwrap().expires = Instant::now();
    b.tick().await?;
    assert!(log.lock().unwrap().ended.is_empty());
    let (mut b, log) = mock(B);
    b.offer(base).await?;
    view(&b).control.stop();
    b.tick().await?;
    assert!(matches!(
        log.lock().unwrap().ended.as_slice(),
        [Reason::Busy]
    ));
    Ok(())
}
#[tokio::test]
async fn invalid_confirmation_can_never_start_audio() -> Result<()> {
    for fault in 0..7 {
        let (mut b, log) = mock(B);
        let a = test_exchange();
        let pub_a = a.public();
        b.offer(offer(a.commitment())).await?;
        view(&b).control.accept();
        b.tick().await?;
        let pub_b = log.lock().unwrap().accepted.unwrap();
        let shared = a.finish_outgoing(&pub_b)?;
        let mut c = full(pub_a, shared.fingerprint);
        match fault {
            0 => c.g_a_or_b[8] ^= 1,
            1 => c.key_fingerprint ^= 1,
            2 => c.admin_id = 909,
            3 => c.connections.clear(),
            4 => c.access_hash += 1,
            5 => {
                c.custom_parameters = Some(
                    tt::DataJson {
                        data: r#"{"network_use_mtproto":true}"#.to_string(),
                    }
                    .into(),
                )
            }
            _ => view(&b).control.stop(),
        }
        let _ = b.remote(Call::Call(c)).await;
        assert!(log.lock().unwrap().starts.is_empty());
    }
    Ok(())
}

#[tokio::test]
async fn video_invitation_can_be_answered_without_revealing_local_video() -> Result<()> {
    let (mut b, log) = mock(B);
    let mut incoming = offer([5; 32]);
    incoming.video = true;
    b.offer(incoming).await?;
    let c = view(&b).control.clone();
    assert!(c.video() && !c.camera() && !c.accepted());
    c.accept();
    assert!(!c.camera());
    c.stop();
    b.tick().await?;
    assert_eq!(log.lock().unwrap().received, 1);
    Ok(())
}
