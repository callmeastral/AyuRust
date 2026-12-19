//! Read / manage video chats attached to a group or channel. Access hashes
//! stay in the Telegram task. Only a full, freshly queried chat may authorize
//! a change. In particular we must not replace an unrelated active call.
use super::roster::participant_id;
use super::*;
pub(in crate::telegram) mod live;

const LIMIT: i32 = 64;

fn summary(v: &tt::GroupCall) -> RoomInfo {
    RoomInfo {
        id: v.id,
        version: v.version,
        title: v.title.clone().unwrap_or_default(),
        scheduled: v.schedule_date,
        subscribed: v.schedule_start_subscribed,
        count: v.participants_count.max(0) as usize,
        listeners_hidden: v.listeners_hidden,
        recording: v.record_start_date.is_some(),
        rtmp: v.rtmp_stream,
        messages: v.messages_enabled,
        messages_free: v.send_paid_messages_stars.unwrap_or(0) == 0,
        change_messages: v.can_change_messages_enabled,
        cameras: v.unmuted_video_count.unwrap_or_default().max(0) as usize,
        can_start_video: v.can_start_video && !v.min,
        join_muted: v.join_muted,
    }
}
fn track(data: Option<&te::GroupCallParticipantVideo>) -> Option<crate::voip::room::Track> {
    let te::GroupCallParticipantVideo::Video(data) = data?;
    if data.paused || data.endpoint.len() > 160 || data.source_groups.len() > 8 {
        return None;
    }
    let mut main: Option<&[i32]> = None;
    let mut pairs = Vec::new();
    for te::GroupCallParticipantVideoSourceGroup::Group(g) in &data.source_groups {
        match (g.semantics.as_str(), g.sources.as_slice()) {
            ("SIM", sources) if main.is_none() && (1..=4).contains(&sources.len()) => {
                main = Some(sources)
            }
            ("FID", [source, repair]) if pairs.iter().all(|(p, _)| p != source) => {
                pairs.push((*source, Some(*repair)))
            }
            ("FID" | "SIM", _) => return None,
            _ => {}
        }
    }
    let layers = if let Some(order) = main {
        order
            .iter()
            .map(|&id| {
                let repair = pairs
                    .iter()
                    .find_map(|&(src, rtx)| if src == id { rtx } else { None });
                (id, repair)
            })
            .collect()
    } else {
        pairs
    };
    let track = crate::voip::room::Track {
        endpoint: data.endpoint.clone(),
        layers,
    };
    track.valid().then_some(track)
}
fn member(v: &tt::GroupCallParticipant) -> Option<RoomMember> {
    Some(RoomMember {
        peer: participant_id(&v.peer)?,
        source: v.source,
        muted: v.muted,
        can_unmute: v.can_self_unmute,
        mine: v.is_self,
        hand: v.raise_hand_rating.is_some(),
        video: matches!(v.video,Some(te::GroupCallParticipantVideo::Video(ref g)) if !g.paused),
        presenting: matches!(v.presentation,Some(te::GroupCallParticipantVideo::Video(ref g)) if !g.paused),
        camera: track(v.video.as_ref()),
        screen: track(v.presentation.as_ref()),
        muted_here: v.muted_by_you,
        volume: v.volume.unwrap_or(10000).clamp(1, 20000) as u16,
    })
}
pub(in crate::telegram) fn pulse(event: &te::Update) -> Option<RoomPulse> {
    match event {
        te::Update::GroupCall(v) if !v.live_story => {
            let chat = v.peer.as_ref().and_then(participant_id);
            let (id, change) = match &v.call {
                te::GroupCall::Call(g) if !g.conference && g.min => (g.id, RoomChange::Refresh),
                te::GroupCall::Call(g) if !g.conference => (g.id, RoomChange::Info(summary(g))),
                te::GroupCall::Discarded(g) => (g.id, RoomChange::End),
                _ => return None,
            };
            Some(RoomPulse { chat, id, change })
        }
        te::Update::GroupCallParticipants(v) => {
            let te::InputGroupCall::Call(c) = &v.call else {
                return None;
            };
            let change = if v.participants.len() > 512 {
                RoomChange::Refresh
            } else {
                let mut versioned = false;
                let changes = v
                    .participants
                    .iter()
                    .filter_map(|te::GroupCallParticipant::Participant(p)| {
                        versioned |= p.versioned || p.left || p.just_joined;
                        member(p).map(|m| (m, p.left, p.min))
                    })
                    .collect();
                RoomChange::Guests {
                    version: v.version,
                    versioned,
                    changes,
                }
            };
            Some(RoomPulse {
                chat: None,
                id: c.id,
                change,
            })
        }
        _ => None,
    }
}
fn admin(owner: bool, rights: &Option<te::ChatAdminRights>) -> bool {
    owner || matches!(rights,Some(te::ChatAdminRights::Rights(v))if v.manage_call)
}

