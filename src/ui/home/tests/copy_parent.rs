use super::*;
fn example() -> (Window, ChatId) {
    let mut w = Window::new();
    w.d.initial_scene(
        &Options {
            demo: true,
            isolated: true,
            scene: "deleted-replies".into(),
            ..Default::default()
        },
        &mut w.p,
    );
    w.d.draft.text = "Черновик".into();
    let chat = w.d.active.unwrap();
    for _ in 0..3 {
        w.frame(vec![]);
    }
    (w, chat)
}
fn parent(w: &mut Window, chat: ChatId, id: MsgId) -> Option<(Rect, String)> {
    let slot = Id::unique(("copy-parent", chat, id));
    w.ctx.data_mut(|d| d.remove::<(Rect, String)>(slot));
    w.frame(vec![]);
    w.ctx.data(|d| d.get_temp::<(Rect, String)>(slot))
}
#[test]
fn both_click_targets_are_local_and_never_modify_the_composer() {
    let (mut w, chat) = example();
    assert_eq!(w.d.local.copies.iter().count(), 2);
    let (reply, preview) = parent(&mut w, chat, 539).unwrap();
    assert!(preview.contains("кофейни"));
    w.click(reply.center());
    assert!(matches!(w.d.sheet,Sheet::Copies(Some(c),Some(537)) if c==chat));
    w.key(Key::Escape, Mods::NONE);
    let (body, opacity) = w
        .ctx
        .data(|d| d.get_temp::<(Rect, f32)>(Id::unique(("local-copy-rect", chat, 539i32))))
        .unwrap();
    assert!((0.7..=1.).contains(&opacity));
    assert!(body.contains_rect(reply));
    w.click(body.left_bottom() + vec2(36., -14.));
    assert!(matches!(w.d.sheet,Sheet::Copies(Some(c),Some(539)) if c==chat));
    w.key(Key::Escape, Mods::NONE);
    let (original, preview) = parent(&mut w, chat, 537).unwrap();
    assert!(preview.contains("выехать"));
    assert!(
        !serde_json::to_string(&w.d.local.copies)
            .unwrap()
            .contains("выехать")
    );
    w.click(original.center());
    assert!(!w.d.sheet.open());
    assert!(
        !w.d.queue
            .iter()
            .any(|(_, r)| matches!(r, Request::Around { .. }))
    );
    assert!(
        !w.d.pending
            .values()
            .any(|r| matches!(r, Request::Around { .. }))
    );
    assert!(w.d.travel.can_back());
    assert_eq!(w.d.draft.text, "Черновик");
    assert!(w.d.selected.is_empty());
    assert!(w.d.draft.reply.is_none());
}

#[test]
fn erased_or_hidden_parents_are_not_available_through_a_deleted_reply() {
    let (mut w, chat) = example();
    assert!(parent(&mut w, chat, 539).is_some());
    w.d.local.hidden.insert((chat, 537));
    assert!(parent(&mut w, chat, 539).is_none());
    w.d.local.hidden.clear();
    w.d.local.copies.erase(Some(chat), Some(537));
    assert!(parent(&mut w, chat, 539).is_none());
    w.p.streamer = true;
    assert!(parent(&mut w, chat, 539).is_none());
    w.p.streamer = false;
    assert!(parent(&mut w, chat, 539).is_none());
}
#[test]
fn preview_follows_edits_and_immediately_loses_sensitive_text() {
    let (mut w, chat) = example();
    let base = w.d.histories[&chat].get(536).unwrap().clone();
    let mut edited = base.clone();
    edited.text = "Другое время".into();
    w.d.histories.get_mut(&chat).unwrap().upsert(edited);
    assert_eq!(parent(&mut w, chat, 537).unwrap().1, "Другое время");
    for k in 0..8 {
        let mut m = base.clone();
        match k {
            0 => m.protected = true,
            1 => m.expires = Some(chrono::Utc::now().timestamp() + 1800),
            2 => {
                m.entities = vec![Entity {
                    start: 0,
                    end: 2,
                    kind: EntityType::Spoiler,
                }]
                .into_boxed_slice()
            }
            3 => m.thread = Some(81),
            4 => {
                m.media = Media {
                    spoiler: true,
                    ..Default::default()
                }
                .into()
            }
            5 => m.service = true,
            6 => {
                w.d.local.hidden.insert((chat, 536));
            }
            _ => {
                w.d.local.ignored.insert(base.sender);
            }
        }
        w.d.histories.get_mut(&chat).unwrap().upsert(m);
        if k >= 6 {
            w.d.viewport.invalidate();
        }
        assert!(parent(&mut w, chat, 537).is_none(), "{k}");
        w.d.local.hidden.clear();
        w.d.local.ignored.clear();
        // Match the filter UI, which rebuilds the visible set when unhidden.
        if k >= 6 {
            w.d.viewport.invalidate();
        }
        w.d.histories.get_mut(&chat).unwrap().upsert(base.clone());
        assert!(parent(&mut w, chat, 537).is_some(), "restore after {k}");
    }
    w.d.event(Wire::Deleted(Some(chat), vec![536]), &w.ctx, &w.p);
    assert!(parent(&mut w, chat, 537).is_none());
}
#[test]
fn compact_quote_and_large_emoji_fit_even_in_a_narrow_window() {
    let (mut w, chat) = example();
    w.size = vec2(390., 560.);
    let mut m = w.d.histories[&chat].get(540).unwrap().clone();
    m.text = "☕".into();
    m.reply = Some(539);
    w.d.histories.get_mut(&chat).unwrap().upsert(m);
    w.d.event(Wire::Deleted(Some(chat), vec![540]), &w.ctx, &w.p);
    for compact in [false, true] {
        w.p.reply_style = if compact {
            crate::settings::ReplyStyle::Simple
        } else {
            crate::settings::ReplyStyle::Classic
        };
        for _ in 0..3 {
            w.frame(vec![]);
        }
        let (quote, preview) = parent(&mut w, chat, 540).unwrap();
        assert!(preview.contains("булочки"));
        let (row, _) = w
            .ctx
            .data(|d| d.get_temp::<(Rect, f32)>(Id::unique(("local-copy-rect", chat, 540i32))))
            .unwrap();
        assert!(row.contains_rect(quote));
        assert!(row.bottom() > quote.bottom() + 42.);
        assert_eq!(quote.height(), if compact { 27. } else { 42. });
    }
}

#[test]
fn a_forum_reply_never_links_across_topics_for_live_or_deleted_text() {
    for same in [false, true] {
        let mut w = Window::new();
        let c = w.d.active.unwrap();
        let room = w.d.chats.get_mut(&c).unwrap();
        room.kind = Kind::Group;
        room.forum = true;
        w.d.local.copies.enabled = true;
        let h = w.d.histories.get_mut(&c).unwrap();
        for (id, topic) in [(537, if same { 77 } else { 78 }), (539, 77)] {
            let mut m = h.get(id).unwrap().clone();
            m.thread = Some(topic);
            m.reply = (id == 539).then_some(537);
            h.upsert(m);
        }
        w.d.viewport.invalidate();
        for id in [539, 537] {
            w.d.event(Wire::Deleted(Some(c), vec![id]), &w.ctx, &w.p);
            for _ in 0..3 {
                w.frame(vec![]);
            }
            assert_eq!(parent(&mut w, c, 539).is_some(), same, "stage {id}");
        }
    }
}
