use super::*;

pub(super) const RATES: [u32; 8] = [50, 75, 100, 125, 150, 175, 200, 220];

fn speed_label(rate: u32) -> String {
    if rate.is_multiple_of(100) {
        format!("{}×", rate / 100)
    } else if rate.is_multiple_of(10) {
        format!("{},{:01}×", rate / 100, rate / 10 % 10)
    } else {
        format!("{},{:02}×", rate / 100, rate % 100)
    }
}

fn point(track: Rect, pt: Pos2, duration: u32) -> u32 {
    (((pt.x - track.left()) / track.width().max(1.)).clamp(0., 1.) as f64 * duration as f64).round()
        as u32
}

pub(super) fn pressed(ui: &Ui, key: Key) -> bool {
    !Popup::is_any_open(ui.ctx())
        && ui.input_mut(|i| i.focused && i.consume_key(Modifiers::NONE, key))
}

impl Movie {
    pub(super) fn set_rate(&mut self, rate: u32) {
        self.rate = rate.clamp(50, 220);
        if let Some(player) = &self.sound {
            player.speed(self.rate);
        }
    }
    fn set_volume(&mut self, ctx: &Context, volume: u32, mute: bool) {
        self.volume = volume.min(100);
        self.mute = mute || volume == 0;
        if let Some(s) = &self.sound {
            s.volume(if self.mute { 0 } else { self.volume });
        } else if !self.mute {
            self.start_audio(ctx)
        }
    }
    fn toggle_sound(&mut self, ctx: &Context) {
        self.set_volume(
            ctx,
            if self.volume == 0 { 50 } else { self.volume },
            !self.mute,
        );
    }
    pub(super) fn keyboard(&mut self, ui: &Ui) {
        if self.texture.is_none() || !self.error.is_empty() {
            return;
        }
        if pressed(ui, Key::Space) {
            self.toggle(ui.ctx())
        }
        if self.duration > 0 {
            let target = if let Some(chapter) = self.chapter_key(ui) {
                Some(chapter)
            } else if pressed(ui, Key::ArrowLeft) {
                Some((self.position as u32).saturating_sub(5000))
            } else if pressed(ui, Key::ArrowRight) {
                Some((self.position as u32).saturating_add(5000))
            } else if pressed(ui, Key::Home) {
                Some(0)
            } else {
                None
            };
            if let Some(at) = target {
                self.seek(ui.ctx(), at.min(self.duration.saturating_sub(1)));
            }
        }
        if self.has_sound && self.sound_warning.is_none() {
            if pressed(ui, Key::M) {
                self.toggle_sound(ui.ctx())
            }
            let volume = if self.mute { 0 } else { self.volume };
            if pressed(ui, Key::ArrowUp) {
                self.set_volume(ui.ctx(), volume.saturating_add(5), false)
            } else if pressed(ui, Key::ArrowDown) {
                self.set_volume(ui.ctx(), volume.saturating_sub(5), false)
            }
        }
        if pressed(ui, Key::Minus) {
            self.set_rate(
                RATES
                    .iter()
                    .rev()
                    .find(|v| **v < self.rate)
                    .copied()
                    .unwrap_or(50),
            );
        } else if pressed(ui, Key::Equals) || pressed(ui, Key::Plus) {
            self.set_rate(
                RATES
                    .iter()
                    .find(|v| **v > self.rate)
                    .copied()
                    .unwrap_or(220),
            );
        }
    }
    fn speed_button(&mut self, ui: &Ui, at: Pos2, t: Theme) {
        let bounds = centered(at, 56., 32.);
        let button =
            hit(ui, "movie-rate", bounds).on_hover_text("Скорость воспроизведения   − / +");
        let popup = Popup::menu(&button).width(250.).align(RectAlign::TOP_END);
        if self.preview_speed && self.texture.is_some() {
            self.preview_speed = false;
            Popup::open_id(ui.ctx(), popup.get_id());
        }
        let active = button.hovered() || popup.is_open() || self.rate != 100;
        if active {
            ui.painter().rect_filled(bounds, 9, t.selected);
        }
        text(
            ui.painter(),
            at,
            Align2::CENTER_CENTER,
            speed_label(self.rate),
            bold(14.),
            if active { t.accent } else { t.soft },
        );
        popup.show(|menu| {
            menu.set_min_width(250.);
            menu.add_space(3.);
            menu.label(RichText::new("Скорость воспроизведения").font(bold(14.)));
            menu.add_space(5.);
            let (grid, _) = menu.allocate_exact_size(vec2(250., 69.), Sense::hover());
            for (i, rate) in RATES.into_iter().enumerate() {
                let r = xy(
                    grid.left() + 64. * (i % 4) as f32,
                    grid.top() + 37. * (i / 4) as f32,
                    58.,
                    32.,
                );
                let opt = hit(menu, ("rate", rate), r);
                let selected = self.rate == rate;
                let fill = if selected {
                    t.action
                } else if opt.hovered() {
                    t.selected
                } else {
                    t.surface
                };
                menu.painter().rect_filled(r, 9, fill);
                text(
                    menu.painter(),
                    r.center(),
                    Align2::CENTER_CENTER,
                    speed_label(rate),
                    bold(13.),
                    if selected { Color32::WHITE } else { t.text },
                );
                if opt.clicked() {
                    self.set_rate(rate);
                    menu.close();
                }
            }
            menu.add_space(2.);
        });
    }

