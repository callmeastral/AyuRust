use super::*;
use crate::ui::theme::install_fonts;
use eframe::egui::{Event as E, Modifiers as Mods};

struct Window {
    ctx: Context,
    d: Desk,
    p: Prefs,
    perf: Perf,
    logo: TextureHandle,
    time: f64,
    size: Vec2,
}
impl Window {
    fn new() -> Self {
        let ctx = Context::default();
        let opts = Options::parse(["--demo".to_owned()].into_iter());
        let perf = Perf::new(
            opts.clone(),
            &eframe::CreationContext::_new_kittest(ctx.clone()),
        );
        let p = Prefs::default();
        install_fonts(&ctx);
        Theme::new(&p).apply(&ctx);
        let d = Desk::demo(&opts);
        let logo = ctx.load_texture(
            "test",
            ColorImage::new([1, 1], vec![Color32::BLUE]),
            TextureOptions::LINEAR,
        );
        let mut s = Self {
            ctx,
            d,
            p,
            perf,
            logo,
            time: 0.,
            size: vec2(1240., 814.),
        };
        for _ in 0..3 {
            s.frame(vec![]);
        }
        s
    }
    fn frame(&mut self, events: Vec<E>) {
        self.focused_frame(events, true)
    }
    fn focused_frame(&mut self, events: Vec<E>, focused: bool) {
        self.time += 1. / 120.;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.time),
            predicted_dt: 1. / 120.,
            focused,
            events,
            ..Default::default()
        };
        let t = Theme::new(&self.p);
        let mut output = self.ctx.run_ui(input, |ui| {
            self.d
                .show(ui, &mut self.p, t, &self.logo, &self.perf, None);
        });
        output.textures_delta.clear();
    }
    fn click(&mut self, at: Pos2) {
        self.frame(vec![E::PointerMoved(at)]);
        for pressed in [true, false] {
            self.frame(vec![E::PointerButton {
                pos: at,
                pressed,
                button: PointerButton::Primary,
                modifiers: Mods::NONE,
            }]);
        }
        self.frame(vec![]);
    }
    fn key(&mut self, key: Key, mods: Mods) {
        for pressed in [true, false] {
            self.frame(vec![
                E::ModifiersChanged(mods),
                E::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: mods,
                },
            ]);
        }
        self.frame(vec![E::ModifiersChanged(Mods::NONE)]);
    }
    fn wheel(&mut self, n: f32) {
        self.frame(vec![
            E::PointerMoved(pos2(700., 430.)),
            E::MouseWheel {
                delta: vec2(0., n),
                unit: MouseWheelUnit::Line,
                source: MouseWheelSource::Wheel,
                phase: TouchPhase::Move,
                modifiers: Mods::NONE,
            },
        ]);
    }
}

#[test]
fn composer_uses_exact_modifiers_and_no_duplicate_send() {
    let mut w = Window::new();
    let id = w.d.active.unwrap();
    let count = w.d.histories[&id].len();
    w.click(pos2(682., 772.));
    w.frame(vec![E::Text("первая".into())]);
    assert_eq!(&w.d.draft.text, "первая");
    w.key(Key::Enter, Mods::SHIFT);
    w.frame(vec![E::Text("вторая".into())]);
    assert_eq!(&w.d.draft.text, "первая\nвторая");
    assert_eq!(w.d.histories[&id].len(), count);
    w.key(Key::Enter, Mods::NONE);
    assert!(w.d.draft.empty());
    assert_eq!(w.d.histories[&id].len(), count + 1);
    assert_eq!(&w.d.histories[&id].latest().unwrap().text, "первая\nвторая");
    w.p.send_enter = false;
    w.frame(vec![E::Text("строка".into())]);
    w.key(Key::Enter, Mods::NONE);
    assert_eq!(&w.d.draft.text, "строка\n");
    w.key(Key::Enter, Mods::COMMAND | Mods::CTRL);
    assert!(w.d.draft.empty());
    assert_eq!(w.d.histories[&id].len(), count + 2);
}

#[test]
fn click_switch_changes_motion_and_clamps_scrolling() {
    let mut w = Window::new();
    let start = w.d.viewport.scroll.offset();
    assert!(start > 1000.);
    w.wheel(2.);
    assert!(w.d.viewport.scroll.moving());
    assert!(w.d.viewport.scroll.offset() > start - 108.);
    w.key(Key::Comma, Mods::COMMAND | Mods::CTRL);
    assert!(matches!(w.d.sheet, Sheet::Settings));
    w.click(pos2(340., 210.));
    assert_eq!(w.d.settings_page, SettingsPage::Motion);
    w.click(pos2(956., 178.));
    assert!(!w.p.smooth);
    w.key(Key::Escape, Mods::NONE);
    assert!(!w.d.sheet.open());
    let start = w.d.viewport.scroll.offset();
    let old_distance = w.d.viewport.scroll.remaining();
    w.wheel(1.);
    assert!(!w.d.viewport.scroll.moving());
    assert!(
        (w.d.viewport.scroll.remaining() - old_distance - 54.).abs() < 0.1,
        "before={start:?} delta={} remaining_delta={}",
        w.d.viewport.scroll.offset() - start,
        w.d.viewport.scroll.remaining() - old_distance
    );
}

#[test]
fn switching_dialogs_keeps_drafts_and_streamer_settings() {
    let mut w = Window::new();
    let first = w.d.active.unwrap();
    w.click(pos2(591., 776.));
    w.frame(vec![E::Text("черновик".into())]);
    // Use a regular private dialog here. Forum selection has its own two-step test.
    w.click(pos2(213., 396.));
    assert_eq!(w.d.active, Some(w.d.list[3]));
    assert_ne!(w.d.active, Some(first));
    assert!(w.d.draft.empty());
    w.click(pos2(216., 183.));
    assert_eq!(w.d.active, Some(first));
    assert_eq!(&w.d.draft.text, "черновик");
    w.key(Key::S, Mods::SHIFT | Mods::COMMAND | Mods::CTRL);
    assert!(w.p.streamer);
}

#[test]
fn resizing_and_scrolling_scenes_does_not_panic() {
    let mut w = Window::new();
    for size in [
        vec2(420., 560.),
        vec2(730., 600.),
        vec2(820., 620.),
        vec2(1040., 700.),
        vec2(2560., 1440.),
    ] {
        w.size = size;
        w.frame(vec![]);
        for page in [
            SettingsPage::Motion,
            SettingsPage::Appearance,
            SettingsPage::Chat,
            SettingsPage::Filters,
            SettingsPage::Privacy,
        ] {
            w.d.settings(page);
            w.frame(vec![]);
            w.frame(vec![]);
        }
        w.d.sheet = Sheet::None;
        w.d.open_side(Side::Info);
        w.frame(vec![]);
        w.d.open_side(Side::Media);
        w.frame(vec![]);
        w.d.open_side(Side::None);
        w.frame(vec![]);
        assert!(w.d.viewport.scroll.at_end());
    }
}

#[test]
fn live_arrivals_do_not_cancel_wheel_or_move_reading_anchor() {
    let mut w = Window::new();
    let chat = w.d.active.unwrap();
    w.d.viewport.scroll.jump(5000.);
    for _ in 0..4 {
        w.frame(vec![]);
    }
    let anchor = w.d.viewport.anchor().unwrap();
    let msg = |id| {
        Wire::New(Box::new(Message {
            chat,
            id,
            text: "Свежая запись".into(),
            time: chrono::Utc::now().timestamp(),
            ..Default::default()
        }))
    };
    w.d.event(msg(541), &w.ctx, &w.p);
    w.frame(vec![]);
    assert_eq!(anchor, w.d.viewport.anchor().unwrap());
    w.wheel(5.);
    for i in 542..550 {
        w.d.event(msg(i), &w.ctx, &w.p);
        w.frame(vec![]);
        assert!(w.d.viewport.scroll.moving());
    }
    assert_ne!(anchor, w.d.viewport.anchor().unwrap());
    assert_eq!(w.d.new_count, 9);
}

#[test]
fn expired_message_disappears_from_all_open_views() {
    let mut w = Window::new();
    let chat = w.d.active.unwrap();
    let now = chrono::Utc::now().timestamp();
    let m = Message {
        chat,
        id: 541,
        time: now,
        text: "Исчезнет".into(),
        expires: Some(now),
        ..Default::default()
    };
    let h = w.d.histories.get_mut(&chat).unwrap();
    h.upsert(m.clone());
    h.pin = Some(m.clone());
    w.d.find.results.push(m.clone());
    w.d.chats.get_mut(&chat).unwrap().apply_preview(&m);
    w.d.selected.insert(541);
    w.d.sheet = Sheet::Translation(chat, 541);
    w.d.tools.translation = "gone".into();
    w.d.last_update = 0;
    w.frame(vec![]);
    let h = &w.d.histories[&chat];
    assert!(h.get(541).is_none() && h.pin.is_none());
    assert!(w.d.selected.is_empty() && w.d.find.results.is_empty());
    assert!(w.d.tools.translation.is_empty() && !w.d.sheet.open());
    assert_ne!(w.d.chats[&chat].last_id, 541);
    w.d.event(
        Wire::New(Box::new(Message { expires: None, ..m })),
        &w.ctx,
        &w.p,
    );
    assert_ne!(w.d.chats[&chat].last_id, 541);
}

#[test]
fn failed_page_waits_for_a_manual_retry() {
    let mut w = Window::new();
    let chat = w.d.active.unwrap();
    let h = w.d.histories.get_mut(&chat).unwrap();
    h.end = false;
    h.initial = true;
    h.loading = true;
    w.d.pending
        .insert(8000, Request::History { chat, before: 123 });
    w.d.event(Wire::Reply(8000, Err("недоступно".into())), &w.ctx, &w.p);
    assert!(w.d.histories[&chat].load_failed);
    assert!(!w.d.histories[&chat].loading);
}

#[test]
fn public_link_selects_the_right_chat_and_post() {
    let mut w = Window::new();
    let chat = w.d.active.unwrap();
    w.d.open_link("https://t.me/alice_s/125".into());
    assert_eq!(w.d.viewport.jump, Some(125));
    w.frame(vec![]);
    assert_eq!(w.d.active, Some(chat));
    assert!(w.d.viewport.jump.is_none());
    assert!(w.d.viewport.anchor().is_some_and(|a| a.0 < 125));
    w.d.open_link("https://t.me.evil.invalid/alice_s/14".into());
    assert!(matches!(w.d.sheet, Sheet::Confirm(Confirm::External(_))));
}

#[test]
fn history_jump_ignores_late_results_and_preserves_live_messages() {
    let mut w = Window::new();
    let chat = w.d.active.unwrap();
    let mut h = History::default();
    let msg = |id| Message {
        id,
        chat,
        text: id.to_string(),
        time: chrono::Utc::now().timestamp(),
        ..Default::default()
    };
    h.page((900..1001).map(msg).collect(), false, 0);
    w.d.histories.insert(chat, h);
    w.d.viewport = Viewport::default();
    w.d.viewport.jump = Some(210);
    for id in [130, 210] {
        let seq = id as Ticket;
        w.d.pending.insert(seq, Request::Around { chat, id });
        let r = Reply::Around {
            messages: (id - 20..=id + 20).map(msg).collect(),
            older_end: false,
            newer_end: false,
        };
        w.d.event(Wire::Reply(seq, Ok(r)), &w.ctx, &w.p);
        if id == 130 {
            assert!(w.d.histories[&chat].lookback.is_none());
        }
    }
    w.frame(vec![]);
    let h = &w.d.histories[&chat];
    assert_eq!(h.visible().latest().unwrap().id, 230);
    assert_eq!(h.latest().unwrap().id, 1000);
    w.d.event(Wire::New(Box::new(msg(1001))), &w.ctx, &w.p);
    w.d.histories.get_mut(&chat).unwrap().extend_window(
        210,
        true,
        (231..=260).map(msg).collect(),
        false,
        0,
    );
    assert_eq!(w.d.histories[&chat].visible().latest().unwrap().id, 260);
    w.d.event(Wire::Deleted(Some(chat), vec![212]), &w.ctx, &w.p);
    assert!(w.d.histories[&chat].get(212).is_none());
    w.d.latest(chat);
    w.frame(vec![]);
    let h = &w.d.histories[&chat];
    assert_eq!(h.visible().latest().unwrap().id, 1001);
    assert!(h.lookback.is_none());
    assert!(w.d.viewport.scroll.at_end());
}

#[test]
fn polls_multiple_votes_and_retraction() {
    let mut w = Window::new();
    let chat = w.d.active.unwrap();
    let poll = NewSurvey {
        question: "Когда?".into(),
        answers: vec!["Сегодня".into(), "Завтра".into(), "В субботу".into()],
        public: false,
        multiple: true,
        ..Default::default()
    };
    w.d.request(Request::PostPoll {
        chat,
        poll,
        silent: false,
        reply: ReplyTarget::default(),
    });
    w.frame(vec![]);
    let id = w.d.histories[&chat].latest().unwrap().id;
    w.d.open_poll(chat, id);
    w.frame(vec![]);
    for (keys, n) in [
        (vec![vec![0], vec![2]], 1),
        (vec![vec![1]], 1),
        (Vec::new(), 0),
    ] {
        w.d.request(Request::Vote {
            chat,
            id,
            options: keys.clone(),
        });
        w.frame(vec![]);
        let poll = w.d.histories[&chat]
            .get(id)
            .unwrap()
            .media
            .survey
            .as_ref()
            .unwrap();
        assert_eq!(poll.total, n);
        for (i, c) in poll.choices.iter().enumerate() {
            assert_eq!(c.chosen, keys.contains(&c.key));
            assert_eq!(poll.percent(i), Some(if c.chosen { 100 } else { 0 }));
        }
    }
}

#[test]
fn invalid_poll_keeps_the_composer() {
    assert!(NewSurvey::default().validate().is_err());
    let p = NewSurvey {
        question: "Выбор".into(),
        answers: vec!["Да".into(), " да ".into()],
        ..Default::default()
    };
    assert!(p.validate().is_err());
}

#[test]
fn voice_draft_never_records_or_sends_in_the_background() {
    let mut w = Window::new();
    let chat = w.d.active.unwrap();
    let n = w.d.histories[&chat].len();
    w.d.prepare_demo_note(chat);
    w.frame(vec![]);
    assert!(matches!(w.d.sheet, Sheet::Record(..)));
    w.key(Key::Escape, Mods::NONE);
    assert_eq!(w.d.histories[&chat].len(), n);
    assert!(w.d.local_audio.is_empty());
    w.d.demo_voice(chat);
    w.frame(vec![]);
    let last = w.d.histories[&chat].latest().unwrap();
    assert_eq!(last.media.kind, MediaKind::Voice);
    assert_eq!(last.media.seconds, Some(2));
    let id = last.id;
    w.d.event(Wire::Deleted(Some(chat), vec![id]), &w.ctx, &w.p);
    assert!(w.d.local_audio.is_empty());
}

#[test]
fn cloud_folders_use_explicit_include_and_exclude() {
    let f = CloudFolder {
        skip_archived: true,
        skip_read: true,
        skip_muted: true,
        contacts: true,
        included: HashSet::from([7]),
        excluded: HashSet::from([8]),
        pinned: vec![9],
        ..Default::default()
    };
    let mut c = Chat {
        id: 7,
        archived: true,
        ..Default::default()
    };
    assert!(f.accepts(&c));
    c.id = 9;
    assert!(f.accepts(&c));
    c.id = 10;
    assert!(!f.accepts(&c));
    c.archived = false;
    c.unread = 2;
    c.contact = true;
    assert!(f.accepts(&c));
    c.id = 8;
    assert!(!f.accepts(&c));
}

#[test]
fn private_invites_require_an_explicit_decision_and_ignore_stale_results() {
    let mut w = Window::new();
    let active = w.d.active;
    for url in [
        "https://t.me/+Unique-X_12",
        "https://t.me/joinchat/Unique-X_12",
    ] {
        w.d.open_link(url.into());
        assert!(matches!(w.d.sheet, Sheet::CheckInvite(_)));
        assert!(
            w.d.queue
                .iter()
                .any(|(_, req)| matches!(req,Request::CheckInvite(s) if s=="Unique-X_12"))
        );
        assert!(
            !w.d.queue
                .iter()
                .any(|(_, req)| matches!(req, Request::AcceptInvite(_)))
        );
        w.d.sheet = Sheet::None;
        w.frame(vec![]);
        assert_eq!(w.d.active, active);
        assert!(w.d.tools.invite.is_none());
        assert!(!w.d.sheet.open());
    }
    for url in [
        "https://t.me/+12025550105",
        "https://t.me/+name-hash/10",
        "https://usr@t.me/+name-hash",
        "https://t.me:777/+name-hash",
        "https://t.me/+name-hash?q=123",
        "https://t.me.evil.invalid/+name-hash",
    ] {
        assert!(!w.d.internal_link(&url::Url::parse(url).unwrap()));
    }
    w.d.open_link("https://t.me/+Unique-X_12".into());
    for _ in 0..4 {
        w.frame(vec![]);
    }
    assert_eq!(w.d.tools.invite.as_ref().unwrap().1.members, 124);
    assert_eq!(w.d.active, active);
    w.click(pos2(620., 555.));
    assert_eq!(w.d.active, Some(-304));
    assert!(!w.d.sheet.open());
}

#[test]
fn creating_a_room_in_demo_opens_empty_history_and_contacts_can_be_edited() {
    let mut w = Window::new();
    w.d.begin_create(false);
    w.d.tools.query = "  Пешие прогулки  ".into();
    for _ in 0..5 {
        w.frame(vec![]);
    }
    w.click(pos2(620., 526.));
    let id = w.d.active.unwrap();
    assert_eq!(w.d.chats[&id].title, "Пешие прогулки");
    assert!(w.d.chats[&id].can_invite);
    assert!(w.d.histories[&id].is_empty());
    w.d.request(Request::SetContact {
        chat: 101,
        name: None,
    });
    w.frame(vec![]);
    assert!(!w.d.chats[&101].contact);
    assert!(!w.d.contacts.iter().any(|c| c.id == 101));
    w.d.request(Request::SetContact {
        chat: 101,
        name: Some(("Алиса".into(), "С.".into())),
    });
    w.frame(vec![]);
    assert!(w.d.chats[&101].contact);
    assert_eq!(w.d.contacts.iter().filter(|c| c.id == 101).count(), 1);
    assert_eq!(w.d.chats[&101].title, "Алиса С.");
    w.d.tools.query = "+1 (202) 555-0106".into();
    w.d.open_destination();
    assert!(
        w.d.queue
            .iter()
            .any(|(_, r)| matches!(r,Request::LookupPhone(phone) if phone=="12025550106"))
    );
    assert!(
        !w.d.queue
            .iter()
            .any(|(_, r)| matches!(r, Request::SetContact { .. }))
    );
}

#[test]
fn pasted_image_stays_in_draft_and_late_file_pick_cannot_follow_chat_switch() {
    let mut w = Window::new();
    let id = w.d.active.unwrap();
    w.click(pos2(682., 772.));
    let img = std::sync::Arc::new(ColorImage::new([12, 18], vec![Color32::RED; 12 * 18]));
    let n = w.d.histories[&id].len();
    w.frame(vec![E::PasteImage(img.clone())]);
    assert_eq!(w.d.draft.files.len(), 1);
    assert!(std::sync::Arc::ptr_eq(
        w.d.draft.files[0].paste.as_ref().unwrap(),
        &img
    ));
    assert_eq!(n, w.d.histories[&id].len());
    w.d.select(102);
    w.d.io_tx
        .send(LocalEvent::Attach(id, vec!["test-file.fake".into()]))
        .unwrap();
    w.frame(vec![]);
    assert!(w.d.draft.files.is_empty());
    w.d.select(id);
    assert_eq!(w.d.draft.files.len(), 1);
    assert!(w.d.draft.files[0].is_photo());
    assert!(w.d.draft.files[0].label().ends_with(".png"));
    w.d.draft.files.clear();
    w.d.draft.edit = Some(540);
    w.frame(vec![E::PasteImage(img)]);
    assert!(w.d.draft.files.is_empty());
}

#[test]
fn thread_history_cannot_swallow_unrelated_messages_or_general_drafts() {
    let group = -201;
    let mut w = Window::new();
    w.d.select(group);
    w.d.draft.text = "Общий черновик".into();
    let topic = crate::telegram::Topic {
        id: 84,
        title: "Выставки".into(),
        ..Default::default()
    };
    w.d.show_thread(group, None, group, topic.clone());
    w.frame(vec![]);
    assert!(w.d.draft.text.is_empty());
    assert_eq!(w.d.histories[&group].visible().len(), 7);
    let other = Message {
        chat: group,
        id: 91,
        reply: Some(1),
        thread: Some(1),
        text: "В другой теме".into(),
        time: chrono::Utc::now().timestamp(),
        ..Default::default()
    };
    w.d.event(Wire::New(Box::new(other)), &w.ctx, &w.p);
    assert!(w.d.histories[&group].visible().get(91).is_none());
    assert!(w.d.histories[&group].get(91).is_some());
    w.d.draft.text = "Комментарий".into();
    w.d.thread_back();
    assert_eq!(w.d.draft.text, "Общий черновик");
    w.d.show_thread(group, None, group, topic);
    w.frame(vec![]);
    assert_eq!(w.d.draft.text, "Комментарий");
    w.d.send(&w.p);
    assert!(
        w.d.queue
            .iter()
            .any(|(_, r)| matches!(r,Request::Send{draft,..}if draft.target().id==Some(84)))
    );
    w.frame(vec![]);
    let last = w.d.histories[&group].visible().latest().unwrap();
    assert_eq!(last.text, "Комментарий");
    assert_eq!(last.reply, Some(84));
    assert!(last.meta.pending.is_none());
    w.d.thread_back();
    assert_eq!(w.d.draft.text, "Общий черновик");
}
#[test]
fn comment_uses_linked_group_and_back_navigates_to_post() {
    let mut w = Window::new();
    let origin = -1_000_000_000_401;
    w.d.select(origin);
    w.d.open_discussion(origin, 90);
    for _ in 0..4 {
        w.frame(vec![]);
    }
    assert_eq!(w.d.active, Some(-201));
    assert_eq!(w.d.threads.current.as_ref().unwrap().top, 84);
    assert_eq!(w.d.threads.current.as_ref().unwrap().post, Some(90));
    w.key(Key::Escape, Mods::NONE);
    assert_eq!(w.d.active, Some(origin));
    assert!(w.d.threads.current.is_none());
}

#[test]
fn sticker_confirmation_is_per_media_and_default_click_is_not_a_send() {
    let mut w = Window::new();
    let id = w.d.active.unwrap();
    let n = w.d.histories[&id].len();
    w.d.open_shelf(crate::telegram::Shelf::Recent);
    for _ in 0..5 {
        w.frame(vec![]);
    }
    assert_eq!(w.d.stickers.data.items.len(), 24);
    w.click(pos2(423., 310.));
    assert!(matches!(w.d.sheet, Sheet::StickerReview));
    assert_eq!(w.d.histories[&id].len(), n);
    w.click(pos2(621., 605.));
    assert_eq!(w.d.histories[&id].len(), n + 1);
    assert_eq!(
        w.d.histories[&id].latest().unwrap().media.kind,
        MediaKind::Sticker
    );
    w.p.confirm_stickers = false;
    w.d.open_shelf(crate::telegram::Shelf::SavedGifs);
    for _ in 0..5 {
        w.frame(vec![]);
    }
    w.click(pos2(434., 380.));
    assert!(matches!(w.d.sheet, Sheet::StickerReview));
    assert_eq!(w.d.histories[&id].len(), n + 1);
    w.d.open_link("https://t.me/addstickers/paper2".to_owned());
    w.frame(vec![]);
    assert_eq!(w.d.stickers.data.items.len(), 8);
    assert_eq!(w.d.stickers.data.info.as_ref().unwrap().slug, "paper2");
}

#[test]
fn locked_desk_expires_messages_without_typing_playback_or_read_receipts() {
    let mut w = Window::new();
    let chat = w.d.active.unwrap();
    let now = chrono::Utc::now().timestamp();
    w.d.histories.get_mut(&chat).unwrap().upsert(Message {
        id: 541,
        chat,
        time: now,
        expires: Some(now),
        ..Default::default()
    });
    w.d.draft.text = "Черновик".into();
    w.d.sheet = Sheet::Translation(chat, 541);
    w.d.tools.translation = "перевод".into();
    w.d.notice = Some(("текст уведомления".into(), Instant::now()));
    w.d.composing = Some((chat, Instant::now()));
    w.d.update_read = Some((chat, 541, Instant::now()));
    w.d.threads.seen.push(541);
    w.d.threads.batch = Some((chat, Instant::now()));
    w.d.last_update = 0;
    w.d.hide_for_lock(&w.ctx, None, &w.p);
    assert!(w.d.obscured && !w.d.sheet.open() && w.d.tools.translation.is_empty());
    assert!(w.d.composing.is_none() && w.d.notice.is_none() && w.d.update_read.is_none());
    assert!(w.d.threads.seen.is_empty() && w.d.threads.batch.is_none());
    w.d.event(
        Wire::New(Box::new(Message {
            id: 542,
            chat,
            time: now,
            text: "hello".into(),
            ..Default::default()
        })),
        &w.ctx,
        &w.p,
    );
    w.d.locked_tick(&w.ctx);
    assert!(w.d.histories[&chat].get(541).is_none());
    assert!(w.d.histories[&chat].get(542).is_some());
    assert!(w.d.queue.is_empty() && w.d.update_read.is_none());
    w.d.unlock_window();
    assert!(!w.d.obscured && w.d.last_presence.is_none());
    assert_eq!(w.d.draft.text, "Черновик");
}

#[test]
fn cloud_folder_edit_save_and_remove_stay_separate_from_local_folders() {
    let mut w = Window::new();
    let before = w.d.folders.clone();
    let local = w.d.local.groups.len();
    w.d.edit_cloud(None);
    w.frame(vec![]);
    w.frame(vec![]);
    w.click(pos2(517., 165.));
    w.frame(vec![E::Text("Прочесть".into())]);
    w.click(pos2(503., 364.));
    w.d.submit_folder(false);
    w.frame(vec![]);
    assert_eq!(w.d.folders.len(), before.len() + 1);
    let last = w.d.folders.last().unwrap();
    assert_eq!(last.title, "Прочесть");
    let id = last.id;
    w.d.edit_cloud(Some(id));
    w.d.submit_folder(true);
    w.frame(vec![]);
    assert_eq!(w.d.folders, before);
    assert_eq!(w.d.local.groups.len(), local);
}

#[test]
fn privacy_changes_are_deferred_until_review_is_confirmed() {
    let mut w = Window::new();
    w.size = vec2(960., 760.);
    w.d.open_privacy(Some(PrivacyKey::LastSeen));
    for _ in 0..4 {
        w.frame(vec![]);
    }
    let current = |d: &mut Desk| {
        let Reply::Privacy(r) = d.demo_privacy(PrivacyKey::LastSeen, None) else {
            panic!()
        };
        r.policy
    };
    let before = current(&mut w.d);
    assert_eq!(before.audience, Audience::Contacts);
    w.click(pos2(346., 337.));
    w.click(pos2(442., 670.));
    assert_eq!(current(&mut w.d), before);
    w.click(pos2(465., 618.));
    assert_eq!(current(&mut w.d).audience, Audience::Nobody);
    assert_eq!(current(&mut w.d).always, before.always);
    w.d.open_blocked(0);
    w.frame(vec![]);
    w.frame(vec![]);
    assert_eq!(w.d.privacy.demo_blocked.len(), 2);
    w.click(pos2(344., 254.));
    assert_eq!(w.d.privacy.demo_blocked.len(), 2);
    w.click(pos2(476., 456.));
    assert_eq!(w.d.privacy.demo_blocked.len(), 1);
}

#[test]
fn privacy_pages_support_narrow_windows_and_reject_stale_results() {
    let mut w = Window::new();
    w.size = vec2(420., 560.);
    for k in PrivacyKey::ALL {
        w.d.open_privacy(Some(k));
        w.frame(vec![]);
        w.frame(vec![]);
    }
    assert!(!w.d.privacy_response(
        &Request::Privacy(PrivacyKey::Phone),
        0,
        &Ok(Reply::Privacy(Ruleset::default()))
    ));
    w.d.edit_cloud(Some(2));
    w.frame(vec![]);
    w.frame(vec![]);
    w.d.open_blocked(0);
    w.frame(vec![]);
    w.frame(vec![]);
}

#[test]
fn editing_existing_profile_and_previewing_new_avatar_are_independent() {
    let mut w = Window::new();
    w.size = vec2(420., 560.);
    w.d.account.demo = Some(Identity {
        first: "Анна Мария".into(),
        last: "Ли".into(),
        bio: "Текущий статус".into(),
        ..Default::default()
    });
    w.d.edit_personal();
    for _ in 0..4 {
        w.frame(vec![]);
    }
    let before = w.d.account.demo.clone().unwrap();
    assert_eq!(w.d.name, "Анна Мария Ли");
    w.click(pos2(156., 138.));
    w.d.photo_loaded(&w.ctx, pictures::lake());
    w.frame(vec![]);
    w.frame(vec![]);
    assert_eq!(w.d.account.demo, Some(before.clone()));
    w.click(pos2(219., 504.));
    w.frame(vec![]);
    let after = w.d.account.demo.clone().unwrap();
    assert!(after.photo.is_some());
    assert_eq!(after.first, before.first);
    assert_eq!(after.last, before.last);
    assert_eq!(after.bio, before.bio);
}
#[test]
fn cancelled_change_discards_late_profile_data_and_does_not_apply_timer() {
    let mut w = Window::new();
    let old_name = w.d.name.clone();
    w.d.edit_personal();
    w.d.sheet = Sheet::None;
    w.frame(vec![]);
    assert_eq!(w.d.name, old_name);
    let chat = w.d.active.unwrap();
    w.d.edit_timer(chat, 0);
    w.frame(vec![]);
    w.frame(vec![]);
    w.click(pos2(530., 396.));
    w.key(Key::Escape, Mods::NONE);
    assert!(w.d.account.ttl.is_empty());
}

#[test]
fn background_keeps_unread_badge_and_does_not_advance_read_cursor() {
    let mut w = Window::new();
    w.p.tray = true;
    w.p.unread_badge = true;
    let id = w.d.active.unwrap();
    let before = w.d.unread();
    let cursor = w.d.chats[&id].read_in;
    let message = Message {
        id: 541,
        chat: id,
        text: "Новое".into(),
        time: chrono::Utc::now().timestamp(),
        ..Default::default()
    };
    w.d.event(Wire::New(Box::new(message)), &w.ctx, &w.p);
    w.d.update_read = Some((id, 541, Instant::now() - Duration::from_secs(1)));
    w.d.background(&w.ctx, &w.p, None);
    assert!(w.d.update_read.is_none());
    assert_eq!(w.d.unread(), before + 1);
    assert_eq!(w.d.chats[&id].read_in, cursor);
    assert_eq!(w.d.chats[&id].unread, 1);
}

#[test]
fn forwarding_requires_review_and_respects_caption_and_text_distinction() {
    let mut w = Window::new();
    w.size = vec2(670., 700.);
    let chat = w.d.active.unwrap();
    w.d.begin_forward(chat, vec![534, 535], false);
    w.d.forwarding.to = Some(103);
    for _ in 0..4 {
        w.frame(vec![]);
    }
    w.click(pos2(270., 528.));
    assert!(!w.d.histories.contains_key(&103));
    w.click(pos2(319., 624.));
    let h = &w.d.histories[&103];
    let m = h.get(41).unwrap();
    assert!(m.text.is_empty() && m.forward.is_empty() && m.media.kind == MediaKind::Photo);
    assert_eq!(
        h.get(42).unwrap().text,
        w.d.histories[&chat].get(535).unwrap().text
    );
    assert!(h.get(42).unwrap().forward.is_empty());
}
#[test]
fn a_deleted_or_protected_item_cannot_be_forwarded_from_an_old_preview() {
    let mut w = Window::new();
    let src = w.d.active.unwrap();
    w.d.begin_forward(src, vec![535], false);
    w.d.forwarding.to = Some(103);
    w.d.event(Wire::Deleted(Some(src), vec![535]), &w.ctx, &w.p);
    w.frame(vec![]);
    assert!(!w.d.sheet.open());
    w.d.histories
        .get_mut(&src)
        .unwrap()
        .update(536, |m| m.protected = true);
    w.d.begin_forward(src, vec![536], false);
    assert!(!w.d.sheet.open());
    assert!(!w.d.histories.contains_key(&103));
    let opts = ForwardOptions {
        remove_captions: true,
        ..Default::default()
    };
    assert!(opts.check(&[5]).is_err());
    assert!(ForwardOptions::default().check(&[8, 8]).is_err());
}

#[test]
fn quote_survives_navigation_but_an_edit_prevents_sending_stale_text() {
    let mut w = Window::new();
    let chat = w.d.active.unwrap();
    let id = 537;
    w.d.draft = Draft {
        text: "Удобно".into(),
        reply: Some(id),
        quote: Some(Quotation::select("Давай в 15:30", 6, 13, "в 15:30").unwrap()),
        ..Default::default()
    };
    w.d.select(102);
    w.d.select(chat);
    assert!(w.d.draft.quote.is_some());
    let before = w.d.histories[&chat].len();
    w.d.histories
        .get_mut(&chat)
        .unwrap()
        .update(id, |m| m.text = "Хорошо".into());
    w.d.send(&w.p);
    assert_eq!(w.d.histories[&chat].len(), before);
    assert_eq!(w.d.draft.text, "Удобно");
    w.d.event(Wire::Deleted(Some(chat), vec![id]), &w.ctx, &w.p);
    assert!(w.d.draft.quote.is_none() && w.d.draft.reply.is_none());
    assert_eq!(w.d.draft.text, "Удобно");
}

fn simple_text(s: &str) -> CloudText {
    CloudText {
        text: s.to_owned(),
        ..Default::default()
    }
}
#[test]
fn draft_sync_is_opt_in_and_never_bulk_uploads_saved_text() {
    let mut w = Window::new();
    let c = w.d.active.unwrap();
    w.d.draft.text = "Личное".into();
    w.d.draft_input(&w.ctx, &w.p);
    w.frame(vec![]);
    assert!(!w.d.local.cloud_drafts && w.d.synchronizer.demo.is_empty());
    w.d.local.cloud_drafts = true;
    w.frame(vec![]);
    w.d.due_draft(c);
    w.frame(vec![]);
    assert!(w.d.synchronizer.demo.is_empty());
    w.d.draft.text.push('!');
    w.d.draft_input(&w.ctx, &w.p);
    w.frame(vec![]);
    assert!(w.d.synchronizer.demo.is_empty());
    w.d.due_draft(c);
    w.frame(vec![]);
    assert_eq!(w.d.synchronizer.demo[&c].text, "Личное!");
    w.d.draft.text = "Чат 1".into();
    w.d.draft_input(&w.ctx, &w.p);
    w.d.select(103);
    w.d.due_draft(c);
    w.frame(vec![]);
    assert!(w.d.draft.text.is_empty());
    assert_eq!(w.d.synchronizer.demo[&c].text, "Чат 1");
    w.d.event(
        Wire::DraftChanged(c, simple_text("Обновлено")),
        &w.ctx,
        &w.p,
    );
    assert!(w.d.draft.text.is_empty());
    w.d.select(c);
    assert_eq!(w.d.draft.text, "Обновлено");
}
#[test]
fn server_conflict_cannot_overwrite_newer_typing_or_advanced_drafts() {
    let mut w = Window::new();
    let c = w.d.active.unwrap();
    w.d.local.cloud_drafts = true;
    w.d.synchronizer.demo.insert(c, simple_text("Один"));
    w.frame(vec![]);
    assert_eq!(w.d.draft.text, "Один");
    w.d.draft.text = "Два".into();
    w.d.draft_input(&w.ctx, &w.p);
    w.d.due_draft(c);
    w.d.synchronizer.demo.insert(c, simple_text("Три"));
    w.frame(vec![]);
    assert_eq!(w.d.draft.text, "Два");
    assert_eq!(w.d.synchronizer.demo[&c].text, "Три");
    assert!(w.d.draft_warning(c).is_some());
    w.d.use_remote(c);
    assert_eq!(w.d.draft.text, "Три");
    w.d.draft.text = "С ПК".into();
    w.d.draft_input(&w.ctx, &w.p);
    w.d.event(
        Wire::DraftChanged(c, simple_text("Совместно")),
        &w.ctx,
        &w.p,
    );
    w.d.synchronizer.demo.insert(c, simple_text("Совместно"));
    assert_eq!(w.d.draft.text, "С ПК");
    w.d.use_local(c, &w.p);
    w.frame(vec![]);
    assert_eq!(w.d.synchronizer.demo[&c].text, "С ПК");
    w.d.event(
        Wire::DraftChanged(
            c,
            CloudText {
                advanced: true,
                ..Default::default()
            },
        ),
        &w.ctx,
        &w.p,
    );
    w.d.use_remote(c);
    w.d.use_local(c, &w.p);
    w.d.draft_tick(&w.ctx);
    assert_eq!(w.d.draft.text, "С ПК");
    assert!(w.d.draft_warning(c).is_some());
    assert!(
        !w.d.queue
            .iter()
            .any(|(_, v)| matches!(v, Request::SyncDraft { .. }))
    );
}
#[test]
fn save_ack_never_rolls_back_input_and_disabled_sync_ignores_late_responses() {
    let mut w = Window::new();
    let c = w.d.active.unwrap();
    w.d.local.cloud_drafts = true;
    w.frame(vec![]);
    w.d.draft.text = "В работе".into();
    w.d.draft_input(&w.ctx, &w.p);
    w.d.due_draft(c);
    w.d.draft_tick(&w.ctx);
    let (ticket, req) = w.d.queue.pop_front().unwrap();
    assert!(matches!(req, Request::SyncDraft { .. }));
    w.d.pending.insert(ticket, req);
    w.d.draft.text.push('!');
    w.d.draft_input(&w.ctx, &w.p);
    w.d.event(Wire::DraftChanged(c, simple_text("В работе")), &w.ctx, &w.p);
    w.d.event(
        Wire::Reply(ticket, Ok(Reply::CloudText(simple_text("В работе")))),
        &w.ctx,
        &w.p,
    );
    assert_eq!(w.d.draft.text, "В работе!");
    w.d.due_draft(c);
    w.d.draft_tick(&w.ctx);
    let (ticket, req) = w.d.queue.pop_front().unwrap();
    assert!(
        matches!(&req,Request::SyncDraft{value,expected,..}if value.text=="В работе!"&&expected.text=="В работе")
    );
    w.d.pending.insert(ticket, req);
    w.d.local.cloud_drafts = false;
    w.d.update_draft_setting();
    w.d.event(
        Wire::Reply(ticket, Ok(Reply::CloudText(simple_text("Ещё")))),
        &w.ctx,
        &w.p,
    );
    assert_eq!(w.d.draft.text, "В работе!");
    assert_eq!(w.d.draft_warning(c), None);
}
#[test]
fn clear_cloud_only_after_success_and_honor_link_preview_flag() {
    let mut w = Window::new();
    let c = w.d.active.unwrap();
    w.d.local.cloud_drafts = true;
    w.p.link_preview = true;
    w.d.synchronizer.demo.insert(
        c,
        CloudText {
            no_preview: true,
            ..simple_text("link")
        },
    );
    w.frame(vec![]);
    w.d.send(&w.p);
    let (ticket, req) = w.d.queue.pop_front().unwrap();
    assert!(matches!(req, Request::Send { preview: false, .. }));
    w.d.pending.insert(ticket, req);
    w.d.event(Wire::Reply(ticket, Err("Error".into())), &w.ctx, &w.p);
    w.frame(vec![]);
    assert_eq!(w.d.synchronizer.demo[&c].text, "link");
    w.d.retry(c, ticket);
    w.d.send(&w.p);
    w.frame(vec![]);
    w.frame(vec![]);
    assert_eq!(w.d.synchronizer.demo[&c], CloudText::default());
}
#[test]
fn initial_response_does_not_resurrect_a_sent_text_or_erase_attachments() {
    let mut w = Window::new();
    let c = w.d.active.unwrap();
    w.d.local.cloud_drafts = true;
    w.d.draft_tick(&w.ctx);
    let (ticket, req) = w.d.queue.pop_front().unwrap();
    w.d.pending.insert(ticket, req);
    w.d.draft.text = "Текст".into();
    w.d.draft_input(&w.ctx, &w.p);
    w.d.send(&w.p);
    w.frame(vec![]);
    w.d.event(
        Wire::Reply(ticket, Ok(Reply::CloudText(simple_text("Старая версия")))),
        &w.ctx,
        &w.p,
    );
    assert!(w.d.draft.text.is_empty());
    assert!(w.d.draft_warning(c).is_some());
    w.d.draft.files.push(Upload::disk("mock".into()));
    w.d.use_remote(c);
    assert_eq!(w.d.draft.files.len(), 1);
    w.d.draft.text = "Подпись".into();
    w.d.draft_input(&w.ctx, &w.p);
    w.d.due_draft(c);
    w.frame(vec![]);
    assert!(w.d.synchronizer.demo.is_empty());
}

#[test]
fn sidebar_changes_match_a_full_rebuild_across_folders_and_queries() {
    let mut w = Window::new();
    let mut state = 8271_u32;
    for filter in [
        Section::All,
        Section::Cloud(2),
        Section::Archive,
        Section::Unread,
        Section::Custom(0),
        Section::Favorites,
        Section::People,
    ] {
        for q in ["", "ми"] {
            w.d.filter = filter;
            w.d.sidebar_search = q.into();
            w.d.rebuild_list();
            for n in 0..60 {
                state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                let id = w.d.order[state as usize % w.d.order.len()];
                let c = w.d.chats.get_mut(&id).unwrap();
                c.unread = (state / 100) % 7;
                c.time = i64::from(state % 5);
                c.archived = state & 1 == 0;
                c.pinned = state & 16 != 0;
                c.muted = state & 2 == 0;
                c.pin_slot = state % 3;
                w.d.update_dialog(id, n % 2 == 0);
                let expected = (w.d.order.clone(), w.d.list.clone(), w.d.badge);
                w.d.rebuild_list();
                assert_eq!((w.d.order.clone(), w.d.list.clone(), w.d.badge), expected);
            }
        }
    }
}
#[test]
fn new_chats_above_sidebar_viewport_keep_visible_peer_and_pixel_offset() {
    let mut w = Window::new();
    let h = f64::from(w.p.row_height);
    w.d.sidebar_scroll.jump(6. * h + 13.);
    let current = w.d.list[6];
    let later = w.d.list[15];
    let now = chrono::Utc::now().timestamp() + 5;
    w.d.event(
        Wire::New(Box::new(Message {
            chat: later,
            id: 222222,
            time: now,
            ..Default::default()
        })),
        &w.ctx,
        &w.p,
    );
    assert_eq!(w.d.list[7], current);
    assert_eq!(w.d.sidebar_scroll.offset(), 7. * h + 13.);
    let row = Chat {
        id: 771991,
        time: now + 1,
        unread: 4,
        ..Default::default()
    }
    .indexed();
    w.d.event(Wire::Dialogs(vec![row.clone(), row]), &w.ctx, &w.p);
    assert_eq!(w.d.list[8], current);
    assert_eq!(w.d.sidebar_scroll.offset(), 8. * h + 13.);
    assert_eq!(w.d.order.iter().filter(|&&v| v == 771991).count(), 1);
    assert!(!w.d.list_dirty);
    w.d.sidebar_scroll.jump(0.);
    w.d.event(
        Wire::New(Box::new(Message {
            chat: 103,
            id: 325679,
            time: now + 10,
            ..Default::default()
        })),
        &w.ctx,
        &w.p,
    );
    assert_eq!(w.d.sidebar_scroll.offset(), 0.);
    assert_eq!(w.d.list[2], 103);
}

#[test]
fn inbox_sync_counts_partial_reads_and_keeps_threads_independent() {
    let mut w = Window::new();
    let c = w.d.active.unwrap();
    let mut read = |max_id, count| {
        w.d.event(
            Wire::Read {
                chat: c,
                through: max_id,
                outgoing: false,
                remaining: Some(count),
            },
            &w.ctx,
            &w.p,
        );
    };
    read(542, 3);
    read(541, 20);
    assert_eq!(w.d.chats[&c].unread, 3);
    w.d.event(
        Wire::ReadTopic {
            chat: c,
            top: 101,
            through: 567,
        },
        &w.ctx,
        &w.p,
    );
    assert_eq!(w.d.chats[&c].read_in, 542);
    let original = w.d.unread();
    w.d.event(Wire::ArchiveChanges(vec![(c, true)]), &w.ctx, &w.p);
    assert!(!w.d.list.contains(&c));
    assert_eq!(w.d.unread(), original - 3);
    w.d.event(Wire::ArchiveChanges(vec![(c, false)]), &w.ctx, &w.p);
    assert!(w.d.list.contains(&c));
    assert_eq!(w.d.unread(), original);
    w.d.event(
        Wire::StateChanged(c, DialogAction::MarkUnread(true)),
        &w.ctx,
        &w.p,
    );
    assert_eq!(w.d.chats[&c].unread, 3);
}

#[test]
fn notification_mute_overrides_expire_and_restore_badge_with_inherited_defaults() {
    let mut w = Window::new();
    let chat = 102;
    let badge = w.d.unread();
    let count = w.d.chats[&chat].unread;
    let now = chrono::Utc::now().timestamp();
    w.d.set_notification_rule(
        Some(chat),
        Kind::User,
        NotifyRule {
            until: Some((now + 600) as i32),
            ..Default::default()
        },
        &w.ctx,
    );
    assert!(w.d.chats[&chat].muted);
    assert_eq!(w.d.unread(), badge - count);
    w.d.mute_tick(&w.ctx, now + 601);
    assert!(!w.d.chats[&chat].muted);
    assert_eq!(w.d.unread(), badge);
    w.d.set_notification_rule(
        None,
        Kind::User,
        NotifyRule {
            until: Some(i32::MAX),
            ..Default::default()
        },
        &w.ctx,
    );
    assert!(w.d.chats[&101].muted);
    w.d.set_notification_rule(
        Some(101),
        Kind::User,
        NotifyRule {
            until: Some(0),
            ..Default::default()
        },
        &w.ctx,
    );
    assert!(!w.d.chats[&101].muted);
    assert!(!w.d.chats[&-201].muted);
}

#[test]
fn editor_applies_shortcuts_undo_and_preserves_user_formatting_when_sending() {
    let mut w = Window::new();
    let chat = w.d.active.unwrap();
    let cmd = Mods::CTRL | Mods::COMMAND;
    w.click(pos2(682., 772.));
    w.frame(vec![E::Text("До 🏞️ озера".into())]);
    w.key(Key::A, cmd);
    w.frame(vec![]);
    assert_eq!(w.d.editor.range, Some(0..w.d.draft.text.len()));
    w.key(Key::B, cmd);
    assert!(
        w.d.draft
            .styled(&(0..w.d.draft.text.len()), &EntityType::Bold)
    );
    w.key(Key::U, cmd);
    assert_eq!(w.d.draft.entities.len(), 2);
    w.key(Key::Z, cmd);
    assert_eq!(w.d.draft.entities.len(), 1);
    w.key(Key::Z, cmd | Mods::SHIFT);
    assert_eq!(w.d.draft.entities.len(), 2);
    w.key(Key::Enter, Mods::NONE);
    assert_eq!(w.d.histories[&chat].latest().unwrap().entities.len(), 2);
    w.key(Key::Z, cmd);
    assert!(w.d.draft.text.is_empty());
}
#[test]
fn editor_links_and_undo_history_stay_inside_one_chat() {
    let mut w = Window::new();
    let chat = w.d.active.unwrap();
    let cmd = Mods::CTRL | Mods::COMMAND;
    w.click(pos2(682., 772.));
    w.frame(vec![E::Text("Мой парк".into())]);
    w.key(Key::A, cmd);
    w.key(Key::K, cmd);
    assert!(matches!(w.d.sheet, Sheet::DraftLink));
    w.frame(vec![E::Text("https://example.org/park".into())]);
    w.key(Key::Enter, Mods::NONE);
    assert!(matches!(w.d.sheet, Sheet::None));
    w.frame(vec![]);
    assert!(
        matches!(w.d.draft.entities.first(),Some(Entity{kind:EntityType::Link(url),..}) if url=="https://example.org/park")
    );
    w.d.select(103);
    w.frame(vec![]);
    w.key(Key::Z, cmd);
    assert!(w.d.draft.empty());
    assert!(w.d.draft.entities.is_empty());
    w.d.select(chat);
    w.frame(vec![]);
    assert_eq!(w.d.draft.entities.len(), 1);
}
#[test]
fn editor_toolbar_click_preserves_selection_for_second_format() {
    let mut w = Window::new();
    w.click(pos2(682., 772.));
    w.frame(vec![E::Text("Фрагмент".into())]);
    w.key(Key::A, Mods::CTRL | Mods::COMMAND);
    w.frame(vec![]);
    assert!(w.d.editor.show(&w.d.draft, &w.p));
    w.click(pos2(449., 728.));
    assert_eq!(w.d.draft.entities.len(), 1);
    w.click(pos2(484., 728.));
    assert_eq!(w.d.draft.entities.len(), 2);
}

#[test]
fn photo_gallery_excludes_spoilers_and_removes_deleted_photos() {
    let mut w = Window::new();
    let h = w.d.histories.get_mut(&101).unwrap();
    for id in 535..=538 {
        h.update(id, |m| {
            m.media.kind = MediaKind::Photo;
            m.media.spoiler = id == 535;
            m.media.expiring = id == 536;
        });
    }
    w.d.begin_gallery(101, 534, &w.p);
    assert_eq!(w.d.gallery.state().1, 3);
    w.key(Key::ArrowRight, Mods::NONE);
    assert!(matches!(w.d.sheet, Sheet::Photo(101, 537)));
    w.key(Key::ArrowLeft, Mods::NONE);
    assert!(matches!(w.d.sheet, Sheet::Photo(101, 534)));
    w.d.event(Wire::Deleted(Some(101), vec![537]), &w.ctx, &w.p);
    w.key(Key::ArrowRight, Mods::NONE);
    assert!(matches!(w.d.sheet, Sheet::Photo(101, 538)));
    w.d.event(Wire::Deleted(Some(101), vec![534]), &w.ctx, &w.p);
    assert_eq!(w.d.gallery.state(), (0, 1, 0, 0));
    w.d.event(Wire::Deleted(Some(101), vec![538]), &w.ctx, &w.p);
    w.frame(vec![]);
    assert!(!w.d.sheet.open());
    assert!(!w.d.gallery.active());
}

#[test]
fn portrait_gallery_bounds_full_images_and_discards_obsolete_pages() {
    let mut w = Window::new();
    w.d.open_portraits(101);
    for _ in 0..4 {
        w.frame(vec![]);
    }
    assert_eq!(w.d.gallery.state().0, 0);
    assert_eq!(w.d.gallery.state().2, 1);
    assert!(w.d.gallery.state().3 >= 3);
    for i in 1..=3 {
        w.key(Key::ArrowRight, Mods::NONE);
        assert_eq!(w.d.gallery.state().0, i);
        assert_eq!(w.d.gallery.state().2, (i + 1).min(3));
    }
    w.key(Key::ArrowLeft, Mods::NONE);
    assert_eq!(w.d.gallery.state().0, 2);
    w.key(Key::Escape, Mods::NONE);
    assert!(!w.d.gallery.active());
    w.d.open_portraits(101);
    let ticket = w.d.next_ticket;
    w.d.clear_gallery();
    w.d.sheet = Sheet::None;
    let req = Request::Portraits {
        chat: 101,
        offset: 0,
    };
    let result = w.d.simulate(&req);
    w.d.portrait_result(&req, ticket, result, &w.ctx, &w.p);
    assert!(!w.d.gallery.active());
}

#[test]
fn album_tiles_handle_clicks_and_hidden_media_independently() {
    let mut w = Window::new();
    let options = Options::parse(["--demo".into(), "--scene".into(), "mosaic".into()].into_iter());
    w.size = vec2(1090., 750.);
    w.d.initial_scene(&options, &mut w.p);
    for _ in 0..5 {
        w.frame(vec![]);
    }
    w.click(pos2(520., 538.));
    assert!(w.d.viewport.revealed.contains(&538));
    assert!(!w.d.viewport.revealed.contains(&535));
    assert!(!w.d.sheet.open());
    w.click(pos2(753., 411.));
    assert!(matches!(w.d.sheet, Sheet::Photo(101, 537)));
    w.key(Key::ArrowRight, Mods::NONE);
    assert!(matches!(w.d.sheet, Sheet::Photo(101, 538)));
    w.key(Key::Escape, Mods::NONE);
    assert!(!w.d.gallery.active());
}

#[test]
fn story_strip_opens_and_pauses_then_stops_before_next_author() {
    let mut w = Window::new();
    w.size = vec2(1030., 720.);
    w.d.sample_feed("stories");
    w.frame(vec![]);
    w.click(pos2(128., 187.));
    assert_eq!(w.d.stories.active(), Some((1, false, true, false)));
    w.key(Key::Space, Mods::NONE);
    assert_eq!(w.d.stories.active(), Some((1, true, true, false)));
    w.key(Key::ArrowRight, Mods::NONE);
    assert_eq!(w.d.stories.active().unwrap().0, 2);
    w.key(Key::ArrowRight, Mods::NONE);
    assert_eq!(w.d.stories.active(), Some((3, false, true, true)));
    w.key(Key::ArrowRight, Mods::NONE);
    assert!(w.d.stories.active().is_none());
    assert!(!w.d.sheet.open());
}

#[test]
fn small_story_editor_requires_final_confirmation() {
    let mut w = Window::new();
    w.size = vec2(449., 710.);
    w.d.new_story_editor();
    w.d.demo_story_editor(&w.ctx, false);
    for _ in 0..4 {
        w.frame(vec![]);
    }
    w.click(pos2(251., 635.));
    assert!(matches!(w.d.sheet, Sheet::StoryCreate));
    w.click(pos2(81., 635.));
    assert!(matches!(w.d.sheet, Sheet::StoryCreate));
    w.click(pos2(244., 635.));
    assert!(matches!(w.d.sheet, Sheet::StoryCreate));
    w.click(pos2(301., 635.));
    assert!(!w.d.sheet.open());
}

#[test]
fn join_request_buttons_preview_and_confirm_then_return_to_the_same_group() {
    let mut w = Window::new();
    w.size = vec2(690., 750.);
    w.d.open_access(-201, true);
    for _ in 0..4 {
        w.frame(vec![]);
    }
    assert_eq!(w.d.access.state(), Some((3, 0, false)));
    w.click(pos2(263., 308.));
    assert_eq!(w.d.access.state(), Some((3, 0, true)));
    w.click(pos2(465., 653.));
    assert_eq!(w.d.access.state(), Some((3, 0, true)));
    w.click(pos2(465., 653.));
    assert_eq!(w.d.access.state(), Some((2, 0, false)));
    w.click(pos2(344., 153.));
    assert_eq!(w.d.access.state(), Some((0, 3, false)));
    w.click(pos2(287., 322.));
    assert_eq!(w.d.access.state(), Some((0, 3, true)));
    w.p.streamer = true;
    w.frame(vec![]);
    assert!(w.d.access.state().is_none());
    assert!(!w.d.sheet.open());
}

#[test]
fn unread_marker_and_receipts_stop_at_the_visible_incoming_message() {
    let mut w = Window::new();
    let id = w.d.active.unwrap();
    let c = w.d.chats.get_mut(&id).unwrap();
    c.last_id = 540;
    c.unread = 171;
    c.read_in = 200;
    w.d.viewport = Viewport::default();
    w.d.viewport.start_unread = true;
    w.d.viewport.to_end = true;
    w.frame(vec![]);
    assert_eq!(w.d.viewport.marker, Some(201));
    let (peer, through, _) = w.d.update_read.unwrap();
    assert_eq!(peer, id);
    assert!((201..230).contains(&through));
    let count = w.d.histories[&id]
        .after(200)
        .take_while(|m| m.id <= through)
        .filter(|m| !m.outgoing)
        .count() as u32;
    w.d.event(
        Wire::Read {
            chat: id,
            through,
            outgoing: false,
            remaining: None,
        },
        &w.ctx,
        &w.p,
    );
    assert_eq!(w.d.chats[&id].unread, 171 - count);
    w.d.event(
        Wire::Read {
            chat: id,
            through,
            outgoing: false,
            remaining: Some(27),
        },
        &w.ctx,
        &w.p,
    );
    assert_eq!(w.d.chats[&id].unread, 27);
    w.d.event(Wire::Deleted(Some(id), vec![201]), &w.ctx, &w.p);
    assert_eq!(w.d.viewport.marker, None);
}

#[test]
fn unread_window_ignores_stale_deleted_expired_and_outgoing() {
    use crate::telegram::Origin;
    let mut w = Window::new();
    let chat = w.d.active.unwrap();
    let c = w.d.chats.get_mut(&chat).unwrap();
    c.last_id = 540;
    c.unread = 150;
    c.read_in = 5;
    let h = w.d.histories.get_mut(&chat).unwrap();
    *h = History::default();
    h.page(
        (500..=540)
            .map(|id| Message {
                chat,
                id,
                ..Default::default()
            })
            .collect(),
        false,
        0,
    );
    h.remove(&[6]);
    let point = Origin::Unread(5);
    w.d.viewport.locating = Some((888, point));
    w.frame(vec![]);
    assert!(w.d.update_read.is_none());
    w.d.location_ready(chat, point, 887, Err("stale".into()), &w.ctx, &w.p);
    assert_eq!(w.d.viewport.locating, Some((888, point)));
    w.d.location_ready(chat, point, 888, Err("offline".into()), &w.ctx, &w.p);
    w.frame(vec![]);
    assert!(w.d.update_read.is_none());
    assert_eq!(w.d.viewport.retry, Some(point));
    w.d.viewport.retry = None;
    w.d.viewport.locating = Some((889, point));
    let messages = (1..=69)
        .map(|id| Message {
            chat,
            id,
            outgoing: id == 7,
            expires: (id == 8).then_some(1),
            ..Default::default()
        })
        .collect();
    w.d.location_ready(
        chat,
        point,
        889,
        Ok(Reply::Around {
            messages,
            older_end: true,
            newer_end: false,
        }),
        &w.ctx,
        &w.p,
    );
    assert_eq!(w.d.viewport.jump, Some(9));
    w.frame(vec![]);
    assert_eq!(w.d.viewport.marker, Some(9));
    assert_eq!(w.d.histories[&chat].lookback.as_ref().unwrap().anchor, 9);
    assert!(
        w.d.update_read
            .is_some_and(|(_, through, _)| (9..50).contains(&through))
    );
    w.d.latest(chat);
    assert!(w.d.histories[&chat].lookback.is_none());
}

#[test]
fn calendar_ctrl_g_selects_a_month_and_jumps_to_next_available_day() {
    let mut w = Window::new();
    let chat = w.d.active.unwrap();
    w.size = vec2(432., 512.);
    w.key(Key::G, Mods::CTRL | Mods::COMMAND);
    assert!(matches!(w.d.sheet,Sheet::Calendar(c)if c==chat));
    w.key(Key::PageUp, Mods::NONE);
    w.key(Key::Enter, Mods::NONE);
    assert!(matches!(w.d.sheet, Sheet::None));
    assert!(w.d.viewport.locating.is_none());
    assert!(w.d.viewport.scroll.offset() < 1.);
    assert!(w.d.notice.is_some());
    w.key(Key::G, Mods::CTRL | Mods::COMMAND);
    w.key(Key::Escape, Mods::NONE);
    assert!(!w.d.sheet.open());
    assert_eq!(w.d.active, Some(chat));
}

#[test]
fn find_pages_and_f3_roundtrip_without_leaving_compact_screen() {
    let mut w = Window::new();
    let chat = w.d.active.unwrap();
    let sender = w.d.histories[&chat][0].sender;
    w.size = vec2(416., 556.);
    w.key(Key::F, Mods::CTRL | Mods::COMMAND);
    w.d.find.from = Some(sender);
    w.d.perform_find(false);
    w.frame(vec![]);
    assert_eq!(w.d.find.results.len(), 60);
    let first = w.d.find.results[0].id;
    let last = w.d.find.results[59].id;
    w.key(Key::F3, Mods::NONE);
    assert_eq!(w.d.find.chosen, Some(first));
    assert_eq!(w.d.side, Side::None);
    w.key(Key::Escape, Mods::NONE);
    assert_eq!(w.d.side, Side::Search);
    w.d.find.chosen = Some(last);
    w.key(Key::F3, Mods::NONE);
    assert_eq!(w.d.find.results.len(), 120);
    assert!(w.d.find.chosen.is_some_and(|id| id < last));
    assert!(w.d.find.results.windows(2).all(|v| v[0].id > v[1].id));
    w.key(Key::F3, Mods::SHIFT);
    assert_eq!(w.d.find.chosen, Some(last));
    w.key(Key::Escape, Mods::NONE);
    assert_eq!(w.d.side, Side::Search);
    w.d.find.kind = Some(FindKind::Photos);
    w.d.find.query = "вид".into();
    w.d.perform_find(false);
    w.frame(vec![]);
    assert_eq!(w.d.find.results.len(), 1);
    assert_eq!(w.d.find.results[0].id, 534);
}

#[test]
fn search_uses_closed_local_day_cancels_stale_jobs_and_filters_removed_messages() {
    let mut w = Window::new();
    let chat = w.d.active.unwrap();
    w.d.open_side(Side::Search);
    w.d.find.query = "кофе".into();
    w.d.perform_find(false);
    let old = w.d.find.waiting.unwrap();
    let date = chrono::Local::now().date_naive();
    w.d.find.query.clear();
    w.d.find.interval = Some((date, date));
    w.d.perform_find(false);
    assert!(w.d.queue.iter().all(|(id, _)| *id != old));
    let (id, Request::Find(spec)) = w.d.queue.pop_back().unwrap() else {
        panic!()
    };
    let (a, b) = spec.interval;
    assert!(!spec.accepts(12, i64::from(a)));
    assert!(spec.accepts(12, i64::from(a) + 1));
    assert!(spec.accepts(12, i64::from(b) - 1));
    assert!(!spec.accepts(12, i64::from(b)));
    let now = chrono::Utc::now().timestamp();
    let sample = |i| Message {
        chat,
        id: i,
        time: now,
        text: "Test".into(),
        ..Default::default()
    };
    w.d.search_ready(old, spec.clone(), vec![sample(981)], 811, &w.p);
    assert!(w.d.find.results.is_empty());
    w.d.histories.get_mut(&chat).unwrap().remove(&[945]);
    w.d.local.hidden.insert((chat, 944));
    let mut expired = sample(942);
    expired.expires = Some(now - 1);
    w.d.search_ready(
        id,
        spec,
        vec![sample(945), sample(944), sample(943), sample(943), expired],
        941,
        &w.p,
    );
    assert_eq!(w.d.find.results.len(), 1);
    assert_eq!(w.d.find.results[0].id, 943);
    assert_eq!(w.d.find.next, 941);
    w.d.perform_find(true);
    let (id, Request::Find(spec)) = w.d.queue.pop_back().unwrap() else {
        panic!()
    };
    assert_eq!(spec.before, 941);
    w.d.search_ready(id, spec, vec![sample(943)], 941, &w.p);
    assert_eq!(w.d.find.next, 0);
    assert_eq!(w.d.find.results.len(), 1);
}

#[test]
fn edits_racing_a_page_only_replace_loaded_rows_and_do_not_bypass_deletions() {
    let mut w = Window::new();
    let chat = w.d.active.unwrap();
    let mut h = History::default();
    let item = |id| Message {
        chat,
        id,
        text: format!("old {id}"),
        ..Default::default()
    };
    let edit = |id| {
        Wire::Edited(Box::new(Message {
            text: format!("edit {id}"),
            edit_time: Some(911),
            ..item(id)
        }))
    };
    h.page((400..=540).map(item).collect(), false, 0);
    h.pin = Some(item(19));
    h.show_around(86, (75..=100).map(item).collect(), false, false, 0);
    w.d.histories.insert(chat, h);
    w.d.pending
        .insert(700, Request::History { chat, before: 400 });
    w.d.pending.insert(
        701,
        Request::InWindow {
            chat,
            anchor: 86,
            offset: 75,
            newer: false,
        },
    );
    for id in [19, 32, 79, 100, 150, 375, 377, 391, 491] {
        w.d.event(edit(id), &w.ctx, &w.p);
    }
    let h = &w.d.histories[&chat];
    assert_eq!(h.len(), 141);
    assert_eq!(h.cursor, 400);
    assert_eq!(h.visible().len(), 26);
    assert_eq!(h.pin.as_ref().unwrap().text, "edit 19");
    assert_eq!(h.get(79).unwrap().text, "edit 79");
    assert_eq!(h.get(491).unwrap().text, "edit 491");
    w.d.event(Wire::Deleted(None, vec![45, 377]), &w.ctx, &w.p);
    w.d.event(edit(377), &w.ctx, &w.p);
    let reply = |t, ids: std::ops::Range<i32>| {
        Wire::Reply(
            t,
            Ok(Reply::History {
                messages: ids.map(item).collect(),
                end: false,
            }),
        )
    };
    w.d.event(reply(701, 30..75), &w.ctx, &w.p);
    w.d.event(reply(700, 350..400), &w.ctx, &w.p);
    let h = &w.d.histories[&chat];
    assert_eq!(h.first().unwrap().id, 350);
    assert_eq!(h.visible().first().unwrap().id, 30);
    assert!(h.get(45).is_none() && h.get(377).is_none() && h.get(150).is_none());
    assert_eq!(h.get(32).unwrap().text, "edit 32");
    assert_eq!(h.get(375).unwrap().text, "edit 375");
    assert_eq!(h.get(391).unwrap().text, "edit 391");
    assert_eq!(h.get(392).unwrap().text, "old 392");
}

#[test]
fn search_edits_propagate_and_expire_without_cached_preview() {
    let mut w = Window::new();
    let chat = w.d.active.unwrap();
    w.d.open_side(Side::Search);
    w.d.find.query = "погода".into();
    w.d.perform_find(false);
    w.frame(vec![]);
    w.frame(vec![]);
    let mut m = w.d.find.results[0].clone();
    assert!(w.d.find.snippets.contains_key(&m.id));
    m.text = "Погода изменилась".into();
    m.edit_time = Some(m.time + 25);
    w.d.event(Wire::Edited(Box::new(m.clone())), &w.ctx, &w.p);
    assert!(!w.d.find.snippets.contains_key(&m.id));
    assert_eq!(&w.d.find.results[0].text, "Погода изменилась");
    w.frame(vec![]);
    assert!(w.d.find.snippets.contains_key(&m.id));
    w.d.event(Wire::Deleted(Some(chat), vec![m.id]), &w.ctx, &w.p);
    assert!(!w.d.find.snippets.contains_key(&m.id));
    assert!(!w.d.find.results.iter().any(|v| v.id == m.id));
}

#[test]
fn navigation_remembers_pixel_offsets_through_new_messages_and_nested_replies() {
    let mut w = Window::new();
    let chat = w.d.active.unwrap();
    w.d.viewport.scroll.jump(17_500.375);
    w.frame(vec![]);
    let start = w.d.viewport.top_visible().unwrap();
    w.d.follow_message(chat, 165);
    w.frame(vec![]);
    let middle = w.d.viewport.top_visible().unwrap();
    w.d.follow_message(chat, 35);
    w.frame(vec![]);
    let end = w.d.viewport.top_visible().unwrap();
    assert!(end.0 < middle.0 && middle.0 < start.0);
    w.d.event(
        Wire::New(Box::new(Message {
            chat,
            id: 541,
            time: chrono::Utc::now().timestamp(),
            ..Default::default()
        })),
        &w.ctx,
        &w.p,
    );
    w.key(Key::ArrowLeft, Mods::ALT);
    assert_eq!(w.d.viewport.top_visible(), Some(middle));
    w.key(Key::Escape, Mods::NONE);
    assert_eq!(w.d.viewport.top_visible(), Some(start));
    assert!(!w.d.travel.can_back());
    w.key(Key::ArrowRight, Mods::ALT);
    assert_eq!(w.d.viewport.top_visible(), Some(middle));
    w.key(Key::ArrowRight, Mods::ALT);
    assert_eq!(w.d.viewport.top_visible(), Some(end));
    w.d.select(103);
    assert!(!w.d.travel.can_back());
    w.key(Key::ArrowLeft, Mods::ALT);
    assert_eq!(w.d.active, Some(103));
}

#[test]
fn cancelling_deep_jump_suppresses_late_reply_and_restores_reader() {
    let mut w = Window::new();
    let chat = w.d.active.unwrap();
    let h = w.d.histories.get_mut(&chat).unwrap();
    *h = History::default();
    h.page(
        (490..=540)
            .map(|id| Message {
                chat,
                id,
                ..Default::default()
            })
            .collect(),
        false,
        0,
    );
    w.d.viewport = Viewport::default();
    w.d.viewport.to_end = true;
    w.frame(vec![]);
    let orig = w.d.viewport.top_visible();
    w.d.follow_message(chat, 210);
    let (ticket, req) = w.d.queue.pop_back().unwrap();
    w.d.pending.insert(ticket, req);
    w.d.move_in_history(false);
    assert!(w.d.travel.pending.is_none() && !w.d.pending.contains_key(&ticket));
    w.d.event(
        Wire::Reply(
            ticket,
            Ok(Reply::Around {
                messages: vec![Message {
                    chat,
                    id: 210,
                    ..Default::default()
                }],
                older_end: true,
                newer_end: true,
            }),
        ),
        &w.ctx,
        &w.p,
    );
    w.frame(vec![]);
    assert!(w.d.histories[&chat].lookback.is_none());
    assert_eq!(w.d.viewport.top_visible(), orig);
}

#[test]
fn shift_selection_expands_shrinks_and_respects_hidden_and_service_rows() {
    let mut w = Window::new();
    let chat = w.d.active.unwrap();
    w.d.local.hidden.insert((chat, 332));
    w.d.histories
        .get_mut(&chat)
        .unwrap()
        .update(334, |m| m.service = true);
    for (id, shift) in [(318, false), (330, false), (335, true)] {
        w.d.select_message(chat, id, shift, &w.p);
    }
    assert_eq!(w.d.selected, HashSet::from([318, 330, 331, 333, 335]));
    w.d.select_message(chat, 332, true, &w.p);
    assert_eq!(w.d.selected.len(), 5);
    w.d.select_message(chat, 329, true, &w.p);
    assert_eq!(w.d.selected, HashSet::from([318, 329, 330]));
    w.d.select_message(chat, 500, true, &w.p);
    assert_eq!(w.d.selected, HashSet::from([318, 329, 330]));
    w.d.event(Wire::Deleted(Some(chat), vec![318]), &w.ctx, &w.p);
    w.d.select_message(chat, 327, true, &w.p);
    assert_eq!(w.d.selected, HashSet::from([327, 328, 329, 330]));
    w.frame(vec![]);
    w.key(Key::Delete, Mods::NONE);
    assert!(matches!(&w.d.sheet,Sheet::Confirm(Confirm::Delete(_,ids)) if ids==&[327,328,329,330]));
    w.key(Key::Escape, Mods::NONE);
    assert!(w.d.histories[&chat].get(328).is_some());
    w.frame(vec![E::Copy]);
    assert!(w.d.selected.is_empty());
}

#[test]
fn appearance_room_changes_only_after_apply_and_can_inherit_again() {
    let mut w = Window::new();
    let chat = w.d.active.unwrap();
    let global = w.p.style();
    let custom = ChatStyle {
        palette: Palette::Iris,
        accent: 1,
        background: Background::Mountains,
        strength: 74,
        ..Default::default()
    };
    w.d.style_room(chat, &w.p);
    w.d.studio.room = custom;
    w.key(Key::Escape, Mods::NONE);
    assert!(!w.d.local.styles.contains_key(&chat));
    w.d.style_room(chat, &w.p);
    w.d.studio.room = custom;
    w.frame(vec![]);
    w.click(pos2(766., 710.));
    assert_eq!(w.d.local.styles.get(&chat), Some(&custom));
    assert_eq!(w.p.style(), global);
    let local: Local = serde_json::from_slice(&serde_json::to_vec(&w.d.local).unwrap()).unwrap();
    assert_eq!(local.styles.get(&chat), Some(&custom));
    w.d.style_room(chat, &w.p);
    w.frame(vec![]);
    w.click(pos2(461., 710.));
    assert!(!w.d.local.styles.contains_key(&chat));
}

#[test]
fn wallpaper_preview_cancel_blur_and_remove_do_not_touch_the_network() {
    let mut w = Window::new();
    let start = w.p.style();
    let requests = w.d.next_ticket;
    w.d.demo_background(&w.ctx, true, &mut w.p);
    w.frame(vec![]);
    w.click(pos2(454., 678.));
    assert_eq!(w.p.style(), start);
    assert!(!w.d.studio.photos.available());
    w.d.demo_background(&w.ctx, true, &mut w.p);
    w.frame(vec![]);
    w.click(pos2(834., 527.));
    w.click(pos2(755., 678.));
    assert!(w.d.studio.photos.available());
    assert_eq!(w.p.background, Background::Photo);
    assert!(w.p.blur_photo);
    let chat = w.d.active.unwrap();
    w.d.local.styles.insert(chat, w.p.style());
    w.d.clear_wallpaper(&mut w.p);
    assert_eq!(w.p.background, Background::Soft);
    assert_eq!(w.d.local.styles[&chat].background, Background::Soft);
    assert!(!w.d.studio.photos.available());
    assert_eq!(w.d.next_ticket, requests);
}

#[test]
fn recovery_skips_read_receipts_and_keeps_the_previous_anchor() {
    let mut w = Window::new();
    let chat = w.d.active.unwrap();
    let c = w.d.chats.get_mut(&chat).unwrap();
    c.read_in = 50;
    c.last_id = 540;
    c.unread = 260;
    w.d.viewport.scroll.jump(8512.);
    w.frame(vec![]);
    let at = w.d.viewport.top_visible();
    w.d.event(Wire::Connected(false), &w.ctx, &w.p);
    assert!(w.d.update_read.is_none());
    w.d.event(
        Wire::New(Box::new(Message {
            chat,
            id: 585,
            ..Default::default()
        })),
        &w.ctx,
        &w.p,
    );
    w.d.event(Wire::Connected(true), &w.ctx, &w.p);
    w.frame(vec![]);
    assert!(w.d.update_read.is_none());
    let h = w.d.histories.get_mut(&chat).unwrap();
    let r = h.recovery.as_mut().unwrap();
    assert_eq!(r.after, 540);
    r.waiting = Some(204);
    w.d.pending
        .insert(204, Request::CatchUp { chat, after: 540 });
    w.d.event(
        Wire::Reply(
            204,
            Ok(Reply::History {
                messages: (541..=585)
                    .map(|id| Message {
                        chat,
                        id,
                        ..Default::default()
                    })
                    .collect(),
                end: true,
            }),
        ),
        &w.ctx,
        &w.p,
    );
    w.frame(vec![]);
    assert_eq!(w.d.viewport.top_visible(), at);
    assert!(w.d.update_read.is_some());
    assert_eq!(w.d.histories[&chat].len(), 585);
}

#[test]
fn hints_choose_with_keyboard_and_do_not_send() {
    let mut w = Window::new();
    w.d.select(-201);
    w.frame(vec![]);
    let n = w.d.histories[&-201].len();
    w.frame(vec![E::Text("🚲 В субботу с @али".into())]);
    w.frame(vec![]);
    w.key(Key::Tab, Mods::NONE);
    assert_eq!(w.d.draft.text, "🚲 В субботу с @alice_s ");
    w.key(Key::Z, Mods::COMMAND);
    assert_eq!(w.d.draft.text, "🚲 В субботу с @али");
    w.key(Key::ArrowDown, Mods::NONE);
    w.key(Key::Enter, Mods::NONE);
    assert_eq!(w.d.draft.text, "🚲 В субботу с @a_chernova ");
    assert_eq!(n, w.d.histories[&-201].len());
    w.frame(vec![E::Text(":ог".into())]);
    w.key(Key::Enter, Mods::NONE);
    assert_eq!(w.d.draft.text, "🚲 В субботу с @a_chernova 🔥 ");
}
#[test]
fn hints_mention_by_id_and_undo() {
    let mut w = Window::new();
    w.d.select(-201);
    w.frame(vec![]);
    w.d.members.push(Chat {
        id: 1229,
        title: "Влада Николаева".into(),
        ..Default::default()
    });
    w.frame(vec![E::Text("🎟 @Влад".into())]);
    w.frame(vec![]);
    w.key(Key::Enter, Mods::NONE);
    assert_eq!(w.d.draft.text, "🎟 Влада Николаева ");
    let tag = &w.d.draft.entities[0];
    assert_eq!(tag.kind, EntityType::Mention(1229));
    assert_eq!(&w.d.draft.text[tag.start..tag.end], "Влада Николаева");
    w.key(Key::Z, Mods::COMMAND);
    assert_eq!(w.d.draft.text, "🎟 @Влад");
    assert!(w.d.draft.entities.is_empty());
    w.key(Key::Escape, Mods::NONE);
    assert_eq!(w.d.active, Some(-201));
    assert_eq!(w.d.draft.text, "🎟 @Влад");
}
#[test]
fn hints_bot_menu_and_escape() {
    let mut w = Window::new();
    w.d.select(109);
    w.frame(vec![]);
    let n = w.d.histories[&109].len();
    w.frame(vec![E::Text("/".into())]);
    w.frame(vec![]);
    w.frame(vec![]);
    w.key(Key::ArrowDown, Mods::NONE);
    w.key(Key::Enter, Mods::NONE);
    assert_eq!(w.d.draft.text, "/events ");
    assert_eq!(n, w.d.histories[&109].len());
    w.key(Key::Z, Mods::COMMAND);
    w.key(Key::Escape, Mods::NONE);
    assert_eq!(w.d.active, Some(109));
    assert_eq!(w.d.draft.text, "/");
    w.key(Key::Enter, Mods::SHIFT);
    assert_eq!(w.d.draft.text, "/\n");
}

#[test]
fn hints_mouse_focus_hashtag_filters_and_streamer() {
    let mut w = Window::new();
    w.d.select(109);
    w.frame(vec![]);
    w.frame(vec![E::Text("/".into())]);
    w.frame(vec![]);
    w.frame(vec![]);
    w.click(pos2(550., 563.));
    assert_eq!(w.d.draft.text, "/events ");
    w.frame(vec![E::Text("now".into())]);
    assert_eq!(w.d.draft.text, "/events now");
    w.d.select(101);
    w.frame(vec![]);
    let h = w.d.histories.get_mut(&101).unwrap();
    for (id, text) in [
        (700, "#привет"),
        (701, "#плёнка"),
        (702, "#прятки"),
        (703, "#погода"),
        (704, "#пока"),
    ] {
        h.upsert(Message {
            chat: 101,
            id,
            sender: 101,
            text: text.into(),
            time: 2_000_000_000 + i64::from(id),
            protected: id == 701,
            expires: (id == 702).then_some(2_100_000_000),
            entities: if id == 703 {
                vec![Entity {
                    start: 0,
                    end: text.len(),
                    kind: EntityType::Spoiler,
                }]
                .into()
            } else {
                vec![].into()
            },
            ..Default::default()
        });
    }
    w.d.local.hidden.insert((101, 704));
    w.frame(vec![E::Text("Напишу #п".into())]);
    w.key(Key::Tab, Mods::NONE);
    assert_eq!(w.d.draft.text, "Напишу #привет ");
    w.p.streamer = true;
    w.frame(vec![E::Text(":ог".into())]);
    w.key(Key::Tab, Mods::NONE);
    assert!(w.d.draft.text.ends_with(":ог"));
}

#[test]
fn outbox_pending_excludes_retry_then_manual_retry_reuses_id() {
    let mut w = Window::new();
    let c = w.d.active.unwrap();
    w.d.draft.text = "Проверка после перебоя".into();
    w.d.send(&w.p);
    let id = w.d.local.outbox[0].ids[0];
    w.d.review_delivery(id);
    assert!(w.d.draft.empty());
    let (ticket, req) = w.d.queue.pop_front().unwrap();
    w.d.pending.insert(ticket, req);
    w.d.forget_delivery(id);
    assert_eq!(w.d.local.outbox.len(), 1);
    w.d.event(
        Wire::Reply(ticket, Err("Неизвестный результат".into())),
        &w.ctx,
        &w.p,
    );
    w.d.draft.text = "Новый черновик".into();
    w.d.review_delivery(id);
    assert_eq!(w.d.draft.text, "Новый черновик");
    assert_eq!(w.d.local.outbox.len(), 1);
    w.d.draft = Draft::default();
    w.d.review_delivery(id);
    assert_eq!(w.d.draft.text, "Проверка после перебоя");
    assert!(w.d.failures.is_empty());
    assert!(w.d.local.outbox.is_empty());
    assert!(
        !w.d.histories[&c]
            .iter()
            .any(|m| m.meta.pending == Some(ticket))
    );
    assert!(
        !w.d.queue
            .iter()
            .any(|(_, r)| matches!(r, Request::Send { .. }))
    );
    w.d.send(&w.p);
    assert_eq!(w.d.local.outbox[0].ids[0], id);
    w.frame(vec![]);
    assert!(w.d.local.outbox.is_empty());
}
#[test]
fn outbox_restores_after_restart_and_preserves_draft_identity() {
    let mut w = Window::new();
    let c = w.d.active.unwrap();
    w.d.draft.text = "Давай в семь".into();
    w.d.send(&w.p);
    let id = w.d.local.outbox[0].ids[0];
    let mut v = Window::new();
    v.d.local = serde_json::from_slice(&serde_json::to_vec(&w.d.local).unwrap()).unwrap();
    v.d.select(102);
    v.d.draft.text = "Чужой чат".into();
    v.d.review_delivery(id);
    assert_eq!(v.d.active, Some(c));
    assert_eq!(v.d.draft.text, "Давай в семь");
    assert_eq!(v.d.local.drafts[&102], "Чужой чат");
    v.d.flush();
    let mut u = Window::new();
    u.d.select(-201);
    u.d.local = serde_json::from_slice(&serde_json::to_vec(&v.d.local).unwrap()).unwrap();
    u.d.select(c);
    assert_eq!(u.d.draft.delivery.as_ref().unwrap().ids[0], id);
    u.d.send(&u.p);
    assert_eq!(u.d.local.outbox[0].ids[0], id);
    u.frame(vec![]);
    assert!(u.d.local.outbox.is_empty());
    assert!(u.d.local.retries.is_empty());
}

#[test]
fn inline_lookup_requires_user_action_and_again_before_send() {
    let mut w = Window::new();
    let n = w.d.histories[&101].len();
    let phrase = "@concerts_demo_bot афиша";
    w.d.draft.text = phrase.into();
    assert!(w.d.has_inline_query());
    w.d.open_inline(101, &w.p);
    assert!(
        !w.d.queue
            .iter()
            .any(|(_, r)| matches!(r, Request::InlineSearch(_)))
    );
    w.d.run_inline(false);
    w.frame(vec![]);
    w.frame(vec![]);
    assert_eq!(w.d.draft.text, phrase);
    w.d.select_inline(0);
    w.frame(vec![]);
    assert_eq!(w.d.histories[&101].len(), n);
    w.d.send_inline(&w.p);
    w.d.send_inline(&w.p);
    let (ticket, req) = w.d.queue.pop_front().unwrap();
    let Request::InlineSend(s) = &req else {
        panic!()
    };
    let id = s.nonce;
    assert!(
        !w.d.queue
            .iter()
            .any(|(_, r)| matches!(r, Request::InlineSend(_)))
    );
    w.d.pending.insert(ticket, req);
    w.d.event(
        Wire::Reply(ticket, Err("тайм-аут".to_string())),
        &w.ctx,
        &w.p,
    );
    assert_eq!(w.d.draft.text, phrase);
    w.d.select_inline(0);
    w.d.send_inline(&w.p);
    assert!(
        w.d.queue
            .iter()
            .any(|(_, r)| matches!(r,Request::InlineSend(s)if s.nonce==id&&s.chat==101))
    );
    w.frame(vec![]);
    assert!(w.d.draft.empty());
    assert!(!w.d.sheet.open());
    assert_eq!(w.d.histories[&101].len(), n + 1);
}

#[test]
fn inline_uses_via_bot_and_keeps_an_unrelated_draft() {
    let mut w = Window::new();
    w.d.select(-201);
    w.frame(vec![]);
    w.d.histories.get_mut(&-201).unwrap().upsert(Message {
        chat: -201,
        sender: 101,
        id: 800,
        meta: crate::model::MessageFields {
            via_bot: Some(109),
            ..Default::default()
        }
        .into(),
        text: "Бот".into(),
        time: chrono::Utc::now().timestamp(),
        ..Default::default()
    });
    w.d.draft.text = "Моё отдельное сообщение".into();
    w.d.inline_button(
        -201,
        800,
        "фестиваль".into(),
        true,
        vec![InlineTarget::Group],
    );
    w.d.run_inline(false);
    assert!(w.d.queue.iter().any(|(_,r)|matches!(r,Request::InlineSearch(q)if q.bot==Some(109)&&q.query=="фестиваль"&&q.chat==-201)));
    w.frame(vec![]);
    w.d.run_inline(true);
    w.frame(vec![]);
    w.d.select_inline(9);
    w.d.draft.reply = Some(800);
    w.d.send_inline(&w.p);
    assert!(
        !w.d.queue
            .iter()
            .any(|(_, r)| matches!(r, Request::InlineSend(_)))
    );
    w.d.draft.unreply();
    w.d.send_inline(&w.p);
    w.frame(vec![]);
    assert_eq!(w.d.draft.text, "Моё отдельное сообщение");
    assert_eq!(
        w.d.histories[&-201].latest().unwrap().meta.via_bot,
        Some(109)
    );
    w.d.inline_button(
        -201,
        800,
        "фестиваль".into(),
        true,
        vec![InlineTarget::User],
    );
    assert!(!matches!(w.d.sheet, Sheet::Inline));
}

#[test]
fn inline_cancel_cancels_read_only_and_late_pages_are_ignored() {
    let mut w = Window::new();
    w.d.draft.text = "@concerts_demo_bot вечер".into();
    w.d.open_inline(101, &w.p);
    w.d.run_inline(false);
    let (ticket, req) = w.d.queue.pop_front().unwrap();
    let page = w.d.simulate(&req);
    w.d.pending.insert(ticket, req);
    w.d.sheet = Sheet::None;
    w.d.clear_inline();
    assert!(!w.d.pending.contains_key(&ticket));
    w.d.event(Wire::Reply(ticket, page), &w.ctx, &w.p);
    assert!(!w.d.sheet.open());
    assert_eq!(w.d.draft.text, "@concerts_demo_bot вечер");
}

#[test]
fn inline_shortcut_and_bot_rename_preserve_explicit_lookup() {
    let mut w = Window::new();
    w.frame(vec![]);
    let mut bot = w.d.chats[&109].clone();
    bot.username = "concerts".into();
    w.d.merge_dialogs(vec![bot.clone()]);
    w.d.draft.text = "@CONCERTS сегодня".into();
    assert!(w.d.has_inline_query());
    bot.username = "tickets".into();
    w.d.merge_dialogs(vec![bot]);
    assert!(!w.d.has_inline_query());
    w.d.draft.text = "@tickets завтра".into();
    assert!(w.d.has_inline_query());
    w.key(Key::Space, Mods::COMMAND);
    assert!(matches!(w.d.sheet, Sheet::Inline));
    assert_eq!(w.d.draft.text, "@tickets завтра");
    assert!(
        w.d.queue
            .iter()
            .all(|(_, req)| !matches!(req, Request::InlineSearch(_) | Request::InlineSend(_)))
    );
}

#[test]
fn alerts_visibility_does_not_acknowledge_unplayed_or_hidden_media() {
    let mut w = Window::new();
    let chat = 101;
    let h = w.d.histories.get_mut(&chat).unwrap();
    for (id, playback) in [(538, true), (539, false), (540, false)] {
        h.update(id, |m| {
            m.attention = Attention {
                mention: true,
                playback,
                ..Default::default()
            };
            m.outgoing = false;
        });
    }
    w.d.chats.get_mut(&chat).unwrap().alerts = AlertCounts::new(3, 0, 0);
    w.p.streamer = true;
    w.frame(vec![]);
    assert!(!w.d.inbox.queued(chat, 539));
    w.p.streamer = false;
    w.d.sheet = Sheet::Shortcuts;
    w.frame(vec![]);
    assert!(!w.d.inbox.queued(chat, 539));
    w.d.sheet = Sheet::None;
    w.frame(vec![]);
    w.frame(vec![]);
    assert!(!w.d.inbox.queued(chat, 538));
    assert!(w.d.inbox.queued(chat, 539) && w.d.inbox.queued(chat, 540));
    w.d.inbox.expedite();
    w.d.content_tick(&w.ctx);
    w.d.content_tick(&w.ctx);
    let mut batch = w.d.queue.iter().filter_map(|(_, r)| {
        if let Request::ReadContents { chat: 101, ids } = r {
            Some(ids)
        } else {
            None
        }
    });
    let ids = batch.next().unwrap();
    assert_eq!(ids.len(), 2);
    assert!(ids.contains(&539) && ids.contains(&540) && batch.next().is_none());
    w.frame(vec![]);
    assert_eq!(w.d.chats[&chat].alerts, AlertCounts::new(1, 0, 0));
    assert!(w.d.histories[&chat].get(538).unwrap().attention.playback);
    w.d.clear_alert_kind(AlertKind::Mention);
    w.frame(vec![]);
    assert!(!w.d.chats[&chat].alerts.any());
    assert!(w.d.histories[&chat].get(538).unwrap().attention.playback);
    w.d.inbox.saw(&w.ctx, chat, 538);
    w.d.inbox.expedite();
    w.frame(vec![]);
    assert!(!w.d.histories[&chat].get(538).unwrap().attention.playback);
}

#[test]
fn alerts_jump_back_and_ignore_late_lookup() {
    let mut w = Window::new();
    let opts = Options::parse(
        ["--demo", "--scene", "alerts"]
            .into_iter()
            .map(str::to_owned),
    );
    w.d.initial_scene(&opts, &mut w.p);
    w.frame(vec![]);
    let start = w.d.viewport.top_visible().unwrap().0;
    assert!(start > 505);
    w.d.go_to_alert(AlertKind::Mention);
    w.frame(vec![]);
    w.frame(vec![]);
    let first = w.d.viewport.top_visible().unwrap().0;
    assert!((459..=480).contains(&first), "{first}");
    w.d.go_to_alert(AlertKind::Mention);
    w.frame(vec![]);
    w.frame(vec![]);
    assert!((363..=386).contains(&w.d.viewport.top_visible().unwrap().0));
    w.d.move_in_history(false);
    w.frame(vec![]);
    assert_eq!(first, w.d.viewport.top_visible().unwrap().0);
    w.d.go_to_alert(AlertKind::Reaction);
    let (ticket, r) = w.d.queue.pop_back().unwrap();
    let result = w.d.simulate(&r);
    w.d.pending.insert(ticket, r);
    w.d.select(-201);
    assert!(!w.d.pending.contains_key(&ticket));
    w.d.event(Wire::Reply(ticket, result), &w.ctx, &w.p);
    assert_eq!(w.d.active, Some(-201));
    assert!(w.d.viewport.jump.is_none());
}

#[test]
fn alerts_failed_batch_retries_and_preserves_new_reactions() {
    let mut w = Window::new();
    w.d.unread_reaction(101, 72, Vec::new(), Some(true), true, false);
    assert_eq!(w.d.chats[&101].alerts.get(AlertKind::Reaction), 1);
    w.d.inbox.saw(&w.ctx, 101, 72);
    w.d.inbox.expedite();
    w.d.content_tick(&w.ctx);
    let (ticket, r) = w.d.queue.pop_back().unwrap();
    w.d.pending.insert(ticket, r);
    w.d.event(Wire::Reply(ticket, Err("тайм-аут".into())), &w.ctx, &w.p);
    w.d.content_tick(&w.ctx);
    assert!(
        !w.d.queue
            .iter()
            .any(|(_, r)| matches!(r, Request::ReadContents { .. }))
    );
    w.d.inbox.expedite();
    w.d.content_tick(&w.ctx);
    let (ticket, r) = w.d.queue.pop_back().unwrap();
    w.d.pending.insert(ticket, r);
    w.d.unread_reaction(101, 72, Vec::new(), Some(true), true, false);
    w.d.event(Wire::Reply(ticket, Ok(Reply::Done)), &w.ctx, &w.p);
    assert_eq!(w.d.chats[&101].alerts.get(AlertKind::Reaction), 1);
    w.d.contents_read(None, &[72]);
    assert!(!w.d.chats[&101].alerts.any());
}

#[test]
fn alerts_thread_window_replaces_only_current_topic_and_leaves_draft() {
    let mut w = Window::new();
    let chat = -201;
    w.d.select(chat);
    w.d.draft.text = "Общее".into();
    let top = 84;
    w.d.show_thread(
        chat,
        None,
        chat,
        crate::telegram::Topic {
            id: top,
            title: "Выставка".into(),
            alerts: AlertCounts::new(1, 0, 0),
            ..Default::default()
        },
    );
    w.frame(vec![]);
    w.d.draft.text = "Про выставку".into();
    w.d.histories
        .get_mut(&chat)
        .unwrap()
        .lookback
        .as_mut()
        .unwrap()
        .history = History::default();
    w.d.go_to_alert(AlertKind::Mention);
    let (ticket, req) = w.d.queue.pop_back().unwrap();
    assert!(matches!(
        req,
        Request::UnreadAlerts {
            target: AlertTarget { top: Some(84), .. },
            ..
        }
    ));
    w.d.pending.insert(ticket, req);
    w.d.event(
        Wire::Reply(
            ticket,
            Ok(Reply::Alerts {
                ids: vec![87],
                total: 1,
            }),
        ),
        &w.ctx,
        &w.p,
    );
    assert!(w.d.queue.iter().any(|(_, r)| matches!(
        r,
        Request::ThreadWindow {
            top: 84,
            id: 87,
            newer: false,
            ..
        }
    )));
    w.frame(vec![]);
    w.frame(vec![]);
    assert_eq!(w.d.threads.current.as_ref().unwrap().top, top);
    assert!(w.d.histories[&chat].lookback.as_ref().unwrap().thread);
    assert!(w.d.histories[&chat].visible().get(87).is_some());
    assert_eq!(w.d.draft.text, "Про выставку");
    w.d.thread_back();
    assert_eq!(w.d.draft.text, "Общее");
}

#[test]
fn quiz_clicks_send_one_answer_and_early_close_needs_confirmation() {
    let mut w = Window::new();
    w.size = vec2(870., 724.);
    w.d.preview_quiz("quiz");
    for _ in 0..3 {
        w.frame(vec![]);
    }
    let Sheet::Vote(chat, id) = w.d.sheet else {
        panic!("missing quiz")
    };
    let current = |d: &Desk| {
        d.histories[&chat]
            .get(id)
            .unwrap()
            .media
            .survey
            .clone()
            .unwrap()
    };
    assert!(!current(&w.d).results_visible());
    w.click(pos2(329., 286.));
    w.click(pos2(440., 630.));
    let p = current(&w.d);
    assert_eq!(p.total, 1);
    assert!(p.choices[1].chosen && p.choices[1].correct);
    assert!(p.results_visible() && !p.can_vote(chrono::Utc::now().timestamp()));
    w.click(pos2(405., 490.));
    assert!(matches!(
        w.d.sheet,
        Sheet::Confirm(Confirm::Poll(_, _, _, PollEdit::Stop))
    ));
    assert!(!current(&w.d).closed);
    w.click(pos2(315., 448.));
    assert!(matches!(w.d.sheet, Sheet::Vote(..)));
    assert!(!current(&w.d).closed);
    w.click(pos2(405., 490.));
    w.click(pos2(549., 448.));
    assert!(current(&w.d).closed);
}
#[test]
fn dynamic_poll_answer_must_belong_to_the_open_poll() {
    let mut w = Window::new();
    w.d.preview_quiz("open-vote");
    let Sheet::Vote(chat, id) = w.d.sheet else {
        panic!("missing poll")
    };
    let get = |d: &Desk| {
        d.histories[&chat]
            .get(id)
            .unwrap()
            .media
            .survey
            .clone()
            .unwrap()
    };
    let n = get(&w.d).id;
    w.d.apply_poll_edit(chat, id, n + 1, PollEdit::Add("Море".into()));
    w.frame(vec![]);
    assert_eq!(get(&w.d).choices.len(), 3);
    w.d.apply_poll_edit(chat, id, n, PollEdit::Add("Море".into()));
    w.frame(vec![]);
    let p = get(&w.d);
    assert_eq!(p.choices.len(), 4);
    let opt = &p.choices[3];
    assert_eq!(opt.added_by, Some(w.d.me));
    w.d.apply_poll_edit(chat, id, n, PollEdit::Remove(opt.key.clone()));
    w.frame(vec![]);
    assert_eq!(get(&w.d).choices.len(), 3);
}

#[test]
fn reaction_palette_search_primary_and_secondary_clicks() {
    let mut w = Window::new();
    w.size = vec2(870., 724.);
    w.d.preview_reactions("reaction-menu", &w.p);
    for _ in 0..3 {
        w.frame(vec![]);
    }
    let chat = w.d.active.unwrap();
    let id = w.d.histories[&chat].last_remote().unwrap().id;
    let fire = pos2(345., 303.);
    w.frame(vec![E::PointerMoved(fire)]);
    for pressed in [true, false] {
        w.frame(vec![E::PointerButton {
            pos: fire,
            pressed,
            button: PointerButton::Secondary,
            modifiers: Mods::NONE,
        }]);
    }
    assert_eq!(w.p.quick_reaction, "🔥");
    assert!(matches!(w.d.sheet, Sheet::Reactions));
    w.click(pos2(385., 221.));
    w.frame(vec![E::Text("Кубок".into())]);
    w.click(pos2(236., 304.));
    assert!(matches!(w.d.sheet, Sheet::None));
    let m = w.d.histories[&chat].get(id).unwrap();
    assert_eq!(
        chosen_reactions(&m.reactions),
        [ReactionKey::from("🔥"), ReactionKey::from("🏆")]
    );
    w.p.streamer = true;
    w.d.open_reactions(chat, id, &w.p);
    assert!(matches!(w.d.sheet, Sheet::None));
}

#[test]
fn custom_emoji_pack_selection_keeps_draft_caret_undo_and_entities() {
    let mut w = Window::new();
    let chat = w.d.active.unwrap();
    let count = w.d.histories[&chat].len();
    let command = Mods::COMMAND | Mods::CTRL;
    w.click(pos2(682., 772.));
    w.frame(vec![E::Text("Да!".into())]);
    w.key(Key::ArrowLeft, Mods::NONE);
    assert_eq!(w.d.editor.caret(&w.d.draft), Some("Да".len()));
    w.d.open_link("https://t.me/addemoji/paperemoji".to_string());
    for _ in 0..4 {
        w.frame(vec![]);
    }
    assert!(w.d.stickers.emojis());
    assert_eq!(w.d.stickers.data.items.len(), 24);
    w.click(pos2(407., 348.));
    assert!(matches!(w.d.sheet, Sheet::None));
    assert_eq!(w.d.draft.text, "Да😊!");
    assert_eq!(w.d.histories[&chat].len(), count);
    let entity = Entity {
        start: 4,
        end: 8,
        kind: EntityType::CustomEmoji(5001),
    };
    assert_eq!(w.d.draft.entities, std::slice::from_ref(&entity));
    w.key(Key::Z, command);
    assert_eq!(w.d.draft.text, "Да!");
    assert!(w.d.draft.entities.is_empty());
    w.key(Key::Z, command | Mods::SHIFT);
    assert_eq!(w.d.draft.text, "Да😊!");
    w.key(Key::Enter, Mods::NONE);
    let m = w.d.histories[&chat].latest().unwrap();
    assert_eq!(&m.text, "Да😊!");
    assert_eq!(m.entities.as_ref(), [entity]);
}
#[test]
fn locked_custom_emoji_and_server_limit_do_not_modify_text() {
    let mut w = Window::new();
    w.size = vec2(870., 724.);
    w.d.open_link("https://t.me/addemoji/paperemoji".to_owned());
    for _ in 0..4 {
        w.frame(vec![]);
    }
    w.click(pos2(581., 434.));
    assert!(matches!(w.d.sheet, Sheet::Stickers));
    assert!(w.d.draft.empty());
    w.d.stickers.data.emoji_limit = Some(0);
    w.click(pos2(223., 304.));
    assert!(w.d.draft.empty());
    assert!(matches!(w.d.sheet, Sheet::Stickers));
    w.d.stickers.data.emoji_limit = Some(1);
    w.click(pos2(223., 304.));
    assert_eq!(w.d.draft.text, "😊");
}

#[test]
fn all_demo_settings_search_targets_are_real() {
    let mut w = Window::new();
    for (page, label) in Desk::settings_catalog() {
        w.d.jump_setting(page, label);
        w.frame(vec![]);
        assert_eq!(w.d.settings_mark(), Some(label));
    }
}

#[test]
fn emoji_style_can_be_found_from_a_narrow_demo_window_without_a_download() {
    use crate::ui::emoji::{Source, source};
    let mut w = Window::new();
    w.size = vec2(420., 560.);
    w.d.settings(SettingsPage::Appearance);
    w.frame(vec![]);
    for term in ["айос", "айфон", "ios", "mac"] {
        w.key(Key::F, Mods::CTRL | Mods::COMMAND);
        w.frame(vec![E::Text(term.into())]);
        w.key(Key::Enter, Mods::NONE);
        for _ in 0..3 {
            w.frame(vec![]);
        }
        assert_eq!(w.d.settings_page, SettingsPage::Chat, "{term}");
        assert_eq!(w.d.settings_mark(), Some("Стиль эмодзи"), "{term}");
        assert!(w.d.settings_scroll.offset() > 400.);
        assert!(w.d.offline());
        assert_eq!(source(&w.ctx), Source::Missing);
    }
}

#[test]
fn settings_lookup_keeps_preferences_on_escape_and_centers_result() {
    let mut w = Window::new();
    w.size = vec2(510., 556.);
    w.d.settings(SettingsPage::Appearance);
    w.frame(vec![]);
    for (n, s) in ["smoothscrall", "двойной щелчок", "плавность"]
        .iter()
        .enumerate()
    {
        w.key(Key::F, Mods::CTRL | Mods::COMMAND);
        w.frame(vec![E::Text((*s).into())]);
        if n == 2 {
            w.key(Key::Escape, Mods::NONE);
            assert!(matches!(w.d.sheet, Sheet::Settings));
            assert_eq!(w.d.settings_page, SettingsPage::Chat);
            assert!(w.d.settings_scroll.offset() > 400.);
        } else {
            w.key(Key::Enter, Mods::NONE);
            assert!(matches!(w.d.sheet, Sheet::Settings));
            if n == 0 {
                assert_eq!(w.d.settings_page, SettingsPage::Motion);
                assert_eq!(w.d.settings_mark(), Some("Smooth Scroll"));
            } else {
                assert_eq!(w.d.settings_page, SettingsPage::Chat);
                assert_eq!(w.d.settings_mark(), Some("Двойной щелчок"));
                assert!(w.d.settings_scroll.offset() > 400.);
            }
        }
    }
    w.key(Key::Escape, Mods::NONE);
    assert!(!w.d.sheet.open());
}

#[test]
fn moving_rail_buttons_and_toggling_one_changes_the_actual_navigation() {
    use crate::settings::Shortcut::*;
    let mut w = Window::new();
    w.d.settings(SettingsPage::Buttons);
    w.frame(vec![]);
    w.frame(vec![]);
    // Lift Saved, then drag it below Favorites and Archive.
    w.click(pos2(870., 424.));
    assert_eq!(w.p.buttons.shortcuts[0], (Saved, true));
    let start = pos2(463., 377.);
    let end = pos2(464., 518.);
    w.frame(vec![E::PointerMoved(start)]);
    w.frame(vec![E::PointerButton {
        pos: start,
        pressed: true,
        button: PointerButton::Primary,
        modifiers: Mods::NONE,
    }]);
    w.frame(vec![E::PointerMoved(start + vec2(1., 25.))]);
    w.frame(vec![E::PointerMoved(end)]);
    w.frame(vec![E::PointerButton {
        pos: end,
        pressed: false,
        button: PointerButton::Primary,
        modifiers: Mods::NONE,
    }]);
    w.frame(vec![]);
    assert_eq!(w.p.buttons.shortcuts[3], (Saved, true));
    w.click(pos2(960., 377.));
    assert_eq!(w.p.buttons.shortcuts[0], (Contacts, false));
    w.key(Key::Escape, Mods::NONE);
    w.click(pos2(33., 158.));
    assert_eq!(w.d.filter, Section::Favorites);
    w.click(pos2(33., 266.));
    assert_eq!(w.d.active, Some(w.d.me));
}

#[test]
fn disabled_microphone_keeps_send_and_cannot_start_a_recording() {
    let mut w = Window::new();
    w.p.buttons.microphone = false;
    w.frame(vec![]);
    w.click(pos2(1192., 774.));
    assert!(!w.d.sheet.open());
    let id = w.d.active.unwrap();
    let before = w.d.histories[&id].len();
    w.d.draft.text = "Отправить".into();
    w.frame(vec![]);
    w.click(pos2(1192., 774.));
    assert_eq!(w.d.histories[&id].len(), before + 1);
    assert!(w.d.draft.empty());
}
#[test]
fn a_short_window_gets_an_overflow_menu_and_settings_remain_accessible() {
    let mut w = Window::new();
    w.size = vec2(1020., 560.);
    for (_, flag) in &mut w.p.buttons.shortcuts {
        *flag = true;
    }
    w.frame(vec![]);
    w.click(pos2(33., 373.));
    assert!(Popup::is_any_open(&w.ctx));
    w.key(Key::Escape, Mods::NONE);
    w.p.buttons.rail = false;
    w.frame(vec![]);
    w.click(pos2(26., 33.));
    assert!(Popup::is_any_open(&w.ctx));
    w.key(Key::Escape, Mods::NONE);
    w.key(Key::Comma, Mods::COMMAND | Mods::CTRL);
    assert!(matches!(w.d.sheet, Sheet::Settings));
}

#[test]
fn moderation_preview_can_be_cancelled_and_apply_changes_only_target() {
    let mut w = Window::new();
    w.d.role_scene("remove-member");
    for _ in 0..3 {
        w.frame(vec![]);
    }
    let next = pos2(744., 690.);
    w.click(next);
    assert_eq!(w.d.roles.example(-201, 103).role, Rank::Member);
    w.click(next);
    assert_eq!(w.d.roles.example(-201, 103).role, Rank::Member);
    w.click(next);
    assert!(matches!(w.d.sheet, Sheet::Moderation));
    w.click(pos2(501., 690.));
    assert!(!w.d.sheet.open());
    let state = w.d.roles.example(-201, 103);
    assert_eq!(state.role, Rank::Removed);
    assert!(state.denied.has(Limit::View));
    assert!((state.until as i64 - chrono::Utc::now().timestamp() - 86400).abs() < 12);
    assert_eq!(w.d.roles.example(-201, 104).role, Rank::Member);
    assert_eq!(w.d.roles.example(-202, 103).role, Rank::Member);
    w.d.edit_role(-201, 103, "Даша".into());
    for _ in 0..3 {
        w.frame(vec![]);
    }
    w.click(pos2(520., 300.));
    w.click(pos2(501., 690.));
    assert_eq!(w.d.roles.example(-201, 103).role, Rank::Member);
}
#[test]
fn current_account_can_never_moderate_itself_and_streamer_closes_preview() {
    let mut w = Window::new();
    w.d.select(-201);
    w.d.edit_role(-201, w.d.me, "я".into());
    assert!(!w.d.sheet.open());
    w.d.role_scene("admin-rights");
    w.frame(vec![]);
    w.frame(vec![]);
    assert!(matches!(w.d.sheet, Sheet::Moderation));
    let state = w.d.roles.example(-201, 101);
    w.p.streamer = true;
    w.frame(vec![]);
    assert!(!w.d.sheet.open());
    assert_eq!(w.d.roles.example(-201, 101), state);
}

#[test]
fn room_policy_preserves_uncommitted_changes_between_separate_confirmations() {
    let mut w = Window::new();
    w.size = vec2(620., 714.);
    w.d.select(-201);
    w.d.open_policy(-201, false);
    for _ in 0..3 {
        w.frame(vec![]);
    }
    w.click(pos2(515., 304.)); // toggle Photos
    w.click(pos2(440., 161.)); // select slow mode
    w.click(pos2(283., 349.)); // 30 s
    let next = pos2(430., 642.);
    let apply = pos2(185., 642.);
    w.click(next);
    assert_eq!(w.d.example_policy(-201).slow, 0);
    w.click(apply);
    let policy = w.d.example_policy(-201);
    assert_eq!(policy.slow, 30);
    assert!(policy.defaults.empty());
    w.click(pos2(185., 161.));
    w.click(next);
    assert!(w.d.example_policy(-201).defaults.empty());
    w.click(apply);
    let policy = w.d.example_policy(-201);
    assert_eq!(policy.slow, 30);
    assert_eq!(
        policy.defaults,
        Restrictions::default().with(&[Limit::Photos])
    );
    assert!(w.d.example_policy(-202).defaults.empty());
}

#[test]
fn slow_mode_retains_text_and_attachments_and_allows_scheduling() {
    let mut w = Window::new();
    w.d.demo_slow();
    w.frame(vec![]);
    let saved = w.d.draft.text.clone();
    let count = w.d.histories[&-202].len();
    w.d.send(&w.p);
    assert_eq!(w.d.draft.text, saved);
    assert!(w.d.posting_issue(-202, Limit::Voice, true).is_some());
    assert!(w.d.posting_issue(-202, Limit::Plain, false).is_none());
    assert!(w.d.posting_issue(-201, Limit::Plain, true).is_none());
    assert_eq!(w.d.histories[&-202].len(), count);
    w.d.slow_error(-202, 90);
    w.d.slow_ready(&Info {
        chat: -202,
        interval: 60,
        next_send: 0,
        ..Default::default()
    });
    assert!(w.d.send_delay(-202) > 87);
    w.d.draft.scheduled = Some(chrono::Utc::now().timestamp() + 7200);
    w.d.send(&w.p);
    assert!(w.d.queue.iter().any(
        |(_, r)| matches!(r,Request::Send{chat:-202,draft,..} if draft.scheduled.is_some())
            && r.posting_to().is_none()
    ));
    assert_eq!(w.d.histories[&-202].len(), count);
    w.d.chats.get_mut(&-202).unwrap().staff.admin = true;
    assert_eq!(w.d.send_delay(-202), 0);
}

#[test]
fn partial_bans_reject_only_the_restricted_format_without_dropping_the_draft() {
    let mut w = Window::new();
    w.d.select(-202);
    let c = w.d.chats.get_mut(&-202).unwrap();
    c.posting.defaults.change(Limit::Plain, true);
    c.posting.defaults.change(Limit::Voice, true);
    c.posting.defaults.change(Limit::Documents, true);
    c.posting.defaults.change(Limit::Polls, true);
    assert!(!c.denies(Limit::Photos));
    w.d.draft.text = "Подпись".into();
    w.d.send(&w.p);
    w.d.record(&w.ctx, -202);
    w.d.new_poll(-202);
    assert!(!w.d.sheet.open());
    assert_eq!(w.d.draft.text, "Подпись");
    let image = ColorImage::new([4, 4], vec![Color32::WHITE; 16]);
    w.d.draft
        .files
        .push(Upload::clipboard(std::sync::Arc::new(image)));
    w.d.draft.as_files = true;
    w.d.send(&w.p);
    assert_eq!(w.d.draft.files.len(), 1);
    assert_eq!(w.d.draft.text, "Подпись");
    w.d.draft.as_files = false;
    w.d.send(&w.p);
    assert!(w.d.queue.iter().any(|(_,r)|matches!(r,Request::Send{chat:-202,draft,preview:false,..} if draft.photos() && draft.text=="Подпись")));
    assert!(w.d.draft.empty());
}

#[test]
fn a_new_post_cannot_overtake_an_outstanding_slow_mode_request() {
    let mut w = Window::new();
    w.d.select(-202);
    w.d.chats.get_mut(&-202).unwrap().posting.slow = true;
    w.d.slow_ready(&Info {
        chat: -202,
        interval: 30,
        ..Default::default()
    });
    w.d.draft.text = "Первое".into();
    w.d.send(&w.p);
    w.d.draft.text = "Второе".into();
    w.d.send(&w.p);
    assert_eq!(w.d.draft.text, "Второе");
    w.frame(vec![]);
    assert!(w.d.send_delay(-202) > 27);
    w.d.send(&w.p);
    assert_eq!(w.d.draft.text, "Второе");
}

#[test]
fn link_card_confirms_the_real_destination_and_respects_hidden_content() {
    let mut w = Window::new();
    let opts = Options {
        scene: "web".into(),
        ..Default::default()
    };
    w.d.initial_scene(&opts, &mut w.p);
    w.p.auto_photos = false;
    for _ in 0..3 {
        w.frame(vec![]);
    }
    let key = ImageKey::Web(101, 540, 617);
    assert!(w.d.images.get(key, false).is_none());
    w.click(pos2(590., 574.));
    assert!(
        matches!(&w.d.sheet,Sheet::Confirm(Confirm::External(v)) if v=="https://example.org/lake")
    );
    w.key(Key::Escape, Mods::NONE);
    w.p.streamer = true;
    w.p.auto_photos = true;
    for _ in 0..4 {
        w.frame(vec![]);
    }
    w.click(pos2(568., 658.));
    assert!(!w.d.sheet.open());
    assert!(w.d.images.get(key, false).is_none());
    w.p.streamer = false;
    w.d.histories
        .get_mut(&101)
        .unwrap()
        .update(540, |m| m.media.spoiler = true);
    for _ in 0..3 {
        w.frame(vec![]);
    }
    assert!(w.d.images.get(key, false).is_none());
    w.click(pos2(568., 655.));
    assert!(w.d.viewport.revealed.contains(&540));
    assert!(!w.d.sheet.open());
    for _ in 0..4 {
        w.frame(vec![]);
    }
    assert!(w.d.images.get(key, false).is_some());
    w.d.images.remove(101, 540);
    assert!(w.d.images.get(key, false).is_none());
}

#[test]
fn preview_picker_selects_one_link_without_sending_or_fetching_on_open() {
    let mut w = Window::new();
    w.p.link_preview = true;
    w.d.draft.text = "Схема https://example.org/map и прогулка https://example.org/lake".into();
    let before = w.d.histories[&101].len();
    w.key(Key::K, Mods::CTRL | Mods::COMMAND | Mods::SHIFT);
    assert!(matches!(w.d.sheet, Sheet::WebChoice));
    assert!(
        w.d.queue
            .iter()
            .all(|(_, r)| !matches!(r, Request::WebPreview { .. }))
    );
    w.d.fetch_link(&w.p);
    let id = w
        .d
        .queue
        .iter()
        .find_map(|(id, r)| {
            matches!(r,Request::WebPreview{url,..} if url=="https://example.org/map").then_some(*id)
        })
        .unwrap();
    w.d.move_link(1);
    assert!(!w.d.queue.iter().any(|(v, _)| *v == id));
    w.d.link_preview_ready(
        &w.ctx,
        &w.p,
        id,
        "https://example.org/map",
        Err("Старый запрос".into()),
    );
    w.d.fetch_link(&w.p);
    for _ in 0..3 {
        w.frame(vec![]);
    }
    w.key(Key::Enter, Mods::NONE);
    assert!(!w.d.sheet.open());
    assert_eq!(w.d.histories[&101].len(), before);
    assert_eq!(
        w.d.draft.chosen_preview().unwrap().url,
        "https://example.org/lake"
    );
    w.d.save_draft();
    assert_eq!(
        w.d.local.preview_choices["101:0"].url,
        "https://example.org/lake"
    );
    w.d.select(102);
    assert!(w.d.draft.web_choice.is_none());
    w.d.drafts.remove(&101);
    w.d.select(101);
    assert_eq!(
        w.d.draft.chosen_preview().unwrap().url,
        "https://example.org/lake"
    );
    w.d.send(&w.p);
    for _ in 0..4 {
        w.frame(vec![]);
    }
    let m = w.d.histories[&101].latest().unwrap();
    assert_eq!(
        m.media.web.as_ref().unwrap().url,
        "https://example.org/lake"
    );
    assert!(w.d.local.preview_choices.is_empty());
}

#[test]
fn preview_picker_does_not_apply_to_a_changed_draft_or_a_hidden_window() {
    let mut w = Window::new();
    w.d.draft.text = "https://example.org/map".into();
    w.d.open_link_options(&w.p);
    w.d.draft.text = "Адрес удалён".into();
    w.d.apply_link(&w.ctx, &w.p, true, false);
    assert!(w.d.draft.web_choice.is_none());
    w.p.streamer = true;
    w.frame(vec![]);
    assert!(!w.d.sheet.open());
    w.d.open_link_options(&w.p);
    assert!(!w.d.sheet.open());
}

#[test]
fn compact_topic_icon_chooses_and_resets_only_after_review() {
    let mut w = Window::new();
    w.size = vec2(420., 560.);
    w.d.sample_topic_editor("topic-edit", &w.p);
    for _ in 0..3 {
        w.frame(vec![]);
    }
    let icons = forum::sample_icons();
    w.click(pos2(60., 150.));
    w.frame(vec![]);
    assert_eq!(w.d.forum.heading(), "Значок темы");
    w.click(pos2(109., 210.));
    assert_eq!(w.d.forum.heading(), "Управление темой");
    w.click(pos2(278., 505.));
    assert_eq!(w.d.forum.heading(), "Подтвердите действие");
    w.click(pos2(100., 505.));
    w.click(pos2(278., 505.));
    w.click(pos2(278., 505.));
    w.frame(vec![]);
    assert!(matches!(w.d.sheet, Sheet::Topics(-201)));
    let topic =
        w.d.threads
            .topics
            .iter()
            .find(|t| t.id == 84)
            .unwrap()
            .clone();
    assert_eq!(topic.emoji, Some(icons[1].id));
    assert_eq!(topic.title, "Выставки");
    w.d.begin_topic(-201, Some(topic), &w.p);
    for _ in 0..3 {
        w.frame(vec![]);
    }
    w.click(pos2(60., 150.));
    w.click(pos2(150., 122.));
    w.click(pos2(278., 505.));
    assert_eq!(
        w.d.threads
            .topics
            .iter()
            .find(|t| t.id == 84)
            .unwrap()
            .emoji,
        Some(icons[1].id)
    );
    w.click(pos2(278., 505.));
    w.frame(vec![]);
    assert_eq!(
        w.d.threads
            .topics
            .iter()
            .find(|t| t.id == 84)
            .unwrap()
            .emoji,
        None
    );
}

#[test]
fn compact_topic_icon_escape_keeps_new_name_and_custom_badge_is_applied_at_creation() {
    let mut w = Window::new();
    w.size = vec2(420., 560.);
    w.d.sample_topic_editor("topic-new", &w.p);
    for _ in 0..3 {
        w.frame(vec![]);
    }
    w.click(pos2(59., 150.));
    w.key(Key::Escape, Mods::NONE);
    assert_eq!(w.d.forum.heading(), "Новая тема");
    w.click(pos2(59., 150.));
    w.click(pos2(156., 210.));
    w.click(pos2(278., 505.));
    assert_eq!(w.d.forum.heading(), "Подтвердите действие");
    w.click(pos2(278., 505.));
    w.frame(vec![]);
    let topic =
        w.d.threads
            .topics
            .iter()
            .find(|t| t.title == "Встречи команды")
            .unwrap();
    assert_eq!(topic.emoji, Some(forum::sample_icons()[2].id));
}

#[test]
fn compact_confirmation_closes_only_selected_topic() {
    let mut w = Window::new();
    w.size = vec2(495., 616.);
    w.d.sample_topic_editor("topic-confirm", &w.p);
    w.frame(vec![]);
    w.frame(vec![]);
    w.click(pos2(334., 541.));
    assert!(matches!(w.d.sheet, Sheet::Topics(-201)));
    let t =
        w.d.threads
            .topics
            .iter()
            .find(|t| t.id == 84)
            .unwrap()
            .clone();
    assert!(t.closed);
    assert!(!w.d.threads.topics[0].closed);
    w.d.show_thread(-201, None, -201, t);
    assert!(!w.d.thread_writable(-201));
}

#[test]
fn compact_topic_mute_is_confined_to_one_thread() {
    let mut w = Window::new();
    w.size = vec2(460., 592.);
    w.d.sample_topic_mute();
    w.frame(vec![]);
    w.frame(vec![]);
    let chat_rule = w.d.chats[&-201].notify;
    let now = chrono::Utc::now().timestamp();
    w.click(pos2(164., 287.));
    assert!(matches!(w.d.sheet, Sheet::None));
    let c = &w.d.chats[&-201];
    assert_eq!(c.notify, chat_rule);
    let until = i64::from(w.d.alerts.topic_rule(c, Some(84)).until.unwrap());
    assert!((now + 3600..=now + 3603).contains(&until));
    assert!(!w.d.alerts.topic_rule(c, Some(41)).muted(now));
    w.d.sheet = Sheet::TopicMute(-201, 84);
    w.frame(vec![]);
    w.frame(vec![]);
    w.click(pos2(164., 241.));
    assert!(
        !w.d.alerts
            .topic_rule(&w.d.chats[&-201], Some(84))
            .muted(now)
    );
}

#[test]
fn sidebar_keys_keep_editor_and_navigation_separate() {
    let mut w = Window::new();
    let cmd = Mods::CTRL | Mods::COMMAND;
    w.d.draft.text = "Не отправлять".into();
    let origin = w.d.active.unwrap();
    w.key(Key::K, cmd);
    w.frame(vec![E::Text("а".into())]);
    assert_eq!(w.d.sidebar_search, "а");
    assert!(w.d.list.len() >= 3);
    w.key(Key::ArrowDown, Mods::NONE);
    let next = w.d.list[1];
    assert_eq!(w.d.ranking.cursor, Some(next));
    w.key(Key::ArrowDown, Mods::NONE);
    let chosen = w.d.list[2];
    assert_eq!(w.d.ranking.cursor, Some(chosen));
    assert_eq!(w.d.active, Some(origin));
    w.key(Key::Enter, Mods::NONE);
    assert_eq!(w.d.active, Some(chosen));
    assert!(
        !w.d.queue
            .iter()
            .any(|(_, r)| matches!(r, Request::Send { .. }))
    );
    w.d.select(origin);
    assert_eq!(w.d.draft.text, "Не отправлять");
}
#[test]
fn compact_search_escape_returns_to_open_chat_and_folder_keys_work() {
    let mut w = Window::new();
    w.size = vec2(481., 660.);
    w.frame(vec![]);
    let cmd = Mods::CTRL | Mods::COMMAND;
    let id = w.d.active;
    w.d.draft.text = "Мой черновик".into();
    w.key(Key::K, cmd);
    assert_eq!(w.d.ranking.return_chat, id);
    w.frame(vec![E::Text("fkbcf".into())]);
    assert_eq!(w.d.list, vec![101]);
    assert!(w.d.ranking.alternate);
    w.key(Key::Escape, Mods::NONE);
    assert!(w.d.sidebar_search.is_empty());
    assert!(w.d.ranking.return_chat.is_none());
    assert_eq!(w.d.active, id);
    assert_eq!(w.d.draft.text, "Мой черновик");
    w.key(Key::Num2, cmd);
    assert_eq!(w.d.filter, Section::Cloud(2));
    w.key(Key::Tab, cmd);
    assert_eq!(w.d.filter, Section::Custom(0));
    w.key(Key::Tab, cmd | Mods::SHIFT);
    assert_eq!(w.d.filter, Section::Cloud(2));
    w.key(Key::Num1, cmd);
    assert_eq!(w.d.filter, Section::All);
    w.key(Key::Num0, cmd);
    assert_eq!(w.d.active, Some(w.d.me));
}
#[test]
fn fast_filter_follows_renames_archiving_alias_and_live_reordering() {
    let mut w = Window::new();
    w.d.local.aliases.insert(102, "Режиссёр".into());
    w.d.filter = Section::Archive;
    w.d.rebuild_list();
    for query in [
        "ми",
        "алиса",
        "режиссер",
        "fkbcf",
        "@",
        "102",
        "запрос без результатов",
        "",
    ] {
        w.d.sidebar_search = query.into();
        w.d.search_dialogs();
        if query == "режиссер" {
            assert_eq!(w.d.list, vec![102]);
        }
        let mut c = w.d.chats[&101].clone();
        c.time += 120;
        c.archived = !c.archived;
        if query == "fkbcf" {
            c.title = "Другая Алиса".into();
        }
        w.d.chats.insert(101, c.indexed());
        w.d.update_dialog(101, true);
        let actual = (w.d.list.clone(), w.d.order.clone(), w.d.unread());
        w.d.rebuild_list();
        assert_eq!(
            (w.d.list.clone(), w.d.order.clone(), w.d.unread()),
            actual,
            "{query}"
        );
    }
    assert!(w.d.list.iter().all(|id| w.d.chats[id].archived));
}

#[test]
fn compact_search_keeps_topic_position_and_never_sends_on_enter() {
    let mut w = Window::new();
    w.d.sample_topic_mute();
    w.d.sheet = Sheet::None;
    w.size = vec2(454., 592.);
    w.frame(vec![]);
    w.frame(vec![]);
    w.d.draft.text = "Отправлю позже".into();
    let cmd = Mods::COMMAND | Mods::CTRL;
    w.key(Key::K, cmd);
    w.frame(vec![E::Text("али".into())]);
    w.key(Key::Escape, Mods::NONE);
    assert_eq!(w.d.threads.current.as_ref().unwrap().top, 84);
    assert_eq!(w.d.draft.text, "Отправлю позже");
    let start = w.d.histories[&101].len();
    w.key(Key::K, cmd);
    w.frame(vec![E::Text("Алиса".into())]);
    w.key(Key::Enter, Mods::NONE);
    assert_eq!(w.d.active, Some(101));
    assert_eq!(w.d.histories[&101].len(), start);
    assert_eq!(w.d.threads.drafts[&(-201, 84)].text, "Отправлю позже");
}
#[test]
fn keyboard_unread_navigation_wraps_and_stays_in_the_folder() {
    let mut w = Window::new();
    for (&id, c) in &mut w.d.chats {
        c.unread = if [102, 103, -201].contains(&id) { 1 } else { 0 };
        c.alerts = AlertCounts::default();
    }
    w.d.filter = Section::People;
    w.d.rebuild_list();
    w.d.select(102);
    w.key(Key::ArrowDown, Mods::ALT | Mods::SHIFT);
    assert_eq!(w.d.active, Some(103));
    w.d.chats.get_mut(&102).unwrap().unread = 1;
    w.d.update_dialog(102, false);
    w.key(Key::ArrowDown, Mods::ALT | Mods::SHIFT);
    assert_eq!(w.d.active, Some(102));
}
#[test]
fn search_cursor_survives_an_incoming_dialog_jumping_to_the_top() {
    let mut w = Window::new();
    w.key(Key::K, Mods::COMMAND | Mods::CTRL);
    w.frame(vec![E::Text("а".into())]);
    w.key(Key::ArrowDown, Mods::NONE);
    let id = w.d.ranking.cursor.unwrap();
    let other = *w.d.list.last().unwrap();
    assert_ne!(id, other);
    let c = w.d.chats.get_mut(&other).unwrap();
    c.time = i64::from(i32::MAX);
    c.pinned = true;
    c.pin_slot = 0;
    w.d.update_dialog(other, true);
    w.frame(vec![]);
    assert_eq!(w.d.ranking.cursor, Some(id));
    w.key(Key::Enter, Mods::NONE);
    assert_eq!(w.d.active, Some(id));
}

#[test]
fn saved_sources_filter_and_search_keep_only_bookmarks_from_the_chosen_chat() {
    let mut w = Window::new();
    w.size = vec2(518., 700.);
    w.d.select(w.d.me);
    w.d.open_saved_browser(&w.p);
    w.frame(vec![]);
    w.frame(vec![]);
    w.click(pos2(154., 281.));
    assert_eq!(w.d.side, Side::Search);
    assert_eq!(w.d.find.saved.as_ref().unwrap().0, -201);
    assert_eq!(w.d.find.results.len(), 12);
    assert!(
        w.d.find
            .results
            .iter()
            .all(|m| m.chat == w.d.me && w.d.saves.demo_peer(m.id, w.d.me) == -201)
    );
    w.d.find.query = "Финал макета".into();
    w.d.perform_find(false);
    w.frame(vec![]);
    assert_eq!(w.d.find.results.len(), 1);
    let id = w.d.find.results[0].id;
    w.d.choose_result(id);
    w.frame(vec![]);
    assert_eq!(w.d.active, Some(w.d.me));
    assert_eq!(w.d.find.chosen, Some(id));
    w.key(Key::Escape, Mods::NONE);
    assert_eq!(w.d.side, Side::Search);
    w.d.event(Wire::Deleted(None, vec![id]), &w.ctx, &w.p);
    assert!(w.d.find.results.is_empty());
}

#[test]
fn saved_tag_sheet_applies_selected_tag_and_shows_only_those_notes() {
    let mut w = Window::new();
    w.size = vec2(460., 630.);
    w.d.sample_saved_tags("saved-tags", &w.p);
    w.frame(vec![]);
    w.frame(vec![]);
    w.click(pos2(278., 558.));
    assert!(matches!(w.d.sheet, Sheet::None));
    assert_eq!(w.d.find.tags[0].title, "Идеи");
    assert_eq!(w.d.find.results.len(), 16);
    assert!(w.d.find.results.iter().all(|v| v.reactions_as_tags
        && chosen_reactions(&v.reactions).contains(&ReactionKey::from("💡"))));
}

#[test]
fn playlist_is_quiet_until_a_track_is_explicitly_started() {
    let mut w = Window::new();
    w.d.sample_playlist(101, &w.p);
    for size in [vec2(1240., 814.), vec2(420., 560.), vec2(850., 620.)] {
        w.size = size;
        w.frame(vec![]);
        w.frame(vec![]);
        assert!(matches!(w.d.sheet, Sheet::Playlist));
        assert!(!w.d.audio.has_bar());
        assert!(
            !w.d.queue
                .iter()
                .any(|(_, r)| matches!(r, Request::Audio { .. }))
        );
    }
    w.key(Key::Escape, Mods::NONE);
    assert!(matches!(w.d.sheet, Sheet::None));
    w.frame(vec![]);
    assert_eq!(w.d.audio.track_chat(), None);
}

#[test]
fn audio_sliders_have_independent_endpoints_and_keyboard_steps() {
    let mut w = Window::new();
    w.size = vec2(904., 690.);
    w.d.jump_setting(SettingsPage::Chat, "Скорость музыки");
    for _ in 0..5 {
        w.frame(vec![]);
    }
    w.click(pos2(286., 383.));
    assert_eq!(w.p.music_speed, 50);
    assert_eq!(w.p.voice_speed, 100);
    w.click(pos2(809., 383.));
    assert_eq!(w.p.music_speed, 200);
    w.key(Key::ArrowLeft, Mods::NONE);
    assert_eq!(w.p.music_speed, 195);
    w.click(pos2(549., 312.));
    assert_eq!(w.p.voice_speed, 125);
    assert_eq!(w.p.music_speed, 195);
    w.click(pos2(550., 454.));
    assert_eq!(w.p.player_volume, 50);
}

#[test]
fn before_upload_a_mixed_album_requires_both_permissions_and_keeps_its_spoiler() {
    let mut w = Window::new();
    w.d.select(-202);
    let c = w.d.chats.get_mut(&-202).unwrap();
    c.staff.admin = false;
    c.posting = Posting::default();
    w.d.draft.files = vec![
        Upload::disk("фото.png".into()),
        Upload::disk("видео.m4V".into()),
    ];
    w.d.draft.spoiler = true;
    w.d.draft.text = "На рассвете".into();
    assert!(w.d.draft.send_media());
    for limit in [Limit::Videos, Limit::Photos] {
        w.d.chats
            .get_mut(&-202)
            .unwrap()
            .posting
            .defaults
            .change(limit, true);
        w.d.send(&w.p);
        assert_eq!(w.d.draft.files.len(), 2);
        assert!(w.d.draft.spoiler);
        assert!(
            !w.d.queue
                .iter()
                .any(|(_, r)| matches!(r, Request::Send { .. }))
        );
        w.d.chats
            .get_mut(&-202)
            .unwrap()
            .posting
            .defaults
            .change(limit, false);
    }
    w.d.draft.as_files = true;
    assert!(w.d.draft.validate(0).is_err());
    w.d.draft.as_files = false;
    w.d.draft.files.push(Upload::disk("notes.pdf".into()));
    assert!(!w.d.draft.can_group_media());
    assert!(w.d.draft.validate(0).is_err());
    w.d.draft.files.pop();
    w.d.draft.files.swap(0, 1);
    w.d.send(&w.p);
    let req =
        w.d.queue
            .iter()
            .find_map(|(_, r)| matches!(r, Request::Send { .. }).then(|| r.clone()))
            .unwrap();
    let Reply::Messages(msgs) = w.d.simulate(&req).unwrap() else {
        panic!()
    };
    assert_eq!(msgs.len(), 2);
    assert!(msgs[0].meta.album.is_some());
    assert_eq!(msgs[0].meta.album, msgs[1].meta.album);
    assert_eq!(msgs[0].id + 1, msgs[1].id);
    assert_eq!(msgs[0].media.kind, MediaKind::Video);
    assert_eq!(msgs[1].media.kind, MediaKind::Photo);
    assert!(msgs.iter().all(|m| m.media.spoiler));
    assert_eq!(msgs[0].text, "На рассвете");
    assert!(msgs[1].text.is_empty());
    assert!(w.d.draft.empty());
}

#[test]
fn caption_stays_with_the_album_when_reordering_enter_never_sends_from_the_sheet() {
    let mut w = Window::new();
    let o = Options::parse(
        ["--demo", "--scene", "media-album"]
            .into_iter()
            .map(str::to_owned),
    );
    w.d.initial_scene(&o, &mut w.p);
    w.size = vec2(1240., 814.);
    let n = w.d.histories[&101].len();
    w.d.draft.text = "Кадр".into();
    w.d.draft.entities = vec![Entity {
        start: 0,
        end: "Кадр".len(),
        kind: EntityType::Bold,
    }];
    for _ in 0..3 {
        w.frame(vec![]);
    }
    assert!(matches!(w.d.sheet, Sheet::Attachments));
    w.click(pos2(516., 526.));
    w.key(Key::End, Mods::NONE);
    w.key(Key::Enter, Mods::NONE);
    w.frame(vec![E::Text("№ 2".into())]);
    assert_eq!(&w.d.draft.text, "Кадр\n№ 2");
    assert!(matches!(w.d.sheet, Sheet::Attachments));
    assert_eq!(w.d.histories[&101].len(), n);
    assert!(w.d.draft.caption_above);
    w.click(pos2(820., 489.));
    assert!(!w.d.draft.caption_above);
    let first = w.d.draft.files[0].id;
    w.click(pos2(792., 236.));
    assert_eq!(w.d.draft.files[1].id, first);
    w.click(pos2(623., 656.));
    assert!(matches!(w.d.sheet, Sheet::None));
    assert_eq!(&w.d.draft.text, "Кадр\n№ 2");
    assert_eq!(w.d.draft.entities[0].end, "Кадр".len());
    assert_eq!(w.d.histories[&101].len(), n);
}

#[test]
fn delivery_ids_are_renewed_only_if_caption_position_changes_the_wire_payload() {
    let mut d = Draft {
        files: vec![Upload::disk("img.png".into())],
        ..Default::default()
    };
    d.prepare_delivery(101, false, false);
    let id = |d: &Draft| d.delivery.as_ref().unwrap().ids[0];
    let empty = id(&d);
    d.caption_above = true;
    d.prepare_delivery(101, false, false);
    assert_eq!(id(&d), empty);
    d.text = "Фото".into();
    d.prepare_delivery(101, false, false);
    let top = id(&d);
    assert_ne!(id(&d), empty);
    d.caption_above = false;
    d.prepare_delivery(101, false, false);
    assert_ne!(id(&d), top);
}

#[test]
fn photo_editor_moves_a_square_undoes_and_preserves_the_draft_on_cancel() {
    let mut w = Window::new();
    let image = ColorImage::new([390, 240], vec![Color32::WHITE; 390 * 240]);
    let file = Upload::clipboard(std::sync::Arc::new(image));
    let original = file.id;
    w.d.draft.files.push(file);
    w.d.draft.text = "Не отправляй".into();
    w.d.sheet = Sheet::Attachments;
    let preview = |w: &Window| w.d.cropper.as_ref().and_then(|state| state.preview());
    let launch = |w: &mut Window| {
        w.frame(vec![]);
        w.click(pos2(425., 234.));
        let until = std::time::Instant::now() + Duration::from_secs(4);
        while preview(w).is_none() && std::time::Instant::now() < until {
            w.frame(vec![]);
            if !matches!(w.d.sheet, Sheet::AdjustPhoto(_)) {
                break;
            }
        }
        assert!(preview(w).is_some());
    };
    launch(&mut w);
    w.click(pos2(452., 609.));
    let square = preview(&w).unwrap();
    assert_eq!(square.area, [75, 0, 240, 240]);
    let from = pos2(620., 360.);
    let to = pos2(702., 374.);
    let drag = |pos, pressed| E::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Mods::NONE,
    };
    w.frame(vec![E::PointerMoved(from)]);
    w.frame(vec![drag(from, true)]);
    w.frame(vec![E::PointerMoved(to)]);
    w.frame(vec![drag(to, false)]);
    let moved = preview(&w).unwrap();
    assert!(moved.area[0] > square.area[0]);
    assert_eq!(&moved.area[1..], &square.area[1..]);
    w.key(Key::Z, Mods::COMMAND);
    assert_eq!(preview(&w), Some(square));
    w.key(Key::Y, Mods::COMMAND);
    assert_eq!(preview(&w), Some(moved));
    w.click(pos2(733., 708.));
    assert!(matches!(w.d.sheet, Sheet::Attachments));
    assert!(w.d.cropper.is_none());
    let edited = w.d.draft.files[0].id;
    assert_ne!(original, edited);
    assert_eq!(w.d.draft.files[0].adjustment.as_ref().unwrap().plan, moved);
    launch(&mut w);
    assert_eq!(preview(&w), Some(moved));
    w.click(pos2(309., 651.));
    assert_ne!(preview(&w), Some(moved));
    w.key(Key::Escape, Mods::NONE);
    assert!(matches!(w.d.sheet, Sheet::Attachments));
    assert_eq!(w.d.draft.files[0].id, edited);
    assert_eq!(w.d.draft.files[0].adjustment.as_ref().unwrap().plan, moved);
    launch(&mut w);
    w.click(pos2(619., 652.));
    w.click(pos2(739., 708.));
    assert!(w.d.draft.files[0].adjustment.is_none());
    assert_eq!(w.d.draft.text, "Не отправляй");
    assert!(
        !w.d.pending
            .values()
            .any(|r| matches!(r, Request::Send { .. }))
    );
}

#[test]
fn round_preview_stays_unread_and_releases_movie_on_close_and_expiration() {
    let mut w = Window::new();
    let opts = Options::parse(["--demo".into(), "--scene".into(), "round-view".into()].into_iter());
    w.d.initial_scene(&opts, &mut w.p);
    for _ in 0..6 {
        w.frame(vec![]);
    }
    let chat = 101;
    let m = w.d.histories[&chat].last_remote().unwrap();
    let id = m.id;
    assert_eq!(m.media.kind, MediaKind::Round);
    assert_eq!(w.d.chats[&chat].preview, "Видеосообщение");
    assert!(m.attention.playback && !w.d.inbox.queued(chat, id));
    assert!(matches!(w.d.sheet, Sheet::Movie(101, _)) && w.d.movie.is_some());
    w.key(Key::Escape, Mods::NONE);
    assert!(w.d.movie.is_none() && !w.d.sheet.open());
    w.click(pos2(447., 497.));
    assert!(!w.d.sheet.open());
    w.d.histories
        .get_mut(&chat)
        .unwrap()
        .update(id, |m| m.media.expiring = true);
    w.d.watch(chat, id);
    assert!(!w.d.sheet.open() && w.d.movie.is_none());
    assert!(!w.d.inbox.queued(chat, id));
}

#[test]
fn round_demo_record_mute_mirror_stop_review_and_send_only_after_click() {
    let mut w = Window::new();
    w.size = vec2(420., 560.);
    let chat = w.d.active.unwrap();
    let n = w.d.histories[&chat].len();
    w.d.draft.reply = Some(535);
    w.d.draft.silent = true;
    w.d.draft.text = "Черновик отдельно".into();
    w.d.open_round(chat, &w.p);
    for _ in 0..4 {
        w.frame(vec![]);
    }
    assert!(w.d.round.as_ref().unwrap().recording_ms().is_none());
    w.click(pos2(351., 404.));
    w.click(pos2(351., 446.));
    w.click(pos2(273., 505.));
    let begin = Instant::now();
    let mut stopped = false;
    loop {
        assert!(begin.elapsed() < Duration::from_secs(12));
        w.frame(vec![]);
        let studio = w.d.round.as_ref().unwrap();
        if let Some(note) = studio.ready() {
            assert!(note.valid() && !note.sound);
            assert!((500..=3000).contains(&note.duration));
            // The sun is on the left in the mirrored image.
            let y = note.cover.height() * 47 / 100;
            let x = note.cover.width() * 3 / 10;
            assert!(note.cover[(x, y)].g() > 200);
            break;
        }
        let ms = studio.recording_ms().expect("not recording");
        if ms >= 700 && !stopped {
            w.click(pos2(281., 502.));
            stopped = true;
        }
        std::thread::park_timeout(Duration::from_millis(12));
    }
    assert_eq!(w.d.histories[&chat].len(), n);
    assert!(w.d.local_audio.is_empty() && stopped);
    w.frame(vec![]);
    w.click(pos2(280., 503.));
    assert!(!w.d.sheet.open() && w.d.round.is_none());
    let m = w.d.histories[&chat].latest().unwrap();
    assert_eq!(m.media.kind, MediaKind::Round);
    assert!(m.outgoing && m.silent_delivery && m.reply == Some(535));
    assert_eq!(w.d.histories[&chat].len(), n + 1);
    assert_eq!(w.d.draft.text, "Черновик отдельно");
    assert_eq!(w.d.draft.reply, None);
    let id = m.id;
    assert!(w.d.local_audio.contains_key(&(chat, id)));
    w.d.event(Wire::Deleted(Some(chat), vec![id]), &w.ctx, &w.p);
    assert!(w.d.local_audio.is_empty());
}
#[test]
fn round_draft_is_discarded_on_background_lock_reply_change_and_streamer_mode() {
    let mut w = Window::new();
    let chat = w.d.active.unwrap();
    let n = w.d.histories[&chat].len();
    w.d.open_round(chat, &w.p);
    w.d.demo_round();
    w.d.background(&w.ctx, &w.p, None);
    assert!(w.d.round.is_none() && !w.d.sheet.open());
    w.d.open_round(chat, &w.p);
    w.d.demo_round();
    w.d.draft.reply = Some(533);
    w.frame(vec![]);
    assert!(w.d.round.is_none() && !w.d.sheet.open());
    w.d.open_round(chat, &w.p);
    w.d.demo_round();
    w.p.streamer = true;
    w.frame(vec![]);
    assert!(w.d.round.is_none() && !w.d.sheet.open());
    w.d.open_round(chat, &w.p);
    assert!(w.d.round.is_none());
    w.p.streamer = false;
    w.d.open_round(chat, &w.p);
    w.d.demo_round();
    assert!(w.d.round.as_ref().unwrap().ready().is_some());
    w.d.hide_for_lock(&w.ctx, None, &w.p);
    assert!(w.d.round.is_none() && w.d.local_audio.is_empty());
    assert_eq!(w.d.histories[&chat].len(), n);
}
#[test]
fn round_review_can_be_replaced_or_cancelled_and_bans_are_checked() {
    let mut w = Window::new();
    let chat = w.d.active.unwrap();
    w.size = vec2(840., 705.);
    w.d.open_round(chat, &w.p);
    w.d.demo_round();
    for _ in 0..4 {
        w.frame(vec![]);
    }
    w.click(pos2(295., 620.));
    let studio = w.d.round.as_ref().unwrap();
    assert!(studio.ready().is_none() && studio.recording_ms().is_none());
    w.key(Key::Escape, Mods::NONE);
    assert!(w.d.round.is_none() && w.d.local_audio.is_empty());
    let chat = -202;
    w.d.select(chat);
    w.frame(vec![]);
    let peer = w.d.chats.get_mut(&chat).unwrap();
    assert_eq!(peer.kind, Kind::Group);
    peer.staff = Staff::default();
    w.d.open_round(chat, &w.p);
    w.d.demo_round();
    assert!(w.d.round.as_ref().unwrap().ready().is_some());
    w.d.chats.get_mut(&chat).unwrap().posting.defaults =
        Restrictions::default().with(&[Limit::Round]);
    w.frame(vec![]);
    assert!(w.d.round.is_none() && w.d.local_audio.is_empty());
    w.d.open_round(chat, &w.p);
    assert!(w.d.round.is_none());
}

#[test]
fn emoji_status_user_chooses_timer_saves_and_removes_in_compact_window() {
    let mut w = Window::new();
    w.size = vec2(420., 560.);
    w.d.open_status(&w.p, None);
    for _ in 0..4 {
        w.frame(vec![]);
    }
    let me = w.d.me;
    assert!(w.d.chats[&me].emoji_status.is_none());
    w.click(pos2(61., 236.));
    w.click(pos2(143., 434.));
    assert!(w.d.chats[&me].emoji_status.is_none());
    let t = chrono::Utc::now().timestamp();
    w.click(pos2(229., 506.));
    assert!(matches!(w.d.sheet, Sheet::None));
    let val = w.d.chats[&me].emoji_status.as_ref().unwrap();
    assert_eq!(val.doc, 5001);
    assert!((3600..3605).contains(&(i64::from(val.until.unwrap()) - t)));
    w.d.open_status(&w.p, None);
    for _ in 0..3 {
        w.frame(vec![]);
    }
    w.click(pos2(365., 122.));
    assert!(w.d.chats[&me].emoji_status.is_some());
    w.click(pos2(229., 506.));
    assert!(w.d.chats[&me].emoji_status.is_none());
}

#[test]
fn gift_status_warning_back_and_confirm_are_separate_from_choosing() {
    let mut w = Window::new();
    w.d.open_status(&w.p, None);
    for _ in 0..3 {
        w.frame(vec![]);
    }
    let me = w.d.me;
    w.click(pos2(753., 265.));
    w.click(pos2(425., 321.));
    w.click(pos2(602., 662.));
    assert!(w.d.chats[&me].emoji_status.is_none());
    w.click(pos2(499., 667.));
    assert!(w.d.chats[&me].emoji_status.is_none());
    w.click(pos2(605., 664.));
    w.click(pos2(748., 666.));
    let val = w.d.chats[&me].emoji_status.as_ref().unwrap();
    assert_eq!(val.gift.as_ref().unwrap().id, 5021);
    assert!(val.until.is_none());
    w.p.streamer = true;
    w.d.open_status(&w.p, Some(5001));
    assert!(!matches!(w.d.sheet, Sheet::EmojiStatus));
}

#[test]
fn status_conflict_and_late_update_keep_newest_value() {
    let mut w = Window::new();
    let current = StatusEmoji {
        doc: 5003,
        ..Default::default()
    };
    let newer = StatusEmoji {
        doc: 5005,
        ..Default::default()
    };
    let me = w.d.me;
    w.d.open_status(&w.p, Some(5001));
    for _ in 0..3 {
        w.frame(vec![]);
    }
    w.d.chats.get_mut(&me).unwrap().emoji_status = Some(current.clone());
    w.click(pos2(622., 664.));
    assert!(matches!(w.d.sheet, Sheet::EmojiStatus));
    assert_eq!(w.d.chats[&me].emoji_status.as_ref(), Some(&current));
    w.key(Key::Escape, Mods::NONE);
    w.d.open_status(&w.p, Some(5004));
    w.d.status_saved(
        0,
        Some(current.clone()),
        Ok(Reply::StatusUpdated(Some(newer))),
        &w.p,
    );
    assert_eq!(w.d.chats[&me].emoji_status.as_ref(), Some(&current));
    w.d.sheet = Sheet::None;
    w.d.sync_status_editor();
    assert!(!w.d.queue.iter().any(|(_, r)| matches!(
        r,
        Request::StatusChoices(_) | Request::SetStatusEmoji { .. }
    )));
}

#[test]
fn message_effects_pick_preview_premium_and_cancel_do_not_send() {
    let mut w = Window::new();
    let chat = w.d.active.unwrap();
    let rows = w.d.histories[&chat].len();
    w.d.draft.text = "С праздником!".into();
    w.d.open_effects(chat, &w.p);
    for _ in 0..4 {
        w.frame(vec![]);
    }
    w.click(pos2(796., 427.));
    w.click(pos2(722., 683.));
    assert!(matches!(w.d.sheet, Sheet::Effects(_)));
    assert!(w.d.draft.effect.is_none());
    w.click(pos2(495., 426.));
    assert!(w.d.images.effects.stats().0);
    w.click(pos2(722., 683.));
    assert!(matches!(w.d.sheet, Sheet::None));
    assert_eq!(w.d.draft.effect, EffectId::new(102));
    assert_eq!(w.d.histories[&chat].len(), rows);
    w.d.open_effects(chat, &w.p);
    for _ in 0..3 {
        w.frame(vec![]);
    }
    w.click(pos2(431., 427.));
    w.key(Key::Escape, Mods::NONE);
    assert_eq!(w.d.draft.effect, EffectId::new(102));
    w.d.select(103);
    assert!(w.d.draft.effect.is_none());
    assert_eq!(w.d.local.draft_effects[&chat].get(), 102);
    w.d.select(chat);
    assert_eq!(w.d.draft.effect, EffectId::new(102));
    w.d.send(&w.p);
    for _ in 0..4 {
        w.frame(vec![]);
    }
    assert_eq!(w.d.histories[&chat].len(), rows + 1);
    let m = w.d.histories[&chat].latest().unwrap();
    assert_eq!(m.meta.effect, EffectId::new(102));
    assert!(w.d.draft.effect.is_none() && !w.d.local.draft_effects.contains_key(&chat));
    assert!(w.d.images.effects.stats().0);
    assert_eq!(w.d.images.effects.stats().2, 1);
    w.d.select(103);
    w.frame(vec![]);
    assert!(!w.d.images.effects.stats().0);
    w.d.select(chat);
    for _ in 0..3 {
        w.frame(vec![]);
    }
    assert!(!w.d.images.effects.stats().0);
    w.p.streamer = true;
    w.frame(vec![]);
    assert_eq!(w.d.images.effects.stats(), (false, 0, 0, 0));
}
#[test]
fn effect_sync_conflict_and_draft_clearing_are_scoped_to_one_person() {
    let mut w = Window::new();
    let chat = w.d.active.unwrap();
    w.d.local.cloud_drafts = true;
    w.d.synchronizer.demo.insert(
        chat,
        CloudText {
            effect: EffectId::new(105),
            ..simple_text("Один текст")
        },
    );
    w.frame(vec![]);
    assert_eq!(w.d.draft.effect, EffectId::new(105));
    w.d.draft.effect = EffectId::new(104);
    w.d.draft_input(&w.ctx, &w.p);
    w.d.event(
        Wire::DraftChanged(
            chat,
            CloudText {
                effect: EffectId::new(101),
                ..simple_text("Один текст")
            },
        ),
        &w.ctx,
        &w.p,
    );
    assert_eq!(w.d.draft.effect, EffectId::new(104));
    assert!(w.d.draft_warning(chat).is_some());
    w.d.use_remote(chat);
    assert_eq!(w.d.draft.effect, EffectId::new(101));
    w.d.apply_effect(None, &w.ctx, &w.p);
    assert!(w.d.draft.effect.is_none());
    w.d.select(-202);
    w.d.draft.text = "Группа".into();
    w.d.open_effects(-202, &w.p);
    assert!(!matches!(w.d.sheet, Sheet::Effects(_)));
    w.d.draft.effect = EffectId::new(103);
    w.d.send(&w.p);
    assert_eq!(w.d.draft.text, "Группа");
    assert!(
        !w.d.queue
            .iter()
            .any(|(_, r)| matches!(r, Request::Send { .. }))
    );
}
#[test]
fn effect_playback_is_tied_to_new_visible_messages_not_history_pagination() {
    let mut w = Window::new();
    let chat = w.d.active.unwrap();
    let make = |id| Message {
        chat,
        id,
        sender: chat,
        text: "Салют".into(),
        time: chrono::Utc::now().timestamp(),
        meta: crate::model::MessageFields {
            effect: EffectId::new(101),
            ..Default::default()
        }
        .into(),
        ..Default::default()
    };
    w.d.event(Wire::New(Box::new(make(541))), &w.ctx, &w.p);
    for _ in 0..4 {
        w.frame(vec![]);
    }
    assert_eq!(w.d.images.effects.stats(), (true, 1, 1, 0));
    w.d.event(Wire::New(Box::new(make(541))), &w.ctx, &w.p);
    w.frame(vec![]);
    assert_eq!(w.d.images.effects.stats().2, 1);
    w.d.histories.get_mut(&chat).unwrap().remove(&[541]);
    w.frame(vec![]);
    assert!(!w.d.images.effects.stats().0);
    w.p.animate_effects = false;
    w.d.event(Wire::New(Box::new(make(542))), &w.ctx, &w.p);
    w.frame(vec![]);
    assert_eq!(w.d.images.effects.stats(), (false, 1, 1, 0));
    w.p.animate_effects = true;
    w.frame(vec![]);
    assert!(!w.d.images.effects.stats().0);
}

#[test]
fn reaction_browser_installed_pack_quick_custom_switch_and_remove_keep_draft() {
    let mut w = Window::new();
    w.size = vec2(420., 560.);
    w.d.preview_reactions("reaction-menu", &w.p);
    let chat = w.d.active.unwrap();
    let msg = w.d.histories[&chat].last_remote().unwrap().id;
    w.d.draft.text = "Важный черновик".into();
    for _ in 0..3 {
        w.frame(vec![]);
    }
    w.click(pos2(364., 149.));
    w.click(pos2(166., 237.));
    let pick = pos2(61., 237.);
    w.frame(vec![E::PointerMoved(pick)]);
    for pressed in [true, false] {
        w.frame(vec![E::PointerButton {
            pos: pick,
            pressed,
            button: PointerButton::Secondary,
            modifiers: Mods::NONE,
        }]);
    }
    assert_eq!(w.d.local.quick_custom, Some(5001));
    assert!(matches!(w.d.sheet, Sheet::Reactions));
    w.click(pick);
    assert!(matches!(w.d.sheet, Sheet::None));
    let keys = |d: &Desk| chosen_reactions(&d.histories[&chat].get(msg).unwrap().reactions);
    assert!(keys(&w.d).contains(&ReactionKey::Custom(5001)));
    w.d.quick_react(chat, msg, &w.p);
    w.frame(vec![]);
    assert_eq!(keys(&w.d), vec![ReactionKey::from("🔥")]);
    assert_eq!(w.d.draft.text, "Важный черновик");
    assert_eq!(w.p.quick_reaction, "❤");
}
#[test]
fn emoji_reaction_search_requires_confirmation_and_follows_permission_changes() {
    let mut w = Window::new();
    w.size = vec2(420., 560.);
    w.d.preview_reactions("reaction-sets", &w.p);
    let chat = w.d.active.unwrap();
    let msg = w.d.histories[&chat].last_remote().unwrap().id;
    for _ in 0..3 {
        w.frame(vec![]);
    }
    w.click(pos2(87., 149.));
    w.frame(vec![E::Text("😎".into())]);
    assert!(
        !w.d.queue
            .iter()
            .any(|(_, r)| matches!(r, Request::Stickers(crate::telegram::Shelf::Search { .. })))
    );
    w.key(Key::Enter, Mods::NONE);
    for _ in 0..2 {
        w.frame(vec![]);
    }
    w.click(pos2(59., 238.));
    assert!(matches!(w.d.sheet, Sheet::None));
    assert!(
        chosen_reactions(&w.d.histories[&chat].get(msg).unwrap().reactions)
            .contains(&ReactionKey::Custom(5006))
    );
    w.d.preview_reactions("reaction-limit", &w.p);
    for _ in 0..3 {
        w.frame(vec![]);
    }
    let c = w.d.active.unwrap();
    let restricted = w.d.histories[&c].last_remote().unwrap().id;
    w.d.local.quick_custom = Some(5006);
    w.key(Key::Escape, Mods::NONE);
    w.d.quick_react(c, restricted, &w.p);
    w.frame(vec![]);
    assert!(
        !chosen_reactions(&w.d.histories[&c].get(restricted).unwrap().reactions)
            .contains(&ReactionKey::Custom(5006))
    );
}

#[test]
fn reaction_admin_uses_review_and_changes_the_visible_menu_only_after_confirm() {
    let mut w = Window::new();
    w.size = vec2(420., 560.);
    w.d.select(-201);
    w.d.preview_reaction_rules(&w.p, false);
    for _ in 0..4 {
        w.frame(vec![]);
    }
    let menu = w.d.demo_reactions(-201);
    assert_eq!((menu.unique, menu.entries.len()), (8, 10));
    w.click(pos2(59., 341.));
    w.click(pos2(295., 199.));
    w.click(pos2(303., 504.));
    let menu = w.d.demo_reactions(-201);
    assert_eq!((menu.unique, menu.entries.len()), (8, 10));
    assert!(matches!(w.d.sheet, Sheet::ReactionRules));
    w.click(pos2(118., 504.));
    w.click(pos2(303., 504.));
    w.click(pos2(303., 504.));
    let menu = w.d.demo_reactions(-201);
    assert_eq!((menu.unique, menu.entries.len()), (7, 9));
    assert!(!menu.entries.iter().any(|v| v.key == ReactionKey::from("❤")));
    assert!(matches!(w.d.sheet, Sheet::None));
    w.d.select(-202);
    w.d.open_reaction_rules(-202, &w.p);
    assert!(!matches!(w.d.sheet, Sheet::ReactionRules));
}
#[test]
fn reaction_settings_reject_concurrent_changes_invalid_values_and_loss_of_privileges() {
    let mut w = Window::new();
    w.d.select(-201);
    let Ok(Reply::ReactionConfig(c)) = w.d.demo_rules(-201, None) else {
        panic!()
    };
    let mut next = c.current.clone();
    next.unique = 0;
    assert!(c.validate(&next).is_err());
    next.unique = 11;
    next.allowed = Allowed::List(vec!["🔥".into(), "🔥".into()]);
    assert!(c.validate(&next).is_err());
    next.allowed = Allowed::List(vec![ReactionKey::Paid]);
    assert!(c.validate(&next).is_err());
    next.allowed = Allowed::List(vec![ReactionKey::Custom(8473)]);
    assert!(c.validate(&next).is_err());
    next.allowed = Allowed::Off;
    let first = c.save(next);
    let mut other = c.current.clone();
    other.unique = 5;
    let second = c.save(other);
    w.d.demo_rules(-201, Some(&second)).unwrap();
    assert!(w.d.demo_rules(-201, Some(&first)).is_err());
    assert_eq!(w.d.demo_reactions(-201).unique, 5);
    w.d.chats.get_mut(&-201).unwrap().can_manage = false;
    assert!(w.d.demo_rules(-201, Some(&second)).is_err());
}

impl Window {
    fn packs_window() -> Self {
        let mut w = Self::new();
        w.size = vec2(420., 560.);
        w.d.open_packs(false, &w.p);
        for _ in 0..3 {
            w.frame(vec![]);
        }
        w
    }
    fn pack_ids(&mut self) -> Vec<i64> {
        let Ok(Reply::PackPage(page)) = self
            .d
            .packs
            .demo(&crate::telegram::PackCmd::List(Default::default()))
        else {
            panic!()
        };
        page.packs.into_iter().map(|p| p.id).collect()
    }
}

#[test]
fn narrow_pack_order_undo_drag_explicit_save_and_conflict() {
    let mut w = Window::packs_window();
    let old = w.pack_ids();
    assert_eq!(old, [1600, 1601, 1602]);
    w.click(pos2(285., 265.));
    assert_eq!(w.pack_ids(), old);
    w.click(pos2(116., 506.));
    assert!(matches!(w.d.sheet, Sheet::ManagePacks));
    assert_eq!(w.pack_ids(), old);
    let from = pos2(46., 265.);
    let to = pos2(46., 397.);
    let drag = |pos, pressed| E::PointerButton {
        pos,
        pressed,
        button: PointerButton::Primary,
        modifiers: Mods::NONE,
    };
    w.frame(vec![E::PointerMoved(from)]);
    w.frame(vec![drag(from, true)]);
    w.frame(vec![E::PointerMoved(to)]);
    w.frame(vec![drag(to, false)]);
    assert_eq!(w.pack_ids(), old);
    w.click(pos2(302., 506.));
    assert_eq!(w.pack_ids(), [1601, 1602, 1600]);
    w.click(pos2(285., 265.));
    w.d.packs_changed(false, &w.p);
    w.click(pos2(302., 506.));
    assert_eq!(w.pack_ids(), [1601, 1602, 1600]);
    w.click(pos2(285., 265.));
    w.click(pos2(302., 506.));
    assert_eq!(w.pack_ids(), [1602, 1601, 1600]);
    w.d.open_shelf(crate::telegram::Shelf::Packs);
    w.frame(vec![]);
    assert_eq!(w.d.stickers.data.packs[0].id, 1602);
}

#[test]
fn pack_preview_never_sends_and_archive_restore_require_confirmation() {
    let mut w = Window::packs_window();
    let chat = w.d.active.unwrap();
    let n = w.d.histories[&chat].len();
    w.click(pos2(130., 265.));
    w.click(pos2(89., 208.));
    w.click(pos2(206., 506.));
    assert_eq!(w.d.histories[&chat].len(), n);
    assert!(w.d.draft.empty());
    let old = w.pack_ids();
    w.click(pos2(321., 265.));
    assert_eq!(w.pack_ids(), old);
    w.click(pos2(111., 506.));
    assert_eq!(w.pack_ids(), old);
    w.click(pos2(321., 265.));
    w.click(pos2(311., 506.));
    assert_eq!(w.pack_ids(), [1601, 1602]);
    w.click(pos2(211., 159.));
    w.click(pos2(321., 265.));
    assert_eq!(w.pack_ids(), [1601, 1602]);
    w.click(pos2(311., 506.));
    assert_eq!(w.pack_ids(), old);
    w.click(pos2(335., 159.));
    w.click(pos2(357., 265.));
    assert_eq!(w.pack_ids(), old);
    w.click(pos2(311., 506.));
    assert_eq!(w.pack_ids(), [1600, 1601, 1602, 1802]);
    w.click(pos2(86., 159.));
    w.click(pos2(357., 265.));
    assert_eq!(w.pack_ids().len(), 4);
    w.click(pos2(311., 506.));
    assert_eq!(w.pack_ids(), [1601, 1602, 1802]);
}

#[test]
fn only_added_sets_skips_recommended_without_blocking_explicit_requests() {
    use crate::telegram::Shelf;
    let mut w = Window::new();
    w.d.open_shelf(Shelf::Emoji);
    w.frame(vec![]);
    assert!(w.d.stickers.data.packs.iter().any(|p| !p.installed));
    w.p.only_added_sets = true;
    w.d.open_shelf(Shelf::Emoji);
    w.frame(vec![]);
    assert_eq!(w.d.stickers.data.packs.len(), 1);
    assert!(w.d.stickers.data.packs[0].installed);
    w.d.open_shelf(Shelf::Pack("aurora5".into()));
    w.frame(vec![]);
    assert_eq!(w.d.stickers.data.items.len(), 8);
    assert!(!w.d.stickers.data.info.as_ref().unwrap().installed);
}

#[test]
fn gif_deck_search_on_submit_only_category_paging_and_web_review() {
    use crate::telegram::Shelf;
    let mut w = Window::new();
    let chat = w.d.active.unwrap();
    let n = w.d.histories[&chat].len();
    w.p.confirm_gifs = false;
    w.size = vec2(420., 560.);
    w.d.open_shelf(Shelf::SavedGifs);
    for _ in 0..3 {
        w.frame(vec![]);
    }
    assert_eq!(w.d.stickers.data.items.len(), 3);
    w.click(pos2(102., 115.));
    w.frame(vec![E::Text("радость".into())]);
    w.frame(vec![]);
    assert_eq!(w.d.stickers.data.items.len(), 3);
    assert_eq!(&w.d.stickers.query, "радость");
    w.key(Key::Enter, Mods::NONE);
    assert_eq!(w.d.stickers.data.items.len(), 6);
    w.click(pos2(194., 207.));
    assert_eq!(&w.d.stickers.query, "💗");
    assert_eq!(w.d.stickers.data.items[0].id, -4);
    w.click(pos2(325., 114.));
    assert_eq!(w.d.stickers.data.items.len(), 3);
    w.click(pos2(103., 207.));
    assert_eq!(w.d.stickers.data.items[0].id, -2);
    w.click(pos2(184., 460.));
    assert_eq!(w.d.stickers.data.items.len(), 7);
    assert!(w.d.stickers.data.gifs.as_ref().unwrap().next.is_none());
    w.click(pos2(326., 387.));
    assert!(matches!(w.d.sheet, Sheet::StickerReview));
    assert!(w.d.stickers.web_selected());
    assert_eq!(w.d.histories[&chat].len(), n);
    w.click(pos2(204., 477.));
    assert_eq!(w.d.histories[&chat].len(), n + 1);
    assert_eq!(
        w.d.histories[&chat].latest().unwrap().media.kind,
        MediaKind::Animation
    );
}
#[test]
fn gif_updates_preserve_typed_query_and_saving_does_not_send() {
    use crate::telegram::Shelf;
    let mut w = Window::new();
    let chat = w.d.active.unwrap();
    let n = w.d.histories[&chat].len();
    w.size = vec2(420., 560.);
    w.d.open_shelf(Shelf::SavedGifs);
    for _ in 0..3 {
        w.frame(vec![]);
    }
    w.d.stickers.query = "солнце".into();
    w.d.saved_gifs_changed(&w.p);
    w.frame(vec![]);
    w.frame(vec![]);
    assert_eq!(&w.d.stickers.query, "солнце");
    w.click(pos2(103., 207.));
    w.click(pos2(92., 300.));
    assert!(matches!(w.d.sheet, Sheet::StickerReview));
    w.click(pos2(201., 410.));
    assert!(matches!(w.d.sheet, Sheet::Stickers));
    w.click(pos2(56., 207.));
    assert_eq!(w.d.stickers.data.items[0].id, -2);
    assert_eq!(w.d.stickers.data.items.len(), 4);
    w.click(pos2(92., 300.));
    w.click(pos2(201., 410.));
    assert_eq!(w.d.stickers.data.items.len(), 3);
    assert_eq!(w.d.histories[&chat].len(), n);
}

#[test]
fn message_emoji_sources_filter_spoilers_and_open_distinct_sets_without_sending() {
    let mut w = Window::new();
    let chat = w.d.active.unwrap();
    let mut m = Message {
        chat,
        id: 541,
        text: "😊🎯💗".into(),
        ..Default::default()
    };
    m.entities = vec![
        Entity {
            start: 0,
            end: 4,
            kind: EntityType::CustomEmoji(5001),
        },
        Entity {
            start: 4,
            end: 8,
            kind: EntityType::CustomEmoji(6001),
        },
        Entity {
            start: 8,
            end: 12,
            kind: EntityType::CustomEmoji(5003),
        },
        Entity {
            start: 4,
            end: 11,
            kind: EntityType::Spoiler,
        },
    ]
    .into();
    m.reactions = vec![
        Reaction {
            key: ReactionKey::Custom(5001),
            order: None,
            count: 8,
        },
        Reaction {
            key: ReactionKey::Custom(6101),
            order: None,
            count: 2,
        },
        Reaction {
            key: ReactionKey::Custom(6002),
            order: None,
            count: 0,
        },
    ]
    .into();
    assert_eq!(stickers::source_ids(&m), vec![5001, 6101]);
    m.protected = true;
    assert!(stickers::source_ids(&m).is_empty());
    m.protected = false;
    w.d.histories.get_mut(&chat).unwrap().upsert(m);
    let count = w.d.histories[&chat].len();
    w.size = vec2(420., 560.);
    w.p.streamer = true;
    w.d.message_emojis(chat, 541, &w.p);
    assert!(matches!(w.d.sheet, Sheet::None));
    w.p.streamer = false;
    w.d.message_emojis(chat, 541, &w.p);
    for _ in 0..3 {
        w.frame(vec![]);
    }
    assert_eq!(w.d.stickers.data.sources.len(), 2);
    w.click(pos2(111., 343.));
    assert_eq!(w.d.stickers.data.info.as_ref().unwrap().id, 1805);
    w.click(pos2(50., 215.));
    assert_eq!(w.d.stickers.data.sources.len(), 2);
    w.click(pos2(106., 264.));
    assert_eq!(
        w.d.stickers.data.info.as_ref().unwrap().link().unwrap(),
        "https://t.me/addemoji/paperemoji"
    );
    assert!(w.d.stickers.data.info.as_ref().unwrap().installed);
    w.click(pos2(332., 215.));
    w.click(pos2(111., 506.));
    assert!(w.d.stickers.data.info.as_ref().unwrap().installed);
    w.click(pos2(332., 215.));
    w.click(pos2(311., 505.));
    assert!(!w.d.stickers.data.info.as_ref().unwrap().installed);
    assert_eq!(w.d.histories[&chat].len(), count);
    assert!(w.d.draft.empty());
}
#[test]
fn closing_gallery_drops_delayed_reads_and_cannot_apply_an_old_pack() {
    use crate::telegram::Shelf;
    let mut w = Window::new();
    w.d.open_shelf(Shelf::EmojiSources(vec![5001]));
    let t = w.d.stickers.pending.unwrap();
    w.d.sheet = Sheet::None;
    w.d.close_shelf();
    assert!(!w.d.queue.iter().any(|(ticket, _)| *ticket == t));
    w.d.open_shelf(Shelf::Pack("paper1".into()));
    w.frame(vec![]);
    assert_eq!(w.d.stickers.data.info.as_ref().unwrap().slug, "paper1");
    w.key(Key::Escape, Mods::NONE);
    assert!(w.d.stickers.data.info.is_none() && w.d.stickers.data.items.is_empty());
}

#[test]
fn shared_theme_requires_two_clicks_after_preview_and_respects_local_override() {
    let mut w = Window::new();
    let chat = w.d.active.unwrap();
    let base = w.p.style();
    let local = ChatStyle {
        palette: Palette::Stone,
        ..Default::default()
    };
    w.d.local.styles.insert(chat, local);
    w.size = vec2(420., 560.);
    let current = |w: &Window| {
        let Ok(Reply::ThemePage(page)) = w.d.demo_themes(chat, None) else {
            panic!()
        };
        page.current
    };
    w.d.open_shared(chat, &w.p);
    for _ in 0..4 {
        w.frame(vec![]);
    }
    w.click(pos2(204., 341.));
    w.click(pos2(324., 110.));
    w.click(pos2(306., 505.));
    assert_eq!(current(&w), SharedKey::Plain);
    assert!(matches!(w.d.sheet, Sheet::SharedTheme(_)));
    w.click(pos2(118., 505.));
    assert_eq!(current(&w), SharedKey::Plain);
    w.click(pos2(306., 505.));
    w.click(pos2(306., 505.));
    assert_eq!(current(&w), SharedKey::Emoji("🌸".into()));
    assert_eq!(w.p.style(), base);
    assert_eq!(w.d.local.styles[&chat], local);
    w.d.open_shared(chat, &w.p);
    for _ in 0..3 {
        w.frame(vec![]);
    }
    w.click(pos2(78., 332.));
    w.click(pos2(306., 505.));
    w.d.theme_notice(chat);
    w.click(pos2(306., 505.));
    assert!(!matches!(w.d.sheet, Sheet::None));
    assert!(
        !w.d.pending
            .values()
            .any(|v| matches!(v, Request::ApplyTheme(_)))
    );
}
#[test]
fn shared_color_mode_preserves_viewport_when_browsing() {
    let mut w = Window::new();
    w.wheel(36.);
    for _ in 0..126 {
        w.frame(vec![]);
    }
    let (id, dy) = w.d.viewport.anchor().unwrap();
    w.d.preview_theme("themed", &w.p);
    for _ in 0..10 {
        w.frame(vec![]);
    }
    let after = w.d.viewport.anchor().unwrap();
    assert_eq!(after.0, id);
    assert!((after.1 - dy).abs() < 2.);
    w.p.shared_themes = false;
    w.frame(vec![]);
    assert_eq!(w.d.viewport.anchor().unwrap().0, id);
}

#[test]
fn accent_editor_on_small_windows_can_preview_cancel_reopen_and_clear() {
    let mut w = Window::new();
    let me = w.d.me;
    w.size = vec2(420., 560.);
    w.d.open_accents(me, &w.p);
    for _ in 0..4 {
        w.frame(vec![]);
    }
    assert!(matches!(w.d.sheet,Sheet::Accents(c) if c==me));
    w.click(pos2(244., 112.));
    w.click(pos2(97., 303.));
    w.click(pos2(268., 424.));
    w.click(pos2(289., 509.));
    assert!(w.d.chats[&me].paint.is_none());
    w.click(pos2(104., 509.));
    assert!(w.d.chats[&me].paint.is_none());
    w.click(pos2(289., 509.));
    w.click(pos2(289., 509.));
    for _ in 0..2 {
        w.frame(vec![]);
    }
    let ink = w.d.chats[&me].ink(true).unwrap();
    assert_eq!(ink.id, Some(10));
    assert_eq!(ink.pattern, Some(5005));
    assert!(w.d.chats[&me].ink(false).is_none());
    assert!(matches!(w.d.sheet, Sheet::None));
    w.d.open_accents(me, &w.p);
    for _ in 0..4 {
        w.frame(vec![]);
    }
    w.click(pos2(244., 112.));
    w.click(pos2(55., 303.));
    w.click(pos2(55., 424.));
    w.click(pos2(289., 509.));
    w.click(pos2(289., 509.));
    for _ in 0..2 {
        w.frame(vec![]);
    }
    assert!(w.d.chats[&me].paint.is_none());
}

#[test]
fn accent_group_rights_and_private_mode_are_rechecked_on_submit() {
    let mut w = Window::new();
    let chat = -201;
    w.size = vec2(420., 560.);
    w.d.open_accents(chat, &w.p);
    for _ in 0..4 {
        w.frame(vec![]);
    }
    w.click(pos2(100., 303.));
    w.click(pos2(292., 507.));
    w.d.chats.get_mut(&chat).unwrap().can_manage = false;
    w.click(pos2(292., 507.));
    assert!(w.d.chats[&chat].paint.is_none());
    assert!(matches!(w.d.sheet, Sheet::Accents(_)));
    w.p.streamer = true;
    w.frame(vec![]);
    assert!(!matches!(w.d.sheet, Sheet::Accents(_)));
    w.d.open_accents(w.d.me, &w.p);
    assert!(!matches!(w.d.sheet, Sheet::Accents(_)));
    assert!(
        !w.d.queue
            .iter()
            .any(|(_, r)| matches!(r, Request::ApplyAccent(_) | Request::Accents(_)))
    );
}

#[test]
fn accent_editor_retains_unsaved_selections_until_confirmed() {
    let mut w = Window::new();
    let me = w.d.me;
    w.size = vec2(420., 560.);
    w.d.open_accents(me, &w.p);
    for _ in 0..4 {
        w.frame(vec![]);
    }
    w.click(pos2(100., 303.));
    w.click(pos2(244., 112.));
    w.click(pos2(145., 303.));
    w.click(pos2(104., 112.));
    w.click(pos2(289., 509.));
    assert!(w.d.chats[&me].paint.is_none());
    w.click(pos2(289., 509.));
    for _ in 0..2 {
        w.frame(vec![]);
    }
    assert_eq!(w.d.chats[&me].ink(false).unwrap().id, Some(0));
    assert!(w.d.chats[&me].ink(true).is_none());
}

#[test]
fn call_history_opening_filtering_paging_and_jumping_to_an_entry() {
    let mut w = Window::new();
    w.size = vec2(420., 544.);
    w.d.open_calls(None, false);
    for _ in 0..4 {
        w.frame(vec![]);
    }
    let first = w.d.calls.shown_calls()[0];
    assert_eq!(w.d.calls.shown_calls().len(), 40);
    w.click(pos2(190., 506.));
    w.frame(vec![]);
    assert_eq!(w.d.calls.shown_calls().len(), 80);
    w.click(pos2(141., 158.));
    w.frame(vec![]);
    let missed = w.d.calls.shown_calls();
    assert!(!missed.is_empty() && missed.iter().all(|v| v.call.missed()));
    w.click(pos2(245., 159.));
    w.frame(vec![]);
    let video = w.d.calls.shown_calls();
    assert!(!video.is_empty() && video.iter().all(|v| v.call.video));
    w.click(pos2(57., 158.));
    w.frame(vec![]);
    w.click(pos2(158., 217.));
    for _ in 0..3 {
        w.frame(vec![]);
    }
    assert!(matches!(w.d.sheet, Sheet::None));
    assert_eq!(w.d.active, Some(first.chat));
    let msg = w.d.histories[&first.chat].get(first.id).unwrap();
    assert!(msg.service && msg.text == first.call.label());
    assert!(w.d.calls.shown_calls().is_empty());
}
#[test]
fn journal_local_search_live_deletion_and_streamer_mode_leave_no_entries() {
    let mut w = Window::new();
    w.size = vec2(420., 544.);
    w.d.local.aliases.insert(101, "Южный берег".into());
    w.d.open_calls(None, false);
    for _ in 0..4 {
        w.frame(vec![]);
    }
    let row = w.d.calls.shown_calls()[0];
    w.click(pos2(150., 110.));
    w.frame(vec![E::Text("юЖнЫй".into())]);
    let shown = w.d.calls.shown_calls();
    assert!(!shown.is_empty() && shown.iter().all(|v| v.chat == 101));
    w.d.event(Wire::Deleted(None, vec![row.id]), &w.ctx, &w.p);
    w.frame(vec![]);
    assert!(!w.d.calls.shown_calls().iter().any(|v| v.id == row.id));
    w.p.streamer = true;
    w.frame(vec![]);
    assert!(w.d.calls.shown_calls().is_empty());
    assert!(!matches!(w.d.sheet, Sheet::Calls));
}

#[test]
fn call_confirmation_uses_two_steps_and_the_mini_bar_can_hang_up() {
    let mut w = Window::new();
    w.size = vec2(420., 560.);
    w.frame(vec![]);
    w.click(pos2(308., 33.));
    assert!(matches!(w.d.sheet, Sheet::Voice(101)));
    assert!(!w.d.in_call());
    w.key(Key::Escape, Mods::NONE);
    assert!(!w.d.in_call());
    w.d.open_voice(101, &w.p);
    w.frame(vec![]);
    w.frame(vec![]);
    w.click(pos2(101., 434.));
    w.click(pos2(210., 434.));
    let live = w.d.voice.current().unwrap();
    assert!(live.control.muted() && live.control.accepted() && live.outgoing);
    assert!(live.symbols.is_some());
    assert_eq!(live.phase, crate::telegram::VoicePhase::Talking);
    w.click(pos2(372., 73.));
    assert!(matches!(w.d.sheet, Sheet::None));
    w.click(pos2(345., 25.));
    assert!(!live.control.muted());
    w.click(pos2(300., 25.));
    assert!(!live.control.speaker());
    w.click(pos2(390., 25.));
    assert!(!w.d.in_call() && live.control.stopped());
    assert!(w.d.queue.is_empty());
}

#[test]
fn accepting_a_call_requires_a_click_and_lock_streamer_or_desk_drop_stop_it() {
    use crate::telegram::{VoiceCall, VoiceControl, VoiceEvent, VoicePhase};
    for stop in 0..3 {
        let mut w = Window::new();
        let c = VoiceControl::default();
        w.p.incoming_calls = true;
        w.p.join_muted = true;
        w.d.event(
            Wire::Voice(VoiceEvent::State(VoiceCall {
                peer: 101,
                outgoing: false,
                control: c.clone(),
                phase: VoicePhase::Incoming,
                started: None,
                symbols: None,
                remote_muted: false,
            })),
            &w.ctx,
            &w.p,
        );
        w.frame(vec![]);
        w.frame(vec![]);
        assert!(matches!(w.d.sheet, Sheet::Voice(101)));
        assert!(!c.accepted() && c.muted());
        w.key(Key::Enter, Mods::NONE);
        assert!(!c.accepted());
        w.click(pos2(729., 561.));
        assert!(c.accepted());
        w.d.record(&w.ctx, 101);
        assert!(!matches!(w.d.sheet, Sheet::Record(_)));
        w.d.open_round(101, &w.p);
        assert!(!matches!(w.d.sheet, Sheet::RecordRound(_)));
        match stop {
            0 => w.d.hide_for_lock(&w.ctx, None, &w.p),
            1 => {
                w.p.streamer = true;
                w.frame(vec![])
            }
            _ => drop(w),
        }
        assert!(c.stopped());
    }
}
#[test]
fn incoming_calls_disabled_by_default_and_ignore_unrelated_completions() {
    use crate::telegram::{VoiceCall, VoiceControl, VoiceEvent, VoicePhase};
    let mut w = Window::new();
    assert!(!w.p.incoming_calls);
    let c = VoiceControl::default();
    w.d.event(
        Wire::Voice(VoiceEvent::State(VoiceCall {
            peer: 101,
            outgoing: false,
            control: c.clone(),
            phase: VoicePhase::Incoming,
            started: None,
            symbols: None,
            remote_muted: false,
        })),
        &w.ctx,
        &w.p,
    );
    assert!(c.stopped() && !w.d.in_call());
    w.d.demo_call("voice-live", &w.p);
    w.d.event(Wire::Voice(VoiceEvent::End(c, "тест")), &w.ctx, &w.p);
    assert!(w.d.in_call());
    assert!(!w.d.can_dial(&w.d.chats[&w.d.me], &w.p));
}

#[test]
fn journal_redial_opens_only_a_confirmation_and_keeps_current_chat() {
    let mut w = Window::new();
    w.size = vec2(420., 544.);
    let before = w.d.active;
    w.d.open_calls(None, false);
    for _ in 0..4 {
        w.frame(vec![])
    }
    let first = w.d.calls.shown_calls()[0];
    w.click(pos2(316., 216.));
    assert!(matches!(w.d.sheet,Sheet::Voice(peer) if first.chat==peer));
    assert_eq!(before, w.d.active);
    assert!(!w.d.in_call());
    w.key(Key::Escape, Mods::NONE);
    assert!(matches!(w.d.sheet, Sheet::None));
}

#[test]
fn video_controls_are_explicit_and_the_camera_stays_off_after_hiding_the_window() {
    let mut w = Window::new();
    w.size = vec2(420., 560.);
    w.d.demo_call("call-video-incoming", &w.p);
    w.frame(vec![]);
    w.frame(vec![]);
    let c = w.d.voice.current().unwrap().control;
    assert!(c.video() && !c.camera() && !c.accepted());
    w.click(pos2(346., 476.));
    assert!(c.accepted() && !c.camera() && c.showing());
    w.click(pos2(165., 476.));
    assert!(c.camera());
    w.click(pos2(375., 48.));
    assert!(matches!(w.d.sheet, Sheet::None));
    w.click(pos2(255., 25.));
    assert!(!c.camera());
    w.click(pos2(255., 25.));
    assert!(c.camera());
    w.d.background(&w.ctx, &w.p, None);
    w.frame(vec![]);
    assert!(!c.camera() && c.accepted());
    w.click(pos2(390., 25.));
    assert!(c.stopped() && !c.camera());
}
#[test]
fn outgoing_video_needs_confirmation_and_can_start_with_camera_off() {
    let mut w = Window::new();
    w.size = vec2(420., 560.);
    w.d.open_video_call(101, &w.p);
    w.frame(vec![]);
    w.frame(vec![]);
    assert!(w.d.video_sheet() && !w.d.in_call());
    w.click(pos2(165., 475.));
    assert!(!w.d.in_call());
    w.click(pos2(346., 475.));
    let c = w.d.voice.current().unwrap().control;
    assert!(c.video() && c.accepted() && !c.camera());
    w.click(pos2(346., 475.));
    assert!(c.stopped());
}

#[test]
fn wallpaper_changes_go_through_confirmation_and_keep_local_style() {
    let mut w = Window::new();
    let id = w.d.active.unwrap();
    w.size = vec2(420., 544.);
    let local = ChatStyle {
        palette: Palette::Stone,
        ..Default::default()
    };
    w.d.local.styles.insert(id, local);
    w.d.open_papers(id, None, &w.p);
    for _ in 0..4 {
        w.frame(vec![]);
    }
    let current = |w: &Window| {
        let Ok(Reply::Papers(page, _)) = w.d.demo_papers(id, None) else {
            panic!()
        };
        page.wall.current
    };
    assert!(current(&w).is_none());
    w.click(pos2(249., 319.));
    w.click(pos2(306., 505.));
    assert!(matches!(w.d.sheet, Sheet::Papers(_)));
    assert!(current(&w).is_none());
    w.click(pos2(86., 505.));
    assert!(current(&w).is_none());
    w.click(pos2(306., 505.));
    w.click(pos2(306., 505.));
    assert!(matches!(w.d.sheet, Sheet::None));
    assert_eq!(current(&w).as_ref().unwrap().colors.len(), 4);
    assert_eq!(w.d.local.styles[&id], local);
    w.d.open_papers(id, None, &w.p);
    for _ in 0..3 {
        w.frame(vec![]);
    }
    w.click(pos2(162., 322.));
    w.click(pos2(305., 505.));
    w.click(pos2(305., 505.));
    assert!(current(&w).is_none());
    assert_eq!(w.d.local.styles[&id], local);
}
#[test]
fn wallpaper_invite_is_read_only_until_confirmation_and_cancels_on_remote_change() {
    let mut w = Window::new();
    w.size = vec2(420., 544.);
    let chat = w.d.active.unwrap();
    w.d.preview_paper("papers-service", &w.p);
    let id = w.d.histories[&chat].latest().unwrap().id;
    let before = w.d.histories[&chat]
        .get(id)
        .unwrap()
        .meta
        .wallpaper
        .clone()
        .unwrap();
    w.d.open_papers(chat, Some(id), &w.p);
    for _ in 0..3 {
        w.frame(vec![]);
    }
    w.click(pos2(305., 505.));
    w.d.theme_notice(chat);
    w.frame(vec![]);
    assert!(
        !w.d.queue
            .iter()
            .any(|(_, r)| matches!(r, Request::ApplyPaper(_)))
    );
    w.d.open_papers(chat, Some(id), &w.p);
    for _ in 0..3 {
        w.frame(vec![]);
    }
    w.click(pos2(305., 505.));
    w.click(pos2(305., 505.));
    let Ok(Reply::Papers(page, _)) = w.d.demo_papers(chat, None) else {
        panic!()
    };
    assert_eq!(page.wall.current.as_ref(), Some(&*before));
    w.p.streamer = true;
    w.d.open_papers(chat, Some(id), &w.p);
    w.frame(vec![]);
    assert!(matches!(w.d.sheet, Sheet::None));
}
#[test]
fn wallpaper_library_can_preview_photos_and_discards_editor_when_hidden() {
    let mut w = Window::new();
    w.size = vec2(420., 544.);
    let id = w.d.active.unwrap();
    w.d.preview_paper("papers-photo", &w.p);
    for _ in 0..8 {
        w.frame(vec![]);
    }
    w.click(pos2(332., 265.));
    w.frame(vec![]);
    w.click(pos2(366., 366.));
    w.click(pos2(306., 506.));
    w.click(pos2(306., 506.));
    let Ok(Reply::Papers(page, _)) = w.d.demo_papers(id, None) else {
        panic!()
    };
    let selected = page.wall.current.as_ref().unwrap();
    assert!(selected.photo() && selected.blur);
    w.d.open_papers(id, None, &w.p);
    w.frame(vec![]);
    w.p.streamer = true;
    w.frame(vec![]);
    assert!(!matches!(w.d.sheet, Sheet::Papers(_)));
}
#[test]
fn redial_uses_the_call_type_and_never_starts_the_camera_from_the_journal() {
    let mut w = Window::new();
    w.size = vec2(420., 544.);
    w.d.open_calls(None, false);
    for _ in 0..4 {
        w.frame(vec![]);
    }
    let third = w.d.calls.shown_calls()[2];
    assert!(third.call.video);
    w.click(pos2(316., 356.));
    assert!(matches!(w.d.sheet,Sheet::Voice(peer)if peer==third.chat));
    assert!(w.d.video_sheet());
    assert!(!w.d.in_call());
}

#[test]
fn group_emoji_is_available_without_premium_only_in_the_attached_chat() {
    let mut w = Window::new();
    w.size = vec2(870., 724.);
    let peer = w.d.active.unwrap();
    w.d.demo_group_editor("group-set-use", &w.p);
    for _ in 0..4 {
        w.frame(vec![]);
    }
    assert!(!w.d.chats[&w.d.me].premium);
    let chat = w.d.active.unwrap();
    assert_eq!(chat, -201);
    assert_eq!(w.d.stickers.data.attached.unwrap().chat, chat);
    let doc = w.d.stickers.data.items[22].custom.clone().unwrap();
    assert!(!doc.free);
    w.click(pos2(581., 434.));
    assert!(matches!(w.d.sheet, Sheet::None));
    assert!(
        w.d.draft
            .entities
            .iter()
            .any(|v| matches!(v.kind,EntityType::CustomEmoji(id) if id==doc.id))
    );
    w.d.select(peer);
    w.d.open_link("https://t.me/addemoji/paperemoji".into());
    for _ in 0..4 {
        w.frame(vec![]);
    }
    assert!(w.d.stickers.data.attached.is_none());
    w.click(pos2(581., 434.));
    assert!(w.d.draft.empty() && matches!(w.d.sheet, Sheet::Stickers));
}
#[test]
fn group_association_cannot_be_saved_after_a_rights_change_or_switching_groups() {
    let mut w = Window::new();
    w.size = vec2(420., 544.);
    let original = w.d.active.unwrap();
    w.d.demo_group_editor("group-set-apply", &w.p);
    for _ in 0..4 {
        w.frame(vec![]);
    }
    let key = crate::telegram::AttachedSet {
        chat: -201,
        id: 1600,
        emojis: false,
    };
    assert!(w.d.demo_attached(key).is_ok());
    w.d.chats.get_mut(&-201).unwrap().can_manage = false;
    w.click(pos2(278., 504.));
    assert!(w.d.demo_attached(key).is_ok());
    w.d.select(original);
    w.frame(vec![]);
    assert!(!matches!(w.d.sheet, Sheet::GroupSets(_)));
    assert!(w.d.demo_attached(key).is_err());
    assert!(
        !w.d.queue
            .iter()
            .any(|(_, req)| matches!(req,Request::GroupSets(op)if !op.read()))
    );
}

#[test]
fn group_set_changes_require_confirmation_and_leave_the_personal_subscription_intact() {
    let mut w = Window::new();
    w.size = vec2(420., 544.);
    let first = crate::telegram::AttachedSet {
        chat: -201,
        id: 1600,
        emojis: false,
    };
    let second = crate::telegram::AttachedSet { id: 1601, ..first };
    w.d.demo_group_editor("group-sets", &w.p);
    for _ in 0..3 {
        w.frame(vec![]);
    }
    w.click(pos2(95., 359.));
    for _ in 0..3 {
        w.frame(vec![]);
    }
    assert!(w.d.demo_attached(first).is_ok() && w.d.demo_attached(second).is_err());
    w.click(pos2(91., 506.));
    w.frame(vec![]);
    assert!(w.d.demo_attached(first).is_ok());
    w.click(pos2(99., 361.));
    for _ in 0..2 {
        w.frame(vec![]);
    }
    w.click(pos2(287., 504.));
    assert!(matches!(w.d.sheet, Sheet::None));
    assert!(w.d.demo_attached(first).is_err() && w.d.demo_attached(second).is_ok());
    w.d.open_group_sets(-201, false, &w.p);
    for _ in 0..3 {
        w.frame(vec![]);
    }
    w.click(pos2(365., 214.));
    assert!(w.d.demo_attached(second).is_ok());
    w.click(pos2(287., 504.));
    assert!(w.d.demo_attached(second).is_err());
    w.d.open_shelf(crate::telegram::Shelf::Packs);
    for _ in 0..3 {
        w.frame(vec![]);
    }
    assert!(
        w.d.stickers
            .data
            .packs
            .iter()
            .any(|p| p.id == 1601 && p.installed)
    );
}

#[test]
fn lettering_is_staged_and_escape_returns_to_the_form_before_settings() {
    let mut w = Window::new();
    w.size = vec2(420., 560.);
    assert!(
        Desk::settings_catalog()
            .any(|(p, n)| matches!(p, SettingsPage::Appearance) && n == "Шрифт и интервалы")
    );
    let initial = w.p.lettering.clone();
    w.d.demo_type("code-font", &mut w.p);
    for _ in 0..4 {
        w.frame(vec![]);
    }
    w.key(Key::Escape, Mods::NONE);
    assert!(matches!(w.d.sheet, Sheet::Lettering));
    assert_eq!(w.p.lettering, initial);
    w.key(Key::Escape, Mods::NONE);
    assert!(matches!(w.d.sheet, Sheet::Settings));
    assert!(matches!(w.d.settings_page, SettingsPage::Appearance));
    assert_eq!(w.p.lettering, initial);
    w.d.demo_type("typography-max", &mut w.p);
    for _ in 0..4 {
        w.frame(vec![]);
    }
    w.click(pos2(85., 506.));
    assert!(matches!(w.d.sheet, Sheet::Settings));
    assert_eq!(w.p.lettering, initial);
    w.d.demo_type("typography-max", &mut w.p);
    for _ in 0..4 {
        w.frame(vec![]);
    }
    w.click(pos2(322., 506.));
    assert!(matches!(w.d.sheet, Sheet::Settings));
    assert_eq!(w.p.font_size, 24.);
    assert!(w.p.lettering.heavier);
    assert_eq!(w.p.lettering.families.body, "Georgia");
    assert_eq!(w.p.lettering.families.code, "Consolas");
    assert_eq!(w.p.lettering.spacing, 15);
    assert_eq!(w.p.lettering.leading, 180);
    w.d.open_lettering(&w.p);
    for _ in 0..4 {
        w.frame(vec![]);
    }
    w.click(pos2(194., 506.));
    assert_eq!(w.p.font_size, 24.);
    w.click(pos2(322., 506.));
    assert_eq!(w.p.font_size, 15.);
    assert_eq!(w.p.lettering, initial);
}

#[test]
fn huge_wrapped_draft_follows_edits_and_reflow_but_not_manual_scroll() {
    let mut w = Window::new();
    w.size = vec2(420., 560.);
    w.d.demo_type("type-chat-max", &mut w.p);
    let visible = |w: &Window| {
        let (clip, caret) = w.d.editor.caret_screen.unwrap();
        assert!(
            caret.top() >= clip.top() - 1. && caret.bottom() <= clip.bottom() + 1.,
            "{clip:?} {caret:?}"
        );
    };
    for _ in 0..7 {
        w.frame(vec![]);
    }
    visible(&w);
    w.frame(vec![
        E::PointerMoved(pos2(147., 460.)),
        E::MouseWheel {
            delta: vec2(0., 19.),
            unit: MouseWheelUnit::Line,
            source: MouseWheelSource::Wheel,
            phase: TouchPhase::Move,
            modifiers: Mods::NONE,
        },
    ]);
    for _ in 0..34 {
        w.frame(vec![]);
    }
    let (clip, caret) = w.d.editor.caret_screen.unwrap();
    assert!(caret.bottom() > clip.bottom() + 20., "{clip:?} {caret:?}");
    w.key(Key::ArrowLeft, Mods::NONE);
    for _ in 0..5 {
        w.frame(vec![]);
    }
    visible(&w);
    w.size.x = 512.;
    for _ in 0..5 {
        w.frame(vec![]);
    }
    visible(&w);
    w.frame(vec![E::Text(" новый текст".into())]);
    for _ in 0..5 {
        w.frame(vec![]);
    }
    visible(&w);
    assert!(w.d.draft.text.contains("новый текст"));
}

#[test]
fn schedule_remind_start_then_end_are_separate_room_actions() {
    let mut w = Window::new();
    w.size = vec2(420., 560.);
    w.d.demo_room("room-new");
    for _ in 0..4 {
        w.frame(vec![]);
    }
    let info = |w: &Window| w.d.viewed_room().unwrap().info.clone();
    let review = pos2(294., 506.);
    w.click(pos2(110., 506.));
    w.click(review);
    assert!(w.d.room_confirming());
    assert!(info(&w).is_none());
    w.key(Key::Escape, Mods::NONE);
    assert!(!w.d.room_confirming() && matches!(w.d.sheet, Sheet::Room(-201)));
    w.click(review);
    w.click(review);
    assert!(info(&w).unwrap().scheduled.is_some());
    w.click(pos2(107., 450.));
    assert!(info(&w).unwrap().subscribed);
    w.click(pos2(298., 450.));
    assert!(w.d.room_confirming());
    assert!(info(&w).unwrap().scheduled.is_some());
    w.click(review);
    assert!(info(&w).unwrap().scheduled.is_none());
    assert!(w.d.chats[&-201].room_active);
    assert!(!w.d.in_call());
    w.click(pos2(268., 505.));
    assert!(w.d.room_confirming());
    assert!(info(&w).is_some());
    w.click(pos2(99., 505.));
    assert!(info(&w).is_some());
    w.click(pos2(268., 505.));
    w.click(review);
    assert!(info(&w).is_none());
    assert!(!w.d.chats[&-201].room_active);
}
#[test]
fn group_call_late_end_and_membership_changes_cannot_overwrite_a_different_call() {
    use crate::telegram::{RoomChange, RoomPulse};
    let mut w = Window::new();
    w.d.demo_room("room-end");
    w.frame(vec![]);
    let id = w.d.viewed_room().unwrap().id().unwrap();
    let end = |id| {
        Wire::Room(Box::new(RoomPulse {
            chat: None,
            id,
            change: RoomChange::End,
        }))
    };
    w.d.event(end(id + 1), &w.ctx, &w.p);
    assert!(w.d.room_confirming());
    w.d.event(end(id), &w.ctx, &w.p);
    assert!(w.d.viewed_room().unwrap().guests.is_empty());
    assert!(!w.d.room_confirming());
    assert!(!w.d.chats[&-201].room_active);
    w.p.streamer = true;
    w.frame(vec![]);
    assert!(w.d.viewed_room().is_none());
    assert!(matches!(w.d.sheet, Sheet::None));
    w.d.open_room(-201, &w.p);
    assert!(w.d.viewed_room().is_none());
}

#[test]
fn group_join_uses_selected_identity_is_muted_and_cuts_off_on_privacy_mode() {
    let mut w = Window::new();
    w.size = vec2(420., 560.);
    w.d.demo_room("room");
    for _ in 0..4 {
        w.frame(vec![]);
    }
    assert!(!w.d.in_call());
    w.click(pos2(210., 451.));
    w.click(pos2(165., 251.));
    assert!(!w.d.in_call());
    w.click(pos2(282., 502.));
    let join = w.d.room_control().unwrap();
    assert_eq!(join.actor, -201);
    assert!(!join.control.speaking());
    assert!(w.d.in_call() && join.control.speaker());
    assert!(!w.d.can_dial(&w.d.chats[&101], &w.p));
    w.click(pos2(233., 442.));
    assert!(join.control.speaking());
    w.click(pos2(319., 442.));
    assert!(!join.control.speaker());
    w.key(Key::Escape, Mods::NONE);
    assert!(matches!(w.d.sheet, Sheet::None));
    assert!(w.d.in_call());
    w.click(pos2(420. - 76., 25.));
    assert!(!join.control.speaking());
    w.p.streamer = true;
    w.frame(vec![]);
    assert!(join.control.stopped());
    assert!(!w.d.in_call());
}
#[test]
fn broadcast_listeners_can_raise_their_hand_and_leave_without_ending_the_call() {
    let mut w = Window::new();
    w.size = vec2(420., 560.);
    w.d.demo_room("room-listening");
    for _ in 0..4 {
        w.frame(vec![]);
    }
    let session = w.d.room_control().unwrap();
    assert!(!session.control.can_speak());
    w.click(pos2(233., 442.));
    assert!(!session.control.wants_mic());
    w.click(pos2(276., 442.));
    assert!(session.control.hand());
    w.click(pos2(362., 442.));
    assert!(!w.d.in_call());
    assert!(session.control.stopped());
    assert_eq!(w.d.viewed_room().unwrap().id(), Some(session.id));
}

#[test]
fn group_video_follows_the_visible_tiles_and_tray_stops_only_the_video() {
    let mut w = Window::new();
    w.size = vec2(420., 560.);
    w.d.demo_room("room-live");
    for _ in 0..3 {
        w.frame(vec![]);
    }
    let join = w.d.room_control().unwrap();
    assert!(w.d.room_feeds().is_empty());
    w.click(pos2(316., 223.));
    w.frame(vec![]);
    let grid = w.d.room_feeds();
    assert_eq!(grid.len(), 3);
    assert!(grid.iter().all(|v| v.showing() && !v.camera()));
    w.click(pos2(309., 203.));
    w.frame(vec![]);
    let focus = w.d.room_feeds();
    assert_eq!(focus.len(), 1);
    assert!(grid.iter().all(|v| v.stopped()));
    w.key(Key::ArrowRight, Mods::NONE);
    w.frame(vec![]);
    assert_eq!(w.d.room_feeds().len(), 1);
    assert!(focus[0].stopped());
    w.key(Key::Escape, Mods::NONE);
    w.frame(vec![]);
    assert_eq!(w.d.room_feeds().len(), 3);
    w.key(Key::Escape, Mods::NONE);
    w.frame(vec![]);
    assert!(!w.d.watching_room(join.chat));
    w.click(pos2(131., 326.));
    w.frame(vec![]);
    let screen = w.d.room_feeds();
    assert_eq!(screen.len(), 1);
    w.d.background(&w.ctx, &w.p, None);
    assert!(screen[0].stopped() && w.d.room_feeds().is_empty());
    assert!(w.d.in_call() && !join.control.stopped() && !join.control.speaking());
}

#[test]
fn group_camera_cancel_recording_and_tray_revoke_local_consent() {
    use crate::telegram::{RoomChange, RoomPulse};
    let mut w = Window::new();
    w.size = vec2(420., 560.);
    w.d.demo_room("room-live");
    for _ in 0..3 {
        w.frame(vec![]);
    }
    let j = w.d.room_control().unwrap();
    let ctl = &j.control;
    let cam = pos2(190., 442.);
    let ok = pos2(282., 504.);
    w.click(cam);
    assert!(!ctl.wants_camera() && ctl.camera().is_none());
    w.key(Key::Escape, Mods::NONE);
    w.click(cam);
    w.click(ok);
    w.frame(vec![]);
    let preview = ctl.camera().expect("consent");
    assert!(preview.camera() && !ctl.wants_mic());
    let mut info = w.d.viewed_room().unwrap().info.clone().unwrap();
    info.version += 1;
    info.recording = true;
    w.d.event(
        Wire::Room(Box::new(RoomPulse {
            id: j.id,
            chat: Some(j.chat),
            change: RoomChange::Info(info),
        })),
        &w.ctx,
        &w.p,
    );
    assert!(preview.stopped() && !ctl.wants_camera() && ctl.recording());
    w.frame(vec![]);
    w.click(cam);
    w.click(ok);
    w.frame(vec![]);
    let active = ctl.camera().unwrap();
    assert!(active.camera());
    w.d.background(&w.ctx, &w.p, None);
    assert!(active.stopped() && !ctl.wants_camera() && w.d.in_call());
    w.frame(vec![]);
    assert!(ctl.camera().is_none());
}
#[test]
fn group_camera_banner_always_allows_turning_it_off() {
    let mut w = Window::new();
    w.size = vec2(420., 560.);
    w.d.demo_room("room-camera-bar");
    for _ in 0..3 {
        w.frame(vec![]);
    }
    let j = w.d.room_control().unwrap();
    let device = j.control.camera().unwrap();
    assert!(device.camera());
    w.click(pos2(296., 26.));
    assert!(device.stopped() && !j.control.wants_camera());
    assert!(w.d.in_call());
}

#[test]
fn group_presentation_requires_review_and_has_stop_controls_in_both_views() {
    let mut w = Window::new();
    w.size = vec2(420., 560.);
    w.d.demo_room("room-live");
    for _ in 0..3 {
        w.frame(vec![]);
    }
    let ctl = w.d.room_control().unwrap().control;
    let share = pos2(362., 168.);
    let agree = pos2(281., 507.);
    w.click(share);
    assert!(ctl.display().is_none());
    w.click(pos2(110., 505.));
    assert!(ctl.display().is_none());
    w.click(share);
    w.click(agree);
    let first = ctl.display().unwrap();
    assert!(first.streaming() && !ctl.wants_mic() && !ctl.wants_camera());
    w.click(pos2(329., 115.));
    assert!(!first.active());
    w.click(share);
    w.click(agree);
    let second = ctl.display().unwrap();
    w.key(Key::Escape, Mods::NONE);
    w.frame(vec![]);
    assert!(second.streaming() && matches!(w.d.sheet, Sheet::None));
    w.click(pos2(292., 26.));
    assert!(!second.active() && w.d.in_call());
}
#[test]
fn group_share_is_not_background_capture() {
    let mut w = Window::new();
    w.d.demo_room("room-share");
    w.frame(vec![]);
    let ctl = w.d.room_control().unwrap().control;
    let token = ctl.display().unwrap();
    w.d.background(&w.ctx, &w.p, None);
    assert!(!token.active());
    assert!(w.d.in_call());
    w.frame(vec![]);
    assert!(ctl.display().is_none());
}

#[test]
fn translation_keyboard_search_chooses_a_localized_language_and_escape_goes_back() {
    let mut w = Window::new();
    w.size = vec2(420., 560.);
    w.d.translation_scene("translation", &w.p);
    for _ in 0..3 {
        w.frame(vec![]);
    }
    assert!(w.d.tools.translation.contains("кофейни"));
    w.key(Key::F, Mods::COMMAND | Mods::CTRL);
    w.frame(vec![E::Text("ҚАЗ".into())]);
    w.key(Key::Enter, Mods::NONE);
    assert_eq!(w.d.local.translation_language, "kk");
    assert!(w.d.tools.translation.contains("Көлге"));
    w.key(Key::F, Mods::COMMAND | Mods::CTRL);
    w.key(Key::Escape, Mods::NONE);
    assert!(matches!(w.d.sheet, Sheet::Translation(..)));
    w.key(Key::Escape, Mods::NONE);
    assert!(!w.d.sheet.open() && w.d.tools.translation.is_empty());
}

#[test]
fn show_translation_in_chat_and_restore_original_do_not_modify_history() {
    let mut w = Window::new();
    w.size = vec2(420., 560.);
    w.d.translation_scene("translation", &w.p);
    for _ in 0..3 {
        w.frame(vec![]);
    }
    w.click(pos2(300., 505.));
    assert!(!w.d.sheet.open() && w.d.tools.translation.is_empty());
    w.size = vec2(900., 690.);
    for _ in 0..3 {
        w.frame(vec![]);
    }
    let (id, original, body) = w.d.viewport.translated_row().unwrap();
    assert!(!original && body.contains("кофейни"));
    let c = w.d.active.unwrap();
    assert!(w.d.histories[&c].get(id).unwrap().text.contains("coffee"));
    let button = w
        .ctx
        .data_mut(|data| data.get_temp::<Rect>(Id::unique(("translation-switch", id))))
        .unwrap();
    assert!(
        Rect::from_min_size(Pos2::ZERO, w.size).contains(button.center()),
        "{button:?}"
    );
    w.click(button.center());
    let (id2, original, body) = w.d.viewport.translated_row().unwrap();
    assert_eq!(id, id2);
    assert!(original && body.contains("coffee"));
    assert!(w.d.histories[&c].get(id).unwrap().text.contains("coffee"));
    w.d.hide_for_lock(&w.ctx, None, &w.p);
    assert!(w.d.viewport.translated_row().is_none());
}

#[test]
fn auto_translation_controls_drive_the_detector_batch_and_return_to_original() {
    let mut w = Window::new();
    let c = w.d.active.unwrap();
    w.size = vec2(420., 560.);
    w.d.automatic_scene("translation-options", &w.p);
    for _ in 0..3 {
        w.frame(vec![]);
    }
    w.click(pos2(158., 189.));
    w.frame(vec![E::Text("de".into())]);
    w.key(Key::Enter, Mods::NONE);
    assert!(!w.d.local.translate_excluded.contains("de"));
    assert!(w.d.local.translate_excluded.contains("kk"));
    w.key(Key::Escape, Mods::NONE);
    assert!(matches!(w.d.sheet, Sheet::TranslateChat(_)));
    w.click(pos2(198., 504.));
    assert_eq!(
        w.d.local.translate_chats.get(&c).map(String::as_str),
        Some("ru")
    );
    assert!(!w.d.sheet.open());
    let current = w.d.histories[&c].latest().unwrap().id;
    let deadline = Instant::now() + Duration::from_secs(5);
    while !w.d.viewport.translation_shown(current) && Instant::now() < deadline {
        w.d.expedite_translation();
        w.frame(vec![]);
        std::thread::yield_now();
    }
    assert!(w.d.viewport.translation_shown(current));
    assert!(
        w.d.histories[&c]
            .get(current)
            .unwrap()
            .text
            .contains("send you")
    );
    w.click(pos2(313., 88.));
    assert!(!w.d.local.translate_chats.contains_key(&c));
    assert!(!w.d.viewport.translation_shown(current));
}
#[test]
fn synchronized_hint_never_changes_from_just_opening_or_dismissing_the_prompt() {
    let mut w = Window::new();
    let c = w.d.active.unwrap();
    w.size = vec2(420., 560.);
    w.d.automatic_scene("translation-options", &w.p);
    for _ in 0..3 {
        w.frame(vec![]);
    }
    w.click(pos2(151., 244.));
    w.key(Key::Escape, Mods::NONE);
    assert!(!w.d.info.as_ref().unwrap().translations_disabled);
    w.click(pos2(152., 243.));
    w.click(pos2(300., 504.));
    assert!(w.d.info.as_ref().unwrap().translations_disabled);
    assert!(!w.d.sheet.open() && !w.d.local.translate_chats.contains_key(&c));
}

impl Window {
    fn peek_scene(scene: &str) -> (Self, ChatId, MsgId, Pos2) {
        let mut w = Self::new();
        let c = w.d.active.unwrap();
        let o = Options {
            isolated: true,
            demo: true,
            scene: scene.to_owned(),
            ..Default::default()
        };
        w.d.initial_scene(&o, &mut w.p);
        for _ in 0..4 {
            w.frame(vec![])
        }
        let id = w.d.histories[&c].latest().unwrap().id - if scene == "peek-album" { 2 } else { 0 };
        let rect = w
            .ctx
            .data(|d| d.get_temp::<Rect>(Id::unique(("peek-item", c, id))))
            .unwrap();
        let pos = rect.center();
        w.frame(vec![E::PointerMoved(pos)]);
        (w, c, id, pos)
    }
    fn primary(&mut self, pos: Pos2, held: bool, mods: Mods) {
        self.frame(vec![
            E::ModifiersChanged(mods),
            E::PointerButton {
                pos,
                pressed: held,
                button: PointerButton::Primary,
                modifiers: mods,
            },
        ])
    }
    fn held(&mut self, pos: Pos2, id: MsgId) {
        self.primary(pos, true, Mods::NONE);
        assert_eq!(self.d.viewport.peeking(), None);
        self.time += 0.16;
        self.frame(vec![]);
        assert_eq!(self.d.viewport.peeking(), None);
        self.time += 0.2;
        self.frame(vec![]);
        assert_eq!(self.d.viewport.peeking(), Some(id));
    }
}

#[test]
fn hold_enlarges_the_exact_item_and_release_does_not_open_it_or_react() {
    for scene in [
        "peek-photo",
        "peek-round",
        "peek-album",
        "peek-gif",
        "peek-sticker",
    ] {
        let (mut w, c, id, pos) = Window::peek_scene(scene);
        w.held(pos, id);
        for _ in 0..4 {
            w.frame(vec![])
        }
        w.primary(pos, false, Mods::NONE);
        w.frame(vec![]);
        assert!(
            w.d.viewport.peeking().is_none() && !w.d.sheet.open() && w.d.movie.is_none(),
            "{scene}"
        );
        let m = w.d.histories[&c].get(id).unwrap();
        assert!(m.reactions.is_empty());
        if scene == "peek-round" {
            assert!(m.attention.playback)
        }
    }
}
#[test]
fn regular_click_and_alt_press_are_distinct_and_escape_retains_the_chat() {
    let (mut w, c, id, pos) = Window::peek_scene("peek-photo");
    w.click(pos);
    assert!(matches!(w.d.sheet,Sheet::Photo(chat,n)if chat==c&&n==id));
    w.key(Key::Escape, Mods::NONE);
    w.p.peek = crate::settings::PeekMode::Alt;
    w.frame(vec![E::PointerMoved(pos)]);
    w.primary(pos, true, Mods::ALT);
    assert_eq!(w.d.viewport.peeking(), Some(id));
    w.key(Key::Escape, Mods::ALT);
    w.primary(pos, false, Mods::NONE);
    assert!(!w.d.sheet.open() && w.d.viewport.peeking().is_none() && w.d.active == Some(c));
}
#[test]
fn quick_reaction_needs_deliberate_drag_dwell_and_release() {
    for mode in 0..4 {
        let (mut w, c, id, pos) = Window::peek_scene("peek-photo");
        w.held(pos, id);
        let target = w
            .ctx
            .data(|d| d.get_temp::<Rect>(Id::unique("peek-reaction-box")))
            .unwrap()
            .center();
        w.frame(vec![E::PointerMoved(target)]);
        if mode != 0 {
            w.time += 0.2;
            w.frame(vec![])
        }
        assert!(w.d.histories[&c].get(id).unwrap().reactions.is_empty());
        let at = if mode == 1 {
            w.frame(vec![E::PointerMoved(pos)]);
            pos
        } else {
            target
        };
        if mode == 2 {
            w.key(Key::Escape, Mods::NONE)
        }
        w.primary(at, false, Mods::NONE);
        for _ in 0..3 {
            w.frame(vec![])
        }
        let m = w.d.histories[&c].get(id).unwrap();
        assert_eq!(
            m.reactions.iter().filter(|v| v.order.is_some()).count(),
            usize::from(mode == 3),
            "mode {mode}"
        );
        assert!(!w.d.sheet.open());
    }
}
#[test]
fn hold_does_not_survive_movement_focus_loss_policy_changes_or_replaced_media() {
    for mode in 0..8 {
        let (mut w, c, id, pos) = Window::peek_scene("peek-photo");
        w.held(pos, id);
        match mode {
            0 => w.p.streamer = true,
            1 => w.d.chats.get_mut(&c).unwrap().protected = true,
            2 => {
                w.d.histories
                    .get_mut(&c)
                    .unwrap()
                    .update(id, |m| m.media.object_id = 90210)
            }
            3 => {
                w.d.histories
                    .get_mut(&c)
                    .unwrap()
                    .update(id, |m| m.media.spoiler = true)
            }
            4 => w.frame(vec![E::PointerGone]),
            5 => w.wheel(1.),
            6 => w.focused_frame(vec![], false),
            _ => w.p.peek = crate::settings::PeekMode::Off,
        }
        w.frame(vec![]);
        assert!(w.d.viewport.peeking().is_none(), "mode {mode}");
        w.primary(pos, false, Mods::NONE);
        assert!(!w.d.sheet.open(), "mode {mode}");
    }
}

#[test]
fn disabled_preview_reaction_and_early_drag_never_select_a_quick_reaction() {
    for early in [true, false] {
        let (mut w, c, id, pos) = Window::peek_scene("peek-photo");
        w.p.peek_react = false;
        w.primary(pos, true, Mods::NONE);
        if early {
            w.frame(vec![E::PointerMoved(pos + vec2(14., 0.))]);
        }
        w.time += 0.61;
        w.frame(vec![]);
        assert_eq!(w.d.viewport.peeking(), (!early).then_some(id));
        assert!(
            w.ctx
                .data(|d| d.get_temp::<Rect>(Id::unique("peek-reaction-box")))
                .is_none()
        );
        let end = pos2(722., 771.);
        w.frame(vec![E::PointerMoved(end)]);
        w.time += 1.;
        w.frame(vec![]);
        w.primary(end, false, Mods::NONE);
        w.frame(vec![]);
        assert!(w.d.histories[&c].get(id).unwrap().reactions.is_empty());
        assert!(!w.d.sheet.open());
    }
}
#[test]
fn holding_with_alt_only_does_not_open_without_the_modifier_and_sanitizes_preferences() {
    let (mut w, _, _, pos) = Window::peek_scene("peek-photo");
    w.p.peek = crate::settings::PeekMode::Alt;
    w.p.peek_delay_ms = f32::NAN;
    w.p.normalize();
    assert_eq!(w.p.peek_delay_ms, 320.);
    w.primary(pos, true, Mods::NONE);
    w.time += 1.1;
    w.frame(vec![]);
    assert!(w.d.viewport.peeking().is_none());
    w.primary(pos, false, Mods::NONE);
    let data = serde_json::to_string(&w.p).unwrap();
    assert_eq!(
        serde_json::from_str::<Prefs>(&data).unwrap().peek,
        crate::settings::PeekMode::Alt
    );
}

#[test]
fn shortcut_smooth_at_speed_finishes_both_scrollers_and_ignores_repeat() {
    let mut w = Window::new();
    let mods = Mods::CTRL | Mods::COMMAND | Mods::SHIFT;
    w.wheel(8.);
    assert!(w.d.viewport.scroll.moving());
    w.d.sidebar_scroll.resize(3000., 450.);
    w.d.sidebar_scroll.seek(201., true);
    let key = |pressed| E::Key {
        key: Key::J,
        physical_key: None,
        modifiers: mods,
        pressed,
        repeat: false,
    };
    // The user can release Shift before the next frame is drawn.
    w.frame(vec![
        E::ModifiersChanged(mods),
        key(true),
        E::ModifiersChanged(Mods::NONE),
    ]);
    assert!(!w.p.smooth);
    assert!(!w.d.viewport.scroll.moving() && !w.d.sidebar_scroll.moving());
    w.frame(vec![key(true)]);
    assert!(!w.p.smooth);
    w.frame(vec![key(false)]);
    w.key(Key::J, mods);
    assert!(w.p.smooth);
    w.d.sheet = Sheet::Shortcuts;
    w.key(Key::J, mods);
    assert!(w.p.smooth);
}

#[test]
fn shortcut_dialog_changes_smooth_without_touching_draft_and_reset_requires_confirmation() {
    let mut w = Window::new();
    let cmd = Mods::CTRL | Mods::COMMAND;
    w.click(pos2(682., 772.));
    w.frame(vec![E::Text("черновик".into())]);
    w.key(Key::Slash, cmd);
    assert!(matches!(w.d.sheet, Sheet::Shortcuts));
    w.click(pos2(590., 273.));
    w.key(Key::A, Mods::NONE);
    w.frame(vec![E::Text("а".into()), E::Paste("не вставлять".into())]);
    w.key(Key::Enter, Mods::NONE);
    assert!(matches!(w.d.sheet, Sheet::Shortcuts));
    assert_eq!(w.p.hotkeys.count(), 0);
    w.key(Key::F8, Mods::NONE);
    w.key(Key::Enter, Mods::NONE);
    assert_eq!(w.p.hotkeys.count(), 1);
    assert_eq!(w.p.hotkeys.get(Hotkey::Smooth).unwrap().label(), "F8");
    assert_eq!(w.d.draft.text, "черновик");
    w.key(Key::Escape, Mods::NONE);
    assert!(matches!(w.d.sheet, Sheet::None));
    w.key(Key::J, cmd | Mods::SHIFT);
    assert!(w.p.smooth);
    w.key(Key::F8, Mods::NONE);
    assert!(!w.p.smooth);
    w.key(Key::Slash, cmd);
    w.click(pos2(490., 683.));
    w.key(Key::Escape, Mods::NONE);
    assert!(matches!(w.d.sheet, Sheet::Shortcuts));
    assert_eq!(w.p.hotkeys.count(), 1);
    w.click(pos2(490., 683.));
    w.click(pos2(750., 683.));
    assert_eq!(w.p.hotkeys.count(), 0);
    w.key(Key::Escape, Mods::NONE);
    w.key(Key::J, cmd | Mods::SHIFT);
    assert!(w.p.smooth);
}

#[test]
fn shortcut_swap_is_explicit_and_escape_cancels_capture_in_narrow_window() {
    let mut w = Window::new();
    w.size = vec2(420., 560.);
    let cmd = Mods::CTRL | Mods::COMMAND;
    w.key(Key::Slash, cmd);
    w.click(pos2(205., 198.));
    w.key(Key::L, cmd | Mods::SHIFT);
    w.key(Key::Enter, Mods::NONE);
    assert_eq!(w.p.hotkeys.count(), 0);
    w.key(Key::Escape, Mods::NONE);
    assert!(matches!(w.d.sheet, Sheet::Shortcuts));
    w.click(pos2(205., 198.));
    w.key(Key::L, cmd | Mods::SHIFT);
    w.click(pos2(291., 502.));
    assert_eq!(w.p.hotkeys.count(), 2);
    assert_eq!(
        w.p.hotkeys.get(Hotkey::Smooth),
        Some(Hotkey::Theme.default_chord())
    );
    w.key(Key::Escape, Mods::NONE);
    let before = w.p.dark;
    w.key(Key::J, cmd | Mods::SHIFT);
    assert_ne!(w.p.dark, before);
    assert!(w.p.smooth);
    w.key(Key::L, cmd | Mods::SHIFT);
    assert!(!w.p.smooth);
}
#[test]
fn shortcut_editor_uses_exact_modifiers_and_respects_link_selection() {
    let mut w = Window::new();
    let cmd = Mods::CTRL | Mods::COMMAND;
    w.p.hotkeys
        .assign(
            Hotkey::Smooth,
            Some(crate::settings::Chord::from_input(
                cmd | Mods::SHIFT,
                Key::B,
            )),
            false,
        )
        .unwrap();
    w.click(pos2(682., 772.));
    w.frame(vec![E::Text("ссылка".into())]);
    w.key(Key::A, cmd);
    w.key(Key::B, cmd | Mods::SHIFT);
    assert!(!w.p.smooth);
    assert!(w.d.draft.entities.is_empty());
    w.key(Key::B, cmd | Mods::ALT);
    assert!(w.d.draft.entities.is_empty());
    w.key(Key::K, cmd);
    assert!(matches!(w.d.sheet, Sheet::DraftLink));
}
#[test]
fn shortcut_profiles_close_with_remapped_key_and_account_digits_remain_reserved() {
    let mut w = Window::new();
    let cmd = Mods::CTRL | Mods::COMMAND;
    w.p.hotkeys
        .assign(
            Hotkey::Profiles,
            Some(crate::settings::Chord::from_input(Mods::NONE, Key::F7)),
            false,
        )
        .unwrap();
    w.key(Key::A, cmd | Mods::SHIFT);
    assert!(matches!(w.d.sheet, Sheet::None));
    w.key(Key::F7, Mods::NONE);
    assert!(matches!(w.d.sheet, Sheet::Profiles));
    w.key(Key::F7, Mods::NONE);
    assert!(matches!(w.d.sheet, Sheet::None));
    let current = w.d.filter;
    w.key(Key::Num2, cmd | Mods::ALT);
    assert_eq!(w.d.filter, current);
    w.key(Key::Num2, cmd);
    assert_eq!(w.d.filter, Section::Cloud(2));
}

#[test]
fn shortcut_settings_search_and_disable_in_russian() {
    let mut w = Window::new();
    w.d.settings(SettingsPage::Buttons);
    for _ in 0..3 {
        w.frame(vec![])
    }
    w.click(pos2(620., 164.));
    assert!(matches!(w.d.sheet, Sheet::Shortcuts));
    let cmd = Mods::CTRL | Mods::COMMAND;
    w.key(Key::F, cmd);
    w.frame(vec![E::Text("новый диалог".into())]);
    w.key(Key::Enter, Mods::NONE);
    w.key(Key::Backspace, Mods::NONE);
    w.key(Key::Enter, Mods::NONE);
    assert_eq!(w.p.hotkeys.get(Hotkey::Contact), None);
    w.key(Key::Escape, Mods::NONE);
    w.key(Key::N, cmd);
    assert!(matches!(w.d.sheet, Sheet::None));
}

#[test]
fn shortcut_typing_alt_text_and_keys_while_inactive_do_not_modify_the_message() {
    let mut w = Window::new();
    let mods = Mods::ALT;
    let key = E::Key {
        key: Key::J,
        physical_key: Some(Key::J),
        pressed: true,
        modifiers: mods,
        repeat: false,
    };
    w.p.hotkeys
        .assign(
            Hotkey::Smooth,
            Some(crate::settings::Chord::from_input(mods, Key::J)),
            false,
        )
        .unwrap();
    w.click(pos2(682., 772.));
    w.frame(vec![key, E::Text("о".into()), E::Text("остальное".into())]);
    assert!(!w.p.smooth);
    assert_eq!(w.d.draft.text, "остальное");
    let mods = Mods::COMMAND | Mods::CTRL | Mods::SHIFT;
    let key = E::Key {
        key: Key::L,
        physical_key: Some(Key::L),
        pressed: true,
        modifiers: mods,
        repeat: false,
    };
    let theme = w.p.dark;
    w.focused_frame(vec![key], false);
    assert_eq!(w.p.dark, theme);
}

#[test]
fn demo_transfer_buttons_pause_resume_retry_and_cancel_without_writing_files() {
    use crate::telegram::download::Phase;
    let mut w = Window::new();
    w.size = vec2(420., 560.);
    w.key(Key::D, Mods::CTRL | Mods::COMMAND | Mods::SHIFT);
    assert!(matches!(w.d.sheet, Sheet::Transfers));
    w.click(pos2(208., 503.));
    let mut tasks =
        w.d.pending
            .iter()
            .filter_map(|(&ticket, r)| {
                if let Request::Save(job) = r {
                    Some((ticket, job.clone()))
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();
    tasks.sort_by_key(|v| v.0);
    assert_eq!(tasks.len(), 3);
    let (first, one) = tasks[0].clone();
    assert!(tasks.iter().all(|(_, task)| task.simulated()));
    assert_eq!(one.phase(), Phase::Running);
    assert_eq!(tasks[1].1.phase(), Phase::Paused);
    assert_eq!(tasks[2].1.phase(), Phase::Interrupted);
    w.click(pos2(326., 180.));
    assert_eq!(one.phase(), Phase::Paused);
    let n = w.d.progress[&first].0;
    w.frame(vec![]);
    assert_eq!(w.d.progress[&first].0, n);
    w.click(pos2(327., 353.));
    assert_eq!(tasks[2].1.phase(), Phase::Running);
    w.click(pos2(310., 116.));
    assert!(tasks.iter().all(|v| v.1.phase() == Phase::Paused));
    w.click(pos2(310., 116.));
    assert!(tasks.iter().all(|v| v.1.phase() == Phase::Running));
    assert!(w.d.progress[&first].0 > n);
    w.click(pos2(366., 180.));
    assert_eq!(one.phase(), Phase::Cancelled);
    assert!(!w.d.progress.contains_key(&first) && !w.d.pending.contains_key(&first));
    w.key(Key::Escape, Mods::NONE);
    assert!(matches!(w.d.sheet, Sheet::None));
    w.d.removed_downloads(101, &[251, 252]);
    w.frame(vec![]);
    assert!(!w.d.has_saves());
}

#[cfg(windows)]
#[test]
fn streaming_reader_in_player_pause_escape_replacement_and_privacy_release_resources() {
    let mut w = Window::new();
    w.d.select(104);
    let start = |w: &mut Window| {
        w.d.watch(104, 89);
        for _ in 0..5 {
            w.frame(vec![]);
        }
        let state = w.d.movie.as_ref().unwrap().stream_state();
        assert!(state.0);
        assert!(!state.2);
    };
    start(&mut w);
    let wait = Instant::now();
    while !w.d.movie.as_ref().unwrap().stream_state().1 && wait.elapsed() < Duration::from_secs(8) {
        std::thread::sleep(Duration::from_millis(12));
        w.frame(vec![]);
    }
    assert_eq!(
        w.d.movie.as_ref().unwrap().stream_state(),
        (true, true, false)
    );
    w.key(Key::Space, Mods::NONE);
    assert!(w.d.movie.as_ref().unwrap().stream_state().2);
    w.key(Key::ArrowRight, Mods::NONE);
    w.key(Key::Escape, Mods::NONE);
    assert!(w.d.movie.is_none() && !w.d.sheet.open());
    start(&mut w);
    w.p.streamer = true;
    w.frame(vec![]);
    w.frame(vec![]);
    assert!(w.d.movie.is_none());
    w.p.streamer = false;
    start(&mut w);
    w.d.histories
        .get_mut(&104)
        .unwrap()
        .update(89, |m| m.media.object_id = 998);
    w.frame(vec![]);
    w.frame(vec![]);
    assert!(w.d.movie.is_none());
}

#[cfg(windows)]
#[test]
fn playback_resume_starts_from_a_saved_time_and_home_clears_the_position() {
    let mut w = Window::new();
    fn position(w: &mut Window) -> u32 {
        let limit = Instant::now() + Duration::from_secs(8);
        loop {
            w.frame(vec![]);
            if let Some(s) = w.d.movie.as_ref().and_then(movies::Movie::sample) {
                return s.position;
            }
            assert!(Instant::now() < limit, "No frame");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    w.d.select(104);
    w.d.playback_enabled(true);
    w.d.seed_resume(104, 88, 398_000);
    w.d.watch(104, 88);
    assert!(position(&mut w).abs_diff(398000) < 100);
    w.key(Key::Space, Mods::NONE);
    w.key(Key::ArrowRight, Mods::NONE);
    let at = position(&mut w);
    assert!(at.abs_diff(403000) < 160);
    w.key(Key::Escape, Mods::NONE);
    assert_eq!(w.d.resume_at(w.d.histories[&104].get(88).unwrap()), at);
    w.d.watch(104, 88);
    assert!(position(&mut w).abs_diff(at) < 100);
    w.key(Key::Home, Mods::NONE);
    assert!(position(&mut w) < 200);
    w.key(Key::Escape, Mods::NONE);
    assert_eq!(w.d.local.playback.count(), 0);
}

#[cfg(windows)]
#[test]
fn timecode_click_picks_exact_document_over_resume_and_chapter_menu_handles_mouse_and_keyboard() {
    let mut w = Window::new();
    w.size = vec2(850., 740.);
    w.d.playback_enabled(true);
    w.d.seed_resume(104, 88, 398000);
    w.d.jump(104, 88);
    for _ in 0..5 {
        w.frame(vec![]);
    }
    let key = |ms: u32| Id::unique(("cue-point", 88_i32, ms));
    let cue = |w: &Window, ms: u32| w.ctx.data(|d| d.get_temp::<Pos2>(key(ms))).unwrap();
    let position = |w: &mut Window| {
        let limit = Instant::now() + Duration::from_secs(9);
        loop {
            w.frame(vec![]);
            if let Some(s) = w.d.movie.as_ref().and_then(movies::Movie::sample) {
                return s.position;
            }
            assert!(Instant::now() < limit, "No frame");
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    assert!(cue(&w, 825000).y < 654., "{:?}", cue(&w, 825000));
    w.click(cue(&w, 195000));
    assert!(matches!(w.d.sheet, Sheet::Movie(104, 88)));
    assert!(position(&mut w).abs_diff(195000) < 120);
    w.key(Key::Space, Mods::NONE);
    w.key(Key::ArrowRight, Mods::COMMAND);
    assert!(position(&mut w).abs_diff(398000) < 120);
    w.key(Key::ArrowLeft, Mods::COMMAND);
    assert!(position(&mut w).abs_diff(195000) < 120);
    let button = w
        .ctx
        .data(|d| d.get_temp::<Pos2>(Id::unique("chapters-button")))
        .unwrap();
    w.click(button);
    for _ in 0..4 {
        w.frame(vec![]);
    }
    let next = w
        .ctx
        .data(|d| d.get_temp::<Pos2>(Id::unique(("chapter-row", 600000_u32))))
        .unwrap();
    w.click(next);
    assert!(position(&mut w).abs_diff(600000) < 120);
    w.key(Key::Escape, Mods::NONE);
    w.frame(vec![]);
    assert!(w.d.movie.is_none());
    assert!(
        w.d.resume_at(w.d.histories[&104].get(88).unwrap())
            .abs_diff(600000)
            < 120
    );
    w.click(cue(&w, 0));
    assert!(position(&mut w) < 120);
    w.key(Key::Escape, Mods::NONE);
}

#[test]
fn timecode_stale_document_streamer_and_hidden_message_never_issue_playback() {
    let mut w = Window::new();
    w.d.select(104);
    let mut cue = timecodes::scan(
        w.d.histories[&104].get(88).unwrap(),
        w.d.histories[&104].get(88).unwrap(),
    )[0]
    .cue;
    w.p.streamer = true;
    w.d.play_cue(&w.ctx, 104, cue, &w.p);
    assert!(!w.d.sheet.open() && w.d.movie.is_none());
    w.p.streamer = false;
    w.d.local.hidden.insert((104, 88));
    w.d.play_cue(&w.ctx, 104, cue, &w.p);
    assert!(!w.d.sheet.open() && w.d.movie.is_none());
    w.d.local.hidden.remove(&(104, 88));
    cue.document += 1;
    w.d.play_cue(&w.ctx, 104, cue, &w.p);
    assert!(!w.d.sheet.open() && w.d.movie.is_none());
}

const LINK_ROOM: ChatId = -1_000_000_000_401;

#[cfg(windows)]
#[test]
fn post_link_loads_real_player_at_specific_media_time_only_on_request() {
    let mut w = Window::new();
    for link in [
        "https://t.me/city_arts/88?t=6:38",
        "tg://privatepost?channel=401&post=88&t=6m38s",
    ] {
        w.d.open_link(link.into());
        assert_eq!(w.d.active, Some(LINK_ROOM));
        let limit = Instant::now() + Duration::from_secs(8);
        loop {
            w.frame(vec![]);
            if let Some(sample) = w.d.movie.as_ref().and_then(movies::Movie::sample) {
                assert_eq!(sample.source, (LINK_ROOM, 88));
                assert!(
                    sample.position.abs_diff(398000) < 145,
                    "{}",
                    sample.position
                );
                break;
            }
            assert!(Instant::now() < limit);
            std::thread::sleep(Duration::from_millis(10));
        }
        w.key(Key::Space, Mods::NONE);
        w.key(Key::C, Mods::SHIFT | Mods::COMMAND);
        assert!(w.d.notice.is_some());
        w.key(Key::Escape, Mods::NONE);
        assert!(w.d.movie.is_none());
    }
}

#[test]
fn post_links_cancel_resolution_jump_and_audio_when_user_moves_or_link_changes() {
    let mut w = Window::new();
    let expected = w.d.chats[&LINK_ROOM].clone();
    w.d.open_link("tg://resolve?domain=sample_name&post=88&t=5".into());
    let pending = w.d.travel.resolving.as_ref().unwrap().ticket;
    w.d.select(102);
    assert!(!w.d.queue.iter().any(|v| v.0 == pending));
    w.d.post_ready(pending, 88, Ok(Reply::Peer(expected)));
    assert_eq!(w.d.active, Some(102));
    w.d.open_link("https://t.me/c/999999/123?t=0".into());
    assert_eq!(w.d.active, Some(102));
    w.d.open_link("https://t.me/c/401/88?t=5".into());
    assert!(w.d.travel.media_link.is_some());
    w.d.select(103);
    w.frame(vec![]);
    assert!(w.d.travel.media_link.is_none() && w.d.movie.is_none());
    w.d.open_link("https://t.me/c/401/88?t=5".into());
    w.d.histories
        .get_mut(&LINK_ROOM)
        .unwrap()
        .update(88, |m| m.media.object_id = 9091);
    w.frame(vec![]);
    assert!(w.d.movie.is_none() && w.d.travel.media_link.is_none());
    w.d.open_link("https://t.me/c/401/88?t=1".into());
    w.d.event(Wire::Deleted(Some(LINK_ROOM), vec![88]), &w.ctx, &w.p);
    w.frame(vec![]);
    assert!(w.d.movie.is_none());
    w.d.open_link("https://t.me/d_orlov/88?t=1".into());
    assert_ne!(w.d.active, Some(104));
}

#[test]
fn post_link_waits_for_history_then_checks_recipient_thread_and_policy_before_playing() {
    let mut w = Window::new();
    w.d.select(LINK_ROOM);
    let mut m = w.d.histories[&LINK_ROOM].get(88).unwrap().clone();
    m.id = 248;
    m.thread = Some(6);
    let route = |w: &mut Window, msg: &Message, topic: i32| {
        w.d.open_link(format!("https://t.me/c/401/{topic}/{}?t=51", msg.id));
        let ticket = w.d.travel.pending.unwrap();
        w.d.link_tick(&w.ctx, &w.p);
        assert!(w.d.travel.media_link.is_some());
        let i = w.d.queue.iter().position(|v| v.0 == ticket).unwrap();
        let req = w.d.queue.remove(i).unwrap().1;
        w.d.pending.insert(ticket, req);
        w.d.event(
            Wire::Reply(
                ticket,
                Ok(Reply::Around {
                    messages: vec![msg.clone()],
                    older_end: false,
                    newer_end: false,
                }),
            ),
            &w.ctx,
            &w.p,
        );
        w.d.link_tick(&w.ctx, &w.p);
        assert!(w.d.travel.media_link.is_none());
    };
    route(&mut w, &m, 5);
    assert!(w.d.movie.is_none());
    m.id += 1;
    w.d.local.hidden.insert((LINK_ROOM, m.id));
    route(&mut w, &m, 6);
    assert!(w.d.movie.is_none());
    m.id += 1;
    route(&mut w, &m, 6);
    assert!(matches!(w.d.sheet, Sheet::Movie(LINK_ROOM, 250)));
    assert!(w.d.movie.is_some());
}

fn sidebar_state(w: &Window) -> (bool, f32, f32) {
    w.ctx
        .data(|d| d.get_temp::<(bool, f32, f32)>(Id::unique("desktop-cols")))
        .unwrap()
}

#[test]
fn avatars_toggle_via_hotkey_restore_last_width_and_never_steal_the_draft() {
    let mut w = Window::new();
    w.p.buttons.rail = false;
    w.p.sidebar_width = 357.;
    w.d.draft.text = "Мой черновик".to_owned();
    let cmd = Mods::CTRL | Mods::COMMAND;
    let initial = w.d.active;
    w.key(Key::E, cmd | Mods::SHIFT);
    assert!(w.p.avatars_only);
    assert_eq!(sidebar_state(&w), (true, 78., 0.));
    w.key(Key::K, cmd);
    assert_eq!(sidebar_state(&w), (false, 357., 0.));
    w.frame(vec![E::Text("fkbcf".into())]);
    assert_eq!(w.d.list, vec![101]);
    w.key(Key::Escape, Mods::NONE);
    assert_eq!(sidebar_state(&w), (true, 78., 0.));
    assert_eq!(w.d.active, initial);
    assert_eq!(w.d.draft.text, "Мой черновик");
    assert!(w.d.sidebar_search.is_empty());
    w.click(pos2(39., 77.));
    w.frame(vec![]);
    w.frame(vec![E::Text("михаил".into())]);
    assert_eq!(w.d.list, vec![102]);
    w.key(Key::Enter, Mods::NONE);
    assert_eq!(w.d.active, Some(102));
    assert_eq!(sidebar_state(&w), (true, 78., 0.));
    assert!(w.d.sidebar_search.is_empty());
    assert!(!w.d.list.is_empty());
    w.click(pos2(39., 785.));
    assert_eq!(sidebar_state(&w), (false, 357., 0.));
    assert!(!w.p.avatars_only);
}

#[test]
fn avatars_drag_double_click_and_row_selection_preserve_scroll_and_the_layout_preference() {
    let mut w = Window::new();
    w.p.buttons.rail = false;
    w.p.sidebar_width = 384.;
    for _ in 0..4 {
        w.frame(vec![]);
    }
    let pointer = |p: Pos2, pressed: bool| E::PointerButton {
        pos: p,
        pressed,
        button: PointerButton::Primary,
        modifiers: Mods::NONE,
    };
    let start = pos2(384., 253.);
    w.frame(vec![E::PointerMoved(start)]);
    w.frame(vec![pointer(start, true)]);
    for x in [350., 266., 221., 155., 127., 92., 82.] {
        w.frame(vec![E::PointerMoved(pos2(x, start.y))]);
    }
    w.frame(vec![pointer(pos2(82., start.y), false)]);
    w.frame(vec![]);
    assert_eq!(sidebar_state(&w), (true, 78., 0.));
    assert_eq!(w.p.sidebar_width, 384.);
    let forum = w.d.list[2];
    w.click(pos2(38., 306.));
    assert_eq!(w.d.forum.pane_chat(), Some(forum));
    assert_eq!(w.d.active, None);
    assert!(w.p.avatars_only);
    w.click(pos2(100., 33.));
    assert_eq!(sidebar_state(&w), (true, 78., 0.));
    let chat = w.d.list[3];
    w.click(pos2(38., 370.));
    assert_eq!(w.d.active, Some(chat));
    for _ in 0..2 {
        w.click(pos2(78., 346.));
    }
    w.frame(vec![]);
    assert_eq!(sidebar_state(&w), (false, 384., 0.));
    for _ in 0..2 {
        w.click(pos2(384., 325.));
    }
    assert!(w.p.avatars_only);
    let decoded: Prefs = serde_json::from_str(&serde_json::to_string(&w.p).unwrap()).unwrap();
    assert!(decoded.avatars_only);
    assert_eq!(decoded.sidebar_width, 384.);
    w.p.buttons.rail = true;
    w.frame(vec![]);
    assert_eq!(sidebar_state(&w), (true, 78., 66.));
    w.size = vec2(420., 560.);
    w.frame(vec![]);
    assert_eq!(sidebar_state(&w), (false, 420., 0.));
    assert_eq!(w.d.active, Some(chat));
    w.key(Key::K, Mods::COMMAND | Mods::CTRL);
    assert_eq!(w.d.ranking.return_chat, Some(chat));
    w.key(Key::Escape, Mods::NONE);
    w.size = vec2(1280., 814.);
    w.frame(vec![]);
    assert_eq!(sidebar_state(&w), (true, 78., 66.));
}

#[test]
fn avatars_switching_row_heights_does_not_jump_to_a_different_dialog() {
    let mut rank = ranking::Ranking::default();
    let mut scroll = Scroll::default();
    rank.geometry(&mut scroll, 25_000, 72., 560.);
    scroll.jump(12345.75 * 72.);
    for _ in 0..100 {
        for row in [64., 54., 92., 72.] {
            rank.geometry(&mut scroll, 25_000, row, 620.);
            assert!((scroll.offset() / f64::from(row) - 12345.75).abs() < 1e-6);
        }
    }
}

#[test]
fn broadcast_rtmp_join_uses_explicit_identity_and_survives_closing_video() {
    let mut w = Window::new();
    w.size = vec2(420., 560.);
    w.d.demo_room("broadcast-join");
    for _ in 0..3 {
        w.frame(vec![]);
    }
    assert!(!w.d.in_call());
    w.click(pos2(165., 251.));
    assert!(!w.d.in_call());
    w.click(pos2(282., 502.));
    w.frame(vec![]);
    let join = w.d.room_control().unwrap();
    let c = &join.control;
    assert_eq!(join.actor, join.chat);
    assert!(c.unified() && c.speaker() && !c.can_speak() && !c.can_camera());
    let feeds = w.d.room_feeds();
    assert_eq!(feeds.len(), 1);
    assert!(feeds[0].showing() && !feeds[0].camera());
    w.click(pos2(233., 492.));
    w.click(pos2(276., 492.));
    assert!(!c.hand() && !c.wants_mic());
    w.click(pos2(319., 492.));
    assert!(!c.speaker());
    w.key(Key::Escape, Mods::NONE);
    w.frame(vec![]);
    // The comment composer occupies the old hand position in a stream.
    // Esc first collapses that composer, preserving the active video.
    assert!(!feeds[0].stopped() && w.d.watching_room(join.chat));
    w.key(Key::Escape, Mods::NONE);
    w.frame(vec![]);
    assert!(feeds[0].stopped() && w.d.room_feeds().is_empty() && w.d.in_call());
    w.click(pos2(316., 223.));
    w.frame(vec![]);
    assert_eq!(w.d.room_feeds().len(), 1);
    w.d.background(&w.ctx, &w.p, None);
    assert!(c.stream_endpoints().is_empty() && !c.stopped());
    w.p.streamer = true;
    w.frame(vec![]);
    assert!(c.stopped());
}

#[test]
fn broadcast_banner_mutes_speakers_and_never_enables_talk() {
    let mut w = Window::new();
    w.size = vec2(420., 560.);
    w.d.demo_room("broadcast-bar");
    for _ in 0..3 {
        w.frame(vec![]);
    }
    let ctl = w.d.room_control().unwrap().control;
    assert!(ctl.unified() && ctl.speaker());
    w.click(pos2(344., 25.));
    assert!(!ctl.speaker() && !ctl.wants_mic());
    w.click(pos2(344., 25.));
    assert!(ctl.speaker() && !ctl.wants_mic());
    w.click(pos2(392., 25.));
    assert!(!w.d.in_call() && ctl.stopped());
}

#[test]
fn live_comment_enter_sends_only_to_call_and_compact_panel_keeps_the_video() {
    let mut w = Window::new();
    w.size = vec2(420., 560.);
    w.d.demo_room("broadcast");
    for _ in 0..4 {
        w.frame(vec![])
    }
    let session = w.d.room_control().unwrap();
    let ctl = &session.control;
    let display = w.d.room_feeds()[0].clone();
    assert!(ctl.comments().unwrap().rows.is_empty());
    w.click(pos2(276., 496.));
    w.frame(vec![]);
    w.click(pos2(117., 438.));
    w.frame(vec![E::Text("Вижу рассвет".into())]);
    assert!(ctl.comments().unwrap().rows.is_empty());
    w.key(Key::Enter, Mods::NONE);
    w.frame(vec![]);
    let after = ctl.comments().unwrap();
    assert_eq!(after.rows.len(), 1);
    assert_eq!(after.rows[0].text.as_str(), "Вижу рассвет");
    assert_eq!(after.rows[0].author, session.actor);
    assert!(!display.stopped() && !ctl.wants_mic());
    w.click(pos2(63., 399.));
    w.frame(vec![]);
    let notes = ctl.comments().unwrap();
    assert_eq!(notes.rows.len(), 2);
    assert!(notes.rows[1].reaction);
    w.key(Key::Escape, Mods::NONE);
    w.frame(vec![]);
    assert!(w.d.watching_room(session.chat));
    assert!(!display.stopped());
    w.key(Key::Escape, Mods::NONE);
    assert!(display.stopped() && w.d.in_call());
    w.d.stop_room_audio();
    assert!(ctl.comments().is_none());
}

#[test]
fn live_comment_over_limit_paste_does_not_send_a_truncated_message() {
    let mut w = Window::new();
    w.size = vec2(420., 560.);
    w.d.demo_room("broadcast-chat");
    for _ in 0..3 {
        w.frame(vec![])
    }
    let ctl = w.d.room_control().unwrap().control;
    w.click(pos2(131., 435.));
    w.frame(vec![E::Paste("Я".repeat(129))]);
    w.key(Key::Enter, Mods::NONE);
    w.frame(vec![]);
    assert_eq!(ctl.comments().unwrap().rows.len(), 4);
    w.click(pos2(131., 435.));
    w.key(Key::End, Mods::NONE);
    w.key(Key::Backspace, Mods::NONE);
    w.click(pos2(364., 438.));
    w.frame(vec![]);
    let notes = ctl.comments().unwrap();
    assert_eq!(notes.rows.len(), 5);
    assert_eq!(notes.rows[4].text.as_str(), "Я".repeat(128));
}

#[test]
fn live_comment_admin_needs_explicit_confirmation_and_can_revoke_posting() {
    let mut w = Window::new();
    w.size = vec2(420., 560.);
    w.d.demo_room("room-chat");
    for _ in 0..4 {
        w.frame(vec![])
    }
    let ctl = w.d.room_control().unwrap().control;
    let rows = || ctl.comments().unwrap().rows.len();
    assert_eq!(rows(), 4);
    w.click(pos2(356., 302.));
    assert_eq!(rows(), 4);
    w.key(Key::Escape, Mods::NONE);
    assert_eq!(rows(), 4);
    w.click(pos2(356., 302.));
    w.frame(vec![]);
    w.click(pos2(285., 383.));
    w.frame(vec![]);
    assert_eq!(rows(), 3);
    w.click(pos2(136., 504.));
    assert!(ctl.comments().is_some());
    w.key(Key::Escape, Mods::NONE);
    w.frame(vec![]);
    assert!(ctl.comments().is_some());
    w.click(pos2(136., 504.));
    w.frame(vec![]);
    w.click(pos2(282., 503.));
    for _ in 0..8 {
        w.frame(vec![])
    }
    assert!(ctl.comments().is_none());
    assert!(!ctl.stopped());
    assert!(w.d.in_call());
}

#[test]
fn forum_from_chat_row_opens_topics_before_any_history_and_restores_drafts() {
    let mut w = Window::new();
    let old = w.d.active.unwrap();
    w.d.draft.text = "первый черновик".into();
    let before = w.d.chats[&-201].unread;
    w.click(pos2(218., 330.));
    assert_eq!(w.d.forum.pane_chat(), Some(-201));
    assert_eq!(w.d.active, None);
    assert!(w.d.threads.current.is_none());
    assert_eq!(w.d.chats[&-201].unread, before);
    assert!(matches!(w.d.sheet, Sheet::None));
    assert_eq!(w.d.threads.topics.len(), 5);
    let h = w.p.row_height.clamp(58., 68.);
    let row = |i: f32| pos2(206., 70. + (i + 0.5) * h);
    w.click(row(1.));
    assert_eq!(w.d.active, Some(-201));
    assert_eq!(w.d.threads.current.as_ref().unwrap().top, 84);
    w.d.draft.text = "сообщение для выставки".into();
    let address = w.d.reply_target(-201);
    assert_eq!(address.id, Some(84));
    w.click(row(2.));
    assert_eq!(w.d.threads.current.as_ref().unwrap().top, 41);
    assert!(w.d.draft.empty());
    w.d.draft.text = "другой черновик".into();
    w.click(row(1.));
    assert_eq!(w.d.draft.text, "сообщение для выставки");
    w.click(row(0.));
    assert_eq!(w.d.threads.current.as_ref().unwrap().top, 1);
    assert_eq!(w.d.reply_target(-201).id, None);
    w.key(Key::Escape, Mods::NONE);
    assert_eq!(w.d.active, None);
    assert_eq!(w.d.forum.pane_chat(), Some(-201));
    w.click(pos2(101., 33.));
    assert_eq!(w.d.forum.pane_chat(), None);
    w.click(pos2(212., 181.));
    assert_eq!(w.d.active, Some(old));
    assert_eq!(w.d.draft.text, "первый черновик");
}

#[test]
fn forum_compact_search_then_back_from_closed_topic() {
    let mut w = Window::new();
    w.size = vec2(420., 560.);
    w.d.open_dialog(-201);
    for _ in 0..3 {
        w.frame(vec![])
    }
    w.click(pos2(360., 33.));
    w.frame(vec![E::Text("вопрос".into())]);
    w.key(Key::Enter, Mods::NONE);
    assert_eq!(w.d.threads.query, "вопрос");
    assert_eq!(w.d.threads.topics.len(), 1);
    w.click(pos2(109., 145.));
    let topic = w.d.threads.current.as_ref().unwrap();
    assert_eq!(topic.top, 15);
    assert!(!w.d.thread_writable(-201));
    w.click(pos2(20., 33.));
    assert_eq!(w.d.active, None);
    assert_eq!(w.d.forum.pane_chat(), Some(-201));
    assert_eq!(w.d.threads.topics.len(), 1);
    w.key(Key::Escape, Mods::NONE);
    assert_eq!(w.d.threads.topics.len(), 5);
    w.key(Key::Escape, Mods::NONE);
    assert_eq!(w.d.forum.pane_chat(), None);
}

#[test]
fn forum_updates_reorder_below_pins_and_invalidate_deleted_previews() {
    let mut w = Window::new();
    w.d.open_dialog(-201);
    w.frame(vec![]);
    let mut msg = Message {
        chat: -201,
        id: 1111,
        thread: Some(41),
        author: "Ирина Петрова".into(),
        text: "Обновление".to_owned(),
        time: chrono::Utc::now().timestamp(),
        ..Default::default()
    };
    w.d.event(Wire::New(Box::new(msg.clone())), &w.ctx, &w.p);
    assert_eq!(w.d.threads.topics[0].id, 1);
    let topic = &w.d.threads.topics[1];
    assert_eq!(topic.id, 41);
    assert_eq!(topic.unread, 1);
    assert_eq!(topic.preview.as_deref().unwrap().author, "Ирина");
    msg.text = "Правка".into();
    w.d.event(Wire::Edited(Box::new(msg)), &w.ctx, &w.p);
    let topic = &w.d.threads.topics[1];
    assert_eq!(topic.unread, 1);
    assert_eq!(topic.preview.as_deref().unwrap().body, "Правка");
    w.d.event(
        Wire::ReadTopic {
            chat: -201,
            top: 41,
            through: 1111,
        },
        &w.ctx,
        &w.p,
    );
    assert_eq!(w.d.threads.topics[1].unread, 0);
    w.d.forum_deletions(-201, &[1111]);
    assert!(w.d.threads.topics[1].preview.is_none());
    w.d.forum_deletions(-201, &[41]);
    assert!(!w.d.threads.topics.iter().any(|t| t.id == 41));
}

#[test]
fn forum_late_message_read_and_deletion_win_over_in_flight_page() {
    let mut w = Window::new();
    w.d.open_dialog(-201);
    let late = Message {
        chat: -201,
        id: 1153,
        thread: Some(41),
        text: "Остался новый текст".into(),
        time: chrono::Utc::now().timestamp(),
        ..Default::default()
    };
    w.d.event(Wire::New(Box::new(late)), &w.ctx, &w.p);
    w.d.event(
        Wire::ReadTopic {
            chat: -201,
            top: 41,
            through: 1153,
        },
        &w.ctx,
        &w.p,
    );
    w.d.forum_deletions(-201, &[184]);
    w.frame(vec![]);
    let latest = w.d.threads.topics.iter().find(|v| v.id == 41).unwrap();
    assert_eq!(latest.last, 1153);
    assert_eq!(latest.preview.as_ref().unwrap().body, "Остался новый текст");
    assert_eq!(latest.unread, 0);
    assert!(
        w.d.threads
            .topics
            .iter()
            .find(|v| v.id == 84)
            .unwrap()
            .preview
            .is_none()
    );
    let mut hidden = Message {
        chat: -201,
        id: 1154,
        thread: Some(41),
        text: "Спойлер!".into(),
        time: chrono::Utc::now().timestamp(),
        ..Default::default()
    };
    hidden.media.spoiler = true;
    w.d.event(Wire::New(Box::new(hidden)), &w.ctx, &w.p);
    assert_eq!(
        w.d.threads.topics[1].preview.as_ref().unwrap().body,
        "Скрытое содержимое"
    );
    w.d.find_topics(-201, false);
    let stale = w.d.threads.loading.unwrap();
    w.d.open_dialog(101);
    assert_eq!(w.d.forum.pane_chat(), None);
    assert!(w.d.threads.loading.is_none());
    w.d.pending.insert(
        stale,
        Request::Forum {
            chat: -201,
            query: String::new(),
            offset: None,
        },
    );
    w.d.event(
        Wire::Reply(
            stale,
            Ok(Reply::Forum {
                topics: vec![crate::telegram::Topic {
                    id: 100,
                    ..Default::default()
                }],
                next: None,
            }),
        ),
        &w.ctx,
        &w.p,
    );
    assert!(w.d.threads.topics.is_empty());
    assert_eq!(w.d.active, Some(101));
}

fn picker_window() -> Window {
    let mut w = Window::new();
    w.size = vec2(432., 620.);
    for _ in 0..3 {
        w.frame(vec![]);
    }
    w.click(pos2(331., 581.));
    assert!(w.d.emoji_open);
    w.frame(vec![]);
    w
}

#[test]
fn quick_picker_emoji_style_opens_on_the_right_option_without_sending_or_downloading() {
    let mut w = picker_window();
    let chat = w.d.active.unwrap();
    let n = w.d.histories[&chat].len();
    w.d.draft.text = "сохрани 👋".into();
    w.click(pos2(65., 165.));
    w.frame(vec![E::Text("улыбка".into())]);
    w.frame(vec![]);
    w.click(pos2(345., 202.));
    for _ in 0..3 {
        w.frame(vec![]);
    }
    assert!(!w.d.emoji_open);
    assert!(matches!(w.d.sheet, Sheet::Settings));
    assert_eq!(w.d.settings_page, SettingsPage::Chat);
    assert_eq!(w.d.settings_mark(), Some("Стиль эмодзи"));
    assert!(w.d.settings_scroll.offset() > 400.);
    assert_eq!(
        crate::ui::emoji::source(&w.ctx),
        crate::ui::emoji::Source::Missing
    );
    assert_eq!(w.d.draft.text, "сохрани 👋");
    assert_eq!(w.d.histories[&chat].len(), n);
}

#[test]
fn dock_picker_routes_wheel_keyboard_and_autocomplete_to_their_own_panes() {
    let mut w = dock_window("dock-emoji");
    let chat = w.d.active.unwrap();
    let count = w.d.histories[&chat].len();
    w.p.smooth = false;
    w.click(pos2(920., 788.));
    w.frame(vec![]);
    let first = w.d.viewport.scroll.remaining();
    w.wheel(2.);
    let moved = w.d.viewport.scroll.remaining();
    assert!(
        (moved - first - 108.).abs() < 0.1,
        "first={first} after={moved}"
    );
    assert_eq!(w.d.picker.scrolled(), 0.);
    w.frame(vec![
        E::PointerMoved(pos2(947., 260.)),
        E::MouseWheel {
            delta: vec2(0., -2.),
            unit: MouseWheelUnit::Line,
            source: MouseWheelSource::Wheel,
            phase: TouchPhase::Move,
            modifiers: Mods::NONE,
        },
    ]);
    assert!((w.d.picker.scrolled() - 108.).abs() < 0.1);
    assert!((w.d.viewport.scroll.remaining() - moved).abs() < 0.1);
    w.click(pos2(946., 75.));
    w.key(Key::PageDown, Mods::NONE);
    assert!(w.d.picker.highlighted().is_some());
    assert!((w.d.viewport.scroll.remaining() - moved).abs() < 0.1);
    w.click(pos2(522., 774.));
    w.frame(vec![E::Text("Овощи :брокколи".to_owned())]);
    w.frame(vec![]);
    w.key(Key::Tab, Mods::NONE);
    assert_eq!(w.d.draft.text, "Овощи 🥦 ");
    assert_eq!(w.d.histories[&chat].len(), count);
    assert!(w.d.emoji_open && w.d.emoji_dock.is_some());
}

#[test]
fn dock_picker_moves_between_popup_and_column_without_losing_draft_or_search() {
    let mut w = Window::new();
    let chat = w.d.active.unwrap();
    let count = w.d.histories[&chat].len();
    w.d.focus_composer = true;
    w.frame(vec![]);
    w.frame(vec![E::Text("черновик ".into())]);
    w.key(Key::E, Mods::CTRL | Mods::COMMAND);
    w.frame(vec![E::Text("ракета".into())]);
    w.frame(vec![]);
    assert!(w.d.emoji_open && w.d.emoji_dock.is_none());
    w.click(pos2(1066., 307.));
    assert!(w.d.emoji_open && w.d.emoji_dock.is_some());
    w.click(pos2(880., 145.));
    assert_eq!(w.d.draft.text, "черновик 🚀");
    w.frame(vec![E::Text("!".into())]);
    assert_eq!(w.d.draft.text, "черновик 🚀!");
    assert!(w.d.emoji_dock.is_some());
    w.click(pos2(1142., 25.));
    w.frame(vec![]);
    assert!(w.d.emoji_open && w.d.emoji_dock.is_none());
    w.click(pos2(807., 426.));
    assert_eq!(w.d.draft.text, "черновик 🚀!🚀");
    w.key(Key::Escape, Mods::NONE);
    assert!(!w.d.emoji_open);
    assert_eq!(w.d.histories[&chat].len(), count);
}

fn dock_window(scene: &str) -> Window {
    let mut w = Window::new();
    w.d.picker_scene(scene, &w.p);
    for _ in 0..4 {
        w.frame(vec![]);
    }
    assert!(w.d.emoji_open && w.d.emoji_dock.is_some());
    w
}

#[test]
fn dock_picker_sends_stickers_gif_and_text_without_closing_or_replaying() {
    let mut w = dock_window("dock-stickers");
    let chat = w.d.active.unwrap();
    let count = w.d.histories[&chat].len();
    w.d.draft.text = "позже".into();
    w.click(pos2(896., 180.));
    assert_eq!(w.d.histories[&chat].len(), count + 1);
    assert!(w.d.emoji_open && w.d.emoji_dock.is_some());
    assert_eq!(
        w.d.histories[&chat].latest().unwrap().media.kind,
        MediaKind::Sticker
    );
    w.click(pos2(967., 180.));
    assert_eq!(w.d.histories[&chat].len(), count + 2);
    w.click(pos2(1090., 25.));
    w.frame(vec![]);
    w.click(pos2(913., 203.));
    assert_eq!(w.d.histories[&chat].len(), count + 3);
    assert_eq!(
        w.d.histories[&chat].latest().unwrap().media.kind,
        MediaKind::Animation
    );
    assert_eq!(w.d.draft.text, "позже");
    assert!(w.d.emoji_open && w.d.emoji_dock.is_some());
    w.click(pos2(527., 774.));
    w.key(Key::Enter, Mods::NONE);
    assert_eq!(w.d.histories[&chat].len(), count + 4);
    assert!(w.d.emoji_open && w.d.emoji_dock.is_some());
    w.click(pos2(1216., 25.));
    assert!(!w.d.emoji_open && w.d.emoji_dock.is_none());
}

#[test]
fn dock_picker_shrinks_and_returns_without_reloading_or_inserting_a_result() {
    let mut w = dock_window("dock-gifs");
    let chat = w.d.active.unwrap();
    let count = w.d.histories[&chat].len();
    let initial = w.d.stickers.data.items.len();
    assert_eq!(initial, 3);
    for (width, dock) in [
        (1180., true),
        (1160., false),
        (902., false),
        (432., false),
        (1300., true),
    ] {
        w.size.x = width;
        for _ in 0..3 {
            w.frame(vec![]);
        }
        assert!(w.d.emoji_open);
        assert_eq!(w.d.emoji_dock.is_some(), dock, "width {width}");
        assert_eq!(w.d.stickers.data.items.len(), initial);
        assert!(w.d.stickers.pending.is_none());
        assert_eq!(w.d.histories[&chat].len(), count);
    }
    w.p.streamer = true;
    w.frame(vec![]);
    assert!(!w.d.emoji_open && w.d.emoji_dock.is_none() && w.d.stickers.data.items.is_empty());
}

#[test]
fn dock_picker_honours_review_and_cancels_on_chat_or_selection_change() {
    let mut w = dock_window("dock-stickers");
    let chat = w.d.active.unwrap();
    let count = w.d.histories[&chat].len();
    w.p.confirm_quick_media = true;
    w.click(pos2(896., 180.));
    assert!(matches!(w.d.sheet, Sheet::StickerReview));
    assert!(!w.d.emoji_open && w.d.emoji_dock.is_none());
    assert_eq!(w.d.histories[&chat].len(), count);
    w.d.sheet = Sheet::None;
    w.frame(vec![]);
    w.d.picker_scene("dock-stickers", &w.p);
    w.frame(vec![]);
    w.d.active = Some(w.d.me);
    w.frame(vec![]);
    assert!(!w.d.emoji_open && w.d.emoji_dock.is_none() && w.d.stickers.data.items.is_empty());
    w.d.active = Some(chat);
    w.d.picker_scene("dock-emoji", &w.p);
    w.frame(vec![]);
    w.d.selected
        .insert(w.d.histories[&chat].latest().unwrap().id);
    w.frame(vec![]);
    assert!(!w.d.emoji_open && w.d.emoji_dock.is_none());
    assert_eq!(w.d.histories[&chat].len(), count);
}

#[test]
fn hover_picker_threshold_gap_timeout_and_escape_are_stable() {
    let mut w = hover_window();
    let owner = pos2(331., 581.);
    let away = pos2(421., 295.);
    w.frame(vec![E::PointerMoved(owner)]);
    w.time += 0.13;
    w.frame(vec![]);
    assert!(!w.d.emoji_open);
    w.frame(vec![E::PointerMoved(away)]);
    w.time += 0.2;
    w.frame(vec![]);
    assert!(!w.d.emoji_open);
    hover_for(&mut w, owner, 0.19);
    assert!(w.d.emoji_open);
    hover_for(&mut w, pos2(331., 558.), 0.5);
    assert!(w.d.emoji_open);
    hover_for(&mut w, away, 0.21);
    assert!(w.d.emoji_open);
    hover_for(&mut w, pos2(180., 190.), 0.5);
    assert!(w.d.emoji_open);
    hover_for(&mut w, away, 0.31);
    assert!(!w.d.emoji_open);
    hover_for(&mut w, owner, 0.19);
    assert!(w.d.emoji_open);
    w.key(Key::Escape, Mods::NONE);
    hover_for(&mut w, owner + vec2(1., 0.), 0.5);
    assert!(!w.d.emoji_open);
    w.frame(vec![E::PointerMoved(away)]);
    hover_for(&mut w, owner, 0.19);
    assert!(w.d.emoji_open);
}

fn hover_window() -> Window {
    let mut w = Window::new();
    w.size = vec2(432., 620.);
    w.d.focus_composer = true;
    for _ in 0..3 {
        w.frame(vec![]);
    }
    w
}
fn hover_for(w: &mut Window, pos: Pos2, secs: f64) {
    w.frame(vec![E::PointerMoved(pos)]);
    w.time += secs;
    w.frame(vec![]);
}

#[test]
fn hover_picker_keeps_typing_in_composer_until_explicit_search() {
    let mut w = hover_window();
    let chat = w.d.active.unwrap();
    let n = w.d.histories[&chat].len();
    w.frame(vec![E::Text("черно".into())]);
    hover_for(&mut w, pos2(331., 581.), 0.2);
    assert!(w.d.emoji_open);
    w.frame(vec![E::Text("вик ".into())]);
    assert_eq!(w.d.draft.text, "черновик ");
    assert!(!w.d.emoji_open);
    w.frame(vec![E::PointerMoved(pos2(410., 211.))]);
    hover_for(&mut w, pos2(331., 581.), 0.2);
    assert!(w.d.emoji_open);
    w.key(Key::E, Mods::CTRL | Mods::COMMAND);
    assert!(w.d.emoji_open);
    w.frame(vec![E::Text("ракета".into())]);
    w.key(Key::Enter, Mods::NONE);
    assert_eq!(w.d.draft.text, "черновик 🚀");
    assert_eq!(w.d.histories[&chat].len(), n);
}

#[test]
fn hover_picker_click_pins_search_and_send_are_deliberate() {
    let mut w = hover_window();
    let chat = w.d.active.unwrap();
    let n = w.d.histories[&chat].len();
    let owner = pos2(331., 581.);
    let away = pos2(421., 295.);
    hover_for(&mut w, owner, 0.2);
    assert!(w.d.emoji_open);
    w.click(owner);
    hover_for(&mut w, away, 0.5);
    assert!(w.d.emoji_open);
    w.click(owner);
    assert!(!w.d.emoji_open);
    w.frame(vec![E::PointerMoved(away)]);
    hover_for(&mut w, owner, 0.2);
    w.click(pos2(65., 165.));
    hover_for(&mut w, away, 0.5);
    w.frame(vec![E::Text("улыбка".into())]);
    assert!(w.d.emoji_open);
    assert!(w.d.draft.text.is_empty());
    w.key(Key::Escape, Mods::NONE);
    hover_for(&mut w, owner, 0.2);
    w.click(pos2(183., 114.));
    hover_for(&mut w, pos2(55., 265.), 0.5);
    assert_eq!(w.d.histories[&chat].len(), n);
    w.click(pos2(55., 265.));
    assert_eq!(w.d.histories[&chat].len(), n + 1);
    assert!(!w.d.emoji_open);
}

#[test]
fn hover_picker_respects_focus_streamer_drag_and_preferences() {
    let mut w = hover_window();
    let owner = pos2(331., 581.);
    let away = pos2(421., 295.);
    w.p.streamer = true;
    hover_for(&mut w, owner, 0.5);
    assert!(!w.d.emoji_open);
    w.p.streamer = false;
    w.frame(vec![E::PointerMoved(away)]);
    w.frame(vec![E::PointerButton {
        pos: away,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Mods::NONE,
    }]);
    hover_for(&mut w, owner, 0.5);
    w.frame(vec![E::PointerButton {
        pos: owner,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Mods::NONE,
    }]);
    assert!(!w.d.emoji_open);
    w.frame(vec![E::PointerMoved(away)]);
    hover_for(&mut w, owner, 0.2);
    assert!(w.d.emoji_open);
    w.focused_frame(vec![], false);
    assert!(!w.d.emoji_open);
    w.frame(vec![E::PointerMoved(away)]);
    w.p.hover_picker = false;
    hover_for(&mut w, owner, 0.5);
    assert!(!w.d.emoji_open);
    w.click(owner);
    assert!(w.d.emoji_open);
}

#[test]
fn quick_picker_switches_tabs_and_sends_once_without_losing_draft() {
    let mut w = picker_window();
    let chat = w.d.active.unwrap();
    let n = w.d.histories[&chat].len();
    w.d.draft.text = "на потом".into();
    w.click(pos2(183., 114.));
    assert!(matches!(w.d.sheet, Sheet::None));
    assert_eq!(w.d.stickers.data.items.len(), 24);
    w.click(pos2(55., 265.));
    assert_eq!(w.d.histories[&chat].len(), n + 1);
    assert_eq!(
        w.d.histories[&chat].latest().unwrap().media.kind,
        MediaKind::Sticker
    );
    assert_eq!(w.d.draft.text, "на потом");
    assert!(!w.d.emoji_open);
    w.click(pos2(331., 581.));
    w.click(pos2(280., 114.));
    assert_eq!(w.d.stickers.data.items.len(), 3);
    w.click(pos2(180., 267.));
    assert!(!w.d.emoji_open);
    assert!(matches!(w.d.sheet, Sheet::None));
    assert_eq!(w.d.histories[&chat].len(), n + 2);
    assert_eq!(
        w.d.histories[&chat].latest().unwrap().media.kind,
        MediaKind::Animation
    );
    assert_eq!(w.d.draft.text, "на потом");
}
#[test]
fn quick_picker_local_search_multiple_faces_and_escape_do_not_send() {
    let mut w = picker_window();
    let chat = w.d.active.unwrap();
    let n = w.d.histories[&chat].len();
    w.click(pos2(39., 239.));
    assert!(w.d.emoji_open);
    assert_eq!(w.d.draft.text, "😀");
    w.click(pos2(66., 165.));
    w.frame(vec![E::Text("ракета".into())]);
    w.frame(vec![]);
    assert_eq!(w.d.draft.text, "😀");
    w.click(pos2(38., 239.));
    assert_eq!(w.d.draft.text, "😀🚀");
    w.key(Key::Escape, Mods::NONE);
    assert!(!w.d.emoji_open);
    assert_eq!(w.d.active, Some(chat));
    assert_eq!(w.d.histories[&chat].len(), n);
}
#[test]
fn quick_picker_gif_query_waits_for_enter_and_review_switch_overrides_send() {
    let mut w = picker_window();
    let chat = w.d.active.unwrap();
    let n = w.d.histories[&chat].len();
    w.p.confirm_quick_media = true;
    w.click(pos2(280., 114.));
    w.click(pos2(91., 164.));
    w.frame(vec![E::Text("радость".into())]);
    w.frame(vec![]);
    assert_eq!(w.d.stickers.data.items.len(), 3);
    assert!(w.d.stickers.query.is_empty());
    assert!(w.d.draft.empty());
    w.key(Key::Enter, Mods::NONE);
    assert_eq!(w.d.stickers.query, "радость");
    assert_eq!(w.d.stickers.data.items.len(), 6);
    w.click(pos2(71., 263.));
    assert!(matches!(w.d.sheet, Sheet::StickerReview));
    assert_eq!(w.d.histories[&chat].len(), n);
}

#[test]
fn deletion_event_retains_only_ordinary_loaded_text_on_this_profile() {
    let mut w = Window::new();
    let chat = w.d.active.unwrap();
    let item = |id| Message {
        chat,
        sender: chat,
        id,
        time: 1000,
        text: format!("Входящее {id}"),
        ..Default::default()
    };
    for id in 601..=610 {
        w.d.histories.get_mut(&chat).unwrap().upsert(item(id));
    }
    w.d.event(Wire::Deleted(Some(chat), vec![601]), &w.ctx, &w.p);
    assert!(w.d.local.copies.is_empty());
    w.d.local.copies.enabled = true;
    w.d.obscured = true;
    w.d.event(Wire::Deleted(Some(chat), vec![602]), &w.ctx, &w.p);
    w.d.obscured = false;
    w.p.streamer = true;
    w.d.event(Wire::Deleted(Some(chat), vec![603]), &w.ctx, &w.p);
    w.p.streamer = false;
    w.d.queue.push_back((
        554,
        Request::Delete {
            chat,
            ids: vec![604],
        },
    ));
    let h = w.d.histories.get_mut(&chat).unwrap();
    h.update(605, |m| m.expires = Some(4000000000));
    h.update(606, |m| m.protected = true);
    h.update(607, |m| m.outgoing = true);
    h.update(608, |m| m.sender = 777000);
    w.d.event(
        Wire::Deleted(None, vec![604, 605, 606, 607, 608, 609, 609, 55555]),
        &w.ctx,
        &w.p,
    );
    let copies =
        w.d.local
            .copies
            .iter()
            .map(|v| (v.id, v.body.as_str()))
            .collect::<Vec<_>>();
    assert_eq!(copies, vec![(609, "Входящее 609")]);
    assert!(w.d.histories[&chat].get(609).is_none());
    let mut now_protected = w.d.chats[&chat].clone();
    now_protected.protected = true;
    w.d.merge_dialogs(vec![now_protected]);
    assert!(w.d.local.copies.is_empty());
    w.d.event(Wire::Deleted(Some(chat), vec![610]), &w.ctx, &w.p);
    assert!(w.d.local.copies.is_empty());
}

#[test]
fn one_time_copy_option_is_scoped_to_existing_profile_and_can_be_switched_off() {
    let mut w = Window::new();
    let base = std::env::temp_dir().join(format!(
        "ayu-copy-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir(&base).unwrap();
    let test_profile = Profile::at(&base, 0).unwrap();
    let marker = test_profile.dir.join("enable-text-copies");
    std::fs::create_dir_all(&test_profile.dir).unwrap();
    std::fs::write(&marker, b"on").unwrap();
    w.d.profile = Some(test_profile.clone());
    w.d.consume_copy_choice();
    assert!(!w.d.local.copies.enabled && marker.exists());
    std::fs::write(test_profile.dir.join("telegram.bin"), b"fixture").unwrap();
    w.d.consume_copy_choice();
    assert!(w.d.local.copies.enabled && !marker.exists());
    w.d.local.copies.enabled = false;
    w.d.consume_copy_choice();
    assert!(!w.d.local.copies.enabled);
    w.d.profile = None;
    std::fs::remove_file(test_profile.dir.join("telegram.bin")).unwrap();
    std::fs::remove_dir(test_profile.dir).unwrap();
    std::fs::remove_dir(base).unwrap();
}

#[test]
fn retained_row_opens_read_only_detail_and_does_not_take_selection_or_draft() {
    let mut w = Window::new();
    let chat = w.d.active.unwrap();
    w.d.local.copies.enabled = true;
    w.d.event(Wire::Deleted(Some(chat), vec![539, 537]), &w.ctx, &w.p);
    w.d.draft.text = "Не отправлять".to_owned();
    for _ in 0..4 {
        w.frame(vec![])
    }
    let (rect, alpha) = w
        .ctx
        .data(|d| d.get_temp::<(Rect, f32)>(Id::unique(("local-copy-rect", chat, 539i32))))
        .expect("visible copy");
    assert!((0.7..=1.).contains(&alpha));
    let data = serde_json::to_string(&w.d.local.copies).unwrap();
    assert!(!data.contains("fade_started"));
    let archive = serde_json::from_str::<Copies>(&data).unwrap();
    assert!(archive.iter().all(|v| v.fade_started.is_none()));
    w.p.animate = false;
    w.frame(vec![]);
    let (same, alpha) = w
        .ctx
        .data(|d| d.get_temp::<(Rect, f32)>(Id::unique(("local-copy-rect", chat, 539i32))))
        .unwrap();
    assert_eq!(alpha, 0.7);
    assert_eq!(same, rect);
    w.p.deleted_opacity = 45;
    w.frame(vec![]);
    let adjusted = w
        .ctx
        .data(|d| d.get_temp::<(Rect, f32)>(Id::unique(("local-copy-rect", chat, 539i32))))
        .unwrap();
    assert_eq!(adjusted, (rect, 0.45));
    w.p.fade_deleted = false;
    w.frame(vec![]);
    let (again, alpha) = w
        .ctx
        .data(|d| d.get_temp::<(Rect, f32)>(Id::unique(("local-copy-rect", chat, 539i32))))
        .unwrap();
    assert_eq!((again, alpha), (rect, 1.));
    w.click(rect.center());
    assert!(
        matches!(w.d.sheet,Sheet::Copies(Some(c),Some(539)) if c==chat),
        "{:?}",
        w.d.sheet
    );
    assert!(w.d.selected.is_empty());
    assert!(w.d.draft.reply.is_none());
    assert_eq!(w.d.draft.text, "Не отправлять");
    w.key(Key::Escape, Mods::NONE);
    assert!(!w.d.sheet.open());
    assert!(w.d.local.copies.erase(Some(chat), Some(539)));
    w.frame(vec![]);
    assert_eq!(w.d.local.copies.iter().count(), 1);
    assert!(w.d.histories[&chat].get(539).is_none());
}

#[test]
fn localized_catalog_autocomplete_inserts_emoji_without_sending_and_supports_undo() {
    let mut w = Window::new();
    let c = w.d.active.unwrap();
    let before = w.d.histories[&c].len();
    w.d.focus_composer = true;
    w.frame(vec![]);
    w.frame(vec![E::Text("Овощи :брокколи".to_owned())]);
    w.frame(vec![]);
    w.key(Key::Tab, Mods::NONE);
    assert_eq!(w.d.draft.text, "Овощи 🥦 ");
    assert_eq!(w.d.local.recent_emoji.first().unwrap(), "🥦");
    assert_eq!(w.d.histories[&c].len(), before);
    w.key(Key::Z, Mods::COMMAND);
    assert_eq!(w.d.draft.text, "Овощи :брокколи");
}

#[test]
fn history_of_edits_is_optional_ignores_metadata_and_is_erased_on_delete() {
    let mut w = Window::new();
    let chat = w.d.active.unwrap();
    let mut msg = w.d.histories[&chat].get(540).unwrap().clone();
    let edit =
        |w: &mut Window, m: &Message| w.d.event(Wire::Edited(Box::new(m.clone())), &w.ctx, &w.p);
    msg.text = "Первая правка".into();
    msg.edit_time = Some(msg.time + 10);
    edit(&mut w, &msg);
    assert!(w.d.local.revisions.is_empty());
    w.d.local.revisions.enabled = true;
    msg.views = Some(4);
    edit(&mut w, &msg);
    assert!(w.d.local.revisions.is_empty());
    let earlier = msg.clone();
    msg.text = "Финальная версия".into();
    msg.edit_time = Some(msg.time + 20);
    edit(&mut w, &msg);
    edit(&mut w, &msg);
    edit(&mut w, &earlier);
    assert_eq!(
        w.d.local
            .revisions
            .for_message(chat, 540)
            .map(|v| v.body.as_str())
            .collect::<Vec<_>>(),
        ["Первая правка"]
    );
    w.d.sheet = Sheet::Revisions(chat, 540);
    w.frame(vec![]);
    w.d.local.copies.enabled = true;
    w.d.event(Wire::Deleted(None, vec![540]), &w.ctx, &w.p);
    w.frame(vec![]);
    assert!(w.d.local.revisions.is_empty());
    assert_eq!(
        w.d.local.copies.iter().next().unwrap().body,
        "Финальная версия"
    );
    assert!(w.d.histories[&chat].get(540).is_none());
}
#[test]
fn edit_history_does_not_cross_streamer_lock_filter_or_protection() {
    let mut w = Window::new();
    let chat = w.d.active.unwrap();
    let mut msg = w.d.histories[&chat].get(540).unwrap().clone();
    w.d.local.revisions.enabled = true;
    for n in 1..=5 {
        msg.edit_time = Some(msg.time + n);
        msg.text = format!("Текст {n}");
        w.d.obscured = n == 1;
        w.p.streamer = n == 2;
        if n == 3 {
            w.d.local.hidden.insert((chat, 540));
        } else {
            w.d.local.hidden.remove(&(chat, 540));
        }
        if n == 5 {
            msg.protected = true;
        }
        w.d.event(Wire::Edited(Box::new(msg.clone())), &w.ctx, &w.p);
        assert_eq!(w.d.local.revisions.has(chat, 540), n == 4);
    }
}

fn open_unread_exhibition(w: &mut Window, through: MsgId) -> (Ticket, crate::telegram::Origin) {
    w.d.open_dialog(-201);
    w.frame(vec![]);
    let topic = w.d.threads.topics.iter_mut().find(|t| t.id == 84).unwrap();
    topic.read = through;
    topic.last = 700;
    topic.unread = 120;
    let topic = topic.clone();
    w.d.show_thread(-201, None, -201, topic);
    let (ticket, origin) = w.d.viewport.locating.unwrap();
    assert_eq!(
        origin,
        crate::telegram::Origin::TopicUnread {
            top: 84,
            after: through
        }
    );
    assert!(
        w.d.queue
            .iter()
            .any(|(k, r)| *k == ticket && matches!(r, Request::Locate(-201, _)))
    );
    assert!(!w.d.queue.iter().any(|(_, r)| matches!(
        r,
        Request::ThreadPage {
            chat: -201,
            top: 84,
            ..
        }
    )));
    // We inject the deterministic reply directly in the tests below.
    w.d.queue.retain(|(k, _)| *k != ticket);
    (ticket, origin)
}

#[test]
fn forum_unread_lands_inside_topic_before_reading_and_updates_only_that_badge() {
    let mut w = Window::new();
    let (ticket, origin) = open_unread_exhibition(&mut w, 100);
    w.d.histories.get_mut(&-201).unwrap().remove(&[100, 103]);
    let mut messages: Vec<_> = (91..=148)
        .filter(|i| *i != 100)
        .map(|id| Message {
            id,
            chat: -201,
            thread: Some(if id == 101 { 41 } else { 84 }),
            author: "Тест".into(),
            text: format!("Ветка {id}"),
            time: 1_780_000_000 + i64::from(id),
            outgoing: id == 102,
            expires: (id == 104).then_some(1),
            ..Default::default()
        })
        .collect();
    messages.reverse();
    w.d.location_ready(
        -201,
        origin,
        ticket,
        Ok(Reply::Around {
            messages,
            older_end: false,
            newer_end: false,
        }),
        &w.ctx,
        &w.p,
    );
    assert_eq!(w.d.viewport.marker, Some(105));
    let h = w.d.histories[&-201].lookback.as_ref().unwrap();
    assert!(h.thread && h.anchor == 84 && !h.latest);
    assert!(h.history.get(101).is_none() && h.history.get(103).is_none());
    let count = |w: &Window| {
        w.d.threads
            .topics
            .iter()
            .find(|t| t.id == 84)
            .unwrap()
            .unread
    };
    w.focused_frame(vec![], false);
    assert_eq!(w.d.viewport.marker, Some(105));
    assert!(!w.d.viewport.scroll.at_end());
    assert!(
        !w.d.queue
            .iter()
            .any(|(_, r)| matches!(r, Request::ReadThread { .. }))
    );
    assert_eq!(count(&w), 120);
    for through in [106, 106, 105] {
        w.d.event(
            Wire::ReadTopic {
                chat: -201,
                top: 84,
                through,
            },
            &w.ctx,
            &w.p,
        );
        assert_eq!(count(&w), 118);
    }
    assert_eq!(w.d.threads.current.as_ref().unwrap().read, 106);
    w.frame(vec![]);
    assert!(w.d.threads.current.as_ref().unwrap().read < 148);
    assert!(w.d.update_read.is_none());
    assert!(w.d.histories[&-201].lookback.as_ref().unwrap().thread);
}
#[test]
fn forum_unread_waits_on_hidden_pages_and_can_retry_or_jump_to_latest() {
    use crate::telegram::Origin;
    let mut w = Window::new();
    let (ticket, origin) = open_unread_exhibition(&mut w, 210);
    let messages = (211..=240)
        .map(|id| Message {
            id,
            chat: -201,
            thread: Some(84),
            outgoing: true,
            ..Default::default()
        })
        .collect();
    w.d.location_ready(
        -201,
        origin,
        ticket,
        Ok(Reply::Around {
            messages,
            older_end: false,
            newer_end: false,
        }),
        &w.ctx,
        &w.p,
    );
    let next = Origin::TopicUnread {
        top: 84,
        after: 240,
    };
    assert_eq!(w.d.viewport.retry, Some(next));
    w.d.locate(-201, next);
    let (again, point) = w.d.viewport.locating.unwrap();
    assert_eq!(point, next);
    w.d.location_ready(-201, origin, ticket, Err("Устаревшее".into()), &w.ctx, &w.p);
    assert_eq!(w.d.viewport.locating, Some((again, next)));
    w.d.location_ready(-201, next, again, Err("Соединение".into()), &w.ctx, &w.p);
    assert_eq!(w.d.viewport.retry, Some(next));
    assert!(w.d.threads.current.as_ref().is_some_and(|t| t.top == 84));
    w.d.latest(-201);
    assert!(w.d.viewport.retry.is_none());
    assert!(w.d.queue.iter().any(|(_, r)| matches!(
        r,
        Request::ThreadPage {
            chat: -201,
            top: 84,
            before: 0
        }
    )));
}
#[test]
fn forum_unread_does_not_steal_another_topic_or_explicit_message_link() {
    let mut w = Window::new();
    let (ticket, origin) = open_unread_exhibition(&mut w, 85);
    let topic =
        w.d.threads
            .topics
            .iter()
            .find(|t| t.id == 84)
            .unwrap()
            .clone();
    w.d.linked_topic(-201, topic, 88);
    assert_eq!(w.d.viewport.jump, Some(88));
    assert!(w.d.viewport.locating.is_none());
    assert!(w.d.viewport.marker.is_none());
    let other =
        w.d.threads
            .topics
            .iter()
            .find(|t| t.id == 41)
            .unwrap()
            .clone();
    w.d.show_thread(-201, None, -201, other);
    w.d.location_ready(
        -201,
        origin,
        ticket,
        Ok(Reply::Around {
            messages: vec![Message {
                id: 88,
                chat: -201,
                thread: Some(84),
                ..Default::default()
            }],
            older_end: true,
            newer_end: true,
        }),
        &w.ctx,
        &w.p,
    );
    assert_eq!(w.d.threads.current.as_ref().unwrap().top, 41);
    assert_eq!(w.d.histories[&-201].lookback.as_ref().unwrap().anchor, 41);
    assert!(w.d.viewport.marker.is_none());
}

#[test]
fn forum_partial_reads_are_reapplied_after_a_stale_page() {
    let mut w = Window::new();
    w.d.open_dialog(-201);
    w.frame(vec![]);
    let mut batch = w.d.threads.topics.clone();
    let expected = batch.iter_mut().find(|v| v.id == 84).unwrap();
    expected.read = 84;
    expected.unread = 4;
    expected.last = 90;
    w.d.select(-201);
    w.d.demo_history(-201, 90);
    w.d.forum.start_page();
    w.d.forum.pending_read(84, 87);
    w.d.forum.pending_read(84, 86);
    w.d.forum
        .apply_page(-201, "", &mut batch, w.d.histories.get(&-201));
    let v = batch.iter_mut().find(|v| v.id == 84).unwrap();
    assert_eq!((v.read, v.unread), (87, 2));
    v.read_through(88, w.d.histories.get(&-201));
    assert_eq!(v.unread, 2);
    v.read_through(89, w.d.histories.get(&-201));
    assert_eq!(v.unread, 1);
    v.read_through(90, w.d.histories.get(&-201));
    assert_eq!(v.unread, 0);
}

#[test]
fn switching_forum_topics_restores_row_and_fraction_unless_an_exact_link_was_used() {
    let mut w = Window::new();
    w.size = vec2(938., 575.);
    w.d.open_dialog(-201);
    w.frame(vec![]);
    let mut exhibit =
        w.d.threads
            .topics
            .iter()
            .find(|v| v.id == 84)
            .unwrap()
            .clone();
    let design =
        w.d.threads
            .topics
            .iter()
            .find(|v| v.id == 41)
            .unwrap()
            .clone();
    exhibit.unread = 0;
    w.d.show_thread(-201, None, -201, exhibit.clone());
    for _ in 0..4 {
        w.frame(vec![]);
    }
    w.d.viewport.scroll.jump(103.375);
    w.frame(vec![]);
    let expected = w.d.viewport.anchor().unwrap();
    w.d.show_thread(-201, None, -201, design.clone());
    w.frame(vec![]);
    w.d.show_thread(-201, None, -201, exhibit.clone());
    assert_eq!(w.d.viewport.jump, Some(expected.0));
    assert_eq!(w.d.viewport.jump_offset, Some(expected.1));
    for _ in 0..4 {
        w.frame(vec![]);
    }
    let actual = w.d.viewport.anchor().unwrap();
    assert_eq!(actual.0, expected.0);
    assert!(
        (actual.1 - expected.1).abs() < 1.,
        "{actual:?} != {expected:?}"
    );
    w.d.show_thread(-201, None, -201, design);
    w.d.linked_topic(-201, exhibit, 89);
    assert_eq!(w.d.viewport.jump, Some(89));
    assert!(w.d.viewport.jump_offset.is_none());
}

#[test]
fn deleted_topic_bookmark_is_dropped_and_an_unavailable_link_loads_the_thread_tail() {
    let mut w = Window::new();
    w.size = vec2(920., 566.);
    w.d.open_dialog(-201);
    w.frame(vec![]);
    let mut exhibit =
        w.d.threads
            .topics
            .iter()
            .find(|v| v.id == 84)
            .unwrap()
            .clone();
    exhibit.unread = 0;
    w.d.threads
        .topics
        .iter_mut()
        .find(|v| v.id == 84)
        .unwrap()
        .unread = 0;
    w.d.show_thread(-201, None, -201, exhibit.clone());
    for _ in 0..4 {
        w.frame(vec![]);
    }
    w.d.viewport.scroll.jump(125.);
    let (id, _) = w.d.viewport.anchor().unwrap();
    w.d.leave_thread();
    w.d.forum_deletions(-201, &[id]);
    w.d.show_thread(-201, None, -201, exhibit.clone());
    assert!(w.d.viewport.jump.is_none());
    w.d.linked_topic(-201, exhibit, 9876);
    let ticket = w.d.travel.pending.unwrap();
    let idx = w.d.queue.iter().position(|(k, _)| *k == ticket).unwrap();
    let (_, req) = w.d.queue.remove(idx).unwrap();
    w.d.pending.insert(ticket, req);
    w.d.event(
        Wire::Reply(
            ticket,
            Ok(Reply::Around {
                messages: vec![],
                older_end: true,
                newer_end: true,
            }),
        ),
        &w.ctx,
        &w.p,
    );
    assert!(w.d.viewport.jump.is_none());
    assert_eq!(w.d.threads.current.as_ref().unwrap().top, 84);
    assert!(w.d.queue.iter().any(|(_, r)| matches!(
        r,
        Request::ThreadPage {
            chat: -201,
            top: 84,
            before: 0
        }
    )));
    for _ in 0..3 {
        w.frame(vec![]);
    }
    assert!(!w.d.histories[&-201].visible().is_empty());
}

fn by_emoji_window(face: &str) -> Window {
    let mut w = Window::new();
    w.size = vec2(420., 560.);
    w.d.draft.text = face.into();
    w.d.focus_composer = true;
    for _ in 0..5 {
        w.frame(vec![]);
    }
    w
}
#[test]
fn sticker_hints_click_sends_once_and_clears_only_the_trigger_emoji() {
    let mut w = by_emoji_window("😊");
    let chat = w.d.active.unwrap();
    let n = w.d.histories[&chat].len();
    w.click(pos2(56., 438.));
    assert_eq!(w.d.histories[&chat].len(), n + 1);
    assert!(w.d.draft.text.is_empty());
    let m = w.d.histories[&chat].latest().unwrap();
    assert_eq!(m.media.kind, MediaKind::Sticker);
    assert_eq!(m.media.object_id, 1);
    assert!(!w.d.sheet.open());
    assert!(!w.d.emoji_open);
}
#[test]
fn sticker_hints_dismiss_and_review_preserve_the_draft_without_sending() {
    let mut w = by_emoji_window("😊");
    let chat = w.d.active.unwrap();
    let n = w.d.histories[&chat].len();
    w.p.confirm_quick_media = true;
    w.click(pos2(56., 438.));
    assert!(matches!(w.d.sheet, Sheet::StickerReview));
    assert_eq!(w.d.histories[&chat].len(), n);
    w.key(Key::Escape, Mods::NONE);
    for _ in 0..3 {
        w.frame(vec![]);
    }
    if matches!(w.d.sheet, Sheet::Stickers) {
        w.key(Key::Escape, Mods::NONE);
    }
    for _ in 0..3 {
        w.frame(vec![]);
    }
    w.key(Key::Escape, Mods::NONE);
    assert_eq!(w.d.active, Some(chat));
    assert_eq!(w.d.draft.text, "😊");
    assert_eq!(w.d.histories[&chat].len(), n);
    assert!(!w.d.sticker_hints.dismiss());
}
#[test]
fn sticker_hints_no_local_match_needs_a_click_to_open_remote_search() {
    let mut w = by_emoji_window("👩🏽‍💻");
    let chat = w.d.active.unwrap();
    let n = w.d.histories[&chat].len();
    assert!(!w.d.emoji_open);
    assert!(w.d.stickers.query.is_empty());
    w.click(pos2(61., 461.));
    assert!(w.d.emoji_open);
    assert_eq!(w.d.stickers.query, "👩🏽‍💻");
    assert_eq!(w.d.draft.text, "👩🏽‍💻");
    assert_eq!(w.d.histories[&chat].len(), n);
}
#[test]
fn sticker_hints_enter_sends_the_emoji_as_text_and_can_be_disabled() {
    let mut w = by_emoji_window("😊");
    let chat = w.d.active.unwrap();
    let n = w.d.histories[&chat].len();
    w.key(Key::Enter, Mods::NONE);
    w.frame(vec![]);
    assert_eq!(w.d.histories[&chat].len(), n + 1);
    let m = w.d.histories[&chat].latest().unwrap();
    assert_eq!(m.text, "😊");
    assert_ne!(m.media.kind, MediaKind::Sticker);
    w.d.draft.text = "😊".into();
    w.p.sticker_hints = false;
    for _ in 0..3 {
        w.frame(vec![]);
    }
    assert!(!w.d.sticker_hints.dismiss());
}

#[test]
fn quick_pack_covers_switch_in_one_click_and_never_send_a_sticker() {
    let mut w = Window::new();
    w.size = vec2(900., 676.);
    w.d.draft.text = "Мой черновик".into();
    w.d.picker_scene("quick-stickers", &w.p);
    for _ in 0..4 {
        w.frame(vec![]);
    }
    let chat = w.d.active.unwrap();
    let before = w.d.histories.get(&chat).unwrap().iter().count();
    for (x, slug) in [(594., "paper1"), (633., "paper2"), (555., "paper0")] {
        w.click(pos2(x, 265.));
        assert_eq!(
            w.d.stickers.data.info.as_ref().map(|p| p.slug.as_str()),
            Some(slug)
        );
        assert_eq!(w.d.stickers.data.items.len(), 8);
        assert!(w.d.emoji_open);
        assert_eq!(w.d.draft.text, "Мой черновик");
    }
    w.click(pos2(803., 265.));
    assert_eq!(w.d.stickers.data.packs.len(), 3);
    w.click(pos2(472., 265.));
    assert_eq!(w.d.stickers.data.items.len(), 24);
    assert_eq!(w.d.histories.get(&chat).unwrap().iter().count(), before);
    assert_eq!(w.d.draft.text, "Мой черновик");
    w.key(Key::Escape, Mods::NONE);
    assert!(!w.d.emoji_open);
}

#[test]
fn long_gif_category_strip_accepts_arrows_and_trackpad_motion() {
    use crate::telegram::GifGroup;
    for gesture in [false, true] {
        let mut w = Window::new();
        w.p.smooth = false;
        w.size = vec2(900., 676.);
        w.d.draft.text = "Личный текст".into();
        w.d.picker_scene("quick-gifs", &w.p);
        for _ in 0..4 {
            w.frame(vec![]);
        }
        let chat = w.d.active.unwrap();
        let before = w.d.histories.get(&chat).unwrap().iter().count();
        w.d.stickers
            .data
            .gifs
            .as_mut()
            .unwrap()
            .groups
            .extend((6..30).map(|i| GifGroup {
                icon: 5001 + i,
                title: format!("Категория {i}"),
                emoji: "💗".into(),
            }));
        w.frame(vec![]);
        if gesture {
            w.frame(vec![
                E::PointerMoved(pos2(560., 265.)),
                E::MouseWheel {
                    delta: vec2(-273., -5.),
                    unit: MouseWheelUnit::Point,
                    source: MouseWheelSource::Trackpad,
                    phase: TouchPhase::Move,
                    modifiers: Mods::NONE,
                },
            ]);
            w.frame(vec![]);
        } else {
            w.click(pos2(810., 265.));
        }
        w.click(pos2(537., 265.));
        // Seven columns to the right. The demo rotates the results by category.
        assert_eq!(
            w.d.stickers.data.items.first().map(|v| v.id),
            Some(-3),
            "gesture={gesture}"
        );
        assert_eq!(w.d.histories.get(&chat).unwrap().iter().count(), before);
        assert_eq!(w.d.draft.text, "Личный текст");
    }
}

fn open_topic_menu(w: &mut Window, pos: Pos2) {
    w.frame(vec![E::PointerMoved(pos)]);
    for pressed in [true, false] {
        w.frame(vec![E::PointerButton {
            pos,
            pressed,
            button: PointerButton::Secondary,
            modifiers: Mods::NONE,
        }]);
    }
    w.frame(vec![]);
}
#[test]
fn topic_sidebar_can_mute_a_different_topic_without_opening_it() {
    let mut w = Window::new();
    w.d.open_dialog(-201);
    for _ in 0..3 {
        w.frame(vec![]);
    }
    let selected =
        w.d.threads
            .topics
            .iter()
            .find(|v| v.id == 84)
            .unwrap()
            .clone();
    w.d.show_thread(-201, None, -201, selected);
    for _ in 0..3 {
        w.frame(vec![]);
    }
    w.d.draft.text = "Оставить в выставках".into();
    let chat_rule = w.d.chats[&-201].notify;
    open_topic_menu(&mut w, pos2(201., 237.));
    w.click(pos2(287., 257.));
    assert!(matches!(w.d.sheet, Sheet::TopicMute(-201, 41)));
    let now = chrono::Utc::now().timestamp();
    w.frame(vec![]);
    w.click(pos2(538., 398.));
    assert!(matches!(w.d.sheet, Sheet::None));
    let group = &w.d.chats[&-201];
    assert_eq!(group.notify, chat_rule);
    assert!(w.d.alerts.topic_rule(group, Some(41)).muted(now));
    assert!(!w.d.alerts.topic_rule(group, Some(84)).muted(now));
    assert_eq!(w.d.threads.current.as_ref().unwrap().top, 84);
    assert_eq!(w.d.draft.text, "Оставить в выставках");
}

#[test]
fn media_hold_scrubs_stickers_and_gifs_without_posting_or_changing_the_draft() {
    for (tab, first, second) in [(183., 55., 120.), (280., 71., 180.)] {
        let mut w = picker_window();
        let chat = w.d.active.unwrap();
        let len = w.d.histories[&chat].len();
        w.d.draft.text = "позже".into();
        w.click(pos2(tab, 114.));
        let origin = pos2(first, 265.);
        let next = pos2(second, 265.);
        let ids: Vec<_> = w.d.stickers.data.items.iter().map(|v| v.id).collect();
        w.frame(vec![E::PointerMoved(origin)]);
        w.primary(origin, true, Mods::NONE);
        w.time += 0.15;
        w.frame(vec![]);
        assert!(w.d.media_hold.showing().is_none());
        w.time += 0.18;
        w.frame(vec![]);
        assert_eq!(w.d.media_hold.showing(), Some(ids[0]));
        w.frame(vec![E::PointerMoved(next)]);
        assert_eq!(w.d.media_hold.showing(), Some(ids[1]));
        w.primary(next, false, Mods::NONE);
        w.frame(vec![]);
        assert!(w.d.media_hold.showing().is_none() && w.d.emoji_open && !w.d.sheet.open());
        assert_eq!(w.d.histories[&chat].len(), len);
        assert_eq!(w.d.draft.text, "позже");
        w.click(origin);
        assert_eq!(w.d.histories[&chat].len(), len + 1);
    }
}

#[test]
fn media_hold_short_delay_and_alt_never_turn_release_into_quick_send() {
    use crate::settings::PeekMode;
    for (mode, mods) in [
        (PeekMode::Hold, Mods::NONE),
        (PeekMode::Hold, Mods::ALT),
        (PeekMode::Alt, Mods::ALT),
    ] {
        let mut w = picker_window();
        let c = w.d.active.unwrap();
        let n = w.d.histories[&c].len();
        w.p.peek = mode;
        w.p.peek_delay_ms = 180.;
        w.click(pos2(183., 114.));
        let at = pos2(55., 265.);
        w.frame(vec![E::PointerMoved(at)]);
        w.primary(at, true, mods);
        assert_eq!(w.d.media_hold.showing().is_some(), mods.alt);
        if !mods.alt {
            w.time += 0.185;
        }
        w.primary(at, false, mods);
        w.frame(vec![E::ModifiersChanged(Mods::NONE)]);
        assert!(w.d.emoji_open && !w.d.sheet.open());
        assert_eq!(w.d.histories[&c].len(), n);
        assert!(w.d.media_hold.showing().is_none());
    }
}

#[test]
fn media_hold_escape_focus_change_privacy_and_replacement_cancel_a_hint_or_tile() {
    for action in 0..6 {
        let hints = action == 0;
        let mut w = if hints {
            by_emoji_window("😊")
        } else {
            picker_window()
        };
        let c = w.d.active.unwrap();
        let n = w.d.histories[&c].len();
        let at = if hints {
            pos2(56., 438.)
        } else {
            w.click(pos2(183., 114.));
            pos2(55., 265.)
        };
        w.frame(vec![E::PointerMoved(at)]);
        w.primary(at, true, Mods::ALT);
        assert!(w.d.media_hold.showing().is_some(), "case {action}");
        match action {
            0 | 1 => w.key(Key::Escape, Mods::NONE),
            2 => w.focused_frame(vec![], false),
            3 => {
                w.p.streamer = true;
                w.frame(vec![]);
            }
            4 => {
                w.d.stickers.data.items.swap(0, 1);
                w.frame(vec![]);
            }
            _ => w.frame(vec![E::PointerGone]),
        }
        assert_eq!(w.d.media_hold.showing(), None, "case {action}");
        w.primary(at, false, Mods::NONE);
        assert_eq!(w.d.histories[&c].len(), n, "case {action}");
        assert!(!w.d.sheet.open());
        if hints {
            assert_eq!(w.d.draft.text, "😊");
        }
        if action == 1 {
            assert!(w.d.emoji_open);
        }
    }
}

#[test]
fn media_hold_full_catalogue_and_quick_panel_share_settings_but_not_actions() {
    use crate::settings::PeekMode;
    use crate::telegram::Shelf;
    let mut w = Window::new();
    let c = w.d.active.unwrap();
    let n = w.d.histories[&c].len();
    for (shelf, at) in [
        (Shelf::Recent, pos2(423., 310.)),
        (Shelf::SavedGifs, pos2(434., 380.)),
    ] {
        w.d.open_shelf(shelf);
        for _ in 0..4 {
            w.frame(vec![]);
        }
        w.frame(vec![E::PointerMoved(at)]);
        w.primary(at, true, Mods::NONE);
        w.time += 0.34;
        w.frame(vec![]);
        assert!(w.d.media_hold.showing().is_some());
        w.primary(at, false, Mods::NONE);
        w.frame(vec![]);
        assert!(matches!(w.d.sheet, Sheet::Stickers));
        assert_eq!(w.d.histories[&c].len(), n);
        w.click(at);
        assert!(matches!(w.d.sheet, Sheet::StickerReview));
    }
    for mode in [PeekMode::Alt, PeekMode::Off] {
        let mut w = picker_window();
        w.p.peek = mode;
        w.click(pos2(183., 114.));
        let at = pos2(55., 265.);
        w.frame(vec![E::PointerMoved(at)]);
        w.primary(at, true, Mods::NONE);
        w.time += 0.4;
        w.frame(vec![]);
        assert!(w.d.media_hold.showing().is_none());
        w.primary(at, false, Mods::NONE);
        assert!(!w.d.sheet.open());
    }
}
#[test]
fn media_hold_wheel_and_early_movement_cannot_fall_through_as_clicks() {
    for moved in [true, false] {
        let mut w = picker_window();
        let c = w.d.active.unwrap();
        let n = w.d.histories[&c].len();
        w.click(pos2(183., 114.));
        let at = pos2(55., 265.);
        w.frame(vec![E::PointerMoved(at)]);
        w.primary(at, true, Mods::NONE);
        if moved {
            w.frame(vec![E::PointerMoved(at + vec2(9., 0.))]);
            w.frame(vec![E::PointerMoved(at)]);
        } else {
            w.frame(vec![E::MouseWheel {
                unit: MouseWheelUnit::Point,
                source: MouseWheelSource::Wheel,
                phase: TouchPhase::Move,
                delta: vec2(0., -2.),
                modifiers: Mods::NONE,
            }]);
        }
        w.primary(at, false, Mods::NONE);
        assert_eq!(w.d.histories[&c].len(), n);
        assert!(w.d.emoji_open && !w.d.sheet.open());
    }
}

fn copy_window() -> Window {
    let mut w = Window::new();
    w.size = vec2(420., 560.);
    w.d.initial_scene(
        &Options {
            demo: true,
            isolated: true,
            scene: "deleted-topic".into(),
            ..Default::default()
        },
        &mut w.p,
    );
    for _ in 0..5 {
        w.frame(vec![]);
    }
    w
}

#[test]
fn topic_list_right_click_shows_the_selected_local_copies_without_opening_history() {
    let mut w = Window::new();
    w.size = vec2(440., 625.);
    w.d.open_dialog(-201);
    w.d.local.copies.enabled = true;
    for _ in 0..4 {
        w.frame(vec![]);
    }
    let current = w.d.threads.topics[1].unread;
    let at = pos2(85., 68. + 1.5 * w.p.row_height.clamp(58., 68.));
    w.frame(vec![E::PointerMoved(at)]);
    for pressed in [true, false] {
        w.frame(vec![E::PointerButton {
            pos: at,
            pressed,
            button: PointerButton::Secondary,
            modifiers: Mods::NONE,
        }]);
    }
    for _ in 0..3 {
        w.frame(vec![]);
    }
    w.click(at + vec2(80., 58.));
    for _ in 0..2 {
        w.frame(vec![]);
    }
    assert!(
        matches!(w.d.sheet, Sheet::Copies(Some(-201), None)),
        "{:?}",
        w.d.sheet
    );
    assert_eq!(w.d.copy_browser.selection(), (Some(84), ""));
    assert_eq!(w.d.active, None);
    assert!(w.d.threads.current.is_none());
    assert_eq!(w.d.threads.topics[1].unread, current);
}

#[test]
fn topic_menu_opens_copies_without_changing_topic_reads_or_composer() {
    let mut w = copy_window();
    w.key(Key::Escape, Mods::NONE);
    w.frame(vec![]);
    let reads = |w: &Window| {
        w.d.threads
            .topics
            .iter()
            .map(|t| (t.id, t.read, t.unread))
            .collect::<Vec<_>>()
    };
    let before = reads(&w);
    assert_eq!(w.d.threads.current.as_ref().unwrap().top, 84);
    w.d.draft.text = "не переключать".into();
    w.d.topic_copies(&w.ctx, -201, 41, &w.p);
    for _ in 0..3 {
        w.frame(vec![]);
    }
    assert!(matches!(w.d.sheet, Sheet::Copies(Some(-201), None)));
    assert_eq!(w.d.copy_browser.selection(), (Some(41), ""));
    w.key(Key::F, Mods::CTRL | Mods::COMMAND);
    w.frame(vec![E::Text("обложку".into())]);
    w.key(Key::Enter, Mods::NONE);
    assert!(matches!(w.d.sheet, Sheet::Copies(Some(-201), Some(819))));
    assert_eq!(w.d.threads.current.as_ref().unwrap().top, 84);
    assert_eq!(w.d.draft.text, "не переключать");
    assert_eq!(reads(&w), before);
}

#[test]
fn topic_copy_menu_checks_profile_rights_and_rejects_stale_rows() {
    let mut w = copy_window();
    w.d.sheet = Sheet::None;
    w.frame(vec![]);
    for case in 0..7 {
        w.p.streamer = case == 0;
        w.d.obscured = case == 1;
        let chat = w.d.chats.get_mut(&-201).unwrap();
        chat.protected = case == 2;
        chat.left = case == 3;
        w.d.threads
            .topics
            .iter_mut()
            .find(|t| t.id == 41)
            .unwrap()
            .hidden = case == 4;
        if case == 6 {
            w.d.leave_topic_list();
        }
        w.d.topic_copies(&w.ctx, -201, if case == 5 { 555 } else { 41 }, &w.p);
        assert!(matches!(w.d.sheet, Sheet::None), "case {case}");
        assert_eq!(w.d.copy_browser.selection(), (None, ""));
    }
}

#[test]
fn local_copy_browser_filters_input_and_resumes_the_same_topic_after_detail() {
    let mut w = copy_window();
    assert_eq!(w.d.copy_browser.selection(), (Some(84), ""));
    assert_eq!(w.d.local.copies.iter().count(), 5);
    w.d.draft.text = "черновик".into();
    w.key(Key::F, Mods::CTRL | Mods::COMMAND);
    w.frame(vec![E::Text("лев".into())]);
    w.frame(vec![]);
    assert_eq!(w.d.copy_browser.selection(), (Some(84), "лев"));
    w.click(pos2(315., 204.));
    assert!(matches!(w.d.sheet, Sheet::Copies(Some(-201), None)));
    w.click(pos2(107., 261.));
    assert!(
        matches!(w.d.sheet, Sheet::Copies(Some(-201), Some(815))),
        "{:?}",
        w.d.sheet
    );
    w.key(Key::Escape, Mods::NONE);
    assert!(matches!(w.d.sheet, Sheet::Copies(Some(-201), None)));
    assert_eq!(w.d.copy_browser.selection(), (Some(84), "лев"));
    w.key(Key::Escape, Mods::NONE);
    assert_eq!(w.d.copy_browser.selection(), (Some(84), ""));
    w.key(Key::Escape, Mods::NONE);
    assert!(!w.d.sheet.open());
    assert_eq!(w.d.copy_browser.selection(), (None, ""));
    assert_eq!(w.d.draft.text, "черновик");
}
#[test]
fn local_copy_browser_caps_the_search_respects_hidden_or_ignored_and_forgets_on_lock() {
    let mut w = copy_window();
    let at = pos2(153., 113.);
    w.click(at);
    w.frame(vec![E::Text("ВХОДА".into())]);
    w.frame(vec![]);
    assert_eq!(w.d.copy_browser.selection(), (Some(84), "ВХОДА"));
    for blocked in 0..3 {
        match blocked {
            0 => {
                w.d.local.hidden.insert((-201, 823));
            }
            1 => {
                w.d.local.hidden.clear();
                w.d.local.ignored.insert(103);
            }
            _ => {
                w.d.local.ignored.clear();
                w.d.chats.get_mut(&-201).unwrap().protected = true;
            }
        }
        w.frame(vec![]);
        w.click(pos2(120., 261.));
        assert!(
            matches!(w.d.sheet, Sheet::Copies(Some(-201), None)),
            "case {blocked}"
        );
    }
    w.d.chats.get_mut(&-201).unwrap().protected = false;
    w.frame(vec![]);
    w.click(at);
    w.key(Key::Enter, Mods::NONE);
    assert!(
        matches!(w.d.sheet, Sheet::Copies(Some(-201), Some(823))),
        "{:?}",
        w.d.sheet
    );
    w.click(pos2(64., 131.));
    w.click(at);
    w.frame(vec![E::Paste("🙏".repeat(500))]);
    assert_eq!(w.d.copy_browser.selection().1.chars().count(), 128);
    w.d.hide_for_lock(&w.ctx, None, &w.p);
    assert_eq!(w.d.copy_browser.selection(), (None, ""));
}
#[test]
fn local_copy_browser_keeps_profile_scope_and_only_clears_the_confirmed_topic() {
    let mut w = copy_window();
    w.click(pos2(320., 204.));
    assert!(matches!(
        w.d.sheet,
        Sheet::Confirm(Confirm::ClearCopies(copies::Removal::Topic(-201, 84)))
    ));
    w.key(Key::Escape, Mods::NONE);
    assert!(matches!(w.d.sheet, Sheet::Copies(Some(-201), None)));
    assert_eq!(w.d.local.copies.iter().count(), 5);
    w.d.discard_copies(copies::Removal::Topic(-201, 84));
    w.frame(vec![]);
    assert_eq!(
        w.d.local.copies.iter().map(|v| v.id).collect::<Vec<_>>(),
        vec![819, 835]
    );
    w.d.sheet = Sheet::Copies(None, None);
    for _ in 0..3 {
        w.frame(vec![]);
    }
    assert_eq!(w.d.copy_browser.selection(), (None, ""));
    w.click(pos2(122., 201.));
    assert!(matches!(w.d.sheet, Sheet::Copies(Some(-201), Some(835))));
    w.click(pos2(62., 131.));
    assert!(matches!(w.d.sheet, Sheet::Copies(None, None)));
}

#[test]
fn retained_inline_reply_opens_only_the_local_copy_and_keeps_the_draft() {
    let mut w = Window::new();
    let chat = w.d.active.unwrap();
    w.d.local.copies.enabled = true;
    w.d.event(Wire::Deleted(Some(chat), vec![537]), &w.ctx, &w.p);
    w.d.draft.text = "не менять".into();
    let slot = Id::unique(("local-reply", chat, 538i32));
    for _ in 0..3 {
        w.frame(vec![]);
    }
    let rect = w
        .ctx
        .data(|d| d.get_temp::<Rect>(slot))
        .expect("visible retained reply");
    w.click(rect.center());
    assert!(matches!(w.d.sheet,Sheet::Copies(Some(c),Some(537)) if c==chat));
    assert_eq!(w.d.draft.text, "не менять");
    assert!(w.d.viewport.jump.is_none());
    w.key(Key::Escape, Mods::NONE);
    w.d.local.copies.enabled = false;
    w.ctx.data_mut(|d| d.remove::<Rect>(slot));
    w.frame(vec![]);
    assert!(w.ctx.data(|d| d.get_temp::<Rect>(slot)).is_none());
}

#[test]
fn forum_keyboard_moves_without_reading_skips_hidden_and_tracks_live_order() {
    let mut w = Window::new();
    w.d.open_dialog(-201);
    for _ in 0..3 {
        w.frame(vec![]);
    }
    let before = w.d.chats[&-201].unread;
    w.d.threads.topics[0].hidden = true;
    w.key(Key::ArrowDown, Mods::NONE);
    assert_eq!(w.d.forum.keyboard_row().0, Some(84));
    w.key(Key::ArrowDown, Mods::NONE);
    assert_eq!(w.d.forum.keyboard_row().0, Some(41));
    w.key(Key::Home, Mods::NONE);
    assert_eq!(w.d.forum.keyboard_row().0, Some(84));
    assert_eq!(w.d.threads.topics[1].unread, 4);
    assert_eq!(w.d.chats[&-201].unread, before);
    assert!(w.d.active.is_none() && w.d.threads.current.is_none());
    w.d.threads.topics.swap(1, 3);
    w.key(Key::Enter, Mods::NONE);
    assert_eq!(w.d.threads.current.as_ref().unwrap().top, 84);
    w.frame(vec![E::Text("набросок".into())]);
    w.key(Key::ArrowUp, Mods::NONE);
    assert_eq!(w.d.threads.current.as_ref().unwrap().top, 84);
    assert_eq!(w.d.draft.text, "набросок");
    w.key(Key::Escape, Mods::NONE);
    assert!(w.d.active.is_none());
    w.d.threads.topics.retain(|v| v.id != 84);
    w.key(Key::Enter, Mods::NONE);
    assert!(w.d.active.is_none());
    assert_eq!(w.d.forum.keyboard_row().0, None);
}

#[test]
fn forum_keyboard_search_filters_before_enter_and_leaves_message_search_in_place() {
    let mut w = Window::new();
    w.d.open_dialog(-201);
    for _ in 0..3 {
        w.frame(vec![]);
    }
    let ctrl = Mods::CTRL | Mods::COMMAND;
    w.key(Key::F, ctrl);
    w.frame(vec![E::Text("Дизайн".into())]);
    w.key(Key::Enter, Mods::NONE);
    assert_eq!(w.d.threads.query, "Дизайн");
    assert!(w.d.active.is_none());
    w.key(Key::ArrowDown, Mods::NONE);
    assert_eq!(w.d.forum.keyboard_row().0, Some(41));
    w.key(Key::Home, Mods::NONE);
    w.key(Key::Enter, Mods::NONE);
    assert_eq!(w.d.threads.current.as_ref().unwrap().top, 41);
    w.key(Key::F, ctrl);
    assert!(matches!(w.d.side, Side::Search));
}

#[test]
fn forum_keyboard_paste_and_enter_in_one_frame_cannot_open_previous_result() {
    let mut w = Window::new();
    w.d.open_dialog(-201);
    for _ in 0..3 {
        w.frame(vec![]);
    }
    w.key(Key::F, Mods::CTRL | Mods::COMMAND);
    w.key(Key::ArrowDown, Mods::NONE);
    w.frame(vec![
        E::Paste("Вопросы".into()),
        E::Key {
            key: Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Mods::NONE,
        },
    ]);
    w.frame(vec![E::Key {
        key: Key::Enter,
        physical_key: None,
        pressed: false,
        repeat: false,
        modifiers: Mods::NONE,
    }]);
    w.frame(vec![]);
    assert!(w.d.active.is_none());
    assert_eq!(w.d.threads.query, "Вопросы");
    w.key(Key::Enter, Mods::NONE);
    assert_eq!(w.d.threads.current.as_ref().unwrap().top, 15);
}

#[test]
fn forum_keyboard_paging_reveals_rows_and_respects_compact_width_and_motion() {
    let mut w = Window::new();
    w.size = vec2(420., 560.);
    w.p.compact = true;
    w.p.smooth = false;
    w.d.open_dialog(-201);
    for _ in 0..3 {
        w.frame(vec![]);
    }
    for id in 100..150 {
        w.d.threads.topics.push(crate::telegram::Topic {
            id,
            title: format!("Ряд {id}"),
            ..Default::default()
        });
    }
    w.key(Key::End, Mods::NONE);
    let (id, y) = w.d.forum.keyboard_row();
    assert_eq!(id, Some(149));
    assert!(y > 2300.);
    w.key(Key::PageUp, Mods::NONE);
    let (id2, y2) = w.d.forum.keyboard_row();
    assert!(id2.unwrap() < 149 && y2 < y);
    w.key(Key::Home, Mods::NONE);
    assert_eq!(w.d.forum.keyboard_row(), (Some(1), 0.));
    w.p.smooth = true;
    w.key(Key::PageDown, Mods::NONE);
    for _ in 0..80 {
        w.frame(vec![]);
    }
    assert!(w.d.forum.keyboard_row().1 > 0.);
    w.key(Key::Enter, Mods::NONE);
    assert!(w.d.active.is_some());
    w.key(Key::ArrowDown, Mods::ALT);
    assert_eq!(w.d.threads.current.as_ref().unwrap().top, 105);
}

#[test]
fn forum_keyboard_next_unread_stays_in_group_and_restores_topic_drafts() {
    let mut w = Window::new();
    w.d.open_dialog(-201);
    for _ in 0..3 {
        w.frame(vec![]);
    }
    w.key(Key::ArrowDown, Mods::ALT);
    assert_eq!(w.d.threads.current.as_ref().unwrap().top, 1);
    w.d.draft.text = "общая".into();
    w.d.threads.topics[1].hidden = true;
    w.d.threads.topics[3].unread = 3;
    w.key(Key::ArrowUp, Mods::ALT | Mods::SHIFT);
    assert_eq!(w.d.threads.current.as_ref().unwrap().top, 23);
    w.d.draft.text = "анонс".into();
    w.key(Key::ArrowUp, Mods::ALT);
    assert_eq!(w.d.threads.current.as_ref().unwrap().top, 41);
    w.key(Key::ArrowUp, Mods::ALT);
    assert_eq!(w.d.threads.current.as_ref().unwrap().top, 1);
    assert_eq!(w.d.draft.text, "общая");
    w.key(Key::ArrowUp, Mods::ALT);
    assert_eq!(w.d.active, Some(-201));
    w.key(Key::K, Mods::COMMAND | Mods::CTRL);
    assert!(w.d.forum.pane_chat().is_none());
    assert!(w.d.dialog_search_focused(&w.ctx));
}

#[test]
fn forum_keyboard_enter_in_topic_filter_uses_the_new_result_even_if_another_topic_is_open() {
    let mut w = Window::new();
    w.d.open_dialog(-201);
    for _ in 0..3 {
        w.frame(vec![]);
    }
    w.key(Key::Enter, Mods::NONE);
    assert_eq!(w.d.threads.current.as_ref().unwrap().top, 1);
    w.d.draft.text = "осталось в общей".into();
    w.d.start_topic_search();
    for _ in 0..3 {
        w.frame(vec![]);
    }
    w.frame(vec![E::Text("Дизайн".into())]);
    w.key(Key::Enter, Mods::NONE);
    assert_eq!(w.d.threads.current.as_ref().unwrap().top, 1);
    w.key(Key::Enter, Mods::NONE);
    assert_eq!(w.d.threads.current.as_ref().unwrap().top, 41);
    assert!(w.d.draft.empty());
}

#[test]
fn forum_keyboard_reordering_keeps_visible_selection_in_view_until_opened() {
    let mut w = Window::new();
    w.p.smooth = false;
    w.d.open_dialog(-201);
    for _ in 0..3 {
        w.frame(vec![]);
    }
    for id in 100..150 {
        w.d.threads.topics.push(crate::telegram::Topic {
            id,
            ..Default::default()
        });
    }
    w.key(Key::End, Mods::NONE);
    assert!(w.d.forum.keyboard_row().1 > 1500.);
    let n = w.d.threads.topics.len();
    w.d.threads.topics.swap(0, n - 1);
    w.frame(vec![]);
    assert_eq!(w.d.forum.keyboard_row(), (Some(149), 0.));
    w.key(Key::Enter, Mods::NONE);
    assert_eq!(w.d.threads.current.as_ref().unwrap().top, 149);
}

fn paging_window(expanded: bool) -> Window {
    let mut w = if expanded {
        Window::new()
    } else {
        picker_window()
    };
    if expanded {
        w.size = vec2(420., 560.);
        w.d.open_shelf(crate::telegram::Shelf::FindGifs(
            crate::telegram::GifQuery {
                query: "радость".into(),
                ..Default::default()
            },
        ));
    } else {
        w.click(pos2(280., 114.));
        w.click(pos2(91., 164.));
        w.frame(vec![E::Text("радость".into())]);
        w.key(Key::Enter, Mods::NONE);
    }
    for _ in 0..4 {
        w.frame(vec![]);
    }
    assert_eq!(w.d.stickers.data.items.len(), 6);
    w
}
fn wheel_area(w: &mut Window, p: Pos2, y: f32, source: MouseWheelSource) {
    w.frame(vec![E::PointerMoved(p)]);
    w.frame(vec![E::MouseWheel {
        delta: vec2(0., y),
        unit: MouseWheelUnit::Line,
        source,
        phase: TouchPhase::Move,
        modifiers: Mods::NONE,
    }]);
    for _ in 0..4 {
        w.frame(vec![]);
    }
}
#[test]
fn media_pages_only_scroll_down_in_the_grid_appends_without_duplicates_or_sending() {
    for expanded in [false, true] {
        let mut w = paging_window(expanded);
        let chat = w.d.active.unwrap();
        let before = w.d.histories[&chat].len();
        let p = pos2(148., 316.);
        let original: Vec<_> = w.d.stickers.data.items.iter().map(|v| v.key()).collect();
        for _ in 0..8 {
            w.frame(vec![]);
        }
        wheel_area(&mut w, pos2(11., 33.), -1., MouseWheelSource::Wheel);
        wheel_area(&mut w, p, 1., MouseWheelSource::Wheel);
        wheel_area(&mut w, p, -1., MouseWheelSource::Momentum);
        assert_eq!(w.d.stickers.data.items.len(), 6);
        wheel_area(&mut w, p, -1., MouseWheelSource::Wheel);
        let now: Vec<_> = w.d.stickers.data.items.iter().map(|v| v.key()).collect();
        assert_eq!(now.len(), 7, "expanded {expanded}");
        assert_eq!(&now[..6], &original[..]);
        assert_eq!(now[6].id, -1);
        assert!(w.d.stickers.data.gifs.as_ref().unwrap().next.is_none());
        wheel_area(&mut w, p, -1., MouseWheelSource::Wheel);
        assert_eq!(w.d.stickers.data.items.len(), 7);
        assert_eq!(w.d.histories[&chat].len(), before);
    }
}

#[test]
fn media_pages_cannot_submit_text_being_edited_retry_a_failure_or_scroll_an_empty_page() {
    for expanded in [false, true] {
        let mut w = paging_window(expanded);
        let p = pos2(148., 316.);
        w.d.stickers.error = "ошибка сети".into();
        wheel_area(&mut w, p, -1., MouseWheelSource::Wheel);
        assert_eq!(w.d.stickers.data.items.len(), 6);
        assert_eq!(w.d.stickers.error, "ошибка сети");
        w.d.stickers.error.clear();
        w.click(if expanded {
            pos2(103., 115.)
        } else {
            pos2(91., 164.)
        });
        w.frame(vec![E::Text("новый запрос".into())]);
        wheel_area(&mut w, p, -1., MouseWheelSource::Wheel);
        assert_eq!(w.d.stickers.data.items.len(), 6);
        let mut empty = paging_window(expanded);
        empty.d.stickers.data.items.clear();
        wheel_area(&mut empty, p, -1., MouseWheelSource::Wheel);
        assert!(empty.d.stickers.data.items.is_empty());
        assert_eq!(
            empty.d.stickers.data.gifs.as_ref().unwrap().next.as_deref(),
            Some("second")
        );
    }
}

#[test]
fn media_pages_manual_button_can_continue_after_an_empty_filtered_page() {
    let mut w = paging_window(false);
    w.d.stickers.data.items.clear();
    for _ in 0..3 {
        w.frame(vec![]);
    }
    w.click(pos2(188., 389.));
    assert_eq!(w.d.stickers.data.items.len(), 2);
    assert_eq!(w.d.stickers.data.items[0].id, -7);
    assert_eq!(w.d.stickers.data.items[1].id, -1);
}

#[test]
fn picker_keyboard_opens_emoji_search_and_inserts_without_sending_the_draft() {
    let mut w = Window::new();
    let chat = w.d.active.unwrap();
    let before = w.d.histories[&chat].len();
    w.d.focus_composer = true;
    w.frame(vec![]);
    w.frame(vec![E::Text("полетели ".into())]);
    w.key(Key::E, Mods::CTRL | Mods::COMMAND);
    assert!(w.d.emoji_open);
    w.frame(vec![E::Text("ракета".into())]);
    w.key(Key::Enter, Mods::NONE);
    assert_eq!(w.d.draft.text, "полетели 🚀");
    assert!(!w.d.emoji_open);
    assert_eq!(w.d.histories[&chat].len(), before);
}

#[test]
fn picker_keyboard_arrows_select_and_shift_enter_reviews_one_known_sticker() {
    let mut w = Window::new();
    let chat = w.d.active.unwrap();
    let before = w.d.histories[&chat].len();
    w.d.draft.text = "после".into();
    w.key(Key::S, Mods::CTRL | Mods::COMMAND);
    assert!(w.d.emoji_open);
    assert_eq!(w.d.stickers.data.items.len(), 24);
    w.key(Key::ArrowDown, Mods::NONE);
    assert_eq!(w.d.picker.highlighted(), Some(0));
    w.key(Key::ArrowRight, Mods::NONE);
    w.key(Key::ArrowDown, Mods::NONE);
    assert_eq!(w.d.picker.highlighted(), Some(6));
    let pick = w.d.stickers.data.items[6].id;
    w.key(Key::Enter, Mods::SHIFT);
    assert!(matches!(w.d.sheet, Sheet::StickerReview));
    assert!(w.d.stickers.is_current(pick));
    assert_eq!(w.d.draft.text, "после");
    assert_eq!(w.d.histories[&chat].len(), before);
}

#[test]
fn picker_keyboard_gif_search_needs_selection_before_sending_and_respects_confirmation() {
    for ask in [false, true] {
        let mut w = Window::new();
        w.size = vec2(420., 560.);
        let chat = w.d.active.unwrap();
        let before = w.d.histories[&chat].len();
        w.p.confirm_quick_media = ask;
        w.d.draft.text = "оставить".into();
        w.key(Key::G, Mods::CTRL | Mods::COMMAND | Mods::SHIFT);
        w.frame(vec![E::Text("радость".into())]);
        assert_eq!(w.d.stickers.data.items.len(), 3);
        w.key(Key::Enter, Mods::NONE);
        assert_eq!(w.d.histories[&chat].len(), before);
        assert_eq!(w.d.stickers.data.items.len(), 6);
        assert_eq!(w.d.picker.highlighted(), None);
        w.key(Key::ArrowDown, Mods::NONE);
        w.key(Key::End, Mods::NONE);
        assert_eq!(w.d.picker.highlighted(), Some(5));
        w.key(Key::Enter, Mods::NONE);
        assert!(!w.d.emoji_open);
        assert_eq!(w.d.histories[&chat].len(), before + usize::from(!ask));
        assert_eq!(matches!(w.d.sheet, Sheet::StickerReview), ask);
        assert_eq!(w.d.draft.text, "оставить");
    }
}

#[test]
fn picker_keyboard_refuses_a_result_that_moved_and_ignores_a_held_enter() {
    let mut w = Window::new();
    let chat = w.d.active.unwrap();
    let before = w.d.histories[&chat].len();
    w.d.draft.text = "ничего не отправлять".into();
    w.key(Key::S, Mods::CTRL | Mods::COMMAND);
    w.key(Key::ArrowDown, Mods::NONE);
    w.d.stickers.data.items.swap(0, 1);
    // egui derives repeat from keys that remain down across frames.
    let enter = |pressed| E::Key {
        key: Key::Enter,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Mods::NONE,
    };
    w.frame(vec![enter(true)]);
    assert_eq!(w.d.picker.highlighted(), None);
    assert!(w.d.emoji_open);
    w.key(Key::ArrowDown, Mods::NONE);
    assert_eq!(w.d.picker.highlighted(), Some(0));
    for _ in 0..5 {
        w.frame(vec![enter(true)]);
    }
    w.frame(vec![enter(false)]);
    assert!(w.d.emoji_open);
    assert_eq!(w.d.histories[&chat].len(), before);
    w.key(Key::Escape, Mods::NONE);
    w.frame(vec![E::Text("!".into())]);
    assert!(!w.d.emoji_open);
    assert_eq!(w.d.draft.text, "ничего не отправлять!");
}

#[test]
fn picker_keyboard_disabled_streamer_and_closed_topic_guards_leave_media_unloaded() {
    let mut w = Window::new();
    let ctrl = Mods::CTRL | Mods::COMMAND;
    w.p.streamer = true;
    w.key(Key::S, ctrl);
    assert!(!w.d.emoji_open);
    assert!(w.d.stickers.data.items.is_empty());
    w.p.streamer = false;
    w.p.show_emojis = false;
    w.key(Key::G, ctrl | Mods::SHIFT);
    assert!(!w.d.emoji_open);
    w.p.show_emojis = true;
    w.d.open_dialog(-201);
    for _ in 0..3 {
        w.frame(vec![]);
    }
    w.key(Key::End, Mods::NONE);
    w.key(Key::Enter, Mods::NONE);
    assert!(!w.d.thread_writable(-201));
    w.key(Key::G, ctrl | Mods::SHIFT);
    assert!(!w.d.emoji_open);
    assert!(w.d.stickers.data.items.is_empty());
}

#[test]
fn picker_keyboard_changing_tabs_clears_the_selection_and_cannot_send_by_holding_enter() {
    let mut w = Window::new();
    let chat = w.d.active.unwrap();
    let before = w.d.histories[&chat].len();
    let ctrl = Mods::CTRL | Mods::COMMAND;
    w.key(Key::S, ctrl);
    w.key(Key::ArrowDown, Mods::NONE);
    w.key(Key::ArrowRight, Mods::NONE);
    assert_eq!(w.d.picker.highlighted(), Some(1));
    w.key(Key::G, ctrl | Mods::SHIFT);
    assert_eq!(w.d.picker.highlighted(), None);
    w.key(Key::Enter, Mods::NONE);
    assert_eq!(w.d.picker.highlighted(), Some(0));
    assert!(w.d.emoji_open);
    assert_eq!(w.d.histories[&chat].len(), before);
    w.key(Key::G, ctrl | Mods::SHIFT);
    assert!(!w.d.emoji_open);
}

#[test]
fn picker_keyboard_at_last_row_loads_more_without_sending_then_selects_the_new_gif() {
    let mut w = paging_window(false);
    let chat = w.d.active.unwrap();
    let before = w.d.histories[&chat].len();
    w.key(Key::ArrowDown, Mods::NONE);
    w.key(Key::End, Mods::NONE);
    assert_eq!(w.d.picker.highlighted(), Some(5));
    w.key(Key::ArrowDown, Mods::NONE);
    assert_eq!(w.d.stickers.data.items.len(), 7);
    assert_eq!(w.d.picker.highlighted(), Some(5));
    w.key(Key::ArrowDown, Mods::NONE);
    assert_eq!(w.d.picker.highlighted(), Some(6));
    assert_eq!(w.d.histories[&chat].len(), before);
    w.key(Key::Enter, Mods::SHIFT);
    assert!(matches!(w.d.sheet, Sheet::StickerReview));
    assert!(w.d.stickers.is_current(-1));
}

#[test]
fn demo_examples_switches_using_the_badge_without_sending_or_connecting() {
    let mut w = Window::new();
    w.click(pos2(170., 34.));
    assert!(matches!(w.d.sheet, Sheet::Examples));
    w.frame(vec![]);
    w.click(pos2(500., 220.));
    for _ in 0..3 {
        w.frame(vec![]);
    }
    assert!(w.d.offline());
    assert!(w.d.local.copies.enabled);
    assert!(w.d.local.copies.is_empty());
    let initial = w.d.histories[&101].len();
    w.time += 1.3;
    w.frame(vec![]);
    assert_eq!(w.d.histories[&101].len(), initial - 2);
    assert_eq!(w.d.local.copies.iter().count(), 2);
    assert!(matches!(w.d.sheet, Sheet::None));
    assert!(w.d.local.copies.iter().any(|v| v.marks.len() == 2));
    w.click(pos2(170., 34.));
    assert!(matches!(w.d.sheet, Sheet::Examples));
    w.key(Key::Escape, Mods::NONE);
    assert!(matches!(w.d.sheet, Sheet::None));
    assert_eq!(w.d.local.copies.iter().count(), 2);
}

#[test]
fn demo_deletion_waits_for_the_dialog_and_is_cancelled_on_chat_or_privacy_changes() {
    for case in 0..6 {
        let mut w = Window::new();
        w.d.sheet = Sheet::Examples;
        w.d.next_example = Some("deleted");
        w.frame(vec![]);
        let before = w.d.histories[&101].len();
        w.d.sheet = Sheet::Settings;
        w.time += 3.;
        w.frame(vec![]);
        assert!(w.d.local.copies.is_empty());
        w.d.sheet = Sheet::None;
        w.frame(vec![]);
        assert!(w.d.local.copies.is_empty());
        match case {
            0 => w.d.select(102),
            1 => w.p.streamer = true,
            2 => w.d.obscured = true,
            3 => w.d.local.copies.enabled = false,
            4 => w.d.tick_demo_deletion(&w.ctx, &w.p, false),
            _ => (),
        }
        w.time += 3.;
        w.frame(vec![]);
        assert!(w.d.demo_deletion.is_none());
        let removed = if case == 5 { 2 } else { 0 };
        assert_eq!(w.d.local.copies.iter().count(), removed);
        assert_eq!(w.d.histories[&101].len(), before - removed);
        w.time += 3.;
        w.frame(vec![]);
        assert_eq!(w.d.histories[&101].len(), before - removed);
    }
}

#[test]
fn demo_examples_never_overwrite_a_live_profile_or_allow_an_arbitrary_scene() {
    let mut w = Window::new();
    w.d.draft.text = "черновик".into();
    w.d.sheet = Sheet::Examples;
    w.d.next_example = Some("deleted");
    w.d.open_example(&w.ctx, &mut w.p, false);
    assert_eq!(w.d.draft.text, "черновик");
    w.d.next_example = Some("login");
    w.d.open_example(&w.ctx, &mut w.p, true);
    assert_eq!(w.d.draft.text, "черновик");
    w.d.next_example = Some("deleted");
    w.d.sheet = Sheet::None;
    w.d.open_example(&w.ctx, &mut w.p, true);
    assert_eq!(w.d.draft.text, "черновик");
    let tmp = std::env::temp_dir().join(format!("ayu-examples-test-{}", std::process::id()));
    let profile = Profile::at(&tmp, 0).unwrap();
    let slot = profile.dir.clone();
    w.d.profile = Some(profile);
    w.d.sheet = Sheet::Examples;
    w.d.next_example = Some("deleted");
    w.d.open_example(&w.ctx, &mut w.p, true);
    assert!(!w.d.offline());
    assert_eq!(w.d.draft.text, "черновик");
    w.d.profile = None;
    let _ = std::fs::remove_dir(slot);
    let _ = std::fs::remove_dir(tmp);
}

#[test]
fn demo_examples_keep_the_selected_sample_profile_and_can_visit_each_scene() {
    for slot in [1, 2] {
        let mut w = Window::new();
        w.d = Desk::sample_account(slot);
        let initial = w.d.name.clone();
        let slots = w.d.accounts.cards.iter().flatten().count();
        for key in [
            "deleted",
            "deleted-settings",
            "deleted-media",
            "deleted-album",
            "deleted-filter",
            "quick-two-tones",
            "deleted-replies",
            "edit-history",
            "forum-list",
            "forum-quick",
            "quick-stickers",
            "quick-gif-search",
            "quick-emoji-search",
            "motion",
            "",
        ] {
            w.d.sheet = Sheet::Examples;
            w.d.next_example = Some(key);
            for _ in 0..4 {
                w.frame(vec![]);
            }
            assert!(w.d.offline());
            assert_eq!(w.d.accounts.slot, slot);
            assert_eq!(w.d.name, initial);
            assert_eq!(w.d.accounts.cards.iter().flatten().count(), slots);
            match key {
                "deleted" | "deleted-media" => {
                    assert!(w.d.local.copies.is_empty());
                    w.time += 2.;
                    w.frame(vec![]);
                    assert_eq!(w.d.local.copies.iter().count(), 2);
                }
                "deleted-filter" => assert!(matches!(w.d.sheet, Sheet::Copies(Some(101), None))),
                "deleted-album" => {
                    assert!(w.d.local.copies.is_empty());
                    w.time += 2.;
                    w.frame(vec![]);
                    assert_eq!(w.d.local.copies.iter().count(), 3);
                }
                "deleted-settings" | "motion" => assert!(matches!(w.d.sheet, Sheet::Settings)),
                "deleted-replies" => assert_eq!(
                    w.d.local
                        .copies
                        .iter()
                        .filter(|v| v.reply_to.is_some())
                        .count(),
                    2
                ),
                "edit-history" => assert!(matches!(w.d.sheet, Sheet::Revisions(..))),
                "forum-list" => assert_eq!(w.d.forum.pane_chat(), Some(-201)),
                "forum-quick" => assert_eq!(w.d.forum.finder.hits.len(), 5),
                "quick-stickers" | "quick-gif-search" | "quick-emoji-search"
                | "quick-two-tones" => {
                    assert!(w.d.emoji_open)
                }
                _ => assert!(w.d.active.is_some() && !w.d.emoji_open && !w.d.sheet.open()),
            }
        }
    }
}

#[test]
fn show_copy_in_chat_centers_loaded_text_without_requesting_a_deleted_id_and_returns() {
    let mut w = Window::new();
    let chat = w.d.active.unwrap();
    w.d.local.copies.enabled = true;
    w.d.draft.text = "вернуться сюда".into();
    let id = 321;
    let h = w.d.histories.get_mut(&chat).unwrap();
    h.update(id, |m| {
        *m = Message {
            chat,
            id,
            sender: chat,
            time: m.time,
            text: "Важное место".into(),
            ..Default::default()
        }
    });
    w.d.event(Wire::Deleted(Some(chat), vec![id]), &w.ctx, &w.p);
    for _ in 0..4 {
        w.frame(vec![]);
    }
    let from = w.d.viewport.top_visible().unwrap();
    assert!(from.0 > id);
    assert!(w.d.viewport.contains_copy(chat, None, id));
    assert!(!w.d.viewport.contains_copy(-201, None, id));
    assert!(!w.d.viewport.contains_copy(chat, Some(4), id));
    w.d.sheet = Sheet::Copies(Some(chat), Some(id));
    for _ in 0..4 {
        w.frame(vec![]);
    }
    w.click(pos2(516., 255.));
    assert!(!w.d.sheet.open());
    assert_eq!(w.d.viewport.copy_focus(), Some(id));
    assert!(w.d.viewport.jump.is_none() && w.d.travel.pending.is_none());
    assert!(w.d.histories[&chat].get(id).is_none());
    let (r, _) = w
        .ctx
        .data(|d| d.get_temp::<(Rect, f32)>(Id::unique(("local-copy-rect", chat, id))))
        .unwrap();
    assert!(r.center().y > 150. && r.center().y < 600.);
    assert_eq!(w.d.draft.text, "вернуться сюда");
    w.key(Key::ArrowLeft, Mods::ALT);
    assert_eq!(w.d.viewport.top_visible(), Some(from));
    assert_eq!(w.d.draft.text, "вернуться сюда");
}

#[test]
fn copy_destination_selects_other_topic_centers_local_row_and_preserves_both_drafts() {
    let mut w = copy_window();
    w.size = vec2(1240., 814.);
    w.d.draft.text = "оставь в 84".into();
    w.d.threads.drafts.insert(
        (-201, 41),
        Draft {
            text: "продолжить 41".into(),
            ..Default::default()
        },
    );
    w.d.sheet = Sheet::Copies(Some(-201), Some(819));
    for _ in 0..4 {
        w.frame(vec![]);
    }
    assert_eq!(w.d.threads.current.as_ref().unwrap().top, 84);
    w.click(pos2(516., 255.));
    for _ in 0..3 {
        w.frame(vec![]);
    }
    assert!(!w.d.sheet.open(), "{:?}", w.d.sheet);
    assert_eq!(w.d.active, Some(-201));
    assert_eq!(w.d.forum.pane_chat(), Some(-201));
    assert_eq!(w.d.threads.current.as_ref().unwrap().top, 41);
    assert_eq!(w.d.threads.drafts[&(-201, 84)].text, "оставь в 84");
    assert_eq!(w.d.draft.text, "продолжить 41");
    assert_eq!(w.d.viewport.copy_focus(), Some(819));
    assert!(w.d.viewport.jump.is_none() && w.d.travel.pending.is_none());
    assert!(w.d.histories[&-201].visible().get(819).is_none());
    assert!(!w.d.viewport.contains_copy(-201, Some(41), 823));
}

#[test]
fn copy_destination_returns_to_other_chat_without_recreating_deleted_message() {
    let mut w = Window::new();
    let chat = w.d.active.unwrap();
    w.d.local.copies.enabled = true;
    w.d.draft.text = "ждёт дома".into();
    let id = 539;
    w.d.event(Wire::Deleted(Some(chat), vec![id]), &w.ctx, &w.p);
    w.d.select(w.d.me);
    w.d.draft.text = "сохранить".into();
    w.d.sheet = Sheet::Copies(Some(chat), Some(id));
    for _ in 0..4 {
        w.frame(vec![]);
    }
    w.click(pos2(516., 255.));
    for _ in 0..2 {
        w.frame(vec![]);
    }
    assert!(!w.d.sheet.open());
    assert_eq!(w.d.active, Some(chat));
    assert_eq!(w.d.viewport.copy_focus(), Some(id));
    assert!(w.d.histories[&chat].get(id).is_none());
    assert_eq!(w.d.draft.text, "ждёт дома");
    w.d.select(w.d.me);
    assert_eq!(w.d.draft.text, "сохранить");
}

#[test]
fn show_copy_in_chat_rechecks_visibility_after_the_local_action_was_queued() {
    let mut w = Window::new();
    let chat = w.d.active.unwrap();
    let id = 539;
    w.d.local.copies.enabled = true;
    w.d.event(Wire::Deleted(Some(chat), vec![id]), &w.ctx, &w.p);
    for _ in 0..3 {
        w.frame(vec![]);
    }
    assert!(w.d.viewport.contains_copy(chat, None, id));
    w.d.viewport.request_copy(chat, None, id);
    assert!(w.d.local.copies.erase(Some(chat), Some(id)));
    w.frame(vec![]);
    assert!(!w.d.viewport.contains_copy(chat, None, id));
    assert_eq!(w.d.viewport.copy_focus(), None);
    assert!(w.d.viewport.jump.is_none());
}

mod picker_review;

#[test]
fn recent_page_deletion_draws_at_requested_opacity_only_after_return_to_its_topic() {
    let mut w = Window::new();
    let group = -201;
    w.d.open_dialog(group);
    w.frame(vec![]);
    w.d.local.copies.enabled = true;
    w.p.deleted_opacity = 60;
    w.p.animate = false;
    let mut topic =
        w.d.threads
            .topics
            .iter()
            .find(|t| t.id == 84)
            .unwrap()
            .clone();
    topic.unread = 0;
    let mut other =
        w.d.threads
            .topics
            .iter()
            .find(|t| t.id == 41)
            .unwrap()
            .clone();
    other.unread = 0;
    w.d.show_thread(group, None, group, topic.clone());
    for _ in 0..3 {
        w.frame(vec![]);
    }
    let id = 5001;
    let sample = Message {
        chat: group,
        thread: Some(84),
        sender: 104,
        id,
        time: chrono::Utc::now().timestamp(),
        text: "Пример срочного сообщения".into(),
        ..Default::default()
    };
    let req = Request::ThreadPage {
        chat: group,
        top: 84,
        before: 0,
    };
    let ticket = w.d.request(req.clone());
    w.d.queue.pop_back();
    w.d.pending.insert(ticket, req);
    w.d.event(
        Wire::Reply(
            ticket,
            Ok(Reply::History {
                messages: vec![sample],
                end: true,
            }),
        ),
        &w.ctx,
        &w.p,
    );
    assert!(w.d.histories[&group].visible().get(id).is_some());
    w.d.show_thread(group, None, group, other);
    w.frame(vec![]);
    assert!(w.d.histories[&group].get(id).is_none());
    w.d.event(Wire::Deleted(Some(group), vec![id]), &w.ctx, &w.p);
    for _ in 0..3 {
        w.frame(vec![]);
    }
    assert!(!w.d.viewport.contains_copy(group, Some(41), id));
    let key = Id::unique(("local-copy-rect", group, id));
    assert!(w.ctx.data(|d| d.get_temp::<(Rect, f32)>(key)).is_none());
    w.d.show_thread(group, None, group, topic);
    for _ in 0..5 {
        w.frame(vec![]);
    }
    assert!(w.d.viewport.contains_copy(group, Some(84), id));
    assert!(w.d.histories[&group].get(id).is_none());
    let (rect, opacity) = w
        .ctx
        .data(|d| d.get_temp::<(Rect, f32)>(key))
        .expect("bubble drawn inside visible topic");
    assert_eq!(opacity, 0.6);
    w.click(rect.center());
    assert!(matches!(w.d.sheet, Sheet::Copies(Some(-201), Some(5001))));
    assert!(w.d.draft.reply.is_none());
}

#[test]
fn deleted_mark_controls_support_search_paste_preset_and_reset_without_changing_retention() {
    let mut w = Window::new();
    w.size = vec2(768., 718.);
    w.d.local.copies.enabled = true;
    w.d.jump_setting(SettingsPage::Privacy, "Непрозрачность копий");
    for _ in 0..5 {
        w.frame(vec![]);
    }
    w.click(pos2(671., 455.));
    assert_eq!(w.p.deleted_mark, "🧹");
    w.click(pos2(714., 455.));
    assert!(w.p.deleted_mark.is_empty());
    w.click(pos2(308., 455.));
    w.frame(vec![E::Paste("Удалено! Лишнее".into())]);
    assert_eq!(w.p.deleted_mark, "Удалено!");
    assert!(w.d.local.copies.enabled && w.d.local.copies.is_empty());
    w.size = vec2(420., 560.);
    w.d.settings(SettingsPage::Appearance);
    w.frame(vec![]);
    w.key(Key::F, Mods::CTRL | Mods::COMMAND);
    w.frame(vec![E::Text("метка удаления".into())]);
    w.key(Key::Enter, Mods::NONE);
    for _ in 0..3 {
        w.frame(vec![]);
    }
    assert_eq!(w.d.settings_page, SettingsPage::Privacy);
    assert_eq!(w.d.settings_mark(), Some("Метка удаления"));
}

#[test]
fn deleted_mark_reflows_cached_stamp_at_the_same_opacity_and_preserves_time_width() {
    let mut w = Window::new();
    let chat = w.d.active.unwrap();
    w.d.local.copies.enabled = true;
    w.p.animate = false;
    w.p.seconds = true;
    w.d.event(Wire::Deleted(Some(chat), vec![539]), &w.ctx, &w.p);
    let key = Id::unique(("copy-stamp", chat, 539i32));
    let mut stamp = |label: &str, width: f32| {
        w.p.deleted_mark = label.to_owned();
        w.size.x = width;
        for _ in 0..4 {
            w.frame(vec![]);
        }
        let (mark, total, bubble) = w
            .ctx
            .data(|d| d.get_temp::<(f32, f32, f32)>(key))
            .expect("stamp");
        assert!(total <= bubble - 27.9);
        assert!(total - mark >= 30.);
        let (_, a) = w
            .ctx
            .data(|d| d.get_temp::<(Rect, f32)>(Id::unique(("local-copy-rect", chat, 539i32))))
            .unwrap();
        assert_eq!(a, 0.7);
        (mark, total - mark)
    };
    let (icon, time) = stamp("", 1240.);
    assert_eq!(icon, 17.);
    let (word, clock) = stamp("Удалено", 1240.);
    assert!(word > icon);
    assert!((clock - time).abs() < 0.05);
    let (_, small_clock) = stamp("ШШШШШШШШ", 390.);
    assert!((small_clock - time).abs() < 0.05);
    assert_eq!(stamp("", 390.).0, icon);
}

#[test]
fn local_copy_browser_keys_follow_the_same_deleted_row_after_insert_and_back() {
    let mut w = copy_window();
    w.d.draft.text = "Записать встречу".into();
    w.key(Key::ArrowDown, Mods::NONE);
    assert_eq!(w.d.copy_browser.keyboard_row().0, Some((-201, 842)));
    w.key(Key::ArrowDown, Mods::NONE);
    assert_eq!(w.d.copy_browser.keyboard_row().0, Some((-201, 823)));
    let msg = w.d.local.copies.iter().last().unwrap().as_ref().clone();
    for n in 0..34 {
        let mut v = msg.clone();
        v.id = 900 + n;
        assert!(w.d.local.copies.record(v));
    }
    w.frame(vec![]);
    let (id, scroll) = w.d.copy_browser.keyboard_row();
    assert_eq!(id, Some((-201, 823)));
    assert!(scroll > 3000., "{scroll}");
    w.key(Key::Enter, Mods::NONE);
    assert!(
        matches!(w.d.sheet, Sheet::Copies(Some(-201), Some(823))),
        "{:?}",
        w.d.sheet
    );
    w.key(Key::Escape, Mods::NONE);
    assert!(matches!(w.d.sheet, Sheet::Copies(Some(-201), None)));
    assert_eq!(w.d.copy_browser.keyboard_row(), (id, scroll));
    w.key(Key::ArrowUp, Mods::NONE);
    w.key(Key::Enter, Mods::NONE);
    assert!(matches!(w.d.sheet, Sheet::Copies(Some(-201), Some(842))));
    w.click(pos2(64., 131.));
    assert_eq!(w.d.copy_browser.keyboard_row().0, Some((-201, 842)));
    w.key(Key::PageUp, Mods::NONE);
    assert!(w.d.copy_browser.keyboard_row().1 < scroll);
    w.key(Key::End, Mods::NONE);
    assert_eq!(w.d.copy_browser.keyboard_row().0, Some((-201, 815)));
    w.key(Key::Home, Mods::NONE);
    assert_eq!(w.d.copy_browser.keyboard_row(), (Some((-201, 933)), 0.));
    w.key(Key::PageDown, Mods::NONE);
    let id = w.d.copy_browser.keyboard_row().0.unwrap().1;
    assert!(id > 927 && id < 933, "{id}");
    assert_eq!(w.d.draft.text, "Записать встречу");
}

#[test]
fn local_copy_browser_keys_keep_text_editing_and_do_not_open_a_hidden_replacement() {
    let mut w = copy_window();
    w.key(Key::F, Mods::CTRL | Mods::COMMAND);
    w.frame(vec![E::Text("а".into())]);
    w.key(Key::Home, Mods::NONE);
    w.key(Key::End, Mods::NONE);
    assert_eq!(w.d.copy_browser.keyboard_row().0, None);
    w.key(Key::ArrowDown, Mods::NONE);
    assert_eq!(w.d.copy_browser.keyboard_row().0, Some((-201, 842)));
    w.d.local.hidden.insert((-201, 842));
    w.key(Key::Enter, Mods::NONE);
    assert!(matches!(w.d.sheet, Sheet::Copies(Some(-201), None)));
    w.key(Key::ArrowDown, Mods::NONE);
    w.key(Key::Enter, Mods::NONE);
    assert!(
        matches!(w.d.sheet, Sheet::Copies(Some(-201), Some(823))),
        "{:?}",
        w.d.sheet
    );
    w.key(Key::Escape, Mods::NONE);
    assert_eq!(w.d.copy_browser.selection(), (Some(84), "а"));
    w.frame(vec![E::Text("л".into())]);
    assert_eq!(w.d.copy_browser.selection(), (Some(84), "ал"));
    assert_eq!(w.d.copy_browser.keyboard_row(), (None, 0.));
    w.d.hide_for_lock(&w.ctx, None, &w.p);
    assert_eq!(w.d.copy_browser.keyboard_row(), (None, 0.));
    assert_eq!(w.d.copy_browser.selection(), (None, ""));
}

#[test]
fn local_copy_browser_keys_leave_topic_choice_pastes_and_repeats_to_the_editor() {
    let mut w = copy_window();
    w.click(pos2(150., 161.));
    assert!(Popup::is_any_open(&w.ctx));
    w.key(Key::ArrowDown, Mods::NONE);
    assert_eq!(w.d.copy_browser.keyboard_row().0, None);
    w.key(Key::Escape, Mods::NONE);
    w.key(Key::F, Mods::CTRL | Mods::COMMAND);
    let enter = |repeat| E::Key {
        key: Key::Enter,
        physical_key: None,
        pressed: true,
        repeat,
        modifiers: Mods::NONE,
    };
    w.frame(vec![E::Paste("Лев".into()), enter(false)]);
    w.frame(vec![enter(true)]);
    assert!(matches!(w.d.sheet, Sheet::Copies(Some(-201), None)));
    assert_eq!(w.d.copy_browser.selection(), (Some(84), "Лев"));
    w.key(Key::ArrowDown, Mods::NONE);
    assert_eq!(w.d.copy_browser.keyboard_row().0, Some((-201, 815)));
    w.key(Key::Escape, Mods::NONE);
    assert_eq!(w.d.copy_browser.keyboard_row(), (None, 0.));
}

#[test]
fn local_copy_browser_keys_do_not_open_an_offscreen_row_after_manual_scroll() {
    let mut w = copy_window();
    let msg = w.d.local.copies.iter().last().unwrap().as_ref().clone();
    for i in 1..=27 {
        let mut added = msg.clone();
        added.id = 900 + i;
        w.d.local.copies.record(added);
    }
    w.frame(vec![]);
    w.key(Key::Home, Mods::NONE);
    assert_eq!(w.d.copy_browser.keyboard_row(), (Some((-201, 927)), 0.));
    w.frame(vec![
        E::PointerMoved(pos2(150., 278.)),
        E::MouseWheel {
            delta: vec2(0., -420.),
            unit: MouseWheelUnit::Point,
            source: MouseWheelSource::Trackpad,
            phase: TouchPhase::Move,
            modifiers: Mods::NONE,
        },
    ]);
    for _ in 0..30 {
        w.frame(vec![]);
    }
    let (selection, offset) = w.d.copy_browser.keyboard_row();
    assert!(offset > 200., "{offset}");
    assert_eq!(selection, None);
    w.key(Key::Enter, Mods::NONE);
    assert!(
        matches!(w.d.sheet, Sheet::Copies(Some(-201), Some(922..=924))),
        "{:?}",
        w.d.sheet
    );
}

mod copy_media;
mod copy_parent;
mod find_topics;
mod gif_grid;
mod picker_search;
mod tones;

mod topic_column;

#[test]
fn demo_examples_reflow_and_keep_both_actions_visible_without_intercepting_first_row() {
    for size in [vec2(1080., 795.), vec2(755., 697.), vec2(421., 605.)] {
        let mut w = Window::new();
        w.size = size;
        w.d.sheet = Sheet::Examples;
        for _ in 0..4 {
            w.frame(vec![]);
        }
        let (left, right) = w
            .ctx
            .data(|s| s.get_temp::<(Rect, Rect)>(Id::unique("demo-footer")))
            .unwrap();
        let content = Rect::from_min_size(Pos2::ZERO, size);
        assert!(
            content.contains_rect(left) && content.contains_rect(right) && !left.intersects(right)
        );
        let tile = |key: &'static str| {
            w.ctx
                .data(|s| s.get_temp::<Rect>(Id::unique(("example", key))))
                .unwrap()
        };
        let first = tile("deleted");
        let second = tile("quick-stickers");
        assert_eq!(first.top() == second.top(), size.x >= 755.);
        assert!(!first.intersects(second));
        if size.x >= 755. {
            assert!(tile("motion").bottom() < left.top());
        }
        w.click(second.center());
        for _ in 0..2 {
            w.frame(vec![]);
        }
        assert!(w.d.offline() && w.d.emoji_open);
        w.d.emoji_open = false;
        w.d.sheet = Sheet::Examples;
        for _ in 0..3 {
            w.frame(vec![]);
        }
        w.click(left.center());
        for _ in 0..2 {
            w.frame(vec![]);
        }
        assert!(!w.d.sheet.open() && !w.d.emoji_open && w.d.offline());
    }
}

mod nearby;

fn open_sample_topic(w: &mut Window, top: MsgId) {
    if w.d.forum.pane_chat() != Some(-201) {
        w.d.open_dialog(-201);
        w.frame(vec![]);
    }
    let mut topic =
        w.d.threads
            .topics
            .iter()
            .find(|t| t.id == top)
            .unwrap()
            .clone();
    topic.unread = 0;
    w.d.show_thread(-201, None, -201, topic);
    for _ in 0..4 {
        w.frame(vec![]);
    }
}

#[test]
fn picker_media_stays_in_the_chosen_forum_topic_after_returning() {
    for (width, height) in [(1240., 814.), (420., 560.)] {
        for gif in [false, true] {
            let mut w = Window::new();
            w.size = vec2(width, height);
            w.p.animate = false;
            let chat = -201;
            open_sample_topic(&mut w, 84);
            w.d.draft.text = "свой текст".into();
            let initial = w.d.histories[&chat].len();
            let ctrl = Mods::CTRL | Mods::COMMAND;
            if gif {
                w.key(Key::G, ctrl | Mods::SHIFT);
            } else {
                w.key(Key::S, ctrl);
            }
            w.key(Key::ArrowDown, Mods::NONE);
            assert_eq!(w.d.picker.highlighted(), Some(0));
            w.key(Key::Enter, Mods::NONE);
            w.frame(vec![]);
            let history = &w.d.histories[&chat];
            assert_eq!(history.len(), initial + 1);
            let recent = history.last_remote().unwrap();
            assert!(recent.outgoing && recent.topic_parent(&w.d.chats[&chat]));
            assert_eq!(recent.forum_topic(), 84);
            let id = recent.id;
            assert!(history.visible().get(id).is_some());
            open_sample_topic(&mut w, 1);
            assert!(w.d.draft.text.is_empty());
            assert!(w.d.histories[&chat].visible().get(id).is_none());
            let Reply::Around { messages, .. } =
                w.d.simulate(&Request::ThreadWindow {
                    chat,
                    top: 1,
                    id,
                    newer: false,
                })
                .unwrap()
            else {
                panic!()
            };
            assert!(messages.iter().all(|m| m.id != id && m.id != 84));
            open_sample_topic(&mut w, 84);
            assert_eq!(w.d.draft.text, "свой текст");
            assert!(w.d.histories[&chat].visible().get(id).is_some());
        }
    }
}

#[test]
fn late_delivery_updates_its_own_topic_without_scrolling_the_new_one() {
    let mut w = Window::new();
    let chat = -201;
    open_sample_topic(&mut w, 84);
    let send = Request::SendSticker {
        chat,
        doc: 1,
        web_nonce: None,
        reply: w.d.reply_target(chat),
        silent: false,
    };
    open_sample_topic(&mut w, 41);
    w.d.draft.text = "остаться в теме".into();
    w.d.draft.reply = Some(41);
    w.d.viewport.to_end = false;
    w.d.viewport.jump = Some(41);
    let Reply::Delivered { mut messages, .. } = w.d.simulate(&send).unwrap() else {
        panic!()
    };
    let mut msg = messages.pop().unwrap();
    assert_eq!(msg.thread, Some(84));
    for detailed in [false, true] {
        msg.id = if detailed { 903 } else { 902 };
        let (req, reply) = if detailed {
            (
                Request::DeliveryDetails(chat, vec![msg.id]),
                Reply::Messages(vec![msg.clone()]),
            )
        } else {
            (
                send.clone(),
                Reply::Delivered {
                    chat,
                    messages: vec![msg.clone()],
                    missing: Vec::new(),
                },
            )
        };
        let ticket = w.d.request(req.clone());
        w.d.queue.pop_back();
        w.d.pending.insert(ticket, req);
        w.d.event(Wire::Reply(ticket, Ok(reply)), &w.ctx, &w.p);
        assert_eq!(
            w.d.threads.topics.iter().find(|t| t.id == 84).unwrap().last,
            msg.id
        );
        assert_eq!(w.d.viewport.jump, Some(41));
        assert!(!w.d.viewport.to_end);
        assert!(w.d.histories[&chat].visible().get(msg.id).is_none());
        assert_eq!(w.d.draft.reply, Some(41));
        assert_eq!(w.d.draft.text, "остаться в теме");
    }
}

#[test]
fn demo_attachments_distinguish_a_topic_opener_from_an_ordinary_reply() {
    let mut w = Window::new();
    let chat = -201;
    open_sample_topic(&mut w, 84);
    let round = std::sync::Arc::new(crate::video::round::Note::demo().unwrap());
    for (top, parent) in [(84, None), (84, Some(86)), (1, None), (1, Some(10))] {
        let reply = ReplyTarget::new(parent, Some(top), true);
        let note = crate::sound::VoiceNote {
            data: crate::sound::AudioData::new(Vec::new()),
            length_ms: 1000,
            waveform: vec![0; 8],
        };
        let poll = NewSurvey {
            question: "Когда?".into(),
            answers: vec!["Сегодня".into(), "Завтра".into()],
            ..Default::default()
        };
        for request in [
            Request::SendVoice {
                chat,
                note,
                reply: reply.clone(),
                silent: false,
            },
            Request::SendRound {
                chat,
                note: round.clone(),
                reply: reply.clone(),
                silent: false,
                nonce: 1,
            },
            Request::PostPoll {
                chat,
                poll,
                reply: reply.clone(),
                silent: false,
            },
            Request::InlineSend(crate::telegram::InlineSend {
                chat,
                reply: reply.clone(),
                silent: false,
                nonce: 2,
                query_id: 3,
                result_id: "demo".into(),
            }),
            Request::SendSticker {
                chat,
                doc: -1,
                web_nonce: None,
                reply: reply.clone(),
                silent: false,
            },
            Request::SendSticker {
                chat,
                doc: 1,
                web_nonce: None,
                reply: reply.clone(),
                silent: false,
            },
        ] {
            let Reply::Delivered { messages, .. } = w.d.simulate(&request).unwrap() else {
                panic!()
            };
            assert_eq!(messages.len(), 1);
            let m = &messages[0];
            assert_eq!((m.forum_topic(), m.reply), (top, reply.id));
            assert_eq!(
                m.topic_parent(&w.d.chats[&chat]),
                parent.is_none() && top != 1
            );
        }
    }
}
