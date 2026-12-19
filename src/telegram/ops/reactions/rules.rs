//! https://core.telegram.org/method/messages.setChatAvailableReactions
use super::*;

fn encode(allowed: &Allowed) -> Result<te::ChatReactions> {
    Ok(match allowed {
        Allowed::Off => te::ChatReactions::None,
        Allowed::All { custom } => tt::ChatReactionsAll {
            allow_custom: *custom,
        }
        .into(),
        Allowed::List(items) => {
            ensure!(!items.is_empty(), "Выберите реакции");
            tt::ChatReactionsSome {
                reactions: items.iter().map(input_key).collect::<Result<Vec<_>>>()?,
            }
            .into()
        }
    })
}
fn decode(rules: Option<te::ChatReactions>) -> Result<Allowed> {
    match rules {
        None | Some(te::ChatReactions::None) => Ok(Allowed::Off),
        Some(te::ChatReactions::All(options)) => Ok(Allowed::All {
            custom: options.allow_custom,
        }),
        Some(te::ChatReactions::Some(list)) => {
            let mut keys = Vec::new();
            for r in list.reactions {
                let key = convert::reaction_key(&r)
                    .filter(ReactionKey::ordinary)
                    .context("Этот список содержит неподдерживаемые реакции")?;
                if !keys.contains(&key) {
                    keys.push(key);
                }
            }
            Ok(if keys.is_empty() {
                Allowed::Off
            } else {
                Allowed::List(keys)
            })
        }
    }
}
fn change_info(creator: bool, rights: &Option<te::ChatAdminRights>) -> bool {
    creator || matches!(rights,Some(te::ChatAdminRights::Rights(r))if r.change_info)
}
fn input(
    p: te::InputPeer,
    before: &ReactionRules,
    next: &ReactionRules,
) -> Result<tf::messages::SetChatAvailableReactions> {
    Ok(tf::messages::SetChatAvailableReactions {
        peer: p,
        available_reactions: encode(&next.allowed)?,
        reactions_limit: if before.unique == next.unique {
            None
        } else {
            Some(i32::try_from(next.unique)?)
        },
        paid_enabled: None,
    })
}
impl Service {
    async fn current_rules(&self, peer: PeerRef) -> Result<ReactionConfig> {
        let id = peer.id.bare_id().context("Чат недоступен")?;
        let te::messages::ChatFull::Full(data) = match peer.id.kind() {
            PeerKind::Chat => {
                self.client
                    .invoke(&tf::messages::GetFullChat { chat_id: id })
                    .await?
            }
            PeerKind::Channel => {
                self.client
                    .invoke(&tf::channels::GetFullChannel {
                        channel: peer.into(),
                    })
                    .await?
            }
            _ => bail!("Выберите группу или канал"),
        };
        let (title, channel) = data
            .chats
            .iter()
            .find_map(|row| match row {
                te::Chat::Chat(v)
                    if peer.id.kind() == PeerKind::Chat
                        && v.id == id
                        && !v.left
                        && !v.deactivated
                        && v.migrated_to.is_none()
                        && change_info(v.creator, &v.admin_rights) =>
                {
                    Some((v.title.clone(), false))
                }
                te::Chat::Channel(v)
                    if peer.id.kind() == PeerKind::Channel
                        && v.id == id
                        && !v.min
                        && !v.left
                        && !v.monoforum
                        && change_info(v.creator, &v.admin_rights) =>
                {
                    Some((v.title.clone(), v.broadcast))
                }
                _ => None,
            })
            .context("Нужно право изменять информацию о чате")?;
        let (rules, limit) = match data.full_chat {
            te::ChatFull::Full(v) if peer.id.kind() == PeerKind::Chat && v.id == id => {
                (v.available_reactions, v.reactions_limit)
            }
            te::ChatFull::ChannelFull(v) if peer.id.kind() == PeerKind::Channel && v.id == id => {
                (v.available_reactions, v.reactions_limit)
            }
            _ => bail!("Обновите информацию о чате"),
        };
        let allowed = decode(rules)?;
        let policy = self.policy().await;
        let mut options = self.catalog().await?.to_vec();
        for key in allowed.keys() {
            if !options.iter().any(|e| &e.key == key) {
                options.push(ReactionItem {
                    key: key.clone(),
                    title: "Уже разрешено в чате".into(),
                    premium: false,
                });
            }
        }
        let unique = limit
            .filter(|v| *v > 0)
            .map_or(policy.unique, |v| v as usize);
        Ok(ReactionConfig {
            chat: convert::id(peer.id),
            title,
            current: ReactionRules { allowed, unique },
            options,
            choices_max: policy.choices_max,
            unique_max: policy.unique,
            channel,
        })
    }
    pub(in crate::telegram::ops) async fn edit_reactions(
        &self,
        chat: ChatId,
        save: Option<ReactionSave>,
    ) -> Result<Reply> {
        let peer = self.peer(chat).await?;
        let mut config = self.current_rules(peer).await?;
        if let Some(change) = save {
            config.check(&change).map_err(anyhow::Error::msg)?;
            if config.current != change.next {
                let op = input(peer.into(), &config.current, &change.next)?;
                self.client.invoke(&op).await?;
                self.reaction_cache.menus.lock().await.remove(&chat);
                config.current = change.next;
            }
        }
        Ok(Reply::ReactionConfig(Box::new(config)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use grammers_client::tl::{Deserializable, Serializable};
    #[test]
    fn reaction_admin_preserves_custom_ids_in_order_and_never_changes_paid_flag() -> Result<()> {
        let list = vec!["😄".into(), ReactionKey::Custom(93), "👍".into()];
        let old = ReactionRules {
            allowed: Allowed::All { custom: true },
            unique: 11,
        };
        for allowed in [
            Allowed::Off,
            Allowed::All { custom: false },
            Allowed::All { custom: true },
            Allowed::List(list),
        ] {
            let mut value = old.clone();
            value.allowed = allowed.clone();
            let change = input(te::InputPeer::PeerSelf, &old, &value)?;
            assert_eq!(change.paid_enabled, None);
            assert_eq!(change.reactions_limit, None);
            let raw = change.available_reactions.to_bytes();
            assert_eq!(
                decode(Some(te::ChatReactions::from_bytes(&raw).unwrap()))?,
                allowed
            );
            value.unique = 4;
            let change = input(te::InputPeer::PeerSelf, &old, &value)?;
            assert_eq!(
                (change.reactions_limit, change.paid_enabled),
                (Some(4), None)
            );
        }
        assert!(encode(&Allowed::List(vec![ReactionKey::Paid])).is_err());
        assert!(
            decode(Some(
                tt::ChatReactionsSome {
                    reactions: vec![te::Reaction::Paid]
                }
                .into()
            ))
            .is_err()
        );
        Ok(())
    }
}
