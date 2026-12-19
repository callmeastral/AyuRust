use super::*;

fn demo(auto_photos: bool) -> Window {
    let mut w = Window::new();
    w.p.auto_photos = auto_photos;
    w.p.animate = false;
    w.d.initial_scene(
        &Options {
            demo: true,
            isolated: true,
            scene: "deleted-media-still".into(),
            ..Default::default()
        },
        &mut w.p,
    );
    w.d.draft.text = "Не отправлять".into();
    for _ in 0..4 {
        w.frame(vec![]);
    }
    w
}
fn media(w: &mut Window, id: MsgId) -> Option<(Rect, bool)> {
    let slot = Id::unique(("copy-attachment", 101i64, id));
    w.ctx.data_mut(|d| d.remove::<(Rect, bool)>(slot));
    w.frame(vec![]);
    w.ctx.data(|d| d.get_temp::<(Rect, bool)>(slot))
}
#[test]
fn loaded_thumbnail_and_missing_audio_are_visible_in_place_and_open_locally() {
    for size in [vec2(1240., 814.), vec2(385., 620.)] {
        let mut w = demo(true);
        w.size = size;
        for _ in 0..3 {
            w.frame(vec![]);
        }
        assert_eq!(w.d.local.copies.iter().count(), 2);
        for (id, expected) in [(537, true), (539, false)] {
            let (area, thumb) = media(&mut w, id).unwrap();
            let (bubble, opacity) = w
                .ctx
                .data(|d| d.get_temp::<(Rect, f32)>(Id::unique(("local-copy-rect", 101i64, id))))
                .unwrap();
            assert!(bubble.contains_rect(area));
            assert_eq!(thumb, expected);
            assert!((opacity - 0.7).abs() < 0.001);
            assert!(w.d.histories[&101].get(id).is_none());
            assert!(w.d.images.cached_preview(101, id).is_none());
            w.click(area.center());
            assert!(matches!(w.d.sheet,Sheet::Copies(Some(101),Some(i)) if i==id));
            assert_eq!(w.d.draft.text, "Не отправлять");
            assert!(w.d.selected.is_empty());
            assert!(
                !w.d.queue
                    .iter()
                    .map(|v| &v.1)
                    .chain(w.d.pending.values())
                    .any(|r| matches!(
                        r,
                        Request::Image(
                            ImageKey::Preview(101, 537 | 539) | ImageKey::Photo(101, 537 | 539)
                        ) | Request::Audio {
                            chat: 101,
                            id: 537 | 539,
                            ..
                        }
                    ))
            );
            w.key(Key::Escape, Mods::NONE);
        }
    }
}

#[test]
fn cache_miss_is_only_a_type_and_late_preview_delivery_cannot_revive_it() {
    let mut w = demo(false);
    assert!(!media(&mut w, 537).unwrap().1);
    let key = ImageKey::Preview(101, 537);
    w.d.images
        .ready(&w.ctx, key, pictures::landscape_at(1, 6, 4));
    w.p.auto_photos = true;
    assert!(w.d.images.cached_preview(101, 537).is_none());
    assert!(!media(&mut w, 537).unwrap().1);
    let text = w.d.local.copies.iter().find(|v| v.id == 537).unwrap();
    assert_eq!(text.preview(), "Фотография · Вот отсюда видно весь берег");
    let audio = w.d.local.copies.iter().find(|v| v.id == 539).unwrap();
    assert!(audio.body.is_empty());
    assert_eq!(audio.preview(), "Голосовое сообщение");
}

