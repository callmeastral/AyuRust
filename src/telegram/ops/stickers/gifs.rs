//! Telegram's GIF provider uses an empty peer, independent of the open chat.
//! Only Telegram-hosted media and Telegram-proxied WebDocuments are accepted.
use super::*;
use crate::video::AUTO_BYTES;
use std::{collections::BTreeMap, num::NonZeroI64};
use tokio::sync::OnceCell;

pub(in crate::telegram::ops) struct Provider {
    name: String,
    dc: i32,
    groups: Vec<GifGroup>,
    bot: OnceCell<PeerRef>,
}
impl Provider {
    pub(super) fn page(&self) -> GifPage {
        GifPage {
            provider: self.name.clone(),
            groups: self.groups.clone(),
            ..Default::default()
        }
    }
}
fn categories(groups: Vec<te::EmojiGroup>) -> Vec<GifGroup> {
    let mut seen = std::collections::HashSet::new();
    groups
        .into_iter()
        .filter_map(|group| {
            let te::EmojiGroup::Group(v) = group else {
                return None;
            };
            let emoji = v.emoticons.into_iter().next()?;
            if v.icon_emoji_id == 0
                || emoji.trim().is_empty()
                || emoji.len() > 96
                || !seen.insert(v.icon_emoji_id)
            {
                return None;
            }
            Some(GifGroup {
                title: v.title.chars().take(64).collect(),
                icon: v.icon_emoji_id,
                emoji,
            })
        })
        .take(48)
        .collect()
}

