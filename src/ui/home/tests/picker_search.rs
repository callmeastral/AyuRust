use super::*;

#[test]
fn stale_picker_results_do_not_send_or_save_while_a_new_query_is_unsent() {
    for (tab, tile) in [
        (pos2(280., 114.), pos2(180., 267.)),
        (pos2(183., 114.), pos2(55., 265.)),
    ] {
        let mut w = picker_window();
        let chat = w.d.active.unwrap();
        let n = w.d.histories[&chat].len();
        w.d.draft.text = "черновик".into();
        w.click(tab);
        w.click(pos2(91., 164.));
        w.frame(vec![E::Text("радость".into())]);
        w.frame(vec![]);
        assert!(w.d.stickers.query.is_empty());
        assert!(!w.d.stickers.data.items.is_empty());
        let prior = w.d.stickers.demo_favorites.clone();
        w.click(tile);
        assert_eq!(w.d.histories[&chat].len(), n, "a stale result was sent");
        assert_eq!(w.d.draft.text, "черновик");
        assert!(w.d.emoji_open && !w.d.sheet.open());
        assert!(w.d.stickers.query.is_empty());
        assert_eq!(w.d.stickers.demo_favorites, prior);
    }
}

fn typing(gifs: bool, auto: bool) -> Window {
    let mut w = picker_window();
    w.p.media_search_as_you_type = auto;
    w.d.draft.text = "после".into();
    w.click(if gifs {
        pos2(280., 114.)
    } else {
        pos2(183., 114.)
    });
    w.click(pos2(91., 164.));
    w
}
fn advance(w: &mut Window, seconds: f64) {
    w.time += seconds;
    w.frame(vec![]);
    w.frame(vec![]);
}
#[test]
fn optional_live_search_waits_for_the_last_edit_and_enter_never_sends_by_itself() {
    for gif in [true, false] {
        let mut w = typing(gif, true);
        let before = w.d.histories[&101].len();
        w.frame(vec![E::Text("к".into())]);
        advance(&mut w, 0.7);
        assert!(w.d.stickers.query.is_empty());
        w.frame(vec![E::Text("о".into())]);
        advance(&mut w, 0.36);
        w.frame(vec![E::Text("ты".into())]);
        advance(&mut w, 0.35);
        assert!(w.d.stickers.query.is_empty());
        advance(&mut w, 0.2);
        assert_eq!(w.d.stickers.query, "коты");
        assert!(!w.d.stickers.data.items.is_empty() || !w.d.stickers.data.packs.is_empty());
        assert_eq!(w.d.picker.highlighted(), None);
        w.key(Key::Enter, Mods::NONE);
        assert_eq!(w.d.picker.highlighted(), Some(0));
        assert!(w.d.emoji_open && !w.d.sheet.open());
        assert_eq!(w.d.histories[&101].len(), before);
        assert_eq!(w.d.draft.text, "после");
    }
}
#[test]
fn delayed_query_stays_local_by_default_and_cancels_on_paste_focus_loss_and_navigation() {
    for scenario in 0..9 {
        let mut w = typing(true, scenario != 0);
        let before = w.d.histories[&101].len();
        w.frame(vec![E::Text("кот".into())]);
        match scenario {
            0 => {}
            1 => w.frame(vec![E::Paste("текст".into())]),
            2 => w.focused_frame(vec![], false),
            3 => w.click(pos2(183., 114.)),
            4 => w.key(Key::Escape, Mods::NONE),
            5 => w.frame(vec![E::Ime(ImeEvent::Preedit {
                text: "候補".into(),
                active_range_chars: None,
            })]),
            6 => w.p.streamer = true,
            7 => w.p.media_search_as_you_type = false,
            _ => w.time += 4.,
        }
        advance(&mut w, 0.9);
        assert!(w.d.stickers.query.is_empty(), "scenario {scenario}");
        assert_eq!(w.d.histories[&101].len(), before);
        assert_eq!(w.d.draft.text, "после");
    }
}

#[test]
fn full_catalogue_uses_the_same_delay_and_hides_outdated_results() {
    for auto in [false, true] {
        let mut w = Window::new();
        w.p.media_search_as_you_type = auto;
        w.p.confirm_gifs = false;
        w.size = vec2(420., 560.);
        w.d.open_shelf(crate::telegram::Shelf::SavedGifs);
        let before = w.d.histories[&101].len();
        for _ in 0..3 {
            w.frame(vec![]);
        }
        w.click(pos2(102., 115.));
        w.frame(vec![E::Text("кот".into())]);
        advance(&mut w, 0.3);
        assert_eq!(w.d.stickers.data.items.len(), 3);
        if auto {
            advance(&mut w, 0.25);
        } else {
            advance(&mut w, 0.7);
            assert_eq!(w.d.stickers.data.items.len(), 3);
            w.click(pos2(92., 300.));
            assert!(matches!(w.d.sheet, Sheet::Stickers));
            w.click(pos2(102., 115.));
            w.key(Key::Enter, Mods::NONE);
        }
        assert_eq!(w.d.histories[&101].len(), before);
        assert_eq!(w.d.stickers.data.items.len(), 6);
    }
}
#[test]
fn deleting_the_last_query_character_returns_to_saved_gifs_without_enter() {
    let mut w = typing(true, true);
    w.frame(vec![E::Text("да".into())]);
    advance(&mut w, 0.6);
    assert_eq!(w.d.stickers.data.items.len(), 6);
    w.key(Key::Backspace, Mods::NONE);
    w.key(Key::Backspace, Mods::NONE);
    assert_eq!(w.d.stickers.data.items.len(), 3);
    assert!(w.d.stickers.query.is_empty());
    assert_eq!(w.d.draft.text, "после");
}

#[test]
fn scheduled_search_is_bound_to_the_original_chat_and_survives_a_saved_gif_refresh() {
    for switch in [true, false] {
        let mut w = typing(true, true);
        let n = w.d.histories[&101].len();
        w.frame(vec![E::Text("кот".into())]);
        advance(&mut w, 0.16);
        if switch {
            w.d.select(102);
        } else {
            w.d.saved_gifs_changed(&w.p);
        }
        advance(&mut w, 0.4);
        if switch {
            assert!(!w.d.emoji_open);
            assert!(w.d.stickers.query.is_empty());
            assert_eq!(w.d.active, Some(102));
        } else {
            assert_eq!(w.d.stickers.query, "кот");
            assert_eq!(w.d.stickers.data.items.len(), 6);
        }
        assert_eq!(w.d.histories[&101].len(), n);
    }
}
#[test]
fn early_enter_uses_one_request_and_an_emoji_can_start_search_on_its_own() {
    for manual in [true, false] {
        let mut w = typing(false, true);
        w.frame(vec![E::Text("😊".into())]);
        if manual {
            w.key(Key::Enter, Mods::NONE);
        } else {
            advance(&mut w, 0.64);
        }
        assert_eq!(w.d.stickers.query, "😊");
        assert_eq!(w.d.stickers.data.items.len(), 3);
        let ticket = w.d.next_ticket;
        advance(&mut w, 0.61);
        assert_eq!(w.d.next_ticket, ticket);
        assert_eq!(w.d.draft.text, "после");
    }
}
