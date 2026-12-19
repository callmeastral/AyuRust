use super::*;
pub(in crate::ui::home::studio::shared::papers) fn colors() -> &'static [ChatPaper] {
    static DATA: std::sync::OnceLock<Vec<ChatPaper>> = std::sync::OnceLock::new();
    DATA.get_or_init(|| {
        [
            (&[0x19476a, 0x267675, 0x254550, 0x112844][..], 0),
            (&[0x314375, 0x635394, 0x392742, 0x22264c], 0),
            (&[0xb4e1ed, 0xdef7eb, 0xc3d5ee, 0xe1f5d4], 0),
            (&[0xffdfca, 0xedc0d9, 0xc3c2ea], 0),
            (&[0x173755, 0x365d96], 315),
            (&[0x34304d, 0x956070], 45),
            (&[0x20433d, 0x557663, 0x243c47], 0),
            (&[0x9396cc, 0xb0d1f4], 135),
            (&[0x84c6ac, 0xc6db99, 0xd5eee5], 0),
            (&[0xd4e9ff, 0xe9e6ff], 225),
            (&[0x111e2a], 0),
            (&[0x1b3641], 0),
            (&[0x262239], 0),
            (&[0x4a3a42], 0),
            (&[0xe8f2ed], 0),
            (&[0xe6dbd5], 0),
        ]
        .into_iter()
        .map(|(v, r)| ChatPaper::fill(v, r))
        .collect()
    })
}
enum Tile<'a> {
    Photo,
    Reset,
    Revert,
    Ink(&'a ChatPaper),
    Theme(&'a str),
}
impl Editor {
    pub(super) fn tiles(
        &mut self,
        ui: &mut Ui,
        layout: Layout,
        page: &ThemePage,
        canvas: &mut Canvas,
        visible: &mut Vec<PaperFile>,
        prefs: &Prefs,
    ) {
        let Layout { r, t, .. } = layout;
        let list = self.collection.clone();
        let mut tiles = vec![Tile::Photo, Tile::Reset];
        if page.wall.overridden {
            tiles.push(Tile::Revert)
        }
        if self.tab == Tab::Colors {
            tiles.extend(colors().iter().map(Tile::Ink));
        } else {
            if let Some(paper) = page.wall.current.as_ref().filter(|v| !list.contains(v)) {
                tiles.push(Tile::Ink(paper));
            }
            if page.wall.role == PaperRole::Channel {
                for item in page.themes.iter() {
                    if let SharedKey::Emoji(s) = &item.key {
                        tiles.push(Tile::Theme(s));
                    }
                }
            }
            tiles.extend(list.iter().map(Tile::Ink));
        }
        let cols = if r.width() > 408. { 5 } else { 4 };
        let gap = 7.;
        let w = (r.width() - 11. - (cols - 1) as f32 * gap) / cols as f32;
        let h = (r.height() / 3.).floor().clamp(60., 83.);
        self.scroll.resize(
            (h * tiles.len().div_ceil(cols) as f32) as f64,
            r.height() as f64,
        );
        let area = child(ui, "paper-grid", r);
        scroll_input(&area, r, &mut self.scroll, prefs.motion(), true);
        let p = area.painter();
        let offset = self.scroll.offset() as f32;
        let first = (offset / h) as usize * cols;
        let count = ((r.height() / h).ceil() as usize + 1) * cols;
        let mut picked = None;
        for (i, v) in tiles.into_iter().enumerate().skip(first).take(count) {
            let rect = xy(
                r.left() + (i % cols) as f32 * (w + gap),
                r.top() + (i / cols) as f32 * h - offset,
                w,
                h - gap,
            );
            if !r.intersects(rect) {
                continue;
            }
            let res = hit(&area, ("paper-tile", self.tab as u8, i), rect);
            let inside = rect.shrink(4.);
            let label;
            let active;
            let tile = match v {
                Tile::Ink(paper) => Some(paper.clone()),
                Tile::Theme(em) => Some(ChatPaper {
                    source: PaperSource::Channel(em.into()),
                    ..Default::default()
                }),
                _ => None,
            };
            if let Some(ink) = tile.as_ref() {
                label = ink.label();
                active = self.select.as_ref() == Some(ink);
                if let Some(file) = ink.file() {
                    visible.push(file);
                }
                let tp = Theme::styled(self.dark, prefs.style());
                canvas.draw(
                    p,
                    inside,
                    View {
                        paper: ink,
                        page,
                        t: tp,
                        mode: Mode::Tile,
                    },
                );
                if let PaperSource::Channel(em) = &ink.source {
                    center_text(
                        p,
                        inside.center(),
                        inside.width(),
                        em,
                        normal(23.),
                        Color32::WHITE,
                    );
                } else if let Some(file) = ink.file()
                    && !canvas.has(file, true)
                    && !file.pattern
                {
                    icon(p, Icon::Image, inside.center(), 21., tp.dim);
                } else {
                    let section = inside.width() * 0.49;
                    for (right, bottom) in [(false, false), (true, true)] {
                        let y = if bottom {
                            inside.bottom() - 17.
                        } else {
                            inside.top() + 7.
                        };
                        let x = if right {
                            inside.right() - section - 7.
                        } else {
                            inside.left() + 7.
                        };
                        p.rect_filled(
                            xy(x, y, section, 10.),
                            5,
                            if right { tp.outgoing } else { tp.incoming },
                        );
                    }
                }
            } else {
                let (g, name) = match v {
                    Tile::Photo => (Icon::Image, "Фото"),
                    Tile::Revert => (Icon::Back, "Вернуть"),
                    _ => (Icon::Refresh, "Сбросить"),
                };
                label = name;
                active = self.select.is_none()
                    && self.revert == matches!(v, Tile::Revert)
                    && !matches!(v, Tile::Photo);
                p.rect_filled(inside, 8, if res.hovered() { t.hover } else { t.surface });
                icon(p, g, inside.center() - vec2(0., 8.), 18., t.accent);
                center_text(
                    p,
                    inside.center() + vec2(0., 10.),
                    inside.width() - 2.,
                    name,
                    bold(11.5),
                    t.soft,
                );
            }
            if active || res.hovered() {
                p.rect_stroke(
                    rect,
                    11,
                    Stroke::new(
                        if active { 2. } else { 1. },
                        if active { t.accent } else { t.dim },
                    ),
                    StrokeKind::Inside,
                );
            }
            if res.on_hover_text(label).clicked() {
                picked = Some((matches!(v, Tile::Photo), matches!(v, Tile::Revert), tile));
            }
        }
        scrollbar(&area, "paper-grid-scroll", r, &mut self.scroll, t);
        if let Some((photo, revert, item)) = picked {
            if photo {
                self.pick_file(ui.ctx())
            } else {
                self.choose(item);
                self.revert = revert;
            }
        }
    }
}
