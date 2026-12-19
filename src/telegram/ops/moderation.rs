use super::roster::{basic_member, channel_member};
use super::*;

macro_rules! admin_map {
    ($($flag:ident:$field:ident),+ $(,)?)=>{
        pub(super) fn grants(src:&te::ChatAdminRights)->Grants{
            let te::ChatAdminRights::Rights(a)=src;
            let mut result=Grants::default();
            $(result.set(Power::$flag,a.$field);)+
            result
        }
        fn admin(data:Grants)->te::ChatAdminRights{
            tt::ChatAdminRights{$($field:data.has(Power::$flag)),+}.into()
        }
    }
}
admin_map! {
    Info:change_info, Post:post_messages, Edit:edit_messages, Delete:delete_messages,
    Ban:ban_users, Invite:invite_users, Pin:pin_messages, AddAdmins:add_admins,
    Anonymous:anonymous, Call:manage_call, Other:other, Topics:manage_topics,
    PublishStory:post_stories, EditStory:edit_stories, DeleteStory:delete_stories,
    Direct:manage_direct_messages, Ranks:manage_ranks, Linked:manage_linked_peers,
    Welcome:manage_welcome_messages,
}
macro_rules! restriction_map{
    ($($flag:ident:$field:ident),+ $(,)?)=>{
        pub(in crate::telegram) fn denied(src:&te::ChatBannedRights)->Restrictions{
            let te::ChatBannedRights::Rights(a)=src;
            let mut out=Restrictions::default();
            $(out.set(Limit::$flag,a.$field);)+
            if a.send_messages {out=out.mute();}
            if a.send_media {out=out.with(Restrictions::MEDIA);}
            out
        }
        pub(super) fn restrictions(data:Restrictions,until_date:i32)->te::ChatBannedRights{
            tt::ChatBannedRights{
                until_date,
                send_media:Restrictions::MEDIA.iter().all(|&k|data.has(k)),
                send_messages:data.muted(),
                $($field:data.has(Limit::$flag)),+
            }.into()
        }
    }
}
restriction_map! {
    View:view_messages, Plain:send_plain, Photos:send_photos, Videos:send_videos, Round:send_roundvideos,
    Audio:send_audios, Voice:send_voices, Documents:send_docs, Stickers:send_stickers, Gif:send_gifs,
    Games:send_games, Inline:send_inline, Polls:send_polls, Links:embed_links, Reactions:send_reactions,
    Invite:invite_users, Pin:pin_messages, Info:change_info, Topics:manage_topics, Rank:edit_rank,
    Linked:manage_linked_peers,
}

fn decode(raw: &te::ChannelParticipant, user: ChatId) -> Result<MemberState> {
    let (id, m) = channel_member(raw).context("Участник покинул чат")?;
    ensure!(id == user, "Telegram вернул другого участника");
    ensure!(m.role != Rank::Owner, "Нельзя изменить права владельца");
    let mut current = MemberState {
        role: m.role,
        title: m.title,
        until: m.until,
        editable: m.editable,
        ..Default::default()
    };
    match raw {
        te::ChannelParticipant::Admin(a) => current.grants = grants(&a.admin_rights),
        te::ChannelParticipant::Banned(b) => current.denied = denied(&b.banned_rights),
        _ => {}
    }
    Ok(current)
}

fn ensure_unchanged(
    expected: &MemberAccess,
    actual: &MemberAccess,
    change: &ChangeRole,
    now: i64,
) -> Result<()> {
    ensure!(
        expected == actual,
        "Права изменились. Обновите данные участника"
    );
    actual.check(change, now).map_err(anyhow::Error::msg)
}

impl Service {
    async fn member_access(&self, chat: ChatId, user: ChatId) -> Result<MemberAccess> {
        let target = self.peer(user).await?;
        let group = self.peer(chat).await?;
        ensure!(
            target.id.kind() == PeerKind::User && target.id != self.me.id && user > 0,
            "Выберите другого участника"
        );
        let id = group.id.bare_id().context("Нет ID группы")?;
        let access = match group.id.kind() {
            PeerKind::Channel => {
                let room = tf::channels::GetChannels {
                    id: vec![group.into()],
                };
                let subject = tf::channels::GetParticipant {
                    channel: group.into(),
                    participant: target.into(),
                };
                let (rooms, te::channels::ChannelParticipant::Participant(details)) =
                    tokio::try_join!(self.client.invoke(&room), self.client.invoke(&subject))?;
                let list = match rooms {
                    te::messages::Chats::Chats(v) => v.chats,
                    te::messages::Chats::Slice(v) => v.chats,
                };
                let c = list
                    .into_iter()
                    .find_map(|raw| match raw {
                        te::Chat::Channel(c) if c.id == id && !c.left && !c.min && !c.monoforum => {
                            Some(c)
                        }
                        _ => None,
                    })
                    .context("Нет доступа к настройкам чата")?;
                MemberAccess {
                    chat,
                    user,
                    modern: true,
                    channel: c.broadcast,
                    forum: c.forum,
                    owner: c.creator,
                    my: c.admin_rights.as_ref().map(grants).unwrap_or_default(),
                    defaults: c
                        .default_banned_rights
                        .as_ref()
                        .map(denied)
                        .unwrap_or_default(),
                    before: decode(&details.participant, user)?,
                }
            }
            PeerKind::Chat => {
                let te::messages::ChatFull::Full(f) = self
                    .client
                    .invoke(&tf::messages::GetFullChat { chat_id: id })
                    .await?;
                let c = f
                    .chats
                    .into_iter()
                    .find_map(|v| match v {
                        te::Chat::Chat(c)
                            if c.id == id
                                && !c.left
                                && !c.deactivated
                                && c.migrated_to.is_none() =>
                        {
                            Some(c)
                        }
                        _ => None,
                    })
                    .context("Группа изменилась")?;
                let te::ChatFull::Full(full) = f.full_chat else {
                    bail!("Группа недоступна")
                };
                let te::ChatParticipants::Participants(all) = full.participants else {
                    bail!("Список участников скрыт")
                };
                let (_, m) = all
                    .participants
                    .into_iter()
                    .map(basic_member)
                    .find(|(who, _)| *who == user)
                    .context("Участник не найден")?;
                MemberAccess {
                    chat,
                    user,
                    modern: false,
                    channel: false,
                    forum: false,
                    owner: c.creator,
                    my: c.admin_rights.as_ref().map(grants).unwrap_or_default(),
                    defaults: c
                        .default_banned_rights
                        .as_ref()
                        .map(denied)
                        .unwrap_or_default(),
                    before: MemberState {
                        role: m.role,
                        title: m.title,
                        ..Default::default()
                    },
                }
            }
            _ => bail!("Выберите группу или канал"),
        };
        ensure!(
            access.may_ban() || access.may_promote(),
            "Нет прав для изменения этой роли"
        );
        Ok(access)
    }

