use super::*;
use te::auth::{SentCode, SentCodeType as Delivery};

impl<C: AuthApi> Auth<'_, C> {
    // Only an explicit Back or slot change while a challenge is pending
    // invalidates it. A failed network request must never trigger a resend.
    async fn cancel_code(&self, phone: &str, hash: &str) {
        let request = tf::auth::CancelCode {
            phone_number: phone.to_owned(),
            phone_code_hash: hash.to_owned(),
        };
        let _ = timeout(Duration::from_millis(1800), self.client.invoke(&request)).await;
    }
    pub(super) async fn by_phone(&mut self, phone: &str) -> Result<bool> {
        // Use the raw constructors: login may require email, provide instant
        // authorization, or require payment. Those are normal protocol outcomes.
        let request = tf::auth::SendCode {
            phone_number: phone.to_owned(),
            api_id: self.keys.id,
            api_hash: self.keys.hash.clone(),
            settings: tt::CodeSettings {
                allow_flashcall: false,
                current_number: false,
                allow_app_hash: false,
                allow_missed_call: false,
                allow_firebase: false,
                unknown_number: false,
                logout_tokens: None,
                token: None,
                app_sandbox: None,
            }
            .into(),
        };
        let mut sent = match timeout(NETWORK, self.client.invoke(&request)).await? {
            Err(InvocationError::Rpc(e)) if e.code == 303 && e.value.is_some() => {
                self.migrate(e.value.unwrap_or_default() as i32).await?;
                timeout(NETWORK, self.client.invoke(&request)).await??
            }
            res => res?,
        };
        self.accepted_app();
        let mut gate = attempt::Gate::default();
        'challenge: loop {
            let info = match sent {
                SentCode::Success(ok) => return accept(ok.authorization),
                SentCode::PaymentRequired(_) => bail!(
                    "Telegram требует подтверждения оплаты SMS в официальном приложении. Доступен также вход по QR-коду"
                ),
                SentCode::Code(info) => info,
            };
            if matches!(info.r#type, Delivery::SetUpEmailRequired(_)) {
                let Some(next) = self.setup_email(phone, &info.phone_code_hash).await? else {
                    return Ok(false);
                };
                sent = next;
                continue;
            }
            let prompt = delivery_prompt(&info, Instant::now())?;
            let mut repeat = prompt.repeat;
            self.ui.emit(Event::Challenge(Challenge::Code(prompt)));
            loop {
                let answer = match gate.next(self).await {
                    Some(Command::Code(code)) => code,
                    Some(Command::CancelCode) => {
                        self.cancel_code(phone, &info.phone_code_hash).await;
                        return Ok(false);
                    }
                    Some(Command::Resend) => {
                        if !repeat.is_some_and(|r| r.at <= Instant::now()) {
                            self.retry("Повторная отправка пока недоступна");
                            continue;
                        }
                        let req = tf::auth::ResendCode {
                            phone_number: phone.to_owned(),
                            phone_code_hash: info.phone_code_hash.clone(),
                            reason: None,
                        };
                        match timeout(NETWORK, self.client.invoke(&req)).await? {
                            Ok(result) => {
                                sent = result;
                                continue 'challenge;
                            }
                            Err(e) if e.is("SEND_CODE_UNAVAILABLE") => {
                                repeat = None;
                                self.ui.emit(Event::Challenge(Challenge::RepeatUnavailable));
                                continue;
                            }
                            Err(e) => {
                                let Some(at) = attempt::deadline(&e) else {
                                    return Err(e.into());
                                };
                                if let Some(r) = &mut repeat {
                                    r.at = at;
                                }
                                self.ui.emit(Event::Challenge(Challenge::RepeatDelayed(at)));
                                continue;
                            }
                        }
                    }
                    _ => return Ok(false),
                };
                let code = answer.trim();
                if code.is_empty() {
                    self.retry("Введите код подтверждения");
                    continue;
                }
                let is_email = matches!(info.r#type, Delivery::EmailCode(_));
                let request = tf::auth::SignIn {
                    phone_number: phone.to_owned(),
                    phone_code_hash: info.phone_code_hash.clone(),
                    phone_code: (!is_email).then(|| code.to_owned()),
                    email_verification: is_email.then(|| email_code(code)),
                };
                match self.confirm(&request).await {
                    Ok(Some(auth)) => return accept(auth),
                    Ok(None) => return Ok(true),
                    Err(e) if gate.defer(self, &e) => continue,
                    Err(e)
                        if e.is("PHONE_CODE_INVALID")
                            || e.is("PHONE_CODE_EMPTY")
                            || e.is("EMAIL_CODE_INVALID")
                            || e.is("CODE_INVALID") =>
                    {
                        self.retry("Код не подошёл. Проверьте и повторите")
                    }
                    Err(e) => return Err(e.into()),
                }
            }
        }
    }

    async fn setup_email(&mut self, phone: &str, hash: &str) -> Result<Option<SentCode>> {
        let purpose: te::EmailVerifyPurpose = tt::EmailVerifyPurposeLoginSetup {
            phone_number: phone.into(),
            phone_code_hash: hash.into(),
        }
        .into();
        let mut gate = attempt::Gate::default();
        self.ui.emit(Event::Challenge(Challenge::SetupEmail));
        let sent = loop {
            let address = match gate.next(self).await {
                Some(Command::SetupEmail(v)) => v,
                Some(Command::CancelCode) => {
                    self.cancel_code(phone, hash).await;
                    return Ok(None);
                }
                _ => return Ok(None),
            };
            let request = tf::account::SendVerifyEmailCode {
                purpose: purpose.clone(),
                email: address.trim().to_owned(),
            };
            match timeout(NETWORK, self.client.invoke(&request)).await? {
                Ok(te::account::SentEmailCode::Code(info)) => break info,
                Err(e) if gate.defer(self, &e) => continue,
                Err(e) if e.is("EMAIL_INVALID") || e.is("EMAIL_NOT_ALLOWED") => {
                    self.retry("Telegram не принял этот адрес. Проверьте почту")
                }
                Err(e) => return Err(e.into()),
            }
        };
        self.ui.emit(Event::Challenge(Challenge::Code(CodePrompt {
            hint: format!(
                "Чтобы привязать почту для входа, введите код из письма на {}.",
                sent.email_pattern
            ),
            repeat: None,
            fragment: None,
            length: code_length(sent.length),
        })));
        loop {
            let code = match gate.next(self).await {
                Some(Command::Code(v)) => v,
                Some(Command::CancelCode) => {
                    self.cancel_code(phone, hash).await;
                    return Ok(None);
                }
                _ => return Ok(None),
            };
            let req = tf::account::VerifyEmail {
                purpose: purpose.clone(),
                verification: email_code(code.trim()),
            };
            match timeout(NETWORK, self.client.invoke(&req)).await? {
                Ok(te::account::EmailVerified::Login(info)) => return Ok(Some(info.sent_code)),
                Ok(_) => bail!("Почта подтверждена. Выполните вход ещё раз"),
                Err(e) if gate.defer(self, &e) => continue,
                Err(e) if e.is("CODE_INVALID") || e.is("EMAIL_CODE_INVALID") => {
                    self.retry("Код из письма не подошёл")
                }
                Err(e) => return Err(e.into()),
            }
        }
    }
}

