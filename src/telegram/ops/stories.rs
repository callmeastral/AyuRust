use super::*;
use grammers_client::media::Media as Attachment;

impl Service {
    pub(super) async fn story(&self, op: StoryOp) -> Result<Reply> {
        use tf::stories as api;
        let out = match op {
            StoryOp::List {
                state,
                hidden,
                next,
            } => {
                let reply = self
                    .client
                    .invoke(&api::GetAllStories {
                        state,
                        hidden,
                        next,
                    })
                    .await?;
                match reply {
                    te::stories::AllStories::NotModified(page) => StoryReply::Current(page.state),
                    te::stories::AllStories::Stories(page) => {
                        let mut people = self.peers_from(page.users, page.chats).await?;
                        let now = chrono::Utc::now().timestamp();
                        let peers = page
                            .peer_stories
                            .into_iter()
                            .filter_map(|te::PeerStories::Stories(feed)| {
                                let chat = convert::id(feed.peer.into());
                                let peer = people.remove(&chat)?;
                                let mut posts: Vec<_> = feed
                                    .stories
                                    .iter()
                                    .filter_map(convert::story_mark)
                                    .filter(|s| s.until > now)
                                    .collect();
                                posts.sort_by_key(|s| s.id);
                                posts.dedup_by_key(|s| s.id);
                                if posts.is_empty() {
                                    return None;
                                }
                                Some(StoryPeer {
                                    peer: Arc::new(peer),
                                    seen: feed.max_read_id.unwrap_or_default(),
                                    posts,
                                })
                            })
                            .collect();
                        StoryReply::Page {
                            peers,
                            state: page.state,
                            more: page.has_more,
                        }
                    }
                }
            }
            StoryOp::Open(key) => self.load_story(key).await?,
            StoryOp::Limits { premium } => self.story_limits(premium).await?,
            StoryOp::Post(data) => self.post_story(*data).await?,
            StoryOp::RemoveMine(id) => {
                ensure!(id > 0, "Некорректная история");
                let removed = self
                    .client
                    .invoke(&api::DeleteStories {
                        peer: te::InputPeer::PeerSelf,
                        id: vec![id],
                    })
                    .await?;
                ensure!(removed.contains(&id), "Удаление не подтверждено");
                return Ok(Reply::Done);
            }
            StoryOp::Seen(key) => {
                let p = self.peer(key.chat).await?;
                let counted = self
                    .client
                    .invoke(&api::IncrementStoryViews {
                        peer: p.into(),
                        id: vec![key.id],
                    })
                    .await?;
                self.client
                    .invoke(&api::ReadStories {
                        peer: p.into(),
                        max_id: key.id,
                    })
                    .await?;
                ensure!(counted, "Telegram не подтвердил просмотр истории");
                return Ok(Reply::Done);
            }
            StoryOp::React(key, emoji) => {
                let reaction = emoji.map_or(te::Reaction::Empty, |emoticon| {
                    tt::ReactionEmoji { emoticon }.into()
                });
                self.client
                    .invoke(&api::SendReaction {
                        peer: self.peer(key.chat).await?.into(),
                        story_id: key.id,
                        reaction,
                        add_to_recent: false,
                    })
                    .await?;
                return Ok(Reply::Done);
            }
        };
        Ok(Reply::Story(out))
    }

    async fn load_story(&self, key: StoryKey) -> Result<StoryReply> {
        let p = self.peer(key.chat).await?;
        let te::stories::Stories::Stories(page) = self
            .client
            .invoke(&tf::stories::GetStoriesById {
                peer: p.into(),
                id: vec![key.id],
            })
            .await?;
        let now = || chrono::Utc::now().timestamp();
        let Some((v, mark)) = page.stories.into_iter().find_map(|item| {
            let mark = convert::story_mark(&item)?;
            if mark.id != key.id || mark.until <= now() {
                return None;
            }
            if let te::StoryItem::Item(data) = item {
                Some((data, mark))
            } else {
                None
            }
        }) else {
            return Ok(StoryReply::Gone);
        };
        let caption = v.caption.unwrap_or_default();
        let spoiler = v
            .entities
            .as_ref()
            .is_some_and(|e| e.iter().any(|s| matches!(s, te::MessageEntity::Spoiler(_))));
        let reaction = v.sent_reaction.as_ref().and_then(convert::story_reaction);
        let own = v.out || p.id == self.me.id;
        let visual =
            Attachment::from_raw(v.media).context("Этот формат истории пока недоступен")?;
        let size = visual.size().unwrap_or(0);
        let media = match &visual {
            Attachment::Photo(p) if !p.is_spoiler() && p.ttl_seconds().is_none() => {
                const LIMIT: usize = 16 * 1024 * 1024;
                ensure!(size <= LIMIT, "Изображение в истории больше 16 МБ");
                let bytes = self.collect_with_size(&visual, LIMIT, size).await?;
                let picture = tokio::task::spawn_blocking(move || decode(&bytes, 1920)).await??;
                StoryMedia::Photo(picture)
            }
            Attachment::Document(d)
                if !d.is_spoiler()
                    && d.raw.ttl_seconds.is_none()
                    && d.mime_type().is_some_and(|v| v.starts_with("video/")) =>
            {
                use crate::{sound::AudioData, video::LIMIT};
                ensure!(size <= LIMIT, "Видео в истории больше 128 МБ");
                let ms = (d.duration().unwrap_or(0.) * 1000.) as u32;
                StoryMedia::Video(
                    AudioData::new(self.collect_with_size(&visual, LIMIT, size).await?),
                    ms,
                )
            }
            _ => bail!("Этот формат истории пока недоступен"),
        };
        if mark.until <= now() {
            return Ok(StoryReply::Gone);
        }
        Ok(StoryReply::Open(StoryContent {
            mark,
            caption,
            spoiler,
            reaction,
            media,
            own,
        }))
    }
}

