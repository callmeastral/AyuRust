//! Lifecycle for a single, explicitly accepted group voice connection.
//! The audio worker owns no account object. Only the Telegram task can join,
//! update mute state or leave, and only for the selected chat and identity.
use super::*;
use crate::voip::room::{
    Control, Display, Engine, Feedback, Join, Phase, Presentation, RoomOffer, Server, Source,
};
use std::{collections::HashMap, sync::Mutex, time::Instant};
use tokio::{
    sync::mpsc,
    time::{MissedTickBehavior, interval, timeout},
};
mod comments;
mod connected;
mod roster;
mod stream;

impl Service {
    pub(super) async fn room_identities(&self, peer: PeerRef) -> Result<Vec<Chat>> {
        let te::phone::JoinAsPeers::Peers(actors) = self
            .client
            .invoke(&tf::phone::GetGroupCallJoinAs { peer: peer.into() })
            .await?;
        let mut people = self.peers_from(actors.users, actors.chats).await?;
        let me = convert::id(self.me.id);
        let list: Vec<_> = actors
            .peers
            .iter()
            .filter_map(participant_id)
            .filter(|id| *id == me || *id < 0)
            .filter_map(|key| people.remove(&key))
            .collect();
        ensure!(!list.is_empty(), "Нет доступных профилей для входа");
        Ok(list)
    }
}
struct Owner {
    ctl: Control,
    id: i64,
    actor: ChatId,
    tx: mpsc::Sender<RoomPulse>,
    task: tokio::task::JoinHandle<()>,
}
impl Drop for Owner {
    fn drop(&mut self) {
        self.ctl.stop();
        self.task.abort();
    }
}
pub(in crate::telegram) struct GroupAudio {
    blocked: bool,
    active: Mutex<Option<Owner>>,
}
impl GroupAudio {
    pub(in crate::telegram) fn new(blocked: bool) -> Self {
        Self {
            blocked,
            active: Mutex::new(None),
        }
    }
    pub(in crate::telegram) fn join(&self, service: Service, ui: Mailbox, req: Join) {
        let mut active = self.active.lock().unwrap_or_else(|e| e.into_inner());
        let control = req.control.clone();
        if self.blocked
            || control.stopped()
            || active.as_ref().is_some_and(|o| !o.task.is_finished())
        {
            control.notice(if self.blocked {
                "Звонки отключены при SOCKS5"
            } else {
                "Предыдущий звонок ещё завершается"
            });
            control.stop();
            ui.ctx.request_repaint();
            return;
        }
        let (tx, rx) = mpsc::channel(128);
        let id = req.id;
        let actor = req.actor;
        let task = tokio::spawn(async move {
            let ctl = req.control.clone();
            let mut driver = Driver {
                service,
                ui,
                req,
                rx,
                reason: "Не удалось загрузить данные видеочата",
            };
            let result = driver.run().await;
            if !ctl.stopped() && result.is_err() {
                ctl.notice(driver.reason);
            }
            ctl.stop();
            driver.ui.ctx.request_repaint();
        });
        *active = Some(Owner {
            ctl: control,
            id,
            actor,
            tx,
            task,
        });
    }
    pub(in crate::telegram) fn update(&self, event: &RoomPulse) {
        let active = self.active.lock().unwrap_or_else(|e| e.into_inner());
        let Some(o) = active
            .as_ref()
            .filter(|o| o.id == event.id && !o.ctl.stopped())
        else {
            return;
        };
        // Revoke capture even if the actor is waiting for a network response.
        match &event.change {
            RoomChange::End => {
                o.ctl.notice("Видеочат завершён");
                o.ctl.stop();
                return;
            }
            RoomChange::Info(i) => {
                o.ctl.observe_recording(i.version, i.recording);
                o.ctl.panel().observe(i.access());
                if !i.can_start_video && o.ctl.wants_camera() {
                    o.ctl.allow_camera(false);
                }
            }
            RoomChange::Guests { changes, .. } => {
                for (m, left, _) in changes {
                    if m.peer == o.actor && (*left || m.muted) {
                        if *left || !m.can_unmute {
                            o.ctl.permission(false)
                        } else if o.ctl.wants_mic() {
                            o.ctl.speak(false)
                        }
                    }
                }
            }
            _ => (),
        }
        if o.tx.try_send(event.clone()).is_err() {
            o.ctl.notice("Связь с видеочатом прервалась");
            o.ctl.stop();
        }
    }
    pub(in crate::telegram) async fn shutdown(&self) {
        let owner = self.active.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(mut o) = owner {
            o.ctl.stop();
            let _ = timeout(Duration::from_secs(3), &mut o.task).await;
        }
    }
}
fn updates(u: &te::Updates) -> &[te::Update] {
    match u {
        te::Updates::Updates(v) => &v.updates,
        te::Updates::Combined(v) => &v.updates,
        te::Updates::UpdateShort(v) => std::slice::from_ref(&v.update),
        _ => &[],
    }
}
fn params(u: &te::Updates, presentation: bool) -> Result<&str> {
    let raw = updates(u)
        .iter()
        .find_map(|v| match v {
            te::Update::GroupCallConnection(c) if c.presentation == presentation => {
                let te::DataJson::Json(data) = &c.params;
                Some(&data.data)
            }
            _ => None,
        })
        .context("Нет данных голосового сервера")?;
    ensure!(raw.len() <= 131072, "Слишком большой ответ сервера");
    Ok(raw)
}
fn parse_join(u: &te::Updates, presentation: bool) -> Result<Server> {
    Server::parse(params(u, presentation)?)
}
struct Driver {
    service: Service,
    ui: Mailbox,
    req: Join,
    rx: mpsc::Receiver<RoomPulse>,
    reason: &'static str,
}
struct Details {
    comments: crate::voip::room::comments::Access,
    moderator: bool,
    rtmp: bool,
    stream_dc: Option<i32>,
    call: te::InputGroupCall,
    actor: te::InputPeer,
    members: Vec<RoomMember>,
    video: bool,
    version: i32,
}
impl Driver {
    fn ctl(&self) -> &Control {
        &self.req.control
    }
    fn phase(&self, p: Phase) {
        self.ctl().set_phase(p);
        self.ui.ctx.request_repaint();
    }
    fn notice(&self, s: &'static str) {
        self.ctl().notice(s);
        self.ui.ctx.request_repaint();
    }
    async fn fresh(&self) -> Result<Details> {
        let mut a = self.service.room_access(self.req.chat).await?;
        self.service.room_info(&mut a, LIMIT).await?;
        let info = a
            .page
            .info
            .as_ref()
            .filter(|v| v.id == self.req.id && v.scheduled.is_none())
            .context("Встреча недоступна")?;
        if info.recording && !self.ctl().recording() {
            self.ctl()
                .notice("Встреча уже записывается. Проверьте условия и войдите ещё раз");
            self.ctl().stop();
            bail!("Условия подключения изменились");
        }
        self.ctl().observe_recording(info.version, info.recording);
        self.ctl().allow_camera(info.can_start_video);
        let call = a.input()?;
        let actors = self.service.room_identities(a.peer).await?;
        ensure!(
            actors.iter().any(|p| p.id == self.req.actor),
            "Этот профиль больше недоступен"
        );
        let actor = if self.req.actor == convert::id(self.service.me.id) {
            te::InputPeer::PeerSelf
        } else {
            self.service.peer(self.req.actor).await?.into()
        };
        let members = a.page.guests.into_iter().map(|g| g.state).collect();
        Ok(Details {
            comments: info.access(),
            moderator: a.page.manage,
            rtmp: info.rtmp,
            stream_dc: a.stream_dc,
            call,
            actor,
            members,
            version: info.version,
            video: info.can_start_video && !info.rtmp,
        })
    }
    async fn run(&mut self) -> Result<()> {
        for attempt in 0..=2 {
            if !self.ctl().unified() {
                self.ctl().select_stream(None);
            }
            self.reason = "Видеочат изменился или выбранный профиль недоступен";
            let (details, options) = tokio::join!(
                timeout(Duration::from_secs(18), self.fresh()),
                self.comment_options()
            );
            let details = details??;
            if self.ctl().stopped() {
                return Ok(());
            }
            ensure!(
                !self.ctl().unified() || details.rtmp,
                "Режим эфира изменился"
            );
            let reserve = details.video;
            let (audio, mut data) =
                tokio::task::spawn_blocking(move || Engine::prepare(reserve)).await??;
            let source = audio.source;
            if self.ctl().stopped() {
                return Ok(());
            }
            let join = tf::phone::JoinGroupCall {
                muted: true,
                video_stopped: true,
                call: details.call.clone(),
                join_as: details.actor.clone(),
                invite_hash: None,
                public_key: None,
                block: None,
                params: tt::DataJson {
                    data: std::mem::take(&mut *data),
                }
                .into(),
            };
            self.reason = "Не удалось подключиться к видеочату";
            let joined = timeout(Duration::from_secs(14), self.service.client.invoke(&join)).await;
            let result = match joined {
                Ok(Ok(u)) if !self.ctl().stopped() => {
                    self.connected_with_comments(&details, u, audio, options)
                        .await
                }
                Ok(Ok(_)) => Ok(false),
                Ok(Err(_)) => bail!("Вход в видеочат отклонён"),
                Err(_) => Err(anyhow::anyhow!("Долгое ожидание")),
            };
            self.ctl().permission(false);
            let leave = tf::phone::LeaveGroupCall {
                call: details.call,
                source,
            };
            let _ = timeout(Duration::from_secs(3), self.service.client.invoke(&leave)).await;
            if !result? || self.ctl().stopped() {
                return Ok(());
            }
            if attempt == 2 {
                break;
            }
            self.phase(Phase::Reconnecting);
        }
        self.reason = "Не удалось восстановить связь с видеочатом";
        bail!("Повторное подключение не удалось")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn main_transport_and_presentation_never_share_the_same_answer() {
        for presentation in [true, false] {
            let payload = serde_json::json!({"transport":{
                "ufrag":"testgroup","pwd":"012345678901234567890123",
                "fingerprints":[{"hash":"sha-256","fingerprint": (["AB";32].join(":"))}],
                "candidates":[{"ip":"149.154.167.51","port":443,"protocol":"udp","component":1}]
            }});
            let reply = te::Updates::UpdateShort(tt::UpdateShort {
                date: 1,
                update: tt::UpdateGroupCallConnection {
                    presentation,
                    params: tt::DataJson {
                        data: payload.to_string(),
                    }
                    .into(),
                }
                .into(),
            });
            assert!(parse_join(&reply, presentation).is_ok());
            assert!(parse_join(&reply, !presentation).is_err());
        }
    }
}
