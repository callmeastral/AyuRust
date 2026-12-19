//! Async I/O for Telegram lives on its own Tokio runtime. The window only
//! receives immutable results tagged with the request that created them.
mod auth;
pub(crate) use auth::sample_qr;
pub mod convert;
pub mod download;
mod health;
mod ops;
mod order;
mod protocol;
mod registration;
mod updates;
pub(crate) use ops::stream_sample;
pub(crate) use ops::{blur_image, decode as decode_image, read_picture, save_bench};
pub use protocol::*;

use crate::{session::Vault, storage::Profile};
use anyhow::{Context, Result};
use eframe::egui::Context as UiContext;
use grammers_client::{
    Client, InvocationError, SenderPool,
    peer::Peer,
    sender::{ConnectionParams, UpdatesConfiguration},
};
use grammers_session::{Session, types::PeerInfo};
use std::{
    sync::{Arc, mpsc as stdq},
    time::Duration,
};
use tokio::{
    sync::{Semaphore, mpsc, oneshot},
    task::JoinSet,
    time::{interval, timeout},
};

#[derive(Clone)]
struct Mailbox {
    tx: stdq::Sender<Event>,
    ctx: UiContext,
}
impl Mailbox {
    fn emit(&self, event: Event) {
        if self.tx.send(event).is_ok() {
            self.ctx.request_repaint();
        }
    }
}

