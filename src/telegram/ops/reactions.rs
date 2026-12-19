use super::*;
mod rules;
use std::{collections::HashMap, time::Instant};
use tokio::sync::{Mutex, OnceCell};

#[derive(Default)]
pub(super) struct Cache {
    reactions: OnceCell<Vec<ReactionItem>>,
    menus: Mutex<HashMap<ChatId, (Instant, Arc<ReactionMenu>)>>,
}

pub(super) fn input_key(value: &ReactionKey) -> Result<te::Reaction> {
    ensure!(value.ordinary(), "Реакция недоступна");
    Ok(match value {
        ReactionKey::Emoji(s) => tt::ReactionEmoji {
            emoticon: s.clone(),
        }
        .into(),
        ReactionKey::Custom(id) => tt::ReactionCustomEmoji { document_id: *id }.into(),
        ReactionKey::Paid => bail!("Звёзды не отправляются через обычные реакции"),
    })
}

fn changes(updates: te::Updates, chat: ChatId, ids: &[MsgId]) -> Vec<ReactionUpdate> {
    let list = match updates {
        te::Updates::Updates(v) => v.updates,
        te::Updates::Combined(v) => v.updates,
        te::Updates::UpdateShort(v) => vec![v.update],
        _ => vec![],
    };
    list.into_iter()
        .filter_map(|v| {
            let te::Update::MessageReactions(r) = v else {
                return None;
            };
            if convert::id(r.peer.into()) != chat || !ids.contains(&r.msg_id) {
                return None;
            }
            Some(convert::reaction_update(r.msg_id, &r.reactions))
        })
        .collect()
}

fn permitted(global: &[ReactionItem], rules: te::ChatReactions) -> (Vec<ReactionItem>, bool) {
    match rules {
        te::ChatReactions::All(v) => (global.to_vec(), v.allow_custom),
        te::ChatReactions::None => (vec![], false),
        te::ChatReactions::Some(v) => {
            let mut entries = vec![];
            for item in v.reactions {
                let Some(key) = convert::reaction_key(&item).filter(ReactionKey::ordinary) else {
                    continue;
                };
                if entries.iter().any(|v: &ReactionItem| v.key == key) {
                    continue;
                }
                if let Some(found) = global.iter().find(|v| v.key == key) {
                    entries.push(found.clone());
                } else if let ReactionKey::Custom(_) = key {
                    entries.push(ReactionItem {
                        key,
                        title: "Пользовательская реакция".into(),
                        premium: false,
                    });
                }
            }
            (entries, false)
        }
    }
}

