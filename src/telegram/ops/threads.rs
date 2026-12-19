use super::*;

#[derive(Clone, Copy)]
enum Slice {
    Older(MsgId),
    BeforeTime(i32),
    Around { at: MsgId, newer: bool },
}

struct Page {
    messages: Vec<Message>,
    older_end: bool,
    newer_end: bool,
    root_missing: bool,
}
fn replies(
    mut messages: Vec<Message>,
    raw_count: usize,
    chat: ChatId,
    top: MsgId,
    slice: Slice,
) -> Page {
    // A direct non-forum reply carries its parent in `thread`. Only an
    // explicit forum header can contradict the requested topic.
    messages.retain(|m| {
        m.chat == chat
            && m.id > 0
            && (m.id == top || m.non_topic_reply || m.thread.is_none_or(|topic| topic == top))
    });
    messages.sort_unstable_by_key(|m| m.id);
    messages.dedup_by_key(|m| m.id);
    let root = messages
        .binary_search_by_key(&top, |m| m.id)
        .ok()
        .map(|i| messages.remove(i));
    let (older_end, newer_end) = match slice {
        Slice::Older(before) => {
            messages.retain(|m| before == 0 || m.id < before);
            (raw_count < 64 || messages.is_empty(), false)
        }
        Slice::BeforeTime(start) => {
            messages.retain(|m| m.time < i64::from(start));
            (raw_count < 64, false)
        }
        Slice::Around { at, newer } => {
            if newer {
                messages.retain(|m| m.id > at)
            }
            let older = !newer && messages.iter().filter(|m| m.id < at).count() < 32;
            let newer = messages.iter().filter(|m| m.id > at).count() < if newer { 63 } else { 31 };
            (older, newer)
        }
    };
    for m in &mut messages {
        m.thread = Some(top);
        if top > 1 {
            m.non_topic_reply = false;
        }
    }
    let need_root = older_end && top != 1;
    let root_missing = need_root && root.is_none();
    if need_root && let Some(m) = root {
        let index = messages.partition_point(|v| v.id < top);
        messages.insert(index, m);
    }
    Page {
        messages,
        older_end,
        newer_end,
        root_missing,
    }
}

impl Service {
    pub(super) async fn discussion(&self, origin: ChatId, post: MsgId) -> Result<Reply> {
        let peer = self.peer(origin).await?;
        let te::messages::DiscussionMessage::Message(data) = self
            .client
            .invoke(&tf::messages::GetDiscussionMessage {
                peer: peer.into(),
                msg_id: post,
            })
            .await?;
        let mut peers = self.peers_from(data.users, data.chats).await?;
        // The linked copy opening the thread is the final item in descending order.
        let Some(te::Message::Message(first)) = data.messages.last() else {
            bail!("Обсуждение недоступно");
        };
        let te::Peer::Channel(ref p) = first.peer_id else {
            bail!("Группа обсуждения недоступна");
        };
        let group = PeerId::channel(p.channel_id)
            .map(convert::id)
            .context("Некорректный ID обсуждения")?;
        let target = peers.remove(&group).context("Обсуждение не найдено")?;
        ensure!(
            target.kind == Kind::Group && first.id > 0,
            "Не удалось открыть комментарии"
        );
        Ok(Reply::Discussion {
            target,
            top: first.id,
            read: data.read_inbox_max_id.unwrap_or_default(),
        })
    }
    async fn get_replies(&self, chat: ChatId, top: MsgId, slice: Slice) -> Result<Page> {
        let p = self.peer(chat).await?;
        ensure!(
            top > 0 && p.id.kind() == PeerKind::Channel,
            "Тема недоступна"
        );
        let (offset_id, offset_date, add_offset) = match slice {
            Slice::Older(before) => (before, 0, 0),
            Slice::BeforeTime(start) => {
                ensure!(start > 0, "Некорректная дата");
                (0, start, 0)
            }
            Slice::Around { at, newer } => {
                ensure!(at > 0, "Сообщение недоступно");
                (at, 0, if newer { -64 } else { -32 })
            }
        };
        let raw = self
            .client
            .invoke(&tf::messages::GetReplies {
                peer: p.into(),
                msg_id: top,
                offset_id,
                offset_date,
                add_offset,
                limit: 64,
                max_id: 0,
                min_id: 0,
                hash: 0,
            })
            .await?;
        let (list, users, chats) = match raw {
            te::messages::Messages::Messages(v) => (v.messages, v.users, v.chats),
            te::messages::Messages::Slice(v) => (v.messages, v.users, v.chats),
            te::messages::Messages::ChannelMessages(v) => (v.messages, v.users, v.chats),
            te::messages::Messages::NotModified(_) => bail!("Обновите тему"),
        };
        let total = list.len();
        let people = self.peers_from(users, chats).await?;
        let me = convert::id(self.me.id);
        let messages = list
            .into_iter()
            .filter_map(|raw| convert::thread_content(raw, me, &people))
            .collect();
        let mut page = replies(messages, total, chat, top, slice);
        // Some servers omit the discussion starter from the last batch.
        // Fetch that one missing row only. Do not re-fetch all 64 replies.
        if page.root_missing {
            match self.fetch(p, &[top]).await {
                Ok(roots) => {
                    if let Some(root) = roots.into_iter().find(|m| m.id == top && m.chat == chat) {
                        let i = page.messages.partition_point(|m| m.id < top);
                        page.messages.insert(i, root);
                    }
                }
                Err(e) if page.messages.is_empty() => return Err(e),
                Err(_) => {}
            }
        }
        Ok(page)
    }
    // Both requests stay in the same topic. The second page starts at a
    // surviving message or the topic root. No local copy id is transmitted.
    pub(super) async fn thread_by_date(
        &self,
        chat: ChatId,
        top: MsgId,
        start: i32,
    ) -> Result<Reply> {
        let mut before = self
            .get_replies(chat, top, Slice::BeforeTime(start))
            .await?;
        let at = before.messages.last().map_or(top, |m| m.id.max(top));
        let later = self
            .get_replies(chat, top, Slice::Around { at, newer: true })
            .await?;
        before
            .messages
            .extend(later.messages.into_iter().filter(|m| m.id > at));
        Ok(Reply::Around {
            messages: before.messages,
            older_end: before.older_end,
            newer_end: later.newer_end,
        })
    }

