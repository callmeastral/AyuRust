//! No MTProto runner is started. The only files used are unique marker
//! files in the test's own temp directory. Mailboxes are real and separate.
use super::*;
use crate::model::{Chat, Kind, Local, Message};
use crate::telegram::Request;
use std::{fs, sync::mpsc};
use tokio::sync::mpsc::Receiver;

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("ayurust-accounts-{}", rand::random::<u64>()));
        fs::create_dir(&root).unwrap();
        Self(root)
    }
    fn profile(&self, slot: u8) -> Profile {
        let p = Profile::at(&self.0, slot).unwrap();
        fs::create_dir(&p.dir).unwrap();
        fs::write(p.dir.join("telegram.bin"), b"fixture").unwrap();
        p
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        for n in 0..MAX_PROFILES {
            let p = Profile::at(&self.0, n).unwrap();
            for name in ["telegram.bin", "passcode.v1", "local.bin"] {
                let _ = fs::remove_file(p.dir.join(name));
            }
            let _ = fs::remove_dir(&p.dir);
        }
        let _ = fs::remove_dir(&self.0);
    }
}
fn app() -> (egui::Context, AyuApp) {
    let ctx = egui::Context::default();
    let cc = eframe::CreationContext::_new_kittest(ctx.clone());
    let mut app = AyuApp::new(
        &cc,
        Options {
            isolated: true,
            ..Default::default()
        },
    );
    app.prefs.counters = true;
    app.prefs.notify = false;
    app.prefs.tray_alerts = true;
    app.prefs.tray = true;
    app.prefs.alert_text = false;
    (ctx, app)
}

fn bind(
    app: &mut AyuApp,
    ctx: &egui::Context,
    p: Profile,
    warm: bool,
) -> (mpsc::Sender<Event>, Receiver<Command>) {
    let (bridge, tx, rx) = Bridge::fixture();
    assert_eq!(p.slot, app.prefs.profile);
    let owner = 99 + i64::from(p.slot);
    let me = Chat {
        id: owner,
        kind: Kind::Saved,
        title: "Saved".into(),
        ..Default::default()
    }
    .indexed();
    let local = Local {
        owner,
        stay_connected: warm,
        ..Default::default()
    };
    let mut d = Box::new(Desk::connected(
        me,
        format!("Synthetic {}", p.slot),
        p.clone(),
        Ok(Some(Box::new(local))),
    ));
    d.event(
        Event::Dialogs(vec![
            Chat {
                id: 77,
                title: "Sample".into(),
                kind: Kind::User,
                read_in: 1,
                last_id: 1,
                ..Default::default()
            }
            .indexed(),
        ]),
        ctx,
        &app.prefs,
    );
    d.example_draft(77, &format!("draft {}", p.slot));
    app.sessions.slots[p.slot as usize] = true;
    app.active_profile = Some(p);
    app.bridge = Some(bridge);
    app.desk = Some(d);
    (tx, rx)
}
fn arrived(id: i32) -> Event {
    Event::New(Box::new(Message {
        id,
        chat: 77,
        time: chrono::Utc::now().timestamp(),
        text: "sample message".into(),
        ..Default::default()
    }))
}
fn check_jobs(rx: &mut Receiver<Command>) {
    while let Ok(job) = rx.try_recv() {
        assert!(!matches!(
            job,
            Command::Job(
                _,
                Request::Read { .. }
                    | Request::ReadContents { .. }
                    | Request::ReadThread { .. }
                    | Request::Status(true)
                    | Request::Typing { cancel: false, .. }
            )
        ));
    }
}

