use super::*;

pub(super) fn topic(v: tt::ForumTopic, date: i32) -> Topic {
    Topic {
        id: v.id,
        title: v.title,
        notify: convert::notification_rule(v.notify_settings),
        closed: v.closed,
        pinned: v.pinned,
        hidden: v.hidden,
        emoji: v.icon_emoji_id.filter(|&id| id != 0),
        unread: v.unread_count.max(0),
        alerts: AlertCounts::new(
            v.unread_mentions_count,
            v.unread_reactions_count,
            v.unread_poll_votes_count,
        ),
        read: v.read_inbox_max_id,
        color: v.icon_color as u32,
        last: v.top_message,
        date,
        preview: None,
    }
}

fn edit(peer: te::InputPeer, change: &TopicChange) -> Result<tf::messages::EditForumTopic> {
    let mut req = tf::messages::EditForumTopic {
        peer,
        topic_id: change.id,
        title: None,
        icon_emoji_id: None,
        closed: None,
        hidden: None,
    };
    // The close and hide switches each require a separate RPC.
    match &change.action {
        TopicAction::Edit {
            before,
            name,
            previous,
            emoji,
        } => {
            if before != name.trim() {
                req.title = Some(name.trim().into());
            }
            if previous != emoji {
                ensure!(change.id > 1 && *emoji != Some(0), "Значок темы недоступен");
                // An omitted field leaves the icon unchanged. A zero resets it.
                req.icon_emoji_id = Some(emoji.unwrap_or(0));
            }
            ensure!(
                req.title.is_some() || req.icon_emoji_id.is_some(),
                "Изменений нет"
            );
        }
        TopicAction::Close(next) => req.closed = Some(*next),
        TopicAction::Hide(next) if change.id == 1 => req.hidden = Some(*next),
        _ => bail!("Выберите одно действие с темой"),
    }
    Ok(req)
}

impl Service {
    pub(super) async fn set_topic_mute(
        &self,
        chat: ChatId,
        top: MsgId,
        until: i32,
    ) -> Result<Reply> {
        ensure!(
            top > 0 && until >= 0,
            "Некорректная тема или срок уведомлений"
        );
        let p = self.peer(chat).await?;
        let ok = self
            .client
            .invoke(&mute_request(p.into(), top, until))
            .await?;
        ensure!(ok, "Telegram не подтвердил изменение уведомлений темы");
        Ok(Reply::Done)
    }

    async fn check_topic_rights(&self, p: PeerRef) -> Result<()> {
        ensure!(p.id.kind() == PeerKind::Channel, "Нужна группа с темами");
        let id = p.id.bare_id().context("Нет ID группы")?;
        let te::messages::ChatFull::Full(data) = self
            .client
            .invoke(&tf::channels::GetFullChannel { channel: p.into() })
            .await?;
        let allowed=data.chats.iter().any(|raw|matches!(raw,te::Chat::Channel(c)
            if c.id==id && !c.left && !c.min && c.megagroup && c.forum && !c.monoforum && !c.broadcast &&
            (c.creator || matches!(&c.admin_rights,Some(te::ChatAdminRights::Rights(a)) if a.manage_topics))));
        ensure!(allowed, "Нет права управлять темами в этой группе");
        Ok(())
    }
    async fn topic_rows_by_id(
        &self,
        p: PeerRef,
        mut ids: Vec<MsgId>,
    ) -> Result<Vec<(MsgId, Option<Topic>)>> {
        ids.sort_unstable();
        ids.dedup();
        ensure!(
            !ids.is_empty() && ids.len() <= TOPIC_SUMMARY_LIMIT && ids[0] > 0,
            "Тема недоступна"
        );
        let te::messages::ForumTopics::Topics(data) = self
            .client
            .invoke(&tf::messages::GetForumTopicsById {
                peer: p.into(),
                topics: ids.clone(),
            })
            .await?;
        let mut last = self
            .topic_messages(p, data.users, data.chats, data.messages)
            .await?;
        Ok(data
            .topics
            .into_iter()
            .filter_map(|v| match v {
                te::ForumTopic::Topic(t)
                    if !t.short
                        && ids.binary_search(&t.id).is_ok()
                        && PeerId::from(t.peer.clone()) == p.id =>
                {
                    let msg = last.remove(&t.top_message);
                    let date = msg.as_ref().map_or(t.date, |m| m.time as i32);
                    let mut row = topic(t, date);
                    row.preview = msg.as_ref().and_then(TopicPreview::from_message);
                    Some((row.id, Some(row)))
                }
                te::ForumTopic::Deleted(t) if t.id != 1 && ids.binary_search(&t.id).is_ok() => {
                    Some((t.id, None))
                }
                _ => None,
            })
            .collect())
    }
    pub(super) async fn current_topic(&self, p: PeerRef, id: MsgId) -> Result<Option<Topic>> {
        self.topic_rows_by_id(p, vec![id])
            .await?
            .into_iter()
            .find_map(|(top, row)| (top == id).then_some(row))
            .context("Тема больше недоступна")
    }
    pub(super) async fn topic_summaries(&self, chat: ChatId, ids: Vec<MsgId>) -> Result<Reply> {
        let rows = self.topic_rows_by_id(self.peer(chat).await?, ids).await?;
        Ok(Reply::Forum {
            topics: rows.into_iter().filter_map(|(_, row)| row).collect(),
            next: None,
        })
    }
    pub(super) async fn change_topic(&self, change: TopicChange) -> Result<Reply> {
        let p = self.peer(change.chat).await?;
        self.check_topic_rights(p).await?;
        let current = if change.id > 0 {
            self.current_topic(p, change.id).await?
        } else {
            None
        };
        change
            .validate(current.as_ref())
            .map_err(anyhow::Error::msg)?;
        match &change.action {
            TopicAction::Create {
                name,
                color,
                emoji,
                random,
            } => {
                self.client
                    .invoke(&tf::messages::CreateForumTopic {
                        title_missing: false,
                        peer: p.into(),
                        title: name.trim().to_owned(),
                        icon_color: Some(*color as i32),
                        icon_emoji_id: *emoji,
                        random_id: *random,
                        send_as: None,
                    })
                    .await?;
            }
            TopicAction::Pin(next) => {
                self.client
                    .invoke(&tf::messages::UpdatePinnedForumTopic {
                        peer: p.into(),
                        topic_id: change.id,
                        pinned: *next,
                    })
                    .await?;
            }
            _ => {
                self.client.invoke(&edit(p.into(), &change)?).await?;
            }
        }
        Ok(Reply::Done)
    }
}

