use super::*;

fn saved_query() -> Window {
    let mut w = picker_window();
    w.p.confirm_quick_media = true;
    w.click(pos2(280., 114.));
    w.click(pos2(91., 164.));
    w.frame(vec![E::Text("радость".into())]);
    w.frame(vec![]);
    w.key(Key::Enter, Mods::NONE);
    assert_eq!(w.d.stickers.data.items.len(), 6);
    w
}

#[test]
fn escape_and_back_restore_query_without_fetching_or_sending() {
    let mut w = saved_query();
    let chat = w.d.active.unwrap();
    w.d.draft.text = "оставить в поле".into();
    let n = w.d.histories[&chat].len();
    let data = w.d.stickers.data.items.as_ptr();
    for escape in [true, false] {
        w.click(pos2(71., 263.));
        assert!(matches!(w.d.sheet, Sheet::StickerReview));
        if escape {
            w.key(Key::Escape, Mods::NONE);
        } else {
            w.click(pos2(53., 173.));
        }
        w.frame(vec![]);
        assert!(!w.d.sheet.open() && w.d.emoji_open);
        assert_eq!(w.d.stickers.query, "радость");
        assert_eq!(w.d.stickers.data.items.as_ptr(), data);
        assert_eq!(w.d.histories[&chat].len(), n);
        assert_eq!(w.d.draft.text, "оставить в поле");
    }
    w.click(pos2(71., 263.));
    w.click(pos2(216., 507.));
    assert!(!w.d.sheet.open() && !w.d.emoji_open);
    assert_eq!(w.d.histories[&chat].len(), n + 1);
}

#[test]
fn dock_returns_on_back_save_and_delivery() {
    let mut w = dock_window("dock-stickers");
    let chat = w.d.active.unwrap();
    w.p.confirm_quick_media = true;
    let n = w.d.histories[&chat].len();
    for (pos, sent) in [
        (pos2(457., 270.), 0),
        (pos2(620., 543.), 0),
        (pos2(620., 605.), 1),
    ] {
        w.click(pos2(896., 180.));
        assert!(matches!(w.d.sheet, Sheet::StickerReview));
        w.click(pos);
        w.frame(vec![]);
        assert!(
            w.d.emoji_open && w.d.emoji_dock.is_some() && !w.d.sheet.open(),
            "{pos:?}"
        );
        assert_eq!(w.d.histories[&chat].len(), n + sent);
    }
}

#[test]
fn popup_preserves_scroll_and_drops_stale_target() {
    let mut w = picker_window();
    w.p.smooth = false;
    w.p.confirm_quick_media = true;
    w.click(pos2(183., 114.));
    let tile = pos2(80., 310.);
    w.frame(vec![
        E::PointerMoved(tile),
        E::MouseWheel {
            delta: vec2(0., -2.),
            unit: MouseWheelUnit::Line,
            source: MouseWheelSource::Wheel,
            phase: TouchPhase::Move,
            modifiers: Mods::NONE,
        },
    ]);
    let y = w.d.picker.scrolled();
    assert!(y > 0.);
    // After this scroll the pointer is above the heart of sticker 11.
    w.click(tile);
    assert!(w.d.stickers.demo_favorites.contains(&11));
    assert!(w.d.emoji_open && !w.d.sheet.open());
    assert_eq!(w.d.picker.scrolled(), y);
    let tile = pos2(53., 337.);
    w.click(tile);
    assert!(matches!(w.d.sheet, Sheet::StickerReview));
    w.key(Key::Escape, Mods::NONE);
    w.frame(vec![]);
    assert!(w.d.emoji_open);
    assert_eq!(w.d.picker.scrolled(), y);
    w.click(tile);
    assert!(matches!(w.d.sheet, Sheet::StickerReview));
    w.d.active = Some(w.d.me);
    w.frame(vec![]);
    assert!(!w.d.sheet.open() && !w.d.emoji_open);
    assert!(w.d.stickers.data.items.is_empty());
}

#[test]
fn close_and_streamer_discard_suspended_data() {
    for streamer in [false, true] {
        let mut w = saved_query();
        w.click(pos2(71., 263.));
        assert!(matches!(w.d.sheet, Sheet::StickerReview));
        if streamer {
            w.p.streamer = true;
            w.frame(vec![]);
        } else {
            w.click(pos2(392., 102.));
        }
        assert!(!w.d.sheet.open() && !w.d.emoji_open);
        assert!(w.d.stickers.data.items.is_empty());
        assert!(w.d.stickers.query.is_empty());
    }
}

