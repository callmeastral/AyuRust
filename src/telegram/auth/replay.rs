//! Deterministic offline protocol tests. Never start a network runner, open a
//! user profile, or use input other than these synthetic, reserved values.
use super::*;
use grammers_client::{
    SenderPool,
    tl::{Deserializable, RemoteCall, Serializable},
};
use std::{
    cell::RefCell,
    collections::VecDeque,
    sync::{Arc, mpsc},
};
use tokio::sync::mpsc as queue;

const PHONE: &str = "+12025550101";
const APP: i32 = 12345;

struct Exchange {
    expected: Vec<u8>,
    response: Result<Vec<u8>, InvocationError>,
}

#[derive(Default)]
struct Script(RefCell<VecDeque<Exchange>>);

impl Script {
    fn expect<R>(&self, rpc: R, response: R::Return)
    where
        R: RemoteCall,
        R::Return: Serializable,
    {
        self.0.borrow_mut().push_back(Exchange {
            expected: rpc.to_bytes(),
            response: Ok(response.to_bytes()),
        });
    }
    fn reject<R: RemoteCall>(&self, rpc: R, code: i32, name: &str) {
        self.0.borrow_mut().push_back(Exchange {
            expected: rpc.to_bytes(),
            response: Err(InvocationError::Rpc(
                tt::RpcError {
                    error_code: code,
                    error_message: name.into(),
                }
                .into(),
            )),
        });
    }
}

impl AuthApi for Script {
    async fn invoke<R: RemoteCall>(&self, request: &R) -> Result<R::Return, InvocationError> {
        let exchange = self.0.borrow_mut().pop_front().expect("unexpected RPC");
        if std::any::type_name::<R>() == std::any::type_name::<tf::auth::CheckPassword>() {
            // Each proof uses fresh OS randomness. Only the challenge id
            // and the shape of the public values are deterministic.
            let bytes = Zeroizing::new(request.to_bytes());
            let te::InputCheckPasswordSrp::Srp(p) =
                te::InputCheckPasswordSrp::from_bytes(&bytes[4..]).unwrap()
            else {
                panic!("missing proof")
            };
            assert!(proof_for(p.srp_id).to_bytes() == exchange.expected);
            assert_eq!((p.a.len(), p.m1.len()), (256, 32));
            assert!(p.a.iter().any(|v| *v != 0) && p.m1.iter().any(|v| *v != 0));
        } else {
            assert!(
                request.to_bytes() == exchange.expected,
                "wrong {} request",
                std::any::type_name::<R>()
            );
        }
        Ok(R::Return::from_bytes(&exchange.response?).expect("synthetic response"))
    }
}

struct Harness {
    server: Script,
    vault: Arc<Vault>,
    control: SenderPoolHandle,
    keys: Keys,
    ui: Mailbox,
    events: mpsc::Receiver<Event>,
    input: Option<queue::Sender<Command>>,
    commands: Receiver<Command>,
}
impl Harness {
    fn new() -> Self {
        let vault = Arc::new(Vault::fresh(APP));
        // Only a control handle is needed to exercise migration. Dropping
        // the unstarted runner makes it impossible to open a connection.
        let control = SenderPool::new(vault.clone(), APP).handle.thin;
        let (tx, events) = mpsc::channel();
        let ui = Mailbox {
            tx,
            ctx: Default::default(),
        };
        let (input, commands) = queue::channel(16);
        Self {
            server: Script::default(),
            vault,
            control,
            keys: Keys::parse(&APP.to_string(), &"a".repeat(32), "").unwrap(),
            ui,
            events,
            input: Some(input),
            commands,
        }
    }
    fn auth(&mut self) -> Auth<'_, Script> {
        Auth {
            client: &self.server,
            vault: &self.vault,
            handle: &self.control,
            keys: &self.keys,
            registration: None,
            ui: &self.ui,
            commands: &mut self.commands,
        }
    }
    fn answer(&self, cmd: Command) {
        self.input.as_ref().unwrap().try_send(cmd).expect("input");
    }
    fn code(&self, value: &str) {
        self.answer(Command::Code(Zeroizing::new(value.into())));
    }
    fn challenge(&self) -> Challenge {
        let Event::Challenge(c) = self.events.try_recv().expect("missing screen") else {
            panic!("unexpected event")
        };
        c
    }
    fn complete(&self) {
        assert!(self.server.0.borrow().is_empty(), "RPC skipped");
        assert!(self.events.try_recv().is_err(), "extra prompt");
        assert!(self.commands.is_empty(), "unused input");
    }
    async fn phone(&mut self) -> Result<bool> {
        self.input.take();
        timeout(Duration::from_secs(2), self.auth().by_phone(PHONE)).await?
    }
}

