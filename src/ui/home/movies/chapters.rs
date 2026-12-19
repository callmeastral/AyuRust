use super::*;

impl Movie {
    fn chapter(&self, at: u32) -> Option<&timecodes::Chapter> {
        self.chapters.get(
            self.chapters
                .partition_point(|c| c.ms <= at)
                .checked_sub(1)?,
        )
    }
    pub(super) fn chapter_key(&self, ui: &Ui) -> Option<u32> {
        if self.chapters.is_empty() || Popup::is_any_open(ui.ctx()) {
            return None;
        }
        let now = self.position as u32;
        ui.input_mut(|i| {
            if !i.focused {
                return None;
            }
            if i.consume_key(Modifiers::COMMAND, Key::ArrowRight) {
                return self
                    .chapters
                    .iter()
                    .find(|c| c.ms > now && c.ms < self.duration)
                    .map(|c| c.ms);
            }
            if i.consume_key(Modifiers::COMMAND, Key::ArrowLeft) {
                let current = self.chapter(now)?;
                return Some(
                    self.chapter(current.ms.saturating_sub(1))
                        .map_or(0, |c| c.ms),
                );
            }
            None
        })
    }
    pub(super) fn marks(&self, p: &Painter, track: Rect, t: Theme) {
        if self.duration == 0 {
            return;
        }
        let mut last = track.left();
        for c in &self.chapters {
            let x = track.left() + track.width() * c.ms as f32 / self.duration as f32;
            if x - last < 5. || x > track.right() - 5. {
                continue;
            }
            last = x;
            let middle = pos2(x, track.center().y);
            p.rect_filled(centered(middle, 3., track.height() + 2.), 1, t.rail);
            p.rect_filled(centered(middle, 1., track.height() + 2.), 1, t.soft);
        }
    }
    pub(super) fn seek_hint(&self, p: &Painter, at: Pos2, track: Rect, ms: u32) {
        let title = if let Some(chapter) = self.chapter(ms) {
            format!("{}   ·   {}", mmss(ms), chapter.name)
        } else {
            mmss(ms)
        };
        let width = (p
            .layout_no_wrap(title.clone(), bold(13.), Color32::WHITE)
            .size()
            .x
            + 24.)
            .clamp(82., track.width().min(308.));
        let center = pos2(
            track.left()
                + width * 0.5
                + (at.x - track.left() - width * 0.5).clamp(0., (track.width() - width).max(0.)),
            track.center().y - 28.,
        );
        let bubble = centered(center, width, 30.);
        p.rect_filled(bubble, 9, alpha(Color32::BLACK, 222));
        if width == 82. {
            text(
                p,
                center,
                Align2::CENTER_CENTER,
                title,
                bold(13.),
                Color32::WHITE,
            );
        } else {
            line(
                p,
                bubble.left_center() + vec2(12., 0.),
                width - 21.,
                title,
                bold(13.),
                Color32::WHITE,
            );
        }
    }

    pub(super) fn chapters_button(&mut self, ui: &Ui, available: Rect, t: Theme, at: u32) {
        if available.width() < 31. || self.chapters.is_empty() || self.duration == 0 {
            return;
        }
        let preview = self.texture.is_some() && std::mem::take(&mut self.preview_chapters);
        let active = self.chapter(at);
        let name = active.map_or("Главы", |c| c.name.as_str());
        let p = ui.painter();
        let wide = available.width() >= 69.;
        let w = if wide {
            (p.layout_no_wrap(name.to_owned(), bold(13.), t.soft)
                .size()
                .x
                + 42.)
                .min(available.width())
        } else {
            32.
        };
        let bounds = centered(available.center(), w, 31.);
        let button =
            hit(ui, "chapters", bounds).on_hover_text(format!("Главы   Ctrl + ← / →\n{name}"));
        #[cfg(test)]
        ui.ctx()
            .data_mut(|d| d.insert_temp(Id::unique("chapters-button"), bounds.center()));
        let screen = ui.ctx().content_rect();
        let width = (screen.width() - 44.).clamp(114., 310.);
        let height = (screen.height() - 120.).clamp(36., 322.);
        let popup = Popup::menu(&button).width(width).align(RectAlign::TOP);
        if preview {
            Popup::open_id(ui.ctx(), popup.get_id());
        }
        let hot = button.hovered() || popup.is_open();
        if hot {
            p.rect_filled(bounds, 9, t.selected);
        }
        let color = if hot { t.accent } else { t.soft };
        icon(
            p,
            Icon::Playlist,
            bounds.left_center() + vec2(16., 0.),
            18.,
            color,
        );
        if wide {
            line(
                p,
                bounds.left_center() + vec2(31., 0.),
                w - 39.,
                name,
                bold(13.),
                color,
            );
        }
        let mut jump = None;
        popup.show(|menu| {
            menu.set_min_width(width);
            let (title, _) = menu.allocate_exact_size(vec2(width, 29.), Sense::hover());
            text(
                menu.painter(),
                title.left_center() + vec2(10., 0.),
                Align2::LEFT_CENTER,
                "Главы",
                bold(15.),
                t.text,
            );
            text(
                menu.painter(),
                title.right_center() - vec2(11., 0.),
                Align2::RIGHT_CENTER,
                self.chapters.len().to_string(),
                normal(13.),
                t.soft,
            );
            menu.separator();
            ScrollArea::vertical()
                .id_salt(("chapters", self.document))
                .max_height(height)
                .show(menu, |ui| {
                    ui.spacing_mut().item_spacing.y = 1.;
                    for c in &self.chapters {
                        if c.ms >= self.duration {
                            break;
                        }
                        let selected = active.is_some_and(|v| v.ms == c.ms);
                        let (row, res) =
                            ui.allocate_exact_size(vec2(ui.available_width(), 35.), Sense::click());
                        #[cfg(test)]
                        ui.ctx().data_mut(|d| {
                            d.insert_temp(Id::unique(("chapter-row", c.ms)), row.center())
                        });
                        let hot = res.hovered();
                        if hot || selected {
                            ui.painter().rect_filled(row, 8, t.selected);
                        }
                        let shade = if selected { t.accent } else { t.text };
                        if selected && row.width() > 150. {
                            icon(
                                ui.painter(),
                                Icon::Play,
                                row.left_center() + vec2(16., 0.),
                                14.,
                                t.accent,
                            );
                        }
                        let left = if row.width() > 150. { 31. } else { 6. };
                        let clock = mmss(c.ms);
                        let clock_width = if clock.len() > 5 { 64. } else { 45. };
                        line(
                            ui.painter(),
                            row.left_center() + vec2(left, 0.),
                            row.width() - left - clock_width - 16.,
                            &c.name,
                            if selected { bold(14.) } else { normal(14.) },
                            shade,
                        );
                        text(
                            ui.painter(),
                            row.right_center() - vec2(10., 0.),
                            Align2::RIGHT_CENTER,
                            clock,
                            normal(13.),
                            if selected { t.accent } else { t.soft },
                        );
                        if res
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .on_hover_text(&c.name)
                            .clicked()
                        {
                            jump = Some(c.ms);
                            ui.close();
                        }
                    }
                });
        });
        if let Some(ms) = jump {
            self.seek(ui.ctx(), ms);
        }
    }
}