fn email_code(value: &str) -> te::EmailVerification {
    tt::EmailVerificationCode {
        code: value.to_owned(),
    }
    .into()
}

fn code_length(n: i32) -> Option<usize> {
    (3..=10).contains(&n).then_some(n as usize)
}

fn delivery_prompt(sent: &tt::auth::SentCode, now: Instant) -> Result<CodePrompt> {
    let length = match &sent.r#type {
        Delivery::App(c) => code_length(c.length),
        Delivery::Sms(c) => code_length(c.length),
        Delivery::Call(c) => code_length(c.length),
        Delivery::MissedCall(c) => code_length(c.length),
        Delivery::EmailCode(c) => code_length(c.length),
        Delivery::FragmentSms(c) => code_length(c.length),
        _ => None,
    };
    use te::auth::CodeType;
    let repeat = sent.next_type.as_ref().map(|method| RepeatCode {
        at: now + Duration::from_secs(sent.timeout.unwrap_or(60).max(0) as u64),
        label: match method {
            CodeType::Sms => "Запросить код в SMS",
            CodeType::Call => "Запросить звонок",
            CodeType::FlashCall | CodeType::MissedCall => "Запросить пропущенный звонок",
            CodeType::FragmentSms => "Запросить код через Fragment",
        },
    });
    let mut fragment = None;
    let hint=match &sent.r#type {
        Delivery::App(_)=>"Код отправлен в Telegram на другом устройстве. Откройте служебный чат Telegram.".into(),
        Delivery::Sms(_)=>"Введите код из SMS от Telegram.".into(),
        Delivery::Call(_)=>"Ответьте на звонок Telegram и введите продиктованный код.".into(),
        Delivery::FlashCall(_)=>"Введите номер, с которого поступил звонок Telegram.".into(),
        Delivery::MissedCall(c)=>format!("Введите последние цифры номера из пропущенного звонка. Нужно цифр — {}.",c.length),
        Delivery::EmailCode(e)=>format!("Введите код, который Telegram отправил на {}.",e.email_pattern),
        Delivery::FragmentSms(f)=>{
            let url=url::Url::parse(&f.url).ok().filter(|u|u.scheme()=="https"&&u.host_str()==Some("fragment.com")&&u.username().is_empty()&&u.password().is_none()&&u.port().is_none());
            fragment=url.map(|u|u.to_string());
            "Введите код для своего анонимного номера из Fragment.".into()
        }
        Delivery::SmsWord(_)=>"Введите слово из SMS от Telegram.".into(),
        Delivery::SmsPhrase(_)=>"Введите фразу из SMS от Telegram целиком.".into(),
        Delivery::FirebaseSms(_) if repeat.is_some()=>"Для этого способа нужен официальный мобильный клиент. Дождитесь другого способа доставки или вернитесь к входу по QR-коду.".into(),
        Delivery::FirebaseSms(_)=>bail!("Telegram требует проверку в официальном мобильном приложении. Войдите по QR-коду"),
        Delivery::SetUpEmailRequired(_)=>bail!("Сначала укажите почту для входа"),
    };
    Ok(CodePrompt {
        hint,
        repeat,
        fragment,
        length,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resend_requires_server_proposal() -> Result<()> {
        let now = Instant::now();
        let mut s = tt::auth::SentCode {
            r#type: tt::auth::SentCodeTypeApp { length: 5 }.into(),
            phone_code_hash: String::new(),
            next_type: None,
            timeout: Some(42),
        };
        let p = delivery_prompt(&s, now)?;
        assert!(p.hint.contains("другом устройстве"));
        assert!(p.repeat.is_none());
        assert_eq!(p.length, Some(5));
        s.next_type = Some(te::auth::CodeType::Sms);
        assert_eq!(
            delivery_prompt(&s, now)?.repeat,
            Some(RepeatCode {
                at: now + Duration::from_secs(42),
                label: "Запросить код в SMS"
            })
        );
        s.r#type = tt::auth::SentCodeTypeSms { length: 6 }.into();
        assert!(delivery_prompt(&s, now)?.hint.contains("SMS"));
        assert_eq!(delivery_prompt(&s, now)?.length, Some(6));
        s.r#type = tt::auth::SentCodeTypeSmsPhrase { beginning: None }.into();
        assert_eq!(delivery_prompt(&s, now)?.length, None);
        Ok(())
    }
    #[test]
    fn fragment_link_has_exact_origin() -> Result<()> {
        for (link, ok) in [
            ("https://fragment.com/number/1", true),
            ("https://fragment.com.invalid/login", false),
            ("https://fake@fragment.com", false),
            ("file:///text", false),
        ] {
            let s = tt::auth::SentCode {
                r#type: tt::auth::SentCodeTypeFragmentSms {
                    url: link.to_owned(),
                    length: 5,
                }
                .into(),
                phone_code_hash: String::new(),
                next_type: None,
                timeout: None,
            };
            assert_eq!(delivery_prompt(&s, Instant::now())?.fragment.is_some(), ok);
        }
        Ok(())
    }
}