fn send_code() -> tf::auth::SendCode {
    tf::auth::SendCode {
        phone_number: PHONE.into(),
        api_id: APP,
        api_hash: "a".repeat(32),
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
    }
}
fn sent(hash: &str, delivery: te::auth::SentCodeType, retry: Option<i32>) -> te::auth::SentCode {
    tt::auth::SentCode {
        r#type: delivery,
        phone_code_hash: hash.into(),
        next_type: retry.map(|_| te::auth::CodeType::Sms),
        timeout: retry,
    }
    .into()
}
fn app_delivery(retry: Option<i32>) -> te::auth::SentCode {
    sent(
        "first",
        tt::auth::SentCodeTypeApp { length: 5 }.into(),
        retry,
    )
}
fn resend() -> tf::auth::ResendCode {
    tf::auth::ResendCode {
        phone_number: PHONE.into(),
        phone_code_hash: "first".into(),
        reason: None,
    }
}
fn sign(hash: &str, code: &str) -> tf::auth::SignIn {
    tf::auth::SignIn {
        phone_number: PHONE.into(),
        phone_code_hash: hash.into(),
        phone_code: Some(code.into()),
        email_verification: None,
    }
}
fn approved() -> te::auth::Authorization {
    tt::auth::Authorization {
        setup_password_required: false,
        otherwise_relogin_days: None,
        tmp_sessions: None,
        future_auth_token: None,
        user: tt::UserEmpty { id: 42 }.into(),
    }
    .into()
}

#[tokio::test]
async fn migration_resend_and_wrong_code_keep_the_latest_challenge() -> Result<()> {
    let mut h = Harness::new();
    let dc = if h.vault.home_dc_id()? == 2 { 4 } else { 2 };
    h.server
        .reject(send_code(), 303, &format!("PHONE_MIGRATE_{dc}"));
    h.server.expect(send_code(), app_delivery(Some(0)));
    h.server.expect(
        resend(),
        sent(
            "second",
            tt::auth::SentCodeTypeSms { length: 6 }.into(),
            None,
        ),
    );
    h.server
        .reject(sign("second", "000000"), 400, "PHONE_CODE_INVALID");
    h.server.expect(sign("second", "000001"), approved());
    h.answer(Command::Resend);
    h.code("000000");
    h.code(" 000001 ");
    assert!(h.phone().await?);
    assert_eq!(h.vault.home_dc_id()?, dc);
    assert!(matches!(h.challenge(),Challenge::Code(c) if c.length==Some(5)&&c.repeat.is_some()));
    assert!(matches!(h.challenge(),Challenge::Code(c) if c.length==Some(6)&&c.repeat.is_none()));
    assert!(matches!(h.challenge(), Challenge::Retry(_)));
    h.complete();
    Ok(())
}

#[tokio::test]
async fn early_or_declined_repeats_cannot_send_unrequested_sms() -> Result<()> {
    for wait in [None, Some(42), Some(0)] {
        let mut h = Harness::new();
        h.server.expect(send_code(), app_delivery(wait));
        if wait == Some(0) {
            h.server.reject(resend(), 400, "SEND_CODE_UNAVAILABLE");
        }
        h.server.expect(sign("first", "00001"), approved());
        h.answer(Command::Resend);
        h.answer(Command::Resend);
        h.code("00001");
        assert!(h.phone().await?);
        assert!(matches!(h.challenge(), Challenge::Code(_)));
        if wait == Some(0) {
            assert!(matches!(h.challenge(), Challenge::RepeatUnavailable));
        } else {
            assert!(matches!(h.challenge(), Challenge::Retry(_)));
        }
        assert!(matches!(h.challenge(), Challenge::Retry(_)));
        h.complete();
    }
    Ok(())
}

