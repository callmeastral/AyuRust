use super::*;

fn forum(width: f32, topic: bool) -> Window {
    let mut w = Window::new();
    w.size = vec2(width, 802.);
    w.p.sidebar_width = 317.;
    w.p.buttons.rail = true;
    w.p.avatars_only = true;
    let scene = if topic { "forum-thread" } else { "forum-list" };
    w.d.initial_scene(
        &Options {
            demo: true,
            isolated: true,
            scene: scene.into(),
            ..Default::default()
        },
        &mut w.p,
    );
    for _ in 0..4 {
        w.frame(vec![]);
    }
    w
}
fn drag(w: &mut Window, from: f32, to: f32) {
    let at = |x| pos2(x, 241.);
    let click = |x, pressed| E::PointerButton {
        pos: at(x),
        pressed,
        button: PointerButton::Primary,
        modifiers: Mods::NONE,
    };
    w.frame(vec![E::PointerMoved(at(from))]);
    w.frame(vec![click(from, true)]);
    for i in 1..=6 {
        w.frame(vec![E::PointerMoved(
            at(from + (to - from) * i as f32 / 6.),
        )]);
    }
    w.frame(vec![click(to, false)]);
    w.frame(vec![]);
}
#[test]
fn forum_divider_is_independent_from_avatar_mode_and_remembers_width() {
    let mut w = forum(1240., true);
    assert_eq!(sidebar_state(&w), (false, 317., 0.));
    let topic = w.d.threads.current.as_ref().unwrap().top;
    w.d.draft.text = "На выставку".into();
    drag(&mut w, 78. + 317., 78. + 254.);
    assert_eq!(sidebar_state(&w), (false, 254., 0.));
    assert_eq!(w.p.topic_width, Some(254.));
    assert_eq!(w.d.threads.current.as_ref().unwrap().top, topic);
    assert_eq!(w.d.draft.text, "На выставку");
    assert_eq!(w.p.sidebar_width, 317.);
    assert!(w.p.avatars_only);
    let mut restored: Prefs = serde_json::from_str(&serde_json::to_string(&w.p).unwrap()).unwrap();
    restored.normalize();
    assert_eq!(restored.topic_width, Some(254.));
    w.p = restored;
    w.p.sidebar_width = 370.;
    w.frame(vec![]);
    assert_eq!(sidebar_state(&w).1, 254.);
    for _ in 0..2 {
        w.click(pos2(78. + 254., 195.));
    }
    assert_eq!(w.p.topic_width, None);
    assert_eq!(sidebar_state(&w).1, 370.);
    assert_eq!(w.p.sidebar_width, 370.);
    assert!(w.p.avatars_only);
    assert_eq!(w.d.draft.text, "На выставку");
}
#[test]
fn no_avatar_rail_in_a_small_window_and_resizing_never_overwrites_preference() {
    let mut w = forum(805., false);
    assert!(w.d.active.is_none());
    drag(&mut w, 317., 178.);
    assert_eq!(w.p.topic_width, Some(228.));
    assert!(w.d.active.is_none());
    w.size.x = 1340.;
    for _ in 0..3 {
        w.frame(vec![]);
    }
    drag(&mut w, 78. + 228., 78. + 674.);
    assert_eq!(w.p.topic_width, Some(530.));
    for (x, expected) in [(805., 805. * 0.43), (420., 420.), (1340., 530.)] {
        w.size.x = x;
        w.frame(vec![]);
        assert!((sidebar_state(&w).1 - expected).abs() < 0.01);
        assert_eq!(w.p.topic_width, Some(530.));
        assert_eq!(w.p.sidebar_width, 317.);
        assert!(w.d.active.is_none());
    }
}
#[test]
fn old_settings_follow_chat_width_and_out_of_range_values_are_clamped() {
    let mut prefs: Prefs = serde_json::from_str(r#"{"sidebar_width":302}"#).unwrap();
    prefs.normalize();
    assert_eq!(prefs.topic_width, None);
    assert!(
        !serde_json::to_string(&prefs)
            .unwrap()
            .contains("topic_width")
    );
    for (given, expected) in [
        (-1., Some(228.)),
        (600., Some(530.)),
        (f32::NAN, None),
        (f32::INFINITY, None),
    ] {
        prefs.topic_width = Some(given);
        prefs.normalize();
        assert_eq!(prefs.topic_width, expected);
    }
}

fn painted_text(w: &mut Window) -> String {
    fn walk(out: &mut String, shape: &Shape) {
        match shape {
            Shape::Text(t) => {
                out.push_str(t.galley.text());
                out.push('\n');
            }
            Shape::Vec(group) => {
                for child in group {
                    walk(out, child)
                }
            }
            _ => {}
        }
    }
    w.time += 1. / 120.;
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, w.size)),
        time: Some(w.time),
        predicted_dt: 1. / 120.,
        ..Default::default()
    };
    let t = Theme::new(&w.p);
    let mut output = w.ctx.run_ui(input, |ui| {
        w.d.show(ui, &mut w.p, t, &w.logo, &w.perf, None);
    });
    let mut text = String::new();
    for s in &output.shapes {
        walk(&mut text, &s.shape);
    }
    output.textures_delta.clear();
    text
}

