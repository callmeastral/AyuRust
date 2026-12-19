use super::*;

fn tile(w: &Window, i: usize) -> Rect {
    let item = &w.d.stickers.data.items[i];
    w.ctx
        .data(|d| d.get_temp::<Rect>(Id::unique(("quick-media-tile", item.key(), i))))
        .unwrap()
}

#[test]
fn changing_poster_aspect_does_not_move_targets_or_send_the_adjacent_gif() {
    for selected in 0..3 {
        let mut w = picker_window();
        let previous = w.d.histories[&101].len();
        w.click(pos2(280., 114.));
        for (i, size) in [[100, 190], [200, 200], [320, 180]].into_iter().enumerate() {
            w.d.stickers.data.items[i].resolution = size;
        }
        w.frame(vec![]);
        let r = [tile(&w, 0), tile(&w, 1), tile(&w, 2)];
        assert!(r[0].width() < r[1].width() && r[1].width() < r[2].width());
        let id = w.d.stickers.data.items[selected].id;
        w.d.images.local(
            &w.ctx,
            ImageKey::Sticker(id),
            pictures::landscape_at(2, 72, 136),
        );
        w.frame(vec![]);
        assert_eq!(r, [tile(&w, 0), tile(&w, 1), tile(&w, 2)]);
        w.click(r[selected].center());
        w.frame(vec![]);
        let history = &w.d.histories[&101];
        assert_eq!(history.len(), previous + 1);
        assert_eq!(history.last_remote().unwrap().media.object_id, id);
    }
}
