use super::*;
mod gifs;
mod groups;
mod packs;
mod sources;
pub(super) use gifs::Provider;
use grammers_client::media::{Document, Media as Attachment, PhotoSize};
use std::collections::{HashMap, VecDeque};

fn search_fields(query: String) -> (String, String) {
    let trimmed = query.trim();
    if crate::emoji::graphical(trimmed).is_some() {
        (String::new(), trimmed.to_owned())
    } else {
        (query, String::new())
    }
}

#[derive(Default)]
pub(super) struct ShelfCache {
    pub(super) effects: super::effects::Catalog,
    web: gifs::WebResults,
    docs: HashMap<i64, Arc<tt::Document>>,
    order: VecDeque<i64>,
}
impl ShelfCache {
    fn add(&mut self, document: tt::Document) {
        let id = document.id;
        if self.docs.contains_key(&id) {
            self.order.retain(|k| *k != id);
        }
        if self.docs.len() >= 1024
            && let Some(old) = self.order.pop_front()
        {
            self.docs.remove(&old);
        }
        self.docs.insert(id, Arc::new(document));
        self.order.push_back(id);
    }
}

fn pack(set: te::StickerSet) -> Pack {
    let te::StickerSet::Set(v) = set;
    Pack {
        art: if let Some(doc) = v.thumb_document_id.filter(|id| *id != 0 && v.emojis) {
            Some(PackArt::Emoji(doc))
        } else if let (Some(dc), Some(version)) = (v.thumb_dc_id, v.thumb_version)
            && dc > 0
            && version > 0
        {
            Some(PackArt::Thumbnail(PackThumb {
                id: v.id,
                hash: v.access_hash,
                dc,
                version,
            }))
        } else {
            None
        },
        id: v.id,
        archived: v.archived,
        emojis: v.emojis,
        title: v.title,
        slug: v.short_name,
        count: v.count,
        installed: v.installed_date.is_some() && !v.archived,
    }
}
fn by_name(slug: String) -> Result<te::InputStickerSet> {
    ensure!(
        !slug.is_empty()
            && slug.len() <= 128
            && slug.bytes().all(|b| b == b'_' || b.is_ascii_alphanumeric()),
        "Некорректная ссылка на набор"
    );
    Ok(tt::InputStickerSetShortName { short_name: slug }.into())
}
fn input(document: &tt::Document) -> te::InputDocument {
    tt::InputDocument {
        id: document.id,
        access_hash: document.access_hash,
        file_reference: document.file_reference.clone(),
    }
    .into()
}
fn alt(doc: &tt::Document) -> Option<&tt::DocumentAttributeSticker> {
    doc.attributes.iter().find_map(|a| {
        if let te::DocumentAttribute::Sticker(s) = a {
            Some(s)
        } else {
            None
        }
    })
}
pub(super) fn as_document(doc: &tt::Document) -> Document {
    Document::from_raw_media(tt::MessageMediaDocument {
        nopremium: false,
        spoiler: false,
        video: false,
        round: false,
        voice: false,
        document: Some(doc.clone().into()),
        alt_documents: None,
        video_cover: None,
        video_timestamp: None,
        ttl_seconds: None,
    })
}
fn frame_size(attributes: &[te::DocumentAttribute]) -> [u16; 2] {
    let mut still = [0, 0];
    for attr in attributes {
        let (w, h, video) = match attr {
            te::DocumentAttribute::Video(v) => (v.w, v.h, true),
            te::DocumentAttribute::ImageSize(v) => (v.w, v.h, false),
            _ => continue,
        };
        if !(1..=u16::MAX as i32).contains(&w) || !(1..=u16::MAX as i32).contains(&h) {
            continue;
        }
        let size = [w as u16, h as u16];
        if video {
            return size;
        }
        still = size;
    }
    still
}
fn descriptor(doc: &tt::Document) -> StickerItem {
    let tag = alt(doc);
    let custom = emoji_info(doc);
    StickerItem {
        resolution: frame_size(&doc.attributes),
        web: false,
        id: doc.id,
        emoji: custom
            .as_ref()
            .map(|d| d.alt.clone())
            .or_else(|| tag.map(|s| s.alt.clone()))
            .unwrap_or_default(),
        gif: tag.is_none() && custom.is_none(),
        custom,
        inline_animation: matches!(
            doc.mime_type.as_str(),
            "application/x-tgsticker" | "video/webm"
        ),
        animated: matches!(
            doc.mime_type.as_str(),
            "video/webm" | "application/x-tgsticker" | "video/mp4" | "image/gif"
        ),
    }
}