#[test]
fn hidden_topic_preview_never_paints_a_sender_or_body() {
    let mut w = forum(1240., false);
    let (chat, top) = (-201, 84);
    let topic = w.d.threads.topics.iter_mut().find(|v| v.id == top).unwrap();
    let m = Message {
        chat,
        id: topic.last,
        sender: 102,
        author: "Пример".into(),
        text: "Строка123".into(),
        thread: Some(top),
        ..Default::default()
    };
    topic.preview = crate::telegram::TopicPreview::from_message(&m);
    assert!(painted_text(&mut w).contains("Строка123"));
    w.d.local.hidden.insert((chat, m.id));
    let hidden = painted_text(&mut w);
    assert!(
        !hidden.contains("Строка123") && !hidden.contains("Пример:"),
        "hidden topic is visible"
    );
    w.d.local.hidden.clear();
    w.d.local.ignored.insert(m.sender);
    let ignored = painted_text(&mut w);
    assert!(!ignored.contains("Строка123") && !ignored.contains("Пример:"));
    w.d.local.ignored.clear();
    w.d.local.add_keyword("строкА123");
    w.p.filters_enabled = true;
    assert!(!painted_text(&mut w).contains("Строка123"));
    w.p.filters_enabled = false;
    assert!(painted_text(&mut w).contains("Строка123"));
    w.p.show_previews = false;
    assert!(!painted_text(&mut w).contains("Строка123"));
}

#[test]
fn hidden_dialog_preview_uses_chat_and_sender_id_even_before_opening_history() {
    let mut w = Window::new();
    let chat = -201;
    w.d.histories.remove(&chat);
    let c = w.d.chats.get_mut(&chat).unwrap();
    let m = Message {
        chat,
        id: 991,
        sender: 102,
        author: "Пример".into(),
        text: "Слова456".into(),
        time: c.time + 300,
        ..Default::default()
    };
    c.apply_preview(&m);
    assert!(painted_text(&mut w).contains("Слова456"));
    w.d.local.hidden.insert((chat, m.id));
    assert!(
        !painted_text(&mut w).contains("Слова456"),
        "hidden chat preview is visible"
    );
    w.d.local.hidden.clear();
    w.d.local.ignored.insert(m.sender);
    assert!(!painted_text(&mut w).contains("Слова456"));
    w.d.local.ignored.clear();
    w.d.local.add_keyword("словА456");
    w.p.filters_enabled = true;
    assert!(!painted_text(&mut w).contains("Слова456"));
    w.p.filters_enabled = false;
    assert!(painted_text(&mut w).contains("Слова456"));
}