#[test]
fn late_replies_cannot_dismiss_another_preview_of_the_same_sticker() {
    use crate::telegram::StickerSource;
    let mut w = dock_window("dock-stickers");
    let chat = w.d.active.unwrap();
    w.p.confirm_quick_media = true;
    let doc = w.d.stickers.data.items[0].id;
    let save = Request::FavoriteSticker {
        source: StickerSource::Document(doc),
        save: true,
    };
    let send = Request::SendSticker {
        chat,
        doc,
        web_nonce: None,
        reply: w.d.reply_target(chat),
        silent: false,
    };
    for req in [save, send] {
        let ticket = w.d.request(req.clone());
        assert!(w.d.queue.pop_back().is_some());
        w.d.pending.insert(ticket, req.clone());
        w.click(pos2(896., 180.));
        assert!(matches!(w.d.sheet, Sheet::StickerReview));
        assert!(w.d.stickers.is_current(doc));
        let y = if matches!(req, Request::SendSticker { .. }) {
            605.
        } else {
            543.
        };
        w.click(pos2(620., y));
        assert!(matches!(w.d.sheet, Sheet::StickerReview));
        let result = w.d.simulate(&req);
        w.d.event(Wire::Reply(ticket, result), &w.ctx, &w.p);
        w.frame(vec![]);
        assert!(matches!(w.d.sheet, Sheet::StickerReview));
        w.key(Key::Escape, Mods::NONE);
        w.frame(vec![]);
        assert!(w.d.emoji_open && !w.d.sheet.open());
    }
}

fn favorite_corner(w: &mut Window, index: usize, tile: Pos2) -> Pos2 {
    let key = w.d.stickers.data.items[index].key();
    w.frame(vec![E::PointerMoved(tile)]);
    w.frame(vec![]);
    w.ctx
        .data(|d| d.get_temp::<Pos2>(Id::unique(("quick-star", key))))
        .expect("document action")
}

#[test]
fn quick_favorite_heart_saves_and_undoes_without_closing_or_sending() {
    let mut w = picker_window();
    let chat = w.d.active.unwrap();
    let n = w.d.histories[&chat].len();
    w.d.draft.text = "черновик".into();
    w.click(pos2(183., 114.));
    let tile = pos2(124., 265.);
    let at = favorite_corner(&mut w, 1, tile);
    let id = w.d.stickers.data.items[1].id;
    assert!(!w.d.stickers.demo_favorites.contains(&id));
    for saved in [true, false] {
        w.click(at);
        assert_eq!(w.d.stickers.demo_favorites.contains(&id), saved);
        assert_eq!(w.d.histories[&chat].len(), n);
        assert!(w.d.emoji_open && !w.d.sheet.open());
        assert_eq!(w.d.draft.text, "черновик");
    }
    w.click(tile);
    assert_eq!(w.d.histories[&chat].len(), n + 1);
    assert!(!w.d.emoji_open);
}

#[test]
fn quick_favorite_gif_bookmark_is_separate_from_search_and_send() {
    let mut w = saved_query();
    let chat = w.d.active.unwrap();
    let n = w.d.histories[&chat].len();
    let first = pos2(71., 263.);
    let at = favorite_corner(&mut w, 0, first);
    let id = w.d.stickers.data.items[0].id;
    assert!(!w.d.stickers.demo_gif_ids().contains(&id));
    w.click(at);
    assert!(w.d.stickers.demo_gif_ids().contains(&id));
    assert_eq!(w.d.stickers.query, "радость");
    assert_eq!(w.d.stickers.data.items.len(), 6);
    let web =
        w.d.stickers
            .data
            .items
            .iter()
            .find(|v| v.web)
            .unwrap()
            .key();
    w.frame(vec![E::PointerMoved(pos2(325., 361.))]);
    assert!(
        w.ctx
            .data(|d| d.get_temp::<Pos2>(Id::unique(("quick-star", web))))
            .is_none()
    );
    w.click(pos2(37., 209.));
    assert_eq!(w.d.stickers.data.items[0].id, id);
    let at = favorite_corner(&mut w, 0, first);
    w.click(at);
    assert!(!w.d.stickers.demo_gif_ids().contains(&id));
    assert!(!w.d.stickers.data.items.iter().any(|v| v.id == id));
    assert_eq!(w.d.histories[&chat].len(), n);
    assert!(w.d.emoji_open && !w.d.sheet.open());
}

#[test]
fn quick_favorite_drag_cancel_other_tile_and_changed_results_cannot_send() {
    let mut w = dock_window("dock-stickers");
    let chat = w.d.active.unwrap();
    let n = w.d.histories[&chat].len();
    let before = w.d.stickers.demo_favorites.clone();
    let tile = pos2(967., 180.);
    let at = favorite_corner(&mut w, 1, tile);
    for (from, to) in [(at, tile), (tile, at)] {
        w.frame(vec![E::PointerMoved(from)]);
        w.primary(from, true, Mods::NONE);
        w.time += 0.35;
        w.frame(vec![E::PointerMoved(to)]);
        w.primary(to, false, Mods::NONE);
        w.frame(vec![]);
        assert!(w.d.emoji_open && w.d.emoji_dock.is_some());
        assert_eq!(w.d.histories[&chat].len(), n);
        assert_eq!(w.d.stickers.demo_favorites, before);
    }
    w.frame(vec![E::PointerMoved(at)]);
    w.primary(at, true, Mods::NONE);
    w.d.stickers.data.items.swap(1, 4);
    w.primary(at, false, Mods::NONE);
    w.frame(vec![]);
    assert_eq!(w.d.histories[&chat].len(), n);
    assert_eq!(w.d.stickers.demo_favorites, before);
    assert!(w.d.emoji_open && !w.d.sheet.open());
}
