use super::*;

fn commands(
    source: te::BotInfo,
    group: Option<&std::collections::HashMap<ChatId, Chat>>,
    out: &mut Vec<(String, String)>,
) {
    let te::BotInfo::Info(bot) = source;
    let mut suffix = String::new();
    if let Some(peers) = group {
        let Some(c) = bot
            .user_id
            .and_then(|id| peers.get(&id))
            .filter(|c| !c.username.is_empty())
        else {
            return;
        };
        suffix = format!("@{}", c.username.trim_start_matches('@'));
    }
    for te::BotCommand::Command(cmd) in bot.commands.unwrap_or_default() {
        if out.len() >= 512 {
            break;
        }
        if cmd.ephemeral
            || cmd.command.is_empty()
            || cmd.command.len() > 32
            || !cmd
                .command
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            continue;
        }
        out.push((format!("/{}{suffix}", cmd.command), cmd.description));
    }
}

impl Service {
    pub(super) async fn mentions(
        &self,
        chat: ChatId,
        top: Option<MsgId>,
        query: String,
    ) -> Result<Reply> {
        let peer = self.peer(chat).await?;
        ensure!(
            peer.id.kind() == PeerKind::Channel && query.len() <= 192,
            "Недопустимый запрос участников"
        );
        let filter = tt::ChannelParticipantsMentions {
            q: (!query.is_empty()).then_some(query),
            top_msg_id: top,
        };
        let response = self
            .client
            .invoke(&tf::channels::GetParticipants {
                channel: peer.into(),
                filter: filter.into(),
                offset: 0,
                limit: 40,
                hash: 0,
            })
            .await?;
        let mut rows = Vec::new();
        if let te::channels::ChannelParticipants::Participants(set) = response {
            let ids: Vec<_> = set
                .users
                .iter()
                .filter_map(|u| match u {
                    te::User::User(u) if !u.deleted => Some(u.id),
                    _ => None,
                })
                .collect();
            let mut peers = self.peers_from(set.users, set.chats).await?;
            rows.extend(ids.into_iter().filter_map(|id| peers.remove(&id)));
        }
        Ok(Reply::People(rows))
    }
}

impl Service {
    pub(super) async fn dialog_action(&self, chat: ChatId, action: DialogAction) -> Result<Reply> {
        let p = self.peer(chat).await?;
        let c = &self.client;
        let dialog = tt::InputDialogPeer { peer: p.into() };
        match action {
            DialogAction::Pin(pinned) => {
                c.invoke(&tf::messages::ToggleDialogPin {
                    pinned,
                    peer: dialog.into(),
                })
                .await?;
            }
            DialogAction::Archive(archived) => {
                let entry = tt::InputFolderPeer {
                    peer: p.into(),
                    folder_id: i32::from(archived),
                };
                c.invoke(&tf::folders::EditPeerFolders {
                    folder_peers: vec![entry.into()],
                })
                .await?;
            }
            DialogAction::MarkUnread(unread) => {
                if !unread {
                    c.mark_as_read(p).await?;
                }
                c.invoke(&tf::messages::MarkDialogUnread {
                    unread,
                    parent_peer: None,
                    peer: dialog.into(),
                })
                .await?;
            }
            DialogAction::Mute(_) | DialogAction::MuteUntil(_) => {
                let until = match action {
                    DialogAction::Mute(true) => i32::MAX,
                    DialogAction::MuteUntil(t) => t,
                    _ => 0,
                };
                let ok = c
                    .invoke(&tf::account::UpdateNotifySettings {
                        peer: tt::InputNotifyPeer { peer: p.into() }.into(),
                        settings: tt::InputPeerNotifySettings {
                            mute_until: Some(until),
                            show_previews: None,
                            silent: None,
                            sound: None,
                            stories_muted: None,
                            stories_hide_sender: None,
                            stories_sound: None,
                        }
                        .into(),
                    })
                    .await?;
                ensure!(ok, "Telegram не подтвердил изменение уведомлений");
            }
            DialogAction::Join => {
                ensure!(p.id.kind() == PeerKind::Channel, "Нужна ссылка-приглашение");
                return self.join_chat(p).await;
            }
            DialogAction::Leave => match p.id.kind() {
                PeerKind::User => bail!("Это личная переписка"),
                PeerKind::Channel => {
                    c.invoke(&tf::channels::LeaveChannel { channel: p.into() })
                        .await?;
                }
                PeerKind::Chat => {
                    c.invoke(&tf::messages::DeleteChatUser {
                        revoke_history: false,
                        chat_id: p.id.bare_id().context("Нет ID группы")?,
                        user_id: te::InputUser::UserSelf,
                    })
                    .await?;
                }
            },
            DialogAction::Block(blocked) => {
                ensure!(
                    (!blocked || p.id.kind() == PeerKind::User) && p.id != self.me.id,
                    "Недопустимое действие"
                );
                let ok = if blocked {
                    c.invoke(&tf::contacts::Block {
                        my_stories_from: false,
                        id: p.into(),
                    })
                    .await?
                } else {
                    c.invoke(&tf::contacts::Unblock {
                        my_stories_from: false,
                        id: p.into(),
                    })
                    .await?
                };
                ensure!(ok, "Telegram не подтвердил изменение блокировки");
            }
        }
        Ok(Reply::Done)
    }