fn mute_request(peer: te::InputPeer, top: MsgId, until: i32) -> tf::account::UpdateNotifySettings {
    tf::account::UpdateNotifySettings {
        peer: tt::InputNotifyForumTopic {
            peer,
            top_msg_id: top,
        }
        .into(),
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn topic_mute_uses_only_the_topic_peer_and_the_mute_flag() {
        let req = mute_request(te::InputPeer::Empty, 84, i32::MAX);
        let te::InputNotifyPeer::InputNotifyForumTopic(v) = req.peer else {
            panic!("not a topic")
        };
        assert_eq!(v.top_msg_id, 84);
        let te::InputPeerNotifySettings::Settings(settings) = req.settings;
        assert_eq!(settings.mute_until, Some(i32::MAX));
        assert!(
            settings.show_previews.is_none()
                && settings.silent.is_none()
                && settings.sound.is_none()
                && settings.stories_muted.is_none()
        );
    }
    #[test]
    fn topic_icon_change_omits_unchanged_fields_and_reset_uses_zero() {
        let make = |id, previous, emoji, name: &str| TopicChange {
            chat: -201,
            id,
            action: TopicAction::Edit {
                before: "Планы".into(),
                name: name.into(),
                previous,
                emoji,
            },
        };
        let request = |v: &TopicChange| edit(te::InputPeer::Empty, v);
        let change = make(84, None, Some(34), "Планы");
        let update = request(&change).unwrap();
        assert_eq!(update.title, None);
        assert_eq!(update.icon_emoji_id, Some(34));
        assert!(update.hidden.is_none() && update.closed.is_none());
        assert!(matches!(
            change.notice(),
            Some(crate::telegram::TopicNotice::Edited {
                title: None,
                emoji: Some(34),
                ..
            })
        ));
        let rename = request(&make(84, Some(34), Some(34), "Новости")).unwrap();
        assert_eq!(rename.icon_emoji_id, None);
        assert_eq!(rename.title.as_deref(), Some("Новости"));
        let reset = make(84, Some(34), None, "Новое");
        let update = request(&reset).unwrap();
        assert_eq!(update.icon_emoji_id, Some(0));
        assert_eq!(update.title.as_deref(), Some("Новое"));
        assert!(matches!(
            reset.notice(),
            Some(crate::telegram::TopicNotice::Edited { emoji: Some(0), .. })
        ));
        assert!(request(&make(84, None, None, "Планы")).is_err());
        assert!(request(&make(84, None, Some(0), "Планы")).is_err());
        assert!(request(&make(1, None, Some(3), "Планы")).is_err());
    }

    #[test]
    fn hide_close_and_rename_are_disjoint() {
        let call = |id, action| {
            edit(
                te::InputPeer::Empty,
                &TopicChange {
                    chat: -201,
                    id,
                    action,
                },
            )
        };
        let close = call(18, TopicAction::Close(false)).unwrap();
        assert!(close.hidden.is_none() && close.title.is_none() && close.closed == Some(false));
        let hide = call(1, TopicAction::Hide(true)).unwrap();
        assert!(hide.closed.is_none() && hide.title.is_none() && hide.hidden == Some(true));
        assert!(call(42, TopicAction::Hide(true)).is_err());
        let name = call(
            42,
            TopicAction::Edit {
                previous: None,
                emoji: None,
                before: "А".into(),
                name: "Встречи".into(),
            },
        )
        .unwrap();
        assert!(
            name.closed.is_none()
                && name.hidden.is_none()
                && name.title.as_deref() == Some("Встречи")
        );
    }
}