#[derive(Clone)]
struct WebFile {
    resolution: [u16; 2],
    location: tt::InputWebFileLocation,
    dc: i32,
    size: usize,
    video: bool,
}
impl WebFile {
    fn parse(doc: te::WebDocument, dc: i32, thumb: bool) -> Option<Self> {
        let te::WebDocument::Document(d) = doc else {
            return None;
        };
        let video = matches!(d.mime_type.as_str(), "video/mp4" | "image/gif");
        if dc <= 0
            || d.url.is_empty()
            || d.url.len() > 4096
            || d.size < 0
            || d.access_hash == 0
            || !(video
                || thumb
                    && matches!(
                        d.mime_type.as_str(),
                        "image/png" | "image/webp" | "image/jpeg"
                    ))
        {
            return None;
        }
        Some(Self {
            resolution: frame_size(&d.attributes),
            location: tt::InputWebFileLocation {
                url: d.url,
                access_hash: d.access_hash,
            },
            dc,
            size: d.size as usize,
            video,
        })
    }
}
struct ResultRef {
    id: String,
    query_id: i64,
    content: WebFile,
    thumb: Option<WebFile>,
}
#[derive(Default)]
pub(super) struct WebResults {
    serial: i64,
    items: BTreeMap<i64, Arc<ResultRef>>,
}
impl WebResults {
    fn put(&mut self, value: ResultRef) -> i64 {
        self.serial = self.serial.checked_add(1).unwrap_or(1);
        self.items.insert(self.serial, Arc::new(value));
        while self.items.len() > 640 {
            self.items.pop_first();
        }
        self.serial
    }
}
fn automatic(msg: &te::BotInlineMessage) -> bool {
    matches!(msg,te::BotInlineMessage::MediaAuto(m) if m.message.is_empty() && m.reply_markup.is_none() && m.entities.as_ref().is_none_or(Vec::is_empty))
}
fn is_animation(doc: &tt::Document) -> bool {
    doc.id != 0
        && doc.size > 0
        && matches!(doc.mime_type.as_str(), "video/mp4" | "image/gif")
        && doc
            .attributes
            .iter()
            .any(|a| matches!(a, te::DocumentAttribute::Animated))
        && !doc.attributes.iter().any(|a| {
            matches!(
                a,
                te::DocumentAttribute::Sticker(_)
                    | te::DocumentAttribute::Audio(_)
                    | te::DocumentAttribute::CustomEmoji(_)
            ) || matches!(a,te::DocumentAttribute::Video(v) if v.round_message)
        })
}
impl ShelfCache {
    fn gif(&mut self, result: te::BotInlineResult, query_id: i64, dc: i32) -> Option<StickerItem> {
        match result {
            te::BotInlineResult::BotInlineMediaResult(v)
                if v.r#type == "gif" && automatic(&v.send_message) =>
            {
                let te::Document::Document(doc) = v.document? else {
                    return None;
                };
                if !is_animation(&doc) {
                    return None;
                }
                let item = descriptor(&doc);
                self.add(doc);
                Some(item)
            }
            te::BotInlineResult::Result(v)
                if v.r#type == "gif"
                    && automatic(&v.send_message)
                    && !v.id.is_empty()
                    && v.id.len() <= 256
                    && query_id != 0 =>
            {
                let content = WebFile::parse(v.content?, dc, false)?;
                let thumb = v.thumb.and_then(|v| WebFile::parse(v, dc, true));
                let resolution = if content.resolution != [0, 0] {
                    content.resolution
                } else {
                    thumb.as_ref().map_or([0, 0], |thumb| thumb.resolution)
                };
                let id = self.web.put(ResultRef {
                    id: v.id,
                    query_id,
                    content,
                    thumb,
                });
                Some(StickerItem {
                    resolution,
                    id,
                    web: true,
                    gif: true,
                    animated: true,
                    ..Default::default()
                })
            }
            _ => None,
        }
    }
}
fn request(bot: te::InputUser, q: &GifQuery) -> tf::messages::GetInlineBotResults {
    tf::messages::GetInlineBotResults {
        bot,
        peer: te::InputPeer::Empty,
        geo_point: None,
        query: q.query.trim().to_owned(),
        offset: q.offset.clone(),
    }
}
impl Service {
    pub(super) async fn gif_provider(&self) -> Result<&Provider> {
        self.gif_search
            .get_or_try_init(|| async {
                let (cfg, groups) = tokio::join!(
                    self.client.invoke(&tf::help::GetConfig {}),
                    self.client
                        .invoke(&tf::messages::GetEmojiGroups { hash: 0 })
                );
                let te::Config::Config(cfg) = cfg?;
                let name = cfg
                    .gif_search_username
                    .filter(|v| valid_bot_name(v))
                    .context("Поиск GIF недоступен")?
                    .trim_start_matches('@')
                    .to_owned();
                let groups = match groups {
                    Ok(te::messages::EmojiGroups::Groups(v)) => categories(v.groups),
                    _ => Vec::new(),
                };
                Ok(Provider {
                    name,
                    dc: cfg.webfile_dc_id,
                    groups,
                    bot: OnceCell::new(),
                })
            })
            .await
    }
    pub(super) async fn gif_results(&self, q: GifQuery) -> Result<Reply> {
        ensure!(q.valid(), "Введите запрос до 256 символов");
        let source = self.gif_provider().await?;
        if let Some(icon) = q.category {
            ensure!(
                source
                    .groups
                    .iter()
                    .any(|v| v.icon == icon && v.emoji == q.query),
                "Выберите категорию ещё раз"
            );
        }
        let bot = source
            .bot
            .get_or_try_init(|| async {
                let peer = self
                    .client
                    .resolve_username(&source.name)
                    .await?
                    .context("Нет бота поиска GIF")?;
                let bot = convert::peer(&peer);
                ensure!(
                    bot.kind == Kind::Bot && bot.inline_hint.is_some(),
                    "Поиск GIF недоступен"
                );
                self.vault
                    .cache_peer(grammers_session::types::PeerInfo::from(&peer))
                    .await?;
                self.peer(bot.id).await
            })
            .await?;
        let te::messages::BotResults::Results(v) =
            self.client.invoke(&request((*bot).into(), &q)).await?;
        let mut page = source.page();
        page.next = v
            .next_offset
            .filter(|s| !s.is_empty() && s.len() <= 1024 && s != &q.offset);
        let mut data = Collection::default();
        let mut cache = self.sticker_cache.lock().unwrap_or_else(|e| e.into_inner());
        let mut seen = std::collections::HashSet::new();
        for result in v.results.into_iter().take(100) {
            if let Some(item) = cache.gif(result, v.query_id, source.dc) {
                if seen.insert(item.key()) {
                    data.items.push(item);
                }
            } else {
                page.skipped += 1;
            }
        }
        data.gifs = Some(Box::new(page));
        Ok(Reply::Stickers(data))
    }
    fn web_result(&self, handle: i64) -> Result<Arc<ResultRef>> {
        self.sticker_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .web
            .items
            .get(&handle)
            .cloned()
            .context("Повторите поиск GIF")
    }
    pub(in crate::telegram::ops) async fn send_web_gif(
        &self,
        chat: ChatId,
        handle: i64,
        reply: ReplyTarget,
        silent: bool,
        nonce: NonZeroI64,
    ) -> Result<Reply> {
        let item = self.web_result(handle)?;
        self.inline_send(InlineSend {
            chat,
            reply,
            silent,
            nonce: nonce.get(),
            query_id: item.query_id,
            result_id: item.id.clone(),
        })
        .await
    }
}

