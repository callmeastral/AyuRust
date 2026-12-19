use super::*;
impl Desk {
    pub(super) fn confirm(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &mut Prefs,
        question: Confirm,
    ) {
        let (msg,action,danger)=match &question {
            Confirm::ForgetDelivery(_)=>("Убрать неподтверждённый текст из исходящих на этом компьютере? Если Telegram уже доставил сообщение, оно останется в чате.".into(),"Убрать",true),
            Confirm::Delete(_,ids)=>(format!("Удалить выбранные сообщения для всех участников? Количество — {}. Отменить это действие нельзя.",ids.len()),"Удалить",true),
            Confirm::RemoveContact(_)=>("Удалить контакт из Telegram на всех ваших устройствах? Переписка сохранится.".into(),"Удалить",true),
            Confirm::InviteMember(chat,user)=>{
                let selected=self.contacts.iter().find(|p|p.id==*user).map(|v|v.label(prefs.streamer)).unwrap_or_default();
                let target=self.chats.get(chat).map(|v|v.label(prefs.streamer)).unwrap_or_default();
                (format!("Добавить «{selected}» в «{target}»? Пользователь может получить уведомление."),"Добавить",false)
            }
            Confirm::Leave(_)=>("Покинуть чат? Чтобы вернуться в закрытый чат, понадобится приглашение.".into(),"Покинуть",true),
            Confirm::Block(_,v)=>if *v{("Заблокировать пользователя в Telegram?".into(),"Заблокировать",true)}else{("Снять блокировку с этого пользователя?".into(),"Разблокировать",false)},
            Confirm::Logout=>("Завершить эту сессию Telegram? Локальные папки, фильтры и черновики профиля будут удалены.".into(),"Выйти",true),
            Confirm::SendNow(_,ids)=>(format!("Отправить запланированные сообщения сейчас? Выбрано — {}.",ids.len()),"Отправить",false),
            Confirm::RemoveScheduled(_,ids)=>(format!("Удалить сообщения из очереди отправки? Выбрано — {}.",ids.len()),"Удалить",true),
            Confirm::Poll(_,_,_,PollEdit::Stop)=>("Завершить голосование для всех? Новые ответы приниматься не будут. Открыть голосование заново нельзя.".into(),"Завершить",true),
            Confirm::Poll(..)=>("Удалить вариант ответа вместе с голосами за него? Отменить это действие нельзя.".into(),"Удалить",true),
            Confirm::ClearHidden=>("Показать все сообщения, которые вы скрыли вручную на этом компьютере?".into(),"Показать",false),
            Confirm::ClearRevisions(target)=>{
                let what=if target.is_some(){"предыдущие версии этого сообщения"}else{"все предыдущие версии сообщений в профиле"};
                (format!("Удалить {what} с этого компьютера? Сообщения в Telegram останутся без изменений."),"Удалить",true)
            }
            Confirm::ClearCopies(which)=>{
                let target = which.label();
                (format!("Удалить {target} с этого компьютера? Это не затронет сообщения в Telegram. Восстановить копии нельзя."),"Удалить",true)
            }
            Confirm::External(s)=>(format!("Открыть ссылку в браузере?\n{s}"),"Открыть",false),
            Confirm::ClearWallpaper=>("Убрать сохранённую копию фона из этого профиля? В чатах с этим фото появится градиент. Исходная фотография останется на компьютере.".into(),"Убрать",true),
            Confirm::ResetPrefs=>("Вернуть исходные настройки интерфейса, уведомлений и прокрутки? Вход и ваши папки сохранятся.".into(),"Сбросить",true)
        };
        let info = xy(r.left(), r.top(), r.width(), r.height() - 58.);
        let mut inner = child(ui, "question", info);
        ScrollArea::vertical().show(&mut inner, |ui| {
            ui.add(Label::new(RichText::new(msg).size(14.5).color(t.soft)).wrap());
        });
        let w = (r.width() - 12.) * 0.5;
        if button(
            ui,
            "cancel",
            xy(r.left(), r.bottom() - 42., w, 42.),
            "Отмена",
            false,
            t,
        )
        .clicked()
        {
            self.sheet = match question {
                Confirm::Poll(chat, id, ..) => Sheet::Vote(chat, id),
                Confirm::ClearCopies(which) => which.previous(),
                _ => Sheet::None,
            };
            return;
        }
        let mut style = t;
        if danger {
            style.action = rgb(0xc53f50);
        }
        if !button(
            ui,
            "confirm",
            xy(r.right() - w, r.bottom() - 42., w, 42.),
            action,
            true,
            style,
        )
        .clicked()
        {
            return;
        }
        self.sheet = Sheet::None;
        match question {
            Confirm::ForgetDelivery(key) => {
                self.forget_delivery(key);
                self.sheet = Sheet::Outbox;
            }
            Confirm::Delete(chat, ids) => {
                self.request(Request::Delete { chat, ids });
            }
            Confirm::RemoveContact(chat) => {
                self.request(Request::SetContact { chat, name: None });
            }
            Confirm::InviteMember(chat, user) => {
                self.request(Request::InviteMember { chat, user });
            }
            Confirm::Leave(chat) => {
                self.request(Request::Dialog(chat, DialogAction::Leave));
            }
            Confirm::Block(chat, v) => {
                self.request(Request::Dialog(chat, DialogAction::Block(v)));
            }
            Confirm::Logout => {
                if !self.checking_out {
                    self.checking_out = true;
                    self.navigation = Navigation::Logout;
                }
            }
            Confirm::SendNow(chat, ids) => {
                self.request(Request::SendScheduled(chat, ids));
            }
            Confirm::RemoveScheduled(chat, ids) => {
                self.request(Request::DeleteScheduled(chat, ids));
            }
            Confirm::Poll(chat, id, poll, change) => {
                self.apply_poll_edit(chat, id, poll, change);
                self.sheet = Sheet::Vote(chat, id);
            }
            Confirm::ClearHidden => {
                self.local.hidden.clear();
                self.viewport.invalidate();
                self.changed();
            }
            Confirm::ClearRevisions(target) => {
                let removed = match target {
                    Some((chat, id)) => self.local.revisions.forget(Some(chat), &[id]),
                    None => self.local.revisions.forget(None, &[]),
                };
                if removed {
                    self.changed();
                    self.flush();
                    self.notify("История изменений очищена");
                }
            }
            Confirm::ClearCopies(which) => self.discard_copies(which),
            Confirm::External(s) => {
                if webbrowser::open(&s).is_err() {
                    self.notify("Не удалось открыть браузер");
                }
            }
            Confirm::ClearWallpaper => self.clear_wallpaper(prefs),
            Confirm::ResetPrefs => {
                let slot = prefs.profile;
                *prefs = Prefs::default();
                prefs.profile = slot;
                self.viewport.invalidate();
            }
        }
    }
}
