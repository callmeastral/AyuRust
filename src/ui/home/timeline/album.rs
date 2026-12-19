use super::*;

pub(super) const LIMIT: usize = 10;
pub(super) type Members<'a> = arrayvec::ArrayVec<&'a Message, LIMIT>;
const GAP: f32 = 3.;

#[derive(PartialEq, Eq, Debug)]
pub(super) struct Album {
    ids: Box<[MsgId]>,
    lead: usize,
}

impl Album {
    pub(super) fn from_index(
        h: &History,
        first: usize,
        chat: &Chat,
        local: &Local,
        prefs: &Prefs,
    ) -> Option<Self> {
        Self::before_copy(h, first, chat, local, prefs, None)
    }
    pub(super) fn before_copy(
        h: &History,
        first: usize,
        chat: &Chat,
        local: &Local,
        prefs: &Prefs,
        stop: Option<MsgId>,
    ) -> Option<Self> {
        let rest: Members<'_> = h
            .range(first, LIMIT)
            .take_while(|v| stop.is_none_or(|id| v.id < id))
            .collect();
        Self::read(&rest, chat, local, prefs)
    }
    pub(super) fn read(
        rest: &[&Message],
        chat: &Chat,
        local: &Local,
        prefs: &Prefs,
    ) -> Option<Self> {
        let first = rest.first()?;
        let key = first.meta.album?;
        let visual = |v: &Message| {
            matches!(v.media.kind, MediaKind::Photo | MediaKind::Video)
                && v.id > 0
                && v.meta.pending.is_none()
                && !v.service
                && v.meta.buttons.is_none()
                && !v.media.expiring
        };
        if !visual(first) || !local.accepts(first, chat.kind, prefs) {
            return None;
        }
        let mut caption = (!first.text.is_empty()).then_some(0);
        let mut size = 1;
        for (i, item) in rest.iter().take(LIMIT).enumerate().skip(1) {
            if item.meta.album != Some(key)
                || item.sender != first.sender
                || item.chat != first.chat
                || item.outgoing != first.outgoing
                || !visual(item)
                || item.thread != first.thread
                || item.forward != first.forward
                || item.reply.is_some() && item.reply != first.reply
                || item.meta.reply_extra.is_some()
                    && item.meta.reply_extra != first.meta.reply_extra
                || item.protected != first.protected
                || !local.accepts(item, chat.kind, prefs)
            {
                break;
            }
            // Do not lose individual captions when clients send several.
            if !item.text.is_empty() {
                if caption.is_some() {
                    break;
                }
                caption = Some(i);
            }
            size += 1;
        }
        if size < 2 {
            return None;
        }
        Some(Self {
            ids: rest[..size].iter().map(|v| v.id).collect(),
            lead: caption.unwrap_or(0),
        })
    }
    pub(super) fn len(&self) -> usize {
        self.ids.len()
    }
    pub(super) fn contains(&self, id: MsgId) -> bool {
        self.ids.contains(&id)
    }
    pub(super) fn lead(&self) -> usize {
        self.lead
    }
}

/// Remember the visible order once, before the first deletion changes the
/// live layout. A later update may remove the remaining tiles individually
/// and in a different order. Never save a grouped_id or a link to a file.
pub(in crate::ui::home) fn removed_tile_order(
    history: &History,
    id: MsgId,
    chat: &Chat,
    local: &Local,
    prefs: &Prefs,
) -> Option<Arc<[MsgId]>> {
    let h = history.visible();
    let index = h.position(id)?;
    let msg = &h[index];
    let key = msg.meta.album?;
    let eligible = |v: &Message| {
        v.meta.album == Some(key)
            && !v.outgoing
            && CopyText::eligible(v, chat)
            && local.accepts(v, chat.kind, prefs)
    };
    if !eligible(msg) {
        return None;
    }
    if let Some(order) = local.copies.iter().rev().find_map(|entry| {
        let order = entry.tile_order.as_ref()?;
        (entry.chat == chat.id
            && entry.sender == msg.sender
            && order.contains(&id)
            && entry.visible(chat, local, prefs))
        .then(|| Arc::clone(order))
    }) {
        return Some(order);
    }

    let mut first = index;
    while first > 0 && index - first + 1 < LIMIT && eligible(&h[first - 1]) {
        first -= 1;
    }
    let rest: Members<'_> = h.range(first, LIMIT).take_while(|v| eligible(v)).collect();
    // Use the ordinary album rules, including individual captions, sender,
    // reply, topic and protected or ephemeral media boundaries.
    let mut at = 0;
    while at <= index - first {
        if let Some(album) = Album::read(&rest[at..], chat, local, prefs) {
            if album.contains(id) {
                return Some(Arc::from(album.ids));
            }
            at += album.len();
        } else {
            at += 1;
        }
    }
    None
}