    pub(super) fn controls(&mut self, ui: &Ui, r: Rect, t: Theme, allow: bool) {
        if r.width() < 110. || !self.error.is_empty() {
            return;
        }
        let m = self;
        let p = ui.painter().clone();
        let track = xy(r.left(), r.bottom() - 52., r.width(), 5.);
        let seek = ui
            .interact(
                track.expand(6.),
                ui.scope_id().with("time"),
                Sense::click_and_drag(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        let hover = seek
            .interact_pointer_pos()
            .or_else(|| seek.hover_pos())
            .or_else(|| {
                seek.drag_stopped()
                    .then(|| ui.input(|i| i.pointer.latest_pos()))
                    .flatten()
            });
        let preview = hover.map(|pt| point(track, pt, m.duration));
        let dragging = seek.dragged() || seek.drag_stopped();
        let shown = if dragging {
            preview.unwrap_or(m.position as u32)
        } else {
            m.position as u32
        };
        let fraction = (shown as f32 / m.duration.max(1) as f32).clamp(0., 1.);
        let filled = Rect::from_min_size(track.min, vec2(track.width() * fraction, track.height()));
        p.rect_filled(track, 3, t.surface);
        p.rect_filled(filled, 3, t.accent);
        m.marks(&p, track, t);
        p.circle_filled(
            filled.right_center(),
            if dragging || seek.hovered() { 6. } else { 4.8 },
            t.accent,
        );
        if m.duration > 0
            && let (Some(pt), Some(ms)) = (hover, preview)
        {
            m.seek_hint(&p, pt, track, ms);
            if seek.clicked() || seek.drag_stopped() {
                m.seek(ui.ctx(), ms.min(m.duration.saturating_sub(1)));
            }
        }
        let y = r.bottom() - 18.;
        if icon_button(
            ui,
            "play-video",
            pos2(r.left() + 16., y),
            if m.paused { Icon::Play } else { Icon::Pause },
            "Пробел",
            t,
        )
        .clicked()
        {
            m.toggle(ui.ctx());
        }

        let x = r.right() - if allow { 62. } else { 18. };
        let speed_right = if m.has_sound { x - 25. } else { x + 16. };
        let at = pos2(speed_right - 28., y);
        let time_x = r.left() + 40.;
        let end = speed_right - 62.;
        let duration = format!("{} / {}", mmss(shown), mmss(m.duration));
        let mut clock = p.layout_no_wrap(duration, normal(13.), t.soft);
        let reserve = if m.chapters.is_empty() { 0. } else { 41. };
        if time_x + clock.size().x + 8. + reserve > end {
            clock = p.layout_no_wrap(mmss(shown), normal(13.), t.soft);
        }
        let time_end = time_x + clock.size().x;
        if time_end < end {
            p.galley(pos2(time_x, y - clock.size().y * 0.5), clock, t.soft);
        }
        if end > time_x {
            m.speed_button(ui, at, t);
        }
        let mut edge = end;
        if let Some(stream) = &m.stream
            && end - time_end - reserve >= 44.
        {
            let stats = stream.stats();
            let wide = end - time_end - reserve >= 94.;
            let w = if wide { 82. } else { 29. };
            let chip = xy(end - w, y - 12., w, 24.);
            edge = chip.left() - 6.;
            p.rect_filled(chip, 8, t.selected);
            icon(
                &p,
                Icon::Cloud,
                chip.left_center() + vec2(14., 0.),
                15.,
                t.accent,
            );
            if wide {
                text(
                    &p,
                    chip.left_center() + vec2(26., 0.),
                    Align2::LEFT_CENTER,
                    "Поток",
                    bold(12.5),
                    t.accent,
                );
            }
            ui.interact(chip, ui.scope_id().with("stream-info"), Sense::hover())
                .on_hover_text(format!(
                    "Размер · {:.1} МиБ\nПолучено · {:.1} МиБ\nВ буфере · {:.1} МиБ",
                    stats.total as f64 / 1048576.,
                    stats.received as f64 / 1048576.,
                    stats.bytes as f64 / 1048576.
                ));
        }
        m.chapters_button(
            ui,
            xy(time_end + 6., y - 16., edge - time_end - 6., 32.),
            t,
            shown,
        );
        if m.has_sound {
            let a = icon_button(
                ui,
                "movie-audio",
                pos2(x, y),
                if m.mute { Icon::Mute } else { Icon::Volume },
                "Звук   M\nГромкость   ↑ ↓ или правая кнопка",
                t,
            );
            if let Some(warning) = &m.sound_warning {
                a.on_hover_text(warning);
            } else {
                if a.clicked() {
                    m.toggle_sound(ui.ctx());
                }
                a.context_menu(|ui| {
                    let mut v = if m.mute { 0 } else { m.volume };
                    if ui.add(Slider::new(&mut v, 0..=100).suffix("%")).changed() {
                        m.set_volume(ui.ctx(), v, false);
                    }
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn playback_clock_and_controls_follow_speed_without_rounding_over_long_sessions() {
        let mut m = Movie::open((1, 1), 0, 8_000_000, false);
        for rate in RATES {
            m.set_rate(rate);
            assert_eq!(
                Movie::advance_ms(Duration::from_secs(3600), m.rate),
                36_000. * rate as f64
            );
        }
        assert_eq!(speed_label(125), "1,25×");
        assert_eq!(speed_label(100), "1×");
        assert_eq!(speed_label(220), "2,2×");
        m.set_rate(0);
        assert_eq!(m.rate, 50);
        m.set_rate(u32::MAX);
        assert_eq!(m.rate, 220);
        let track = xy(100., 50., 300., 4.);
        assert_eq!(point(track, pos2(0., 0.), 8_000_000), 0);
        assert_eq!(point(track, pos2(250., 250.), 8_000_000), 4_000_000);
        assert_eq!(point(track, pos2(500., 0.), 8_000_000), 8_000_000);
    }
}