#[tokio::test]
async fn cancel_or_cloud_password_never_implicitly_sign_in() -> Result<()> {
    let mut h = Harness::new();
    h.server.expect(send_code(), app_delivery(None));
    assert!(!h.phone().await?);
    assert!(matches!(h.challenge(), Challenge::Code(_)));
    h.complete();

    let mut h = Harness::new();
    h.server.expect(send_code(), app_delivery(None));
    h.server
        .reject(sign("first", "00001"), 401, "SESSION_PASSWORD_NEEDED");
    h.code("00001");
    let error = h.phone().await.unwrap_err();
    assert!(
        error
            .downcast_ref::<InvocationError>()
            .is_some_and(|e| e.is("SESSION_PASSWORD_NEEDED"))
    );
    assert!(matches!(h.challenge(), Challenge::Code(_)));
    h.complete();
    Ok(())
}

#[tokio::test]
async fn setup_email_verifies_the_address_before_using_the_new_login_challenge() -> Result<()> {
    let mut h = Harness::new();
    let address = "test@example.invalid";
    let purpose: te::EmailVerifyPurpose = tt::EmailVerifyPurposeLoginSetup {
        phone_number: PHONE.into(),
        phone_code_hash: "bind".into(),
    }
    .into();
    h.server.expect(
        send_code(),
        sent(
            "bind",
            tt::auth::SentCodeTypeSetUpEmailRequired {
                apple_signin_allowed: false,
                google_signin_allowed: false,
            }
            .into(),
            None,
        ),
    );
    let verify_address = |email: &str| tf::account::SendVerifyEmailCode {
        purpose: purpose.clone(),
        email: email.into(),
    };
    h.server.reject(verify_address("bad"), 400, "EMAIL_INVALID");
    h.server.expect(
        verify_address(address),
        tt::account::SentEmailCode {
            email_pattern: "t***@example.invalid".into(),
            length: 6,
        }
        .into(),
    );
    let confirm = |code: &str| tf::account::VerifyEmail {
        purpose: purpose.clone(),
        verification: tt::EmailVerificationCode { code: code.into() }.into(),
    };
    h.server.reject(confirm("000002"), 400, "CODE_INVALID");
    h.server.expect(
        confirm("000003"),
        tt::account::EmailVerifiedLogin {
            email: address.into(),
            sent_code: sent(
                "new",
                tt::auth::SentCodeTypeEmailCode {
                    apple_signin_allowed: false,
                    google_signin_allowed: false,
                    email_pattern: "t***@example.invalid".into(),
                    length: 5,
                    reset_available_period: None,
                    reset_pending_date: None,
                }
                .into(),
                None,
            ),
        }
        .into(),
    );
    // The email login uses email_verification, not the phone_code field.
    h.server.expect(
        tf::auth::SignIn {
            phone_number: PHONE.into(),
            phone_code_hash: "new".into(),
            phone_code: None,
            email_verification: Some(
                tt::EmailVerificationCode {
                    code: "00005".into(),
                }
                .into(),
            ),
        },
        approved(),
    );
    for s in ["bad", address] {
        h.answer(Command::SetupEmail(Zeroizing::new(s.into())));
    }
    h.code("000002");
    h.code("000003");
    h.code("00005");
    assert!(h.phone().await?);
    assert!(matches!(h.challenge(), Challenge::SetupEmail));
    assert!(matches!(h.challenge(), Challenge::Retry(_)));
    assert!(
        matches!(h.challenge(),Challenge::Code(c) if c.length==Some(6) && !c.hint.contains(address))
    );
    assert!(matches!(h.challenge(), Challenge::Retry(_)));
    assert!(
        matches!(h.challenge(),Challenge::Code(c) if c.length==Some(5) && !c.hint.contains(address))
    );
    h.complete();
    Ok(())
}

