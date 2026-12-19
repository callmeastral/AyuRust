use super::*;
use crate::model::MessageFields;
fn chat() -> Chat {
    Chat {
        id: 101,
        ..Default::default()
    }
}
fn photo(i: MsgId) -> Message {
    Message {
        chat: 101,
        sender: 17,
        id: i,
        time: 50_000,
        media: Media {
            kind: if i % 3 == 0 {
                MediaKind::Video
            } else {
                MediaKind::Photo
            },
            resolution: [480, 320],
            ..Default::default()
        }
        .into(),
        meta: MessageFields {
            album: Some(90),
            ..Default::default()
        }
        .into(),
        ..Default::default()
    }
}
fn save_batch(h: &History, l: &mut Local, ids: &[i32]) {
    for &id in ids.iter().rev() {
        let Some(mut entry) = CopyText::capture(h.get(id).unwrap(), &chat(), 55_000, true) else {
            continue;
        };
        entry.tile_order = album::removed_tile_order(h, id, &chat(), l, &Prefs::default());
        assert!(l.copies.record(entry));
    }
}
fn sync(v: &mut Viewport, h: &History, l: &Local) {
    v.sync(h, &chat(), l, &Prefs::default(), 385., 580.);
    assert_eq!(v.rows.len(), v.ids.len());
    assert_eq!(v.indices.len(), v.ids.len());
}
#[test]
fn every_deleted_subset_of_ten_tiles_keeps_order_click_targets_and_live_boundaries() {
    let ids: Vec<_> = (0..10).map(|i| 100 + 3 * i).collect();
    for mask in 1..1024 {
        let mut h = History::default();
        h.page(ids.iter().copied().map(photo).collect(), true, 0);
        let mut l = Local::default();
        l.copies.enabled = true;
        l.copies.media = true;
        let mut v = Viewport::default();
        sync(&mut v, &h, &l);
        assert_eq!(v.ids.len(), 1);
        let removed: Vec<_> = ids
            .iter()
            .enumerate()
            .filter(|(i, _)| mask & (1 << i) != 0)
            .map(|(_, &id)| id)
            .collect();
        save_batch(&h, &mut l, &removed);
        h.remove(&removed);
        sync(&mut v, &h, &l);
        let mut prev = None;
        let mut row = 0;
        for &id in &ids {
            let deleted = removed.contains(&id);
            if prev.is_some_and(|p| p != deleted) {
                row += 1;
            }
            assert_eq!(v.find(id), Some(row), "removed {mask:b} id {id}");
            assert_eq!(v.local_row(row), deleted);
            assert_eq!(v.contains_copy(101, None, id), deleted);
            assert_ne!(h.position(id).is_some(), deleted);
            prev = Some(deleted);
        }
        assert_eq!(v.ids.len(), row + 1);
        let mut fresh = Viewport::default();
        sync(&mut fresh, &h, &l);
        assert_eq!(v.ids, fresh.ids);
        assert_eq!(v.indices, fresh.indices);
    }
}

#[test]
fn missing_filtered_and_live_items_split_only_their_own_runs() {
    let mut h = History::default();
    h.page(
        [11, 13, 15, 17, 19, 21].into_iter().map(photo).collect(),
        true,
        0,
    );
    let mut l = Local::default();
    l.copies.enabled = true;
    l.copies.media = true;
    let batch = [11, 13, 15, 17, 19, 21];
    save_batch(&h, &mut l, &batch);
    h.remove(&batch);
    let mut v = Viewport::default();
    sync(&mut v, &h, &l);
    assert!(v.ids.iter().copied().eq([11]));
    l.hidden.insert((101, 15));
    v.invalidate();
    sync(&mut v, &h, &l);
    assert!(v.ids.iter().copied().eq([11, 17]));
    assert_eq!(v.find(15), None);
    assert_eq!(v.find(13), Some(0));
    assert_eq!(v.find(19), Some(1));
    assert!(l.copies.erase(Some(101), Some(19)));
    sync(&mut v, &h, &l);
    assert!(v.ids.iter().copied().eq([11, 17, 21]));
    let mut intervening = photo(12);
    intervening.meta = Default::default();
    h.upsert(intervening);
    sync(&mut v, &h, &l);
    assert!(v.ids.iter().copied().eq([11, 12, 13, 17, 21]));
    assert!(!v.local_row(v.find(12).unwrap()));
}

