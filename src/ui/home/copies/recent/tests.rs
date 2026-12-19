use super::*;

const CHAT: ChatId = 950081;
fn fixture() -> (Desk, Context, Prefs) {
    let mut d = Desk::demo(&Options::parse(["--demo".to_owned()].into_iter()));
    d.chats.insert(
        CHAT,
        Chat {
            id: CHAT,
            kind: Kind::User,
            title: "Проверка".into(),
            ..Default::default()
        },
    );
    d.local.copies.enabled = true;
    (d, Context::default(), Prefs::default())
}
fn message(id: MsgId) -> Message {
    Message {
        chat: CHAT,
        id,
        sender: CHAT,
        time: 1500,
        text: format!("Временный текст {id}"),
        ..Default::default()
    }
}
fn candidate(id: MsgId) -> CopyText {
    CopyText::from_message(
        &message(id),
        &Chat {
            id: CHAT,
            ..Default::default()
        },
        0,
    )
    .unwrap()
}
#[test]
fn time_volume_and_entry_caps_bound_edits_and_bulk_removal() {
    let mut r = Recent::default();
    let now = Instant::now();
    for i in 1..=1024 {
        r.put(candidate(i), None, now);
        r.put(candidate(i), Some(1), now);
    }
    assert_eq!(r.items.len(), COUNT);
    assert_eq!(r.queue.len(), COUNT);
    assert!(r.take(CHAT, 768, now).is_none());
    assert!(r.take(CHAT, 769, now).is_some());
    r.purge(CHAT, &(770..=1000).collect::<Vec<_>>());
    assert_eq!(r.items.len(), 24);
    assert_eq!(r.items.len(), r.queue.len());
    assert_eq!(
        r.bytes,
        r.items.values().map(|c| c.text.bytes()).sum::<usize>()
    );
    r.trim(now + KEEP);
    assert!(r.items.is_empty() && r.queue.is_empty());
    assert_eq!(r.bytes, 0);
    for i in 1..=100 {
        let mut text = candidate(i);
        text.body = "x".repeat(16384);
        r.put(text, None, now);
    }
    assert_eq!(r.items.len(), BYTES / 16384);
    assert!(r.take(CHAT, 100, now + KEEP).is_none());
    r.trim(now + KEEP);
    assert_eq!(r.bytes, 0);
}

#[test]
fn unopened_chat_keeps_last_edited_value_only_after_actual_deletion() {
    let (mut d, ctx, p) = fixture();
    for id in [7001, 7002] {
        d.event(Wire::New(Box::new(message(id))), &ctx, &p);
    }
    assert!(!d.histories.contains_key(&CHAT));
    assert_eq!(d.chats[&CHAT].last_id, 7002);
    for (edit, text) in [(14, "Новая версия"), (13, "Устаревшая")] {
        let edited = Message {
            edit_time: Some(edit),
            text: text.into(),
            ..message(7001)
        };
        d.event(Wire::Edited(Box::new(edited)), &ctx, &p);
    }
    assert!(d.local.copies.is_empty());
    assert!(
        !serde_json::to_string(&d.local)
            .unwrap()
            .contains("Новая версия")
    );
    d.event(Wire::Deleted(None, vec![7001, 7001]), &ctx, &p);
    let copy = d.local.copies.iter().next().unwrap();
    assert_eq!(copy.body, "Новая версия");
    assert_eq!((copy.chat, copy.id), (CHAT, 7001));
    assert!(copy.removed > 0 && copy.fade_started.is_none());
    assert_eq!(d.recent_text.items.len(), 1);
    assert_eq!(d.chats[&CHAT].last_id, 7002);
    d.event(Wire::Deleted(Some(CHAT), vec![7002]), &ctx, &p);
    assert_eq!(d.local.copies.iter().count(), 2);
    assert!(d.recent_text.items.is_empty());
}

