use super::*;
use crate::telegram::Origin;

fn sample(chat: ChatId, id: MsgId, thread: Option<MsgId>) -> Message {
    Message {
        id,
        chat,
        thread,
        text: format!("Встреча {id}"),
        author: "Алиса".into(),
        sender: 101,
        time: 1_700_000_000 + i64::from(id),
        ..Default::default()
    }
}

fn redraw(w: &mut Window) {
    for _ in 0..4 {
        w.frame(vec![]);
    }
}

#[test]
fn date_button_draws_an_old_copy_in_an_isolated_window_and_back_returns_to_the_same_line() {
    let mut w = Window::new();
    let chat = 101;
    let id = 421;
    assert_eq!(w.d.active, Some(chat));
    w.d.local.copies.enabled = true;
    w.d.draft.text = "Встречаемся завтра".into();
    let old = sample(chat, id, None);
    assert!(
        w.d.local
            .copies
            .record(CopyText::from_message(&old, &w.d.chats[&chat], 1_700_000_900).unwrap())
    );
    let mut h = History::default();
    h.page(
        (501..=650).map(|i| sample(chat, i, None)).collect(),
        false,
        1_700_000_900,
    );
    w.d.histories.insert(chat, h);
    w.d.viewport = Viewport::default();
    redraw(&mut w);
    let from = w.d.viewport.top_visible().unwrap();
    w.d.sheet = Sheet::Copies(Some(chat), Some(id));
    redraw(&mut w);
    let (r, name) = w
        .ctx
        .data(|d| d.get_temp::<(Rect, &'static str)>(Id::unique("copy-go")))
        .unwrap();
    assert_eq!(name, "По дате");
    w.click(r.center());
    redraw(&mut w);
    assert!(!w.d.sheet.open(), "{:?}", w.d.sheet);
    assert_eq!(w.d.viewport.copy_focus(), Some(id));
    assert!(w.d.histories[&chat].lookback.is_some());
    assert!(w.d.histories[&chat].get(id).is_none());
    assert!(w.d.travel.pending.is_none() && w.d.viewport.jump.is_none());
    w.key(Key::ArrowLeft, Mods::ALT);
    redraw(&mut w);
    assert_eq!(w.d.viewport.top_visible(), Some(from));
    assert!(w.d.histories[&chat].lookback.is_none());
    assert_eq!(w.d.draft.text, "Встречаемся завтра");
}

const DATE: Origin = Origin::TopicDate {
    top: 84,
    start: 1_700_000_420,
};
fn topic() -> Window {
    let mut w = copy_window();
    w.key(Key::Escape, Mods::NONE);
    redraw(&mut w);
    assert_eq!(w.d.threads.current.as_ref().unwrap().top, 84);
    w.d.draft.text = "План на осень".into();
    w
}

fn page() -> Result<Reply, String> {
    Ok(Reply::Around {
        messages: vec![
            sample(-201, 419, Some(84)),
            sample(-201, 420, Some(41)),
            sample(-203, 420, Some(84)),
            sample(-201, 421, Some(84)),
            sample(-201, 423, Some(84)),
        ],
        older_end: true,
        newer_end: true,
    })
}

#[test]
fn calendar_in_forum_keeps_the_topic_draft_and_ignores_other_discussions() {
    let mut w = topic();
    w.key(Key::G, Mods::CTRL | Mods::COMMAND);
    assert!(matches!(w.d.sheet, Sheet::Calendar(-201)));
    w.key(Key::Escape, Mods::NONE);
    let read = w.d.threads.current.as_ref().unwrap().read;
    w.d.locate(-201, DATE);
    let (ticket, origin) = w.d.viewport.locating.unwrap();
    assert_eq!(origin, DATE);
    assert!(
        w.d.queue
            .iter()
            .any(|(t, q)| *t == ticket && matches!(q, Request::Locate(-201, DATE)))
    );
    w.d.location_ready(-201, origin, ticket, page(), &w.ctx, &w.p);
    assert_eq!(w.d.viewport.jump, Some(421));
    let l = w.d.histories[&-201].lookback.as_ref().unwrap();
    assert!(l.thread && l.anchor == 84);
    assert_eq!(l.history.len(), 3);
    assert!(l.history.get(420).is_none());
    assert_eq!(w.d.threads.current.as_ref().unwrap().read, read);
    assert_eq!(w.d.draft.text, "План на осень");
}

#[test]
fn canceled_or_superseded_topic_date_cannot_override_a_newer_view() {
    let mut w = topic();
    let n = w.d.histories[&-201].visible().len();
    w.d.locate(-201, DATE);
    let first = w.d.viewport.locating.unwrap().0;
    w.d.locate(-201, DATE);
    let second = w.d.viewport.locating.unwrap().0;
    assert_ne!(first, second);
    w.d.location_ready(-201, DATE, first, page(), &w.ctx, &w.p);
    assert_eq!(w.d.viewport.locating, Some((second, DATE)));
    w.d.cancel_location();
    w.d.location_ready(-201, DATE, second, page(), &w.ctx, &w.p);
    assert_eq!(w.d.histories[&-201].visible().len(), n);
    assert_eq!(w.d.threads.current.as_ref().unwrap().top, 84);
    assert_eq!(w.d.draft.text, "План на осень");
    assert!(w.d.viewport.locating.is_none() && w.d.viewport.jump.is_none());
}

fn button_center(w: &Window, label: &str) -> Pos2 {
    let (r, name) = w
        .ctx
        .data(|d| d.get_temp::<(Rect, &'static str)>(Id::unique("copy-go")))
        .unwrap();
    assert_eq!(name, label);
    r.center()
}

fn from_another_chat(loading: bool) -> Window {
    let mut w = Window::new();
    w.d.local.copies.enabled = true;
    let v =
        CopyText::from_message(&sample(101, 421, None), &w.d.chats[&101], 1_700_000_900).unwrap();
    assert!(w.d.local.copies.record(v));
    w.d.draft.text = "Сохранить здесь".into();
    w.d.select(w.d.me);
    w.d.draft.text = "Сохранить там".into();
    let mut h = History::default();
    if loading {
        h.loading = true;
    } else {
        h.page(
            (501..=650).map(|i| sample(101, i, None)).collect(),
            false,
            1_700_000_900,
        );
    }
    w.d.histories.insert(101, h);
    w.d.sheet = Sheet::Copies(Some(101), Some(421));
    redraw(&mut w);
    w.click(button_center(&w, "В чат"));
    redraw(&mut w);
    assert_eq!(w.d.active, Some(101));
    assert_eq!(w.d.draft.text, "Сохранить здесь");
    assert!(matches!(w.d.sheet, Sheet::Copies(Some(101), Some(421))));
    assert_eq!(w.d.viewport.copy_focus(), None);
    assert!(w.d.histories[&101].lookback.is_none());
    w
}

#[test]
fn old_copy_in_different_chat_stays_on_screen_until_explicit_date_click() {
    let mut w = from_another_chat(false);
    w.click(button_center(&w, "По дате"));
    redraw(&mut w);
    assert!(!w.d.sheet.open());
    assert_eq!(w.d.viewport.copy_focus(), Some(421));
    w.d.select(w.d.me);
    assert_eq!(w.d.draft.text, "Сохранить там");
}

#[test]
fn waiting_for_initial_chat_page_respects_escape_and_can_highlight_an_available_copy() {
    for dismissed in [false, true] {
        let mut w = from_another_chat(true);
        if dismissed {
            w.key(Key::Escape, Mods::NONE);
            assert!(!matches!(w.d.sheet, Sheet::Copies(_, Some(_))));
        }
        let h = w.d.histories.get_mut(&101).unwrap();
        h.page(
            (400..=450)
                .filter(|i| *i != 421)
                .map(|i| sample(101, i, None))
                .collect(),
            false,
            1_700_000_900,
        );
        redraw(&mut w);
        assert_eq!(w.d.viewport.copy_focus(), (!dismissed).then_some(421));
        assert!(!matches!(w.d.sheet, Sheet::Copies(_, Some(_))));
        assert!(w.d.histories[&101].lookback.is_none());
    }
}

fn hotkey(w: &mut Window) {
    w.key(Key::U, Mods::COMMAND | Mods::CTRL | Mods::SHIFT);
    redraw(w);
}
#[test]
fn shortcut_opens_local_topic_search_without_touching_the_composer_or_unread() {
    let mut w = topic();
    let read = w.d.threads.current.as_ref().unwrap().read;
    hotkey(&mut w);
    assert!(
        matches!(w.d.sheet, Sheet::Copies(Some(-201), None)),
        "{:?}",
        w.d.sheet
    );
    assert_eq!(w.d.copy_browser.selection(), (Some(84), ""));
    w.frame(vec![E::Text("Планы".to_owned())]);
    assert_eq!(w.d.copy_browser.selection(), (Some(84), "Планы"));
    assert_eq!(w.d.threads.current.as_ref().unwrap().read, read);
    assert_eq!(w.d.draft.text, "План на осень");
    w.key(Key::Escape, Mods::NONE);
    assert_eq!(w.d.copy_browser.selection(), (Some(84), ""));
    w.key(Key::Escape, Mods::NONE);
    assert!(!w.d.sheet.open());
    assert_eq!(w.d.draft.text, "План на осень");
}
#[test]
fn shortcut_with_no_opt_in_only_explains_the_switch_and_respects_streamer_mode() {
    let mut w = Window::new();
    w.d.local.copies.enabled = false;
    let chat = w.d.active.unwrap();
    w.p.streamer = true;
    hotkey(&mut w);
    assert!(!w.d.sheet.open());
    w.p.streamer = false;
    hotkey(&mut w);
    assert!(matches!(w.d.sheet, Sheet::Settings));
    assert_eq!(w.d.settings_page, SettingsPage::Privacy);
    assert!(!w.d.local.copies.enabled);
    w.key(Key::Escape, Mods::NONE);
    w.d.chats.get_mut(&chat).unwrap().protected = true;
    w.d.local.copies.enabled = true;
    hotkey(&mut w);
    assert!(!w.d.sheet.open());
}

#[test]
fn distant_search_match_scrolls_into_view_once_on_enter_and_on_page_turn() {
    for size in [vec2(390., 568.), vec2(1180., 828.)] {
        let mut w = Window::new();
        w.size = size;
        w.d.local.copies.enabled = true;
        for id in [411, 412] {
            let mut m = sample(101, id, None);
            m.text = format!(
                "{}🎥 Съёмка завтра\n{}",
                "Проверка\n".repeat(106),
                "Запись\n".repeat(16)
            );
            let v = CopyText::from_message(&m, &w.d.chats[&101], 1_700_000_900).unwrap();
            assert!(w.d.local.copies.record(v));
        }
        hotkey(&mut w);
        w.frame(vec![E::Text("съемка".into())]);
        redraw(&mut w);
        for (id, key) in [(412i32, Key::Enter), (411, Key::ArrowRight)] {
            w.key(key, Mods::NONE);
            redraw(&mut w);
            assert!(
                matches!(w.d.sheet,Sheet::Copies(Some(101),Some(current)) if current==id),
                "{:?}",
                w.d.sheet
            );
            let location = Id::unique(("copy-hit", 101i64, id));
            let (caret, area) = w
                .ctx
                .data(|d| d.get_temp::<(Rect, Rect)>(location))
                .unwrap();
            assert!(
                area.contains(caret.center()),
                "{size:?} {id} {caret:?} outside {area:?}"
            );
            w.frame(vec![
                E::PointerMoved(area.center()),
                E::MouseWheel {
                    delta: vec2(0., 6.),
                    unit: MouseWheelUnit::Line,
                    source: MouseWheelSource::Wheel,
                    phase: TouchPhase::Move,
                    modifiers: Mods::NONE,
                },
            ]);
            for _ in 0..12 {
                w.frame(vec![]);
            }
            let (after, _) = w
                .ctx
                .data(|d| d.get_temp::<(Rect, Rect)>(location))
                .unwrap();
            assert!(after.top() > caret.top() + 8., "user scroll was overridden");
        }
        w.key(Key::Escape, Mods::NONE);
        assert_eq!(w.d.copy_browser.selection().1, "съемка");
    }
}

#[test]
fn repeated_matches_wrap_at_both_ends_and_arrow_buttons_skip_to_distant_hits() {
    for size in [vec2(380., 590.), vec2(1052., 758.)] {
        let mut w = Window::new();
        w.size = size;
        w.d.draft.text = "Свой текст".into();
        w.d.local.copies.enabled = true;
        let mut m = sample(101, 420, None);
        m.text = ["Съёмка утром", "съёмка на озере", "СЪЕМКА вечером"]
            .join(&"\nНовая строка".repeat(57));
        let entry = CopyText::from_message(&m, &w.d.chats[&101], 1_700_000_900).unwrap();
        assert!(w.d.local.copies.record(entry));
        hotkey(&mut w);
        w.frame(vec![E::Text("съемка".into())]);
        w.key(Key::Enter, Mods::NONE);
        let inspect = |w: &mut Window, index: usize| {
            redraw(w);
            assert_eq!(
                w.ctx
                    .data(|d| d.get_temp::<(usize, usize)>(Id::unique("copy-match-position"))),
                Some((index, 3))
            );
            let (caret, area) = w
                .ctx
                .data(|d| d.get_temp::<(Rect, Rect)>(Id::unique(("copy-hit", 101i64, 420i32))))
                .unwrap();
            assert!(
                area.contains(caret.center()),
                "{size:?} {index} {caret:?} outside {area:?}"
            );
            assert!(matches!(w.d.sheet, Sheet::Copies(Some(101), Some(420))));
            assert_eq!(w.d.draft.text, "Свой текст");
        };
        inspect(&mut w, 0);
        for (mods, i) in [(Mods::SHIFT, 2), (Mods::NONE, 0), (Mods::NONE, 1)] {
            w.key(Key::F3, mods);
            inspect(&mut w, i);
        }
        for (dir, i) in [(1isize, 2), (-1isize, 1)] {
            let at = w
                .ctx
                .data(|d| d.get_temp::<Pos2>(Id::unique(("match-button", dir))))
                .unwrap();
            w.click(at);
            inspect(&mut w, i);
        }
    }
}

#[test]
fn capture_scene_must_not_preload_the_copy_search_benchmark() {
    let mut w = Window::new();
    let opts = Options {
        demo: true,
        isolated: true,
        scene: "deleted-search".into(),
        bench: Some("example.json".into()),
        ..Default::default()
    };
    let mut perf = Perf::new(opts, &eframe::CreationContext::_new_kittest(w.ctx.clone()));
    w.d.initial_scene(&perf.opts, &mut w.p);
    assert!(w.d.local.copies.is_empty());
    w.d.bench_copy_search(&mut w.p, &perf);
    assert_eq!(w.d.local.copies.iter().count(), 512);
    assert_eq!(perf.copy_scan.get()[4], 2_061_824);
    perf.opts.bench = None;
    let mut s = Window::new();
    perf.opts.scene = "deleted-results".into();
    s.d.initial_scene(&perf.opts, &mut s.p);
    assert_eq!(s.d.copy_browser.selection().1, "съемк");
    assert_eq!(s.d.local.copies.iter().count(), 9);
}