#[test]
fn profile_lock_streaming_pause_and_manual_erasure_release_temporary_pictures() {
    for scenario in 0..7 {
        let mut w = demo(true);
        let copy =
            w.d.local
                .copies
                .iter()
                .find(|v| v.id == 537)
                .unwrap()
                .clone();
        assert!(w.d.copy_images.get(&copy).is_some());
        let json = serde_json::to_string(&w.d.local.copies).unwrap();
        let mut restored: Copies = serde_json::from_str(&json).unwrap();
        restored.restore();
        let same_id = restored.iter().find(|v| v.id == 537).unwrap();
        assert!(w.d.copy_images.get(same_id).is_none());
        assert_eq!(same_id.attachment, Some(CopyKind::Photo));
        match scenario {
            0 => w.d.hide_for_lock(&w.ctx, None, &w.p),
            1 => w.d.park(&w.ctx, None, &w.p),
            2 => {
                w.p.streamer = true;
                w.frame(vec![]);
            }
            3 => {
                w.d.local.copies.enabled = false;
                w.d.prune_recent(&w.p);
            }
            4 => {
                w.d.local.copies.media = false;
                w.d.prune_recent(&w.p);
            }
            5 => w.d.discard_copies(copies::Removal::One(101, 537)),
            _ => w.d.discard_copies(copies::Removal::Profile),
        }
        assert!(w.d.copy_images.get(&copy).is_none(), "scenario {scenario}");
        if scenario == 2 {
            assert!(media(&mut w, 537).is_none());
            w.p.streamer = false;
            assert!(!media(&mut w, 537).unwrap().1);
        }
    }
}

#[test]
fn media_without_caption_requires_both_preferences_and_an_eligible_incoming_message() {
    for scenario in 0..10 {
        let mut w = Window::new();
        w.d.local.copies.enabled = scenario != 1;
        w.d.local.copies.media = scenario != 2;
        let mut m = w.d.histories[&101].get(540).unwrap().clone();
        m.text.clear();
        let mut a = Media {
            kind: MediaKind::Sticker,
            ..Default::default()
        };
        match scenario {
            3 => m.outgoing = true,
            4 => m.protected = true,
            5 => a.spoiler = true,
            6 => a.expiring = true,
            7 => {
                w.d.history_timer(101, 60, None);
            }
            8 => {
                w.d.local.hidden.insert((101, 540));
            }
            9 => w.d.chats.get_mut(&101).unwrap().protected = true,
            _ => {}
        }
        m.media = a.into();
        w.d.histories.get_mut(&101).unwrap().upsert(m);
        w.d.images.local(
            &w.ctx,
            ImageKey::Preview(101, 540),
            pictures::landscape_at(1, 16, 8),
        );
        w.d.event(Wire::Deleted(Some(101), vec![540]), &w.ctx, &w.p);
        assert_eq!(
            w.d.local.copies.iter().count(),
            usize::from(scenario == 0),
            "scenario {scenario}"
        );
        if scenario == 0 {
            let entry = w.d.local.copies.iter().next().unwrap();
            assert_eq!(entry.attachment, Some(CopyKind::Sticker));
            assert!(w.d.copy_images.get(entry).is_some());
        }
        assert!(w.d.images.cached_preview(101, 540).is_none());
    }
}

#[test]
fn ordinary_photo_and_audio_keep_position_and_caption_side_during_removal() {
    for size in [vec2(980., 820.), vec2(385., 743.)] {
        for above in [false, true] {
            let mut w = Window::new();
            w.size = size;
            w.d.initial_scene(
                &Options {
                    demo: true,
                    isolated: true,
                    scene: "deleted-media".into(),
                    ..Default::default()
                },
                &mut w.p,
            );
            let h = w.d.histories.get_mut(&101).unwrap();
            let mut m = h.get(537).unwrap().clone();
            let mut photo = (*m.media).clone();
            photo.caption_above = above;
            m.media = photo.into();
            h.upsert(m);
            for _ in 0..5 {
                w.frame(vec![]);
            }
            let before = [537, 539].map(|id| {
                w.ctx
                    .data(|d| d.get_temp::<Rect>(Id::unique(("live-attachment", 101i64, id))))
                    .unwrap()
            });
            w.time += 1.5;
            for _ in 0..4 {
                w.frame(vec![]);
            }
            for (id, old) in [537, 539].into_iter().zip(before) {
                let (new, _) = media(&mut w, id).unwrap();
                assert!(
                    (old.size() - new.size()).length() <= 0.5,
                    "{id} {size:?} above={above} {old:?}->{new:?}"
                );
                assert!(
                    (old.min - new.min).length() <= 1.0,
                    "{id} {size:?} above={above} {old:?}->{new:?}"
                );
            }
        }
    }
}

