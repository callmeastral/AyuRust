use super::*;
use grammers_client::media::{Downloadable, Photo, PhotoSize};

impl Service {
    pub(super) async fn portraits(&self, chat: ChatId, offset: i32) -> Result<Reply> {
        let p = self.peer(chat).await?;
        let mut pictures = Vec::new();
        let mut push = |photo: te::Photo| {
            if let te::Photo::Photo(v) = &photo {
                pictures.push(Portrait {
                    chat,
                    id: v.id,
                    time: i64::from(v.date),
                    tiny: None,
                    photo: Some(Arc::new(Photo::from_raw(photo))),
                });
            }
        };
        let mut more = None;
        const LIMIT: i32 = 48;
        if p.id.kind() == PeerKind::User {
            let photos = self
                .client
                .invoke(&tf::photos::GetUserPhotos {
                    user_id: p.into(),
                    offset,
                    max_id: 0,
                    limit: LIMIT,
                })
                .await?;
            let mut list = match photos {
                te::photos::Photos::Photos(v) => v.photos,
                te::photos::Photos::Slice(v) => {
                    let after = offset.saturating_add(v.photos.len() as i32);
                    if !v.photos.is_empty() && after < v.count {
                        more = Some(after);
                    }
                    v.photos
                }
            };
            for item in list.drain(..) {
                push(item);
            }
        } else {
            let mut list = self
                .client
                .search_messages(p)
                .filter(te::MessagesFilter::InputMessagesFilterChatPhotos)
                .offset_id(offset)
                .limit(LIMIT as usize);
            let mut n = 0;
            while let Some(m) = list.next().await? {
                n += 1;
                if n == LIMIT && m.id() > 0 && m.id() != offset {
                    more = Some(m.id());
                }
                if let Some(te::MessageAction::ChatEditPhoto(action)) = m.action() {
                    push(action.photo.clone());
                }
            }
        }
        let pictures = tokio::task::spawn_blocking(move || {
            for item in &mut pictures {
                if let Some(photo) = &item.photo {
                    item.tiny = photo
                        .thumbs()
                        .into_iter()
                        .filter(|v| matches!(v, PhotoSize::Cached(_) | PhotoSize::Stripped(_)))
                        .filter_map(|v| v.to_data())
                        .filter(|b| !b.is_empty() && b.len() <= 65536)
                        .find_map(|bytes| decode(&bytes, 64).ok())
                        .map(Arc::new);
                }
            }
            pictures
        })
        .await?;
        Ok(Reply::Portraits { pictures, more })
    }
    pub(super) async fn portrait(&self, item: Portrait) -> Result<Reply> {
        let limit = 8 * 1024 * 1024;
        let bytes = if let Some(photo) = &item.photo {
            ensure!(photo.size().unwrap_or(0) <= limit, "Фотография больше 8 МБ");
            self.collect(photo.as_ref(), limit).await?
        } else {
            let user = self
                .client
                .resolve_peer(self.peer(item.chat).await?)
                .await?;
            ensure!(
                convert::peer(&user).photo_id == Some(item.id),
                "Фотография изменилась. Откройте профиль заново"
            );
            let current = user.photo(true).await?.context("Фотография недоступна")?;
            self.collect(&current, limit).await?
        };
        let image = tokio::task::spawn_blocking(move || decode(&bytes, 1440)).await??;
        Ok(Reply::Portrait(image))
    }
}