#[test]
fn no_join_across_ineligible_rows_author_changes_or_multiple_captions() {
    for scenario in 0..7 {
        let mut messages = vec![photo(81), photo(82), photo(83)];
        messages[0].text = "А".into();
        match scenario {
            0 => messages[1].sender += 1,
            1 => messages[1].text = "Б".into(),
            2 => messages[1].thread = Some(3),
            3 => messages[1].protected = true,
            4 => messages[1].meta = Default::default(),
            5 => messages[1].outgoing = true,
            _ => {
                messages[1].media = Media {
                    kind: MediaKind::Photo,
                    spoiler: true,
                    ..Default::default()
                }
                .into()
            }
        }
        let mut h = History::default();
        h.page(messages, true, 0);
        let mut l = Local::default();
        l.copies.enabled = true;
        l.copies.media = true;
        save_batch(&h, &mut l, &[81, 82, 83]);
        h.remove(&[81, 82, 83]);
        let mut v = Viewport::default();
        sync(&mut v, &h, &l);
        assert_ne!(v.find(81), v.find(83));
        assert!(!v.past.groups.contains_key(&81));
        if matches!(scenario, 3 | 5 | 6) {
            assert!(!v.contains_copy(101, None, 82))
        }
    }
}

#[test]
fn every_order_of_six_individual_deletions_preserves_only_the_unbroken_runs() {
    const IDS: [MsgId; 6] = [101, 104, 106, 113, 130, 191];
    // Enumerate all 6! deliveries, including removal of both ends first.
    for order in 0..720 {
        let mut v = Viewport::default();
        let mut h = History::default();
        h.page(IDS.into_iter().map(photo).collect(), true, 0);
        let mut l = Local::default();
        l.copies.enabled = true;
        l.copies.media = true;
        sync(&mut v, &h, &l);
        let mut left = IDS.to_vec();
        let mut rank = order;
        while !left.is_empty() {
            let next = rank % left.len();
            rank /= left.len();
            let id = left.remove(next);
            save_batch(&h, &mut l, &[id]);
            h.remove(&[id]);
            sync(&mut v, &h, &l);
            let mut prev = None;
            let mut row = 0;
            for item in IDS {
                let deleted = !left.contains(&item);
                if prev.is_some_and(|old| old != deleted) {
                    row += 1;
                }
                assert_eq!(
                    v.find(item),
                    Some(row),
                    "order {order}, after {id}, item {item}"
                );
                assert_eq!(v.contains_copy(101, None, item), deleted);
                assert_eq!(h.get(item).is_none(), deleted);
                prev = Some(deleted);
            }
            assert_eq!(v.ids.len(), row + 1);
        }
        let tiles = l.copies.iter().next().unwrap().tile_order.as_ref().unwrap();
        assert_eq!(tiles.as_ref(), &IDS);
        assert!(
            l.copies
                .iter()
                .all(|e| Arc::ptr_eq(tiles, e.tile_order.as_ref().unwrap()))
        );
        assert!(l.copies.erase(Some(101), Some(113)));
        sync(&mut v, &h, &l);
        assert!(v.ids.iter().copied().eq([101, 130]));
        assert!(v.find(113).is_none());
    }
}

#[test]
fn intervening_media_becoming_sensitive_is_never_joined_or_exposed() {
    let mut h = History::default();
    h.page((100..105).map(photo).collect(), true, 0);
    let mut l = Local::default();
    l.copies.enabled = true;
    l.copies.media = true;
    save_batch(&h, &mut l, &[104, 100]);
    h.remove(&[104, 100]);
    let mut m = photo(102);
    m.protected = true;
    h.upsert(m);
    save_batch(&h, &mut l, &[101, 102, 103]);
    h.remove(&[101, 102, 103]);
    let mut v = Viewport::default();
    sync(&mut v, &h, &l);
    assert!(v.ids.iter().copied().eq([100, 103]));
    assert!(v.find(102).is_none());
    assert_eq!(l.copies.iter().count(), 4);
}
