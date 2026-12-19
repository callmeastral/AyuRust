use super::*;
use std::collections::{HashMap, HashSet};

fn peer_id(p: &te::InputPeer, me: ChatId) -> Option<ChatId> {
    match p {
        te::InputPeer::Empty => None,
        te::InputPeer::PeerSelf => Some(me),
        p => Some(convert::id(PeerRef::from(p).id)),
    }
}

fn unpack(f: &te::DialogFilter, me: ChatId) -> Option<CloudFolder> {
    let ids = |peers: &[te::InputPeer]| {
        peers
            .iter()
            .filter_map(|p| peer_id(p, me))
            .collect::<Vec<_>>()
    };
    let title = |te::TextWithEntities::Entities(v): &te::TextWithEntities| v.text.clone();
    Some(match f {
        te::DialogFilter::Default => return None,
        te::DialogFilter::Filter(f) => CloudFolder {
            shared: false,
            id: f.id,
            title: title(&f.title),
            contacts: f.contacts,
            strangers: f.non_contacts,
            groups: f.groups,
            channels: f.broadcasts,
            bots: f.bots,
            skip_muted: f.exclude_muted,
            skip_read: f.exclude_read,
            skip_archived: f.exclude_archived,
            pinned: ids(&f.pinned_peers),
            included: ids(&f.include_peers).into_iter().collect(),
            excluded: ids(&f.exclude_peers).into_iter().collect(),
        },
        te::DialogFilter::Chatlist(f) => CloudFolder {
            shared: true,
            id: f.id,
            title: title(&f.title),
            pinned: ids(&f.pinned_peers),
            included: ids(&f.include_peers).into_iter().collect(),
            ..Default::default()
        },
    })
}

fn plain_title(text: &str) -> te::TextWithEntities {
    tt::TextWithEntities {
        text: text.into(),
        entities: vec![],
    }
    .into()
}

fn encode(
    id: i32,
    next: &CloudFolder,
    prev: Option<&tt::DialogFilter>,
    peers: &HashMap<ChatId, te::InputPeer>,
) -> Result<te::DialogFilter> {
    next.validate().map_err(anyhow::Error::msg)?;
    let ordered = |ids: &HashSet<ChatId>| {
        let mut ids: Vec<_> = ids.iter().copied().collect();
        ids.sort_unstable();
        ids
    };
    let map = |ids: &[ChatId]| {
        ids.iter()
            .map(|k| {
                peers
                    .get(k)
                    .cloned()
                    .context("Обновите список чатов для изменения папки")
            })
            .collect::<Result<Vec<_>>>()
    };
    let title = prev
        .map(|p| &p.title)
        .filter(|te::TextWithEntities::Entities(t)| t.text == next.title)
        .cloned()
        .unwrap_or_else(|| plain_title(&next.title));
    Ok(tt::DialogFilter {
        id,
        title,
        contacts: next.contacts,
        non_contacts: next.strangers,
        groups: next.groups,
        broadcasts: next.channels,
        bots: next.bots,
        exclude_muted: next.skip_muted,
        exclude_read: next.skip_read,
        exclude_archived: next.skip_archived,
        title_noanimate: prev.is_some_and(|f| f.title_noanimate),
        emoticon: prev.and_then(|f| f.emoticon.clone()),
        color: prev.and_then(|f| f.color),
        pinned_peers: map(&next.pinned)?,
        include_peers: map(&ordered(&next.included))?,
        exclude_peers: map(&ordered(&next.excluded))?,
    }
    .into())
}

fn check_version<'a>(
    base: Option<&CloudFolder>,
    next: Option<&CloudFolder>,
    rows: &'a [te::DialogFilter],
    me: ChatId,
) -> Result<(i32, Option<&'a tt::DialogFilter>)> {
    let known: Vec<_> = rows.iter().filter_map(|f| unpack(f, me)).collect();
    if let Some(original) = base {
        ensure!(
            !original.shared && original.id > 1,
            "Эту папку нельзя изменить"
        );
        ensure!(
            known.iter().any(|v| v == original),
            "Папка изменилась на другом устройстве. Откройте её заново"
        );
        let raw = rows
            .iter()
            .find_map(|f| match f {
                te::DialogFilter::Filter(f) if f.id == original.id => Some(f),
                _ => None,
            })
            .context("Папка недоступна")?;
        ensure!(
            next.is_none_or(|v| v.id == original.id),
            "Изменился номер папки"
        );
        Ok((original.id, Some(raw)))
    } else {
        ensure!(next.is_some_and(|v| v.id == 0), "Укажите новую папку");
        Ok((
            CloudFolder::next_id(&known).context("Достигнут лимит папок")?,
            None,
        ))
    }
}