fn album_window(size: Vec2, previews: bool) -> Window {
    let mut w = Window::new();
    w.size = size;
    w.p.auto_photos = previews;
    w.d.initial_scene(
        &Options {
            demo: true,
            isolated: true,
            scene: "deleted-album".into(),
            ..Default::default()
        },
        &mut w.p,
    );
    w.d.draft.text = "Вечер на озере".into();
    for _ in 0..4 {
        w.frame(vec![]);
    }
    w
}
fn replace_album(w: &mut Window) {
    w.time += 1.5;
    for _ in 0..4 {
        w.frame(vec![]);
    }
}

#[test]
fn deleted_album_preserves_every_tile_uses_group_opacity_and_opens_exact_local_item() {
    for size in [vec2(1012., 826.), vec2(410., 726.)] {
        let mut w = album_window(size, true);
        let ids = [537, 538, 539];
        let original = ids.map(|id| {
            w.ctx
                .data(|d| d.get_temp::<Rect>(Id::unique(("live-tile", 101i64, id))))
                .unwrap()
        });
        replace_album(&mut w);
        assert_eq!(w.d.local.copies.iter().count(), 3);
        assert_eq!(
            w.d.local
                .copies
                .iter()
                .filter(|c| c.next_tile().is_some())
                .count(),
            2
        );
        let json = serde_json::to_string(&w.d.local.copies).unwrap();
        assert!(
            !json.contains("tile_order")
                && !json.contains("album")
                && !json.contains("image_aspect")
        );
        let restored: Copies = serde_json::from_str(&json).unwrap();
        assert!(restored.iter().all(|v| v.tile_order.is_none()));
        for (id, before) in ids.into_iter().zip(original) {
            let (after, thumb) = media(&mut w, id).unwrap();
            assert!(thumb);
            let (bounds, opacity) = w
                .ctx
                .data(|d| d.get_temp::<(Rect, f32)>(Id::unique(("local-copy-rect", 101i64, id))))
                .unwrap();
            assert!((opacity - 0.7).abs() < 0.001);
            assert!(bounds.contains_rect(after));
            assert!(
                (after.min - before.min).length() <= 1.0
                    && (after.size() - before.size()).length() <= 0.5,
                "{size:?} {id} {before:?}->{after:?}"
            );
            assert!(w.d.viewport.contains_copy(101, None, id));
            assert!(w.d.histories[&101].get(id).is_none());
            w.click(after.center());
            assert!(matches!(w.d.sheet,Sheet::Copies(Some(101),Some(i)) if i==id));
            assert_eq!(w.d.draft.text, "Вечер на озере");
            assert!(w.d.selected.is_empty());
            w.key(Key::Escape, Mods::NONE);
        }
        let n = w.d.pending.len();
        w.d.viewport.request_copy(101, None, 539);
        w.frame(vec![]);
        assert_eq!(w.d.viewport.copy_focus(), Some(539));
        assert_eq!(w.d.pending.len(), n);
    }
}

#[test]
fn discarded_middle_album_member_is_not_painted_or_opened_from_a_stale_group() {
    let mut w = album_window(vec2(1012., 986.), false);
    replace_album(&mut w);
    for id in [537, 538, 539] {
        assert!(!media(&mut w, id).unwrap().1);
    }
    w.d.discard_copies(copies::Removal::One(101, 538));
    w.frame(vec![]);
    assert!(media(&mut w, 538).is_none());
    assert!(!w.d.viewport.contains_copy(101, None, 538));
    let a = media(&mut w, 537).unwrap().0;
    let b = media(&mut w, 539).unwrap().0;
    assert!(a.bottom() < b.top());
    w.click(b.center());
    assert!(matches!(w.d.sheet, Sheet::Copies(Some(101), Some(539))));
}