impl Service {
    pub(super) async fn catalog(&self) -> Result<&[ReactionItem]> {
        self.reaction_cache
            .reactions
            .get_or_try_init(|| async {
                let te::messages::AvailableReactions::Reactions(list) = self
                    .client
                    .invoke(&tf::messages::GetAvailableReactions { hash: 0 })
                    .await?
                else {
                    bail!("Telegram не прислал список реакций")
                };
                let mut out = vec![];
                for te::AvailableReaction::Reaction(v) in list.reactions {
                    if v.inactive || v.reaction.is_empty() || v.reaction.len() > 96 {
                        continue;
                    }
                    out.push(ReactionItem {
                        key: ReactionKey::Emoji(v.reaction),
                        title: v.title,
                        premium: v.premium,
                    });
                }
                Ok::<_, anyhow::Error>(out)
            })
            .await
            .map(Vec::as_slice)
    }
    async fn reaction_rules(&self, p: PeerRef) -> Result<(te::ChatReactions, Option<i32>)> {
        let te::messages::ChatFull::Full(data) = match p.id.kind() {
            PeerKind::User => {
                return Ok((tt::ChatReactionsAll { allow_custom: true }.into(), None));
            }
            PeerKind::Channel => {
                self.client
                    .invoke(&tf::channels::GetFullChannel { channel: p.into() })
                    .await?
            }
            PeerKind::Chat => {
                self.client
                    .invoke(&tf::messages::GetFullChat {
                        chat_id: p.id.bare_id().context("Нет ID группы")?,
                    })
                    .await?
            }
        };
        let (allowed, cap) = match data.full_chat {
            te::ChatFull::Full(v) => (v.available_reactions, v.reactions_limit),
            te::ChatFull::ChannelFull(v) => (v.available_reactions, v.reactions_limit),
            te::ChatFull::CommunityFull(_) => (None, None),
        };
        Ok((allowed.unwrap_or(te::ChatReactions::None), cap))
    }
    pub(super) async fn reaction_menu(&self, chat: ChatId) -> Result<Arc<ReactionMenu>> {
        {
            let menus = self.reaction_cache.menus.lock().await;
            if let Some((stamp, value)) = menus.get(&chat)
                && stamp.elapsed() < Duration::from_secs(90)
            {
                return Ok(value.clone());
            }
        }
        let peer = self.peer(chat).await?;
        let (policy, global, rules) =
            tokio::join!(self.policy(), self.catalog(), self.reaction_rules(peer));
        let (rules, unique) = rules?;
        let (entries, custom) = permitted(global?, rules);
        let menu = Arc::new(ReactionMenu {
            entries,
            limit: policy.max_reactions[usize::from(self.premium)],
            unique: unique
                .filter(|v| *v > 0)
                .map_or(policy.unique, |n| n as usize),
            premium: self.premium,
            custom,
            tags: peer.id == self.me.id,
        });
        let mut menus = self.reaction_cache.menus.lock().await;
        if menus.len() >= 48
            && let Some(old) = menus.iter().min_by_key(|(_, v)| v.0).map(|(k, _)| *k)
        {
            menus.remove(&old);
        }
        menus.insert(chat, (Instant::now(), menu.clone()));
        Ok(menu)
    }
    pub(super) async fn reaction_counts(
        &self,
        chat: ChatId,
        ids: Vec<MsgId>,
    ) -> Result<Vec<ReactionUpdate>> {
        ensure!(
            (1..=64).contains(&ids.len()) && ids.iter().all(|v| *v > 0),
            "Недопустимые сообщения"
        );
        let updates = self
            .client
            .invoke(&tf::messages::GetMessagesReactions {
                peer: self.peer(chat).await?.into(),
                id: ids.clone(),
            })
            .await?;
        Ok(changes(updates, chat, &ids))
    }
    async fn current_reactions(&self, chat: ChatId, id: MsgId) -> Result<ReactionUpdate> {
        if let Some(row) = self
            .reaction_counts(chat, vec![id])
            .await?
            .pop()
            .filter(|row| !row.partial)
        {
            return Ok(row);
        }
        let msg = self.one(chat, id).await?;
        let te::Message::Message(v) = msg.raw else {
            bail!("Это сообщение недоступно")
        };
        let Some(data) = v.reactions else {
            return Ok(ReactionUpdate {
                tags: false,
                id,
                reactions: vec![],
                can_list: false,
                partial: false,
                unread: None,
            });
        };
        let info = convert::reaction_update(id, &data);
        ensure!(!info.partial, "Не удалось проверить выбранные реакции");
        Ok(info)
    }
    pub(super) async fn react(
        &self,
        chat: ChatId,
        id: MsgId,
        change: ReactionChange,
    ) -> Result<Reply> {
        ensure!(
            change.key.ordinary() && id > 0,
            "Нельзя поставить такую реакцию"
        );
        let (menu, mut before) =
            tokio::try_join!(self.reaction_menu(chat), self.current_reactions(chat, id))?;
        ensure!(
            !menu.tags || !change.add || before.tags || before.reactions.is_empty(),
            "Снимите старые реакции перед добавлением метки"
        );
        let next = menu
            .edit(&before.reactions, &change)
            .map_err(anyhow::Error::msg)?;
        if chosen_reactions(&before.reactions) == next {
            return Ok(Reply::ReactionList(vec![before]));
        }
        let keys = next.iter().map(input_key).collect::<Result<Vec<_>>>()?;
        let result = self
            .client
            .invoke(&tf::messages::SendReaction {
                peer: self.peer(chat).await?.into(),
                msg_id: id,
                big: change.large && change.add,
                add_to_recent: change.add,
                reaction: (!keys.is_empty()).then_some(keys),
            })
            .await;
        let updates = match result {
            Ok(u) => u,
            Err(e) => {
                self.reaction_cache.menus.lock().await.remove(&chat);
                return Err(e.into());
            }
        };
        let mut rows = changes(updates, chat, &[id]);
        rows.retain(|v| !v.partial);
        if rows.is_empty() {
            if menu.tags && change.add {
                before.tags = true;
            }
            set_chosen(&mut before.reactions, &next);
            before.unread = None;
            rows.push(before);
        }
        Ok(Reply::ReactionList(rows))
    }
}

impl Service {
    pub(super) async fn reaction_choices(&self, group: ReactionSet) -> Result<Reply> {
        let response = match group {
            ReactionSet::Recent => {
                self.client
                    .invoke(&tf::messages::GetRecentReactions { limit: 64, hash: 0 })
                    .await?
            }
            ReactionSet::Top => {
                self.client
                    .invoke(&tf::messages::GetTopReactions { limit: 64, hash: 0 })
                    .await?
            }
            ReactionSet::Tags => {
                self.client
                    .invoke(&tf::messages::GetDefaultTagReactions { hash: 0 })
                    .await?
            }
        };
        let mut out = Vec::new();
        if let te::messages::Reactions::Reactions(values) = response {
            for r in values.reactions.into_iter().take(128) {
                if let Some(key) = convert::reaction_key(&r).filter(ReactionKey::ordinary)
                    && !out.contains(&key)
                {
                    out.push(key);
                }
            }
        }
        Ok(Reply::ReactionChoices(out))
    }
}
