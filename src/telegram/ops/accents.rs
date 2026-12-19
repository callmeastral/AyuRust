//! Per-account catalog with independent Telegram hashes. Only opening
//! the editor fetches the pattern list and boost information.
use super::*;
use std::collections::HashSet;

#[derive(Default)]
pub(super) struct Catalog {
    name: i32,
    profile: i32,
    patterns: i64,
    book: Arc<AccentBook>,
}
fn pair(list: &[i32], fallback: u32) -> [u32; 2] {
    let first = list.first().map_or(fallback, |v| *v as u32 & 0xffffff);
    [first, list.get(1).map_or(first, |v| *v as u32 & 0xffffff)]
}
fn decode_colors(set: Option<te::help::PeerColorSet>, profile: bool) -> Option<PaintStops> {
    use te::help::PeerColorSet as Set;
    match set? {
        Set::Set(c) if !profile && (1..=3).contains(&c.colors.len()) => {
            let [a, b] = pair(&c.colors, 0);
            let mut stops = PaintStops::plain(a);
            stops.sample = [a, b, c.colors.get(2).map_or(a, |v| *v as u32 & 0xffffff)];
            Some(stops)
        }
        Set::PeerColorProfileSet(c) if profile && (1..=2).contains(&c.palette_colors.len()) => {
            let [a, b] = pair(&c.palette_colors, 0);
            Some(PaintStops {
                sample: [a, b, a],
                bg: pair(&c.bg_colors, a),
                ring: pair(&c.story_colors, a),
            })
        }
        _ => None,
    }
}
fn option(raw: tt::help::PeerColorOption, profile: bool) -> Option<Pigment> {
    let id = raw.color_id;
    if id < 0 {
        return None;
    }
    let default = raw.colors.is_none();
    let day = decode_colors(raw.colors, profile).or_else(|| PaintStops::base(id, false))?;
    let night = decode_colors(raw.dark_colors, profile)
        .or_else(|| {
            if default {
                PaintStops::base(id, true)
            } else {
                None
            }
        })
        .unwrap_or(day);
    Some(Pigment {
        id,
        day,
        night,
        hidden: raw.hidden,
        channel: raw.channel_min_level.unwrap_or(0).max(0),
        group: raw.group_min_level.unwrap_or(0).max(0),
    })
}
fn update(
    raw: te::help::PeerColors,
    profile: bool,
    hash: &mut i32,
    list: &mut Vec<Pigment>,
) -> Result<()> {
    if let te::help::PeerColors::Colors(v) = raw {
        let mut seen = HashSet::new();
        let values: Vec<_> = v
            .colors
            .into_iter()
            .filter_map(|te::help::PeerColorOption::Option(v)| option(v, profile))
            .filter(|v| seen.insert(v.id))
            .take(1024)
            .collect();
        ensure!(!values.is_empty(), "Telegram не передал палитру");
        *hash = v.hash;
        *list = values;
    }
    ensure!(!list.is_empty(), "Нет сохранённых цветов");
    Ok(())
}
fn personal(profile: bool, ink: &PeerInk) -> tf::account::UpdateColor {
    tf::account::UpdateColor {
        for_profile: profile,
        color: (!ink.empty()).then(|| {
            tt::PeerColor {
                color: ink.id,
                background_emoji_id: ink.pattern,
            }
            .into()
        }),
    }
}
impl Service {
    async fn book(&self, editor: bool) -> Result<Arc<AccentBook>> {
        let mut cache = self.color_cache.lock().await;
        if !editor && !cache.book.names.is_empty() {
            return Ok(cache.book.clone());
        }
        let (names, profiles, patterns) = tokio::join!(
            async {
                self.client
                    .invoke(&tf::help::GetPeerColors { hash: cache.name })
                    .await
            },
            async {
                self.client
                    .invoke(&tf::help::GetPeerProfileColors {
                        hash: cache.profile,
                    })
                    .await
            },
            async {
                if editor {
                    self.client
                        .invoke(&tf::account::GetDefaultBackgroundEmojis {
                            hash: cache.patterns,
                        })
                        .await
                        .ok()
                } else {
                    None
                }
            }
        );
        let mut next = (*cache.book).clone();
        let (mut a, mut b) = (cache.name, cache.profile);
        update(names?, false, &mut a, &mut next.names)?;
        update(profiles?, true, &mut b, &mut next.profiles)?;
        if let Some(te::EmojiList::List(v)) = patterns {
            let mut seen = HashSet::new();
            next.patterns = v
                .document_id
                .into_iter()
                .filter(|&doc| doc != 0 && seen.insert(doc))
                .take(512)
                .collect();
            cache.patterns = v.hash;
        }
        cache.name = a;
        cache.profile = b;
        cache.book = Arc::new(next);
        Ok(cache.book.clone())
    }
    async fn palette_owner(&self, chat: ChatId) -> Result<AccentAccess> {
        let mut level = 0;
        let mut profile_min = 0;
        let mut message_icon_min = 0;
        let peer = if chat == convert::id(self.me.id) {
            let me = self.client.get_me().await?;
            ensure!(me.is_self(), "Профиль изменился");
            convert::peer(&Peer::User(me))
        } else {
            let target = self.peer(chat).await?;
            ensure!(
                target.id.kind() == PeerKind::Channel,
                "Нужна супергруппа или канал"
            );
            let (rooms, status, policy) = tokio::join!(
                async {
                    self.client
                        .invoke(&tf::channels::GetChannels {
                            id: vec![target.into()],
                        })
                        .await
                },
                async {
                    self.client
                        .invoke(&tf::premium::GetBoostsStatus {
                            peer: target.into(),
                        })
                        .await
                },
                self.policy()
            );
            let items = match rooms? {
                te::messages::Chats::Chats(v) => v.chats,
                te::messages::Chats::Slice(v) => v.chats,
            };
            let room = items
                .into_iter()
                .map(|raw| convert::peer(&Peer::from_raw(&self.client, raw)))
                .find(|p| p.id == chat)
                .context("Чат не найден")?;
            ensure!(
                room.can_manage && !room.left && room.staff.modern,
                "Нет прав на изменение оформления"
            );
            let te::premium::BoostsStatus::Status(v) = status?;
            level = v.level.max(0);
            profile_min = policy.profile_levels[usize::from(room.kind == Kind::Group)];
            message_icon_min = policy.channel_pattern;
            room
        };
        ensure!(peer.id == chat && chat != 0, "Чат изменился");
        let now = chrono::Utc::now().timestamp();
        let collectible = peer
            .emoji_status
            .as_ref()
            .is_some_and(|v| v.visible(now) && v.gift.is_some());
        Ok(AccentAccess {
            chat,
            kind: peer.kind,
            premium: peer.premium,
            level,
            profile_min,
            message_icon_min,
            current: peer.paint.as_deref().cloned().unwrap_or_default(),
            collectible,
        })
    }
    pub(super) async fn accents(&self, chat: Option<ChatId>) -> Result<Reply> {
        if let Some(chat) = chat {
            let (book, owner) = tokio::try_join!(self.book(true), self.palette_owner(chat))?;
            Ok(Reply::Accents(book, Some(Box::new(owner))))
        } else {
            Ok(Reply::Accents(self.book(false).await?, None))
        }
    }
    pub(super) async fn apply_accent(&self, change: AccentChange) -> Result<Reply> {
        let (book, owner) = tokio::try_join!(self.book(true), self.palette_owner(change.chat))?;
        change.valid(&owner, &book).map_err(anyhow::Error::msg)?;
        if owner.kind == Kind::Saved {
            ensure!(
                self.client
                    .invoke(&personal(change.profile, &change.next))
                    .await?,
                "Telegram не изменил цвет"
            );
        } else {
            self.client
                .invoke(&tf::channels::UpdateColor {
                    for_profile: change.profile,
                    channel: self.peer(change.chat).await?.into(),
                    color: change.next.id,
                    background_emoji_id: change.next.pattern,
                })
                .await?;
        }
        Ok(Reply::AccentSaved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use grammers_client::tl::{Deserializable, Serializable};
    fn palette(id: i32) -> tt::help::PeerColorOption {
        tt::help::PeerColorOption {
            hidden: false,
            color_id: id,
            colors: None,
            dark_colors: None,
            channel_min_level: None,
            group_min_level: None,
        }
    }
    #[test]
    fn profile_palette_has_different_swatch_surface_and_story_colors() {
        let mut v = palette(85);
        v.colors = Some(
            tt::help::PeerColorProfileSet {
                palette_colors: vec![0x123456, 0x223344],
                bg_colors: vec![0x22ffaa, 0x33ffbb],
                story_colors: vec![0x442211, 0x113344],
            }
            .into(),
        );
        v.hidden = true;
        let p = option(v.clone(), true).unwrap();
        assert!(p.hidden);
        assert_eq!(p.day.sample, [0x123456, 0x223344, 0x123456]);
        assert_eq!(p.day.bg, [0x22ffaa, 0x33ffbb]);
        assert_eq!(p.day.ring, [0x442211, 0x113344]);
        assert_eq!(p.night, p.day);
        assert!(option(v, false).is_none());
        for id in 0..=6 {
            let fallback = option(palette(id), false).unwrap();
            assert_ne!(fallback.day, fallback.night);
        }
        assert!(option(palette(7), false).is_none());
        assert!(option(palette(-1), false).is_none());
    }
    #[test]
    fn accent_book_distinguishes_empty_cache_hidden_entries_and_same_hash() {
        let mut list = vec![];
        let mut hash = 0;
        assert!(
            update(
                te::help::PeerColors::NotModified,
                false,
                &mut hash,
                &mut list
            )
            .is_err()
        );
        let mut hidden = palette(5);
        hidden.hidden = true;
        let data = tt::help::PeerColors {
            hash: 53,
            colors: vec![hidden.into(), palette(5).into(), palette(89).into()],
        };
        update(data.into(), false, &mut hash, &mut list).unwrap();
        assert_eq!(hash, 53);
        update(
            te::help::PeerColors::NotModified,
            false,
            &mut hash,
            &mut list,
        )
        .unwrap();
        assert_eq!(list.len(), 1);
        assert!(list[0].hidden);
    }
    #[test]
    fn account_accent_writes_only_selected_tab_and_serializes_reset() {
        let ink = PeerInk {
            id: Some(0),
            pattern: Some(75),
            gift: None,
        };
        let body = personal(false, &ink).to_bytes();
        assert_eq!(&body[..4], &0x684d214e_u32.to_le_bytes());
        assert_eq!(&body[4..8], &4_u32.to_le_bytes());
        let req = tf::account::UpdateColor::from_bytes(&body[4..]).unwrap();
        let Some(te::PeerColor::Color(raw)) = req.color else {
            panic!()
        };
        assert!(!req.for_profile);
        assert_eq!(raw.color, Some(0));
        assert_eq!(raw.background_emoji_id, Some(75));
        let reset = personal(true, &PeerInk::default());
        assert!(reset.for_profile && reset.color.is_none());
        assert_eq!(&reset.to_bytes()[4..], &2_u32.to_le_bytes());
    }
}
