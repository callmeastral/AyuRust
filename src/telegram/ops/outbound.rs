use super::*;

// Telegram only accepts top_msg_id for replies inside non-General forum
// topics. A direct reply to the topic opener uses reply_to_msg_id alone.
pub(super) fn reply_to(to: ReplyTarget) -> Option<te::InputReplyTo> {
    to.id.map(|id| {
        tt::InputReplyToMessage {
            reply_to_msg_id: id,
            top_msg_id: to.topic,
            reply_to_peer_id: None,
            quote_text: to.quote.as_ref().map(|q| q.text.clone()),
            quote_entities: None,
            quote_offset: to.quote.as_ref().map(|q| q.offset),
            monoforum_peer_id: None,
            todo_item_id: None,
            poll_option: None,
            quote_rich: None,
        }
        .into()
    })
}

fn external_header(answer: &CrossReply, from: te::InputPeer) -> te::InputReplyTo {
    tt::InputReplyToMessage {
        reply_to_msg_id: answer.id,
        // Origin IDs and destination topic IDs belong to different chats,
        // so equality of their numbers does not suppress the topic.
        top_msg_id: answer.topic.filter(|&id| id > 1),
        reply_to_peer_id: Some(from),
        quote_text: answer.quote.as_ref().map(|q| q.text.clone()),
        quote_offset: answer.quote.as_ref().map(|q| q.offset),
        quote_entities: None,
        monoforum_peer_id: None,
        todo_item_id: None,
        poll_option: None,
        quote_rich: None,
    }
    .into()
}

impl Service {
    pub(super) async fn cross_reply(&self, answer: CrossReply) -> Result<Reply> {
        answer.validate().map_err(anyhow::Error::msg)?;
        let peer = self.peer(answer.to).await?;
        let from = self.peer(answer.source).await?;
        let source = self.client.resolve_peer(from).await?;
        ensure!(
            !convert::peer(&source).protected,
            "В исходном чате запрещена пересылка"
        );
        let current = convert::message(&self.one(answer.source, answer.id).await?);
        ensure!(
            answer.still_current(&current),
            "Исходное сообщение изменилось или недоступно"
        );
        let reply_to = Some(external_header(&answer, from.into()));
        let updates = self
            .client
            .invoke(&tf::messages::SendMessage {
                no_webpage: true,
                silent: answer.silent,
                background: false,
                clear_draft: false,
                noforwards: false,
                update_stickersets_order: false,
                invert_media: false,
                allow_paid_floodskip: false,
                peer: peer.into(),
                reply_to,
                message: answer.message,
                random_id: answer.nonce,
                reply_markup: None,
                entities: None,
                schedule_date: None,
                schedule_repeat_period: None,
                send_as: None,
                quick_reply_shortcut: None,
                effect: None,
                allow_paid_stars: None,
                suggested_post: None,
                rich_message: None,
            })
            .await?;
        Ok(self.after_send(answer.to, updates, &[answer.nonce], None))
    }
}

fn upload_media(
    input: &Upload,
    parts: upload::Ready,
    media: bool,
    spoiler: bool,
) -> Result<te::InputMedia> {
    let upload::Ready { file, movie } = parts;
    ensure!(
        !spoiler || media,
        "Спойлер нельзя применить к обычному файлу"
    );
    ensure!(
        movie.is_some() == (media && input.is_movie()),
        "Состав вложений изменился"
    );
    if media && input.is_photo() {
        Ok(tt::InputMediaUploadedPhoto {
            spoiler,
            live_photo: false,
            file,
            stickers: None,
            ttl_seconds: None,
            video: None,
        }
        .into())
    } else {
        ensure!(!media || movie.is_some(), "Выберите отправку файлами");
        let mut attributes = vec![
            tt::DocumentAttributeFilename {
                file_name: input.label(),
            }
            .into(),
        ];
        let (mime_type, thumb, nosound_video) = if let Some((v, thumb)) = movie {
            attributes.push(
                tt::DocumentAttributeVideo {
                    round_message: false,
                    supports_streaming: v.streamable,
                    nosound: !v.audio,
                    duration: f64::from(v.duration_ms) / 1000.,
                    w: v.size[0] as i32,
                    h: v.size[1] as i32,
                    preload_prefix_size: None,
                    video_start_ts: None,
                    video_codec: Some(v.codec.into()),
                }
                .into(),
            );
            ("video/mp4".into(), thumb, !v.audio)
        } else {
            (
                mime_guess::from_path(input.label())
                    .first_or_octet_stream()
                    .to_string(),
                None,
                false,
            )
        };
        Ok(tt::InputMediaUploadedDocument {
            nosound_video,
            force_file: !media,
            spoiler,
            file,
            thumb,
            mime_type,
            attributes,
            stickers: None,
            video_cover: None,
            video_timestamp: None,
            ttl_seconds: None,
        }
        .into())
    }
}