#[test]
fn backgrounds_never_read_messages_or_swap_transports_and_drafts() {
    let temp = Scratch::new();
    let (ctx, mut a) = app();
    let (first, mut rx1) = bind(&mut a, &ctx, temp.profile(0), true);
    a.switch_to(&ctx, 1);
    assert!(a.desk.is_none() && a.bridge.is_none() && a.sessions.open[0].is_some());
    let (second, mut rx2) = bind(&mut a, &ctx, temp.profile(1), true);
    first.send(arrived(2)).unwrap();
    a.background_accounts(&ctx);
    assert_eq!(
        a.sessions.open[0]
            .as_ref()
            .unwrap()
            .desk
            .observed_account(77),
        (1, 1, "draft 0")
    );
    assert_eq!(
        a.desk.as_ref().unwrap().observed_account(77),
        (0, 1, "draft 1")
    );
    a.sessions.update_book(a.desk.as_mut().unwrap());
    assert_eq!(a.desk.as_ref().unwrap().accounts.other_unread(), 1);
    a.desk.as_mut().unwrap().alert_accounts(0);
    assert_eq!(a.desk.as_ref().unwrap().picking_account(), Some(0));
    assert_eq!(a.prefs.profile, 1);
    a.switch_to(&ctx, 0);
    assert_eq!(
        a.desk.as_ref().unwrap().observed_account(77),
        (1, 1, "draft 0")
    );
    assert!(a.sessions.open[0].is_none() && a.sessions.open[1].is_some());
    second.send(arrived(3)).unwrap();
    a.background_accounts(&ctx);
    a.switch_to(&ctx, 1);
    assert_eq!(
        a.desk.as_ref().unwrap().observed_account(77),
        (1, 1, "draft 1")
    );
    check_jobs(&mut rx1);
    check_jobs(&mut rx2);
    a.sessions.shutdown();
    assert!(first.send(arrived(4)).is_err());
    assert!(second.send(arrived(4)).is_ok());
    a.bridge.as_mut().unwrap().shutdown();
}

#[test]
fn opt_out_and_passcode_profiles_are_never_kept() {
    for locked in [false, true] {
        let temp = Scratch::new();
        let (ctx, mut a) = app();
        let p = temp.profile(0);
        if locked {
            fs::write(p.dir.join("passcode.v1"), b"marker").unwrap();
        }
        let (_tx, _rx) = bind(&mut a, &ctx, p, locked);
        a.switch_to(&ctx, 1);
        assert!(a.sessions.open.iter().all(Option::is_none));
        assert!(a.desk.is_none() && a.bridge.is_none() && a.active_profile.is_none());
        assert!(a.cancelling.is_some());
    }
}

#[test]
fn loss_of_background_account_preserves_the_active_dialog() {
    let temp = Scratch::new();
    let (ctx, mut a) = app();
    let (first, _rx) = bind(&mut a, &ctx, temp.profile(0), true);
    a.switch_to(&ctx, 1);
    let (_tx, _rx2) = bind(&mut a, &ctx, temp.profile(1), true);
    first
        .send(Event::Failed("synthetic failure".into()))
        .unwrap();
    a.background_accounts(&ctx);
    assert!(a.sessions.open[0].is_none());
    assert_eq!(
        a.desk.as_ref().unwrap().observed_account(77),
        (0, 1, "draft 1")
    );
    assert_eq!(a.active_profile.as_ref().unwrap().slot, 1);
}

#[test]
fn demo_profiles_cannot_take_over_a_real_session_or_change_the_selected_login_slot() {
    let (ctx, mut a) = app();
    a.prefs.profile = 4;
    a.launch_demo();
    a.desk.as_mut().unwrap().example_draft(101, "first");
    for slot in [1, 2, 1, 0] {
        a.switch_to(&ctx, slot);
        let d = a.desk.as_ref().unwrap();
        assert!(d.offline());
        assert_eq!(d.accounts.slot, slot);
        assert!(a.sessions.open.iter().all(Option::is_none) && a.bridge.is_none());
        assert_eq!(a.prefs.profile, 4);
    }
    assert_eq!(a.desk.as_ref().unwrap().observed_account(101).2, "first");
}

