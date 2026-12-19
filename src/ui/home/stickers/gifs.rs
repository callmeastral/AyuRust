use super::*;

impl Gallery {
    pub(in crate::ui::home) fn web_selected(&self) -> bool {
        self.chosen.as_ref().is_some_and(|v| v.web)
    }
    pub(super) fn gifs(&self) -> bool {
        matches!(self.tab, Shelf::SavedGifs | Shelf::FindGifs(_))
    }
    pub(super) fn category_field(&self, ui: &Ui, r: Rect, t: Theme) -> bool {
        let p = ui.painter();
        p.rect_filled(r, 11, t.surface);
        let label = match &self.tab {
            Shelf::FindGifs(q) => self
                .data
                .gifs
                .as_ref()
                .and_then(|v| v.groups.iter().find(|g| Some(g.icon) == q.category))
                .map(|v| v.title.as_str())
                .unwrap_or(&q.query),
            _ => "",
        };
        line(
            p,
            r.left_center() + vec2(14., 0.),
            r.width() - 23.,
            label,
            bold(14.),
            t.accent,
        );
        icon_button(
            ui,
            "clear-category",
            r.right_center() + vec2(26., 0.),
            Icon::Close,
            "Сбросить категорию",
            t,
        )
        .clicked()
    }
    pub(super) fn categories(
        &self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
        images: &mut Pictures,
    ) -> Option<Shelf> {
        let mut result = None;
        let groups = self
            .data
            .gifs
            .as_ref()
            .map_or(&[][..], |v| v.groups.as_slice());
        let selected = match &self.tab {
            Shelf::FindGifs(q) => q.category,
            _ => None,
        };
        let box_area = xy(r.left(), r.top(), r.width(), 42.);
        let mut bar = child(ui, "gif-categories", box_area);
        ScrollArea::horizontal()
            .id_salt("gif-groups")
            .show(&mut bar, |ui| {
                ui.horizontal(|ui| {
                    let (a, b) = ui.allocate_exact_size(vec2(42., 36.), Sense::click());
                    if matches!(self.tab, Shelf::SavedGifs) || b.hovered() {
                        ui.painter().rect_filled(a, 11, t.selected);
                    }
                    icon(ui.painter(), Icon::Clock, a.center(), 19., t.accent);
                    if b.on_hover_text("Мои GIF").clicked() {
                        result = Some(Shelf::SavedGifs);
                    }
                    for v in groups {
                        let (a, b) = ui.allocate_exact_size(vec2(38., 36.), Sense::click());
                        if !ui.is_rect_visible(a) {
                            continue;
                        }
                        let current = Some(v.icon) == selected;
                        let p = ui.painter();
                        if current || b.hovered() {
                            p.rect_filled(a, 11, if current { t.selected } else { t.hover });
                        }
                        if !images.draw_emoji(
                            p,
                            centered(a.center(), 26., 26.),
                            v.icon,
                            t.accent,
                            prefs,
                        ) {
                            text(
                                p,
                                a.center(),
                                Align2::CENTER_CENTER,
                                &v.emoji,
                                normal(20.),
                                t.text,
                            );
                        }
                        if b.on_hover_text(&v.title).clicked() {
                            result = Some(if current {
                                Shelf::SavedGifs
                            } else {
                                Shelf::FindGifs(GifQuery {
                                    category: Some(v.icon),
                                    query: v.emoji.clone(),
                                    offset: String::new(),
                                })
                            });
                        }
                    }
                });
            });
        let y = r.bottom() - 13.;
        let name = self
            .data
            .gifs
            .as_ref()
            .map(|v| format!("@{}", v.provider))
            .unwrap_or_else(|| "бота Telegram".into());
        let msg = if self.pending.is_some() {
            "Загружаем GIF…".into()
        } else if !self.error.is_empty() {
            self.error.clone()
        } else {
            format!("Поиск через {name}  ·  Enter или категория")
        };
        line(
            ui.painter(),
            pos2(r.left() + 3., y),
            r.width() - 6.,
            msg,
            normal(12.5),
            if self.error.is_empty() { t.soft } else { t.red },
        );
        result
    }
    pub(super) fn next_gifs(&self) -> Option<Shelf> {
        let Shelf::FindGifs(q) = &self.tab else {
            return None;
        };
        let offset = self.data.gifs.as_ref()?.next.as_ref()?;
        self.pending.is_none().then(|| {
            Shelf::FindGifs(GifQuery {
                offset: offset.clone(),
                ..q.clone()
            })
        })
    }
    pub(super) fn provider_line(&self, p: &Painter, r: Rect, t: Theme) {
        let name = self
            .data
            .gifs
            .as_ref()
            .map(|v| format!("@{}", v.provider))
            .unwrap_or_else(|| "бота Telegram".into());
        center_text(
            p,
            r.center(),
            r.width(),
            format!("Отправка через {name}"),
            normal(14.),
            t.soft,
        );
    }
    pub(super) fn draw_review(
        &mut self,
        ui: &Ui,
        area: Rect,
        t: Theme,
        prefs: &Prefs,
        images: &mut Pictures,
        v: &StickerItem,
    ) {
        let p = ui.painter();
        let r = area.shrink(8.);
        let play = self.playing.unwrap_or(prefs.play_gifs && prefs.auto_photos);
        let frame = images.clips.gif(p, r, v.key(), Some(play));
        let broken = images.clips.gif_failed(v.key());
        let key = if v.web {
            ImageKey::WebGif(v.id)
        } else {
            ImageKey::Sticker(v.id)
        };
        if let Some(image) = frame.or_else(|| images.get(key, true)) {
            pictures::picture(p, pictures::fit(r, &image), &image, 10, false);
        } else {
            icon(p, Icon::Image, area.center(), 37., t.dim);
        }
        let c = area.right_bottom() - vec2(28., 26.);
        if broken {
            let bar = xy(
                area.left() + 5.,
                area.bottom() - 41.,
                area.width() - 10.,
                35.,
            );
            p.rect_filled(bar, 10, alpha(Color32::BLACK, 185));
            center_text(
                p,
                bar.center(),
                bar.width(),
                "Быстрый просмотр недоступен",
                normal(13.),
                Color32::WHITE,
            );
        } else {
            p.circle_filled(c, 19., alpha(Color32::BLACK, 150));
            let a = hit(ui, "play-gif", centered(c, 40., 40.));
            icon(
                p,
                if play { Icon::Pause } else { Icon::Play },
                c,
                19.,
                Color32::WHITE,
            );
            if a.on_hover_text(if play {
                "Остановить"
            } else {
                "Воспроизвести"
            })
            .clicked()
            {
                self.playing = Some(!play);
            }
        }
    }
}
impl Desk {
    pub(in crate::ui::home) fn saved_gifs_changed(&mut self, prefs: &Prefs) {
        if !self.obscured
            && !prefs.streamer
            && (matches!(self.sheet, Sheet::Stickers | Sheet::StickerReview)
                || self.emoji_open && self.picker.shows_gallery())
            && matches!(self.stickers.tab, Shelf::SavedGifs)
        {
            self.stickers.gif_dirty = true;
        }
    }
}

