use super::*;

pub(super) fn rows(chat: ChatId, result: te::messages::Messages) -> Vec<Message> {
    use te::messages::Messages as R;
    let raw = match result {
        R::Messages(m) => m.messages,
        R::Slice(m) => m.messages,
        R::ChannelMessages(m) => m.messages,
        R::NotModified(_) => return Vec::new(),
    };
    let mut messages = raw
        .into_iter()
        .filter_map(|r| {
            let te::Message::Message(m) = r else {
                return None;
            };
            if convert::id(m.peer_id.into()) != chat {
                return None;
            }
            let entities = convert::entities(&m.message, m.entities.as_deref().unwrap_or_default());
            let kind = match &m.media {
                None | Some(te::MessageMedia::Empty) => MediaKind::None,
                Some(te::MessageMedia::WebPage(_)) => MediaKind::Web,
                Some(te::MessageMedia::Photo(_)) => MediaKind::Photo,
                Some(te::MessageMedia::Document(_)) => MediaKind::File,
                _ => MediaKind::Other,
            };
            let plain = matches!(kind, MediaKind::None | MediaKind::Web)
                && m.fwd_from.is_none()
                && m.via_bot_id.is_none()
                && m.entities
                    .as_ref()
                    .is_none_or(|v| v.len() == entities.len());
            let locked = m.suggested_post.is_some()
                || m.grouped_id.is_some()
                || m.video_processing_pending
                || m.rich_message.is_some()
                || m.quick_reply_shortcut_id.is_some()
                || m.reply_markup.is_some();
            let schedule = ScheduleInfo {
                plain,
                locked,
                media_above: m.invert_media,
                no_preview: kind != MediaKind::Web,
                edited: m.edit_date,
                period: m.schedule_repeat_period,
            };
            Some(Message {
                chat,
                id: m.id,
                time: i64::from(m.date),
                text: m.message,
                entities: entities.into(),
                protected: m.noforwards,
                meta: crate::model::MessageFields {
                    schedule: Some(Arc::new(schedule)),
                    ..Default::default()
                }
                .into(),
                outgoing: true,
                media: Media {
                    kind,
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            })
        })
        .collect::<Vec<_>>();
    messages.sort_by_key(|m| (m.time, m.id));
    messages
}
pub(super) fn queued(updates: &te::Updates) -> bool {
    let check = |v: &te::Update| matches!(v, te::Update::NewScheduledMessage(_));
    match updates {
        te::Updates::Updates(v) => v.updates.iter().any(check),
        te::Updates::Combined(v) => v.updates.iter().any(check),
        te::Updates::UpdateShort(v) => check(&v.update),
        _ => false,
    }
}
impl Service {
    pub(super) async fn move_scheduled(&self, change: Replan) -> Result<Reply> {
        let chat = change.chat;
        let p = self.peer(chat).await?;
        if change.date == WHEN_ONLINE {
            ensure!(
                p.id.kind() == PeerKind::User && p.id != self.me.id,
                "Нужен личный чат"
            );
        }
        // Scheduled ids use a separate sequence. Re-read the scheduled queue
        // immediately before editing, including date, contents and edit date.
        let result = self
            .client
            .invoke(&tf::messages::GetScheduledMessages {
                peer: p.into(),
                id: vec![change.id],
            })
            .await?;
        let current = rows(chat, result)
            .into_iter()
            .find(|m| m.id == change.id)
            .context("Сообщения больше нет в очереди")?;
        change
            .check(&current, chrono::Utc::now().timestamp())
            .map_err(anyhow::Error::msg)?;
        let (message, entities) = if let Some((text, spans)) = change.text {
            let (s, entities) = self
                .formatted(
                    &Draft {
                        text,
                        entities: spans,
                        ..Default::default()
                    },
                    false,
                )
                .await?;
            (Some(s), Some(entities))
        } else {
            (None, None)
        };
        self.client
            .invoke(&tf::messages::EditMessage {
                no_webpage: change.options.no_preview,
                invert_media: change.options.media_above,
                peer: p.into(),
                id: change.id,
                message,
                media: None,
                reply_markup: None,
                entities,
                schedule_date: Some(i32::try_from(change.date)?),
                schedule_repeat_period: change.options.period,
                quick_reply_shortcut_id: None,
                rich_message: None,
            })
            .await?;
        Ok(Reply::Done)
    }
}