#[test]
fn discards_before_deletion_on_protection_filters_spoiler_lock_and_disabled_settings() {
    for case in 0..14 {
        let (mut d, ctx, mut p) = fixture();
        let id = 4001;
        d.event(Wire::New(Box::new(message(id))), &ctx, &p);
        assert_eq!(d.recent_text.items.len(), 1);
        match case {
            0 => {
                d.local.copies.enabled = false;
                d.prune_recent(&p);
                d.local.copies.enabled = true;
            }
            1 => {
                p.streamer = true;
                d.prune_recent(&p);
                p.streamer = false;
            }
            2 => {
                d.obscured = true;
                d.locked_tick(&ctx);
                d.obscured = false;
            }
            3 => {
                d.discard_copies(Removal::Chat(CHAT));
            }
            4 => {
                d.discard_copies(Removal::Profile);
            }
            5 => {
                d.storage_error = true;
                d.prune_recent(&p);
                d.storage_error = false;
            }
            6 => {
                d.local.ignored.insert(CHAT);
            }
            7 => {
                d.local.hidden.insert((CHAT, id));
            }
            8 => {
                let mut c = d.chats[&CHAT].clone();
                c.protected = true;
                d.merge_dialogs(vec![c]);
                d.chats.get_mut(&CHAT).unwrap().protected = false;
            }
            9 => {
                d.request(Request::Delete {
                    chat: CHAT,
                    ids: vec![id],
                });
            }
            10..=13 => {
                let mut edit = message(id);
                edit.edit_time = Some(4);
                match case {
                    10 => {
                        edit.entities = Box::new([Entity {
                            start: 0,
                            end: 2,
                            kind: EntityType::Spoiler,
                        }])
                    }
                    11 => edit.expires = Some(4_000_000_000),
                    12 => edit.protected = true,
                    _ => edit.media.expiring = true,
                }
                d.event(Wire::Edited(Box::new(edit)), &ctx, &p);
            }
            _ => unreachable!(),
        }
        d.event(Wire::Deleted(Some(CHAT), vec![id]), &ctx, &p);
        assert!(d.local.copies.is_empty(), "case {case}");
        assert!(d.recent_text.items.is_empty(), "case {case}");
    }
}

#[test]
fn ordinary_history_takes_precedence_and_unknown_edits_never_create_candidates() {
    let (mut d, ctx, p) = fixture();
    d.event(Wire::Edited(Box::new(message(6003))), &ctx, &p);
    assert!(d.recent_text.items.is_empty());
    for id in [6001, 6002] {
        d.event(Wire::New(Box::new(message(id))), &ctx, &p);
    }
    let h = d.histories.entry(CHAT).or_default();
    h.upsert(Message {
        text: "Последний".into(),
        ..message(6001)
    });
    h.upsert(Message {
        protected: true,
        ..message(6002)
    });
    d.event(Wire::Deleted(Some(CHAT), vec![6001, 6002, 6003]), &ctx, &p);
    assert_eq!(d.local.copies.iter().count(), 1);
    assert_eq!(d.local.copies.iter().next().unwrap().body, "Последний");
    assert!(d.recent_text.items.is_empty());
}

#[test]
fn topic_page_survives_navigation_but_an_out_of_order_page_is_ignored() {
    let (mut d, ctx, p) = fixture();
    let group = -201;
    d.open_dialog(group);
    d.dispatch(&ctx, &p, None);
    let mut topic = d
        .threads
        .topics
        .iter()
        .find(|t| t.id == 84)
        .unwrap()
        .clone();
    topic.unread = 0;
    let other = d
        .threads
        .topics
        .iter()
        .find(|t| t.id == 41)
        .unwrap()
        .clone();
    d.show_thread(group, None, group, topic);
    let page = |d: &mut Desk, id| {
        let req = Request::ThreadPage {
            chat: group,
            top: 84,
            before: 0,
        };
        let t = d.request(req.clone());
        d.queue.pop_back();
        d.pending.insert(t, req);
        let item = Message {
            chat: group,
            thread: Some(84),
            ..message(id)
        };
        d.event(
            Wire::Reply(
                t,
                Ok(Reply::History {
                    messages: vec![item],
                    end: true,
                }),
            ),
            &ctx,
            &p,
        );
    };
    page(&mut d, 5001);
    assert!(d.histories[&group].get(5001).is_some());
    assert!(d.local.copies.is_empty());
    d.show_thread(group, None, group, other);
    assert!(d.histories[&group].get(5001).is_none());
    page(&mut d, 5002);
    d.event(Wire::Deleted(Some(group), vec![5001, 5002]), &ctx, &p);
    assert_eq!(d.local.copies.iter().count(), 1);
    let copy = d.local.copies.iter().next().unwrap();
    assert_eq!((copy.id, copy.topic), (5001, Some(84)));
    assert_eq!(d.threads.current.as_ref().unwrap().top, 41);
}