impl Service {
    fn cached_document(&self, id: i64) -> Result<Arc<tt::Document>> {
        let shelf = self.sticker_cache.lock().unwrap_or_else(|e| e.into_inner());
        shelf
            .docs
            .get(&id)
            .or_else(|| shelf.effects.docs.get(&id))
            .cloned()
            .context("Обновите список стикеров")
    }
    async fn sticker_document(&self, chat: ChatId, id: MsgId) -> Result<tt::Document> {
        let msg = self.one(chat, id).await?;
        let item = convert::message(&msg);
        ensure!(
            item.can_export() && item.expires.is_none(),
            "Сохранение ограничено"
        );
        let doc = match msg.media() {
            Some(Attachment::Sticker(s)) => s.document,
            Some(Attachment::Document(d)) if d.is_animated() => d,
            _ => bail!("Это не стикер или GIF"),
        };
        let Some(te::Document::Document(d)) = doc.raw.document else {
            bail!("Файл недоступен");
        };
        Ok(d)
    }
    pub(super) async fn stickers(&self, filter: Shelf) -> Result<Reply> {
        use te::messages as m;
        use tf::messages as f;
        let c = &self.client;
        let mut page = Collection::default();
        let documents = match filter {
            Shelf::Emoji => {
                let (installed, featured) = tokio::join!(
                    c.invoke(&f::GetEmojiStickers { hash: 0 }),
                    c.invoke(&f::GetFeaturedEmojiStickers { hash: 0 })
                );
                if let m::AllStickers::Stickers(v) = installed? {
                    page.packs.extend(
                        v.sets
                            .into_iter()
                            .map(pack)
                            .filter(|p| p.emojis && !p.slug.is_empty()),
                    );
                }
                if let Ok(m::FeaturedStickers::Stickers(v)) = featured {
                    use te::StickerSetCovered as C;
                    let mut known = page
                        .packs
                        .iter()
                        .map(|p| p.slug.clone())
                        .collect::<std::collections::HashSet<_>>();
                    for set in v.sets {
                        let p = pack(match set {
                            C::Covered(v) => v.set,
                            C::StickerSetMultiCovered(v) => v.set,
                            C::StickerSetFullCovered(v) => v.set,
                            C::StickerSetNoCovered(v) => v.set,
                        });
                        if p.emojis && !p.slug.is_empty() && known.insert(p.slug.clone()) {
                            page.packs.push(p);
                        }
                    }
                }
                Vec::new()
            }
            Shelf::Packs | Shelf::InstalledEmoji => {
                let emojis = matches!(filter, Shelf::InstalledEmoji);
                let response = if emojis {
                    c.invoke(&f::GetEmojiStickers { hash: 0 }).await?
                } else {
                    c.invoke(&f::GetAllStickers { hash: 0 }).await?
                };
                if let m::AllStickers::Stickers(v) = response {
                    page.packs = v
                        .sets
                        .into_iter()
                        .map(pack)
                        .filter(|p| p.emojis == emojis && !p.archived && !p.slug.is_empty())
                        .collect();
                }
                Vec::new()
            }
            Shelf::Recent => match c
                .invoke(&f::GetRecentStickers {
                    attached: false,
                    hash: 0,
                })
                .await?
            {
                m::RecentStickers::Stickers(v) => v.stickers,
                _ => Vec::new(),
            },
            Shelf::Favorites => match c.invoke(&f::GetFavedStickers { hash: 0 }).await? {
                m::FavedStickers::Stickers(v) => v.stickers,
                _ => Vec::new(),
            },
            Shelf::FindGifs(query) => return self.gif_results(query).await,
            Shelf::SavedGifs => {
                let (docs, source) =
                    tokio::join!(c.invoke(&f::GetSavedGifs { hash: 0 }), self.gif_provider());
                page.gifs = source.ok().map(|v| Box::new(v.page()));
                match docs? {
                    m::SavedGifs::Gifs(v) => v.gifs,
                    _ => Vec::new(),
                }
            }
            Shelf::Search {
                query,
                offset,
                emojis,
            } => {
                ensure!(
                    !query.trim().is_empty() && query.chars().count() <= 100,
                    "Введите запрос до 100 символов"
                );
                let (q, emoticon) = search_fields(query);
                match c
                    .invoke(&f::SearchStickers {
                        emojis,
                        q,
                        emoticon,
                        lang_code: vec!["ru".into(), "en".into()],
                        offset,
                        limit: 50,
                        hash: 0,
                    })
                    .await?
                {
                    m::FoundStickers::Stickers(v) => {
                        page.next = v.next_offset.filter(|v| *v > offset);
                        v.stickers
                    }
                    _ => Vec::new(),
                }
            }
            Shelf::FromMessage(..)
            | Shelf::Pack(_)
            | Shelf::EmojiSources(_)
            | Shelf::Attached(_) => {
                let custom = matches!(filter, Shelf::EmojiSources(_));
                let stickerset = match filter {
                    Shelf::EmojiSources(ids) => match self.emoji_sources(&ids).await? {
                        sources::Sources::One(set) => set,
                        sources::Sources::Several(groups) => {
                            page.sources = groups;
                            return Ok(Reply::Stickers(page));
                        }
                    },
                    Shelf::FromMessage(chat, id) => {
                        let doc = self.sticker_document(chat, id).await?;
                        alt(&doc).context("Нет набора")?.stickerset.clone()
                    }
                    Shelf::Pack(slug) => by_name(slug)?,
                    Shelf::Attached(key) => {
                        let input = self.attached_set(key).await?;
                        page.attached = Some(key);
                        input
                    }
                    _ => unreachable!(),
                };
                match c
                    .invoke(&f::GetStickerSet {
                        stickerset: stickerset.clone(),
                        hash: 0,
                    })
                    .await?
                {
                    m::StickerSet::Set(data) => {
                        let te::StickerSet::Set(raw) = &data.set;
                        ensure!(
                            !custom || sources::matches(&stickerset, raw),
                            "Набор эмодзи изменился"
                        );
                        if let Some(key) = page.attached {
                            ensure!(
                                key.id == raw.id && key.emojis == raw.emojis && !raw.masks,
                                "Набор группы изменился"
                            );
                            if key.emojis {
                                ensure!(data.documents.iter().all(|d| matches!(d,te::Document::Document(doc) if doc.attributes.iter().any(|a|matches!(a,te::DocumentAttribute::CustomEmoji(v) if sources::matches(&v.stickerset,raw))))),"Обновите набор группы");
                            }
                        }
                        page.info = Some(pack(data.set));
                        data.documents
                    }
                    _ => Vec::new(),
                }
            }
        };
        if page.info.as_ref().is_some_and(|p|p.emojis)||documents.iter().any(|d|matches!(d,te::Document::Document(v) if v.attributes.iter().any(|a|matches!(a,te::DocumentAttribute::CustomEmoji(_))))){
            page.emoji_limit=Some(self.policy().await.emoji_limit);
        }
        let mut cache = self.sticker_cache.lock().unwrap_or_else(|e| e.into_inner());
        for file in documents.into_iter().take(800) {
            let te::Document::Document(doc) = file else {
                continue;
            };
            let item = descriptor(&doc);
            if item.gif && !item.animated {
                continue;
            }
            page.items.push(item);
            cache.add(doc);
        }
        Ok(Reply::Stickers(page))
    }
    pub(super) async fn send_sticker(
        &self,
        chat: ChatId,
        id: i64,
        reply: ReplyTarget,
        silent: bool,
    ) -> Result<Reply> {
        let document = self.cached_document(id)?;
        ensure!(
            emoji_info(&document).is_none(),
            "Эмодзи вставляется в текст"
        );
        let media = tt::InputMediaDocument {
            spoiler: false,
            id: input(&document),
            video_cover: None,
            video_timestamp: None,
            ttl_seconds: None,
            query: None,
        };
        self.post_media(chat, media.into(), String::new(), silent, reply)
            .await
    }
    pub(super) async fn favorite_sticker(
        &self,
        source: StickerSource,
        save: bool,
    ) -> Result<Reply> {
        let doc = match source {
            StickerSource::Document(id) => self.cached_document(id)?,
            StickerSource::Message(chat, id) => Arc::new(self.sticker_document(chat, id).await?),
        };
        ensure!(emoji_info(&doc).is_none(), "Это эмодзи");
        let id = input(&doc);
        let ok = if alt(&doc).is_none() {
            self.client
                .invoke(&tf::messages::SaveGif { id, unsave: !save })
                .await?
        } else {
            self.client
                .invoke(&tf::messages::FaveSticker { id, unfave: !save })
                .await?
        };
        ensure!(ok, "Telegram не подтвердил сохранение");
        Ok(Reply::Done)
    }

