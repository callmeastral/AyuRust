use super::*;
use grammers_client::client::GlobalSearchIter;
use std::collections::{HashMap, HashSet};

pub(super) struct Paged {
    query: String,
    iter: GlobalSearchIter,
}

impl Service {
    pub(super) async fn directory(&self, q: &str, people: bool, more: bool) -> Result<Reply> {
        let query = q.trim();
        ensure!(
            !query.is_empty() && query.len() <= 512,
            "Проверьте поисковую строку"
        );
        if people {
            return self.search_peers(query).await;
        }
        let mut guard = self.global.lock().await;
        if !more || guard.as_ref().is_none_or(|p| p.query != query) {
            *guard = Some(Paged {
                query: query.to_owned(),
                iter: self.client.search_all_messages().query(query),
            });
        }
        let state = guard.as_mut().context("Повторите поиск")?;
        let mut rows = Vec::with_capacity(60);
        let mut more = true;
        for _ in 0..60 {
            let Some(m) = state.iter.next().await? else {
                more = false;
                break;
            };
            let message = convert::message(&m);
            if message
                .expires
                .is_some_and(|t| t <= chrono::Utc::now().timestamp())
            {
                continue;
            }
            let peer = m.peer().map(convert::peer).unwrap_or_else(|| {
                Chat {
                    id: message.chat,
                    title: message.author.to_string(),
                    ..Default::default()
                }
                .indexed()
            });
            rows.push(DirectoryRow {
                peer,
                message: Some(Box::new(message)),
                sponsor: None,
            });
        }
        if !more {
            *guard = None;
        }
        Ok(Reply::Directory { more, rows })
    }

    pub(super) async fn peers_from(
        &self,
        users: Vec<te::User>,
        chats: Vec<te::Chat>,
    ) -> Result<HashMap<ChatId, Chat>> {
        let peers = users
            .into_iter()
            .map(|u| Peer::User(grammers_client::peer::User::from_raw(&self.client, u)))
            .chain(chats.into_iter().map(|ch| Peer::from_raw(&self.client, ch)));
        let mut out = HashMap::new();
        for peer in peers {
            self.vault
                .cache_peer(grammers_session::types::PeerInfo::from(&peer))
                .await?;
            let c = convert::peer(&peer);
            out.insert(c.id, c);
        }
        Ok(out)
    }

    async fn search_peers(&self, q: &str) -> Result<Reply> {
        let q = q.trim_start_matches('@');
        let req = tf::contacts::Search {
            q: q.to_owned(),
            broadcasts: false,
            bots: false,
            limit: 60,
        };
        let ad = tf::contacts::GetSponsoredPeers { q: q.to_owned() };
        let (peers, sponsored) = tokio::join!(self.client.invoke(&req), self.client.invoke(&ad));
        let te::contacts::Found::Found(peers) = peers?;
        let data = self.peers_from(peers.users, peers.chats).await?;
        let mut seen = HashSet::new();
        let mut rows = Vec::new();
        let mut regular = |ids: Vec<te::Peer>, rows: &mut Vec<DirectoryRow>| {
            for id in ids {
                let id = convert::id(id.into());
                if let Some(peer) = data.get(&id)
                    && seen.insert(id)
                {
                    rows.push(DirectoryRow {
                        peer: peer.clone(),
                        ..Default::default()
                    });
                }
            }
        };
        regular(peers.my_results, &mut rows);
        if let Ok(te::contacts::SponsoredPeers::Peers(extra)) = sponsored {
            let map = self.peers_from(extra.users, extra.chats).await?;
            for te::SponsoredPeer::Peer(p) in extra.peers {
                if let Some(peer) = map.get(&convert::id(p.peer.into())) {
                    let about = [p.sponsor_info, p.additional_info]
                        .into_iter()
                        .flatten()
                        .collect::<Vec<_>>()
                        .join("\n\n");
                    rows.push(DirectoryRow {
                        peer: peer.clone(),
                        message: None,
                        sponsor: Some(SponsoredLink {
                            key: p.random_id,
                            about,
                        }),
                    });
                }
            }
        }
        regular(peers.results, &mut rows);
        Ok(Reply::Directory { rows, more: false })
    }
}
