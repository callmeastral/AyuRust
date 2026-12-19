use super::*;

#[derive(Default)]
pub(super) struct Planner {
    pub demo: Vec<Message>,
    list: Option<Ticket>,
    due: Option<(ChatId, Instant)>,
    editing: Option<Edit>,
}
struct Edit {
    chat: ChatId,
    original: Option<Message>,
    date: String,
    online: bool,
    body: Draft,
    period: Option<i32>,
    saving: Option<Ticket>,
}
impl Edit {
    fn new(chat: ChatId, original: Option<Message>) -> Self {
        let now = chrono::Utc::now().timestamp();
        let when = original.as_ref().map_or(now + 3600, |m| m.time);
        let online = when == WHEN_ONLINE;
        let date = local_time(if online { now + 3600 } else { when })
            .format("%d.%m.%Y %H:%M")
            .to_string();
        let period = original
            .as_ref()
            .and_then(|m| m.meta.schedule.as_ref()?.period);
        let body = original
            .as_ref()
            .map(|m| Draft {
                text: m.text.clone(),
                entities: m.entities.to_vec(),
                ..Default::default()
            })
            .unwrap_or_default();
        Self {
            chat,
            original,
            date,
            online,
            body,
            period,
            saving: None,
        }
    }
    fn when(&self) -> Result<i64, &'static str> {
        if self.online {
            return Ok(WHEN_ONLINE);
        }
        let date = chrono::NaiveDateTime::parse_from_str(self.date.trim(), "%d.%m.%Y %H:%M")
            .ok()
            .and_then(|v| v.and_local_timezone(chrono::Local).single())
            .ok_or("Проверьте дату и время")?;
        let stamp = self
            .original
            .as_ref()
            .filter(|m| m.time != WHEN_ONLINE && m.time / 60 == date.timestamp() / 60)
            .map_or(date.timestamp(), |m| m.time);
        validate_time(stamp, chrono::Utc::now().timestamp())?;
        Ok(stamp)
    }
    fn request(&self, when: i64) -> Result<Replan, &'static str> {
        let old = self.original.as_ref().ok_or("Сообщение недоступно")?;
        let options = old
            .meta
            .schedule
            .as_deref()
            .cloned()
            .ok_or("Сообщение недоступно")?;
        let text = (old.text != self.body.text
            || old.entities.as_ref() != self.body.entities.as_slice())
        .then(|| (self.body.text.clone(), self.body.entities.clone()));
        let req = Replan {
            chat: self.chat,
            id: old.id,
            before: old.time,
            original: old.text.clone(),
            previous: old.entities.to_vec(),
            options,
            date: when,
            text,
        };
        req.check(old, chrono::Utc::now().timestamp())?;
        Ok(req)
    }
}
impl Planner {
    pub fn title(&self) -> &'static str {
        if self.editing.as_ref().is_some_and(|v| v.original.is_some()) {
            "Изменить отправку"
        } else {
            "Отправить позже"
        }
    }
    pub fn busy(&self) -> bool {
        self.list.is_some()
    }
    pub fn clear(&mut self) {
        self.editing = None;
    }
}
impl Desk {
    pub(super) fn schedule_dialog(&mut self) {
        let Some(chat) = self.active else {
            return;
        };
        self.planner.editing = Some(Edit::new(chat, None));
        self.sheet = Sheet::Schedule;
    }
    pub(super) fn edit_planned(&mut self, chat: ChatId, id: MsgId) {
        let Some(old) = self
            .scheduled
            .iter()
            .find(|m| m.chat == chat && m.id == id)
            .cloned()
        else {
            return;
        };
        if old.meta.schedule.as_ref().is_none_or(|s| s.locked) {
            self.notify("Для этой записи доступны отправка и удаление через меню");
            return;
        }
        self.planner.editing = Some(Edit::new(chat, Some(old)));
        self.sheet = Sheet::Schedule;
    }
    pub(super) fn load_planned(&mut self, chat: ChatId) {
        if self.side != Side::Scheduled || self.active != Some(chat) {
            return;
        }
        self.planner.due = None;
        self.planner.list = Some(self.request(Request::Scheduled(chat)));
    }
    pub(super) fn planned_change(&mut self, chat: ChatId, removed: Vec<MsgId>, ctx: &Context) {
        if self.active != Some(chat) {
            return;
        }
        self.scheduled
            .retain(|v| v.chat != chat || !removed.contains(&v.id));
        if matches!(self.sheet, Sheet::Schedule)
            && self
                .planner
                .editing
                .as_ref()
                .and_then(|e| e.original.as_ref())
                .is_some_and(|m| removed.contains(&m.id))
        {
            self.planner.clear();
            self.sheet = Sheet::None;
            self.notify("Сообщения больше нет в очереди");
        }
        if self.side == Side::Scheduled {
            self.planner.list = None;
            self.planner.due = Some((chat, Instant::now() + Duration::from_millis(220)));
            ctx.request_repaint_after_secs(0.24);
        }
    }
    pub(super) fn schedule_tick(&mut self, ctx: &Context) {
        if !matches!(self.sheet, Sheet::Schedule) {
            self.planner.clear();
        }
        if let Some((chat, at)) = self.planner.due {
            if at <= Instant::now() {
                self.planner.due = None;
                self.load_planned(chat);
            } else {
                ctx.request_repaint_after(at.saturating_duration_since(Instant::now()));
            }
        }
    }
    pub(super) fn scheduled_result(
        &mut self,
        req: &Request,
        ticket: Ticket,
        result: &Result<Reply, String>,
    ) -> bool {
        match req {
            Request::Scheduled(chat) => {
                if self.planner.list != Some(ticket)
                    || self.side != Side::Scheduled
                    || self.active != Some(*chat)
                {
                    return false;
                }
                self.planner.list = None;
            }
            Request::Reschedule(change) => {
                if matches!(self.sheet, Sheet::Schedule)
                    && let Some(e) = &mut self.planner.editing
                    && e.saving == Some(ticket)
                {
                    e.saving = None;
                    if result.is_ok() {
                        self.sheet = Sheet::None;
                        self.planner.clear();
                    }
                }
                self.load_planned(change.chat);
                if result.is_ok() {
                    self.notify("Время и текст сохранены");
                }
            }
            _ => (),
        }
        true
    }
    pub(super) fn submit_schedule(&mut self, prefs: &Prefs) {
        let Some(e) = &self.planner.editing else {
            return;
        };
        if e.saving.is_some() || self.active != Some(e.chat) || prefs.streamer {
            return;
        }
        let when = match e.when() {
            Ok(at) => at,
            Err(msg) => {
                self.notify(msg);
                return;
            }
        };
        if when == WHEN_ONLINE
            && !self
                .chats
                .get(&e.chat)
                .is_some_and(|c| c.kind == Kind::User)
        {
            self.notify("Выберите личный чат");
            return;
        }
        if e.original.is_some() {
            let req = match e.request(when) {
                Ok(v) => v,
                Err(err) => {
                    self.notify(err);
                    return;
                }
            };
            let Some(current) = self
                .scheduled
                .iter()
                .find(|m| m.chat == req.chat && m.id == req.id)
            else {
                self.notify("Сообщения больше нет в очереди");
                return;
            };
            if let Err(err) = req.check(current, chrono::Utc::now().timestamp()) {
                self.notify(err);
                return;
            }
            let ticket = self.request(Request::Reschedule(Box::new(req)));
            if let Some(e) = &mut self.planner.editing {
                e.saving = Some(ticket);
            }
            return;
        }
        self.draft.scheduled = Some(when);
        self.draft.repeat = if e.online { None } else { e.period };
        self.send(prefs);
        self.draft.scheduled = None;
        self.draft.repeat = None;
        if self.draft.empty() {
            self.sheet = Sheet::None;
        }
    }
    pub(super) fn schedule_form(&mut self, ui: &mut Ui, r: Rect, t: Theme, prefs: &Prefs) {
        let Some(e) = &mut self.planner.editing else {
            self.sheet = Sheet::None;
            return;
        };
        if prefs.streamer {
            line(
                ui.painter(),
                r.left_top() + vec2(0., 16.),
                r.width(),
                "Выключите режим стримера, чтобы проверить текст",
                normal(14.),
                t.soft,
            );
            return;
        }
        if e.saving.is_some() {
            text(
                ui.painter(),
                r.center(),
                Align2::CENTER_CENTER,
                "Сохраняем…",
                normal(14.),
                t.soft,
            );
            return;
        }
        let user = self
            .chats
            .get(&e.chat)
            .is_some_and(|v| v.kind == Kind::User);
        let premium = self.chats.get(&self.me).is_some_and(|v| v.premium);
        let editing = e.original.is_some();
        let current = e.original.as_ref().and_then(|m| m.meta.schedule.as_ref());
        let editable = current.is_some_and(|s| s.plain);
        let mut work = child(
            ui,
            "schedule-panel",
            Rect::from_min_max(r.min, r.max - vec2(0., 56.)),
        );
        ScrollArea::vertical().show(&mut work,|u|{
            let w=u.available_width()-6.;
            let p=u.painter().clone();
            let block=|u:&mut Ui,h:f32|u.allocate_exact_size(vec2(w,h),Sense::hover()).0;
            let label=block(u,25.);
            line(&p,label.left_center(),w,if editable{"Текст сообщения"}else if editing{"Содержимое останется прежним"}else{"Сообщение"},bold(13.),t.accent);
            let body=block(u,if editable{104.}else{56.});
            p.rect_filled(body,10,t.surface);
            let mut view=child(u,"schedule-body",body.shrink2(vec2(13.,9.)));
            ScrollArea::vertical().id_salt("body").show(&mut view,|v|{
                if editable{
                    let spans=e.body.entities.clone();
                    let mut layout=|ui:&Ui,b:&dyn TextBuffer,w:f32|editor::layout(ui,b.as_str(),&spans,fonts::Letters::new(&prefs.lettering,14.),w,t);
                    let id=e.original.as_ref().map(|m|(m.chat,m.id));
                    v.add(TextEdit::multiline(&mut e.body).id_salt(("plan-edit",id)).frame(Frame::NONE).layouter(&mut layout)
                        .desired_rows(3).desired_width(f32::INFINITY).char_limit(4096));
                }else{
                    let text=e.original.as_ref().map_or_else(||if self.draft.text.is_empty(){format!("Вложений · {}",self.draft.files.len())}else{self.draft.text.clone()},Message::preview);
                    v.add(Label::new(RichText::new(text).size(14.).color(t.text)).wrap());
                }
            });
            if user&&(!editing||e.period.is_none()){
                let row=block(u,42.);
                line(&p,row.left_center(),w-57.,"Когда собеседник будет в сети",normal(14.),t.text);
                if hit(u,"online-label",xy(row.left(),row.top(),w-51.,42.)).clicked(){e.online = !e.online;}
                toggle(u,"online",centered(row.right_center()-vec2(25.,0.),48.,34.),&mut e.online,t);
            }
            if e.online{
                u.add_space(6.);
                u.add(Label::new(RichText::new("Если собеседник уже в сети, Telegram отправит сообщение сразу. Эта функция зависит от его настроек приватности.").color(t.soft).size(14.)).wrap());
            }else{
                let note=block(u,30.);
                line(&p,note.left_center(),w,"Дата и местное время",normal(13.5),t.dim);
                let input=block(u,43.);
                field(u,"when",input,&mut e.date,"ДД.ММ.ГГГГ ЧЧ:ММ",false,t);
                let quick=block(u,44.);
                let third=(w-14.)/3.;
                for (i,(label,minutes)) in [("+15 мин",15),("+1 час",60),("+1 день",1440)].into_iter().enumerate(){
                    if button(u,("offset",i),xy(quick.left()+(third+7.)*i as f32,quick.top()+4.,third,36.),label,false,t).clicked(){
                        e.date=(chrono::Local::now()+chrono::Duration::minutes(minutes)).format("%d.%m.%Y %H:%M").to_string();
                    }
                }
                if premium&&!editing&&self.draft.files.len()<=1{
                    let row=block(u,43.);
                    let btn=button(u,"period",row,interval_name(e.period),false,t);
                    icon(&p,Icon::Down,row.right_center()-vec2(21.,0.),16.,t.dim);
                    Popup::menu(&btn).show(|ui|{
                        for &(secs,label) in INTERVALS{
                            if ui.selectable_label(e.period.unwrap_or_default()==secs,label).clicked(){e.period=(secs>0).then_some(secs);ui.close();}
                        }
                    });
                }else if e.period.is_some(){
                    let row=block(u,36.);line(&p,row.left_center(),w,interval_name(e.period),normal(14.),t.dim);
                }
                let note=block(u,35.);
                let summary=e.when().map(|ts|local_time(ts).format("%d.%m.%Y · %H:%M  (UTC%:z)").to_string());
                let valid=summary.is_ok();
                line(&p,note.left_center(),w,summary.unwrap_or_else(str::to_owned),normal(13.),if valid{t.dim}else{t.red});
            }
        });
        let caption = if editing {
            "Сохранить изменения"
        } else if e.online {
            "Отправить при появлении в сети"
        } else if e.period.is_some() {
            "Запланировать с повтором"
        } else {
            "Запланировать"
        };
        if button(
            ui,
            "schedule-submit",
            xy(r.left(), r.bottom() - 43., r.width(), 43.),
            caption,
            true,
            t,
        )
        .clicked()
        {
            self.submit_schedule(prefs);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn desk() -> (Desk, Context, Prefs) {
        let opts = Options::parse(["--demo".to_owned()].into_iter());
        (Desk::demo(&opts), Context::default(), Prefs::default())
    }
    #[test]
    fn scheduled_change_cannot_edit_a_message_with_same_id_in_history() {
        let (mut d, ctx, p) = desk();
        let chat = d.active.unwrap();
        let before = d.histories[&chat].get(1).unwrap().text.clone();
        d.draft.text = "Старый".into();
        d.schedule_dialog();
        d.submit_schedule(&p);
        d.dispatch(&ctx, &p, None);
        assert_eq!(d.planner.demo.len(), 1);
        d.open_side(Side::Scheduled);
        d.dispatch(&ctx, &p, None);
        assert_eq!(d.scheduled[0].id, 1);
        d.draft.text = "Черновик чата".into();
        d.edit_planned(chat, 1);
        let slot = d.planner.editing.as_mut().unwrap();
        slot.body.text = "Новый".into();
        slot.date = local_time(chrono::Utc::now().timestamp() + 7000)
            .format("%d.%m.%Y %H:%M")
            .to_string();
        let target = slot.when().unwrap();
        d.submit_schedule(&p);
        d.submit_schedule(&p);
        assert_eq!(
            d.queue
                .iter()
                .filter(|(_, r)| matches!(r, Request::Reschedule(_)))
                .count(),
            1
        );
        d.dispatch(&ctx, &p, None);
        assert_eq!(d.scheduled[0].time, target);
        assert_eq!(d.scheduled[0].text, "Новый");
        assert_eq!(d.histories[&chat].get(1).unwrap().text, before);
        assert_eq!(d.draft.text, "Черновик чата");
    }
    #[test]
    fn late_or_stale_plan_keeps_the_server_copy() {
        let (mut d, ctx, p) = desk();
        let chat = d.active.unwrap();
        d.draft.text = "Мой текст".into();
        d.schedule_dialog();
        let e = d.planner.editing.as_mut().unwrap();
        e.date = "02.01.2001 15:00".into();
        d.submit_schedule(&p);
        assert!(d.queue.is_empty());
        assert_eq!(d.draft.text, "Мой текст");
        assert_eq!(d.draft.scheduled, None);
        d.schedule_dialog();
        d.submit_schedule(&p);
        d.dispatch(&ctx, &p, None);
        d.open_side(Side::Scheduled);
        d.dispatch(&ctx, &p, None);
        d.edit_planned(chat, 1);
        d.planner.editing.as_mut().unwrap().body.text = "Локально".into();
        d.planner.demo[0].text = "На сервере".into();
        d.submit_schedule(&p);
        d.dispatch(&ctx, &p, None);
        assert_eq!(d.planner.demo[0].text, "На сервере");
        assert!(matches!(d.sheet, Sheet::Schedule));
        d.event(
            Wire::ScheduledChange {
                chat,
                removed: vec![1],
            },
            &ctx,
            &p,
        );
        assert!(d.scheduled.is_empty());
        assert!(!d.sheet.open());
    }
    #[test]
    fn online_delivery_only_in_private_chats_and_repetition_only_for_single_items() {
        let (mut d, ctx, p) = desk();
        let c = d.active.unwrap();
        d.draft.text = "Когда будешь в сети".into();
        d.schedule_dialog();
        d.planner.editing.as_mut().unwrap().online = true;
        d.submit_schedule(&p);
        d.dispatch(&ctx, &p, None);
        assert_eq!(
            d.histories[&c].latest().unwrap().text,
            "Когда будешь в сети"
        );
        d.select(-201);
        d.draft.text = "Группа".into();
        d.schedule_dialog();
        d.planner.editing.as_mut().unwrap().online = true;
        d.submit_schedule(&p);
        assert!(
            !d.queue
                .iter()
                .any(|(_, r)| matches!(r, Request::Send { .. }))
        );
        let now = chrono::Utc::now().timestamp();
        let mut v = Draft {
            text: "Тест".into(),
            repeat: Some(86400),
            scheduled: Some(now + 3600),
            ..Default::default()
        };
        assert!(v.validate(now).is_ok());
        v.repeat = Some(1);
        assert!(v.validate(now).is_err());
        v.repeat = Some(86400);
        v.scheduled = Some(WHEN_ONLINE);
        assert!(v.validate(now).is_err());
        v.scheduled = Some(now + 3600);
        v.files = vec![Upload::disk("a".into()), Upload::disk("b".into())];
        assert!(v.validate(now).is_err());
    }
}