#[test]
fn large_batch_with_repeated_and_out_of_order_ids_does_not_fragment_the_album() {
    let mut w = album_window(vec2(974., 808.), true);
    w.d.demo_deletion = None;
    let mut ids: Vec<_> = (900..2990).rev().collect();
    ids.extend([539, 537, 539, 538, 537, 538]);
    w.d.event(Wire::Deleted(Some(101), ids), &w.ctx, &w.p);
    for _ in 0..4 {
        w.frame(vec![]);
    }
    assert_eq!(w.d.local.copies.iter().count(), 3);
    let rects = [537i32, 538, 539].map(|id| {
        w.ctx
            .data(|d| d.get_temp::<(Rect, f32)>(Id::unique(("local-copy-rect", 101i64, id))))
            .unwrap()
    });
    assert_eq!(rects[0], rects[1]);
    assert_eq!(rects[1], rects[2]);
    assert_eq!(w.d.draft.text, "Вечер на озере");
}

fn displayed(w: &Window) -> (usize, bool) {
    w.ctx
        .data(|s| s.get_temp::<(usize, bool)>(Id::unique("copy-filter-count")))
        .unwrap()
}
fn choose_type(w: &mut Window, title: &str) {
    let button = w
        .ctx
        .data(|s| s.get_temp::<Rect>(Id::unique("copy-filter")))
        .unwrap();
    w.click(button.center());
    for _ in 0..3 {
        w.frame(vec![]);
    }
    let row = w
        .ctx
        .data(|s| s.get_temp::<Rect>(Id::unique(("copy-filter-choice", title))))
        .unwrap();
    w.click(row.center());
    w.frame(vec![]);
    assert!(!Popup::is_any_open(&w.ctx));
}
#[test]
fn filter_media_by_kind_search_and_return_never_offers_a_bulk_erase() {
    for size in [vec2(1090., 820.), vec2(365., 610.)] {
        let mut w = demo(true);
        w.size = size;
        w.d.sheet = Sheet::Copies(Some(101), None);
        for _ in 0..4 {
            w.frame(vec![]);
        }
        assert_eq!(displayed(&w), (2, true));
        choose_type(&mut w, "Фотографии");
        assert_eq!(displayed(&w), (1, false));
        w.key(Key::Enter, Mods::NONE);
        assert!(matches!(w.d.sheet, Sheet::Copies(Some(101), Some(537))));
        w.key(Key::Escape, Mods::NONE);
        assert_eq!(displayed(&w), (1, false));
        w.key(Key::F, Mods::COMMAND | Mods::CTRL);
        w.frame(vec![E::Text("голосовое".into())]);
        w.frame(vec![]);
        assert_eq!(displayed(&w), (0, false));
        w.key(Key::Escape, Mods::NONE);
        assert_eq!(displayed(&w), (1, false));
        w.key(Key::Escape, Mods::NONE);
        assert_eq!(displayed(&w), (2, true));
        choose_type(&mut w, "Голосовые");
        assert_eq!(displayed(&w), (1, false));
        let chip = w
            .ctx
            .data(|s| s.get_temp::<Rect>(Id::unique("copy-filter-clear")))
            .unwrap();
        w.click(chip.center());
        assert_eq!(displayed(&w), (2, true));
        assert_eq!(w.d.draft.text, "Не отправлять");
        assert_eq!(w.d.local.copies.iter().count(), 2);
    }
}
#[test]
fn filter_media_list_does_not_reveal_excluded_attachments() {
    let mut w = demo(true);
    w.d.local.hidden.insert((101, 537));
    w.d.sheet = Sheet::Copies(Some(101), None);
    for _ in 0..4 {
        w.frame(vec![]);
    }
    assert_eq!(displayed(&w).0, 1);
    choose_type(&mut w, "Голосовые");
    assert!(
        w.ctx
            .data(|s| s.get_temp::<Rect>(Id::unique(("copy-filter-choice", "Фотографии"))))
            .is_none()
    );
    w.d.chats.get_mut(&101).unwrap().protected = true;
    w.frame(vec![]);
    assert_eq!(displayed(&w), (0, false));
    w.key(Key::Enter, Mods::NONE);
    assert!(matches!(w.d.sheet, Sheet::Copies(Some(101), None)));
}

