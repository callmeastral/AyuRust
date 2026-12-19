//! Per-connection liveness. A quiet account may receive no updates after
//! reconnecting. Check the home DC without touching messages or read state.
use super::{Event, Mailbox, Request};
use grammers_client::{
    InvocationError,
    sender::SenderPoolHandle,
    tl::{Deserializable, Serializable, enums as te, functions as tf},
};
use std::{
    future::Future,
    sync::{Mutex, MutexGuard},
    time::Duration,
};
use tokio::{
    sync::Notify,
    time::{Instant, sleep_until, timeout},
};

const IDLE: Duration = Duration::from_secs(75);
const LIMIT: Duration = Duration::from_secs(10);
const RETRY: [u64; 5] = [3, 6, 12, 24, 45];

struct Status {
    connected: bool,
    due: Instant,
    earliest: Instant,
    revision: u64,
    failures: usize,
}
impl Status {
    fn next(&self) -> Instant {
        self.due.max(self.earliest)
    }
}

pub(super) struct Link {
    ui: Mailbox,
    status: Mutex<Status>,
    wake: Notify,
}

pub(super) fn fatal(e: &InvocationError) -> bool {
    matches!(e, InvocationError::Session(_) | InvocationError::Dropped(_))
        || matches!(e,InvocationError::Rpc(r) if r.code==401||matches!(r.name.as_str(),"AUTH_KEY_DUPLICATED"|"SESSION_REVOKED"|"SESSION_EXPIRED"|"AUTH_KEY_UNREGISTERED"|"USER_DEACTIVATED"|"USER_DEACTIVATED_BAN"))
}

fn pause(e: &InvocationError) -> Option<Duration> {
    match e {
        InvocationError::Rpc(r) if r.code == 420 => {
            Some(Duration::from_secs(u64::from(r.value.unwrap_or(60).max(1))))
        }
        _ => None,
    }
}

fn disconnected(e: &InvocationError) -> bool {
    matches!(e, InvocationError::Io(_) | InvocationError::Transport(_))
}

pub(super) fn checks_home(req: &Request) -> bool {
    matches!(
        req,
        Request::Dialogs
            | Request::History { .. }
            | Request::InWindow { .. }
            | Request::CatchUp { .. }
            | Request::Contacts
            | Request::DeliveryDetails(..)
    )
}

impl Link {
    pub(super) fn new(ui: &Mailbox) -> Self {
        let now = Instant::now();
        Self {
            ui: ui.clone(),
            status: Mutex::new(Status {
                connected: true,
                due: now + IDLE,
                earliest: now,
                revision: 0,
                failures: 0,
            }),
            wake: Notify::new(),
        }
    }

    fn state(&self) -> MutexGuard<'_, Status> {
        self.status.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn edge(&self, s: &mut Status, online: bool) {
        if s.connected != online {
            s.connected = online;
            self.ui.emit(Event::Connected(online));
        }
    }

    pub(super) fn received(&self) {
        let mut s = self.state();
        self.edge(&mut s, true);
        s.failures = 0;
        s.revision = s.revision.wrapping_add(1);
        s.due = Instant::now() + IDLE;
    }

    // Job failures could be limited to a file DC or a local operation.
    // Advance an idle check, never decide connectivity from one of those.
    pub(super) fn suspect(&self) {
        let mut s = self.state();
        let due = Instant::now() + Duration::from_millis(650);
        if s.connected && s.failures == 0 && due < s.due {
            s.due = due;
            self.wake.notify_one();
        }
    }

    fn offline(&self, s: &mut Status) {
        self.edge(s, false);
        s.revision = s.revision.wrapping_add(1);
        s.due = Instant::now() + Duration::from_secs(RETRY[s.failures]);
        s.failures = (s.failures + 1).min(RETRY.len() - 1);
    }

    pub(super) fn stream_failure(&self, e: &InvocationError) -> Duration {
        if let Some(delay) = pause(e) {
            let mut s = self.state();
            s.earliest = s.earliest.max(Instant::now() + delay);
            return delay;
        }
        if disconnected(e) {
            let mut s = self.state();
            if s.connected {
                self.offline(&mut s);
                self.wake.notify_one();
            }
        }
        Duration::from_secs(4)
    }