    pub(super) async fn moderation(&self, op: Moderation) -> Result<Reply> {
        let (expected, change) = match op {
            Moderation::Load { chat, user } => {
                return Ok(Reply::MemberAccess(Box::new(
                    self.member_access(chat, user).await?,
                )));
            }
            Moderation::Apply { expected, change } => (expected, change),
        };
        // Reload both parties. A local confirmation must not overwrite a
        // simultaneous moderation action or use a stale administrator grant.
        let (chat, user) = (expected.chat, expected.user);
        let peer = self.peer(chat).await?;
        let target = self.peer(user).await?;
        let actual = self.member_access(chat, user).await?;
        let now = chrono::Utc::now().timestamp();
        ensure_unchanged(&expected, &actual, &change, now)?;
        use ChangeRole::*;
        if !actual.modern {
            let chat_id = peer.id.bare_id().context("Нет ID группы")?;
            match change {
                Demote | Promote { .. } => {
                    let ok = self
                        .client
                        .invoke(&tf::messages::EditChatAdmin {
                            chat_id,
                            user_id: target.into(),
                            is_admin: matches!(change, Promote { .. }),
                        })
                        .await?;
                    ensure!(ok, "Не удалось изменить роль");
                }
                Remove(_) => {
                    self.client
                        .invoke(&tf::messages::DeleteChatUser {
                            chat_id,
                            user_id: target.into(),
                            revoke_history: false,
                        })
                        .await?;
                }
                _ => bail!("Действие недоступно в обычной группе"),
            }
        } else {
            match change {
                Promote { .. } | Demote => {
                    let (rights, rank) = match change {
                        Promote { grants, title } => {
                            let rank = (title != actual.before.title).then_some(title);
                            (grants, rank)
                        }
                        _ => (Grants::default(), None),
                    };
                    self.client
                        .invoke(&tf::channels::EditAdmin {
                            channel: peer.into(),
                            user_id: target.into(),
                            admin_rights: admin(rights),
                            rank,
                        })
                        .await?;
                }
                _ => {
                    let (limits, end) = match change {
                        Restrict { denied, term } => (denied, term.end(actual.before.until, now)),
                        Remove(term) => (
                            Restrictions::default().with(&[Limit::View]),
                            term.end(0, now),
                        ),
                        Restore => (Restrictions::default(), Some(0)),
                        _ => unreachable!(),
                    };
                    let until = end.context("Проверьте срок ограничения")?;
                    self.client
                        .invoke(&tf::channels::EditBanned {
                            channel: peer.into(),
                            participant: target.into(),
                            banned_rights: restrictions(limits, until),
                        })
                        .await?;
                }
            }
        }
        Ok(Reply::Done)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grant_and_ban_flags_round_trip_with_legacy_groups() {
        for &p in Power::ALL {
            let flags = Grants::default().with(&[p]);
            assert_eq!(grants(&admin(flags)), flags);
        }
        for &k in Limit::ALL {
            let flags = Restrictions::default().with(&[k]);
            assert_eq!(denied(&restrictions(flags, 0)), flags);
        }
        let all = Restrictions::default().mute();
        let te::ChatBannedRights::Rights(raw) = restrictions(all, 5000);
        assert!(
            raw.send_media
                && raw.send_messages
                && raw.send_plain
                && raw.send_voices
                && !raw.view_messages
        );
        assert_eq!(raw.until_date, 5000);
        let te::ChatBannedRights::Rights(raw) = restrictions(Restrictions::default(), 0);
        assert!(!raw.view_messages && !raw.send_media && !raw.send_messages);
    }
    #[test]
    fn simultaneous_promotion_or_rights_change_invalidates_earlier_confirmation() {
        let s = MemberAccess {
            chat: -78,
            user: 92,
            modern: true,
            channel: false,
            forum: false,
            owner: true,
            my: Grants::default(),
            defaults: Restrictions::default(),
            before: MemberState::default(),
        };
        let remove = ChangeRole::Remove(Expiry::Hour);
        assert!(ensure_unchanged(&s, &s, &remove, 900).is_ok());
        let mut changed = s.clone();
        changed.before.role = Rank::Admin;
        assert!(ensure_unchanged(&s, &changed, &remove, 900).is_err());
        changed = s.clone();
        changed.my.set(Power::Invite, true);
        assert!(ensure_unchanged(&s, &changed, &remove, 900).is_err());
    }
}