impl Service {
    async fn raw_folders(&self) -> Result<Vec<te::DialogFilter>> {
        let te::messages::DialogFilters::Filters(data) = self
            .client
            .invoke(&tf::messages::GetDialogFilters {})
            .await?;
        Ok(data.filters)
    }
    pub(super) async fn folders(&self) -> Result<Reply> {
        let rows = self.raw_folders().await?;
        let me = convert::id(self.me.id);
        Ok(Reply::Folders(
            rows.iter().filter_map(|f| unpack(f, me)).collect(),
        ))
    }
    pub(super) async fn set_folder(
        &self,
        base: Option<&CloudFolder>,
        next: Option<&CloudFolder>,
    ) -> Result<Reply> {
        let mut rows = self.raw_folders().await?;
        let me = convert::id(self.me.id);
        let (id, prev) = check_version(base, next, &rows, me)?;
        let filter = if let Some(next) = next {
            let mut peers = HashMap::new();
            if let Some(f) = prev {
                for p in f
                    .pinned_peers
                    .iter()
                    .chain(&f.include_peers)
                    .chain(&f.exclude_peers)
                {
                    peers.insert(
                        peer_id(p, me).context("Неизвестный тип чата в папке")?,
                        p.clone(),
                    );
                }
            }
            for &k in next
                .pinned
                .iter()
                .chain(&next.included)
                .chain(&next.excluded)
            {
                if let std::collections::hash_map::Entry::Vacant(v) = peers.entry(k) {
                    v.insert(if k == me {
                        te::InputPeer::PeerSelf
                    } else {
                        self.peer(k).await?.into()
                    });
                }
            }
            Some(encode(id, next, prev, &peers)?)
        } else {
            None
        };
        let success = self
            .client
            .invoke(&tf::messages::UpdateDialogFilter {
                id,
                filter: filter.clone(),
            })
            .await?;
        ensure!(success, "Telegram отклонил изменение папки");
        // Return the acknowledged change even if the subsequent refresh fails.
        if let Some(i) = rows
            .iter()
            .position(|r| matches!(r,te::DialogFilter::Filter(f) if f.id==id))
        {
            if let Some(f) = filter {
                rows[i] = f;
            } else {
                rows.remove(i);
            }
        } else if let Some(f) = filter {
            rows.push(f);
        }
        Ok(Reply::Folders(
            rows.iter().filter_map(|f| unpack(f, me)).collect(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edit_preserves_metadata_and_pinned_order_and_rejects_race() {
        let me = 75;
        let folder = CloudFolder {
            id: 3,
            title: "Работа".into(),
            groups: true,
            skip_archived: true,
            pinned: vec![me, -9],
            ..Default::default()
        };
        let peers = HashMap::from([
            (me, te::InputPeer::PeerSelf),
            (-9, tt::InputPeerChat { chat_id: 9 }.into()),
        ]);
        let te::DialogFilter::Filter(mut raw) = encode(3, &folder, None, &peers).unwrap() else {
            panic!()
        };
        raw.title_noanimate = true;
        raw.color = Some(5);
        raw.emoticon = Some("⭐".into());
        let te::TextWithEntities::Entities(t) = &mut raw.title;
        t.entities.push(
            tt::MessageEntityBold {
                offset: 0,
                length: 6,
            }
            .into(),
        );
        let rows = vec![te::DialogFilter::Default, raw.into()];
        assert_eq!(unpack(&rows[1], me).unwrap(), folder);
        let mut next = folder.clone();
        next.bots = true;
        let (id, prev) = check_version(Some(&folder), Some(&next), &rows, me).unwrap();
        let updated = encode(id, &next, prev, &peers).unwrap();
        assert_eq!(unpack(&updated, me).unwrap(), next);
        let te::DialogFilter::Filter(ref f) = updated else {
            panic!()
        };
        assert_eq!(f.color, Some(5));
        assert!(f.title_noanimate);
        let te::TextWithEntities::Entities(title) = &f.title;
        assert_eq!(title.entities.len(), 1);
        assert!(check_version(Some(&folder), None, &[updated], me).is_err());
        assert_eq!(
            check_version(None, Some(&CloudFolder::default()), &rows, me)
                .unwrap()
                .0,
            2
        );
    }
}