#[tokio::test]
async fn qr_waits_for_update_and_imports_in_the_requested_dc() -> Result<()> {
    let mut h = Harness::new();
    let dc = if h.vault.home_dc_id()? == 2 { 4 } else { 2 };
    let (tx, mut updates) = queue::channel(4);
    let export = || tf::auth::ExportLoginToken {
        api_id: APP,
        api_hash: "a".repeat(32),
        except_ids: vec![],
    };
    let deadline = chrono::Utc::now().timestamp() as i32 + 30;
    h.server.expect(
        export(),
        tt::auth::LoginToken {
            expires: deadline,
            token: vec![0, 7, 5, 229],
        }
        .into(),
    );
    h.server.expect(
        export(),
        tt::auth::LoginTokenMigrateTo {
            dc_id: dc,
            token: vec![8, 0, 4],
        }
        .into(),
    );
    h.server.expect(
        tf::auth::ImportLoginToken {
            token: vec![8, 0, 4],
        },
        tt::auth::LoginTokenSuccess {
            authorization: approved(),
        }
        .into(),
    );
    let update = tt::UpdateShort {
        update: te::Update::LoginToken,
        date: deadline - 20,
    };
    tx.try_send(UpdatesLike::Updates(update.into()))
        .expect("login event");
    assert!(timeout(Duration::from_secs(2), h.auth().qr_login(&mut updates)).await??);
    assert!(
        matches!(h.challenge(),Challenge::Qr{modules,bits,expires} if modules>=21 && bits.len()==modules*modules && expires==i64::from(deadline))
    );
    assert!(matches!(h.challenge(), Challenge::QrScanned));
    assert_eq!(h.vault.home_dc_id()?, dc);
    assert!(updates.is_empty());
    h.complete();
    Ok(())
}

#[tokio::test]
async fn immediate_authorization_and_unregistered_numbers_do_not_prompt_for_a_code() -> Result<()> {
    let mut h = Harness::new();
    h.server.expect(
        send_code(),
        tt::auth::SentCodeSuccess {
            authorization: approved(),
        }
        .into(),
    );
    assert!(h.phone().await?);
    h.complete();
    let mut h = Harness::new();
    h.server.expect(
        send_code(),
        tt::auth::SentCodeSuccess {
            authorization: tt::auth::AuthorizationSignUpRequired {
                terms_of_service: None,
            }
            .into(),
        }
        .into(),
    );
    let error = h.phone().await.unwrap_err().to_string();
    assert!(error.contains("создайте аккаунт") && !error.contains(PHONE));
    h.complete();
    Ok(())
}

#[tokio::test]
async fn back_abandons_only_the_latest_code_and_never_retries_automatically() -> Result<()> {
    for expired in [false, true] {
        let mut h = Harness::new();
        h.server.expect(send_code(), app_delivery(Some(0)));
        h.server.expect(
            resend(),
            sent(
                "second",
                tt::auth::SentCodeTypeSms { length: 5 }.into(),
                None,
            ),
        );
        let cancel = tf::auth::CancelCode {
            phone_number: PHONE.into(),
            phone_code_hash: "second".into(),
        };
        if expired {
            h.server.reject(cancel, 400, "PHONE_CODE_EXPIRED")
        } else {
            h.server.expect(cancel, true)
        }
        h.answer(Command::Resend);
        h.answer(Command::CancelCode);
        assert!(!h.phone().await?);
        assert!(matches!(h.challenge(), Challenge::Code(_)));
        assert!(matches!(h.challenge(), Challenge::Code(_)));
        h.complete();
    }
    Ok(())
}

#[tokio::test]
async fn backing_out_of_email_setup_cancels_without_binding_an_address() -> Result<()> {
    for sent_email in [false, true] {
        let mut h = Harness::new();
        h.server.expect(
            send_code(),
            sent(
                "set",
                tt::auth::SentCodeTypeSetUpEmailRequired {
                    apple_signin_allowed: false,
                    google_signin_allowed: false,
                }
                .into(),
                None,
            ),
        );
        if sent_email {
            let purpose = tt::EmailVerifyPurposeLoginSetup {
                phone_number: PHONE.into(),
                phone_code_hash: "set".into(),
            };
            h.server.expect(
                tf::account::SendVerifyEmailCode {
                    purpose: purpose.into(),
                    email: "test@example.invalid".into(),
                },
                tt::account::SentEmailCode {
                    email_pattern: "t***@example.invalid".into(),
                    length: 5,
                }
                .into(),
            );
            h.answer(Command::SetupEmail(Zeroizing::new(
                "test@example.invalid".into(),
            )));
        }
        h.server.expect(
            tf::auth::CancelCode {
                phone_number: PHONE.into(),
                phone_code_hash: "set".into(),
            },
            true,
        );
        h.answer(Command::CancelCode);
        assert!(!h.phone().await?);
        assert!(matches!(h.challenge(), Challenge::SetupEmail));
        if sent_email {
            assert!(matches!(h.challenge(), Challenge::Code(_)))
        }
        h.complete();
    }
    Ok(())
}

