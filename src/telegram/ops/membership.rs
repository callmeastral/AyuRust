use super::*;
use grammers_session::types::PeerInfo;

impl Service {
    pub(super) async fn known_chat(&self, raw: te::Chat) -> Result<Chat> {
        let peer = Peer::from_raw(&self.client, raw);
        self.vault.cache_peer(PeerInfo::from(&peer)).await?;
        Ok(convert::peer(&peer))
    }

    async fn joined(&self, updates: te::Updates, expected: Option<ChatId>) -> Result<Reply> {
        let chats = match updates {
            te::Updates::Updates(v) => v.chats,
            te::Updates::Combined(v) => v.chats,
            _ => Vec::new(),
        };
        let mut target = None;
        for chat in chats {
            let peer = self.known_chat(chat).await?;
            if !peer.left && expected.is_none_or(|id| id == peer.id) && target.is_none() {
                target = Some(peer);
            }
        }
        Ok(Reply::Joined(target))
    }

    pub(super) async fn create_room(
        &self,
        channel: bool,
        title: String,
        about: String,
    ) -> Result<Reply> {
        ensure!(
            !title.trim().is_empty() && title.chars().count() <= 128,
            "В названии должно быть от 1 до 128 символов"
        );
        ensure!(
            about.chars().count() <= 255,
            "Сократите описание до 255 символов"
        );
        let r = self
            .client
            .invoke(&tf::channels::CreateChannel {
                broadcast: channel,
                megagroup: !channel,
                for_import: false,
                forum: false,
                title,
                about,
                geo_point: None,
                address: None,
                ttl_period: None,
            })
            .await?;
        self.joined(r, None).await
    }

    pub(super) async fn lookup_phone(&self, phone: String) -> Result<Reply> {
        ensure!(
            (6..=15).contains(&phone.len()) && phone.bytes().all(|b| b.is_ascii_digit()),
            "Проверьте номер с кодом страны"
        );
        let te::contacts::ResolvedPeer::Peer(v) = self
            .client
            .invoke(&tf::contacts::ResolvePhone { phone })
            .await?;
        let te::Peer::User(who) = v.peer else {
            bail!("Контакт не найден");
        };
        for u in v.users {
            let user = grammers_client::peer::User::from_raw(&self.client, u);
            if user.deleted() || user.id().bare_id() != Some(who.user_id) {
                continue;
            }
            let p = Peer::User(user);
            self.vault.cache_peer(PeerInfo::from(&p)).await?;
            return Ok(Reply::Peer(convert::peer(&p)));
        }
        bail!("Не удалось найти пользователя")
    }

    pub(super) async fn set_contact(
        &self,
        chat: ChatId,
        name: Option<(String, String)>,
    ) -> Result<Reply> {
        let p = self.peer(chat).await?;
        ensure!(
            p.id.kind() == PeerKind::User && p.id != self.me.id,
            "Выберите пользователя"
        );
        if let Some((first_name, last_name)) = name {
            ensure!(
                !first_name.trim().is_empty()
                    && first_name.chars().count() <= 64
                    && last_name.chars().count() <= 64,
                "Проверьте имя и фамилию"
            );
            self.client
                .invoke(&tf::contacts::AddContact {
                    add_phone_privacy_exception: false,
                    id: p.into(),
                    first_name,
                    last_name,
                    phone: String::new(),
                    note: None,
                })
                .await?;
        } else {
            self.client
                .invoke(&tf::contacts::DeleteContacts { id: vec![p.into()] })
                .await?;
        }
        Ok(Reply::Done)
    }