#[derive(Debug)]
pub(super) struct Grid {
    pub(super) height: f32,
    pub(super) cells: Box<[Rect]>,
}

impl Grid {
    pub(super) fn layout(messages: &[&Message], width: f32) -> Self {
        Self::from_aspects(messages.iter().map(|m| m.media.aspect()), width)
    }
    pub(super) fn from_aspects(aspects: impl Iterator<Item = Option<f32>>, width: f32) -> Self {
        let ratios: arrayvec::ArrayVec<f32, LIMIT> = aspects
            .map(|aspect| {
                aspect
                    .filter(|v| v.is_finite())
                    .unwrap_or(1.32)
                    .clamp(0.75, 1.95)
            })
            .collect();
        let n = ratios.len();
        debug_assert!((2..=LIMIT).contains(&n));
        let mut cells = Vec::with_capacity(n);
        let mut y = 0.;
        // Partition rows by their natural aspect ratios. Limit the total
        // height to keep the caption and controls within reach on laptops.
        let partitions: &[&[usize]] = match n {
            2 => &[&[2], &[1, 1]],
            3 => &[&[1, 2], &[2, 1], &[3]],
            4 => &[&[2, 2], &[1, 3], &[3, 1]],
            5 => &[&[2, 3], &[3, 2], &[1, 2, 2]],
            6 => &[&[3, 3], &[2, 2, 2]],
            7 => &[&[2, 2, 3], &[2, 3, 2], &[3, 2, 2]],
            8 => &[&[2, 3, 3], &[3, 3, 2], &[3, 2, 3]],
            9 => &[&[3, 3, 3]],
            _ => &[&[2, 2, 3, 3], &[3, 3, 2, 2], &[2, 3, 3, 2], &[3, 4, 3]],
        };
        let row_height =
            |row: &[f32]| (width - GAP * (row.len() - 1) as f32) / row.iter().sum::<f32>();
        let target = match n {
            2 => 0.68,
            3 => 0.83,
            4 => 0.89,
            5..=7 => 0.95,
            _ => 1.06,
        };
        let score = |rows: &[usize]| {
            let mut start = 0;
            let mut h = 0.;
            let mut penalty = 0.;
            for &k in rows {
                let row = &ratios[start..start + k];
                let natural = row_height(row) / width;
                h += natural;
                penalty += (natural - 0.22).min(0.).abs() * 2. + (natural - 0.68).max(0.);
                start += k;
            }
            (h - target).abs() + penalty
        };
        let rows = *partitions
            .iter()
            .min_by(|a, b| score(a).total_cmp(&score(b)))
            .unwrap();
        let mut offset = 0;
        for &count in rows {
            let row = &ratios[offset..offset + count];
            let natural = row_height(row);
            let h = natural
                .clamp(width * 0.21, width * 1.13 / rows.len() as f32)
                .round();
            let mut x = 0.;
            for (col, &ratio) in row.iter().enumerate() {
                let end = if col + 1 == count {
                    width
                } else {
                    (x + ratio * natural).round()
                };
                cells.push(xy(x, y, end - x, h));
                x = end + GAP;
            }
            offset += count;
            y += h + GAP;
        }
        Self {
            height: y - GAP,
            cells: cells.into_boxed_slice(),
        }
    }
}

