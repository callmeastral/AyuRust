use super::*;

const LIMIT: usize = 60;

impl Service {
    pub(super) async fn search(&self, spec: SearchSpec) -> Result<Reply> {
        use te::MessagesFilter as F;
        ensure!(spec.query.len() <= 1024, "Поисковый запрос слишком длинный");
        let tags = if spec.tags.is_empty() {
            None
        } else {
            ensure!(
                spec.chat == convert::id(self.me.id),
                "Метки доступны в «Избранном»"
            );
            Some(
                spec.tags
                    .iter()
                    .map(super::reactions::input_key)
                    .collect::<Result<Vec<_>>>()?,
            )
        };
        let saved = if let Some(source) = spec.saved {
            ensure!(
                spec.chat == convert::id(self.me.id),
                "Источники доступны в «Избранном»"
            );
            Some(self.saved_peer(source).await?)
        } else {
            None
        };
        let peer = self.peer(spec.chat).await?;
        let (min_date, max_date) = spec.interval;
        let filter = match spec.kind {
            FindKind::Text => F::InputMessagesFilterEmpty,
            FindKind::Photos => F::InputMessagesFilterPhotos,
            FindKind::Videos => F::InputMessagesFilterVideo,
            FindKind::Files => F::InputMessagesFilterDocument,
            FindKind::Music => F::InputMessagesFilterMusic,
            FindKind::Voice => F::InputMessagesFilterVoice,
            FindKind::Links => F::InputMessagesFilterUrl,
            FindKind::Pinned => F::InputMessagesFilterPinned,
            FindKind::Animations => F::InputMessagesFilterGif,
            FindKind::Polls => F::InputMessagesFilterPoll,
            FindKind::Contacts => F::InputMessagesFilterContacts,
            FindKind::Places => F::InputMessagesFilterGeo,
            FindKind::Round => F::InputMessagesFilterRoundVideo,
            FindKind::Mentions => F::InputMessagesFilterMyMentions,
        };
        let history = tags.is_none()
            && spec.kind == FindKind::Text
            && spec.query.is_empty()
            && spec.from.is_none();
        if history && saved.is_none() {
            // Date-only browsing uses history because empty queries are not
            // supported for the unrestricted text filter on all servers.
            let mut iter = self
                .client
                .iter_messages(peer)
                .offset_id(spec.before)
                .offset_date(if spec.before == 0 { max_date } else { 0 })
                .limit(LIMIT);
            let mut rows = Vec::with_capacity(LIMIT);
            while let Some(m) = iter.next().await? {
                let time = m.date().as_second();
                if time <= i64::from(min_date) {
                    break;
                }
                if spec.accepts(m.id(), time) {
                    rows.push(convert::message(&m));
                }
            }
            let next = if rows.len() == LIMIT {
                rows[LIMIT - 1].id
            } else {
                0
            };
            return Ok(Reply::Found { rows, next });
        }
        let from_id = match spec.from {
            Some(sender) => Some(self.peer(sender).await?.into()),
            None => None,
        };
        let raw = if history && let Some(source) = saved.as_ref() {
            self.client
                .invoke(&tf::messages::GetSavedHistory {
                    parent_peer: None,
                    peer: source.clone(),
                    offset_id: spec.before,
                    offset_date: if spec.before == 0 { max_date } else { 0 },
                    add_offset: 0,
                    limit: LIMIT as i32,
                    max_id: 0,
                    min_id: 0,
                    hash: 0,
                })
                .await?
        } else {
            self.client
                .invoke(&tf::messages::Search {
                    peer: if saved.is_some() || tags.is_some() {
                        te::InputPeer::PeerSelf
                    } else {
                        peer.into()
                    },
                    q: spec.query.clone(),
                    from_id,
                    saved_peer_id: saved,
                    saved_reaction: tags,
                    top_msg_id: None,
                    filter,
                    min_date,
                    max_date,
                    offset_id: spec.before,
                    add_offset: 0,
                    limit: LIMIT as i32,
                    max_id: 0,
                    min_id: 0,
                    hash: 0,
                })
                .await?
        };
        use te::messages::Messages as R;
        let (messages, users, chats, partial) = match raw {
            R::Messages(m) => (m.messages, m.users, m.chats, false),
            R::Slice(m) => (m.messages, m.users, m.chats, true),
            R::ChannelMessages(m) => (m.messages, m.users, m.chats, true),
            R::NotModified(_) => {
                return Ok(Reply::Found {
                    rows: vec![],
                    next: 0,
                });
            }
        };
        let peers = self.peers_from(users, chats).await?;
        let mut rows = Vec::with_capacity(messages.len());
        let mut next = 0;
        let mut past_date = false;
        for raw in messages {
            let id = match &raw {
                te::Message::Message(m) => m.id,
                te::Message::Service(m) => m.id,
                te::Message::Empty(m) => m.id,
            };
            if id > 0 && (spec.before == 0 || id < spec.before) && (next == 0 || id < next) {
                next = id;
            }
            if spec
                .saved
                .is_some_and(|src| super::saved::owner(&raw).is_some_and(|v| v != src))
            {
                continue;
            }
            if let Some(m) = convert::brief(raw, convert::id(self.me.id), &peers)
                && m.chat == spec.chat
            {
                if history && min_date > 0 && m.time <= i64::from(min_date) {
                    past_date = true;
                }
                if spec.accepts(m.id, m.time) {
                    rows.push(m);
                }
            }
        }
        if !partial || past_date {
            next = 0;
        }
        Ok(Reply::Found { rows, next })
    }
}

impl Service {
    pub(super) async fn locate(&self, chat: ChatId, origin: Origin) -> Result<Reply> {
        const BEFORE: usize = 18;
        const AFTER: usize = 64;
        let peer = self.peer(chat).await?;
        let (mut messages, later) = match origin {
            Origin::TopicUnread { top, after } => {
                // The last read message is only a boundary. It may have been deleted.
                return self.thread_window(chat, top, after.max(top), false).await;
            }
            Origin::Unread(id) if id <= 0 => {
                (Vec::new(), self.window_page(peer, 0, true, AFTER).await?)
            }
            Origin::Unread(id) => tokio::try_join!(
                self.window_page(peer, id.saturating_add(1), false, BEFORE),
                self.window_page(peer, id, true, AFTER)
            )?,
            Origin::TopicDate { top, start } => return self.thread_by_date(chat, top, start).await,
            Origin::Date(start) => {
                let mut list = self
                    .client
                    .iter_messages(peer)
                    .offset_date(start)
                    .limit(BEFORE);
                let mut before = Vec::with_capacity(BEFORE);
                while let Some(m) = list.next().await? {
                    if m.id() > 0 && m.date().as_second() < i64::from(start) {
                        before.push(convert::message(&m));
                    }
                }
                let id = before.first().map_or(0, |m| m.id);
                before.reverse();
                let later = self.window_page(peer, id, true, AFTER).await?;
                (before, later)
            }
        };
        let older_end = messages.len() < BEFORE;
        let newer_end = later.len() < AFTER;
        messages.extend(later);
        Ok(Reply::Around {
            messages,
            older_end,
            newer_end,
        })
    }
}
