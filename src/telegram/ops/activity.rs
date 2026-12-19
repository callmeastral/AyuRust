use super::*;
use std::collections::HashMap;

fn offset(more: Option<String>, last: &Option<String>) -> Option<String> {
    more.filter(|s| !s.is_empty() && s.len() <= 1024 && last.as_ref() != Some(s))
}
fn row(
    peers: &HashMap<ChatId, Chat>,
    peer: te::Peer,
    date: i32,
    action: Participation,
) -> Participant {
    let id = convert::id(peer.into());
    Participant {
        id,
        date,
        action,
        peer: peers.get(&id).cloned(),
    }
}

impl Service {
    async fn read_participants(
        &self,
        peer: te::InputPeer,
        room: &Peer,
        m: &Message,
    ) -> Result<ActivityPage> {
        ensure!(
            m.outgoing && matches!(convert::peer(room).kind, Kind::User | Kind::Group),
            "Отметки недоступны для этого сообщения"
        );
        self.policy()
            .await
            .check(room, chrono::Utc::now().timestamp().saturating_sub(m.time))?;
        let msg_id = m.id;
        if matches!(room, Peer::User(_)) {
            let te::OutboxReadDate::Date(v) = self
                .client
                .invoke(&tf::messages::GetOutboxReadDate { peer, msg_id })
                .await?;
            ensure!(v.date > 0, "Telegram не вернул время прочтения");
            return Ok(ActivityPage {
                rows: vec![Participant {
                    id: m.chat,
                    peer: Some(convert::peer(room)),
                    date: v.date,
                    action: Participation::Read,
                }],
                total: 1,
                next: None,
            });
        }
        let list = self
            .client
            .invoke(&tf::messages::GetMessageReadParticipants { peer, msg_id })
            .await?;
        let me = convert::id(self.me.id);
        let mut rows = Vec::new();
        let mut known = Vec::new();
        for te::ReadParticipantDate::Date(r) in list {
            if r.user_id <= 0 || r.user_id == me {
                continue;
            }
            if let Ok(p) = self.peer(r.user_id).await {
                known.push(p.into());
            }
            rows.push(Participant {
                id: r.user_id,
                peer: None,
                date: r.date,
                action: Participation::Read,
            });
        }
        // A read receipt is still useful if the peer does not have a locally
        // available reference. Do not query arbitrary IDs outside the result.
        if !known.is_empty()
            && let Ok(users) = self.client.invoke(&tf::users::GetUsers { id: known }).await
        {
            let people = self.peers_from(users, vec![]).await?;
            for r in &mut rows {
                r.peer = people.get(&r.id).cloned();
            }
        }
        rows.sort_unstable_by_key(|v| std::cmp::Reverse(v.date));
        Ok(ActivityPage {
            total: rows.len(),
            rows,
            next: None,
        })
    }
    pub(super) async fn activity(&self, q: ActivityRequest) -> Result<Reply> {
        ensure!(
            q.id > 0
                && q.offset
                    .as_ref()
                    .is_none_or(|s| !s.is_empty() && s.len() <= 1024),
            "Некорректная позиция в списке"
        );
        let p = self.peer(q.chat).await?;
        let msg = self.one(q.chat, q.id).await?;
        let room = match msg.peer() {
            Some(peer) => peer.clone(),
            None => self.client.resolve_peer(p).await?,
        };
        let c = convert::peer(&room);
        let m = convert::message(&msg);
        ensure!(
            c.id == q.chat
                && !c.left
                && !matches!(c.kind, Kind::Channel | Kind::Saved)
                && !m.service
                && !m.media.expiring
                && m.expires.is_none_or(|t| t > chrono::Utc::now().timestamp()),
            "Список для этого сообщения недоступен"
        );
        if q.kind != ActivityKind::Read {
            ensure!(
                q.kind.permits(&c, &m, chrono::Utc::now().timestamp()),
                "Telegram не открыл этот список"
            );
        }
        let peer = p.into();
        let id = q.id;
        let page = match q.kind {
            ActivityKind::Read => self.read_participants(peer, &room, &m).await?,
            ActivityKind::Reactions(filter) => {
                let te::messages::MessageReactionsList::List(page) = self
                    .client
                    .invoke(&tf::messages::GetMessageReactionsList {
                        peer,
                        id,
                        reaction: filter
                            .as_ref()
                            .map(super::reactions::input_key)
                            .transpose()?,
                        offset: q.offset.clone(),
                        limit: 60,
                    })
                    .await?;
                let people = self.peers_from(page.users, page.chats).await?;
                let rows = page
                    .reactions
                    .into_iter()
                    .filter_map(|te::MessagePeerReaction::Reaction(r)| {
                        let label =
                            convert::reaction_key(&r.reaction).filter(ReactionKey::ordinary)?;
                        Some(row(
                            &people,
                            r.peer_id,
                            r.date,
                            Participation::Reaction(label),
                        ))
                    })
                    .collect();
                ActivityPage {
                    rows,
                    next: offset(page.next_offset, &q.offset),
                    total: page.count.max(0) as usize,
                }
            }
            ActivityKind::Votes(option) => {
                ensure!(
                    q.poll.is_some() && m.media.survey.as_ref().map(|p| p.id) == q.poll,
                    "Опрос изменился"
                );
                let te::messages::VotesList::List(page) = self
                    .client
                    .invoke(&tf::messages::GetPollVotes {
                        peer,
                        id,
                        option: option.clone(),
                        offset: q.offset.clone(),
                        limit: 60,
                    })
                    .await?;
                let people = self.peers_from(page.users, page.chats).await?;
                let rows = page
                    .votes
                    .into_iter()
                    .map(|v| {
                        let (peer, date, keys) = match v {
                            te::MessagePeerVote::Vote(r) => (r.peer, r.date, vec![r.option]),
                            te::MessagePeerVote::Multiple(r) => (r.peer, r.date, r.options),
                            te::MessagePeerVote::InputOption(r) => {
                                (r.peer, r.date, option.clone().into_iter().collect())
                            }
                        };
                        row(&people, peer, date, Participation::Vote(keys))
                    })
                    .collect();
                ActivityPage {
                    rows,
                    next: offset(page.next_offset, &q.offset),
                    total: page.count.max(0) as usize,
                }
            }
        };
        Ok(Reply::Activity(page))
    }
}