pub struct Bridge {
    commands: mpsc::Sender<Command>,
    events: stdq::Receiver<Event>,
    thread: Option<std::thread::JoinHandle<()>>,
    cancel: Option<oneshot::Sender<()>>,
}
impl Bridge {
    #[cfg(test)]
    pub(crate) fn fixture() -> (Self, stdq::Sender<Event>, mpsc::Receiver<Command>) {
        let (tx, events) = stdq::channel();
        let (commands, rx) = mpsc::channel(192);
        let (cancel, stop) = oneshot::channel::<()>();
        let thread = Some(std::thread::spawn(move || {
            let _ = stop.blocking_recv();
        }));
        (
            Self {
                commands,
                events,
                cancel: Some(cancel),
                thread,
            },
            tx,
            rx,
        )
    }
    pub fn start(
        ctx: &UiContext,
        profile: Profile,
        keys: Keys,
        how: Login,
        previous: Option<Self>,
    ) -> Result<Self> {
        let (commands, mut rx) = mpsc::channel(192);
        let (tx, events) = stdq::channel();
        let (cancel, mut stop) = oneshot::channel();
        let ui = Mailbox {
            tx,
            ctx: ctx.clone(),
        };
        let thread = std::thread::Builder::new()
            .name("ayu-telegram".into())
            .stack_size(8 * 1024 * 1024)
            .spawn(move || {
                let result = (|| -> Result<()> {
                    // A cancelled challenge can still hold the slot lock briefly.
                    // Join on this worker, never on the frame thread.
                    if let Some(mut old) = previous
                        && let Some(worker) = old.thread.take()
                    {
                        let _ = worker.join();
                    }
                    if !matches!(stop.try_recv(), Err(oneshot::error::TryRecvError::Empty)) {
                        return Ok(());
                    }
                    let _guard = profile.lock()?;
                    let rt = tokio::runtime::Builder::new_multi_thread()
                        .worker_threads(3)
                        .thread_stack_size(6 * 1024 * 1024)
                        .thread_name("ayu-io")
                        .enable_all()
                        .build()?;
                    let outcome = rt.block_on(run(&profile, keys, how, &mut rx, &ui, stop));
                    rt.shutdown_timeout(Duration::from_secs(2));
                    outcome
                })();
                if let Err(e) = result {
                    ui.emit(Event::Failed(describe_error(&e)));
                }
            })?;
        Ok(Self {
            commands,
            events,
            thread: Some(thread),
            cancel: Some(cancel),
        })
    }
    pub fn send(&self, command: Command) -> bool {
        self.commands.try_send(command).is_ok()
    }
    pub fn recv(&self) -> Option<Event> {
        self.events.try_recv().ok()
    }
    pub fn ended(&self) -> bool {
        self.thread.as_ref().is_none_or(|h| h.is_finished())
    }
    pub(crate) fn cancel(&mut self) {
        if let Some(tx) = self.cancel.take() {
            let _ = tx.send(());
        }
    }
    pub fn shutdown(&mut self) {
        self.cancel();
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}
impl Drop for Bridge {
    fn drop(&mut self) {
        self.cancel();
    }
}

fn describe_error(err: &anyhow::Error) -> String {
    if let Some(inv) = err.downcast_ref::<InvocationError>() {
        if let InvocationError::Rpc(rpc) = inv {
            return match rpc.name.as_str() {
                "BOT_INLINE_DISABLED" | "BOT_INVALID" => {
                    "У этого бота нет встроенного поиска".into()
                }
                "BOT_INLINE_GEO_REQUIRED" => "Боту нужна геопозиция. AyuRust её не передаёт".into(),
                "BOT_RESPONSE_TIMEOUT" => "Бот не успел ответить. Повторите поиск".into(),
                "QUERY_ID_INVALID" | "INLINE_RESULT_EXPIRED" | "RESULT_ID_INVALID" => {
                    "Результат устарел. Повторите поиск".into()
                }
                "TOPIC_TITLE_EMPTY" | "TOPIC_TITLE_INVALID" => "Проверьте название темы".into(),
                "TOPIC_ID_INVALID" | "TOPIC_DELETED" | "TOPIC_NOT_MODIFIED" => "Обновите список тем".into(),
                "TOPIC_CLOSED" => "В эту тему больше нельзя писать".into(),
                "PINNED_TOO_MUCH" => "Достигнут лимит закреплений. Сначала открепите другой элемент".into(),
                "RANDOM_ID_DUPLICATE" => {
                    "Telegram уже обрабатывает эту отправку. Проверьте чат перед повтором".into()
                }
                "TO_LANG_INVALID" => "Telegram не поддерживает этот язык перевода".into(),
                "TRANSLATE_REQ_QUOTA_EXCEEDED" => "Сервис перевода Telegram перегружен. Повторите позже".into(),
                "TRANSLATIONS_DISABLED" => "Для этого чата перевод Telegram недоступен".into(),
                "TRANSLATION_TIMEOUT" | "TRANSLATE_REQ_FAILED" => "Не удалось получить перевод. Попробуйте ещё раз".into(),
                "API_ID_INVALID" => "Telegram отклонил API ID или API hash".into(),
                "API_ID_PUBLISHED_FLOOD" => "Telegram ограничил этот API ID. Проверьте собственные данные на my.telegram.org/apps".into(),
                "AUTH_RESTART" | "AUTH_RESTART_WORKER" | "PHONE_CODE_HASH_EMPTY" | "PHONE_CODE_HASH_INVALID" => "Telegram просит начать вход заново. Проверьте номер и запросите код".into(),
                "PHONE_NUMBER_APP_SIGNUP_FORBIDDEN" => "Создайте аккаунт в официальном мобильном приложении Telegram".into(),
                "PHONE_NUMBER_INVALID" => "Проверьте номер с кодом страны".into(),
                "EMAIL_VERIFY_EXPIRED" | "PHONE_CODE_EXPIRED" => {
                    "Срок действия кода истёк. Запросите новый".into()
                }
                "UPDATE_APP_TO_LOGIN" => {
                    "Для входа обновите приложение или войдите по QR-коду".into()
                }
                "PHONE_NUMBER_BANNED" => "Номер заблокирован Telegram".into(),
                "PHONE_NUMBER_FLOOD" | "PHONE_PASSWORD_FLOOD" => {
                    "Слишком много попыток входа. Попробуйте позже".into()
                }
                "SESSION_REVOKED" | "AUTH_KEY_UNREGISTERED" | "SESSION_EXPIRED" => {
                    "Сессия завершена. Войдите заново".into()
                }
                "FLOOD_WAIT" | "SLOWMODE_WAIT" => {
                    format!("Повторите через {} с", rpc.value.unwrap_or(60))
                }
                "CHAT_SEND_PLAIN_FORBIDDEN" => "Отправка текста в этой группе запрещена".into(),
                "CHAT_SEND_PHOTOS_FORBIDDEN" => "В эту группу нельзя отправлять фотографии".into(),
                "CHAT_SEND_DOCS_FORBIDDEN" => "В эту группу нельзя отправлять файлы".into(),
                "CHAT_SEND_MEDIA_FORBIDDEN" => "Участникам этой группы запрещены вложения".into(),
                "CHAT_SEND_VOICES_FORBIDDEN" | "VOICE_MESSAGES_FORBIDDEN" => {
                    "Голосовые сообщения недоступны".into()
                }
                "SLOWMODE_MULTI_MSGS_DISABLED" => {
                    "В медленном режиме отправляйте сообщения по одному".into()
                }
                "ADMIN_RANK_EMOJI_NOT_ALLOWED" => {
                    "В подписи администратора нельзя использовать эмодзи".into()
                }
                "ADMIN_RANK_INVALID" => "Измените подпись администратора".into(),
                "USER_ADMIN_INVALID" | "USER_NOT_PARTICIPANT" => {
                    "Обновите список участников".into()
                }
                "BANNED_RIGHTS_INVALID" | "RIGHT_FORBIDDEN" => {
                    "Telegram отклонил выбранные права".into()
                }
                "CHAT_WRITE_FORBIDDEN" | "USER_BANNED_IN_CHANNEL" => {
                    "Нет права писать в этот чат".into()
                }
                "PHONE_NOT_OCCUPIED" | "PHONE_NUMBER_NOT_OCCUPIED" => {
                    "По этому номеру не удалось найти пользователя".into()
                }
                "INVITE_HASH_EXPIRED" | "INVITE_HASH_INVALID" | "INVITE_HASH_EMPTY" => {
                    "Ссылка недействительна или срок действия истёк".into()
                }
                "INVITE_REQUEST_SENT" => "Заявка отправлена администраторам".into(),
                "USER_ALREADY_PARTICIPANT" => "Этот пользователь уже состоит в чате".into(),
                "USER_PRIVACY_RESTRICTED" | "USER_NOT_MUTUAL_CONTACT" => {
                    "Настройки конфиденциальности не позволяют добавить пользователя".into()
                }
                "STORIES_TOO_MUCH" => "Достигнут лимит активных историй".into(),
                "STORY_SEND_FLOOD_WEEKLY" | "STORY_SEND_FLOOD_MONTHLY" => format!(
                    "Достигнут лимит историй. Повторите через {} ч",
                    rpc.value.unwrap_or(3600).div_ceil(3600)
                ),
                "STORY_PERIOD_INVALID" => "Этот срок публикации недоступен".into(),
                "STORY_ID_INVALID" => "История уже недоступна".into(),
                "CHANNELS_TOO_MUCH" => "Достигнут лимит каналов и групп".into(),
                "CHANNEL_PRIVATE" => "Чат закрыт или недоступен".into(),
                "PREMIUM_ACCOUNT_REQUIRED" | "PREMIUM_REQUIRED" => {
                    "Для этого действия нужен Telegram Premium".into()
                }
                "PRIVACY_VALUE_INVALID" | "PRIVACY_TOO_LONG" => {
                    "Telegram отклонил это правило. Проверьте тип доступа и исключения".into()
                }
                "FILTER_TITLE_EMPTY" | "FILTER_INCLUDE_EMPTY" | "FILTER_ID_INVALID" => {
                    "Проверьте название и содержимое папки".into()
                }
                "DIALOG_FILTERS_TOO_MUCH" | "FILTERS_TOO_MUCH" => {
                    "Достигнут лимит папок Telegram".into()
                }
                "SCHEDULE_STATUS_PRIVATE" => {
                    "Собеседник скрыл время посещения. Выберите дату отправки".into()
                }
                "SCHEDULE_TOO_MUCH" => {
                    "В очереди Telegram нет места. Удалите одну из запланированных отправок".into()
                }
                "SCHEDULE_DATE_TOO_LATE" | "SCHEDULE_DATE_INVALID" => {
                    "Проверьте дату отправки".into()
                }
                "SCHEDULE_BOT_NOT_ALLOWED" => "Отложенная отправка недоступна".into(),
                "STICKERSET_OWNER_ANONYMOUS"=>"Telegram не разрешил назначить набор, чтобы сохранить анонимность администратора".into(),
                "CHAT_ADMIN_REQUIRED" => "Нужны права администратора".into(),
                "WALLPAPER_INVALID"|"WALLPAPER_NOT_FOUND"=>"Фон недоступен. Обновите список или выберите другой".into(),
                "WALLPAPER_FILE_INVALID"|"WALLPAPER_MIME_INVALID"=>"Telegram не принял фотографию фона".into(),
                "BOOSTS_REQUIRED"|"CHAT_BOOST_REQUIRED"=>"Недостаточно голосов для этого оформления".into(),
                "QUOTE_TEXT_INVALID" | "QUOTE_TOO_LONG" => {
                    "Цитата изменилась или слишком длинная. Выделите фрагмент заново".into()
                }
                "CHAT_FORWARDS_RESTRICTED" => "Пересылка сообщений из этого чата запрещена".into(),
                "CHAT_TOO_BIG" => "Здесь слишком много участников для отметок прочтения".into(),
                "MSG_TOO_OLD" => "Срок хранения отметок прочтения истёк".into(),
                "BROADCAST_FORBIDDEN" => "В каналах список участников скрыт".into(),
                "POLL_VOTE_REQUIRED" => "Сначала выберите вариант в опросе".into(),
                "YOUR_PRIVACY_RESTRICTED" | "READ_DATE_PRIVACY_RESTRICTED" => {
                    "Время прочтения скрыто настройками приватности".into()
                }
                "WEBPAGE_NOT_FOUND" | "WEBPAGE_URL_INVALID" | "LINK_NOT_MODIFIED" => "Не удалось создать карточку этой ссылки. Выберите другой адрес или уберите предпросмотр".into(),
                "CHAT_SEND_WEBPAGE_FORBIDDEN" => "В этом чате запрещён предпросмотр ссылок".into(),
                "MESSAGE_NOT_MODIFIED" => "Сообщение не изменилось".into(),
                "MESSAGE_ID_INVALID" => "Сообщение уже недоступно".into(),
                "FILE_REFERENCE_EXPIRED" => "Вложение устарело. Обновите историю".into(),
                "USERNAME_NOT_OCCUPIED" | "USERNAME_INVALID" => {
                    "Пользователь или канал не найден".into()
                }
                _ => format!("Telegram · {}", rpc.name),
            };
        }
        return "Нет связи с Telegram. Проверьте подключение и прокси".into();
    }
    if err.is::<tokio::time::error::Elapsed>() {
        return "Время ожидания вышло. Проверьте сеть и повторите".into();
    }
    err.to_string().chars().take(220).collect()
}

async fn run(
    profile: &Profile,
    keys: Keys,
    how: Login,
    commands: &mut mpsc::Receiver<Command>,
    ui: &Mailbox,
    mut stop: oneshot::Receiver<()>,
) -> Result<()> {
    let policy = auth::attempt::Transport::default();
    if matches!(how, Login::Resume) {
        policy.connected();
    }
    let config = || ConnectionParams {
        retry_policy: Box::new(policy.clone()),
        device_model: "AyuRust Desktop".into(),
        app_version: env!("CARGO_PKG_VERSION").into(),
        lang_code: "ru".into(),
        proxy_url: (!keys.proxy.is_empty()).then(|| keys.proxy.clone()),
        ..Default::default()
    };
    // Never join a new login to a different, previously authorized account.
    // A failed connectivity check leaves the encrypted profile untouched.
    let vault = if matches!(how, Login::Resume) {
        Arc::new(Vault::load(profile, keys.id)?)
    } else {
        if profile.has_session() {
            let previous = Arc::new(Vault::load(profile, keys.id)?);
            let SenderPool { runner, handle, .. } =
                SenderPool::with_configuration(previous, keys.id, config());
            let check = Client::new(handle.clone());
            let task = tokio::spawn(runner.run());
            let valid = tokio::select! {
                _=&mut stop=>return Ok(()),
                res=timeout(Duration::from_secs(25),check.is_authorized())=>res??,
            };
            handle.quit();
            let _ = timeout(Duration::from_secs(1), task).await;
            anyhow::ensure!(
                !valid,
                "В профиле уже есть аккаунт. Восстановите подключение или выберите свободный профиль"
            );
        }
        Arc::new(Vault::fresh(keys.id))
    };
    let SenderPool {
        runner,
        handle,
        mut updates,
    } = SenderPool::with_configuration(vault.clone(), keys.id, config());
    let client = Client::new(handle.clone());
    let pool = tokio::spawn(runner.run());
    let mut login = auth::Auth {
        client: &client,
        vault: &vault,
        handle: &handle,
        keys: &keys,
        registration: Some(profile),
        ui,
        commands,
    };
    let started = tokio::select! {
        biased;
        _=&mut stop=>return Ok(()),
        result=login.authorize(how,&mut updates)=>result,
    };
    if let Err(e) = &started
        && let Some(at) = e
            .downcast_ref::<InvocationError>()
            .and_then(auth::attempt::deadline)
    {
        ui.emit(Event::LoginDelayed(at));
        return Ok(());
    }
    if !started? {
        return Ok(());
    }
    policy.connected();
    // Save the valid local session even if the first profile fetch times out.
    profile.write_private("app.bin", &keys)?;
    vault.checkpoint(profile)?;
    let user = tokio::select! {
        _=&mut stop=>return Ok(()),
        r=timeout(Duration::from_secs(25),client.get_me())=>r??,
    };
    let name = user.full_name();
    let auth = user
        .to_ref()
        .await
        .map_err(anyhow::Error::from_boxed)?
        .context("Нет информации о профиле")?;
    vault
        .cache_peer(PeerInfo::User {
            id: user.id().bare_id().context("Некорректный идентификатор")?,
            auth: Some(auth.auth),
            bot: Some(user.is_bot()),
            is_self: Some(true),
        })
        .await?;
    let me = convert::peer(&Peer::User(user));
    if keys.share(profile, true).is_err() {
        ui.emit(Event::Notice(
            "Не удалось сохранить параметры для других профилей".into(),
        ));
    }
    vault.checkpoint(profile)?;
    let rooms = ops::rooms::live::GroupAudio::new(!keys.proxy.is_empty());
    let voice_ui = ui.clone();
    let phone = crate::voip::Phone::new(
        client.clone(),
        vault.clone(),
        convert::id(auth.id),
        !keys.proxy.is_empty(),
        move |event| voice_ui.emit(Event::Voice(event)),
    );
    drop(keys);
    let mut stream = client
        .stream_updates(updates, UpdatesConfiguration { catch_up: true })
        .await
        .map_err(anyhow::Error::from_boxed)?;
    let service = ops::Service::new(client.clone(), vault.clone(), auth, me.premium);
    let local = profile.read_private("local.bin").map_err(|_| ());
    ui.emit(Event::Ready {
        me,
        name,
        local,
        slot: profile.slot,
    });
    let mut jobs = JoinSet::new();
    let mut pending = std::collections::HashMap::new();
    let mut abortable =
        std::collections::HashMap::<crate::model::Ticket, tokio::task::AbortHandle>::new();
    let mut transfers =
        std::collections::HashMap::<crate::model::Ticket, ops::UploadControl>::new();
    let order = order::Order::default();
    let pictures = Arc::new(Semaphore::new(4));
    // Queued/paused saves never occupy a playback or upload permit.
    let save_jobs = Arc::new(Semaphore::new(16));
    let media = Arc::new(Semaphore::new(3));
    let other = Arc::new(Semaphore::new(8));
    let mut save = interval(Duration::from_secs(20));
    save.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    save.tick().await;
    let mut logged_out = false;
    {
        let link = Arc::new(health::Link::new(ui));
        let incoming = updates::receive(&mut stream, ui, &phone, &rooms, &link);
        let monitor = link.monitor(&handle, vault.home_dc_id()?);
        tokio::pin!(incoming, monitor);
        loop {
            tokio::select! {
                _=&mut stop=>break,
                command=commands.recv()=>match command{
                    None=>break,
                    Some(Command::Voice(req))=>phone.request(req),
                    Some(Command::JoinRoom(req))=>rooms.join(service.clone(),ui.clone(),req),
                    Some(Command::Logout)=>{
                        rooms.shutdown().await;
                        let signout=tokio::select!{_=&mut stop=>break,r=timeout(Duration::from_secs(20),client.sign_out())=>r};
                        match signout {
                            Ok(Ok(_))=>{logged_out=true;break;}
                            Ok(Err(e))=>ui.emit(Event::SignedOutFailed(describe_error(&e.into()))),
                            Err(_)=>ui.emit(Event::SignedOutFailed("Telegram не подтвердил выход".into())),
                        }
                    }
                    Some(Command::CancelRead(id))=>{
                        if let Some(gate)=transfers.get(&id)&&!gate.cancel(){
                            ui.emit(Event::Notice("Файлы уже загружены. Подтверждаем отправку".into()));continue;
                        }
                        if let Some(handle)=abortable.remove(&id){handle.abort();}
                    }
                    Some(Command::Job(ticket,req))=>{
                        if jobs.len()>=128{
                            ui.emit(Event::Reply(ticket,Err("Слишком много одновременных запросов".into())));
                            continue;
                        }
                        let mut turn=order.reserve(ticket,&req);
                        let gate=match &req{
                            Request::Image(_)|Request::InlineThumb(_)=>pictures.clone(),
                            Request::Send{draft,..} if !draft.files.is_empty()=>media.clone(),
                            Request::Save(_)=>save_jobs.clone(),
                            Request::SendVoice{..}|Request::SendRound{..}|Request::Audio{..}|Request::Movie{..}|Request::PreviewClip{..}|Request::PreviewGif(_)|
                            Request::Story(StoryOp::Open(_)|StoryOp::Post(_))=>media.clone(),
                            _=>other.clone(),
                        };
                        let ui=ui.clone();
                        let mut svc=service.clone();
                        let upload=matches!(&req,Request::Send{draft,..} if !draft.files.is_empty())||matches!(&req,Request::SendRound{..});
                        if upload{
                            let token=ops::UploadControl::default();
                            transfers.insert(ticket,token.clone());
                            svc.transfer=Some(token);
                        }
                        let cancellable=req.cancellable()||upload;
                        if upload||matches!(req,Request::Story(StoryOp::Open(_))|Request::Movie{..}|Request::Save(_)|Request::Audio{..}){svc.progress=Some((ticket,ui.clone()));}
                        let link=link.clone();
                        let task=jobs.spawn(async move{
                            if let Some(t)=&mut turn{t.wait().await?;}
                            let Ok(_permit)=gate.acquire().await else{return Err("Запрос отменён".into());};
                            let delay=match &req{
                                Request::Send{draft,..} if !draft.files.is_empty()=>3600,
                                Request::Save(_)=>86400,
                                Request::SendVoice{..}|Request::SendRound{..}=>3600,
                                Request::Story(StoryOp::Open(_))|Request::Audio{..}|Request::Movie{..}=>480,
                                Request::Dialogs=>240,
                                Request::Story(StoryOp::Post(_))|Request::Card{..}|Request::PreviewClip{..}|Request::PreviewGif(_)=>120,
                                _=>45,
                            };
                            let destination=req.posting_to();
                            let checks_home=health::checks_home(&req);
                            let r=timeout(Duration::from_secs(delay),svc.execute(req,&ui)).await;
                            match &r {
                                Ok(Ok(_)) if checks_home=>link.received(),
                                Ok(Err(err)) if health::transport_error(err)=>link.suspect(),
                                Err(_) if checks_home=>link.suspect(),
                                _=>{}
                            }
                            if let (Some(chat),Ok(Err(error)))=(destination,&r)
                                && let Some(InvocationError::Rpc(rpc))=error.downcast_ref::<InvocationError>()
                                && rpc.name=="SLOWMODE_WAIT" {
                                ui.emit(Event::WaitBeforeSend(chat,rpc.value.unwrap_or(60)));
                            }
                            drop(turn);
                            match r {
                                Ok(res)=>res.map_err(|e|describe_error(&e)),
                                Err(_)=>Err("Ответ не получен вовремя. Проверьте результат перед повтором".into()),
                            }
                        });
                        pending.insert(task.id(),ticket);
                        if cancellable{abortable.insert(ticket,task);}
                    }
                    _=>()
                },
                result=&mut incoming=>return result,
                result=&mut monitor=>return result,
                _=save.tick()=>{
                    let v=vault.clone();
                    let p=profile.clone();
                    if !matches!(tokio::task::spawn_blocking(move||v.checkpoint(&p)).await,Ok(Ok(()))){
                        ui.emit(Event::Notice("Не получилось сохранить состояние сессии".into()));
                    }
                },
                Some(res)=jobs.join_next_with_id(),if !jobs.is_empty()=>{
                    let (id,result)=match res{
                        Ok(value)=>value,
                        Err(error) if error.is_cancelled()=>(error.id(),Err("Загрузка отменена".into())),
                        Err(error)=>(error.id(),Err("Фоновая операция прервалась. Проверьте результат перед повтором".into())),
                    };
                    if let Some(ticket)=pending.remove(&id){transfers.remove(&ticket);abortable.remove(&ticket);ui.emit(Event::Reply(ticket,result));}
                }
            }
        }
    }
    jobs.abort_all();
    rooms.shutdown().await;
    if logged_out {
        profile.forget_session()?;
        ui.emit(Event::SignedOut);
    } else {
        let _ = stream.sync_update_state().await;
        vault.checkpoint(profile)?;
    }
    handle.quit();
    let _ = timeout(Duration::from_secs(1), pool).await;
    Ok(())
}
