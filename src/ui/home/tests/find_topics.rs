use super::*;
use crate::telegram::{Topic, TopicNotice};

fn sample(width: f32) -> Window {
    let mut w = Window::new();
    w.size = vec2(width, 724.);
    w.d.open_dialog(-201);
    for _ in 0..4 {
        w.frame(vec![]);
    }
    assert_eq!(w.d.threads.topics.len(), 5);
    w.d.open_dialog(101);
    for _ in 0..3 {
        w.frame(vec![]);
    }
    w.d.draft.text = "Дописать позже".to_owned();
    w
}

fn search(w: &mut Window, query: &str) {
    w.key(Key::K, Mods::CTRL | Mods::COMMAND);
    w.frame(vec![E::Text(query.into())]);
    w.frame(vec![]);
    assert_eq!(w.d.sidebar_search, query);
}

#[test]
fn ctrl_k_finds_topic_with_group_or_wrong_layout_and_preserves_source_draft() {
    for (width, needle) in [
        (1120., "студия выставки"),
        (423., "выста"),
        (1090., "#dscnf"),
    ] {
        let mut w = sample(width);
        let count = w.d.histories[&101].len();
        let unread = w.d.chats[&-201].unread;
        search(&mut w, needle);
        assert_eq!(w.d.forum.finder.hits, [(-201, 84)], "{needle}");
        assert_eq!(w.d.chats[&-201].unread, unread);
        w.key(Key::Enter, Mods::NONE);
        for _ in 0..5 {
            w.frame(vec![]);
        }
        assert_eq!(w.d.active, Some(-201), "{width}: {needle}");
        assert_eq!(w.d.threads.current.as_ref().unwrap().top, 84);
        assert_eq!(w.d.forum.pane_chat(), (width >= 740.).then_some(-201));
        assert_eq!(w.d.histories[&101].len(), count);
        assert!(w.d.sidebar_search.is_empty());
        w.d.open_dialog(101);
        assert_eq!(w.d.draft.text, "Дописать позже");
    }
}
#[test]
fn topics_only_arrow_escape_and_click_route_to_the_exact_group_without_sending() {
    let mut w = sample(1104.);
    search(&mut w, "#");
    let hits = w.d.forum.finder.hits.clone();
    assert_eq!(hits.len(), 5);
    let before = w.d.chats[&-201].unread;
    w.key(Key::ArrowDown, Mods::NONE);
    assert_eq!(w.d.forum.finder.cursor, Some(hits[1]));
    assert_eq!(w.d.active, Some(101));
    assert_eq!(w.d.chats[&-201].unread, before);
    w.key(Key::Escape, Mods::NONE);
    assert!(w.d.sidebar_search.is_empty());
    assert_eq!(w.d.draft.text, "Дописать позже");
    search(&mut w, "#");
    let slot = w
        .ctx
        .data(|d| d.get_temp::<Rect>(Id::unique(("topic-hit", (-201_i64, 41_i32)))))
        .unwrap();
    w.click(slot.center());
    for _ in 0..5 {
        w.frame(vec![]);
    }
    assert_eq!(w.d.active, Some(-201));
    assert_eq!(w.d.threads.current.as_ref().unwrap().top, 41);
}

#[test]
fn only_titles_are_indexed_and_a_late_topic_info_cannot_redirect_a_new_search() {
    let mut w = sample(1140.);
    search(&mut w, "#выст");
    let key = (-201, 84);
    let ticket = 123;
    w.d.forum.finder.pending = Some(forum::finder::Pending {
        ticket,
        key,
        title: "Выставки".into(),
        query: w.d.sidebar_search.clone(),
        origin: (Some(101), None),
    });
    w.d.sidebar_search = "#диз".into();
    w.d.found_topic_ready(
        key,
        ticket,
        Ok(Reply::TopicInfo(Some(Topic {
            id: 84,
            title: "Выставки".into(),
            ..Default::default()
        }))),
        &w.p,
        &w.ctx,
    );
    assert_eq!(w.d.active, Some(101));
    assert_eq!(w.d.draft.text, "Дописать позже");
    w.d.topic_notice(-201, TopicNotice::Deleted(41));
    w.frame(vec![]);
    assert!(w.d.forum.finder.hits.is_empty());
    w.d.topic_notice(
        -201,
        TopicNotice::Edited {
            top: 84,
            title: Some("Дизайнеры".into()),
            hidden: None,
            closed: None,
            emoji: None,
        },
    );
    w.frame(vec![]);
    assert_eq!(w.d.forum.finder.hits, [(-201, 84)]);
    w.p.streamer = true;
    w.frame(vec![]);
    assert!(w.d.forum.finder.get(key).is_none() && w.d.forum.finder.hits.is_empty());
}

