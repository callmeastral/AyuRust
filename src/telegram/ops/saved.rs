use super::*;
use std::collections::{HashMap, HashSet};

const LIMIT: usize = 50;

fn page_request(offset: Option<SavedOffset>, peer: te::InputPeer) -> tf::messages::GetSavedDialogs {
    tf::messages::GetSavedDialogs {
        exclude_pinned: offset.is_some(),
        parent_peer: None,
        offset_date: offset.map_or(0, |v| v.date),
        offset_id: offset.map_or(0, |v| v.last),
        offset_peer: peer,
        limit: LIMIT as i32,
        hash: 0,
    }
}

pub(super) fn owner(raw: &te::Message) -> Option<ChatId> {
    let saved = match raw {
        te::Message::Message(m) => m.saved_peer_id.as_ref(),
        te::Message::Service(m) => m.saved_peer_id.as_ref(),
        te::Message::Empty(_) => None,
    };
    saved.map(|p| convert::id(p.clone().into()))
}

fn dialog_rows(
    me: ChatId,
    dialogs: Vec<te::SavedDialog>,
    messages: Vec<te::Message>,
    peers: &HashMap<ChatId, Chat>,
    offset: Option<SavedOffset>,
    more: bool,
) -> Reply {
    let now = chrono::Utc::now().timestamp();
    let mut preview = HashMap::with_capacity(messages.len());
    for raw in messages {
        let source = owner(&raw);
        if let Some(m) = convert::brief(raw, me, peers)
            && m.chat == me
            && m.id > 0
        {
            preview.insert(m.id, (source, m));
        }
    }
    let mut next = None;
    let mut seen = HashSet::new();
    let rows = dialogs
        .into_iter()
        .filter_map(|d| {
            let te::SavedDialog::Dialog(d) = d else {
                return None;
            };
            let id = convert::id(d.peer.into());
            if id == 0 || d.top_message <= 0 || !seen.insert(id) {
                return None;
            }
            let mut c = saved_source(id, me, peers.get(&id));
            c.pinned = d.pinned;
            c.last_id = d.top_message;
            if let Some((source, m)) = preview.get(&d.top_message)
                && source.is_none_or(|v| v == id)
            {
                c.time = m.time;
                if m.expires.is_none_or(|t| t > now) {
                    c.preview = m.body_preview();
                    c.preview_source = PreviewSource::from(m);
                    c.preview_expires = m.expires;
                }
            }
            if !c.pinned {
                next = Some(SavedOffset {
                    peer: id,
                    last: c.last_id,
                    date: c.time.clamp(0, i32::MAX as i64) as i32,
                });
            }
            Some(c)
        })
        .collect();
    if !more || next == offset {
        next = None;
    }
    Reply::SavedDialogs { rows, next }
}
impl Service {
    pub(super) async fn saved_peer(&self, id: ChatId) -> Result<te::InputPeer> {
        ensure!(id != 0, "Нет исходного чата");
        if id == convert::id(self.me.id) {
            return Ok(te::InputPeer::PeerSelf);
        }
        Ok(self.peer(id).await?.into())
    }
    pub(super) async fn saved_dialogs(&self, offset: Option<SavedOffset>) -> Result<Reply> {
        let peer = if let Some(v) = offset {
            ensure!(v.last > 0 && v.date >= 0, "Некорректная страница");
            self.saved_peer(v.peer).await?
        } else {
            te::InputPeer::Empty
        };
        let raw = self.client.invoke(&page_request(offset, peer)).await?;
        use te::messages::SavedDialogs as S;
        let (dialogs, messages, users, chats, more) = match raw {
            S::Dialogs(v) => (v.dialogs, v.messages, v.users, v.chats, false),
            S::Slice(v) => {
                let n = v.dialogs.len();
                let more = n > 0 && (n >= LIMIT || offset.is_none() && v.count > n as i32);
                (v.dialogs, v.messages, v.users, v.chats, more)
            }
            S::NotModified(_) => bail!("Обновите список источников"),
        };
        let peers = self.peers_from(users, chats).await?;
        Ok(dialog_rows(
            convert::id(self.me.id),
            dialogs,
            messages,
            &peers,
            offset,
            more,
        ))
    }
    pub(super) async fn saved_pin(&self, id: ChatId, pinned: bool) -> Result<Reply> {
        let peer = tt::InputDialogPeer {
            peer: self.saved_peer(id).await?,
        }
        .into();
        let ok = self
            .client
            .invoke(&tf::messages::ToggleSavedDialogPin { pinned, peer })
            .await?;
        ensure!(ok, "Telegram не подтвердил закрепление в «Избранном»");
        Ok(Reply::Done)
    }
}

