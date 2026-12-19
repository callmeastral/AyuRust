use super::*;
impl View {
    pub(in crate::ui::home::rooms) fn actors(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        images: &mut Pictures,
        prefs: &Prefs,
    ) -> bool {
        let Some(info) = self.page.as_ref().and_then(|p| p.info.as_ref()) else {
            return false;
        };
        if info.scheduled.is_some() {
            self.mode = Mode::List;
            return false;
        }
        let p = ui.painter().clone();
        let w = r.width();
        let at = r.min;
        let title = if info.title.is_empty() {
            if info.rtmp {
                "Вход в эфир"
            } else {
                "Вход в видеочат"
            }
        } else {
            &info.title
        };
        line(&p, at + vec2(0., 15.), w, title, bold(18.), t.text);
        line(
            &p,
            at + vec2(0., 49.),
            w,
            if info.rtmp {
                "Выберите профиль для просмотра"
            } else {
                "Участники увидят вас под этим именем"
            },
            normal(14.),
            t.soft,
        );
        let a = Rect::from_min_max(at + vec2(0., 72.), r.max - vec2(0., 184.));
        let u = child(ui, "group-identity", a);
        let h = 63.;
        let state = &mut self.choice;
        let scroll = &mut state.scroll;
        let content = state.users.len() as f32 * h;
        if state.selected > 0 && !state.positioned {
            scroll.resize(content as f64, a.height() as f64);
            scroll.jump(((state.selected as f32 * h) - a.height() * 0.4).max(0.) as f64);
        }
        state.positioned = true;
        scroll.resize(content as f64, a.height() as f64);
        scroll_input(&u, a, scroll, prefs.motion(), true);
        let top = scroll.offset() as f32;
        let start = (top / h).floor() as usize;
        for (idx, user) in state
            .users
            .iter()
            .enumerate()
            .skip(start)
            .take((a.height() / h).ceil() as usize + 1)
        {
            let row = xy(
                a.left(),
                a.top() + idx as f32 * h - top,
                w - if content > a.height() { 9. } else { 0. },
                h - 5.,
            );
            let click = hit(&u, ("room-actor", user.id), row);
            if click.clicked() {
                state.selected = idx;
            }
            let chosen = state.selected == idx;
            let canvas = u.painter();
            canvas.rect_filled(
                row,
                12,
                if chosen {
                    t.selected
                } else if click.hovered() {
                    t.hover
                } else {
                    t.surface
                },
            );
            let c = row.left_center() + vec2(30., 0.);
            images.avatar(canvas, c, 39., user, prefs, t);
            let caption = match user.kind {
                Kind::Group => "Группа",
                Kind::Channel => "Канал",
                _ => "Личный профиль",
            };
            let end = row.right_center() - vec2(23., 0.);
            line(
                canvas,
                c + vec2(29., -10.),
                row.width() - 106.,
                &user.title,
                bold(14.5),
                t.text,
            );
            line(
                canvas,
                c + vec2(29., 10.),
                row.width() - 106.,
                caption,
                normal(13.),
                t.soft,
            );
            if chosen {
                canvas.circle_filled(end, 11., t.action);
                icon(canvas, Icon::Check, end, 15., Color32::WHITE);
            } else {
                canvas.circle_stroke(end, 10., Stroke::new(1.5, t.dim));
            }
        }
        scrollbar(&u, "group-identity-scroll", a, scroll, t);
        let note = xy(r.left(), r.bottom() - 169., w, 110.);
        p.rect_filled(note, 13, t.surface);
        let c = note.left_top() + vec2(22., 24.);
        icon(
            &p,
            if info.recording {
                Icon::Info
            } else {
                Icon::Shield
            },
            c,
            19.,
            if info.recording { t.red } else { t.accent },
        );
        line(
            &p,
            c + vec2(18., 0.),
            w - 52.,
            if info.recording {
                if info.rtmp {
                    "Эфир записывается"
                } else {
                    "Встреча записывается"
                }
            } else if info.rtmp {
                "Только просмотр"
            } else {
                "Микрофон и камера выключены"
            },
            bold(14.),
            if info.recording { t.red } else { t.text },
        );
        let joined = self
            .page
            .as_ref()
            .is_some_and(|p| p.guests.iter().any(|g| g.state.mine));
        let message = if joined {
            "Вы уже в разговоре. Подключение на другом устройстве может завершиться. Звук проходит через сервер Telegram."
        } else if info.rtmp {
            "Вход виден в Telegram. Микрофон, камера и показ экрана недоступны. Сквозного шифрования нет."
        } else if info.recording {
            "Вы войдёте без микрофона и камеры. Telegram обрабатывает звук разговора на своих серверах."
        } else {
            "Вы войдёте слушателем. Звук проходит через сервер Telegram, сквозного шифрования в этом режиме нет."
        };
        let text = p.layout(message.into(), normal(13.), t.soft, w - 28.);
        p.galley(note.min + vec2(14., 43.), text, t.soft);
        let back = xy(r.left(), r.bottom() - 43., w * 0.34, 43.);
        if button(ui, "actor-back", back, "Назад", false, t).clicked() {
            self.back();
            return false;
        }
        let join = Rect::from_min_max(back.right_top() + vec2(9., 0.), r.max);
        button(
            ui,
            "room-connect",
            join,
            if info.rtmp {
                "Смотреть эфир"
            } else {
                "Войти без микрофона"
            },
            true,
            t,
        )
        .clicked()
    }
}