    pub(super) async fn thread_page(
        &self,
        chat: ChatId,
        top: MsgId,
        before: MsgId,
    ) -> Result<Reply> {
        let page = self.get_replies(chat, top, Slice::Older(before)).await?;
        Ok(Reply::History {
            messages: page.messages,
            end: page.older_end,
        })
    }
    pub(super) async fn thread_window(
        &self,
        chat: ChatId,
        top: MsgId,
        id: MsgId,
        newer: bool,
    ) -> Result<Reply> {
        let Page {
            messages,
            older_end,
            newer_end,
            ..
        } = self
            .get_replies(chat, top, Slice::Around { at: id, newer })
            .await?;
        if newer {
            Ok(Reply::History {
                messages,
                end: newer_end,
            })
        } else {
            Ok(Reply::Around {
                messages,
                older_end,
                newer_end,
            })
        }
    }
    pub(super) async fn topic_messages(
        &self,
        peer: PeerRef,
        users: Vec<te::User>,
        chats: Vec<te::Chat>,
        messages: Vec<te::Message>,
    ) -> Result<std::collections::HashMap<MsgId, Message>> {
        let people = self.peers_from(users, chats).await?;
        let chat = convert::id(peer.id);
        Ok(messages
            .into_iter()
            .filter_map(|m| convert::brief(m, convert::id(self.me.id), &people))
            .filter(|m| m.chat == chat && m.id > 0)
            .map(|m| (m.id, m))
            .collect())
    }
    pub(super) async fn forum(
        &self,
        chat: ChatId,
        offset: Option<TopicOffset>,
        query: String,
    ) -> Result<Reply> {
        let p = self.peer(chat).await?;
        let at = offset.unwrap_or_default();
        let te::messages::ForumTopics::Topics(data) = self
            .client
            .invoke(&tf::messages::GetForumTopics {
                peer: p.into(),
                q: (!query.trim().is_empty()).then(|| query.trim().to_owned()),
                offset_date: at.date,
                offset_id: at.last,
                offset_topic: at.top,
                limit: 50,
            })
            .await?;
        let n = data.topics.len();
        let mut last = self
            .topic_messages(p, data.users, data.chats, data.messages)
            .await?;
        let mut next = None;
        let mut topics = Vec::with_capacity(n);
        for item in data.topics {
            let te::ForumTopic::Topic(v) = item else {
                continue;
            };
            if PeerId::from(v.peer.clone()) != p.id {
                continue;
            }
            let msg = last.remove(&v.top_message);
            let date = msg.as_ref().map_or(v.date, |m| m.time as i32);
            next = Some(TopicOffset {
                date: if data.order_by_create_date {
                    v.date
                } else {
                    date
                },
                last: v.top_message,
                top: v.id,
            });
            let mut row = super::forum::topic(v, date);
            row.preview = msg.as_ref().and_then(TopicPreview::from_message);
            topics.push(row);
        }
        if n < 50 || next == offset {
            next = None;
        }
        Ok(Reply::Forum { topics, next })
    }