impl Gallery {
    pub(in crate::ui::home) fn demo_gif_ids(&mut self) -> &mut Vec<i64> {
        self.demo_gifs.get_or_insert_with(|| vec![-1, -3, -5])
    }
    pub(in crate::ui::home) fn fake_gifs(&mut self, tab: &Shelf) -> Collection {
        use crate::telegram::{GifGroup, GifPage};
        let mut page = GifPage {
            provider: "gif".into(),
            groups: [
                "Смех",
                "Удивление",
                "Любовь",
                "Круто",
                "Подмигивание",
                "Волнение",
            ]
            .into_iter()
            .enumerate()
            .map(|(i, title)| GifGroup {
                icon: 5001 + i as i64,
                emoji: ["😂", "😮", "💗", "😎", "😉", "😬"][i].into(),
                title: title.into(),
            })
            .collect(),
            ..Default::default()
        };
        let ids = match tab {
            Shelf::FindGifs(q) if q.offset == "second" => vec![-7, -1],
            Shelf::FindGifs(q) => {
                let mut v = vec![-2, -3, -4, -5, -6, -7];
                let start = q.category.map_or_else(
                    || {
                        if q.query == "радость" {
                            0
                        } else {
                            q.query.chars().count() % 6
                        }
                    },
                    |id| id.saturating_sub(5001) as usize % 6,
                );
                v.rotate_left(start);
                page.next = Some("second".into());
                v
            }
            _ => self.demo_gif_ids().clone(),
        };
        Collection {
            gifs: Some(Box::new(page)),
            items: ids
                .into_iter()
                .map(|id| StickerItem {
                    id,
                    resolution: crate::ui::home::demo::gif_size(id),
                    gif: true,
                    web: id == -7 && matches!(tab, Shelf::FindGifs(_)),
                    animated: true,
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }
    }
}