impl Style<'_> {
    pub(super) fn tiles(
        &self,
        ui: &mut Ui,
        p: &Painter,
        images: &mut Pictures,
        rect: Rect,
        grid: &Grid,
        row: &mut RowContent<'_>,
    ) -> Option<Action> {
        let RowContent {
            items,
            selected,
            revisions,
            view,
        } = row;
        let t = self.t;
        let mut action = None;
        for (m, area) in items.iter().zip(&grid.cells) {
            let tile = area.translate(rect.min.to_vec2());
            #[cfg(test)]
            ui.ctx()
                .data_mut(|d| d.insert_temp(Id::unique(("live-tile", m.chat, m.id)), tile));
            if !p.clip_rect().intersects(tile) {
                continue;
            }
            let id = m.id;
            let choose = selected.contains(&id);
            let hidden = m.media.spoiler && !view.revealed.contains(&id);
            let response = hit(ui, ("tile", m.chat, id), tile);
            view.peek.offer(&response, m, tile);
            p.rect_filled(tile, 6, alpha(t.rail, 100));
            if hidden {
                let c = tile.center();
                icon(
                    p,
                    Icon::EyeOff,
                    c - vec2(0., if tile.height() > 72. { 10. } else { 0. }),
                    21.,
                    t.soft,
                );
                if tile.height() > 72. && tile.width() > 74. {
                    text(
                        p,
                        c + vec2(0., 14.),
                        Align2::CENTER_CENTER,
                        "Спойлер",
                        normal(12.),
                        t.dim,
                    );
                }
            } else {
                let clip = images.clips.get(p, tile, m);
                let playing = clip.is_some();
                if let Some(image) = clip
                    .or_else(|| images.get(ImageKey::Preview(m.chat, id), self.prefs.auto_photos))
                {
                    pictures::picture(p, tile, &image, 6, true);
                } else {
                    icon(
                        p,
                        Icon::Image,
                        tile.center(),
                        tile.width().min(tile.height()).min(28.),
                        t.dim,
                    );
                }
                if m.media.kind == MediaKind::Video {
                    let radius = (tile.height().min(tile.width()) * 0.27).min(21.);
                    if playing {
                        let mid = tile.left_top() + vec2(17., 17.);
                        p.circle_filled(mid, 11., alpha(Color32::BLACK, 136));
                        icon(p, Icon::Mute, mid, 13., Color32::WHITE);
                    } else {
                        p.circle_filled(tile.center(), radius, alpha(Color32::BLACK, 136));
                        icon(p, Icon::Play, tile.center(), radius, Color32::WHITE);
                    }
                    if tile.width() > 78.
                        && tile.height() > 77.
                        && let Some(s) = m.media.seconds
                    {
                        let tag = centered(tile.left_bottom() + vec2(32., -17.), 53., 23.);
                        p.rect_filled(tag, 8, alpha(Color32::BLACK, 145));
                        text(
                            p,
                            tag.center(),
                            Align2::CENTER_CENTER,
                            format!("{}:{:02}", s / 60, s % 60),
                            normal(12.),
                            Color32::WHITE,
                        );
                    }
                }
            }
            if !m.reactions.is_empty()
                && !hidden
                && self.prefs.show_reactions[self.chat.kind.reaction_slot()]
                && tile.width() > 88.
                && tile.height() > 68.
                && m.text.is_empty()
            {
                let top = &m.reactions[0];
                let label = format!("{} {}", top.key.label(), top.count);
                let tag = centered(tile.right_bottom() - vec2(35., 17.), 60., 23.);
                p.rect_filled(tag, 9, alpha(Color32::BLACK, 148));
                line(
                    p,
                    tag.left_center() + vec2(7., 0.),
                    tag.width() - 11.,
                    label,
                    normal(12.),
                    Color32::WHITE,
                );
            }
            if choose {
                p.rect_filled(tile, 6, alpha(t.action, 61));
                let c = tile.right_top() + vec2(-16., 16.);
                p.circle_filled(c, 10., t.action);
                icon(p, Icon::Check, c, 13., Color32::WHITE);
                p.rect_stroke(tile, 6, Stroke::new(2., t.accent), StrokeKind::Inside);
            } else if response.hovered() {
                p.rect_filled(tile, 6, alpha(Color32::WHITE, 17));
            }
            if response.clicked() {
                action = Some(
                    if choose || !selected.is_empty() || ui.input(|i| i.modifiers.command) {
                        Action::Select(id)
                    } else if hidden {
                        Action::Reveal(id)
                    } else if m.media.kind == MediaKind::Video {
                        Action::Movie(id)
                    } else {
                        Action::Photo(id)
                    },
                );
            }
            response.context_menu(|ui| {
                let label = if items.iter().all(|v| selected.contains(&v.id)) {
                    "Снять выделение альбома"
                } else {
                    "Выбрать весь альбом"
                };
                if menu_item(ui, Icon::DoubleCheck, label, false) {
                    action = Some(Action::SelectGroup(items.iter().map(|v| v.id).collect()));
                }
                if let Some(a) = interactions::context_menu(
                    ui, m, self.chat, self.prefs, choose, false, revisions,
                ) {
                    action = Some(a);
                }
            });
        }
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(i: i32) -> Message {
        Message {
            chat: 42,
            id: i,
            meta: crate::model::MessageFields {
                album: Some(123),
                ..Default::default()
            }
            .into(),
            sender: 7,
            media: Media {
                kind: MediaKind::Photo,
                resolution: [1600, 900],
                ..Default::default()
            }
            .into(),
            ..Default::default()
        }
    }
    #[test]
    fn grid_covers_all_items_without_overlapping_or_spilling() {
        for count in 2..=10 {
            for width in [96., 141., 321.5, 420.] {
                let mut messages: Vec<_> = (1..=count).map(sample).collect();
                for round in 0..5 {
                    for (i, v) in messages.iter_mut().enumerate() {
                        v.media.resolution = match (round + i) % 5 {
                            0 => [1080, 1920],
                            1 => [0, 0],
                            2 => [100, 100],
                            3 => [u16::MAX, 2],
                            _ => [100, 2],
                        };
                    }
                    let g = Grid::layout(&messages.iter().collect::<Vec<_>>(), width);
                    assert_eq!(g.cells.len(), messages.len());
                    assert!(g.height < 1.32 * width);
                    for (i, cell) in g.cells.iter().enumerate() {
                        assert!(
                            cell.is_positive()
                                && cell.is_finite()
                                && cell.left() >= 0.
                                && cell.right() <= width
                                && cell.bottom() <= g.height
                        );
                        assert!(g.cells[..i].iter().all(|prev| !cell.intersects(*prev)));
                    }
                }
            }
        }
    }

    #[test]
    fn same_album_id_cannot_merge_across_hidden_messages_or_other_authors() {
        let mut items: Vec<_> = (1..=7).map(sample).collect();
        items[1].text = "Вторая фотография".into();
        let mut local = Local::default();
        let c = Chat {
            id: 42,
            ..Default::default()
        };
        let p = Prefs::default();
        let read = |items: &[Message], local: &Local| {
            Album::read(&items.iter().collect::<Vec<_>>(), &c, local, &p).unwrap()
        };
        assert_eq!(read(&items, &local).lead(), 1);
        local.hidden.insert((42, 3));
        assert_eq!(read(&items, &local).len(), 2);
        local.hidden.clear();
        items[4].sender = 99;
        assert_eq!(read(&items, &local).len(), 4);
        items[3].text = "Ещё одна подпись".into();
        assert_eq!(read(&items, &local).len(), 3);
    }
    #[test]
    fn paged_albums_append_delete_edit_and_jump_match_a_rebuilt_index() {
        let c = Chat {
            id: 42,
            ..Default::default()
        };
        let local = Local::default();
        let p = Prefs::default();
        let mut history = History::default();
        let mut v = Viewport::default();
        let sync = |v: &mut Viewport, h: &History| {
            v.sync(h, &c, &local, &p, 550., 330.);
            let mut fresh = Viewport::default();
            fresh.sync(h, &c, &local, &p, 550., 330.);
            assert_eq!(v.ids, fresh.ids);
            assert_eq!(v.indices, fresh.indices);
            assert_eq!(v.albums, fresh.albums);
            for m in h.iter() {
                let row = v.find(m.id).unwrap();
                assert!(v.row(h, row).1.iter().any(|item| item.id == m.id));
            }
        };
        for id in 1..=10 {
            history.upsert(sample(id));
            sync(&mut v, &history);
        }
        assert_eq!(v.ids, vec![1]);
        assert_eq!(v.find(7), Some(0));
        history.remove(&[4, 9]);
        sync(&mut v, &history);
        assert_eq!(v.find(4), None);
        history.update(7, |m| m.text = "Подпись".into());
        sync(&mut v, &history);
        assert_eq!(v.row(&history, 0).0, 5);
        history.update(3, |m| m.media.kind = MediaKind::File);
        sync(&mut v, &history);
        assert_eq!(v.ids, vec![1, 3, 5]);
        history.update(3, |m| m.media.kind = MediaKind::Photo);
        sync(&mut v, &history);
        history.remove(&[1, 2, 10]);
        sync(&mut v, &history);
        history.upsert(Message {
            id: 13,
            chat: 42,
            ..Default::default()
        });
        sync(&mut v, &history);
        history.upsert(sample(12));
        sync(&mut v, &history);
        history.remove(&[12]);
        sync(&mut v, &history);
    }
}