#[test]
fn delayed_topic_page_cannot_show_expired_or_clipped_filtered_text() {
    let mut w = forum(1120., false);
    let chat = -201;
    let i = w.d.threads.topics.iter().position(|t| t.id == 84).unwrap();
    let id = w.d.threads.topics[i].last;
    let mut m = Message {
        chat,
        id,
        thread: Some(84),
        sender: 103,
        time: 100,
        text: format!("ПерваяСтрока {} стопслово", "а".repeat(200)),
        ..Default::default()
    };
    w.d.threads.topics[i].preview = crate::telegram::TopicPreview::from_message(&m);
    w.d.histories.remove(&chat);
    assert!(painted_text(&mut w).contains("ПерваяСтрока"));
    w.p.filters_enabled = true;
    w.d.local.add_keyword("стопслово");
    assert!(!painted_text(&mut w).contains("ПерваяСтрока"));
    assert!(!w.d.histories.contains_key(&chat));
    let mut h = History::default();
    h.upsert(m.clone());
    w.d.histories.insert(chat, h);
    assert!(!painted_text(&mut w).contains("ПерваяСтрока"));
    m.text = m.text.replace("стопслово", "разрешено");
    w.d.histories.get_mut(&chat).unwrap().upsert(m.clone());
    assert!(painted_text(&mut w).contains("ПерваяСтрока"));
    m.media = Media {
        spoiler: true,
        ..Default::default()
    }
    .into();
    w.d.histories.get_mut(&chat).unwrap().upsert(m);
    assert!(!painted_text(&mut w).contains("ПерваяСтрока"));
    w.d.threads.topics[i].preview.as_mut().unwrap().expires = Some(1);
    w.p.filters_enabled = false;
    w.d.histories.remove(&chat);
    assert!(!painted_text(&mut w).contains("ПерваяСтрока"));
    assert!(w.d.threads.topics[i].preview.is_none());
}
#[test]
fn delayed_or_removed_dialog_preview_keeps_filter_metadata() {
    let mut w = Window::new();
    let chat = -201;
    let mut c = w.d.chats[&chat].clone();
    let delayed = c.clone();
    let m = Message {
        chat,
        id: 8888,
        sender: 102,
        text: "СкрываемыйТекст".into(),
        time: c.time + 500,
        ..Default::default()
    };
    c.apply_preview(&m);
    w.d.chats.insert(chat, c);
    w.d.histories.remove(&chat);
    w.d.merge_dialogs(vec![delayed]);
    assert_eq!(w.d.chats[&chat].preview_source.sender, 102);
    assert!(painted_text(&mut w).contains("СкрываемыйТекст"));
    w.d.local.ignored.insert(102);
    assert!(!painted_text(&mut w).contains("СкрываемыйТекст"));
    w.d.local.ignored.clear();
    w.d.event(Wire::Deleted(Some(chat), vec![8888]), &w.ctx, &w.p);
    assert!(!painted_text(&mut w).contains("СкрываемыйТекст"));
    assert_eq!(w.d.chats[&chat].preview_source.sender, 0);
}

fn toggle_unread(w: &mut Window) {
    let x = if w.size.x >= 850. { 78. } else { 0. } + sidebar_state(w).1 - 24.;
    w.click(pos2(x, 33.));
    let show = if w.d.forum.unread_topics() {
        "Показать все темы"
    } else {
        "Непрочитанные темы"
    };
    assert!(Popup::is_any_open(&w.ctx));
    assert!(painted_text(w).contains(show));
    w.click(pos2(x + 31., 105.));
    assert!(!Popup::is_any_open(&w.ctx));
}
#[test]
fn unread_menu_and_keyboard_only_open_a_visible_topic_on_enter() {
    let mut w = forum(1140., false);
    w.d.threads.topics[2].alerts = AlertCounts::new(1, 0, 0);
    w.d.threads.topics[3].hidden = true;
    w.d.threads.topics[3].unread = 5;
    let read = w.d.chats[&-201].read_in;
    toggle_unread(&mut w);
    assert!(w.d.forum.unread_topics());
    let visible = painted_text(&mut w);
    assert!(
        visible.contains("Выставки")
            && visible.contains("Дизайн")
            && visible.contains("Непрочитанные")
    );
    assert!(!visible.contains("Анонсы") && !visible.contains("Вопросы"));
    w.key(Key::ArrowDown, Mods::NONE);
    assert_eq!(w.d.forum.keyboard_row().0, Some(84));
    w.key(Key::End, Mods::NONE);
    assert_eq!(w.d.forum.keyboard_row().0, Some(41));
    assert!(w.d.active.is_none());
    assert_eq!(w.d.chats[&-201].read_in, read);
    assert_eq!(w.d.threads.topics[1].unread, 4);
    w.key(Key::Enter, Mods::NONE);
    assert_eq!(w.d.threads.current.as_ref().unwrap().top, 41);
    assert!(w.d.forum.unread_topics());
}

