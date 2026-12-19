//! Login stays in the protocol task. Neither OTPs nor QR links go through logs or files.
use super::{Mailbox, protocol::*};
use crate::session::Vault;
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use grammers_client::{
    Client, InvocationError,
    sender::SenderPoolHandle,
    tl::{enums as te, functions as tf, types as tt},
};
use grammers_session::{Session, updates::UpdatesLike};
use qrcode::{Color, QrCode};
use std::time::{Duration, Instant};
use tokio::sync::mpsc::Receiver;
use tokio::time::timeout;
use zeroize::Zeroizing;

pub(super) mod attempt;
mod password;
mod qr;
pub(crate) use qr::sample_qr;
mod phone;
#[cfg(test)]
mod replay;
const NETWORK: Duration = Duration::from_secs(45);

/// Only the transport varies between production and protocol replay tests.
/// TL construction, migration, validation and challenge handling are shared.
pub(super) trait AuthApi {
    async fn invoke<R: grammers_client::tl::RemoteCall>(
        &self,
        request: &R,
    ) -> Result<R::Return, InvocationError>;
}

impl AuthApi for Client {
    async fn invoke<R: grammers_client::tl::RemoteCall>(
        &self,
        request: &R,
    ) -> Result<R::Return, InvocationError> {
        Client::invoke(self, request).await
    }
}

pub(super) struct Auth<'a, C = Client> {
    pub client: &'a C,
    pub vault: &'a Vault,
    pub handle: &'a SenderPoolHandle,
    pub keys: &'a Keys,
    pub registration: Option<&'a crate::storage::Profile>,
    pub ui: &'a Mailbox,
    pub commands: &'a mut Receiver<Command>,
}

impl<C: AuthApi> Auth<'_, C> {
    pub async fn authorize(
        &mut self,
        how: Login,
        updates: &mut Receiver<UpdatesLike>,
    ) -> Result<bool> {
        let result = match how {
            Login::Resume => {
                match timeout(NETWORK, self.client.invoke(&tf::updates::GetState {})).await? {
                    Ok(_) => return Ok(true),
                    Err(InvocationError::Rpc(rpc)) if rpc.code == 401 => {
                        bail!("Сеанс завершён. Войдите заново")
                    }
                    Err(e) => return Err(e.into()),
                }
            }
            Login::Phone(phone) => self.by_phone(&phone).await,
            Login::Qr => self.qr_login(updates).await,
        };
        let Err(error) = result else {
            return result;
        };
        if !error
            .downcast_ref::<InvocationError>()
            .is_some_and(|e| e.is("SESSION_PASSWORD_NEEDED"))
        {
            return Err(error);
        }
        self.second_factor().await
    }

    /// Remember an accepted registration once, even when the window is
    /// closed on the QR or code screen. No user or session data is written.
    fn accepted_app(&mut self) {
        if let Some(profile) = self.registration.take() {
            // Saving the authorized profile below retries on storage errors.
            let _ = self.keys.share(profile, false);
        }
    }

    fn retry(&self, what: &str) {
        self.ui
            .emit(Event::Challenge(Challenge::Retry(what.into())));
    }

    async fn migrate(&self, dc: i32) -> Result<()> {
        ensure!(
            dc > 0 && self.vault.dc_option(dc)?.is_some(),
            "Недоступный центр данных Telegram"
        );
        let previous = self.vault.home_dc_id()?;
        if previous != dc {
            self.handle.disconnect_from_dc(previous);
            self.vault.set_home_dc_id(dc).await?;
        }
        Ok(())
    }
}

fn login_update(packet: UpdatesLike) -> bool {
    let accepted = |u: &te::Update| matches!(u, te::Update::LoginToken);
    match packet {
        UpdatesLike::Updates(te::Updates::UpdateShort(s)) => accepted(&s.update),
        UpdatesLike::Updates(te::Updates::Combined(c)) => c.updates.iter().any(accepted),
        UpdatesLike::Updates(te::Updates::Updates(u)) => u.updates.iter().any(accepted),
        _ => false,
    }
}

fn accept(authorization: te::auth::Authorization) -> Result<bool> {
    match authorization {
        te::auth::Authorization::Authorization(_) => Ok(true),
        te::auth::Authorization::SignUpRequired(_) => {
            bail!("Сначала создайте аккаунт в официальном мобильном приложении Telegram")
        }
    }
}
