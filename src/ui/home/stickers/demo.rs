//! Original little paper-cut animals. Only used in the local, offline demo.
use super::*;

const COLORS: [u32; 8] = [
    0xfdba66, 0x9ed8fb, 0xdaa4ed, 0x81dfbd, 0xff929d, 0x86a5fb, 0xffda78, 0xcead8a,
];
const ALT: [&str; 8] = ["😊", "😴", "😍", "😮", "😋", "😎", "❤️", "😁"];

pub(in crate::ui::home) fn paint(p: &Painter, r: Rect, id: i64) {
    let size = r.width().min(r.height());
    if matches!(id, 23 | 24 | 4001 | 4009) {
        let ribbon = matches!(id, 23 | 4009);
        let key = Id::unique(("sample-poster", ribbon));
        let handle = p
            .ctx()
            .data_mut(|d| d.get_temp::<TextureHandle>(key))
            .or_else(|| {
                let bytes: &[u8] = if ribbon {
                    include_bytes!("../../../../assets/ribbon.png")
                } else {
                    include_bytes!("../../../../assets/orbit.png")
                };
                let img = image::load_from_memory(bytes).ok()?.to_rgba8();
                let handle = p.ctx().load_texture(
                    "sample-poster",
                    ColorImage::from_rgba_unmultiplied(
                        [img.width() as usize, img.height() as usize],
                        img.as_raw(),
                    ),
                    TextureOptions::LINEAR,
                );
                p.ctx().data_mut(|d| d.insert_temp(key, handle.clone()));
                Some(handle)
            });
        if let Some(handle) = handle {
            pictures::picture(p, centered(r.center(), size, size), &handle, 0, false);
        }
        return;
    }
    let z = size / 100.;
    let pt = |x: f32, y: f32| r.center() + vec2((x - 50.) * z, (y - 50.) * z);
    let index = id.saturating_sub(1).unsigned_abs() as usize;
    let color = rgb(COLORS[(index * 3 + index / 8) % COLORS.len()]);
    let ink = rgb(0x302443);
    let shade = mix(color, ink, 0.18);
    let cream = rgb(0xfff4de);
    let white = Color32::WHITE;
    let blush = rgb(0xff788e);
    let circ = |x, y, r, c| {
        p.circle_filled(pt(x, y), r * z, c);
    };
    let poly = |coords: &[(f32, f32)], c| {
        p.add(Shape::convex_polygon(
            coords.iter().map(|&(x, y)| pt(x, y)).collect(),
            c,
            Stroke::NONE,
        ));
    };
    let round = |x, y, w, h, rad: f32, c| {
        let area = Rect::from_center_size(pt(x, y), vec2(w * z, h * z));
        p.rect_filled(area, (rad * z).round() as u8, c);
    };
    let stroke = |a: Pos2, b: Pos2, w, c| {
        p.line_segment([a, b], Stroke::new(w * z, c));
        p.circle_filled(a, w * z * 0.5, c);
        p.circle_filled(b, w * z * 0.5, c);
    };
    let form = (index / 8) % 3;
    for (expand, fill) in [(4., white), (0., shade)] {
        for sign in [-1., 1.] {
            let x = 50. + sign * 22.;
            if form == 0 {
                poly(
                    &[
                        (x + sign * (7. + expand), 12. - expand),
                        (x + sign * (12. + expand), 49. + expand),
                        (x - sign * (18. + expand), 34.),
                    ],
                    fill,
                );
                circ(x + sign * 7., 12., expand + 2., fill);
            } else if form == 1 {
                circ(x + sign * 3., 27., 14. + expand, fill);
            } else {
                round(
                    x,
                    26.,
                    17. + expand * 2.,
                    39. + 2. * expand,
                    9. + expand,
                    fill,
                );
            }
        }
        round(
            50.,
            57.,
            77. + expand * 2.,
            63. + expand * 2.,
            26. + expand,
            fill,
        );
    }
    for sign in [-1., 1.] {
        let x = 50. + sign * 22.;
        if form == 0 {
            poly(
                &[
                    (x + sign * 6., 16.),
                    (x + sign * 10., 42.),
                    (x - sign * 11., 31.),
                ],
                color,
            );
            poly(
                &[
                    (x + sign * 5., 21.),
                    (x + sign * 7., 37.),
                    (x - sign * 6., 31.),
                ],
                blush,
            );
        } else if form == 1 {
            circ(x + sign * 3., 26., 12., color);
            circ(x + sign * 3., 26., 7., blush);
        } else {
            round(x, 25., 16., 37., 8., color);
            round(x, 25., 8., 27., 4., blush);
        }
    }
    round(50., 54., 76., 60., 25., color);
    round(50., 66., 38., 28., 14., cream);
    let expression = index % 8;
    let heart = |x: f32, y: f32| {
        let red = rgb(0xeb345e);
        circ(x - 3.7, y, 5., red);
        circ(x + 3.7, y, 5., red);
        poly(&[(x - 8.3, y + 2.), (x + 8.3, y + 2.), (x, y + 10.)], red);
        circ(x - 4.7, y - 1., 1.6, white);
    };
    for s in [-1., 1.] {
        let x = 50. + s * 17.;
        round(x + s * 6., 60., 12., 6., 3., alpha(blush, 190));
        match expression {
            0 | 7 => {
                let dy = if expression == 0 { 5. } else { -4. };
                stroke(pt(x - 5., 50. + dy), pt(x, 50.), 3.9, ink);
                stroke(pt(x, 50.), pt(x + 5., 50. + dy), 3.9, ink);
            }
            1 => stroke(pt(x - 5., 52.), pt(x + 5., 52.), 3.7, ink),
            2 => heart(x, 48.),
            5 => {
                round(x, 51., 28., 17., 6., ink);
                stroke(pt(x - 8., 54.), pt(x - 3., 48.), 2.6, alpha(white, 170));
            }
            _ => {
                circ(x, 51., 6.8, ink);
                circ(x - 1.8, 49., 2.2, white);
            }
        }
    }
    if expression == 5 {
        stroke(pt(20., 46.), pt(80., 46.), 4., ink);
    }
    poly(&[(46., 60.), (54., 60.), (50., 64.)], ink);
    if expression == 3 {
        circ(50., 70., 5., ink);
    } else if matches!(expression, 4 | 7) {
        round(50., 69., 14., 10., 5., ink);
        round(50., 73., 9., 7., 4., blush);
    } else {
        for s in [-1., 1.] {
            stroke(pt(50., 65.), pt(50. + s * 4., 68.), 2.6, ink);
            stroke(pt(50. + s * 4., 68.), pt(50. + s * 8., 66.), 2.6, ink);
        }
    }
    if expression == 6 {
        heart(74., 77.);
        heart(27., 77.);
    }
    if expression == 1 {
        text(
            p,
            pt(78., 23.),
            Align2::CENTER_CENTER,
            "Z",
            bold(21. * z),
            white,
        );
    }
}