#[tokio::test]
async fn lost_signin_reply_uses_one_read_only_session_check() -> Result<()> {
    for signed_in in [true, false] {
        let mut h = Harness::new();
        h.server.expect(send_code(), app_delivery(None));
        h.server.0.borrow_mut().push_back(Exchange {
            expected: sign("first", "00002").to_bytes(),
            response: Err(InvocationError::Io(
                std::io::ErrorKind::ConnectionReset.into(),
            )),
        });
        if signed_in {
            h.server.expect(
                tf::updates::GetState {},
                tt::updates::State {
                    pts: 1,
                    qts: 1,
                    date: 1,
                    seq: 0,
                    unread_count: 0,
                }
                .into(),
            );
        } else {
            h.server
                .reject(tf::updates::GetState {}, 401, "AUTH_KEY_UNREGISTERED");
        }
        h.code("00002");
        let result = h.phone().await;
        if signed_in {
            assert!(result?)
        } else {
            assert!(matches!(
                result.unwrap_err().downcast_ref::<InvocationError>(),
                Some(InvocationError::Io(_))
            ));
        }
        assert!(matches!(h.challenge(), Challenge::Code(_)));
        h.complete();
    }
    Ok(())
}

#[tokio::test]
async fn server_throttling_keeps_the_original_delivery_and_allows_cancel() -> Result<()> {
    let mut h = Harness::new();
    h.server.expect(send_code(), app_delivery(Some(0)));
    h.server.reject(resend(), 420, "FLOOD_WAIT_12");
    h.server
        .reject(sign("first", "00005"), 420, "FLOOD_WAIT_45");
    h.server.expect(
        tf::auth::CancelCode {
            phone_number: PHONE.into(),
            phone_code_hash: "first".into(),
        },
        true,
    );
    h.answer(Command::Resend);
    h.answer(Command::Resend);
    h.code("00005");
    h.code("00005");
    h.answer(Command::CancelCode);
    let t = Instant::now();
    assert!(!h.phone().await?);
    assert!(matches!(h.challenge(), Challenge::Code(_)));
    assert!(matches!(h.challenge(),Challenge::RepeatDelayed(at) if at>=t+Duration::from_secs(12)));
    assert!(matches!(h.challenge(), Challenge::Retry(_)));
    let Challenge::Wait(first) = h.challenge() else {
        panic!("cooldown")
    };
    assert!(first >= t + Duration::from_secs(45));
    assert!(matches!(h.challenge(),Challenge::Wait(at) if at==first));
    h.complete();
    Ok(())
}

fn proof_for(srp_id: i64) -> tf::auth::CheckPassword {
    tf::auth::CheckPassword {
        password: tt::InputCheckPasswordSrp {
            srp_id,
            a: vec![],
            m1: vec![],
        }
        .into(),
    }
}

fn settings(srp_id: i64) -> tt::account::Password {
    let public = tt::PasswordKdfAlgoSha256Sha256Pbkdf2Hmacsha512iter100000Sha256ModPow {
        salt1: vec![0x21; 8],
        salt2: vec![0x32; 8],
        g: 3,
        p: crate::dh::TELEGRAM.to_be_bytes().to_vec(),
    };
    tt::account::Password {
        has_recovery: false,
        has_secure_values: false,
        has_password: true,
        current_algo: Some(public.into()),
        srp_b: Some(vec![0x23; 256]),
        srp_id: Some(srp_id),
        hint: Some("тест\n".into()),
        email_unconfirmed_pattern: None,
        new_algo: te::PasswordKdfAlgo::Unknown,
        new_secure_algo: te::SecurePasswordKdfAlgo::Unknown,
        secure_random: Vec::new(),
        pending_reset_date: None,
        login_email_pattern: None,
    }
}

