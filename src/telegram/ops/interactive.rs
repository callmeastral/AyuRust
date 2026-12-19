use super::*;

impl Service {
    pub(super) async fn post_media(
        &self,
        chat: ChatId,
        media: te::InputMedia,
        message: String,
        silent: bool,
        reply: ReplyTarget,
    ) -> Result<Reply> {
        self.post_media_id(chat, media, message, silent, reply, rand::random())
            .await
    }
    pub(super) async fn post_media_id(
        &self,
        chat: ChatId,
        media: te::InputMedia,
        message: String,
        silent: bool,
        reply: ReplyTarget,
        random_id: i64,
    ) -> Result<Reply> {
        let peer = self.peer(chat).await?;
        let reply_to = super::outbound::reply_to(reply);
        let updates = self
            .client
            .invoke(&tf::messages::SendMedia {
                silent,
                background: false,
                clear_draft: false,
                noforwards: false,
                update_stickersets_order: false,
                invert_media: false,
                allow_paid_floodskip: false,
                peer: peer.into(),
                reply_to,
                media,
                message,
                random_id,
                reply_markup: None,
                entities: None,
                schedule_date: None,
                schedule_repeat_period: None,
                send_as: None,
                quick_reply_shortcut: None,
                effect: None,
                allow_paid_stars: None,
                suggested_post: None,
            })
            .await?;
        Ok(self.after_send(chat, updates, &[random_id], None))
    }

    pub(super) fn after_send(
        &self,
        chat: ChatId,
        updates: te::Updates,
        expected: &[i64],
        short: Option<(String, &Draft)>,
    ) -> Reply {
        receipt(chat, convert::id(self.me.id), updates, expected, short)
    }
}

