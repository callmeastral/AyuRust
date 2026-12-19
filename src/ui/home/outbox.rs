use super::*;
use crate::telegram::Topic;

pub(super) fn key(chat: ChatId, top: Option<MsgId>) -> String {
    format!("{chat}:{}", top.unwrap_or_default())
}
fn sending(req: &Request, id: i64) -> bool {
    matches!(req,Request::Send{draft,..} if draft.delivery.as_ref().is_some_and(|e|e.ids.first()==Some(&id)))
}
impl Desk {
    fn waiting(&self, id: i64) -> bool {
        self.pending
            .values()
            .chain(self.queue.iter().map(|(_, r)| r))
            .any(|r| sending(r, id))
    }
    pub(super) fn save_retry(&mut self) {
        let Some(chat) = self.active else {
            return;
        };
        if self.draft.edit.is_some() {
            return;
        }
        let topic = self.threads.current.as_ref().map(|v| v.top);
        let k = key(chat, topic);
        if let Some(plan) = self.draft.delivery.as_ref().filter(|d| {
            d.recoverable()
                && d.thread == topic
                && d.matches(chat, &self.draft, d.markdown, d.preview)
        }) {
            self.local.retries.insert(k, plan.clone());
        } else {
            self.local.retries.remove(&k);
        }
    }
    pub(super) fn resume_retry(&mut self, chat: ChatId, topic: Option<MsgId>) {
        let Some(plan) = self.local.retries.get(&key(chat, topic)) else {
            return;
        };
        if plan.chat == chat
            && plan.thread == topic
            && self.draft.delivery.is_none()
            && self.draft.edit.is_none()
            && self.draft.files.is_empty()
            && self.draft.text == plan.text
            && self.draft.entities == plan.entities
            && let Some(draft) = plan.restore()
        {
            self.draft = draft;
        }
    }
    pub(super) fn remember_delivery(&mut self, chat: ChatId, draft: &Draft) {
        self.local.retries.remove(&key(chat, draft.thread));
        if let Some(plan) = draft
            .delivery
            .as_ref()
            .filter(|v| v.chat == chat && v.recoverable())
        {
            self.local.outbox.retain(|v| v.ids != plan.ids);
            self.local.outbox.push(plan.clone());
            self.changed();
            self.flush();
        }
    }
    pub(super) fn delivered(&mut self, draft: &Draft) {
        if let Some(plan) = draft.delivery.as_ref().filter(|v| v.recoverable()) {
            self.local.outbox.retain(|v| v.ids != plan.ids);
            self.changed();
            self.flush();
        }
    }
    pub(super) fn forget_delivery(&mut self, id: i64) {
        if self.waiting(id) {
            return;
        }
        let Some(index) = self
            .local
            .outbox
            .iter()
            .position(|v| v.ids.first() == Some(&id))
        else {
            return;
        };
        let plan = self.local.outbox.remove(index);
        if let Some(ticket) = self.failures.iter().find_map(|(t, d)| {
            d.delivery
                .as_ref()
                .filter(|v| v.chat == plan.chat && v.ids == plan.ids)
                .map(|_| *t)
        }) {
            self.failures.remove(&ticket);
            if let Some(h) = self.histories.get_mut(&plan.chat) {
                h.discard_pending(ticket);
            }
        }
        self.changed();
        self.flush();
    }
    pub(super) fn review_delivery(&mut self, id: i64) {
        if self.waiting(id) {
            return;
        }
        let Some(plan) = self
            .local
            .outbox
            .iter()
            .find(|v| v.ids.first() == Some(&id))
            .cloned()
        else {
            return;
        };
        let Some(draft) = plan.restore() else {
            self.notify("Текст недоступен");
            return;
        };
        let chat = plan.chat;
        if !self.chats.contains_key(&chat) {
            self.notify("Дождитесь загрузки чата или откройте его через поиск");
            return;
        }
        if self.active != Some(chat) || self.threads.current.as_ref().map(|v| v.top) != plan.thread
        {
            if let Some(top) = plan.thread {
                self.show_thread(
                    chat,
                    None,
                    chat,
                    Topic {
                        id: top,
                        title: "Ответы".into(),
                        ..Default::default()
                    },
                );
            } else {
                self.select(chat);
            }
        }
        self.sheet = Sheet::None;
        if self.active != Some(chat) || self.threads.current.as_ref().map(|v| v.top) != plan.thread
        {
            return;
        }
        if !self.draft.empty() || self.draft.reply.is_some() || self.draft.edit.is_some() {
            self.notify("В чате есть другой черновик. Исходящий текст сохранён");
            return;
        }
        if !self.thread_writable(chat) {
            self.notify("В этом чате сейчас нельзя писать");
            return;
        }
        self.draft = draft;
        self.focus_composer = true;
        self.forget_delivery(id);
        self.notify("Текст в черновике. Проверьте, доставлен ли он");
    }
    pub(super) fn outbox_sheet(&mut self, ui: &mut Ui, r: Rect, t: Theme, prefs: &Prefs) {
        let p = ui.painter().clone();
        if prefs.streamer {
            text(
                &p,
                r.center(),
                Align2::CENTER_CENTER,
                "Тексты скрыты в режиме стримера",
                normal(14.),
                t.soft,
            );
            return;
        }
        if self.local.outbox.is_empty() {
            icon(
                &p,
                Icon::DoubleCheck,
                r.center() - vec2(0., 27.),
                37.,
                t.accent,
            );
            text(
                &p,
                r.center() + vec2(0., 16.),
                Align2::CENTER_CENTER,
                "Нет неподтверждённых текстов",
                normal(14.),
                t.soft,
            );
            return;
        }
        let mut scroll = child(ui, "outbox-list", r);
        let mut open = None;
        ScrollArea::vertical().show(&mut scroll,|ui|{
            ui.add(Label::new(RichText::new("Сообщение могло дойти. Сначала проверьте чат. Кнопка «В черновик» вернёт текст в поле ввода.").size(13.5).color(t.soft)).wrap());
            ui.add_space(9.);
            for plan in self.local.outbox.iter().rev(){
                let id=plan.ids[0];
                let waiting=self.waiting(id);
                let (row,_)=ui.allocate_exact_size(vec2(ui.available_width()-1.,116.),Sense::hover());
                if !ui.is_rect_visible(row){continue;}
                let p=ui.painter().clone();
                soft_rect(&p,row.shrink(1.),14,t.surface,t.border);
                let at=row.min+vec2(15.,20.);
                let title=self.chats.get(&plan.chat).map_or_else(||format!("Чат {}",plan.chat),|c|c.title.clone());
                line(&p,at,row.width()-147.,title,bold(14.),t.text);
                text(&p,row.right_top()+vec2(-15.,20.),Align2::RIGHT_CENTER,local_time(plan.created).format("%d.%m   %H:%M").to_string(),normal(12.),t.dim);
                let safe=if plan.entities.iter().any(|v|matches!(v.kind,EntityType::Spoiler)){"Содержит спойлер".to_string()}else{plan.text.lines().next().unwrap_or_default().to_owned()};
                line(&p,at+vec2(0.,27.),row.width()-30.,safe,normal(13.5),t.soft);
                let y=row.bottom()-27.;
                if waiting{
                    icon(&p,Icon::Clock,pos2(at.x+9.,y),17.,t.accent);
                    line(&p,pos2(at.x+25.,y),row.width()-53.,"Ждём подтверждения",normal(12.5),t.accent);
                }else{
                    let width=135_f32.min(row.width()-70.);
                    if button(ui,("recover",id),xy(at.x,y-16.,width,32.),"В черновик",true,t).clicked(){open=Some(id);}
                    if row.width()>357.{
                        line(&p,pos2(at.x+width+13.,y),row.width()-width-77.,"Нет подтверждения",normal(12.),t.soft);
                    }
                    if icon_button(ui,("forget",id),pos2(row.right()-28.,y),Icon::Trash,"Убрать из исходящих",t).clicked(){
                        self.sheet=Sheet::Confirm(Confirm::ForgetDelivery(id));
                    }
                }
            }
        });
        if let Some(id) = open {
            self.review_delivery(id);
        }
    }
}