    pub(super) async fn animated_sticker(&self, source: StickerSource, doc: i64) -> Result<Reply> {
        use crate::video::{MAX_PACKED, MAX_WEBM};
        let d = match source {
            StickerSource::Document(id) => {
                ensure!(doc == id, "Обновите набор");
                as_document(self.cached_document(id)?.as_ref())
            }
            StickerSource::Message(chat, id) => {
                let msg = self.one(chat, id).await?;
                let item = convert::message(&msg);
                ensure!(
                    item.media.animation_id() == Some(doc)
                        && !item.media.expiring
                        && item
                            .expires
                            .is_none_or(|t| t > chrono::Utc::now().timestamp()),
                    "Стикер недоступен"
                );
                let Some(Attachment::Sticker(s)) = msg.media() else {
                    bail!("Стикер изменился");
                };
                s.document
            }
        };
        let limit = match d.mime_type() {
            Some("application/x-tgsticker") => MAX_PACKED,
            Some("video/webm") => MAX_WEBM,
            _ => bail!("Формат стикера не поддерживается"),
        };
        ensure!(
            d.size().is_some_and(|n| n > 0 && n <= limit),
            "Неверный размер стикера"
        );
        let bytes = self.collect(&d, limit).await?;
        ensure!(
            crate::video::valid_sticker(&bytes),
            "Не удалось прочитать стикер"
        );
        Ok(Reply::Movie(crate::sound::AudioData::new(bytes)))
    }
    pub(super) async fn sticker_image(&self, id: i64) -> Result<Reply> {
        let doc = self.cached_document(id)?;
        let d = as_document(&doc);
        let bytes = if doc.mime_type == "image/webp" && doc.size > 0 && doc.size <= 1_000_000 {
            self.collect(&d, 1_000_000).await?
        } else {
            let thumb = d
                .thumbs()
                .into_iter()
                .filter(|t| {
                    matches!(
                        t,
                        PhotoSize::Size(_) | PhotoSize::Progressive(_) | PhotoSize::Cached(_)
                    )
                })
                .filter(|t| t.size() <= 1_000_000)
                .min_by_key(|v| v.size().abs_diff(36_000))
                .context("Нет миниатюры")?;
            self.collect(&thumb, 1_000_000).await?
        };
        let pic = tokio::task::spawn_blocking(move || super::decode(&bytes, 240)).await??;
        Ok(Reply::Picture(ImageKey::Sticker(id), pic))
    }
}

