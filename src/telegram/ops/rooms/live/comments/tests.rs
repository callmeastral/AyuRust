use super::*;
fn call(id: i64) -> te::InputGroupCall {
    tt::InputGroupCall {
        id,
        access_hash: 41,
    }
    .into()
}
#[test]
fn live_comment_only_uses_joined_identity_and_no_billing_or_reports() {
    let request = send(call(90), "Отличный эфир", 123);
    assert_eq!(request.random_id, 123);
    assert!(request.send_as.is_none() && request.allow_paid_stars.is_none());
    let te::TextWithEntities::Entities(body) = request.message;
    assert!(body.entities.is_empty());
    assert_eq!(body.text, "Отличный эфир");
    let del = delete(call(90), 8);
    assert!(!del.report_spam);
    assert_eq!(del.messages, [8]);
}
#[test]
fn live_comment_separates_calls_and_observes_remote_erase() {
    use crate::voip::room::comments::Access;
    let ctl = Control::new();
    ctl.set_phase(Phase::Live);
    ctl.panel().attach(
        Setup {
            actor: 8,
            moderator: false,
            limits: Limits::default(),
            clock: 80,
            permissions: Access {
                version: 1,
                enabled: true,
                free: true,
            },
            reactions: vec!["👍".into()],
        },
        None,
    );
    let note = |id, fee| {
        tt::UpdateGroupCallMessage {
            call: call(id),
            message: tt::GroupCallMessage {
                id: 14,
                date: 80,
                from_admin: true,
                paid_message_stars: fee,
                from_id: tt::PeerUser { user_id: 12 }.into(),
                message: tt::TextWithEntities {
                    text: "👍".into(),
                    entities: vec![],
                }
                .into(),
            }
            .into(),
        }
        .into()
    };
    assert!(!apply(&ctl, 99, &note(31, None)));
    assert!(!apply(&ctl, 99, &note(99, Some(3))));
    assert!(apply(&ctl, 99, &note(99, None)));
    assert!(!apply(&ctl, 99, &note(99, None)));
    let state = ctl.comments().unwrap();
    assert_eq!(state.rows.len(), 1);
    assert!(state.rows[0].reaction && state.rows[0].admin);
    assert!(!state.removable(14));
    let erased = tt::UpdateDeleteGroupCallMessages {
        call: call(99),
        messages: vec![14],
    }
    .into();
    assert!(apply(&ctl, 99, &erased));
    assert!(ctl.comments().unwrap().rows.is_empty());
    assert!(!apply(&ctl, 99, &note(99, None)));
}
