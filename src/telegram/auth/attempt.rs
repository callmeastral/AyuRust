//! Login is driven by the user's actions. The transport may automatically
//! retry ordinary requests only after the session has been established.
use super::*;
use grammers_client::sender::{AutoSleep, RetryContext, RetryPolicy};
use std::{
    ops::ControlFlow,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

#[derive(Clone, Default)]
pub(in crate::telegram) struct Transport(Arc<AtomicBool>);

impl Transport {
    pub(in crate::telegram) fn connected(&self) {
        self.0.store(true, Ordering::Release);
    }
}

impl RetryPolicy for Transport {
    fn should_retry(&self, ctx: &RetryContext) -> ControlFlow<(), Duration> {
        if self.0.load(Ordering::Acquire) {
            AutoSleep::default().should_retry(ctx)
        } else {
            ControlFlow::Break(())
        }
    }
}

pub(in crate::telegram) fn deadline(error: &InvocationError) -> Option<Instant> {
    let InvocationError::Rpc(rpc) = error else {
        return None;
    };
    if rpc.code != 420
        || !matches!(
            rpc.name.as_str(),
            "FLOOD_WAIT" | "FLOOD_PREMIUM_WAIT" | "FLOOD_TEST_PHONE_WAIT"
        )
    {
        return None;
    }
    Instant::now().checked_add(Duration::from_secs(u64::from(
        rpc.value.unwrap_or(60).max(1),
    )))
}

#[derive(Default)]
pub(super) struct Gate(Option<Instant>);

impl Gate {
    pub(super) fn defer<C: AuthApi>(
        &mut self,
        auth: &Auth<'_, C>,
        error: &InvocationError,
    ) -> bool {
        if let Some(at) = deadline(error) {
            self.0 = Some(at);
            auth.ui.emit(Event::Challenge(Challenge::Wait(at)));
            true
        } else {
            false
        }
    }
    pub(super) async fn next<C: AuthApi>(&mut self, auth: &mut Auth<'_, C>) -> Option<Command> {
        loop {
            let cmd = auth.commands.recv().await?;
            if matches!(cmd, Command::CancelCode) {
                return Some(cmd);
            }
            if let Some(at) = self.0.filter(|v| *v > Instant::now()) {
                auth.ui.emit(Event::Challenge(Challenge::Wait(at)));
                continue;
            }
            self.0 = None;
            return Some(cmd);
        }
    }
}

impl<C: AuthApi> Auth<'_, C> {
    // If the server accepted a code, QR or SRP proof but the response was lost, a read-only
    // state check can recover the new session without submitting it twice.
    pub(super) async fn confirm<R>(&self, request: &R) -> Result<Option<R::Return>, InvocationError>
    where
        R: grammers_client::tl::RemoteCall,
    {
        let failure = match timeout(NETWORK, self.client.invoke(request)).await {
            Ok(Ok(a)) => return Ok(Some(a)),
            Ok(Err(e @ InvocationError::Io(_))) => e,
            Ok(Err(e)) => return Err(e),
            Err(_) => InvocationError::Io(std::io::Error::from(std::io::ErrorKind::TimedOut)),
        };
        match timeout(
            Duration::from_secs(8),
            self.client.invoke(&tf::updates::GetState {}),
        )
        .await
        {
            Ok(Ok(_)) => Ok(None),
            Ok(Err(e)) if e.is("SESSION_PASSWORD_NEEDED") => Err(e),
            _ => Err(failure),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rpc(name: &str, code: i32) -> InvocationError {
        InvocationError::Rpc(
            tt::RpcError {
                error_code: code,
                error_message: name.into(),
            }
            .into(),
        )
    }
    #[test]
    fn login_transport_never_reissues_requests_after_an_uncertain_reply() {
        let parent = Transport::default();
        let network = parent.clone();
        for error in [
            rpc("FLOOD_WAIT_1", 420),
            InvocationError::Io(std::io::Error::from(std::io::ErrorKind::TimedOut)),
        ] {
            let ctx = RetryContext {
                fail_count: std::num::NonZeroU32::MIN,
                slept_so_far: Duration::ZERO,
                error,
            };
            assert!(network.should_retry(&ctx).is_break());
            assert!(AutoSleep::default().should_retry(&ctx).is_continue());
        }
        parent.connected();
        let ctx = RetryContext {
            fail_count: std::num::NonZeroU32::MIN,
            slept_so_far: Duration::ZERO,
            error: rpc("FLOOD_WAIT_1", 420),
        };
        assert_eq!(
            network.should_retry(&ctx),
            AutoSleep::default().should_retry(&ctx)
        );
    }
    #[test]
    fn login_wait_is_a_server_deadline() {
        let start = Instant::now();
        assert!(deadline(&rpc("FLOOD_WAIT_172", 420)).unwrap() >= start + Duration::from_secs(172));
        assert!(deadline(&rpc("FLOOD_WAIT_30", 400)).is_none());
        assert!(deadline(&rpc("PHONE_NUMBER_FLOOD", 400)).is_none());
        assert!(deadline(&rpc("SLOWMODE_WAIT_42", 420)).is_none());
    }
}
