//! Telegram SRP via grammers-crypto. Keep the password in a zeroizing
//! buffer, use a new OS nonce per attempt and send only the SRP proof.
use super::*;
use grammers_crypto::two_factor_auth::calculate_2fa;
use zeroize::Zeroize;

const REFRESH_AFTER: Duration = Duration::from_secs(60);
const OBSOLETE: &str = "Параметры входа изменились. Введите пароль ещё раз";
const BAD: &str = "Telegram прислал неполные параметры пароля. Начните вход заново";

struct Proof(tf::auth::CheckPassword);
impl Drop for Proof {
    fn drop(&mut self) {
        if let te::InputCheckPasswordSrp::Srp(proof) = &mut self.0.password {
            proof.a.zeroize();
            proof.m1.zeroize();
        }
    }
}

struct Settings {
    received: Instant,
    srp_id: i64,
    salt1: Vec<u8>,
    salt2: Vec<u8>,
    p: Vec<u8>,
    g: i32,
    b: Vec<u8>,
    hint: String,
}

impl Settings {
    fn parse(info: tt::account::Password) -> Result<Self> {
        ensure!(info.has_password, OBSOLETE);
        let Some(te::PasswordKdfAlgo::Sha256Sha256Pbkdf2Hmacsha512iter100000Sha256ModPow(kdf)) =
            info.current_algo
        else {
            bail!("Для этого способа входа обновите приложение")
        };
        let b = info.srp_b.context(BAD)?;
        ensure!(
            kdf.p.len() == 256
                && (2..=7).contains(&kdf.g)
                && (1..=256).contains(&b.len())
                && b.iter().any(|&v| v != 0)
                && (b.len() < 256 || b < kdf.p)
                && (1..=1024).contains(&kdf.salt1.len())
                && (1..=1024).contains(&kdf.salt2.len()),
            BAD
        );
        let hint: String = info
            .hint
            .unwrap_or_default()
            .chars()
            .filter(|c| !c.is_control())
            .take(128)
            .collect();
        Ok(Self {
            received: Instant::now(),
            srp_id: info.srp_id.context(BAD)?,
            salt1: kdf.salt1,
            salt2: kdf.salt2,
            p: kdf.p,
            g: kdf.g,
            b,
            hint: if hint.trim().is_empty() {
                String::new()
            } else {
                format!("Подсказка к паролю — {hint}")
            },
        })
    }

    fn proof(self, password: Zeroizing<String>) -> Result<Proof> {
        crate::dh::check_group(&self.p, self.g)?;
        let mut nonce = vec![0u8; 256];
        getrandom::fill(&mut nonce)
            .map_err(|_| anyhow::anyhow!("Windows не смогла подготовить вход"))?;
        let (mut m1, mut a) = calculate_2fa(
            &self.salt1,
            &self.salt2,
            &self.p,
            &self.g,
            self.b,
            nonce,
            password.as_bytes(),
        );
        let proof = Proof(tf::auth::CheckPassword {
            password: tt::InputCheckPasswordSrp {
                srp_id: self.srp_id,
                a: a.to_vec(),
                m1: m1.to_vec(),
            }
            .into(),
        });
        m1.zeroize();
        a.zeroize();
        Ok(proof)
    }
}

impl<C: AuthApi> Auth<'_, C> {
    async fn password_settings(&self) -> Result<Settings> {
        let te::account::Password::Password(info) =
            timeout(NETWORK, self.client.invoke(&tf::account::GetPassword {})).await??;
        Settings::parse(info)
    }
    pub(super) async fn second_factor(&mut self) -> Result<bool> {
        let mut first = self.password_settings().await?;
        self.ui
            .emit(Event::Challenge(Challenge::Password(std::mem::take(
                &mut first.hint,
            ))));
        let mut cached = Some(first);
        let mut gate = attempt::Gate::default();
        loop {
            let Some(Command::Password(password)) = gate.next(self).await else {
                return Ok(false);
            };
            if password.is_empty() {
                self.retry("Введите облачный пароль");
                continue;
            }
            // SRP parameters are single-use. A long pause while typing
            // warrants a fresh challenge before starting the calculation.
            let settings = match cached
                .take()
                .filter(|s| s.received.elapsed() < REFRESH_AFTER)
            {
                Some(s) => s,
                None => match self.password_settings().await {
                    Ok(s) => s,
                    Err(e)
                        if e.downcast_ref::<InvocationError>()
                            .is_some_and(|v| gate.defer(self, v)) =>
                    {
                        continue;
                    }
                    Err(e) => return Err(e),
                },
            };
            let proof = tokio::task::spawn_blocking(move || settings.proof(password))
                .await
                .context("Не удалось подготовить проверку пароля")??;
            match self.confirm(&proof.0).await {
                Ok(Some(auth)) => return accept(auth),
                Ok(None) => return Ok(true),
                Err(e) if gate.defer(self, &e) => continue,
                Err(e) if e.is("PASSWORD_HASH_INVALID") => self.retry("Неверный облачный пароль"),
                Err(e) if e.is("SRP_ID_INVALID") || e.is("SRP_PASSWORD_CHANGED") => {
                    self.retry(OBSOLETE)
                }
                Err(e) => return Err(e.into()),
            }
        }
    }
}