fn emoji_info(d: &tt::Document) -> Option<EmojiDoc> {
    let attr = d.attributes.iter().find_map(|a| match a {
        te::DocumentAttribute::CustomEmoji(emoji) => Some(emoji),
        _ => None,
    })?;
    if attr.alt.is_empty() || attr.alt.len() > 96 || d.id == 0 || d.size <= 0 {
        return None;
    }
    Some(EmojiDoc {
        sample: None,
        id: d.id,
        alt: attr.alt.clone(),
        inline_animation: matches!(
            d.mime_type.as_str(),
            "application/x-tgsticker" | "video/webm"
        ),
        monochrome: attr.text_color,
        free: attr.free,
    })
}
impl Service {
    pub(super) async fn topic_icons(&self) -> Result<Reply> {
        let te::messages::StickerSet::Set(data) = self
            .client
            .invoke(&tf::messages::GetStickerSet {
                stickerset: te::InputStickerSet::EmojiDefaultTopicIcons,
                hash: 0,
            })
            .await?
        else {
            bail!("Значки не получены");
        };
        let te::StickerSet::Set(set) = data.set;
        ensure!(set.emojis && !set.masks, "Недоступный набор значков");
        let mut list = Vec::new();
        let mut known = std::collections::HashSet::new();
        let mut cache = self.sticker_cache.lock().unwrap_or_else(|e| e.into_inner());
        for raw in data.documents.into_iter().take(256) {
            if let te::Document::Document(doc) = raw
                && let Some(meta) = emoji_info(&doc)
                && known.insert(meta.id)
            {
                list.push(meta);
                cache.add(doc);
            }
        }
        ensure!(!list.is_empty(), "Нет значков тем");
        Ok(Reply::CustomEmoji(list))
    }

