use super::*;

impl View {
    fn form(&mut self, ui: &mut Ui, r: Rect, t: Theme) {
        let new = matches!(self.mode, Mode::Create(_));
        let scheduled = matches!(self.mode, Mode::Create(true));
        let top = r.top();
        let x = r.left();
        let w = r.width();
        let p = ui.painter().clone();
        line(&p, r.min + vec2(1., 15.), w, "Название", bold(14.), t.text);
        field(
            ui,
            "room-title",
            xy(x, top + 35., w, 43.),
            &mut self.name,
            "Название чата по умолчанию",
            false,
            t,
        );
        let count = self.name.trim().encode_utf16().count();
        line(
            &p,
            pos2(x + 3., top + 94.),
            w,
            format!("{count} / 64"),
            normal(12.5),
            if count > 64 { t.red } else { t.dim },
        );
        if scheduled {
            line(
                &p,
                pos2(x, top + 126.),
                w,
                "Начало по местному времени",
                bold(14.),
                t.text,
            );
            field(
                ui,
                "room-time",
                xy(x, top + 148., w, 43.),
                &mut self.when,
                "ДД.ММ.ГГГГ ЧЧ:ММ",
                false,
                t,
            );
            let a = xy(x, top + 202., (w - 16.) / 3., 37.);
            for (i, (hours, label)) in [(1, "+1 час"), (3, "+3 часа"), (24, "Завтра")]
                .into_iter()
                .enumerate()
            {
                if button(
                    ui,
                    ("room-hours", i),
                    a.translate(vec2((a.width() + 8.) * i as f32, 0.)),
                    label,
                    false,
                    t,
                )
                .clicked()
                {
                    self.when = (chrono::Local::now() + chrono::Duration::hours(hours))
                        .format("%d.%m.%Y %H:%M")
                        .to_string();
                    self.error.clear();
                }
            }
            copy(
                &p,
                pos2(x, top + 254.),
                w,
                "До восьми дней вперёд. В назначенное время администратор запускает встречу вручную.",
                t,
            );
        } else {
            copy(
                &p,
                pos2(x, top + 124.),
                w,
                if new {
                    "После подтверждения участники чата смогут подключиться. Камера и микрофон останутся выключенными."
                } else {
                    "Название будет видно всем участникам. Оставьте поле пустым, чтобы использовать название чата."
                },
                t,
            );
        }
        let (a, b) = pair(r);
        if button(ui, "room-form-back", a, "Отмена", false, t).clicked() {
            self.back();
        }
        if button(ui, "room-review", b, "Продолжить", true, t).clicked()
            && let Err(e) = self.review_text()
        {
            self.error = e.into()
        }
    }