    pub(super) async fn contacts(&self) -> Result<Reply> {
        let mut people = Vec::new();
        if let te::contacts::Contacts::Contacts(list) = self
            .client
            .invoke(&tf::contacts::GetContacts { hash: 0 })
            .await?
        {
            for user in list.users {
                let user = grammers_client::peer::User::from_raw(&self.client, user);
                if user.deleted() || user.is_self() {
                    continue;
                }
                if let Some(r) = user.to_ref().await.map_err(anyhow::Error::from_boxed)? {
                    self.vault
                        .cache_peer(grammers_session::types::PeerInfo::User {
                            id: r.id.bare_id().context("Нет ID пользователя")?,
                            auth: Some(r.auth),
                            bot: Some(user.is_bot()),
                            is_self: Some(false),
                        })
                        .await?;
                }
                people.push(convert::peer(&Peer::User(user)));
            }
        }
        people.sort_by_cached_key(|p| p.title.to_lowercase());
        Ok(Reply::People(people))
    }

    pub(super) async fn profile(&self, chat: ChatId) -> Result<Reply> {
        let p = self.peer(chat).await?;
        let c = &self.client;
        let mut info = Info {
            chat,
            ..Default::default()
        };
        match p.id.kind() {
            PeerKind::User => {
                let te::users::UserFull::Full(user) =
                    c.invoke(&tf::users::GetFullUser { id: p.into() }).await?;
                let te::UserFull::Full(u) = user.full_user;
                if let Some(bot) = u.bot_info {
                    commands(bot, None, &mut info.commands);
                }
                info.bio = u.about.unwrap_or_default();
                info.common = Some(u.common_chats_count);
                info.blocked = u.blocked;
                info.translations_disabled = u.translations_disabled;
                info.ttl = u.ttl_period.unwrap_or_default();
            }
            _ => {
                let te::messages::ChatFull::Full(details) = if p.id.kind() == PeerKind::Channel {
                    c.invoke(&tf::channels::GetFullChannel { channel: p.into() })
                        .await?
                } else {
                    c.invoke(&tf::messages::GetFullChat {
                        chat_id: p.id.bare_id().context("Нет ID группы")?,
                    })
                    .await?
                };
                let peers = self.peers_from(details.users, details.chats).await?;
                match details.full_chat {
                    te::ChatFull::ChannelFull(g) => {
                        info.translations_disabled = g.translations_disabled;
                        for bot in g.bot_info {
                            commands(bot, Some(&peers), &mut info.commands);
                        }
                        info.awaiting = g.requests_pending.unwrap_or_default();
                        info.ttl = g.ttl_period.unwrap_or_default();
                        info.bio = g.about;
                        info.members = g.participants_count;
                        info.interval = g.slowmode_seconds.unwrap_or_default();
                        info.next_send = g.slowmode_next_send_date.unwrap_or_default();
                        info.linked = g.linked_chat_id.and_then(PeerId::channel).map(convert::id);
                    }
                    te::ChatFull::Full(g) => {
                        info.translations_disabled = g.translations_disabled;
                        for bot in g.bot_info.unwrap_or_default() {
                            commands(bot, Some(&peers), &mut info.commands);
                        }
                        info.awaiting = g.requests_pending.unwrap_or_default();
                        info.ttl = g.ttl_period.unwrap_or_default();
                        info.bio = g.about;
                    }
                    te::ChatFull::CommunityFull(g) => {
                        info.bio = g.about;
                        info.translations_disabled = true
                    }
                }
            }
        }
        Ok(Reply::Profile(info))
    }
}

impl Service {
    pub(super) async fn refresh_peers(&self, ids: Vec<ChatId>) -> Result<Reply> {
        let mut input = Vec::with_capacity(ids.len());
        for &id in &ids {
            if let Ok(peer) = self.peer(id).await {
                input.push(tt::InputDialogPeer { peer: peer.into() }.into());
            }
        }
        if input.is_empty() {
            return Ok(Reply::Dialogs(Vec::new()));
        }
        let te::messages::PeerDialogs::Dialogs(data) = self
            .client
            .invoke(&tf::messages::GetPeerDialogs { peers: input })
            .await?;
        let mut peers = self.peers_from(data.users, data.chats).await?;
        let me = convert::id(self.me.id);
        let mut latest = data
            .messages
            .into_iter()
            .filter_map(|r| convert::brief(r, me, &peers))
            .map(|m| ((m.chat, m.id), m))
            .collect::<std::collections::HashMap<_, _>>();
        let now = chrono::Utc::now().timestamp();
        let mut rows = Vec::with_capacity(data.dialogs.len());
        for d in data.dialogs {
            let te::Dialog::Dialog(d) = d else {
                continue;
            };
            let chat = convert::id(d.peer.clone().into());
            if !ids.contains(&chat) {
                continue;
            }
            let Some(mut row) = peers.remove(&chat) else {
                continue;
            };
            convert::dialog_fields(&mut row, &d);
            if let Some(m) = latest.remove(&(chat, d.top_message))
                && m.expires.is_none_or(|t| t > now)
            {
                row.apply_preview(&m);
            }
            rows.push(row);
        }
        Ok(Reply::Dialogs(rows))
    }
}