#[test]
fn sparse_album_updates_are_equivalent_to_reindexing() {
    let mut h = History::default();
    let make = |id| Message {
        id,
        chat: 88,
        sender: 9,
        meta: crate::model::MessageFields {
            album: Some(i64::from(id / 7)),
            ..Default::default()
        }
        .into(),
        media: Media {
            kind: MediaKind::Photo,
            ..Default::default()
        }
        .into(),
        ..Default::default()
    };
    h.page((1..=210).map(make).collect(), true, 0);
    let chat = Chat {
        id: 88,
        ..Default::default()
    };
    let prefs = Prefs::default();
    let local = Local::default();
    let mut current = Viewport::default();
    let mut rng = 0xFEEDu32;
    let mut random = |n| {
        rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
        (rng >> 6) % n
    };
    for step in 1..600 {
        let mut fresh = Viewport::default();
        let sync = |v: &mut Viewport| v.sync(&h, &chat, &local, &prefs, 433., 690.);
        sync(&mut current);
        sync(&mut fresh);
        assert_eq!(current.ids, fresh.ids, "step {step}");
        assert_eq!(current.albums, fresh.albums, "step {step}");
        for _ in 0..random(4) + 1 {
            let id = (random(210) + 1) as i32;
            match random(10) {
                0 => h.remove(&[id]),
                1 => {
                    h.upsert(make(210 + step));
                }
                2 => h.update(id, |m| m.sender = if m.sender == 9 { 10 } else { 9 }),
                3 => h.update(id, |m| {
                    m.meta.album = if m.meta.album.is_some() {
                        None
                    } else {
                        Some(i64::from(id / 7))
                    }
                }),
                4 => h.update(id, |m| {
                    m.media.kind = if m.media.kind == MediaKind::Photo {
                        MediaKind::File
                    } else {
                        MediaKind::Photo
                    }
                }),
                5 => h.update(id, |m| m.media.expiring = !m.media.expiring),
                _ => h.update(id, |m| {
                    m.text = if m.text.is_empty() {
                        "caption".into()
                    } else {
                        String::new()
                    }
                }),
            }
        }
    }
}