    pub(super) async fn views(&self, chat: ChatId, ids: Vec<MsgId>) -> Result<Reply> {
        ensure!(!ids.is_empty() && ids.len() <= 100, "Неверное число постов");
        let te::messages::MessageViews::Views(data) = self
            .client
            .invoke(&tf::messages::GetMessagesViews {
                peer: self.peer(chat).await?.into(),
                id: ids.clone(),
                increment: true,
            })
            .await?;
        let counts = ids
            .into_iter()
            .zip(data.views)
            .filter_map(|(id, te::MessageViews::Views(v))| v.views.map(|count| (id, count)))
            .collect();
        Ok(Reply::Views(counts))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ROOM: ChatId = -1_000_000_000_451;
    fn row(id: i32) -> Message {
        Message {
            id,
            chat: ROOM,
            ..Default::default()
        }
    }
    #[test]
    fn thread_data_keeps_full_message_metadata_without_a_second_request() {
        use grammers_client::tl::{Deserializable, Serializable};
        let peer: te::Peer = tt::PeerChannel { channel_id: 451 }.into();
        let mut bytes = vec![0; 8];
        bytes.extend(122_i32.to_le_bytes());
        bytes.extend(peer.to_bytes());
        bytes.extend(550_i32.to_le_bytes());
        bytes.extend("текст".to_owned().to_bytes());
        let mut m = tt::Message::from_bytes(&bytes).unwrap();
        m.from_id = Some(tt::PeerUser { user_id: 31 }.into());
        m.ttl_period = Some(100);
        m.noforwards = true;
        m.grouped_id = Some(321);
        m.edit_date = Some(601);
        m.pinned = true;
        m.entities = Some(vec![
            tt::MessageEntityBold {
                offset: 0,
                length: 5,
            }
            .into(),
        ]);
        let people = std::collections::HashMap::from([(
            31,
            Chat {
                id: 31,
                title: "Мария".into(),
                ..Default::default()
            },
        )]);
        let out = convert::thread_content(m.into(), 77, &people).unwrap();
        assert_eq!((out.chat, out.id, out.sender), (ROOM, 122, 31));
        assert_eq!(out.author.as_ref(), "Мария");
        assert_eq!(out.text, "текст");
        assert_eq!(out.expires, Some(650));
        assert_eq!(out.edit_time, Some(601));
        assert_eq!(out.meta.album, Some(321));
        assert!(out.pinned && out.protected && !out.can_export());
        assert!(matches!(out.entities[0].kind, EntityType::Bold));
    }
    #[test]
    fn replies_reuse_the_provided_root_omit_foreign_duplicates_and_respect_boundaries() {
        let mut items = vec![row(73), row(74), row(71), row(40), row(73), row(0)];
        items.push(Message {
            chat: 123,
            ..row(72)
        });
        let page = replies(items, 7, ROOM, 40, Slice::Older(74));
        assert!(page.older_end && !page.root_missing);
        assert!(page.messages.iter().map(|m| m.id).eq([40, 71, 73]));
        assert!(page.messages[1..].iter().all(|m| m.thread == Some(40)));
        let first = replies((80..144).map(row).collect(), 64, ROOM, 40, Slice::Older(0));
        assert!(!first.older_end && !first.root_missing);
        let end = replies(vec![row(72)], 1, ROOM, 40, Slice::Older(73));
        assert!(end.older_end && end.root_missing);
        let general = replies(vec![row(72), row(1)], 2, ROOM, 1, Slice::Older(0));
        assert!(general.older_end && !general.root_missing);
        assert_eq!(general.messages.len(), 1);
        assert_eq!(general.messages[0].thread, Some(1));
    }
    #[test]
    fn date_page_skips_the_boundary_and_never_relabels_another_topic() {
        let mut items: Vec<_> = (100..=104)
            .map(|id| Message {
                time: id as i64,
                ..row(id)
            })
            .collect();
        items[0].thread = Some(41);
        items[1].thread = Some(73);
        items[1].non_topic_reply = true;
        items[2].thread = Some(40);
        items.push(row(40));
        let page = replies(items, 6, ROOM, 40, Slice::BeforeTime(103));
        assert!(page.older_end && !page.newer_end && !page.root_missing);
        assert!(page.messages.iter().map(|m| m.id).eq([40, 101, 102]));
        assert_eq!(page.messages[1].thread, Some(40));
        let full = replies(
            (80..144).map(row).collect(),
            64,
            ROOM,
            40,
            Slice::BeforeTime(155),
        );
        assert!(!full.older_end && !full.newer_end && !full.root_missing);
    }
    #[test]
    fn around_reply_never_adds_the_root_on_forward_pagination() {
        let page = replies(
            (50..114).map(row).collect(),
            64,
            ROOM,
            41,
            Slice::Around {
                at: 82,
                newer: false,
            },
        );
        assert!(!page.older_end && !page.newer_end && !page.root_missing);
        let forward = replies(
            vec![row(41), row(84), row(86), row(85)],
            4,
            ROOM,
            41,
            Slice::Around {
                at: 84,
                newer: true,
            },
        );
        assert!(!forward.older_end && forward.newer_end && !forward.root_missing);
        assert!(forward.messages.iter().map(|m| m.id).eq([85, 86]));
    }
}