fn rename_request(key: &ReactionKey, name: &str) -> Result<tf::messages::UpdateSavedReactionTag> {
    Ok(tf::messages::UpdateSavedReactionTag {
        reaction: super::reactions::input_key(key)?,
        title: SavedTag::new_name(name).map_err(anyhow::Error::msg)?,
    })
}

impl Service {
    pub(super) async fn saved_tags(&self, source: Option<ChatId>) -> Result<Reply> {
        let peer = if let Some(id) = source {
            Some(self.saved_peer(id).await?)
        } else {
            None
        };
        let raw = self
            .client
            .invoke(&tf::messages::GetSavedReactionTags { peer, hash: 0 })
            .await?;
        let te::messages::SavedReactionTags::Tags(v) = raw else {
            bail!("Обновите список меток")
        };
        let mut seen = HashSet::new();
        let tags = v
            .tags
            .into_iter()
            .filter_map(|te::SavedReactionTag::Tag(tag)| {
                let key = convert::reaction_key(&tag.reaction).filter(ReactionKey::ordinary)?;
                seen.insert(key.clone()).then(|| SavedTag {
                    key,
                    title: tag.title.unwrap_or_default(),
                    count: tag.count.max(0),
                })
            })
            .collect();
        Ok(Reply::SavedTags(tags))
    }
    pub(super) async fn rename_tag(&self, key: ReactionKey, title: String) -> Result<Reply> {
        ensure!(
            self.premium,
            "Изменять название метки можно с Telegram Premium"
        );
        let req = rename_request(&key, &title)?;
        ensure!(
            self.client.invoke(&req).await?,
            "Telegram не подтвердил изменение метки"
        );
        Ok(Reply::Done)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row(id: i64, top: i32, pinned: bool) -> te::SavedDialog {
        tt::SavedDialog {
            pinned,
            peer: tt::PeerUser { user_id: id }.into(),
            top_message: top,
        }
        .into()
    }
    #[test]
    fn tag_name_must_fit_and_clearing_uses_absent_flag() {
        let key = ReactionKey::from("🔥");
        assert_eq!(
            rename_request(&key, "  Дела ").unwrap().title.as_deref(),
            Some("Дела")
        );
        assert!(rename_request(&key, "  ").unwrap().title.is_none());
        assert!(rename_request(&key, &"🫡".repeat(12)).is_ok());
        assert!(rename_request(&key, &"а".repeat(13)).is_err());
        assert!(rename_request(&key, "А\nБ").is_err());
        assert!(rename_request(&ReactionKey::Paid, "Дела").is_err());
    }
    #[test]
    fn saved_pages_exclude_pins_and_hidden_sources_never_reveal_peers() {
        let data = vec![
            row(101, 55, true),
            row(101, 54, true),
            row(9001, 92, false),
            row(ANONYMOUS_SAVED, 12, false),
        ];
        let hidden = Chat {
            id: ANONYMOUS_SAVED,
            title: "Частное имя".into(),
            photo_id: Some(21),
            username: "private".into(),
            ..Default::default()
        };
        let peers = HashMap::from([(ANONYMOUS_SAVED, hidden)]);
        let Reply::SavedDialogs { rows, next } =
            dialog_rows(9001, data, vec![], &peers, None, true)
        else {
            panic!()
        };
        assert_eq!(rows.len(), 3);
        assert!(rows[0].pinned);
        assert_eq!(rows[1].title, "Мои заметки");
        assert_eq!(rows[2].title, "Скрытые авторы");
        assert!(rows[2].username.is_empty() && rows[2].photo_id.is_none());
        let cursor = next.unwrap();
        assert_eq!((cursor.peer, cursor.last), (ANONYMOUS_SAVED, 12));
        let page = page_request(next, te::InputPeer::PeerSelf);
        assert!(page.exclude_pinned && page.parent_peer.is_none());
        assert_eq!(page.offset_id, 12);
        assert!(!page_request(None, te::InputPeer::Empty).exclude_pinned);
        let Reply::SavedDialogs { next, .. } = dialog_rows(
            9001,
            vec![row(ANONYMOUS_SAVED, 12, false)],
            vec![],
            &peers,
            Some(cursor),
            true,
        ) else {
            panic!()
        };
        assert!(next.is_none());
    }
}