    /// Only this monitor sends probes. Other producers change the schedule
    /// without spawning or cancelling tasks on every push update.
    async fn watch<F, Fut>(&self, mut check: F) -> anyhow::Result<()>
    where
        F: FnMut() -> Fut,
        Fut: Future<Output = Result<(), InvocationError>>,
    {
        loop {
            let due = self.state().next();
            tokio::select! {
                _=sleep_until(due)=>{},
                _=self.wake.notified()=>continue,
            }
            let revision = {
                let s = self.state();
                if s.next() > Instant::now() {
                    continue;
                }
                s.revision
            };
            let error = match timeout(LIMIT, check()).await {
                Ok(Ok(())) => {
                    self.received();
                    continue;
                }
                Ok(Err(e)) if fatal(&e) => return Err(e.into()),
                Ok(Err(e)) => Some(e),
                Err(_) => None,
            };
            let mut s = self.state();
            if let Some(delay) = error.as_ref().and_then(pause) {
                s.earliest = s.earliest.max(Instant::now() + delay);
                continue;
            }
            // A later received message outranks a stale timeout.
            if s.revision != revision {
                continue;
            }
            if error.as_ref().is_none_or(disconnected) {
                self.offline(&mut s);
            } else {
                s.due = Instant::now()
                    + if s.connected {
                        IDLE
                    } else {
                        Duration::from_secs(12)
                    };
            }
        }
    }

    pub(super) async fn monitor(&self, handle: &SenderPoolHandle, home: i32) -> anyhow::Result<()> {
        self.watch(|| async {
            // Bypass the generic retry timer so an explicit server delay is
            // respected even if it exceeds the probe deadline.
            let payload = tf::updates::GetState {}.to_bytes();
            let response = handle.raw_invoke_in_dc(home, payload).await?;
            te::updates::State::from_bytes(&response)?;
            Ok(())
        })
        .await
    }
}

pub(super) fn transport_error(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<InvocationError>()
        .is_some_and(disconnected)
}

#[cfg(test)]
mod tests {
    use super::*;
    use grammers_client::tl::types as tt;
    use std::{cell::Cell, sync::mpsc};
    use tokio::time::sleep;

    fn setup() -> (Link, mpsc::Receiver<Event>) {
        let (tx, rx) = mpsc::channel();
        (
            Link::new(&Mailbox {
                tx,
                ctx: Default::default(),
            }),
            rx,
        )
    }
    fn rpc(code: i32, name: &str) -> InvocationError {
        InvocationError::Rpc(
            tt::RpcError {
                error_code: code,
                error_message: name.into(),
            }
            .into(),
        )
    }
    fn offline() -> InvocationError {
        InvocationError::Io(std::io::ErrorKind::ConnectionReset.into())
    }
    fn revoked() -> InvocationError {
        rpc(401, "SESSION_REVOKED")
    }
    fn edges(rx: &mpsc::Receiver<Event>) -> Vec<bool> {
        rx.try_iter()
            .map(|e| {
                if let Event::Connected(v) = e {
                    v
                } else {
                    panic!("non-status event")
                }
            })
            .collect()
    }

    #[tokio::test(start_paused = true)]
    async fn quiet_account_recovers_after_stream_error_without_waiting_for_a_message() {
        let (link, rx) = setup();
        let started = Instant::now();
        let task = link.watch(|| async { Ok(()) });
        let scenario = async {
            sleep(Duration::from_secs(1)).await;
            link.stream_failure(&offline());
            link.stream_failure(&offline());
            sleep(Duration::from_millis(2900)).await;
            assert_eq!(edges(&rx), vec![false]);
            sleep(Duration::from_millis(200)).await;
            assert_eq!(edges(&rx), vec![true]);
            assert!(started.elapsed() < Duration::from_secs(5));
            link.received();
            assert!(edges(&rx).is_empty());
        };
        tokio::select! {r=task=>panic!("monitor ended {r:?}"),_=scenario=>{}}
    }