#[test]
fn unread_filter_does_not_fetch_the_whole_group_and_resets_for_privacy() {
    let mut w = forum(1140., false);
    // A full first page matters: an unfiltered short page is automatically
    // filled by normal scrolling before the menu has been opened.
    w.d.threads
        .topics
        .extend((100..145).map(|id| crate::telegram::Topic {
            id,
            title: format!("Обсуждение {id}"),
            ..Default::default()
        }));
    w.d.threads.more = Some(crate::telegram::TopicOffset {
        top: 15,
        date: 100,
        last: 881,
    });
    toggle_unread(&mut w);
    assert!(w.d.forum.unread_topics());
    assert!(painted_text(&mut w).contains("Загрузить ещё темы"));
    for _ in 0..10 {
        w.frame(vec![]);
    }
    assert!(w.d.threads.more.is_some() && w.d.threads.loading.is_none());
    w.d.threads.more = None;
    w.d.threads.topics[1].unread = 0;
    assert!(painted_text(&mut w).contains("Нет непрочитанных тем"));
    w.key(Key::Escape, Mods::NONE);
    assert!(!w.d.forum.unread_topics());
    assert_eq!(w.d.forum.pane_chat(), Some(-201));
    toggle_unread(&mut w);
    w.p.streamer = true;
    let filtered = painted_text(&mut w);
    assert!(!filtered.contains("Непрочитанные") && !filtered.contains("Выставки"));
    assert!(!w.d.forum.unread_topics());
}

#[test]
fn topic_filter_chip_returns_to_the_previous_scroll_and_can_follow_new_arrivals() {
    let mut w = forum(1140., false);
    w.p.smooth = false;
    w.d.threads
        .topics
        .extend((100..145).map(|id| crate::telegram::Topic {
            id,
            title: format!("Раздел {id}"),
            ..Default::default()
        }));
    w.frame(vec![]);
    w.key(Key::End, Mods::NONE);
    let (_, before) = w.d.forum.keyboard_row();
    assert!(before > 1000.);
    toggle_unread(&mut w);
    assert!(w.d.forum.unread_topics());
    assert_eq!(w.d.forum.keyboard_row(), (None, 0.));
    let mut msg = Message {
        chat: -201,
        id: 4601,
        thread: Some(144),
        sender: 103,
        text: "Дополнение к плану".into(),
        ..Default::default()
    };
    w.d.route_forum(&mut msg, true);
    assert!(painted_text(&mut w).contains("Раздел 144"));
    w.click(pos2(184., 83.));
    assert!(!w.d.forum.unread_topics());
    assert!((w.d.forum.keyboard_row().1 - before).abs() < 0.1);
    assert!(w.d.active.is_none());
}
#[test]
fn topic_filter_and_search_can_be_cleared_independently() {
    let mut w = forum(1140., false);
    toggle_unread(&mut w);
    w.key(Key::F, Mods::COMMAND | Mods::CTRL);
    w.frame(vec![E::Text("Дизайн".into())]);
    w.key(Key::Enter, Mods::NONE);
    assert!(w.d.forum.unread_topics());
    assert_eq!(w.d.threads.query, "Дизайн");
    assert!(painted_text(&mut w).contains("Нет непрочитанных тем"));
    w.key(Key::Escape, Mods::NONE);
    assert!(w.d.forum.unread_topics());
    assert!(w.d.threads.query.is_empty());
    w.key(Key::Escape, Mods::NONE);
    assert!(!w.d.forum.unread_topics());
    assert_eq!(w.d.forum.pane_chat(), Some(-201));
    assert!(w.d.active.is_none());
}

#[test]
fn unread_scene_and_refreshed_page_keep_mentions_and_reactions() {
    let mut w = Window::new();
    w.size = vec2(420., 560.);
    w.d.initial_scene(
        &Options {
            demo: true,
            isolated: true,
            scene: "forum-unread".into(),
            ..Default::default()
        },
        &mut w.p,
    );
    for n in 0..2 {
        if n == 1 {
            w.d.find_topics(-201, false);
        }
        for _ in 0..4 {
            w.frame(vec![]);
        }
        let rows = painted_text(&mut w);
        for title in ["Общая", "Выставки", "Дизайн"] {
            assert!(rows.contains(title), "{title} page {n}");
        }
        for title in ["Вопросы", "Анонсы"] {
            assert!(!rows.contains(title), "{title} page {n}");
        }
        assert_eq!(w.d.threads.topics[0].alerts.get(AlertKind::Mention), 1);
        assert_eq!(w.d.threads.topics[2].alerts.get(AlertKind::Reaction), 1);
    }
}