fn receipt(
    chat: ChatId,
    me: ChatId,
    updates: te::Updates,
    expected: &[i64],
    short: Option<(String, &Draft)>,
) -> Reply {
    let mut missing = Vec::new();
    let mut messages = Vec::new();
    let mut raw = Vec::new();
    let updates = match updates {
        te::Updates::UpdateShortSentMessage(s) => {
            if let Some((body, d)) = short.filter(|_| s.id > 0 && expected.len() == 1) {
                let entities = if let Some(v) = s.entities {
                    convert::entities(&body, &v)
                } else {
                    d.entities.clone()
                };
                let mut media =
                    convert::media(s.media.and_then(grammers_client::media::Media::from_raw));
                if media.expiring {
                    media.title = "Временное вложение".into();
                    media.thumb = None;
                }
                let time = i64::from(s.date);
                messages.push(Message {
                    chat,
                    id: s.id,
                    sender: me,
                    time,
                    text: body,
                    outgoing: true,
                    media: media.into(),
                    entities: entities.into(),
                    silent_delivery: d.silent,
                    reply: d.target().id,
                    meta: crate::model::MessageFields {
                        reply_extra: ReplyExtra::quoted(&d.quote),
                        effect: d.effect,
                        ..Default::default()
                    }
                    .into(),
                    thread: d.thread,
                    expires: s.ttl_period.map(|ttl| time + i64::from(ttl)),
                    ..Default::default()
                });
            } else if s.id > 0 {
                missing.push(s.id);
            }
            Vec::new()
        }
        te::Updates::Updates(u) => u.updates,
        te::Updates::Combined(u) => u.updates,
        te::Updates::UpdateShort(u) => vec![u.update],
        _ => Vec::new(),
    };
    let mapped = updates
        .iter()
        .any(|u| matches!(u, te::Update::MessageId(_)));
    for update in updates {
        match update {
            te::Update::MessageId(v) if v.id > 0 && expected.contains(&v.random_id) => {
                missing.push(v.id)
            }
            te::Update::NewMessage(v) => raw.push(v.message),
            te::Update::NewChannelMessage(v) => raw.push(v.message),
            _ => (),
        }
    }
    missing.sort_unstable();
    missing.dedup();
    for m in raw {
        let te::Message::Message(m) = m else {
            continue;
        };
        if m.id <= 0 || convert::id(m.peer_id.clone().into()) != chat {
            continue;
        }
        if mapped && !missing.contains(&m.id) || !mapped && !m.out {
            continue;
        }
        missing.retain(|&id| id != m.id);
        messages.push(convert::confirmed(m, me));
    }
    messages.sort_by_key(|m| m.id);
    messages.dedup_by_key(|m| m.id);
    Reply::Delivered {
        chat,
        messages,
        missing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use grammers_client::tl::{Deserializable, Serializable};

    fn full(chat: i64, id: i32) -> te::Update {
        let p: te::Peer = tt::PeerUser { user_id: chat }.into();
        let mut bytes = vec![0; 8]; // Two empty TL flags words
        bytes.extend(id.to_le_bytes());
        bytes.extend(p.to_bytes());
        bytes.extend(801i32.to_le_bytes());
        bytes.extend("Готово".to_string().to_bytes());
        let mut msg = tt::Message::from_bytes(&bytes).unwrap();
        msg.out = true;
        msg.grouped_id = Some(876);
        msg.ttl_period = Some(100);
        msg.noforwards = true;
        msg.entities = Some(vec![
            tt::MessageEntityBold {
                offset: 0,
                length: 6,
            }
            .into(),
        ]);
        tt::UpdateNewMessage {
            message: msg.into(),
            pts: 99,
            pts_count: 1,
        }
        .into()
    }
    fn mapped(id: i32, random_id: i64) -> te::Update {
        tt::UpdateMessageId { id, random_id }.into()
    }
    #[test]
    fn receipt_maps_only_this_batch_without_refetching_full_messages() {
        let updates = tt::Updates {
            users: vec![],
            chats: vec![],
            date: 800,
            seq: 1,
            updates: vec![
                full(22, 801),
                full(33, 802),
                mapped(801, 11),
                mapped(802, 12),
                mapped(803, 13),
                mapped(804, 14),
                full(22, 804),
                full(22, 805),
                full(22, 801),
                full(22, 803),
            ],
        };
        let Reply::Delivered {
            messages, missing, ..
        } = receipt(22, 1, updates.into(), &[11, 12, 13], None)
        else {
            panic!()
        };
        assert_eq!(missing, [802]);
        assert_eq!(messages.len(), 2);
        assert_eq!((messages[0].id, messages[1].id), (801, 803));
        assert_eq!(messages[0].sender, 1);
        assert_eq!(messages[0].meta.album, Some(876));
        assert_eq!(messages[0].expires, Some(901));
        assert!(messages[0].protected);
        assert_eq!(messages[0].entities[0].kind, EntityType::Bold);
    }
    #[test]
    fn receipt_short_keeps_server_entities_and_expiry() {
        let short = tt::UpdateShortSentMessage {
            out: true,
            id: 27,
            pts: 22,
            pts_count: 1,
            date: 200,
            media: None,
            entities: Some(vec![
                tt::MessageEntityBold {
                    offset: 3,
                    length: 2,
                }
                .into(),
            ]),
            ttl_period: Some(60),
        };
        let d = Draft {
            reply: Some(24),
            effect: EffectId::new(71),
            silent: true,
            ..Default::default()
        };
        let Reply::Delivered {
            messages, missing, ..
        } = receipt(33, 88, short.into(), &[10], Some(("🚗 Да".into(), &d)))
        else {
            panic!()
        };
        assert!(missing.is_empty());
        let m = &messages[0];
        assert!(m.outgoing && m.silent_delivery);
        assert_eq!(m.reply, Some(24));
        assert_eq!(m.meta.effect, EffectId::new(71));
        assert_eq!(m.entities[0].start, 5);
        assert_eq!(m.expires, Some(260));
    }
}
