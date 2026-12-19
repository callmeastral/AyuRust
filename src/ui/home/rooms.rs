//! A video chat is scoped to a peer and a concrete call id. Merely opening
//! this sheet only performs a read. A call may end and be replaced at any time.
use super::*;
use crate::telegram::{
    Guest, RoomAction, RoomChange, RoomCmd, RoomInfo, RoomMember, RoomPage, RoomPulse,
    valid_room_time, valid_room_title,
};
mod camera;
mod comments;
mod demo;
mod panel;
mod sharing;
mod sound;
mod stage;
mod updates;

#[derive(Default)]
pub(super) struct Rooms {
    view: Option<View>,
    live: Option<sound::Session>,
    writing: Option<(Ticket, ChatId)>,
    demo: HashMap<ChatId, RoomPage>,
    known: HashMap<ChatId, i64>,
}
#[derive(Default)]
struct View {
    chat: ChatId,
    page: Option<RoomPage>,
    pending: Option<Ticket>,
    stale: bool,
    error: String,
    mode: Mode,
    name: String,
    when: String,
    scroll: Scroll,
    updates: updates::Changes,
    choice: sound::Choice,
    stage: Option<stage::Stage>,
    comments: comments::Overlay,
    device: camera::Device,
    sharing: sharing::Select,
    host: isize,
}
#[derive(Default, Clone, PartialEq, Eq)]
enum Mode {
    #[default]
    List,
    Choose,
    Create(bool),
    Rename,
    Confirm(RoomAction),
}
pub(super) fn label(c: &Chat) -> &'static str {
    if c.kind == Kind::Channel {
        "Трансляция"
    } else {
        "Видеочат группы"
    }
}
fn at_time(stamp: i32) -> String {
    chrono::DateTime::from_timestamp(stamp.into(), 0)
        .map(|d| {
            d.with_timezone(&chrono::Local)
                .format("%d.%m.%Y %H:%M")
                .to_string()
        })
        .unwrap_or_default()
}
fn parse_time(raw: &str, now: i64) -> Result<i32, &'static str> {
    let stamp = chrono::NaiveDateTime::parse_from_str(raw.trim(), "%d.%m.%Y %H:%M")
        .ok()
        .and_then(|d| d.and_local_timezone(chrono::Local).single())
        .and_then(|d| i32::try_from(d.timestamp()).ok())
        .ok_or("Проверьте дату и местное время")?;
    valid_room_time(stamp, now)
        .then_some(stamp)
        .ok_or("Укажите время в пределах следующих 8 дней")
}
impl View {
    fn cmd(&self, action: RoomAction) -> RoomCmd {
        RoomCmd {
            chat: self.chat,
            id: self.page.as_ref().and_then(RoomPage::id),
            action,
        }
    }
    fn back(&mut self) -> bool {
        if self.mode == Mode::List && self.comments.back() {
            return true;
        }
        if self.sharing.cancel() {
            return true;
        }
        if self.device.prompt.take().is_some() {
            return true;
        }
        if self.stage.as_mut().is_some_and(stage::Stage::unfocus) || self.stage.take().is_some() {
            return true;
        }
        if self.pending.is_some() {
            return false;
        }
        self.mode = match self.mode {
            Mode::List => return false,
            Mode::Confirm(RoomAction::Create { at, .. }) => Mode::Create(at.is_some()),
            Mode::Confirm(RoomAction::Rename { .. }) => Mode::Rename,
            _ => Mode::List,
        };
        if !self.stale {
            self.error.clear();
        }
        true
    }
    fn setup(&mut self, later: bool) {
        self.mode = Mode::Create(later);
        self.error.clear();
        self.name.clear();
        self.when = (chrono::Local::now() + chrono::Duration::hours(1))
            .format("%d.%m.%Y %H:%M")
            .to_string();
    }
    fn review_text(&mut self) -> Result<(), &'static str> {
        let title = self.name.trim().to_owned();
        if !valid_room_title(&title) {
            return Err("Введите название до 64 символов");
        }
        let action = match self.mode {
            Mode::Create(later) => RoomAction::Create {
                title,
                at: if later {
                    Some(parse_time(&self.when, chrono::Utc::now().timestamp())?)
                } else {
                    None
                },
            },
            Mode::Rename => {
                let v = self
                    .page
                    .as_ref()
                    .and_then(|p| p.info.as_ref())
                    .ok_or("Разговор завершён")?;
                if title == v.title {
                    return Err("Введите новое название");
                }
                RoomAction::Rename {
                    from: v.title.clone(),
                    to: title,
                }
            }
            _ => return Err("Откройте редактор заново"),
        };
        self.error.clear();
        self.mode = Mode::Confirm(action);
        Ok(())
    }
}
impl Desk {
    pub(super) fn room_allowed(&self, c: &Chat, prefs: &Prefs) -> bool {
        !prefs.streamer
            && !self.obscured
            && !self.checking_out
            && matches!(c.kind, Kind::Group | Kind::Channel)
            && !c.left
            && c.id < 0
    }
    fn room_current(&self, chat: ChatId, prefs: &Prefs) -> bool {
        self.active == Some(chat)
            && matches!(self.sheet,Sheet::Room(c) if c==chat)
            && self
                .chats
                .get(&chat)
                .is_some_and(|c| self.room_allowed(c, prefs))
    }
    pub(super) fn open_room(&mut self, chat: ChatId, prefs: &Prefs) {
        if self.active != Some(chat)
            || !self
                .chats
                .get(&chat)
                .is_some_and(|c| self.room_allowed(c, prefs))
        {
            return;
        }
        if self.rooms.writing.is_some() {
            self.notify("Изменения видеочата ещё сохраняются");
            return;
        }
        self.close_room();
        self.sheet = Sheet::Room(chat);
        self.rooms.view = Some(View {
            chat,
            ..Default::default()
        });
        self.room_request(RoomAction::Inspect, prefs);
    }
    pub(super) fn room_back(&mut self) -> bool {
        self.rooms.view.as_mut().is_some_and(View::back)
    }
    fn close_room(&mut self) {
        if let Some(t) = self.rooms.view.take().and_then(|v| v.pending)
            && self.rooms.writing.is_none_or(|v| v.0 != t)
        {
            self.cancel_read(t);
        }
        if matches!(self.sheet, Sheet::Room(_)) {
            self.sheet = Sheet::None;
        }
    }
    fn update_room_mark(&mut self, chat: ChatId, id: Option<i64>) {
        if let Some(c) = self.chats.get_mut(&chat) {
            c.room_active = id.is_some();
            if let Some(id) = id {
                self.rooms.known.insert(chat, id);
            } else {
                self.rooms.known.remove(&chat);
            }
        }
    }
    fn room_request(&mut self, action: RoomAction, prefs: &Prefs) {
        let Some(v) = self.rooms.view.as_ref() else {
            return;
        };
        if !self.room_current(v.chat, prefs) || v.pending.is_some() || self.rooms.writing.is_some()
        {
            return;
        }
        let cmd = v.cmd(action);
        if !matches!(cmd.action, RoomAction::Inspect)
            && (v.stale
                || v.page
                    .as_ref()
                    .is_none_or(|p| !cmd.valid(p, chrono::Utc::now().timestamp()))
                || (!cmd.read()
                    && !matches!(cmd.action, RoomAction::Subscribe { .. })
                    && v.mode != Mode::Confirm(cmd.action.clone())))
        {
            self.notify("Данные изменились. Обновите видеочат");
            return;
        }
        let write = !cmd.read();
        let ticket = self.request(Request::Room(Box::new(cmd)));
        if let Some(v) = &mut self.rooms.view {
            if write {
                self.rooms.writing = Some((ticket, v.chat))
            }
            v.pending = Some(ticket);
            v.error.clear();
        }
    }
    pub(super) fn room_tick(&mut self, ctx: &Context, prefs: &Prefs) {
        let Some(v) = self.rooms.view.as_ref() else {
            return;
        };
        if !self.room_current(v.chat, prefs) {
            self.close_room();
            return;
        }
        if v.pending.is_none()
            && let Some(deadline) = v.updates.deadline()
        {
            if let Some(left) = deadline.checked_duration_since(Instant::now()) {
                ctx.request_repaint_after(left);
            } else if let Some(v) = self.rooms.view.as_mut() {
                v.updates.reset_wait();
                self.room_request(RoomAction::Inspect, prefs);
            }
        }
    }
    pub(super) fn room_result(
        &mut self,
        ticket: Ticket,
        cmd: RoomCmd,
        result: Result<Reply, String>,
        ctx: &Context,
        prefs: &Prefs,
    ) {
        let chat = cmd.chat;
        if !cmd.read() {
            if self.rooms.writing != Some((ticket, chat)) {
                return;
            }
            self.rooms.writing = None;
        }
        if !self.room_current(chat, prefs)
            || !self
                .rooms
                .view
                .as_ref()
                .is_some_and(|v| v.chat == chat && v.pending == Some(ticket))
        {
            if !cmd.read() && !prefs.streamer && !self.obscured {
                self.notify(if result.is_ok() {
                    "Изменения видеочата приняты"
                } else {
                    "Изменение видеочата не подтверждено"
                });
            }
            return;
        }
        if let Some(live) = &self.rooms.live
            && live.join.chat == chat
            && (matches!(
                (&cmd.action, &result),
                (RoomAction::End { .. }, Ok(Reply::RoomApplied))
            ) && cmd.id == Some(live.join.id)
                || matches!((&cmd.action,&result),(RoomAction::Inspect,Ok(Reply::Room(p))) if p.chat==chat && p.id()!=Some(live.join.id) && cmd.id==Some(live.join.id)))
        {
            self.stop_room_audio();
        }
        let Some(v) = self.rooms.view.as_mut() else {
            return;
        };
        v.pending = None;
        match (cmd.action, result) {
            (RoomAction::Inspect, Ok(Reply::Room(p))) if p.chat == chat => {
                let next = p.id();
                if v.updates.ended.is_some_and(|id| Some(id) == next) {
                    v.updates.refetch();
                    return;
                }
                if v.page.as_ref().is_none_or(|p| p.id() != next) {
                    v.scroll.jump(0.);
                    v.mode = Mode::List;
                }
                if let Some(old) = &v.page
                    && let (Some(before), Some(after)) = (&old.info, &p.info)
                    && before.id == after.id
                    && before.version > after.version
                {
                    v.updates.refetch();
                    return;
                }
                if !p.manage
                    && !matches!(
                        v.mode,
                        Mode::Choose | Mode::Confirm(RoomAction::Comments { .. })
                    )
                    || matches!(&v.mode,Mode::Confirm(a) if !v.cmd(a.clone()).valid(&p,chrono::Utc::now().timestamp()))
                {
                    v.mode = Mode::List;
                }
                if let Some(live) = self
                    .rooms
                    .live
                    .as_ref()
                    .filter(|l| l.join.chat == chat && Some(l.join.id) == next)
                    && let Some(i) = p.info.as_ref()
                {
                    live.join.control.panel().observe(i.access());
                }
                v.page = Some(*p);
                v.stale = false;
                v.updates.loaded();
                self.update_room_mark(chat, next);
            }
            (RoomAction::More { offset, .. }, Ok(Reply::Room(p))) => {
                if !v.page.as_mut().is_some_and(|old| old.merge(&offset, *p)) {
                    v.updates.refetch();
                }
            }
            (RoomAction::Identities, Ok(Reply::RoomActors(mut people, preferred)))
                if !people.is_empty()
                    && v.page.as_ref().and_then(RoomPage::id) == cmd.id
                    && !v.stale =>
            {
                if let Some(user) = people.iter_mut().find(|p| p.id == self.me) {
                    user.title = self.name.clone();
                    user.kind = Kind::User;
                }
                v.choose_identity(people, preferred, self.me);
            }
            (RoomAction::Invite, Ok(Reply::RoomInvite(url)))
                if v.page.as_ref().and_then(RoomPage::id) == cmd.id && !v.stale =>
            {
                ctx.copy_text(url);
                self.notify("Ссылка на видеочат скопирована");
            }
            (_, Ok(Reply::RoomApplied)) => {
                v.mode = Mode::List;
                v.stale = true;
                v.updates.reset_wait();
                self.room_request(RoomAction::Inspect, prefs);
            }
            (_, result) => {
                v.updates.reset_wait();
                v.stale = true;
                v.mode = Mode::List;
                v.error = result
                    .err()
                    .unwrap_or_else(|| "Обновите данные видеочата".into());
            }
        }
        ctx.request_repaint();
    }
}

#[cfg(test)]
impl Desk {
    pub(super) fn viewed_room(&self) -> Option<&RoomPage> {
        self.rooms.view.as_ref()?.page.as_ref()
    }
    pub(super) fn room_confirming(&self) -> bool {
        self.rooms
            .view
            .as_ref()
            .is_some_and(|v| matches!(v.mode, Mode::Confirm(_)))
    }
}
