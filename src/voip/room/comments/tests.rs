use super::*;
fn setup() -> Setup {
    Setup {
        actor: 101,
        moderator: false,
        permissions: Access {
            version: 6,
            free: true,
            enabled: true,
        },
        limits: Limits::default(),
        clock: 2501,
        reactions: vec!["👍".into()],
    }
}
fn note(id: i32, date: i32) -> Update<'static> {
    Update {
        id,
        date,
        author: 102,
        admin: false,
        text: "Привет",
        custom: false,
    }
}
#[test]
fn live_comment_uses_server_time_not_receipt_and_discards_expired_or_deleted() {
    let mut b = Board::new(setup(), None);
    let epoch = b.base.0;
    let at = |s: u64| epoch + Duration::from_millis(s);
    assert!(!b.push(note(2, 2491), at(0)));
    assert!(!b.push(note(2, 2508), at(0)));
    assert!(b.push(note(4, 2492), at(500)));
    assert_eq!(b.rows[0].ends, at(1000));
    b.expire(at(1000));
    assert!(b.rows.is_empty());
    assert!(!b.push(note(4, 2492), at(1000)));
    for id in 1..=100 {
        assert!(b.push(note(id, 2502), at(1100)));
    }
    assert_eq!(b.rows.len(), ROWS);
    b.erase(&[100, 102]);
    assert!(!b.push(note(102, 2502), at(1200)));
    b.erase(&(1..=400).collect::<Vec<_>>());
    assert_eq!(b.gone.len(), TOMBSTONES);
    assert!(b.rows.is_empty());
}
#[test]
fn live_comment_requires_live_free_unrevoked_call_and_exact_pending_token() {
    let ctl = Control::new();
    let (tx, mut rx) = mpsc::channel(1);
    ctl.panel().attach(setup(), Some(tx));
    let send = || Operation::Send(Zeroizing::new("Добрый день".into()));
    assert!(ctl.comments().is_none() && ctl.comment(send()).is_none());
    ctl.set_phase(Phase::Live);
    assert!(ctl.panel().receive(note(7, 2501)));
    assert!(ctl.comment(Operation::Delete(7)).is_none());
    let first = ctl.comment(send()).unwrap();
    let req = rx.try_recv().unwrap();
    assert!(ctl.panel().pending(&req) && ctl.comment(send()).is_none());
    ctl.panel().observe(Access {
        enabled: false,
        free: true,
        version: 9,
    });
    assert!(!ctl.panel().pending(&req) && ctl.comments().is_none());
    ctl.panel().observe(Access {
        enabled: true,
        free: true,
        version: 1,
    });
    assert!(ctl.comments().is_none());
    ctl.panel().observe(Access {
        enabled: true,
        free: false,
        version: 10,
    });
    assert!(ctl.comments().unwrap().rows.is_empty() && ctl.comment(send()).is_none());
    ctl.panel().observe(Access {
        enabled: true,
        free: true,
        version: 11,
    });
    let current = ctl.comment(send()).unwrap();
    assert_ne!(first, current);
    ctl.panel().finish(&req, true);
    assert!(ctl.comments().unwrap().waiting);
    ctl.panel().finish(&rx.try_recv().unwrap(), true);
    assert_eq!(ctl.comments().unwrap().delivered, current);
    ctl.stop();
    assert!(ctl.panel().snapshot().is_none());
    assert!(rx.is_closed())
}
#[test]
fn live_comment_limit_counts_unicode_scalars_and_rejects_empty_or_control_text() {
    assert!(valid("Ю👍", 2));
    assert!(!valid("Ю👍a", 2));
    assert!(!valid("  ", 128));
    assert!(!valid("a\0", 128));
    assert!(!valid("🔥", 0));
    assert!(valid(&"🔥".repeat(128), 128))
}