    fn confirm(
        &mut self,
        ui: &Ui,
        r: Rect,
        t: Theme,
        c: &Chat,
        action: RoomAction,
    ) -> Option<RoomAction> {
        use RoomAction::*;
        let info = self.page.as_ref()?.info.as_ref();
        let title = info
            .map(|v| v.title.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(&c.title);
        let (question,target,note,ok,icon_id)=match &action{
            Create{title,at}=>(
                if at.is_some(){"Запланировать встречу?"}else{"Начать сейчас?"},
                if title.is_empty(){c.title.as_str()}else{title.as_str()},
                at.map_or("Участники чата смогут присоединиться. Чтобы передавать звук, подключитесь отдельно.".to_string(),|ts|format!("Начало {} по местному времени. Запустить встречу нужно будет вручную.",at_time(ts))),
                if at.is_some(){"Запланировать"}else{"Начать"}, if at.is_some(){Icon::Calendar}else{Icon::People}
            ),
            End{scheduled}=>if scheduled.is_some(){
                ("Отменить встречу?",title,"Участники больше не увидят эту встречу в расписании.".into(),"Отменить встречу",Icon::Trash)
            }else{
                ("Завершить для всех?",title,"Все участники отключатся от разговора. Продолжить эту встречу будет нельзя.".into(),"Завершить",Icon::Hangup)
            },
            Rename{to,..}=>("Изменить название?",if to.is_empty(){c.title.as_str()}else{to.as_str()},"Новое название будет видно всем участникам.".into(),"Сохранить",Icon::Pen),
            Start{..}=>("Запустить встречу?",title,"Участники смогут присоединиться. Telegram отправит напоминание подписавшимся на него.".into(),"Начать",Icon::Play),
            Comments{enabled}=>if *enabled{
                ("Включить сообщения?",title,"Зрители смогут писать в эфир и отправлять реакции. Настройка действует для всех участников.".into(),"Включить",Icon::Chat)
            }else{
                ("Отключить сообщения?",title,"Сообщения и реакции в этом эфире будут отключены для всех участников.".into(),"Отключить",Icon::Chat)
            },
            _=>return None,
        };
        let p = ui.painter();
        let danger = matches!(action, End { .. });
        let color = if danger { t.red } else { t.action };
        let y = r.top() + (r.height() * 0.14).clamp(44., 82.);
        let x = r.center().x;
        mark(p, pos2(x, y), color, Some(icon_id));
        center_text(p, pos2(x, y + 63.), r.width(), question, bold(20.), t.text);
        let box_r = xy(r.left(), y + 94., r.width(), 76.);
        p.rect_filled(box_r, 13, t.surface);
        center_text(
            p,
            box_r.center() - vec2(0., 11.),
            r.width() - 20.,
            target,
            bold(15.),
            t.text,
        );
        center_text(
            p,
            box_r.center() + vec2(0., 13.),
            r.width() - 20.,
            &c.title,
            normal(13.5),
            t.dim,
        );
        copy(p, box_r.left_bottom() + vec2(0., 17.), r.width(), &note, t);
        let (back, apply) = pair(r);
        if button(ui, "room-change", back, "Назад", false, t).clicked() {
            self.back();
        }
        let action_t = if danger {
            Theme {
                action: rgb(0xc83647),
                ..t
            }
        } else {
            t
        };
        button(ui, "room-confirm", apply, ok, true, action_t)
            .clicked()
            .then_some(action)
    }
    fn list(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        room: (&Chat, super::super::sound::Gate, bool),
        images: &mut Pictures,
        prefs: &Prefs,
    ) -> Option<RoomAction> {
        let p = ui.painter().clone();
        let (c, gate, demo) = room;
        let data = self.page.as_ref()?;
        let top = xy(r.left(), r.top(), r.width(), 99.);
        if let Some(action) = header(ui, top, t, c, data, &self.device) {
            return Some(action);
        }
        if let super::super::sound::Gate::Live(ctl) = &gate
            && ctl.can_camera()
            && ctl.display().is_none()
            && icon_button(
                ui,
                "start-display",
                top.right_bottom() - vec2(23., 26.),
                Icon::ScreenShare,
                "Показать окно или экран…",
                t,
            )
            .clicked()
        {
            self.sharing.open(self.host, demo, ctl.recording());
        }
        let middle = Rect::from_min_max(top.left_bottom() + vec2(0., 13.), r.max);
        let Some(info) = data.info.as_ref() else {
            let group = !data.broadcast;
            let empty = if group {
                "В группе нет видеочата"
            } else {
                "В канале нет трансляции"
            };
            let y = middle.center().y - 55.;
            center_text(
                &p,
                pos2(r.center().x, y),
                r.width(),
                empty,
                bold(16.5),
                t.text,
            );
            center_text(
                &p,
                pos2(r.center().x, y + 28.),
                r.width(),
                if data.manage {
                    "Начните сейчас или выберите дату"
                } else {
                    "Встречу может создать администратор"
                },
                normal(14.),
                t.dim,
            );
            if data.manage {
                let (a, b) = pair(r);
                if button(ui, "room-create-later", a, "Запланировать", false, t).clicked()
                {
                    self.setup(true)
                }
                if button(ui, "room-create", b, "Начать сейчас", true, t).clicked() {
                    self.setup(false)
                }
            } else if button(ui, "room-retry", footer(r), "Обновить", false, t).clicked() {
                return Some(RoomAction::Inspect);
            }
            return None;
        };
        let actions = data.manage || data.public || info.change_messages;
        let bar = footer(r);
        let body = Rect::from_min_max(middle.min, r.max - vec2(0., if actions { 55. } else { 0. }));
        if let Some(at) = info.scheduled {
            let active = info.subscribed;
            let left = (i64::from(at) - chrono::Utc::now().timestamp()).max(0);
            let y = body.center().y - 50.;
            center_text(
                &p,
                pos2(r.center().x, y - 31.),
                r.width(),
                if left == 0 {
                    "Ждём начала"
                } else {
                    "До встречи"
                },
                normal(14.),
                t.soft,
            );
            let clock = if left == 0 {
                "00:00:00".into()
            } else {
                format!("{:02}:{:02}:{:02}", left / 3600, left / 60 % 60, left % 60)
            };
            center_text(
                &p,
                pos2(r.center().x, y + 3.),
                r.width(),
                clock,
                bold(32.),
                t.text,
            );
            if left > 0 {
                ui.ctx().request_repaint_after(Duration::from_secs(1));
            }
            center_text(
                &p,
                pos2(r.center().x, y + 42.),
                r.width(),
                "Встречу запускает администратор",
                normal(13.),
                t.dim,
            );
            let (mut bell, start) = pair(body);
            if !data.manage {
                bell = footer(body);
            }
            if button(
                ui,
                "room-bell",
                bell,
                if active {
                    "Не напоминать"
                } else {
                    "Напомнить"
                },
                !data.manage,
                t,
            )
            .clicked()
            {
                return Some(RoomAction::Subscribe {
                    at,
                    enabled: !active,
                });
            }
            if data.manage && button(ui, "room-start", start, "Начать", true, t).clicked() {
                self.mode = Mode::Confirm(RoomAction::Start { at })
            }
        } else {
            let strip = xy(
                body.left(),
                body.bottom() - gate.height(),
                body.width(),
                gate.height(),
            );
            let area = Rect::from_min_max(body.min, strip.right_top() - vec2(0., 8.));
            if gate.bar(ui, strip, t, info, &mut self.device, &mut self.comments) {
                return Some(RoomAction::Identities);
            }
            let video = matches!(&gate, super::super::sound::Gate::Live(c) if c.supports_video());
            let visible = if let super::super::sound::Gate::Live(c) = &gate {
                self.comments.for_list(ui, area, t, data, c)
            } else {
                Some(area)
            };
            if let Some(area) = visible
                && let Some(action) = self.guests(ui, area, t, images, prefs, video)
            {
                return Some(action);
            }
        }
        if actions {
            p.hline(bar.x_range(), bar.top() - 6., Stroke::new(1., t.border));
            return self.manage(ui, bar, t);
        }
        None
    }
}
impl Desk {
    pub(in crate::ui::home) fn room_form(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
        chat: ChatId,
    ) {
        if !self.room_current(chat, prefs) {
            return;
        }
        let gate = self.room_gate(chat);
        let demo = self.offline();
        let Some(v) = self.rooms.view.as_mut().filter(|v| v.chat == chat) else {
            return;
        };
        let c = &self.chats[&chat];
        if let super::super::sound::Gate::Live(ctl) = &gate
            && ctl.panel().enabled()
            && let Some(live) = &self.rooms.live
        {
            v.comments.animate = prefs.animate_effects;
            v.comments.alias.clone_from(&live.name);
        } else {
            v.comments = Default::default();
        }
        let r = if let super::super::sound::Gate::Live(ctl) = &gate {
            if v.stale || v.mode != Mode::List {
                v.sharing.cancel();
            }
            if v.sharing.show(ui, r, t, ctl, demo) {
                return;
            }
            super::super::sharing::strip(ui, r, t, ctl)
        } else {
            v.sharing.cancel();
            r
        };
        v.device.update(ui.ctx(), &gate, demo);
        if let super::super::sound::Gate::Live(ctl) = &gate {
            if !v.stale && v.device.confirm(ui, r, t, ctl) {
                return;
            }
        } else {
            v.device.prompt = None;
        }
        if v.stage.is_some() {
            if v.video_surface(ui, r, t, &gate, demo) {
                return;
            }
            v.stage = None;
            ui.ctx().request_repaint();
        }
        if v.pending.is_some() && (v.page.is_none() || self.rooms.writing.is_some() || v.stale) {
            ui.place(centered(r.center(), 28., 28.), Spinner::new());
            return;
        }
        if v.stale || v.page.is_none() {
            let p = ui.painter();
            mark(p, r.center() - vec2(0., 61.), t.action, Some(Icon::Refresh));
            let msg = if v.error.is_empty() {
                "Обновляем данные встречи…"
            } else {
                v.error.as_str()
            };
            copy(
                p,
                pos2(r.left() + 8., r.center().y),
                r.width() - 16.,
                msg,
                t,
            );
            if button(ui, "retry-room", footer(r), "Обновить", true, t).clicked() {
                self.room_request(RoomAction::Inspect, prefs);
            }
            return;
        }
        let action = match v.mode.clone() {
            Mode::List => v.list(ui, r, t, (c, gate, demo), &mut self.images, prefs),
            Mode::Choose => {
                if v.actors(ui, r, t, &mut self.images, prefs) {
                    self.connect_room(prefs);
                    return;
                }
                None
            }
            Mode::Create(_) | Mode::Rename => {
                v.form(ui, r, t);
                None
            }
            Mode::Confirm(a) => v.confirm(ui, r, t, c, a),
        };
        if !v.error.is_empty() {
            center_text(
                ui.painter(),
                r.center_bottom() - vec2(0., 65.),
                r.width(),
                &v.error,
                normal(13.),
                t.red,
            );
        }
        if let Some(a) = action {
            self.room_request(a, prefs);
        }
    }
}
