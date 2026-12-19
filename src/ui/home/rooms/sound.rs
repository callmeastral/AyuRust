use super::*;
use crate::voip::room::{Control, Join, Phase};
mod bar;
mod choose;

pub(super) struct Session {
    pub(super) join: Join,
    queued: bool,
    pub(super) name: String,
}
#[derive(Default)]
pub(super) struct Choice {
    users: Vec<Chat>,
    selected: usize,
    positioned: bool,
    scroll: Scroll,
}
pub(super) enum Gate {
    Reason(&'static str),
    Open,
    Live(Control),
}

impl Desk {
    pub(in crate::ui::home) fn group_audio(&self) -> bool {
        self.rooms.live.is_some()
    }
    #[cfg(test)]
    pub(in crate::ui::home) fn room_control(&self) -> Option<Join> {
        self.rooms.live.as_ref().map(|v| v.join.clone())
    }
    pub(in crate::ui::home) fn stop_room_audio(&mut self) {
        if let Some(live) = self.rooms.live.take() {
            live.join.control.stop();
        }
    }
    pub(super) fn room_gate(&self, chat: ChatId) -> Gate {
        if let Some(live) = &self.rooms.live
            && live.join.chat == chat
            && self
                .rooms
                .view
                .as_ref()
                .and_then(|v| v.page.as_ref())
                .and_then(RoomPage::id)
                == Some(live.join.id)
        {
            return Gate::Live(live.join.control.clone());
        }
        if self.in_call() {
            Gate::Reason("Сначала завершите текущий звонок")
        } else if self.voice.proxy {
            Gate::Reason("Вход со звуком недоступен при SOCKS5")
        } else if !self.offline() && !self.connected {
            Gate::Reason("Нет связи с Telegram")
        } else {
            Gate::Open
        }
    }
    pub(super) fn connect_room(&mut self, prefs: &Prefs) {
        let Some(v) = self.rooms.view.as_ref() else {
            return;
        };
        let chat = v.chat;
        if !self.room_current(chat, prefs)
            || v.mode != Mode::Choose
            || v.stale
            || v.pending.is_some()
            || !matches!(self.room_gate(chat), Gate::Open)
        {
            self.notify("Проверьте, доступен ли разговор");
            return;
        }
        let Some(page) = v.page.as_ref() else { return };
        let Some(info) = page.info.as_ref().filter(|i| i.scheduled.is_none()) else {
            return;
        };
        let Some(user) = v.choice.users.get(v.choice.selected) else {
            return;
        };
        let control = Control::new();
        let stream = info.rtmp;
        if stream {
            control.select_stream(Some(crate::voip::room::broadcast::Mode::Unified));
        }
        control.observe_recording(info.version, info.recording);
        let join = Join {
            chat,
            id: info.id,
            actor: user.id,
            control: control.clone(),
        };
        let name = if user.id == self.me {
            self.name.clone()
        } else {
            user.title.clone()
        };
        let demo = self.offline();
        if demo {
            control.panel().attach(
                crate::voip::room::comments::Setup {
                    actor: user.id,
                    moderator: page.manage,
                    permissions: info.access(),
                    limits: Default::default(),
                    clock: chrono::Utc::now().timestamp() as i32,
                    reactions: ["👍", "❤", "🔥", "👏", "😁", "🎉"]
                        .into_iter()
                        .map(String::from)
                        .collect(),
                },
                None,
            );
            control.set_phase(Phase::Live);
            control.set_video_support(true);
            if !stream {
                control.camera_support(true);
                control.allow_camera(info.can_start_video);
                control.permission(!page.broadcast);
            }
        }
        self.rooms.live = Some(Session {
            join,
            queued: !demo,
            name,
        });
        if let Some(v) = &mut self.rooms.view {
            v.mode = Mode::List;
            v.stage = stream.then(stage::Stage::grid);
            v.choice = Default::default();
        }
        self.stop_audio();
    }
    pub(in crate::ui::home) fn sync_room_audio(
        &mut self,
        ctx: &Context,
        prefs: &Prefs,
        bridge: Option<&Bridge>,
    ) {
        let Some(live) = self.rooms.live.as_ref() else {
            return;
        };
        let chat = live.join.chat;
        if self.obscured
            || self.checking_out
            || prefs.streamer
            || self.chats.get(&chat).is_none_or(|v| v.left)
        {
            self.stop_room_audio();
            self.close_room();
            return;
        }
        let demo = self.offline();
        let live = self.rooms.live.as_mut().unwrap();
        let ctl = &live.join.control;
        if demo && ctl.wants_camera() {
            ctl.confirm_camera(ctl.camera_intent());
        }
        if demo && ctl.wants_mic() {
            ctl.acknowledged(ctl.intent());
        }
        if std::mem::take(&mut live.queued)
            && !ctl.stopped()
            && !demo
            && bridge.is_none_or(|b| !b.send(Command::JoinRoom(live.join.clone())))
        {
            ctl.notice("Нет связи с Telegram");
            ctl.stop();
        }
        let notice = ctl.take_notice();
        if ctl.stopped() {
            self.stop_room_audio();
            if let Some(v) = self.rooms.view.as_mut().filter(|v| v.chat == chat) {
                v.updates.refetch();
            }
            ctx.request_repaint();
        }
        if let Some(text) = notice {
            self.notify(text);
        }
    }
}
impl View {
    pub(super) fn choose_identity(
        &mut self,
        users: Vec<Chat>,
        preferred: Option<ChatId>,
        me: ChatId,
    ) {
        let selected = users
            .iter()
            .position(|u| u.id == preferred.unwrap_or(me))
            .unwrap_or(0);
        self.choice = Choice {
            users,
            selected,
            ..Default::default()
        };
        self.mode = Mode::Choose;
    }
}