#[tokio::test]
async fn cloud_password_challenge_is_not_reused_after_error() -> Result<()> {
    let mut h = Harness::new();
    for id in [1, 2, 3] {
        h.server
            .expect(tf::account::GetPassword {}, settings(id).into());
        match id {
            1 => h.server.reject(proof_for(id), 400, "SRP_ID_INVALID"),
            2 => h.server.reject(proof_for(id), 400, "PASSWORD_HASH_INVALID"),
            _ => h.server.expect(proof_for(id), approved()),
        }
        h.answer(Command::Password(Zeroizing::new("synthetic input".into())));
    }
    h.input.take();
    assert!(h.auth().second_factor().await?);
    assert!(
        matches!(h.challenge(),Challenge::Password(s) if s.ends_with("тест")&&!s.contains('\n'))
    );
    assert!(matches!(h.challenge(),Challenge::Retry(s) if s.contains("изменились")));
    assert!(matches!(h.challenge(),Challenge::Retry(s) if s.contains("Неверный")));
    h.complete();
    Ok(())
}
#[tokio::test]
async fn malformed_password_settings_are_rejected_before_input_or_proof() {
    for n in 0..5 {
        let mut h = Harness::new();
        let mut bad = settings(1);
        match n {
            0 => {
                // All fields under flags.2 disappear together on the wire.
                bad.has_password = false;
                bad.current_algo = None;
                bad.srp_b = None;
                bad.srp_id = None;
            }
            1 => bad.srp_b = Some(vec![0; 256]),
            2 => bad.srp_b = Some(vec![255; 256]),
            3 => bad.srp_b = Some(vec![1; 257]),
            _ => bad.current_algo = Some(te::PasswordKdfAlgo::Unknown),
        }
        h.server.expect(tf::account::GetPassword {}, bad.into());
        h.input.take();
        assert!(
            h.auth().second_factor().await.is_err(),
            "bad settings case {n}"
        );
        h.complete()
    }
}

fn export() -> tf::auth::ExportLoginToken {
    tf::auth::ExportLoginToken {
        api_id: APP,
        api_hash: "a".repeat(32),
        except_ids: vec![],
    }
}
fn scan() -> UpdatesLike {
    UpdatesLike::Updates(
        tt::UpdateShort {
            update: te::Update::LoginToken,
            date: chrono::Utc::now().timestamp() as i32,
        }
        .into(),
    )
}
fn token(seconds: i32, marker: u8) -> te::auth::LoginToken {
    tt::auth::LoginToken {
        expires: chrono::Utc::now().timestamp() as i32 + seconds,
        token: vec![marker, 255, 250, 17, 0],
    }
    .into()
}
fn ready() -> te::auth::LoginToken {
    tt::auth::LoginTokenSuccess {
        authorization: approved(),
    }
    .into()
}

#[tokio::test(start_paused = true)]
async fn qr_renews_while_open_and_suppresses_expired_replies() -> Result<()> {
    let mut h = Harness::new();
    let (_tx, mut updates) = queue::channel(2);
    h.server.reject(export(), 400, "AUTH_TOKEN_EXPIRED");
    h.server.expect(export(), token(-30, 0));
    for n in 1..=20 {
        h.server.expect(export(), token(30, n));
    }
    h.server.expect(export(), ready());
    let started = tokio::time::Instant::now();
    assert!(h.auth().authorize(Login::Qr, &mut updates).await?);
    let elapsed = started.elapsed();
    assert!(elapsed >= Duration::from_secs(540) && elapsed < Duration::from_secs(620));
    let mut last = None;
    for _ in 1..=20 {
        let Challenge::Qr { bits, .. } = h.challenge() else {
            panic!("expected QR")
        };
        assert!(last.as_ref() != Some(&bits));
        last = Some(bits);
    }
    h.complete();
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn bad_clock_and_broken_token_cannot_trigger_busy_refresh() -> Result<()> {
    let (_tx, mut updates) = queue::channel(2);
    for ahead in [false, true] {
        let mut h = Harness::new();
        for n in 0..if ahead { 1 } else { 4 } {
            h.server
                .expect(export(), token(if ahead { 7200 } else { -90 }, n));
        }
        let err = h
            .auth()
            .authorize(Login::Qr, &mut updates)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("время"));
        h.complete();
    }
    let mut h = Harness::new();
    h.server.expect(
        export(),
        tt::auth::LoginToken {
            expires: chrono::Utc::now().timestamp() as i32 + 30,
            token: vec![],
        }
        .into(),
    );
    assert!(h.auth().authorize(Login::Qr, &mut updates).await.is_err());
    h.complete();
    Ok(())
}