#[test]
fn albums_crossing_each_page_break_match_an_initial_bulk_load() {
    let local = Local::default();
    let p = Prefs::default();
    let chat = Chat {
        id: 10,
        kind: Kind::Group,
        ..Default::default()
    };
    let build = |id: i32| Message {
        chat: 10,
        id,
        meta: crate::model::MessageFields {
            album: Some(i64::from(id / 9)),
            ..Default::default()
        }
        .into(),
        sender: 14,
        media: Media {
            kind: MediaKind::Photo,
            ..Default::default()
        }
        .into(),
        text: if id % 13 == 3 || id % 17 == 0 {
            "Отдельная подпись".to_owned()
        } else {
            String::new()
        },
        ..Default::default()
    };
    for page_len in 1..24 {
        let mut h = History::default();
        let mut v = Viewport::default();
        let mut high = 191;
        while high > 1 {
            let low = (high - page_len).max(1);
            h.page((low..high).map(build).collect(), false, 0);
            if high % 11 == 0 {
                h.remove(&[low + 2]);
            }
            v.sync(&h, &chat, &local, &p, 400., 700.);
            let mut reference = Viewport::default();
            reference.sync(&h, &chat, &local, &p, 400., 700.);
            assert_eq!(v.ids, reference.ids, "page size {page_len}, cursor {low}");
            assert_eq!(v.albums, reference.albums);
            assert_eq!(v.rows.len(), v.ids.len());
            high = low;
        }
    }
}