fn story_rules(audience: StoryAudience) -> Vec<te::InputPrivacyRule> {
    use te::InputPrivacyRule as R;
    match audience {
        StoryAudience::Close => vec![R::InputPrivacyValueAllowCloseFriends],
        StoryAudience::Contacts => vec![R::InputPrivacyValueAllowContacts],
        StoryAudience::Everyone => vec![R::InputPrivacyValueAllowAll],
    }
}

impl Service {
    async fn story_limits(&self, premium: bool) -> Result<StoryReply> {
        let te::stories::CanSendStoryCount::Count(v) = self
            .client
            .invoke(&tf::stories::CanSendStory {
                peer: te::InputPeer::PeerSelf,
            })
            .await?;
        ensure!(v.count_remains > 0, "Достигнут лимит историй Telegram");
        let mut caption = if premium { 2048 } else { 200 };
        if let Ok(te::help::AppConfig::Config(config)) = self
            .client
            .invoke(&tf::help::GetAppConfig { hash: 0 })
            .await
            && let te::Jsonvalue::JsonObject(obj) = config.config
        {
            let key = if premium {
                "story_caption_length_limit_premium"
            } else {
                "story_caption_length_limit_default"
            };
            for te::JsonobjectValue::JsonObjectValue(entry) in obj.value {
                match entry.value {
                    te::Jsonvalue::JsonNumber(n) if entry.key == key && n.value.is_finite() => {
                        caption = (n.value as usize).min(16384)
                    }
                    te::Jsonvalue::JsonString(mode) if entry.key == "stories_posting" => {
                        ensure!(
                            mode.value == "enabled" || mode.value == "premium" && premium,
                            "Публикация историй для аккаунта отключена"
                        );
                    }
                    _ => {}
                }
            }
        }
        Ok(StoryReply::Limits {
            caption,
            remaining: v.count_remains,
        })
    }
    async fn post_story(&self, post: StoryPost) -> Result<StoryReply> {
        ensure!(
            matches!(post.period, 21600 | 43200 | 86400 | 172800),
            "Проверьте время публикации"
        );
        let peer = te::InputPeer::PeerSelf;
        let te::stories::CanSendStoryCount::Count(limits) = self
            .client
            .invoke(&tf::stories::CanSendStory { peer: peer.clone() })
            .await?;
        ensure!(limits.count_remains > 0, "Достигнут лимит историй");
        let jpeg = tokio::task::spawn_blocking(move || post.crop.jpeg(&post.source)).await??;
        ensure!(jpeg.len() <= 30_000_000, "Слишком большой размер истории");
        let mut reader = jpeg.as_slice();
        let file = self
            .client
            .upload_stream(&mut reader, jpeg.len(), "story.jpg".into())
            .await?
            .raw;
        let media = tt::InputMediaUploadedPhoto {
            spoiler: false,
            live_photo: false,
            file,
            stickers: None,
            ttl_seconds: None,
            video: None,
        }
        .into();
        let random_id = post.random;
        let result = self
            .client
            .invoke(&tf::stories::SendStory {
                peer,
                media,
                period: Some(post.period),
                random_id,
                privacy_rules: story_rules(post.audience),
                pinned: false,
                noforwards: post.noforwards,
                caption: (!post.caption.is_empty()).then_some(post.caption),
                entities: None,
                media_areas: None,
                albums: None,
                music: None,
                fwd_modified: false,
                fwd_from_id: None,
                fwd_from_story: None,
            })
            .await?;
        let updates = match result {
            te::Updates::Updates(v) => v.updates,
            te::Updates::Combined(v) => v.updates,
            te::Updates::UpdateShort(s) => vec![s.update],
            _ => Vec::new(),
        };
        let mark = updates.iter().find_map(|event| {
            let te::Update::Story(post) = event else {
                return None;
            };
            let peer: PeerId = post.peer.clone().into();
            if peer != self.me.id {
                return None;
            }
            convert::story_mark(&post.story)
        });
        Ok(StoryReply::Posted(mark))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn story_post_privacy_is_explicit_and_has_no_public_fallback() {
        use te::InputPrivacyRule as R;
        assert!(matches!(
            &story_rules(StoryAudience::default())[..],
            [R::InputPrivacyValueAllowCloseFriends]
        ));
        assert!(matches!(
            &story_rules(StoryAudience::Contacts)[..],
            [R::InputPrivacyValueAllowContacts]
        ));
        assert!(matches!(
            &story_rules(StoryAudience::Everyone)[..],
            [R::InputPrivacyValueAllowAll]
        ));
    }
}