impl Service {
    async fn gif_bytes(&self, source: &WebFile, cap: usize) -> Result<Vec<u8>> {
        const BLOCK: usize = 128 * 1024;
        ensure!(source.size <= cap, "Слишком большой GIF");
        let mut data = Vec::new();
        let mut expected = None;
        loop {
            let te::upload::WebFile::File(v) = self
                .client
                .invoke_in_dc(
                    source.dc,
                    &tf::upload::GetWebFile {
                        location: source.location.clone().into(),
                        offset: data.len() as i32,
                        limit: BLOCK as i32,
                    },
                )
                .await?;
            let total = usize::try_from(v.size)?;
            ensure!(
                total > 0
                    && total <= cap
                    && *expected.get_or_insert(total) == total
                    && !v.bytes.is_empty()
                    && v.bytes.len() <= BLOCK
                    && data.len() + v.bytes.len() <= total,
                "Ошибка размера GIF"
            );
            data.extend_from_slice(&v.bytes);
            if data.len() == total {
                return Ok(data);
            }
            ensure!(v.bytes.len() == BLOCK, "Неполная загрузка GIF");
        }
    }
    pub(in crate::telegram::ops) async fn web_gif_thumb(&self, handle: i64) -> Result<Reply> {
        let item = self.web_result(handle)?;
        let src = item.thumb.as_ref().unwrap_or(&item.content);
        let bytes = self.gif_bytes(src, 580_000).await?;
        let video = src.video;
        let image = tokio::task::spawn_blocking(move || {
            if video {
                crate::video::clip_poster(bytes)
            } else {
                super::super::decode(&bytes, 288)
            }
        })
        .await??;
        Ok(Reply::Picture(ImageKey::WebGif(handle), image))
    }
    pub(in crate::telegram::ops) async fn preview_gif(&self, key: GifKey) -> Result<Reply> {
        let data = if key.web {
            let item = self.web_result(key.id)?;
            self.gif_bytes(&item.content, AUTO_BYTES).await?
        } else {
            let d = self.cached_document(key.id)?;
            ensure!(
                is_animation(&d) && d.size <= AUTO_BYTES as i64,
                "GIF недоступен для быстрого просмотра"
            );
            self.collect(&as_document(&d), AUTO_BYTES).await?
        };
        Ok(Reply::Movie(crate::sound::AudioData::new(data)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn web(proxy: bool, caption: &str) -> te::BotInlineResult {
        let url = "https://example.invalid/file.mp4".to_string();
        let mime_type = "video/mp4".to_string();
        let content = if proxy {
            tt::WebDocument {
                url,
                mime_type,
                size: 2345,
                access_hash: 33,
                attributes: vec![],
            }
            .into()
        } else {
            tt::WebDocumentNoProxy {
                url,
                mime_type,
                size: 2345,
                attributes: vec![],
            }
            .into()
        };
        tt::BotInlineResult {
            id: "movie".into(),
            r#type: "gif".into(),
            title: None,
            description: None,
            url: None,
            thumb: None,
            content: Some(content),
            send_message: tt::BotInlineMessageMediaAuto {
                invert_media: false,
                message: caption.into(),
                entities: None,
                reply_markup: None,
            }
            .into(),
        }
        .into()
    }
    #[test]
    fn frame_sizes_prefer_real_video_and_reject_invalid_metadata() {
        let still = |w, h| te::DocumentAttribute::from(tt::DocumentAttributeImageSize { w, h });
        let video = te::DocumentAttribute::from(tt::DocumentAttributeVideo {
            round_message: false,
            supports_streaming: true,
            nosound: true,
            duration: 2.8,
            w: 512,
            h: 288,
            preload_prefix_size: None,
            video_start_ts: None,
            video_codec: None,
        });
        assert_eq!(
            frame_size(&[still(0, 10), still(-1, 20), still(100, 65536)]),
            [0, 0]
        );
        assert_eq!(frame_size(&[still(144, 300), still(90, 0)]), [144, 300]);
        assert_eq!(frame_size(&[still(144, 300), video.clone()]), [512, 288]);
        assert_eq!(frame_size(&[video, still(144, 300)]), [512, 288]);
    }
    #[test]
    fn gif_proxy_keeps_the_content_aspect_or_uses_thumbnail_as_a_fallback() {
        for (target, expected) in [
            (None, [92, 144]),
            (Some((800, 400)), [800, 400]),
            (Some((0, 240)), [92, 144]),
        ] {
            let te::BotInlineResult::Result(mut v) = web(true, "") else {
                panic!()
            };
            let Some(te::WebDocument::Document(doc)) = &mut v.content else {
                panic!()
            };
            let mut poster = doc.clone();
            poster.mime_type = "image/jpeg".into();
            poster.attributes = vec![tt::DocumentAttributeImageSize { w: 92, h: 144 }.into()];
            if let Some((w, h)) = target {
                doc.attributes = vec![tt::DocumentAttributeImageSize { w, h }.into()];
            }
            v.thumb = Some(poster.into());
            let item = ShelfCache::default().gif(v.into(), 99, 2).unwrap();
            assert_eq!(item.resolution, expected);
        }
    }
    #[test]
    fn query_carries_only_text_offset_and_empty_peer() {
        let mut q = GifQuery {
            query: " рейс ".into(),
            offset: "second".into(),
            category: None,
        };
        assert!(q.valid());
        let raw = request(te::InputUser::UserSelf, &q);
        assert!(matches!(raw.peer, te::InputPeer::Empty));
        assert!(raw.geo_point.is_none());
        assert_eq!(raw.query, "рейс");
        assert_eq!(raw.offset, "second");
        q.query = "🙂".repeat(257);
        assert!(!q.valid());
        q.query = " \r\n".into();
        assert!(!q.valid());
        q.query = "ок".into();
        q.offset = "a".repeat(1025);
        assert!(!q.valid());
    }
    #[test]
    fn no_direct_requests_or_unreviewed_text_and_old_results_expire() {
        let mut cache = ShelfCache::default();
        assert!(cache.gif(web(false, ""), 99, 2).is_none());
        assert!(
            cache
                .gif(web(true, "Дополнительный текст"), 99, 2)
                .is_none()
        );
        assert!(cache.gif(web(true, ""), 99, 0).is_none());
        let first = cache.gif(web(true, ""), 99, 2).unwrap();
        assert!(first.gif && first.web);
        assert_eq!(cache.web.items[&first.id].query_id, 99);
        assert_eq!(cache.web.items[&first.id].content.dc, 2);
        for i in 1..=640 {
            cache.gif(web(true, ""), i, 2).unwrap();
        }
        assert_eq!(cache.web.items.len(), 640);
        assert!(!cache.web.items.contains_key(&first.id));
    }
    #[test]
    fn category_uses_only_first_emoticon_of_regular_groups() {
        let g = tt::EmojiGroup {
            title: "Радость".into(),
            icon_emoji_id: 25,
            emoticons: vec!["😂".into(), "🙃".into()],
        };
        let groups = categories(vec![
            tt::EmojiGroupPremium {
                title: "Премиум".into(),
                icon_emoji_id: 33,
            }
            .into(),
            g.clone().into(),
            g.into(),
        ]);
        assert_eq!(
            groups,
            vec![GifGroup {
                icon: 25,
                title: "Радость".into(),
                emoji: "😂".into()
            }]
        );
    }
}