    #[tokio::test(start_paused = true)]
    async fn outage_backoff_is_bounded_and_session_revocation_terminates_once() {
        let (link, rx) = setup();
        let mut times = vec![];
        let start = Instant::now();
        let result = link
            .watch(|| {
                times.push(start.elapsed().as_secs());
                std::future::ready(match times.len() {
                    1..=6 => Err(offline()),
                    7 => Ok(()),
                    _ => Err(revoked()),
                })
            })
            .await
            .unwrap_err();
        assert!(result.downcast_ref::<InvocationError>().is_some_and(fatal));
        assert_eq!(times, vec![75, 78, 84, 96, 120, 165, 210, 285]);
        assert_eq!(edges(&rx), vec![false, true]);
    }

    #[tokio::test(start_paused = true)]
    async fn stale_probe_timeout_cannot_replace_newer_activity() {
        let (link, rx) = setup();
        let count = Cell::new(0);
        let watch = link.watch(|| async {
            count.set(count.get() + 1);
            sleep(Duration::from_secs(50)).await;
            Err(offline())
        });
        let scenario = async {
            sleep(Duration::from_secs(55)).await;
            link.received();
            sleep(Duration::from_secs(40)).await;
            assert_eq!(count.get(), 0);
            sleep(Duration::from_secs(38)).await;
            assert_eq!(count.get(), 1);
            link.received();
            sleep(Duration::from_secs(14)).await;
            assert!(edges(&rx).is_empty());
            assert!(link.state().connected);
        };
        tokio::select! {r=watch=>panic!("monitor ended {r:?}"),_=scenario=>{}}
    }

    #[tokio::test(start_paused = true)]
    async fn timeout_then_recovery_repaints_each_transition_once() {
        let (link, rx) = setup();
        let count = Cell::new(0);
        let watch = link.watch(|| async {
            count.set(count.get() + 1);
            if count.get() == 1 {
                std::future::pending::<()>().await;
            }
            Ok(())
        });
        let scenario = async {
            link.suspect();
            link.suspect();
            sleep(Duration::from_secs(11)).await;
            assert_eq!(edges(&rx), vec![false]);
            link.suspect();
            sleep(Duration::from_secs(4)).await;
            assert_eq!(edges(&rx), vec![true]);
            assert_eq!(count.get(), 2);
        };
        tokio::select! {r=watch=>panic!("monitor ended {r:?}"),_=scenario=>{}}
    }

    #[tokio::test(start_paused = true)]
    async fn flood_deadline_survives_unrelated_activity_and_media_errors() {
        let (link, rx) = setup();
        assert_eq!(
            link.stream_failure(&rpc(420, "FLOOD_WAIT_105")),
            Duration::from_secs(105)
        );
        assert_eq!(
            link.stream_failure(&rpc(400, "CHANNEL_PRIVATE")),
            Duration::from_secs(4)
        );
        let count = Cell::new(0);
        let watch = link.watch(|| async {
            count.set(count.get() + 1);
            Err(rpc(420, "FLOOD_WAIT_120"))
        });
        let scenario = async {
            sleep(Duration::from_secs(82)).await;
            link.suspect();
            sleep(Duration::from_secs(22)).await;
            assert_eq!(count.get(), 0);
            sleep(Duration::from_secs(3)).await;
            assert_eq!(count.get(), 1);
            link.received();
            link.suspect();
            sleep(Duration::from_secs(112)).await;
            assert_eq!(count.get(), 1);
            assert!(edges(&rx).is_empty());
            sleep(Duration::from_secs(8)).await;
            assert_eq!(count.get(), 2);
        };
        tokio::select! {r=watch=>panic!("monitor ended {r:?}"),_=scenario=>{}}
    }

    #[test]
    fn only_lost_sessions_and_dead_runners_end_the_stream() {
        for e in [
            revoked(),
            rpc(406, "AUTH_KEY_DUPLICATED"),
            rpc(401, "AUTH_KEY_UNREGISTERED"),
            InvocationError::Dropped("worker ended"),
        ] {
            assert!(fatal(&e));
        }
        for e in [
            offline(),
            rpc(400, "CHANNEL_PRIVATE"),
            rpc(420, "FLOOD_WAIT_2"),
            rpc(500, "INTERNAL"),
        ] {
            assert!(!fatal(&e));
        }
    }
}
