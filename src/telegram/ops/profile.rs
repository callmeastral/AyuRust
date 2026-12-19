use super::*;
use eframe::egui::ColorImage;

fn names(user: &grammers_client::peer::User, bio: String) -> Identity {
    Identity {
        first: user.first_name().unwrap_or_default().into(),
        last: user.last_name().unwrap_or_default().into(),
        username: user.username().unwrap_or_default().into(),
        photo: user.photo().map(|v| v.photo_id),
        bio,
    }
}
impl Service {
    pub(super) async fn identity(&self) -> Result<Identity> {
        let te::users::UserFull::Full(v) = self
            .client
            .invoke(&tf::users::GetFullUser { id: self.me.into() })
            .await?;
        let te::UserFull::Full(u) = v.full_user;
        ensure!(Some(u.id) == self.me.id.bare_id(), "Профиль изменился");
        let raw = v
            .users
            .into_iter()
            .find(|x| matches!(x,te::User::User(v) if v.id==u.id))
            .context("Не удалось получить данные профиля")?;
        let user = grammers_client::peer::User::from_raw(&self.client, raw);
        Ok(names(&user, u.about.unwrap_or_default()))
    }
    pub(super) async fn edit_identity(&self, base: Identity, next: Identity) -> Result<Reply> {
        next.validate_name().map_err(anyhow::Error::msg)?;
        let before = self.identity().await?;
        ensure!(
            (before.first, before.last, before.bio)
                == (base.first.clone(), base.last.clone(), base.bio.clone()),
            "Профиль уже изменился. Откройте редактор заново"
        );
        let raw = self
            .client
            .invoke(&tf::account::UpdateProfile {
                first_name: (next.first != base.first).then_some(next.first),
                last_name: (next.last != base.last).then_some(next.last),
                about: (next.bio != base.bio).then(|| next.bio.clone()),
            })
            .await?;
        let user = grammers_client::peer::User::from_raw(&self.client, raw);
        Ok(Reply::Identity(names(&user, next.bio)))
    }
    pub(super) async fn username(&self, old: String, next: String) -> Result<Reply> {
        ensure!(
            valid_handle(&next),
            "Используйте 5–32 латинских буквы, цифры или знак подчёркивания"
        );
        let before = self.identity().await?;
        ensure!(
            before.username == old,
            "Имя пользователя уже изменилось. Откройте редактор заново"
        );
        if !next.is_empty() && !old.eq_ignore_ascii_case(&next) {
            let ok = self
                .client
                .invoke(&tf::account::CheckUsername {
                    username: next.clone(),
                })
                .await?;
            ensure!(ok, "Имя пользователя недоступно");
        }
        let raw = self
            .client
            .invoke(&tf::account::UpdateUsername { username: next })
            .await?;
        let user = grammers_client::peer::User::from_raw(&self.client, raw);
        Ok(Reply::Identity(names(&user, before.bio)))
    }
    pub(super) async fn change_chat(&self, chat: ChatId, change: ChatChange) -> Result<Reply> {
        let p = self.peer(chat).await?;
        let c = &self.client;
        match change {
            ChatChange::Title(title) => {
                ensure!(
                    !title.trim().is_empty() && title.chars().count() <= 128,
                    "В названии должно быть от 1 до 128 символов"
                );
                match p.id.kind() {
                    PeerKind::Chat => {
                        c.invoke(&tf::messages::EditChatTitle {
                            chat_id: p.id.bare_id().context("Нет ID группы")?,
                            title,
                        })
                        .await?;
                    }
                    PeerKind::Channel => {
                        c.invoke(&tf::channels::EditTitle {
                            channel: p.into(),
                            title,
                        })
                        .await?;
                    }
                    _ => bail!("Выберите группу или канал"),
                }
            }
            ChatChange::About(about) => {
                ensure!(
                    p.id.kind() != PeerKind::User && about.chars().count() <= 255,
                    "Описание группы или канала должно содержать до 255 символов"
                );
                let ok = c
                    .invoke(&tf::messages::EditChatAbout {
                        peer: p.into(),
                        about,
                    })
                    .await?;
                ensure!(ok, "Описание не изменилось");
            }
            ChatChange::Timer(period) => {
                ensure!(
                    p.id != self.me.id && matches!(period, 0 | 86400 | 604800 | 2592000),
                    "Недоступный интервал удаления"
                );
                c.invoke(&tf::messages::SetHistoryTtl {
                    peer: p.into(),
                    period,
                })
                .await?;
            }
        }
        Ok(Reply::Done)
    }
    pub(super) async fn set_photo(
        &self,
        chat: ChatId,
        source: Arc<ColorImage>,
        crop: Crop,
    ) -> Result<Reply> {
        let p = self.peer(chat).await?;
        ensure!(
            p.id == self.me.id || p.id.kind() != PeerKind::User,
            "Нельзя изменить фото другого пользователя"
        );
        let jpeg = tokio::task::spawn_blocking(move || crop.jpeg(&source)).await??;
        let mut bytes = jpeg.as_slice();
        let file = self
            .client
            .upload_stream(&mut bytes, jpeg.len(), "avatar.jpg".into())
            .await?
            .raw;
        if p.id == self.me.id {
            let te::photos::Photo::Photo(v) = self
                .client
                .invoke(&tf::photos::UploadProfilePhoto {
                    fallback: false,
                    bot: None,
                    file: Some(file),
                    video: None,
                    video_start_ts: None,
                    video_emoji_markup: None,
                })
                .await?;
            let id = match v.photo {
                te::Photo::Photo(ph) => Some(ph.id),
                _ => None,
            };
            return Ok(Reply::PhotoChanged(id));
        }
        let photo = tt::InputChatUploadedPhoto {
            file: Some(file),
            video: None,
            video_start_ts: None,
            video_emoji_markup: None,
        }
        .into();
        let updates = match p.id.kind() {
            PeerKind::Chat => {
                self.client
                    .invoke(&tf::messages::EditChatPhoto {
                        chat_id: p.id.bare_id().context("Неизвестная группа")?,
                        photo,
                    })
                    .await?
            }
            PeerKind::Channel => {
                self.client
                    .invoke(&tf::channels::EditPhoto {
                        channel: p.into(),
                        photo,
                    })
                    .await?
            }
            PeerKind::User => bail!("Выберите свой профиль, группу или канал"),
        };
        let rows = match updates {
            te::Updates::Updates(v) => v.chats,
            te::Updates::Combined(v) => v.chats,
            _ => vec![],
        };
        let id = rows
            .into_iter()
            .map(|raw| Peer::from_raw(&self.client, raw))
            .find(|peer| peer.id() == p.id)
            .and_then(|v| convert::peer(&v).photo_id);
        Ok(Reply::PhotoChanged(id))
    }
}