#[test]
fn compact_profile_picker_switches_and_restores_drafts_with_keyboard() {
    use eframe::{
        App,
        egui::{Event as E, Key, Modifiers as Mods, Pos2, RawInput, Rect, vec2},
    };
    let (ctx, mut a) = app();
    a.launch_demo();
    a.desk.as_mut().unwrap().example_draft(101, "keep this");
    let frame = |a: &mut AyuApp, events| {
        let mut result = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(420., 560.))),
                focused: true,
                events,
                ..Default::default()
            },
            |ui| a.ui(ui, &mut eframe::Frame::_new_kittest()),
        );
        result.textures_delta.clear()
    };
    let key = |a: &mut AyuApp, k, m| {
        for pressed in [true, false] {
            frame(
                a,
                vec![
                    E::ModifiersChanged(m),
                    E::Key {
                        key: k,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers: m,
                    },
                ],
            );
        }
        frame(a, vec![E::ModifiersChanged(Mods::NONE)]);
    };
    for _ in 0..3 {
        frame(&mut a, vec![]);
    }
    let command = Mods::COMMAND | Mods::CTRL | Mods::SHIFT;
    key(&mut a, Key::A, command);
    assert_eq!(a.desk.as_ref().unwrap().picking_account(), Some(0));
    key(&mut a, Key::ArrowDown, Mods::NONE);
    assert_eq!(a.desk.as_ref().unwrap().picking_account(), Some(1));
    key(&mut a, Key::Enter, Mods::NONE);
    assert_eq!(a.desk.as_ref().unwrap().accounts.slot, 1);
    key(&mut a, Key::Num3, command);
    assert_eq!(a.desk.as_ref().unwrap().accounts.slot, 2);
    key(&mut a, Key::Num1, command);
    let d = a.desk.as_ref().unwrap();
    assert_eq!(d.accounts.slot, 0);
    assert_eq!(d.observed_account(101).2, "keep this");
}

#[cfg(windows)]
#[test]
fn background_alerts_are_private_and_discarded_in_streamer_mode() {
    let temp = Scratch::new();
    let (ctx, mut a) = app();
    let (first, _rx) = bind(&mut a, &ctx, temp.profile(0), true);
    a.switch_to(&ctx, 1);
    let (_second, _rx2) = bind(&mut a, &ctx, temp.profile(1), false);
    first.send(arrived(2)).unwrap();
    a.background_accounts(&ctx);
    assert!(a.sessions.open[0].as_mut().unwrap().desk.mature_alert());
    let (slot, title, body, _) = a.sessions.alert(&ctx, &a.prefs).unwrap();
    assert_eq!(
        (slot, title.as_str(), body.as_str()),
        (0, "Профиль 1", "Новое сообщение")
    );
    first.send(arrived(3)).unwrap();
    a.background_accounts(&ctx);
    assert!(a.sessions.open[0].as_mut().unwrap().desk.mature_alert());
    a.prefs.streamer = true;
    a.background_accounts(&ctx);
    assert!(a.sessions.alert(&ctx, &a.prefs).is_none());
    a.prefs.streamer = false;
    a.background_accounts(&ctx);
    assert!(a.sessions.alert(&ctx, &a.prefs).is_none());
}

#[test]
fn simultaneous_dialog_updates_are_processed_in_bounded_batches_across_five_sessions() {
    let temp = Scratch::new();
    let (ctx, mut a) = app();
    let mut senders = Vec::new();
    let mut commands = Vec::new();
    for i in 0..MAX_PROFILES {
        let (tx, rx) = bind(&mut a, &ctx, temp.profile(i), true);
        senders.push(tx);
        commands.push(rx);
        if i + 1 < MAX_PROFILES {
            a.switch_to(&ctx, i + 1);
        }
    }
    for (n, tx) in senders.iter().take(COUNT - 1).enumerate() {
        for id in 2..(64 + n as i32) {
            tx.send(arrived(id)).unwrap();
        }
    }
    a.background_accounts(&ctx);
    for b in a.sessions.open.iter().flatten() {
        assert!(b.desk.observed_account(77).0 <= 12)
    }
    for _ in 0..400 {
        a.background_accounts(&ctx);
        if a.sessions
            .open
            .iter()
            .flatten()
            .enumerate()
            .all(|(i, b)| b.desk.observed_account(77).0 == 62 + i as u32)
        {
            break;
        }
    }
    for (i, b) in a.sessions.open.iter().flatten().enumerate() {
        let (unread, read, draft) = b.desk.observed_account(77);
        assert_eq!(unread, 62 + i as u32);
        assert_eq!(read, 1);
        assert_eq!(draft, format!("draft {i}"));
    }
    assert_eq!(
        a.desk.as_ref().unwrap().observed_account(77),
        (0, 1, "draft 5")
    );
    for rx in &mut commands {
        check_jobs(rx);
    }
    a.sessions.shutdown();
}
