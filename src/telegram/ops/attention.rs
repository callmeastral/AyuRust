use super::*;
use te::messages::Messages as Page;

fn alerts(page: Page, target: AlertTarget, before: MsgId) -> Result<Reply> {
    let (raw, total) = match page {
        Page::Messages(v) => (v.messages, None),
        Page::Slice(v) => (v.messages, Some(v.count)),
        Page::ChannelMessages(v) => (v.messages, Some(v.count)),
        Page::NotModified(_) => bail!("Повторите запрос непрочитанных сообщений"),
    };
    let mut ids = raw
        .into_iter()
        .filter_map(|m| match m {
            te::Message::Message(v) if convert::id(v.peer_id.clone().into()) == target.chat => {
                Some(v.id)
            }
            te::Message::Service(v) if convert::id(v.peer_id.clone().into()) == target.chat => {
                Some(v.id)
            }
            _ => None,
        })
        .filter(|&id| id > 0 && (before == 0 || id < before))
        .collect::<Vec<_>>();
    ids.sort_unstable_by(|a, b| b.cmp(a));
    ids.dedup();
    let total = total.unwrap_or_default().max(ids.len() as i32) as u32;
    Ok(Reply::Alerts { ids, total })
}

impl Service {
    pub(super) async fn unread_alerts(&self, target: AlertTarget, before: MsgId) -> Result<Reply> {
        ensure!(
            target.top.is_none_or(|top| top > 0) && before >= 0,
            "Некорректная позиция в теме"
        );
        let peer = self.peer(target.chat).await?.into();
        let top_msg_id = target.top;
        let offset_id = before;
        let limit = 32;
        let raw = match target.kind {
            AlertKind::Mention => {
                self.client
                    .invoke(&tf::messages::GetUnreadMentions {
                        peer,
                        top_msg_id,
                        offset_id,
                        add_offset: 0,
                        limit,
                        max_id: 0,
                        min_id: 0,
                    })
                    .await?
            }
            AlertKind::Reaction => {
                self.client
                    .invoke(&tf::messages::GetUnreadReactions {
                        peer,
                        top_msg_id,
                        saved_peer_id: None,
                        offset_id,
                        add_offset: 0,
                        limit,
                        max_id: 0,
                        min_id: 0,
                    })
                    .await?
            }
            AlertKind::Vote => {
                self.client
                    .invoke(&tf::messages::GetUnreadPollVotes {
                        peer,
                        top_msg_id,
                        offset_id,
                        add_offset: 0,
                        limit,
                        max_id: 0,
                        min_id: 0,
                    })
                    .await?
            }
        };
        alerts(raw, target, before)
    }

    pub(super) async fn clear_alerts(&self, target: AlertTarget) -> Result<Reply> {
        let top_msg_id = target.top;
        ensure!(top_msg_id.is_none_or(|top| top > 0), "Тема недоступна");
        let p = self.peer(target.chat).await?;
        // AffectedHistory.offset is positive when the operation needs another pass.
        for _ in 0..16 {
            let peer = p.into();
            let te::messages::AffectedHistory::History(state) = match target.kind {
                AlertKind::Mention => {
                    self.client
                        .invoke(&tf::messages::ReadMentions { peer, top_msg_id })
                        .await?
                }
                AlertKind::Reaction => {
                    self.client
                        .invoke(&tf::messages::ReadReactions {
                            peer,
                            top_msg_id,
                            saved_peer_id: None,
                        })
                        .await?
                }
                AlertKind::Vote => {
                    self.client
                        .invoke(&tf::messages::ReadPollVotes { peer, top_msg_id })
                        .await?
                }
            };
            if state.offset <= 0 {
                return Ok(Reply::Done);
            }
        }
        bail!("Часть сообщений осталась непрочитанной. Повторите действие")
    }

    pub(super) async fn read_contents(&self, chat: ChatId, ids: Vec<MsgId>) -> Result<Reply> {
        ensure!(
            !ids.is_empty() && ids.len() <= 100 && ids.iter().all(|&id| id > 0),
            "Некорректные сообщения для отметки"
        );
        let peer = self.peer(chat).await?;
        if peer.id.kind() == PeerKind::Channel {
            let ok = self
                .client
                .invoke(&tf::channels::ReadMessageContents {
                    channel: peer.into(),
                    id: ids,
                })
                .await?;
            ensure!(ok, "Не удалось отметить сообщения прочитанными");
        } else {
            self.client
                .invoke(&tf::messages::ReadMessageContents { id: ids })
                .await?;
        }
        Ok(Reply::Done)
    }
}
