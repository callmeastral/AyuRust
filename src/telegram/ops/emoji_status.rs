//! Account emoji status, including the separate input constructor for
//! collectibles. https://core.telegram.org/api/emoji-status
use super::*;

fn choices(items: Vec<te::EmojiStatus>) -> Vec<StatusEmoji> {
    let mut list = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for raw in items {
        if let Some(mut item) = convert::emoji_status(&raw)
            && seen.insert((item.doc, item.gift.as_ref().map(|g| g.id)))
        {
            item.until = None;
            list.push(item);
            if list.len() == 300 {
                break;
            }
        }
    }
    list
}

fn request(value: Option<&StatusEmoji>) -> te::EmojiStatus {
    match value {
        None => te::EmojiStatus::Empty,
        Some(item) => {
            if let Some(gift) = &item.gift {
                tt::InputEmojiStatusCollectible {
                    collectible_id: gift.id,
                    until: item.until,
                }
                .into()
            } else {
                tt::EmojiStatus {
                    document_id: item.doc,
                    until: item.until,
                }
                .into()
            }
        }
    }
}

impl Service {
    pub(super) async fn status_choices(&self, group: StatusGroup) -> Result<Reply> {
        let raw = match group {
            StatusGroup::Featured => {
                self.client
                    .invoke(&tf::account::GetDefaultEmojiStatuses { hash: 0 })
                    .await?
            }
            StatusGroup::Recent => {
                self.client
                    .invoke(&tf::account::GetRecentEmojiStatuses { hash: 0 })
                    .await?
            }
            StatusGroup::Gifts => {
                self.client
                    .invoke(&tf::account::GetCollectibleEmojiStatuses { hash: 0 })
                    .await?
            }
        };
        let list = match raw {
            te::account::EmojiStatuses::Statuses(v) => choices(v.statuses),
            te::account::EmojiStatuses::NotModified => Vec::new(),
        };
        Ok(Reply::StatusChoices(list))
    }
    pub(super) async fn change_status(
        &self,
        before: Option<StatusEmoji>,
        next: Option<StatusEmoji>,
    ) -> Result<Reply> {
        let me = self.client.get_me().await?;
        let te::User::User(user) = &me.raw else {
            bail!("Нет данных профиля");
        };
        ensure!(
            user.is_self && self.me.id.bare_id() == Some(user.id),
            "Профиль изменился"
        );
        let current = user.emoji_status.as_ref().and_then(convert::emoji_status);
        let now = chrono::Utc::now().timestamp();
        if let Some(value) = next.as_ref() {
            value.validate(now).map_err(anyhow::Error::msg)?;
            ensure!(user.premium, "Для эмодзи-статуса нужен Telegram Premium");
        }
        let current = StatusEmoji::current(current.as_ref(), now);
        if current == next.as_ref() {
            return Ok(Reply::StatusUpdated(next));
        }
        if current != StatusEmoji::current(before.as_ref(), now) {
            return Ok(Reply::StatusConflict(current.cloned()));
        }
        let changed = self
            .client
            .invoke(&tf::account::UpdateEmojiStatus {
                emoji_status: request(next.as_ref()),
            })
            .await?;
        ensure!(changed, "Telegram не изменил статус");
        Ok(Reply::StatusUpdated(next))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use grammers_client::tl::{Deserializable, Serializable};
    #[test]
    fn telegram_status_choices_drop_duplicate_and_expired_timers_and_convert_gifts_for_input() {
        let emoji: te::EmojiStatus = tt::EmojiStatus {
            document_id: 12,
            until: Some(25),
        }
        .into();
        let gift = tt::EmojiStatusCollectible {
            collectible_id: 178,
            document_id: 79,
            title: "Луна".into(),
            slug: "moon".into(),
            pattern_document_id: 112,
            center_color: 0,
            edge_color: 0,
            pattern_color: 0,
            text_color: 0,
            until: Some(400),
        }
        .into();
        let list = choices(vec![te::EmojiStatus::Empty, emoji.clone(), emoji, gift]);
        assert_eq!(list.len(), 2);
        assert!(list.iter().all(|v| v.until.is_none()));
        assert_eq!(list[1].gift.as_ref().unwrap().id, 178);
        let regular = list[0].with_timer(1, 1000).unwrap();
        let gift = list[1].with_timer(2, 1000).unwrap();
        let cycle = |v| te::EmojiStatus::from_bytes(&request(v).to_bytes()).unwrap();
        assert!(matches!(cycle(None), te::EmojiStatus::Empty));
        assert!(
            matches!(cycle(Some(&regular)),te::EmojiStatus::Status(v) if v.document_id==12&&v.until==Some(4600))
        );
        assert!(
            matches!(cycle(Some(&gift)),te::EmojiStatus::InputEmojiStatusCollectible(v) if v.collectible_id==178&&v.until==Some(15400))
        );
    }
}