struct Access {
    stream_dc: Option<i32>,
    default_actor: Option<ChatId>,
    page: RoomPage,
    input: Option<te::InputGroupCall>,
    peer: PeerRef,
}
impl Access {
    fn input(&self) -> Result<te::InputGroupCall> {
        self.input.clone().context("Групповой звонок уже завершён")
    }
}
fn offset(s: String) -> String {
    if s.len() > 1024 || s.chars().any(char::is_control) {
        String::new()
    } else {
        s
    }
}

impl Service {
    async fn room_access(&self, chat: ChatId) -> Result<Access> {
        let peer = self.peer(chat).await?;
        let id = peer.id.bare_id().context("Чат недоступен")?;
        let te::messages::ChatFull::Full(data) = match peer.id.kind() {
            PeerKind::Channel => {
                self.client
                    .invoke(&tf::channels::GetFullChannel {
                        channel: peer.into(),
                    })
                    .await?
            }
            PeerKind::Chat => {
                self.client
                    .invoke(&tf::messages::GetFullChat { chat_id: id })
                    .await?
            }
            _ => bail!("Выберите группу или канал"),
        };
        let (broadcast, manage, public) = data
            .chats
            .iter()
            .find_map(|c| match c {
                te::Chat::Chat(v)
                    if peer.id.kind() == PeerKind::Chat
                        && v.id == id
                        && !v.left
                        && !v.deactivated
                        && v.migrated_to.is_none() =>
                {
                    Some((false, admin(v.creator, &v.admin_rights), false))
                }
                te::Chat::Channel(v)
                    if peer.id.kind() == PeerKind::Channel
                        && v.id == id
                        && !v.left
                        && !v.min
                        && !v.monoforum =>
                {
                    Some((
                        v.broadcast,
                        admin(v.creator, &v.admin_rights),
                        v.username.as_ref().is_some_and(|s| !s.is_empty()),
                    ))
                }
                _ => None,
            })
            .context("Групповой звонок доступен участникам чата")?;
        let (input, default_actor) = match data.full_chat {
            te::ChatFull::Full(g) if peer.id.kind() == PeerKind::Chat && g.id == id => {
                (g.call, g.groupcall_default_join_as)
            }
            te::ChatFull::ChannelFull(c) if peer.id.kind() == PeerKind::Channel && c.id == id => {
                (c.call, c.groupcall_default_join_as)
            }
            _ => bail!("Чат изменился"),
        };
        ensure!(
            input
                .as_ref()
                .is_none_or(|v| matches!(v,te::InputGroupCall::Call(c) if c.id!=0)),
            "Нет данных о видеочате"
        );
        Ok(Access {
            stream_dc: None,
            default_actor: default_actor.as_ref().and_then(participant_id),
            peer,
            input,
            page: RoomPage {
                chat,
                broadcast,
                manage,
                public,
                ..Default::default()
            },
        })
    }
    async fn room_guests(
        &self,
        rows: Vec<te::GroupCallParticipant>,
        users: Vec<te::User>,
        chats: Vec<te::Chat>,
    ) -> Result<Vec<Guest>> {
        let mut people = self.peers_from(users, chats).await?;
        let mut guests = Vec::with_capacity(rows.len().min(LIMIT as usize));
        for te::GroupCallParticipant::Participant(v) in rows {
            if !v.left
                && let Some(state) = member(&v)
                && let Some(person) = people.remove(&state.peer)
            {
                guests.push(Guest { person, state });
            }
        }
        Ok(guests)
    }
    async fn room_info(&self, access: &mut Access, limit: i32) -> Result<()> {
        let Some(input) = access.input.clone() else {
            return Ok(());
        };
        let te::InputGroupCall::Call(key) = &input else {
            bail!("Нет данных о звонке")
        };
        let id = key.id;
        let te::phone::GroupCall::Call(data) = self
            .client
            .invoke(&tf::phone::GetGroupCall { call: input, limit })
            .await?;
        let te::GroupCall::Call(v) = data.call else {
            bail!("Звонок завершён. Обновите данные")
        };
        ensure!(
            !v.min && !v.conference && v.id == id,
            "Звонок изменился. Обновите данные"
        );
        access.stream_dc = v.stream_dc_id.filter(|n| *n > 0);
        access.page.info = Some(summary(&v));
        access.page.next = offset(data.participants_next_offset);
        access.page.guests = self
            .room_guests(data.participants, data.users, data.chats)
            .await?;
        Ok(())
    }
    pub(super) async fn room(&self, cmd: RoomCmd) -> Result<Reply> {
        use RoomAction::*;
        let mut access = self.room_access(cmd.chat).await?;
        if let More {
            offset: cursor,
            version,
        } = &cmd.action
        {
            let input = access.input()?;
            ensure!(
                matches!(&input,te::InputGroupCall::Call(c) if Some(c.id)==cmd.id)
                    && !cursor.is_empty()
                    && offset(cursor.clone()) == *cursor,
                "Список участников изменился"
            );
            let te::phone::GroupParticipants::Participants(v) = self
                .client
                .invoke(&tf::phone::GetGroupParticipants {
                    call: input,
                    ids: vec![],
                    sources: vec![],
                    offset: cursor.clone(),
                    limit: LIMIT,
                })
                .await?;
            ensure!(v.version == *version, "Список изменился. Обновите данные");
            access.page.info = Some(RoomInfo {
                id: cmd.id.context("Нет звонка")?,
                version: v.version,
                ..Default::default()
            });
            access.page.next = offset(v.next_offset);
            access.page.guests = self.room_guests(v.participants, v.users, v.chats).await?;
            return Ok(Reply::Room(Box::new(access.page)));
        }
        if matches!(cmd.action, Create { .. }) {
            ensure!(
                access.input.is_none(),
                "В этом чате уже есть разговор. Обновите данные"
            );
        } else {
            self.room_info(
                &mut access,
                if matches!(cmd.action, Inspect) {
                    LIMIT
                } else {
                    1
                },
            )
            .await?;
        }
        ensure!(
            cmd.valid(&access.page, chrono::Utc::now().timestamp()),
            "Изменились права, время или сам разговор. Обновите данные"
        );
        match cmd.action {
            Inspect => return Ok(Reply::Room(Box::new(access.page))),
            More { .. } => unreachable!(),
            Create { title, at } => {
                self.client
                    .invoke(&tf::phone::CreateGroupCall {
                        rtmp_stream: false,
                        peer: access.peer.into(),
                        random_id: rand::random(),
                        title: (!title.is_empty()).then_some(title),
                        schedule_date: at,
                    })
                    .await?;
            }
            Subscribe { enabled, .. } => {
                self.client
                    .invoke(&tf::phone::ToggleGroupCallStartSubscription {
                        call: access.input()?,
                        subscribed: enabled,
                    })
                    .await?;
            }
            Start { .. } => {
                self.client
                    .invoke(&tf::phone::StartScheduledGroupCall {
                        call: access.input()?,
                    })
                    .await?;
            }
            Rename { to, .. } => {
                self.client
                    .invoke(&tf::phone::EditGroupCallTitle {
                        call: access.input()?,
                        title: to,
                    })
                    .await?;
            }
            Comments { enabled } => {
                self.client
                    .invoke(&tf::phone::ToggleGroupCallSettings {
                        call: access.input()?,
                        reset_invite_hash: false,
                        join_muted: None,
                        messages_enabled: Some(enabled),
                        send_paid_messages_stars: None,
                    })
                    .await?;
            }
            End { .. } => {
                self.client
                    .invoke(&tf::phone::DiscardGroupCall {
                        call: access.input()?,
                    })
                    .await?;
            }
            Identities => {
                let people = self.room_identities(access.peer).await?;
                return Ok(Reply::RoomActors(people, access.default_actor));
            }
            Invite => {
                let te::phone::ExportedGroupCallInvite::Invite(v) = self
                    .client
                    .invoke(&tf::phone::ExportGroupCallInvite {
                        call: access.input()?,
                        can_self_unmute: false,
                    })
                    .await?;
                let url = url::Url::parse(&v.link)?;
                ensure!(
                    v.link.len() <= 1024
                        && !v.link.chars().any(char::is_control)
                        && url.scheme() == "https"
                        && matches!(url.host_str(), Some("t.me" | "telegram.me"))
                        && url.username().is_empty()
                        && url.password().is_none()
                        && url.port().is_none(),
                    "Telegram не вернул ссылку на видеочат"
                );
                return Ok(Reply::RoomInvite(v.link));
            }
        }
        // A mutation succeeded. Report it separately from the following fetch,
        // so a temporary network error never suggests replaying the mutation.
        Ok(Reply::RoomApplied)
    }
}

#[cfg(test)]
mod video_tests {
    use super::*;
    #[test]
    fn source_pairs_use_simulcast_order_and_ignore_paused_feeds() {
        let group = |kind: &str, sources: &[i32]| {
            tt::GroupCallParticipantVideoSourceGroup {
                semantics: kind.into(),
                sources: sources.to_vec(),
            }
            .into()
        };
        let data = |paused, extra| {
            te::GroupCallParticipantVideo::Video(tt::GroupCallParticipantVideo {
                endpoint: "cam_demo".into(),
                paused,
                audio_source: Some(92),
                source_groups: vec![
                    group("SIM", &[11, -8, 4]),
                    group("FID", &[-8, 9]),
                    group("FID", &[11, extra]),
                ],
            })
        };
        assert_eq!(
            track(Some(&data(false, -22))).unwrap().layers,
            vec![(11, Some(-22)), (-8, Some(9)), (4, None)]
        );
        assert!(track(Some(&data(false, 4))).is_none());
        assert!(track(Some(&data(false, 0))).is_none());
        assert!(track(Some(&data(true, 12))).is_none());
    }
}
