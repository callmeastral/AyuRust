//! A QR belongs exclusively to one in-memory login attempt. Only Telegram
//! can confirm the resulting authorization, even after an updateLoginToken.
use super::*;
use te::auth::LoginToken;
use zeroize::Zeroize;

const INVALID: &str = "Telegram прислал некорректный QR-код. Повторите вход";
const CLOCK: &str = "Не удалось обновить QR-код. Проверьте дату и время в Windows";
const MAX_BYTES: usize = 512;

struct Export(tf::auth::ExportLoginToken);
impl Drop for Export {
    fn drop(&mut self) {
        self.0.api_hash.zeroize();
    }
}
struct Import(tf::auth::ImportLoginToken);
impl Drop for Import {
    fn drop(&mut self) {
        self.0.token.zeroize();
    }
}

fn data(bytes: &[u8], expires: i64) -> Result<Challenge> {
    ensure!((1..=MAX_BYTES).contains(&bytes.len()), INVALID);
    let mut payload = Zeroizing::new(String::with_capacity(20 + bytes.len().div_ceil(3) * 4));
    payload.push_str("tg://login?token=");
    URL_SAFE_NO_PAD.encode_string(bytes, &mut payload);
    let code = QrCode::new(payload.as_bytes())
        .ok()
        .context("Не получилось создать QR-код")?;
    let modules = code.width();
    let bits = Zeroizing::new(
        code.into_colors()
            .into_iter()
            .map(|c| c == Color::Dark)
            .collect(),
    );
    Ok(Challenge::Qr {
        modules,
        bits,
        expires,
    })
}

// Only for isolated rendering tests. Never used to replace a failed RPC.
pub(crate) fn sample_qr() -> Challenge {
    data(
        b"AyuRust offline scan fixture x1\x00\xfb\xff",
        chrono::Utc::now().timestamp() + 30,
    )
    .expect("fixed test payload fits")
}

impl<C: AuthApi> Auth<'_, C> {
    async fn exchange(&self) -> Result<Option<LoginToken>, InvocationError> {
        let request = Export(tf::auth::ExportLoginToken {
            api_id: self.keys.id,
            api_hash: self.keys.hash.clone(),
            except_ids: Vec::new(),
        });
        self.confirm(&request.0).await
    }

    pub(super) async fn qr_login(&mut self, updates: &mut Receiver<UpdatesLike>) -> Result<bool> {
        let mut stale = 0;
        loop {
            let mut answer = self.exchange().await;
            if let Ok(Some(LoginToken::MigrateTo(m))) = answer {
                let request = Import(tf::auth::ImportLoginToken { token: m.token });
                ensure!((1..=MAX_BYTES).contains(&request.0.token.len()), INVALID);
                self.migrate(m.dc_id).await?;
                answer = self.confirm(&request.0).await;
            }
            let token = match answer {
                Ok(None) => return Ok(true), // recovered by updates.getState
                Ok(Some(LoginToken::Success(s))) => return accept(s.authorization),
                Ok(Some(LoginToken::Token(t))) => Some(t),
                Ok(Some(LoginToken::MigrateTo(m))) => {
                    drop(Zeroizing::new(m.token));
                    bail!("Telegram не смог выбрать сервер для входа. Повторите попытку")
                }
                Err(e) if e.is("AUTH_TOKEN_EXPIRED") => None,
                Err(e) => return Err(e.into()),
            };
            let now = chrono::Utc::now().timestamp();
            let next = token.map(|t| (i64::from(t.expires), Zeroizing::new(t.token)));
            let Some((expires, bytes)) = next.filter(|(end, _)| *end > now) else {
                stale += 1;
                ensure!(stale <= 3, CLOCK);
                tokio::select! {
                    _=self.commands.recv()=>return Ok(false),
                    _=tokio::time::sleep(Duration::from_millis(350*stale))=>continue,
                }
            };
            // A machine with a badly skewed clock must not display a stale
            // token for hours or spin in a tight export loop.
            ensure!(expires - now <= 300, CLOCK);
            let deadline =
                tokio::time::Instant::now() + Duration::from_secs((expires - now) as u64);
            let challenge = data(&bytes, expires)?;
            drop(bytes);
            stale = 0;
            self.accepted_app();
            self.ui.emit(Event::Challenge(challenge));
            loop {
                tokio::select! {
                    biased;
                    _=self.commands.recv()=>return Ok(false),
                    _=tokio::time::sleep_until(deadline)=>break,
                    packet=updates.recv()=>if login_update(packet.context("Нет связи с Telegram")?){
                        self.ui.emit(Event::Challenge(Challenge::QrScanned));
                        break;
                    },
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_qr_for_empty_or_unbounded_payloads() {
        assert!(data(&[], 0).is_err());
        assert!(data(&[1; MAX_BYTES + 1], 0).is_err());
        assert!(
            matches!(data(&[255;MAX_BYTES], 0),Ok(Challenge::Qr {modules,bits,..}) if bits.len()==modules*modules)
        );
    }
}