    pub(super) async fn check_invite(&self, hash: String) -> Result<Reply> {
        let data = self
            .client
            .invoke(&tf::messages::CheckChatInvite { hash })
            .await?;
        let preview = match data {
            te::ChatInvite::Already(a) => return Ok(Reply::Peer(self.known_chat(a.chat).await?)),
            te::ChatInvite::Invite(v) => Invitation {
                title: v.title,
                about: v.about.unwrap_or_default(),
                members: v.participants_count,
                channel: v.broadcast,
                request: v.request_needed,
                paid: v.subscription_pricing.is_some(),
                suspicious: v.scam || v.fake,
                verified: v.verified,
            },
            te::ChatInvite::Peek(p) => match p.chat {
                te::Chat::Channel(v) => Invitation {
                    title: v.title,
                    members: v.participants_count.unwrap_or(0),
                    channel: v.broadcast,
                    request: v.join_request,
                    suspicious: v.fake || v.scam,
                    verified: v.verified,
                    ..Default::default()
                },
                te::Chat::Chat(v) => Invitation {
                    title: v.title,
                    members: v.participants_count,
                    ..Default::default()
                },
                _ => bail!("Группа недоступна"),
            },
        };
        Ok(Reply::Invite(preview))
    }

    pub(super) async fn accept_invite(&self, hash: String) -> Result<Reply> {
        let r = self
            .client
            .invoke(&tf::messages::ImportChatInvite { hash })
            .await?;
        self.join_result(r, None).await
    }
    pub(super) async fn join_chat(&self, p: PeerRef) -> Result<Reply> {
        let r = self
            .client
            .invoke(&tf::channels::JoinChannel { channel: p.into() })
            .await?;
        self.join_result(r, Some(convert::id(p.id))).await
    }
    async fn join_result(
        &self,
        r: te::messages::ChatInviteJoinResult,
        id: Option<ChatId>,
    ) -> Result<Reply> {
        match r {
            te::messages::ChatInviteJoinResult::Ok(ok) => self.joined(ok.updates, id).await,
            te::messages::ChatInviteJoinResult::WebView(_) => bail!(
                "Чат требует проверки через мини-приложение. Откройте приглашение в официальном Telegram."
            ),
        }
    }
    pub(super) async fn invite_member(&self, chat: ChatId, user: ChatId) -> Result<Reply> {
        let p = self.peer(chat).await?;
        let who = self.peer(user).await?;
        ensure!(
            who.id.kind() == PeerKind::User && who.id != self.me.id,
            "Выберите пользователя"
        );
        let te::messages::InvitedUsers::Users(r) = match p.id.kind() {
            PeerKind::Chat => {
                self.client
                    .invoke(&tf::messages::AddChatUser {
                        chat_id: p.id.bare_id().context("Нет ID группы")?,
                        user_id: who.into(),
                        fwd_limit: 0,
                    })
                    .await?
            }
            PeerKind::Channel => {
                self.client
                    .invoke(&tf::channels::InviteToChannel {
                        channel: p.into(),
                        users: vec![who.into()],
                    })
                    .await?
            }
            PeerKind::User => bail!("Выберите группу или канал"),
        };
        ensure!(
            r.missing_invitees.is_empty(),
            "Пользователь ограничил добавление в чаты"
        );
        Ok(Reply::Done)
    }
    pub(super) async fn make_link(
        &self,
        chat: ChatId,
        approval: bool,
        hours: i32,
        title: String,
        limit: Option<i32>,
    ) -> Result<Reply> {
        ensure!(
            limit.is_none_or(|n| !approval && (1..=99999).contains(&n)),
            "Проверьте лимит приглашения"
        );
        let title = title.trim();
        ensure!(
            title.encode_utf16().count() <= 32,
            "Название ссылки слишком длинное"
        );
        ensure!(matches!(hours, 1 | 24 | 168), "Проверьте срок действия");
        let end = chrono::Utc::now().timestamp() + i64::from(hours) * 3600;
        let response = self
            .client
            .invoke(&tf::messages::ExportChatInvite {
                legacy_revoke_permanent: false,
                request_needed: approval,
                peer: self.peer(chat).await?.into(),
                expire_date: Some(i32::try_from(end)?),
                usage_limit: limit,
                title: (!title.is_empty()).then(|| title.to_owned()),
                subscription_pricing: None,
            })
            .await?;
        let te::ExportedChatInvite::ChatInviteExported(v) = response else {
            bail!("Не удалось получить ссылку");
        };
        Ok(Reply::InviteLink(v.link))
    }
}