fn pages(width: f32) -> Window {
    let mut w = Window::new();
    w.size = vec2(width, 620.);
    w.d.initial_scene(
        &Options {
            demo: true,
            isolated: true,
            scene: "deleted-filter".into(),
            ..Default::default()
        },
        &mut w.p,
    );
    w.d.draft.text = "Перед встречей".into();
    for _ in 0..4 {
        w.frame(vec![]);
    }
    assert_eq!(displayed(&w), (4, false));
    w
}
fn card(w: &Window) -> MsgId {
    let Sheet::Copies(Some(101), Some(id)) = w.d.sheet else {
        panic!("expected opened copy")
    };
    id
}
fn page(w: &Window) -> (usize, usize) {
    w.ctx
        .data(|s| s.get_temp::<(usize, usize)>(Id::unique("copy-page")))
        .unwrap()
}

#[test]
fn copy_pages_follow_the_filtered_rows_and_return_to_the_same_id() {
    for width in [1110., 359.] {
        let mut w = pages(width);
        w.key(Key::Enter, Mods::NONE);
        assert_eq!(card(&w), 539);
        assert_eq!(page(&w), (0, 4));
        w.key(Key::ArrowLeft, Mods::NONE);
        assert_eq!(card(&w), 539);
        w.key(Key::ArrowRight, Mods::NONE);
        assert_eq!(card(&w), 537);
        assert_eq!(page(&w), (1, 4));
        w.key(Key::ArrowRight, Mods::CTRL | Mods::COMMAND);
        assert_eq!(card(&w), 537);
        let point = w
            .ctx
            .data(|s| s.get_temp::<Pos2>(Id::unique(("copy-neighbor", 101i64, 534i32))))
            .unwrap();
        w.click(point);
        assert_eq!(card(&w), 534);
        w.key(Key::ArrowRight, Mods::NONE);
        assert_eq!(card(&w), 531);
        w.key(Key::ArrowRight, Mods::NONE);
        assert_eq!(card(&w), 531);
        w.key(Key::Escape, Mods::NONE);
        assert_eq!(displayed(&w), (4, false));
        assert_eq!(w.d.copy_browser.keyboard_row().0, Some((101, 531)));
        w.key(Key::Enter, Mods::NONE);
        assert_eq!(card(&w), 531);
        assert_eq!(w.d.draft.text, "Перед встречей");
    }
}
#[test]
fn copy_pages_recheck_visibility_and_scope_on_each_arrow() {
    let mut w = pages(960.);
    w.key(Key::Enter, Mods::NONE);
    assert_eq!(page(&w), (0, 4));
    w.d.local.hidden.insert((101, 537));
    w.key(Key::ArrowRight, Mods::NONE);
    assert_eq!(card(&w), 534);
    assert_eq!(page(&w), (1, 3));
    w.d.chats.get_mut(&101).unwrap().protected = true;
    w.key(Key::ArrowRight, Mods::NONE);
    assert_eq!(card(&w), 534);
}
#[test]
fn copy_pages_from_timeline_keep_esc_and_do_not_send_text() {
    let mut w = demo(true);
    let area = media(&mut w, 537).unwrap().0;
    w.click(area.center());
    assert_eq!(card(&w), 537);
    let key = if page(&w).0 == 0 {
        Key::ArrowRight
    } else {
        Key::ArrowLeft
    };
    w.key(key, Mods::NONE);
    assert_eq!(card(&w), 539);
    w.key(Key::Escape, Mods::NONE);
    assert!(!w.d.sheet.open());
    assert_eq!(w.d.draft.text, "Не отправлять");
}