    pub(super) async fn custom_emoji(&self, mut ids: Vec<i64>) -> Result<Reply> {
        ensure!(
            (1..=64).contains(&ids.len()) && !ids.contains(&0),
            "Некорректный список эмодзи"
        );
        ids.sort_unstable();
        ids.dedup();
        let mut result = vec![];
        let mut missing = vec![];
        for id in ids {
            if let Ok(cached) = self.cached_document(id)
                && let Some(meta) = emoji_info(&cached)
            {
                result.push(meta);
            } else {
                missing.push(id);
            }
        }
        if !missing.is_empty() {
            let docs = self
                .client
                .invoke(&tf::messages::GetCustomEmojiDocuments {
                    document_id: missing.clone(),
                })
                .await?;
            let mut cache = self.sticker_cache.lock().unwrap_or_else(|e| e.into_inner());
            for d in docs {
                if let te::Document::Document(doc) = d
                    && missing.binary_search(&doc.id).is_ok()
                    && let Some(meta) = emoji_info(&doc)
                {
                    result.push(meta);
                    cache.add(doc);
                }
            }
        }
        Ok(Reply::CustomEmoji(result))
    }
}

#[test]
fn sticker_queries_keep_text_and_one_complete_emoji_distinct() {
    for val in ["❤️", "1️⃣", "🤝🏽", "☀️", "👩🏽‍❤️‍💋‍👨🏻", "👩‍💻", "🇰🇿"]
    {
        let (q, emoticon) = search_fields(format!(" {val} "));
        assert!(q.is_empty(), "{val}");
        assert_eq!(emoticon, val);
    }
    for val in ["да", "Кот🐈", "🔥🔥", "привет", "cat", "OK", "⚙"] {
        let (q, emoticon) = search_fields(val.to_owned());
        assert_eq!(q, val);
        assert!(emoticon.is_empty());
    }
}