#[tokio::test]
async fn leaving_qr_ignores_late_acceptance_and_never_requests_a_phone_code() -> Result<()> {
    let mut h = Harness::new();
    let (tx, mut updates) = queue::channel(2);
    h.server.expect(export(), token(30, 1));
    tx.try_send(scan()).expect("update");
    h.answer(Command::CancelCode);
    assert!(!h.auth().authorize(Login::Qr, &mut updates).await?);
    assert!(matches!(h.challenge(), Challenge::Qr { .. }));
    assert!(login_update(updates.try_recv()?));
    h.complete();
    Ok(())
}

#[tokio::test]
async fn both_login_methods_continue_to_cloud_password() -> Result<()> {
    for qr in [false, true] {
        let mut h = Harness::new();
        let (tx, mut updates) = queue::channel(4);
        let how = if qr {
            h.server.expect(export(), token(30, 2));
            h.server.reject(export(), 401, "SESSION_PASSWORD_NEEDED");
            tx.try_send(scan()).expect("update");
            Login::Qr
        } else {
            h.server.expect(send_code(), app_delivery(None));
            h.server
                .reject(sign("first", "00001"), 401, "SESSION_PASSWORD_NEEDED");
            h.code("00001");
            Login::Phone(Zeroizing::new(PHONE.into()))
        };
        h.server
            .expect(tf::account::GetPassword {}, settings(8).into());
        h.server.expect(proof_for(8), approved());
        let input = h.input.take().unwrap();
        let mut auth = h.auth();
        let (result, ()) = tokio::join!(
            biased;auth.authorize(how,&mut updates),
            async {input.send(Command::Password(Zeroizing::new("test value".into()))).await.expect("password")}
        );
        assert!(result?);
        if qr {
            assert!(matches!(h.challenge(), Challenge::Qr { .. }));
            assert!(matches!(h.challenge(), Challenge::QrScanned));
        } else {
            assert!(matches!(h.challenge(), Challenge::Code(_)));
        }
        assert!(matches!(h.challenge(), Challenge::Password(_)));
        h.complete();
    }
    Ok(())
}

#[tokio::test]
async fn dropped_confirmation_on_migration_only_probes_session_state() -> Result<()> {
    for granted in [true, false] {
        let mut h = Harness::new();
        let (tx, mut updates) = queue::channel(2);
        h.server.expect(export(), token(30, 3));
        h.server.expect(
            export(),
            tt::auth::LoginTokenMigrateTo {
                dc_id: 2,
                token: vec![2, 0, 9],
            }
            .into(),
        );
        h.server.0.borrow_mut().push_back(Exchange {
            expected: tf::auth::ImportLoginToken {
                token: vec![2, 0, 9],
            }
            .to_bytes(),
            response: Err(InvocationError::Io(
                std::io::ErrorKind::ConnectionReset.into(),
            )),
        });
        if granted {
            h.server.expect(
                tf::updates::GetState {},
                tt::updates::State {
                    pts: 1,
                    qts: 1,
                    date: 1,
                    seq: 0,
                    unread_count: 0,
                }
                .into(),
            );
        } else {
            h.server
                .reject(tf::updates::GetState {}, 401, "AUTH_KEY_UNREGISTERED");
        }
        tx.try_send(scan()).expect("update");
        let r = h.auth().authorize(Login::Qr, &mut updates).await;
        if granted {
            assert!(r?);
        } else {
            assert!(r.is_err());
        }
        assert!(matches!(h.challenge(), Challenge::Qr { .. }));
        assert!(matches!(h.challenge(), Challenge::QrScanned));
        h.complete();
    }
    Ok(())
}