impl Service {
    async fn in_album(
        &self,
        p: PeerRef,
        media: te::InputMedia,
        spoiler: bool,
    ) -> Result<te::InputMedia> {
        let msg = self
            .client
            .invoke(&tf::messages::UploadMedia {
                business_connection_id: None,
                peer: p.into(),
                media,
            })
            .await?;
        match msg {
            te::MessageMedia::Photo(photo) => {
                let Some(te::Photo::Photo(v)) = photo.photo else {
                    bail!("Сервер не принял фотографию");
                };
                let id = tt::InputPhoto {
                    id: v.id,
                    access_hash: v.access_hash,
                    file_reference: v.file_reference,
                };
                Ok(tt::InputMediaPhoto {
                    spoiler,
                    live_photo: false,
                    id: id.into(),
                    ttl_seconds: None,
                    video: None,
                }
                .into())
            }
            te::MessageMedia::Document(doc) => {
                let Some(te::Document::Document(v)) = doc.document else {
                    bail!("Сервер не принял документ");
                };
                let id = tt::InputDocument {
                    id: v.id,
                    access_hash: v.access_hash,
                    file_reference: v.file_reference,
                };
                Ok(tt::InputMediaDocument {
                    spoiler,
                    id: id.into(),
                    video_cover: None,
                    video_timestamp: None,
                    ttl_seconds: None,
                    query: None,
                }
                .into())
            }
            _ => bail!("Этот тип файла не поддерживается в альбоме"),
        }
    }

