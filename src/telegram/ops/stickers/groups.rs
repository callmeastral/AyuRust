//! Group-owned sticker and custom emoji associations. The personal pack list is never modified here.
use super::*;
struct Current {
    page: GroupSets,
    sticker_input: Option<te::InputStickerSet>,
    emoji_input: Option<te::InputStickerSet>,
}
fn set_input(set: &tt::StickerSet) -> te::InputStickerSet {
    tt::InputStickerSetId {
        id: set.id,
        access_hash: set.access_hash,
    }
    .into()
}
fn metadata(
    raw: Option<te::StickerSet>,
    emojis: bool,
) -> Result<(Option<Pack>, Option<te::InputStickerSet>)> {
    let Some(raw) = raw else {
        return Ok((None, None));
    };
    let te::StickerSet::Set(set) = &raw;
    ensure!(
        set.id != 0 && set.emojis == emojis && !set.masks,
        "Набор группы недоступен"
    );
    let input = set_input(set);
    Ok((Some(pack(raw)), Some(input)))
}
impl Service {
    async fn current_sets(&self, chat: ChatId, manage: bool) -> Result<Current> {
        let peer = self.peer(chat).await?;
        ensure!(peer.id.kind() == PeerKind::Channel, "Выберите супергруппу");
        let id = peer.id.bare_id().context("Чат недоступен")?;
        let te::messages::ChatFull::Full(data) = self
            .client
            .invoke(&tf::channels::GetFullChannel {
                channel: peer.into(),
            })
            .await?;
        let group = data
            .chats
            .iter()
            .find_map(|c| match c {
                te::Chat::Channel(v)
                    if v.id == id
                        && v.megagroup
                        && !v.broadcast
                        && !v.min
                        && !v.left
                        && !v.monoforum =>
                {
                    Some(v)
                }
                _ => None,
            })
            .context("Наборы доступны только участникам супергруппы")?;
        let te::ChatFull::ChannelFull(full) = data.full_chat else {
            bail!("Нет данных о супергруппе")
        };
        ensure!(full.id == id, "Группа изменилась");
        let can_manage = group.creator
            || matches!(&group.admin_rights,Some(te::ChatAdminRights::Rights(v))if v.change_info);
        let mut level = group.level.unwrap_or_default().max(0);
        let mut needed = 4;
        if manage && can_manage {
            needed = self.policy().await.group_emoji_level;
            if group.level.is_none()
                && let Ok(te::premium::BoostsStatus::Status(v)) = self
                    .client
                    .invoke(&tf::premium::GetBoostsStatus { peer: peer.into() })
                    .await
            {
                level = v.level.max(0);
            }
        }
        let (stickers, sticker_input) = metadata(full.stickerset, false)?;
        let (emoji, emoji_input) = metadata(full.emojiset, true)?;
        Ok(Current {
            page: GroupSets {
                chat,
                can_manage,
                set_stickers: full.can_set_stickers,
                level,
                needed,
                stickers,
                emoji,
                ..Default::default()
            },
            sticker_input,
            emoji_input,
        })
    }
    pub(super) async fn attached_set(&self, key: AttachedSet) -> Result<te::InputStickerSet> {
        let current = self.current_sets(key.chat, false).await?;
        ensure!(
            current.page.selected(key.emojis) == Some(key),
            "У группы теперь другой набор"
        );
        if key.emojis {
            current.emoji_input
        } else {
            current.sticker_input
        }
        .context("Набор больше не назначен")
    }
    async fn fresh_set(&self, expected: &Pack) -> Result<te::InputStickerSet> {
        let query = by_name(expected.slug.clone())?;
        let te::messages::StickerSet::Set(data) = self
            .client
            .invoke(&tf::messages::GetStickerSet {
                stickerset: query,
                hash: 0,
            })
            .await?
        else {
            bail!("Обновите набор")
        };
        let te::StickerSet::Set(raw) = data.set;
        ensure!(
            raw.id == expected.id
                && !raw.masks
                && raw.emojis == expected.emojis
                && raw.title == expected.title
                && raw.count == expected.count
                && raw.short_name.eq_ignore_ascii_case(&expected.slug)
                && !data.documents.is_empty(),
            "Набор изменился. Проверьте его ещё раз"
        );
        Ok(set_input(&raw))
    }
    pub(in crate::telegram::ops) async fn group_sets(&self, cmd: GroupSetCmd) -> Result<Reply> {
        let chat = cmd.chat;
        let emojis = cmd.emojis;
        match &cmd.action {
            GroupSetAction::Inspect { slug, expected } => {
                let Reply::Stickers(data) = self.stickers(Shelf::Pack(slug.clone())).await? else {
                    bail!("Набор не найден")
                };
                let info = data.info.as_ref().context("Набор не найден")?;
                ensure!(
                    info.emojis == emojis,
                    if emojis {
                        "Нужен набор эмодзи"
                    } else {
                        "Нужен набор стикеров"
                    }
                );
                ensure!(
                    info.slug.eq_ignore_ascii_case(slug)
                        && !data.items.is_empty()
                        && expected.is_none_or(|id| id == info.id),
                    "Проверьте ссылку или обновите набор"
                );
                Ok(Reply::Stickers(data))
            }
            GroupSetAction::Load => {
                let mut page = self.current_sets(chat, true).await?.page;
                if page.editable(emojis, false) {
                    page.choices = self.installed_packs(emojis).await.unwrap_or_default();
                }
                Ok(Reply::GroupSets(Box::new(page)))
            }
            GroupSetAction::Apply { next, .. } => {
                // Resolve the candidate first, then read current membership, rights and association again.
                let stickerset = if let Some(next) = next {
                    self.fresh_set(next).await?
                } else {
                    te::InputStickerSet::Empty
                };
                let mut page = self.current_sets(chat, true).await?.page;
                ensure!(
                    cmd.valid(&page),
                    "Набор, права или уровень группы изменились. Обновите данные"
                );
                let channel = self.peer(chat).await?.into();
                let saved = if emojis {
                    self.client
                        .invoke(&tf::channels::SetEmojiStickers {
                            channel,
                            stickerset,
                        })
                        .await?
                } else {
                    self.client
                        .invoke(&tf::channels::SetStickers {
                            channel,
                            stickerset,
                        })
                        .await?
                };
                ensure!(saved, "Telegram не сохранил набор");
                if emojis {
                    page.emoji = next.clone()
                } else {
                    page.stickers = next.clone()
                }
                Ok(Reply::GroupSets(Box::new(page)))
            }
        }
    }
}