pub(in crate::ui::home) fn collection(tab: &Shelf, stars: &HashSet<i64>) -> Collection {
    let mut data = Collection::default();
    let packs = ["Песочные коты", "Мишки", "Зайцы"]
        .into_iter()
        .enumerate()
        .map(|(i, title)| Pack {
            id: 1600 + i as i64,
            archived: false,
            art: Some(crate::telegram::PackArt::Sample(1 + i as i64 * 8)),
            title: title.into(),
            slug: format!("paper{i}"),
            count: 8,
            emojis: false,
            installed: true,
        })
        .collect::<Vec<_>>();
    let icons = Pack {
        id: 1700,
        archived: false,
        art: Some(crate::telegram::PackArt::Sample(4001)),
        emojis: true,
        title: "Бумажные друзья".into(),
        slug: "paperemoji".into(),
        count: 24,
        installed: true,
    };
    if matches!(tab, Shelf::Emoji) {
        data.packs.push(icons);
        return data;
    }
    if matches!(tab,Shelf::Pack(slug) if *slug==icons.slug)
        || matches!(tab, Shelf::Search { emojis: true, .. })
    {
        if matches!(tab, Shelf::Pack(_)) {
            data.info = Some(icons);
        }
        for n in 1..=24 {
            let animated = matches!(n, 22 | 24);
            let alt = if n == 22 {
                "🎗️"
            } else if n == 24 {
                "🪐"
            } else {
                ALT[(n - 1) as usize % 8]
            };
            if let Shelf::Search { query, .. } = tab
                && !alt.contains(query)
                && !"бумажные друзья".contains(&query.to_lowercase())
            {
                continue;
            }
            let id = if n == 22 {
                4009
            } else if n == 24 {
                4001
            } else {
                5000 + n
            };
            let custom = crate::telegram::EmojiDoc {
                id,
                alt: alt.into(),
                free: n != 23,
                inline_animation: animated,
                monochrome: false,
                sample: (!animated).then_some(n),
            };
            data.items.push(StickerItem {
                id,
                emoji: alt.into(),
                custom: Some(custom),
                inline_animation: animated,
                animated,
                ..Default::default()
            });
        }
        data.emoji_limit = Some(100);
        return data;
    }
    match tab {
        Shelf::Packs => {
            data.packs = packs;
            return data;
        }
        Shelf::SavedGifs => {
            data.items.push(StickerItem {
                id: -1,
                resolution: [432, 244],
                web: false,
                custom: None,
                gif: true,
                inline_animation: false,
                animated: true,
                emoji: "🌄".into(),
            });
            return data;
        }
        Shelf::Pack(slug) => data.info = packs.iter().find(|v| v.slug == *slug).cloned(),
        Shelf::FromMessage(..) => data.info = Some(packs[0].clone()),
        _ => (),
    }
    for id in 1..=24 {
        let n = (id - 1) as usize;
        let emoji = ALT[n % 8];
        if let Some(v) = &data.info
            && v.slug != packs[n / 8].slug
        {
            continue;
        }
        if matches!(tab, Shelf::Favorites) && !stars.contains(&id) {
            continue;
        }
        if let Shelf::Search { query, .. } = tab
            && !emoji.contains(query)
            && !packs[n / 8]
                .title
                .to_lowercase()
                .contains(&query.to_lowercase())
        {
            continue;
        }
        data.items.push(StickerItem {
            id,
            emoji: emoji.into(),
            inline_animation: matches!(id, 23 | 24),
            animated: matches!(id, 23 | 24),
            ..Default::default()
        });
    }
    data
}