#[test]
fn history_timer_from_another_device_clears_pending_text_even_when_a_profile_read_is_late() {
    let (mut d, ctx, p) = fixture();
    d.event(Wire::New(Box::new(message(7001))), &ctx, &p);
    assert!(!d.recent_text.items.is_empty());
    let req = Request::Profile(CHAT);
    let ticket = d.request(req.clone());
    d.queue.pop_back();
    d.pending.insert(ticket, req);
    d.event(
        Wire::TimerChanged {
            chat: CHAT,
            seconds: 3600,
            service: None,
        },
        &ctx,
        &p,
    );
    assert!(d.timer_running(CHAT));
    assert!(d.recent_text.items.is_empty());
    d.active = Some(CHAT);
    d.event(
        Wire::Reply(
            ticket,
            Ok(Reply::Profile(crate::telegram::Info {
                chat: CHAT,
                ttl: 0,
                ..Default::default()
            })),
        ),
        &ctx,
        &p,
    );
    assert_eq!(d.info.as_ref().unwrap().ttl, 3600);
    d.info = None;
    assert!(d.timer_running(CHAT));
    d.histories.entry(CHAT).or_default().upsert(message(7002));
    d.event(Wire::Deleted(Some(CHAT), vec![7001, 7002]), &ctx, &p);
    assert!(d.local.copies.is_empty());
    let service = Message {
        service: true,
        ..message(7003)
    };
    d.event(
        Wire::TimerChanged {
            chat: CHAT,
            seconds: 0,
            service: Some(Box::new(service)),
        },
        &ctx,
        &p,
    );
    assert!(!d.timer_running(CHAT));
    assert!(d.histories[&CHAT].get(7003).unwrap().service);
    d.event(Wire::New(Box::new(message(7004))), &ctx, &p);
    d.event(Wire::Deleted(Some(CHAT), vec![7003, 7004]), &ctx, &p);
    assert_eq!(
        d.local.copies.iter().map(|c| c.id).collect::<Vec<_>>(),
        [7004]
    );
}

#[test]
fn late_profile_data_does_not_reinstate_a_cancelled_timer() {
    let (mut d, _, _) = fixture();
    assert_eq!(d.history_timer(CHAT, 60, None), 60);
    let ticket = d.request(Request::Profile(CHAT));
    assert_eq!(d.history_timer(CHAT, 0, None), 0);
    assert_eq!(d.history_timer(CHAT, 60, Some(ticket)), 0);
    assert!(!d.timer_running(CHAT));
    assert_eq!(d.history_timer(CHAT, 120, Some(ticket + 1)), 120);
    assert!(d.timer_running(CHAT));
}

#[test]
fn empty_caption_in_unopened_chat_is_a_label_only_and_respects_opt_out() {
    for state in 0..3 {
        let (mut d, ctx, p) = fixture();
        d.local.copies.media = state != 0;
        let mut m = message(7701);
        m.text.clear();
        m.media = Media {
            kind: MediaKind::Animation,
            object_id: 117881352,
            title: "test-local.mp4".into(),
            ..Default::default()
        }
        .into();
        d.event(Wire::New(Box::new(m)), &ctx, &p);
        d.event(Wire::New(Box::new(message(7702))), &ctx, &p);
        if state == 2 {
            d.local.copies.media = false;
        }
        d.event(Wire::Deleted(None, vec![7701]), &ctx, &p);
        assert_eq!(d.local.copies.iter().count(), usize::from(state == 1));
        if state == 1 {
            let item = d.local.copies.iter().next().unwrap();
            assert_eq!(item.preview(), "GIF");
            assert!(d.copy_images.get(item).is_none());
            assert!(!serde_json::to_string(item).unwrap().contains("test-local"));
        }
    }
}