#[test]
fn copy_pages_do_not_cross_forum_topics_when_opened_from_chat_or_a_topic_list() {
    for from_list in [false, true] {
        let mut w = copy_window();
        if from_list {
            w.key(Key::Enter, Mods::NONE);
        } else {
            w.key(Key::Escape, Mods::NONE);
            w.d.sheet = Sheet::Copies(Some(-201), Some(842));
            w.frame(vec![]);
        }
        assert!(matches!(w.d.sheet, Sheet::Copies(Some(-201), Some(842))));
        let before = w.d.threads.current.as_ref().unwrap().top;
        for (index, expected) in [(1, 823), (2, 815), (2, 815)] {
            w.key(Key::ArrowRight, Mods::NONE);
            assert!(matches!(w.d.sheet,Sheet::Copies(Some(-201),Some(id)) if id==expected));
            assert_eq!(page(&w), (index, 3));
            assert_eq!(w.d.threads.current.as_ref().unwrap().top, before);
        }
    }
}
#[test]
fn a_query_is_preserved_inside_filtered_pages_and_a_new_deletion_does_not_shift_selection() {
    let mut w = pages(920.);
    w.key(Key::F, Mods::COMMAND | Mods::CTRL);
    w.frame(vec![E::Text("ве".into())]);
    w.frame(vec![]);
    assert_eq!(displayed(&w), (2, false));
    w.key(Key::Enter, Mods::NONE);
    assert_eq!(card(&w), 537);
    let mut newer = (**w.d.local.copies.iter().find(|v| v.id == 537).unwrap()).clone();
    newer.id = 918;
    newer.body = "Вечерние облака".into();
    assert!(w.d.local.copies.record(newer));
    w.frame(vec![]);
    assert_eq!(card(&w), 537);
    assert_eq!(page(&w), (1, 3));
    w.key(Key::ArrowRight, Mods::NONE);
    assert_eq!(card(&w), 534);
    w.key(Key::Escape, Mods::NONE);
    assert_eq!(displayed(&w), (3, false));
    assert_eq!(w.d.copy_browser.selection().1, "ве");
    assert_eq!(w.d.copy_browser.keyboard_row().0, Some((101, 534)));
}
#[test]
fn all_attachment_filters_are_exclusive_except_for_the_all_media_and_text_options() {
    let mut w = pages(1020.);
    choose_type(&mut w, "Все сообщения");
    assert_eq!(displayed(&w), (9, true));
    for (label, n) in [
        ("Все вложения", 8),
        ("Только текст", 1),
        ("Видео", 1),
        ("GIF", 1),
        ("Файлы", 1),
    ] {
        choose_type(&mut w, label);
        assert_eq!(displayed(&w), (n, false), "{label}");
    }
    let at = w
        .ctx
        .data(|s| s.get_temp::<Rect>(Id::unique("copy-filter")))
        .unwrap();
    w.click(at.center());
    assert!(Popup::is_any_open(&w.ctx));
    w.key(Key::Escape, Mods::NONE);
    assert!(!Popup::is_any_open(&w.ctx));
    assert_eq!(displayed(&w), (1, false));
    assert!(matches!(w.d.sheet, Sheet::Copies(Some(101), None)));
}

#[test]
fn staggered_album_keeps_exact_click_targets_and_current_opacity() {
    for ids in [[537, 538, 539], [539, 538, 537], [538, 539, 537]] {
        let mut w = album_window(vec2(1020., 940.), true);
        w.d.demo_deletion = None;
        w.p.deleted_opacity = 58;
        let original = ids.map(|id| {
            w.ctx
                .data(|d| d.get_temp::<Rect>(Id::unique(("live-tile", 101i64, id))))
                .unwrap()
        });
        for id in ids {
            w.d.event(Wire::Deleted(Some(101), vec![id]), &w.ctx, &w.p);
            for _ in 0..3 {
                w.frame(vec![]);
            }
        }
        assert_eq!(w.d.local.copies.iter().count(), 3);
        for (id, before) in ids.into_iter().zip(original) {
            let (after, preview) = media(&mut w, id).unwrap();
            assert!(preview);
            let (_, opacity) = w
                .ctx
                .data(|d| d.get_temp::<(Rect, f32)>(Id::unique(("local-copy-rect", 101i64, id))))
                .unwrap();
            assert!((opacity - 0.58).abs() < 0.001);
            assert!((before.size() - after.size()).length() < 1.);
            w.click(after.center());
            assert!(matches!(w.d.sheet,Sheet::Copies(Some(101),Some(item)) if item==id));
            w.key(Key::Escape, Mods::NONE);
        }
        assert_eq!(w.d.draft.text, "Вечер на озере");
    }
}
