use super::*;

impl Desk {
    pub(in crate::ui::home) fn playlist_panel(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
    ) {
        let Some(q) = self.audio.list.as_mut().filter(|_| !prefs.streamer) else {
            self.sheet = Sheet::None;
            return;
        };
        let Some(m) = q.selected() else {
            self.stop_audio();
            return;
        };
        let p = ui.painter().clone();
        let chat = q.chat;
        let voice = q.kind == FindKind::Voice;
        let playing = self
            .audio
            .output
            .as_ref()
            .is_some_and(|p| !p.player.paused());
        let loading = self.audio.listening.is_some();
        let now = chrono::Utc::now().timestamp();
        let mut select = None;
        let mut jump = None;
        let mut more = false;
        let top = xy(r.left(), r.top(), r.width(), 76.);
        p.rect_filled(top, 14, t.selected);
        let play = top.left_center() + vec2(36., 0.);
        let res = hit(ui, "current-audio", centered(play, 49., 49.));
        p.circle_filled(play, if res.hovered() { 23. } else { 22. }, t.action);
        icon(
            &p,
            if loading {
                Icon::Clock
            } else if playing {
                Icon::Pause
            } else {
                Icon::Play
            },
            play + vec2(if !playing && !loading { 1. } else { 0. }, 0.),
            20.,
            Color32::WHITE,
        );
        if res.on_hover_text("Воспроизведение или пауза").clicked() {
            select = Some(q.current);
        }
        let w = (top.width() - if q.items.len() >= 2 { 161. } else { 84. }).max(16.);
        let name = top.left_center() + vec2(70., -11.);
        line(&p, name, w, track_name(m), bold(15.), t.text);
        let label = if loading {
            "Загрузка аудио…".into()
        } else if let Some(record) = &self.audio.output {
            format!(
                "{}  /  {}",
                stamp(record.player.elapsed()),
                duration(record.player.duration())
            )
        } else {
            format!(
                "{}  ·  {}",
                day_label(m.time, now),
                time_label(m.time, false)
            )
        };
        line(&p, name + vec2(0., 23.), w, label, normal(13.), t.soft);
        if q.items.len() > 1 {
            for (dx, forward, g, tip) in [
                (66., false, Icon::SkipBack, "Предыдущая запись"),
                (26., true, Icon::SkipForward, "Следующая запись"),
            ] {
                if icon_button(
                    ui,
                    ("playlist-step", forward),
                    top.right_center() - vec2(dx, 0.),
                    g,
                    tip,
                    t,
                )
                .clicked()
                {
                    select = q.neighbor(forward);
                }
            }
        }
        let input = xy(r.left(), top.bottom() + 14., r.width(), 39.);
        if field(
            ui,
            "search-track",
            input,
            &mut q.query,
            if voice {
                "Поиск по отправителю"
            } else {
                "Название или исполнитель"
            },
            false,
            t,
        )
        .changed()
        {
            q.focus = false;
            q.filter();
        }
        let y = input.bottom() + 20.;
        let header = if voice {
            "Голосовые"
        } else {
            "Музыка"
        };
        let count = q.visible.len();
        let status = if q.query.trim().is_empty() {
            format!("{header}  ·  {count}")
        } else {
            format!("Найдено  ·  {count}")
        };
        line(
            &p,
            pos2(r.left() + 4., y),
            r.width() * 0.5,
            status,
            bold(13.),
            t.soft,
        );
        if q.can_append() {
            let a = xy(r.right() - 137., y - 14., 136., 28.);
            let caption = if q.loading.is_some() {
                "Загрузка…"
            } else if q.error {
                "Повторить"
            } else {
                "Загрузить ещё"
            };
            let click = hit(ui, "more-tracks", a);
            if click.hovered() {
                p.rect_filled(a, 8, t.surface);
            }
            text(
                &p,
                a.right_center() - vec2(7., 0.),
                Align2::RIGHT_CENTER,
                caption,
                bold(13.),
                t.accent,
            );
            more = click.clicked() && q.loading.is_none();
        }
        let bottom = xy(r.left(), r.bottom() - 42., r.width(), 42.);
        let viewport = Rect::from_min_max(
            pos2(r.left(), y + 20.),
            pos2(r.right(), (bottom.top() - 16.).max(y + 55.)),
        );
        let mut list = child(ui, "tracks", viewport);
        list.spacing_mut().item_spacing.y = 3.;
        if count == 0 {
            text(
                &p,
                viewport.center(),
                Align2::CENTER_CENTER,
                "Записей не найдено",
                normal(14.),
                t.dim,
            );
        }
        let mut scroller = ScrollArea::vertical().id_salt((
            "track-list",
            chat,
            q.kind == FindKind::Music,
            &q.query,
        ));
        if std::mem::take(&mut q.focus)
            && let Some(i) = q.visible.iter().position(|&i| q.items[i].id == q.current)
        {
            scroller = scroller
                .vertical_scroll_offset(((i as f32 + 0.5) * 60. - viewport.height() / 2.).max(0.));
        }
        scroller.show_rows(&mut list, 57., count, |ui, range| {
            for i in range {
                let track = &q.items[q.visible[i]];
                let (area, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 57.), Sense::hover());
                let body = Rect::from_min_max(area.min, area.max - vec2(43., 0.));
                let response = hit(ui, ("listen-track", track.id), body);
                let active = track.id == q.current;
                let p = ui.painter();
                if active || response.hovered() {
                    p.rect_filled(area, 11, if active { t.selected } else { t.hover });
                }
                let middle = body.left_center() + vec2(25., 0.);
                let symbol = if playing && active {
                    Icon::Pause
                } else if response.hovered() || active {
                    Icon::Play
                } else if voice {
                    Icon::Mic
                } else {
                    Icon::Music
                };
                p.circle_filled(middle, 17., if active { t.action } else { t.surface });
                icon(
                    p,
                    symbol,
                    middle,
                    16.,
                    if active { Color32::WHITE } else { t.accent },
                );
                let length = track
                    .media
                    .seconds
                    .map_or_else(String::new, |s| stamp(s.saturating_mul(1000)));
                let right = text(
                    p,
                    body.right_center() - vec2(6., 0.),
                    Align2::RIGHT_CENTER,
                    length,
                    normal(12.5),
                    t.soft,
                );
                let at = middle + vec2(27., -10.);
                let space = (right.left() - at.x - 8.).max(6.);
                line(
                    p,
                    at,
                    space,
                    track_name(track),
                    bold(13.5),
                    if active { t.accent } else { t.text },
                );
                let detail = if voice || track.author.is_empty() {
                    format!(
                        "{}  ·  {}",
                        day_label(track.time, now),
                        time_label(track.time, false)
                    )
                } else {
                    format!("{}  ·  {}", track.author, day_label(track.time, now))
                };
                line(p, at + vec2(0., 21.), space, detail, normal(12.), t.soft);
                if response.clicked() {
                    select = Some(track.id);
                }
                if icon_button(
                    ui,
                    ("track-message", track.id),
                    area.right_center() - vec2(22., 0.),
                    Icon::ArrowRight,
                    "Перейти к сообщению",
                    t,
                )
                .clicked()
                {
                    jump = Some(track.id);
                }
            }
        });
        p.hline(r.x_range(), bottom.top() - 9., Stroke::new(1., t.border));
        let enabled = q.after != After::Stop;
        let control = xy(bottom.right() - 147., bottom.top() + 3., 147., 36.);
        line(
            &p,
            bottom.left_center() + vec2(3., 0.),
            bottom.width() - 162.,
            "После записи",
            bold(13.),
            t.soft,
        );
        let pick = hit(ui, "after-track", control);
        p.rect_filled(control, 11, if enabled { t.selected } else { t.surface });
        text(
            &p,
            control.center(),
            Align2::CENTER_CENTER,
            q.after.label(),
            bold(13.),
            if enabled { t.accent } else { t.text },
        );
        if pick.on_hover_text("Нажмите, чтобы сменить режим").clicked() {
            q.after = q.after.cycle();
        }
        if let Some(id) = jump {
            self.sheet = Sheet::None;
            self.jump(chat, id);
        } else if let Some(id) = select {
            self.select_track(id, prefs);
        } else if more {
            self.fetch_tracks();
        }
    }
}
