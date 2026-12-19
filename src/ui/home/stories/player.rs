use super::*;

impl Viewer {
    fn progress(&self, p: &Painter, r: Rect, index: usize, fraction: f32, t: Theme) {
        let segments = self
            .posts
            .len()
            .min(((r.width() - 34.) / 8.).floor().max(1.) as usize);
        if segments == 0 {
            return;
        }
        let first = index
            .saturating_sub(segments / 2)
            .min(self.posts.len() - segments);
        let w = (r.width() - 30.) / segments as f32;
        for i in 0..segments {
            let track = xy(r.left() + 17. + i as f32 * w, r.top() + 13., w - 4., 3.);
            p.rect_filled(track, 2, t.surface);
            let f = if first + i < index {
                1.
            } else if first + i == index {
                fraction
            } else {
                0.
            };
            if f > 0. {
                p.rect_filled(
                    Rect::from_min_size(track.min, vec2(track.width() * f.min(1.), 3.)),
                    2,
                    if self.mark.close { t.green } else { t.accent },
                );
            }
        }
    }
    fn caption(&mut self, ui: &mut Ui, r: Rect) {
        if self.caption.is_empty() {
            return;
        }
        let p = ui.painter().clone();
        let a = xy(r.left() + 10., r.bottom() - 58., r.width() - 20., 48.);
        if self.spoiler {
            p.rect_filled(a, 13, alpha(Color32::BLACK, 190));
            text(
                &p,
                a.center(),
                Align2::CENTER_CENTER,
                "Открыть скрытую подпись",
                normal(14.),
                Color32::WHITE,
            );
            if hit(ui, "story-reveal", a).clicked() {
                self.spoiler = false;
                self.paused = true;
            }
            return;
        }
        let w = a.width() - 27.;
        let g = p.layout(self.caption.clone(), normal(14.5), Color32::WHITE, w);
        if g.size().y < 65. {
            let rect = xy(
                a.left(),
                a.bottom() - g.size().y - 22.,
                a.width(),
                g.size().y + 22.,
            );
            p.rect_filled(rect, 13, alpha(Color32::BLACK, 179));
            p.galley(rect.min + vec2(13., 11.), g, Color32::WHITE);
        } else if !self.expanded {
            p.rect_filled(a, 13, alpha(Color32::BLACK, 185));
            line(
                &p,
                a.left_center() + vec2(13., 0.),
                a.width() - 60.,
                self.caption.lines().next().unwrap_or_default(),
                normal(14.5),
                Color32::WHITE,
            );
            icon(
                &p,
                Icon::Up,
                a.right_center() - vec2(20., 0.),
                17.,
                Color32::WHITE,
            );
            if hit(ui, "expand-caption", a).clicked() {
                self.expanded = true;
            }
        } else {
            let tall = r.height() * 0.64;
            let rect = xy(a.left(), a.bottom() - tall, a.width(), tall);
            p.rect_filled(rect, 13, alpha(Color32::BLACK, 223));
            let down = rect.center_top() + vec2(0., 15.);
            icon(&p, Icon::Down, down, 17., Color32::WHITE);
            if hit(ui, "reduce-caption", centered(down, a.width(), 29.)).clicked() {
                self.expanded = false;
            }
            let mut u = child(
                ui,
                ("story-text", self.key),
                Rect::from_min_max(rect.min + vec2(12., 30.), rect.max - vec2(12., 10.)),
            );
            ScrollArea::vertical().show(&mut u, |ui| {
                ui.label(
                    RichText::new(&self.caption)
                        .color(Color32::WHITE)
                        .size(14.5),
                );
            });
        }
    }
}
impl Desk {
    pub(in crate::ui::home) fn story_player(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
    ) {
        let now = chrono::Utc::now().timestamp();
        let demo = self.offline();
        let Some(v) = self.stories.viewer.as_mut() else {
            self.sheet = Sheet::None;
            return;
        };
        if !prefs.stories || prefs.streamer || self.obscured || v.mark.until <= now {
            self.close_story();
            return;
        }
        let Some(index) = v.posts.iter().position(|s| s.id == v.key.id) else {
            self.close_story();
            return;
        };
        let p = ui.painter().clone();
        let ctx = ui.ctx().clone();
        let key = v.key;
        ctx.request_repaint_after(Duration::from_secs((v.mark.until - now).max(1) as u64));
        let focused = demo || ui.input(|i| i.focused);
        let header = pos2(r.left() + 37., r.top() + 48.);
        self.images.portrait(
            &p,
            centered(header, 37., 37.),
            &v.owner,
            prefs,
            t,
            PortraitMode::Story,
        );
        let right = r.right() - 27.;
        let y = header.y;
        let has_movie = v.movie.is_some();
        let title_w = r.width() - if has_movie { 194. } else { 156. };
        line(
            &p,
            header + vec2(28., -10.),
            title_w,
            &v.owner.title,
            bold(15.),
            t.text,
        );
        let since = now.saturating_sub(v.mark.started).max(0);
        let when = if since < 60 {
            "Только что".into()
        } else if since < 3600 {
            format!("{} мин назад", since / 60)
        } else {
            format!("{} ч назад", since / 3600)
        };
        let when = if v.mark.close {
            format!("{} · Близкие друзья", when)
        } else {
            when
        };
        line(
            &p,
            header + vec2(28., 10.),
            title_w,
            when,
            normal(12.5),
            if v.mark.close { t.green } else { t.dim },
        );
        if icon_button(
            ui,
            "story-close",
            pos2(right, y),
            Icon::Close,
            "Закрыть · Esc",
            t,
        )
        .clicked()
        {
            self.close_story();
            return;
        }
        if has_movie
            && icon_button(
                ui,
                "story-sound",
                pos2(right - 80., y),
                if self.stories.muted {
                    Icon::Mute
                } else {
                    Icon::Volume
                },
                "Звук",
                t,
            )
            .clicked()
        {
            self.stories.muted = !self.stories.muted;
        }
        let area = xy(
            r.left() + 12.,
            r.top() + 79.,
            r.width() - 24.,
            (r.height() - 143.).max(48.),
        );
        p.rect_filled(area, 12, Color32::from_rgb(10, 13, 20));
        let hold = !focused || v.expanded || v.deleting;
        let mut pause = icon_button(
            ui,
            "story-pause",
            pos2(right - 40., y),
            if v.paused || hold {
                Icon::Play
            } else {
                Icon::Pause
            },
            "Пауза · Пробел",
            t,
        )
        .clicked()
            || ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Space));
        let mut step = if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowRight)) {
            1
        } else if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowLeft)) {
            -1
        } else {
            0
        };
        let mut done = false;
        let mut fraction = 0.;
        let mut mark_seen = false;
        let paused = v.paused || hold;
        let image = if let Some(movie) = v.movie.as_mut() {
            match movie.story_frame(&ctx, paused, self.stories.muted) {
                Ok((image, t, end)) => {
                    fraction = t;
                    done = end;
                    image
                }
                Err(reason) => {
                    v.failed = Some(reason);
                    None
                }
            }
        } else {
            v.photo.clone()
        };
        let ready = image.is_some() && v.failed.is_none() && focused;
        if let Some(error) = &v.failed {
            line(
                &p,
                area.left_center() + vec2(22., -31.),
                area.width() - 44.,
                error,
                normal(14.),
                Color32::WHITE,
            );
            if button(
                ui,
                "retry-story",
                centered(area.center() + vec2(0., 15.), 150., 38.),
                "Повторить",
                true,
                t,
            )
            .clicked()
            {
                self.open_story(key);
                return;
            }
        } else if !focused {
            text(
                &p,
                area.center(),
                Align2::CENTER_CENTER,
                "Просмотр на паузе",
                normal(14.),
                Color32::WHITE,
            );
        } else if let Some(image) = image {
            let dim = image.resolution_vec2();
            let scale = (area.width() / dim.x).min(area.height() / dim.y);
            pictures::picture(
                &p,
                Rect::from_center_size(area.center(), dim * scale),
                &image,
                9,
                false,
            );
            let instant = Instant::now();
            if !has_movie {
                if let Some(at) = v.clock
                    && !paused
                {
                    v.elapsed += instant.duration_since(at).as_secs_f32().min(0.2);
                }
                fraction = (v.elapsed / 6.).clamp(0., 1.);
                done = fraction >= 1.;
                if !paused {
                    crate::ui::launch::request_animation(&ctx);
                }
            }
            v.clock = Some(instant);
            if !v.watched {
                v.watched = true;
                mark_seen = !v.own;
            }
            let nav = ui.interact(
                area,
                ui.scope_id().with(("story-media", key)),
                Sense::click(),
            );
            if nav.clicked()
                && let Some(pt) = nav.interact_pointer_pos()
            {
                let x = (pt.x - area.left()) / area.width();
                if x < 0.27 {
                    step = -1;
                } else if x > 0.73 {
                    step = 1;
                } else {
                    pause = true;
                }
            }
            if v.paused && !v.expanded {
                p.circle_filled(area.center(), 25., alpha(Color32::BLACK, 155));
                icon(&p, Icon::Play, area.center(), 27., Color32::WHITE);
            }
            v.caption(ui, area);
        } else {
            let progress = v
                .loading
                .and_then(|ticket| self.progress.get(&ticket))
                .filter(|(_, size)| *size > 0)
                .map(|&(done, total)| format!("Загрузка  {} %", done * 100 / total))
                .unwrap_or_else(|| "Загрузка истории…".into());
            text(
                &p,
                area.center(),
                Align2::CENTER_CENTER,
                progress,
                normal(14.),
                Color32::WHITE,
            );
        }
        if pause {
            v.paused = !v.paused;
            v.clock = None;
            ctx.request_repaint();
        }
        if !focused {
            v.clock = None;
        }
        v.progress(&p, r, index, fraction, t);
        let b = pos2(r.center().x, r.bottom() - 32.);
        if icon_button(
            ui,
            "story-left",
            pos2(r.left() + 31., b.y),
            Icon::Back,
            "Назад · ←",
            t,
        )
        .clicked()
        {
            step = -1;
        }
        if icon_button(
            ui,
            "story-right",
            pos2(r.right() - 31., b.y),
            Icon::Next,
            "Дальше · →",
            t,
        )
        .clicked()
        {
            step = 1;
        }
        let mut react = None;
        let mut remove = false;
        if ready && v.own && v.key.chat == self.me {
            if self.stories.deleted.is_some() {
                text(&p, b, Align2::CENTER_CENTER, "Удаляем…", normal(14.), t.dim);
            } else if v.deleting {
                if button(
                    ui,
                    "cancel-remove",
                    centered(b - vec2(54., 0.), 90., 36.),
                    "Отмена",
                    false,
                    t,
                )
                .clicked()
                {
                    v.deleting = false;
                }
                if button(
                    ui,
                    "confirm-remove",
                    centered(b + vec2(52., 0.), 100., 36.),
                    "Удалить",
                    true,
                    t,
                )
                .clicked()
                {
                    remove = true;
                }
            } else if icon_button(
                ui,
                "remove-story",
                b,
                Icon::Trash,
                "Удалить свою историю",
                t,
            )
            .clicked()
            {
                v.deleting = true;
            }
        } else if ready && !v.own {
            let mut choices = ["❤", "🔥", "👍", "😁", "👏"];
            if let Some(emoji) = v.reaction.as_deref()
                && !choices.contains(&emoji)
            {
                choices[4] = emoji;
            }
            let gap = ((r.width() - 126.) / 5.).clamp(30., 54.);
            for (i, emoji) in choices.into_iter().enumerate() {
                let c = b + vec2((i as f32 - 2.) * gap, 0.);
                let chip = centered(c, gap.min(42.) - 3., 36.);
                let current = v.reaction.as_deref() == Some(emoji);
                let button = hit(ui, ("story-reaction", i), chip).on_hover_text(if current {
                    "Убрать реакцию"
                } else {
                    "Отправить реакцию"
                });
                if current || button.hovered() {
                    p.rect_filled(chip, 13, if current { t.selected } else { t.hover });
                }
                text(
                    &p,
                    c,
                    Align2::CENTER_CENTER,
                    emoji,
                    normal(20.),
                    if current { t.accent } else { t.text },
                );
                if button.clicked() && v.reacting.is_none() {
                    react = Some((!current).then(|| emoji.to_owned()));
                }
            }
        } else {
            text(
                &p,
                b,
                Align2::CENTER_CENTER,
                format!("{} из {}", index + 1, v.posts.len()),
                normal(13.),
                t.dim,
            );
        }
        if done && !paused && step == 0 && !pause && react.is_none() {
            step = 1;
        }
        let target = if step < 0 {
            Some(v.posts[index.saturating_sub(1)].id)
        } else {
            v.posts.get(index + 1).map(|s| s.id)
        };
        let _ = v;
        if mark_seen {
            self.story_seen(key);
        }
        if remove {
            let ticket = self.request(Request::Story(StoryOp::RemoveMine(key.id)));
            self.stories.deleted = Some((ticket, key.id));
        }
        if let Some(reaction) = react {
            let ticket = self.request(Request::Story(StoryOp::React(key, reaction)));
            if let Some(v) = self.stories.viewer.as_mut() {
                v.reacting = Some(ticket);
            }
        }
        if step != 0 {
            if let Some(id) = target {
                self.open_story(StoryKey { chat: key.chat, id });
            } else {
                self.close_story();
            }
            ctx.request_repaint();
        }
    }
}