    pub(super) async fn send_explicit(
        &self,
        chat: ChatId,
        p: PeerRef,
        d: Draft,
        markdown: bool,
        preview: bool,
    ) -> Result<Reply> {
        let delivery = d
            .delivery
            .as_ref()
            .filter(|plan| plan.matches(chat, &d, markdown, preview))
            .context("Изменился состав отправки. Проверьте черновик")?;
        let ids = &delivery.ids;
        let reply_to = reply_to(d.target());
        let media_mode = d.send_media();
        ensure!(
            !d.spoiler || d.files.is_empty() || media_mode,
            "Спойлер доступен для фотографий и видео"
        );
        let (message, entities) = self.formatted(&d, markdown).await?;
        let entities = (!entities.is_empty()).then_some(entities);
        let short = (p.id.kind() == PeerKind::User).then(|| message.clone());
        let schedule_date = d.scheduled.map(i32::try_from).transpose()?;
        let silent = d.silent;
        let mut uploads = self.uploads(&d.files, media_mode).await?;
        if let Some(at) = d.scheduled {
            validate_time(at, chrono::Utc::now().timestamp()).map_err(anyhow::Error::msg)?;
        }
        let page = web::attachment(
            &d,
            preview,
            &message,
            entities.as_deref().unwrap_or_default(),
        )?;
        let updates = if uploads.is_empty() && page.is_none() {
            self.client
                .invoke(&tf::messages::SendMessage {
                    no_webpage: !preview,
                    silent,
                    background: false,
                    clear_draft: false,
                    noforwards: false,
                    update_stickersets_order: false,
                    invert_media: false,
                    allow_paid_floodskip: false,
                    peer: p.into(),
                    reply_to,
                    message,
                    random_id: ids[0],
                    reply_markup: None,
                    entities,
                    schedule_date,
                    schedule_repeat_period: d.repeat,
                    send_as: None,
                    quick_reply_shortcut: None,
                    effect: d.effect.map(EffectId::get),
                    allow_paid_stars: None,
                    suggested_post: None,
                    rich_message: None,
                })
                .await?
        } else if uploads.len() == 1 || page.is_some() {
            let (media, above) = if let Some(pair) = page {
                pair
            } else {
                (
                    upload_media(&d.files[0], uploads.remove(0), media_mode, d.spoiler)?,
                    d.caption_first(),
                )
            };
            self.client
                .invoke(&tf::messages::SendMedia {
                    silent,
                    background: false,
                    clear_draft: false,
                    noforwards: false,
                    update_stickersets_order: false,
                    invert_media: above,
                    allow_paid_floodskip: false,
                    peer: p.into(),
                    reply_to,
                    media,
                    message,
                    random_id: ids[0],
                    reply_markup: None,
                    entities,
                    schedule_date,
                    schedule_repeat_period: d.repeat,
                    send_as: None,
                    quick_reply_shortcut: None,
                    effect: d.effect.map(EffectId::get),
                    allow_paid_stars: None,
                    suggested_post: None,
                })
                .await?
        } else {
            let mut multi_media = Vec::with_capacity(uploads.len());
            let mut first = Some((message, entities));
            for (input, file) in d.files.iter().zip(uploads) {
                let uploaded = upload_media(input, file, media_mode, d.spoiler)?;
                let media = self.in_album(p, uploaded, d.spoiler).await?;
                let (message, entities) = first.take().unwrap_or_default();
                multi_media.push(
                    tt::InputSingleMedia {
                        media,
                        message,
                        entities,
                        random_id: ids[multi_media.len()],
                    }
                    .into(),
                );
            }
            if let Some(at) = d.scheduled {
                validate_time(at, chrono::Utc::now().timestamp()).map_err(anyhow::Error::msg)?;
            }
            self.client
                .invoke(&tf::messages::SendMultiMedia {
                    silent,
                    background: false,
                    clear_draft: false,
                    noforwards: false,
                    update_stickersets_order: false,
                    invert_media: d.caption_first(),
                    allow_paid_floodskip: false,
                    peer: p.into(),
                    reply_to,
                    multi_media,
                    schedule_date,
                    send_as: None,
                    quick_reply_shortcut: None,
                    effect: d.effect.map(EffectId::get),
                    allow_paid_stars: None,
                })
                .await?
        };
        if schedule_date.is_some()
            && (d.scheduled != Some(WHEN_ONLINE) || scheduled::queued(&updates))
        {
            return Ok(Reply::Done);
        }
        Ok(self.after_send(chat, updates, ids, short.map(|s| (s, &d))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn uploaded(id: i64) -> te::InputFile {
        tt::InputFile {
            id,
            parts: 1,
            name: "data".into(),
            md5_checksum: String::new(),
        }
        .into()
    }
    #[test]
    fn mixed_album_photo_mp4_and_document_flags_round_trip() -> Result<()> {
        use grammers_client::tl::{Deserializable, Serializable};
        let photo = Upload::disk("фото.JpG".into());
        let movie = Upload::disk("ролик.MP4".into());
        let plain = || upload::Ready {
            file: uploaded(1),
            movie: None,
        };
        assert!(
            matches!(upload_media(&photo,plain(),true,true)?,te::InputMedia::UploadedPhoto(p) if p.spoiler)
        );
        for audio in [false, true] {
            let v = crate::video::mp4::Details {
                size: [720, 1280],
                duration_ms: 2480,
                codec: "h264",
                audio,
                streamable: !audio,
            };
            let parts = || upload::Ready {
                file: uploaded(1),
                movie: Some((v, Some(uploaded(2)))),
            };
            let data = upload_media(&movie, parts(), true, true)?.to_bytes();
            let te::InputMedia::UploadedDocument(doc) = te::InputMedia::from_bytes(&data).unwrap()
            else {
                panic!()
            };
            assert_eq!(doc.mime_type, "video/mp4");
            assert!(doc.spoiler && !doc.force_file && doc.thumb.is_some());
            assert_eq!(doc.nosound_video, !audio);
            assert!(
                matches!(&doc.attributes[0],te::DocumentAttribute::Filename(f) if f.file_name=="ролик.MP4")
            );
            let te::DocumentAttribute::Video(meta) = &doc.attributes[1] else {
                panic!()
            };
            assert!(!meta.round_message);
            assert_eq!((meta.duration, meta.w, meta.h), (2.48, 720, 1280));
            assert_eq!((meta.nosound, meta.supports_streaming), (!audio, !audio));
            assert_eq!(meta.video_codec.as_deref(), Some("h264"));
            assert!(upload_media(&movie, parts(), false, false).is_err());
        }
        assert!(upload_media(&movie, plain(), true, false).is_err());
        assert!(upload_media(&movie, plain(), false, true).is_err());
        let te::InputMedia::UploadedDocument(file) = upload_media(&movie, plain(), false, false)?
        else {
            panic!()
        };
        assert!(file.force_file && !file.spoiler && file.thumb.is_none());
        assert_eq!(file.attributes.len(), 1);
        Ok(())
    }
    #[test]
    fn external_replies_keep_both_dialog_scope_and_utf16_quote() {
        let m = Message {
            chat: 101,
            id: 9,
            text: "✨🦊 встреча".into(),
            ..Default::default()
        };
        let quote = Quotation::select(&m.text, 3, 10, "встреча").unwrap();
        let mut item = CrossReply::new(&m, Some(quote), false);
        item.to = -201;
        item.topic = Some(9);
        let te::InputReplyTo::Message(h) = external_header(&item, te::InputPeer::PeerSelf) else {
            panic!()
        };
        assert_eq!(h.reply_to_msg_id, 9);
        assert_eq!(h.top_msg_id, Some(9));
        assert_eq!(h.quote_offset, Some(4));
        assert!(h.reply_to_peer_id.is_some());
        item.topic = Some(1);
        let te::InputReplyTo::Message(h) = external_header(&item, te::InputPeer::PeerSelf) else {
            panic!()
        };
        assert_eq!(h.top_msg_id, None);
    }
    #[test]
    fn ordinary_replies_general_and_forum_targets() {
        let target = |reply, thread, forum| ReplyTarget::new(reply, thread, forum);
        assert_eq!(target(None, Some(1), true).id, None);
        assert_eq!(target(Some(42), Some(1), true).topic, None);
        assert_eq!(target(None, Some(33), true).id, Some(33));
        assert_eq!(target(Some(33), Some(33), true).topic, None);
        assert_eq!(target(Some(42), Some(33), true).topic, Some(33));
        assert_eq!(target(Some(42), Some(33), false).topic, None);
        assert_eq!(target(None, Some(33), false).id, Some(33));
    }
}

impl Service {
    pub(super) async fn forward(
        &self,
        chat: ChatId,
        ids: Vec<MsgId>,
        to: ChatId,
        options: ForwardOptions,
    ) -> Result<Reply> {
        options.check(&ids).map_err(anyhow::Error::msg)?;
        let peer = self.peer(to).await?;
        let from = self.peer(chat).await?;
        let batch: Vec<i64> = ids.iter().map(|_| rand::random()).collect();
        let updates = self
            .client
            .invoke(&tf::messages::ForwardMessages {
                silent: options.silent,
                background: false,
                with_my_score: false,
                drop_author: options.anonymous,
                drop_media_captions: options.remove_captions,
                noforwards: false,
                allow_paid_floodskip: false,
                from_ephemeral: false,
                from_peer: from.into(),
                random_id: batch.clone(),
                id: ids,
                to_peer: peer.into(),
                top_msg_id: options.topic.filter(|&id| id > 1),
                reply_to: None,
                schedule_date: None,
                schedule_repeat_period: None,
                send_as: None,
                quick_reply_shortcut: None,
                effect: None,
                video_timestamp: None,
                allow_paid_stars: None,
                suggested_post: None,
            })
            .await?;
        Ok(self.after_send(to, updates, &batch, None))
    }
}

#[cfg(test)]
mod quoting {
    use super::*;
    #[test]
    fn selected_characters_use_utf16_offsets_with_emoji_and_topic() {
        let text = "⭐🚀 пример\nи текст";
        let q = Quotation::select(text, 9, 3, "пример").unwrap();
        assert_eq!(q.offset, 4);
        assert!(q.matches(text));
        assert!(!q.matches("⭐🚀 текст"));
        assert!(Quotation::select(text, 3, 9, "ошибка").is_err());
        assert!(Quotation::select(text, 3, 3, "").is_err());
        let mut draft = Draft {
            reply: Some(52),
            quote: Some(q),
            thread: Some(14),
            forum: true,
            ..Default::default()
        };
        let Some(te::InputReplyTo::Message(header)) = reply_to(draft.target()) else {
            panic!()
        };
        assert_eq!(header.reply_to_msg_id, 52);
        assert_eq!(header.top_msg_id, Some(14));
        assert_eq!(header.quote_text.as_deref(), Some("пример"));
        assert_eq!(header.quote_offset, Some(4));
        draft.unreply();
        assert!(draft.target().quote.is_none());
        assert_eq!(draft.target().id, Some(14));
    }
}