#[test]
fn empty_index_lists_known_groups_without_fetching_any_topic_until_selected() {
    for width in [430., 1220.] {
        let mut w = Window::new();
        w.size = vec2(width, 660.);
        let before = w.d.chats[&-201].unread;
        search(&mut w, "#");
        assert!(w.d.forum.finder.hits.is_empty());
        assert!(w.d.forum.finder.groups.contains(&-201));
        assert_eq!(w.d.chats[&-201].unread, before);
        assert!(
            !w.d.pending
                .values()
                .any(|r| matches!(r, Request::Forum { .. } | Request::TopicInfo(..)))
        );
        assert!(w.d.forum.pane_chat().is_none());
        if width < 740. {
            let r = w
                .ctx
                .data(|d| d.get_temp::<Rect>(Id::unique(("find-forum", -201_i64))))
                .unwrap();
            w.click(r.center());
        } else {
            w.frame(vec![E::Text("Студия".into())]);
            assert_eq!(w.d.forum.finder.groups, [-201]);
            w.key(Key::Enter, Mods::NONE);
        }
        for _ in 0..4 {
            w.frame(vec![]);
        }
        assert_eq!(w.d.forum.pane_chat(), Some(-201));
        assert_eq!(w.d.active, None);
        assert_eq!(w.d.threads.topics.len(), 5);
        assert!(w.d.sidebar_search.is_empty());
        assert_eq!(w.d.chats[&-201].unread, before);
    }
}
#[test]
fn hash_button_appends_the_query_on_the_right_and_never_sends_a_draft() {
    let mut w = sample(432.);
    w.key(Key::K, Mods::CTRL | Mods::COMMAND);
    w.frame(vec![]);
    w.click(pos2(400., 83.));
    assert_eq!(w.d.sidebar_search, "#");
    w.frame(vec![E::Text("выс".into())]);
    w.frame(vec![]);
    assert_eq!(w.d.sidebar_search, "#выс");
    assert_eq!(w.d.forum.finder.hits, [(-201, 84)]);
    w.key(Key::Escape, Mods::NONE);
    assert_eq!(w.d.active, Some(101));
    assert_eq!(w.d.draft.text, "Дописать позже");
}

#[test]
fn removing_the_selected_topic_cannot_activate_its_neighbor() {
    let mut w = sample(1104.);
    search(&mut w, "#");
    w.key(Key::ArrowDown, Mods::NONE);
    let id = w.d.forum.finder.cursor.unwrap().1;
    assert_ne!(id, 1);
    w.d.topic_notice(-201, TopicNotice::Deleted(id));
    w.frame(vec![]);
    w.key(Key::Enter, Mods::NONE);
    for _ in 0..4 {
        w.frame(vec![]);
    }
    assert_eq!(w.d.active, Some(101));
    assert!(w.d.threads.current.is_none() && w.d.forum.finder.pending.is_none());
    assert_eq!(w.d.sidebar_search, "#");
    assert_eq!(w.d.draft.text, "Дописать позже");
    assert!(w.d.dialog_search_focused(&w.ctx));
}

fn pending_search(w: &mut Window) {
    w.d.forum.finder.pending = Some(forum::finder::Pending {
        ticket: 454,
        key: (-201, 84),
        title: "Выставки".into(),
        query: w.d.sidebar_search.clone(),
        origin: (Some(101), None),
    });
}

#[test]
fn a_failed_hidden_or_renamed_topic_stays_in_search_and_never_changes_the_chat() {
    for (name, hidden, keep) in [
        ("События", false, true),
        ("Выставки", true, false),
        ("", false, false),
        ("error", false, true),
    ] {
        let mut w = sample(1030.);
        search(&mut w, "#выст");
        pending_search(&mut w);
        let result = if name == "error" {
            Err("offline".to_owned())
        } else {
            Ok(Reply::TopicInfo(Some(Topic {
                id: 84,
                title: name.into(),
                hidden,
                ..Default::default()
            })))
        };
        w.d.found_topic_ready((-201, 84), 454, result, &w.p, &w.ctx);
        for _ in 0..2 {
            w.frame(vec![]);
        }
        assert!(w.d.forum.finder.pending.is_none() && w.d.threads.current.is_none());
        assert_eq!(w.d.forum.finder.get((-201, 84)).is_some(), keep);
        assert_eq!(w.d.sidebar_search, "#выст");
        assert_eq!(w.d.active, Some(101));
        assert_eq!(w.d.draft.text, "Дописать позже");
        assert!(w.d.dialog_search_focused(&w.ctx));
    }
}

#[test]
fn escape_lock_and_streamer_cancel_pending_topic_lookup() {
    for mode in 0..3 {
        let mut w = sample(450.);
        search(&mut w, "#");
        pending_search(&mut w);
        match mode {
            0 => w.key(Key::Escape, Mods::NONE),
            1 => w.d.hide_for_lock(&w.ctx, None, &w.p),
            _ => {
                w.p.streamer = true;
                w.frame(vec![]);
            }
        }
        assert!(w.d.forum.finder.pending.is_none());
        if mode != 0 {
            assert!(w.d.forum.finder.get((-201, 84)).is_none());
        }
        w.d.found_topic_ready(
            (-201, 84),
            454,
            Ok(Reply::TopicInfo(Some(Topic {
                id: 84,
                title: "Выставки".into(),
                ..Default::default()
            }))),
            &w.p,
            &w.ctx,
        );
        assert_eq!(w.d.active, Some(101));
        assert!(w.d.threads.current.is_none());
    }
}
