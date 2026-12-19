use super::*;
use eframe::egui::ColorImage;
use grammers_client::media::{Downloadable, Media as Attachment, PhotoSize};
use std::io::Cursor;
const MAX_IMAGE: usize = 24 * 1024 * 1024;

impl Service {
    pub(super) async fn collect<D: Downloadable>(&self, item: &D, limit: usize) -> Result<Vec<u8>> {
        self.collect_with_size(item, limit, 0).await
    }
    pub(super) async fn collect_with_size<D: Downloadable>(
        &self,
        item: &D,
        limit: usize,
        size: usize,
    ) -> Result<Vec<u8>> {
        let mut data = Vec::with_capacity(size.min(limit).min(4 * 1024 * 1024));
        let mut last = std::time::Instant::now();
        let mut dl = self.client.iter_download(item);
        while let Some(chunk) = dl.next().await? {
            ensure!(
                data.len().saturating_add(chunk.len()) <= limit,
                "Вложение слишком большое"
            );
            data.extend_from_slice(&chunk);
            self.report_progress(data.len() as u64, size as u64, &mut last);
        }
        ensure!(
            !data.is_empty() && (size == 0 || size == data.len()),
            "Не удалось получить файл целиком"
        );
        Ok(data)
    }

    pub(super) fn report_progress(&self, done: u64, size: u64, at: &mut std::time::Instant) {
        if let Some((ticket, ui)) = &self.progress
            && (done == size || at.elapsed() >= Duration::from_millis(85))
        {
            ui.emit(Event::Progress(*ticket, done, size));
            *at = std::time::Instant::now();
        }
    }
    pub(super) async fn movie(
        &self,
        chat: ChatId,
        id: MsgId,
        preview: Option<i64>,
    ) -> Result<Reply> {
        use crate::{sound::AudioData, video::LIMIT};
        let msg = self.one(chat, id).await?;
        let normalized = convert::message(&msg);
        ensure!(
            !normalized.media.expiring
                && normalized
                    .expires
                    .is_none_or(|t| t > chrono::Utc::now().timestamp()),
            "Временное видео недоступно"
        );
        ensure!(
            matches!(
                normalized.media.kind,
                MediaKind::Video | MediaKind::Round | MediaKind::Animation | MediaKind::Sticker
            ),
            "Нет видеодорожки"
        );
        let limit = if let Some(doc) = preview {
            ensure!(
                normalized.chat == chat
                    && normalized.id == id
                    && normalized.clip_document() == Some(doc),
                "Вложение изменилось"
            );
            crate::video::AUTO_BYTES
        } else {
            LIMIT
        };
        let item = msg.media().context("Видео удалено")?;
        let size = item.size().unwrap_or(0);
        if preview.is_none() && streaming::can_stream(&normalized, &item) {
            return self.stream_movie(normalized, item);
        }
        ensure!(
            size <= limit,
            "Для этого формата встроенный просмотр доступен до 128 МБ"
        );
        Ok(Reply::Movie(AudioData::new(
            self.collect_with_size(&item, limit, size).await?,
        )))
    }
    pub(super) async fn audio(
        &self,
        chat: ChatId,
        id: MsgId,
        document: Option<i64>,
    ) -> Result<Reply> {
        use crate::sound::{AudioData, MAX_AUDIO};
        let msg = self.one(chat, id).await?;
        let normalized = convert::message(&msg);
        ensure!(
            normalized.chat == chat
                && !normalized.media.expiring
                && normalized
                    .expires
                    .is_none_or(|t| t > chrono::Utc::now().timestamp()),
            "Временное сообщение недоступно"
        );
        ensure!(
            matches!(normalized.media.kind, MediaKind::Voice | MediaKind::Music),
            "Нет звуковой дорожки"
        );
        ensure!(
            document.is_some() && document == normalized.media.audio.as_ref().map(|a| a.document),
            "Запись изменена. Откройте сообщение заново"
        );
        let item = msg.media().context("Аудио удалено")?;
        ensure!(
            item.size().unwrap_or(0) <= MAX_AUDIO,
            "Для плеера доступны записи до 64 МБ"
        );
        Ok(Reply::Audio(AudioData::new(
            self.collect_with_size(&item, MAX_AUDIO, item.size().unwrap_or(0))
                .await?,
        )))
    }

    pub(super) async fn send_voice(
        &self,
        chat: ChatId,
        note: crate::sound::VoiceNote,
        reply: ReplyTarget,
        silent: bool,
    ) -> Result<Reply> {
        let mut data = note.data.as_ref();
        let size = data.len();
        ensure!(
            data.starts_with(b"OggS") && note.length_ms >= 300,
            "Голосовое сообщение повреждено"
        );
        let file = self
            .client
            .upload_stream(&mut data, size, "voice.ogg".into())
            .await?;
        let attr = tt::DocumentAttributeAudio {
            voice: true,
            duration: note.length_ms.div_ceil(1000) as i32,
            title: None,
            performer: None,
            waveform: Some(note.waveform),
        };
        let media = tt::InputMediaUploadedDocument {
            nosound_video: false,
            force_file: false,
            spoiler: false,
            file: file.raw,
            thumb: None,
            mime_type: "audio/ogg".into(),
            attributes: vec![attr.into()],
            stickers: None,
            video_cover: None,
            video_timestamp: None,
            ttl_seconds: None,
        };
        self.post_media(chat, media.into(), String::new(), silent, reply)
            .await
    }

    pub(super) async fn image(&self, key: ImageKey) -> Result<Reply> {
        let (data, target) = match key {
            ImageKey::WebGif(handle) => return self.web_gif_thumb(handle).await,
            ImageKey::Pack(thumb) => return self.pack_cover(thumb).await,
            ImageKey::Sticker(id) => return self.sticker_image(id).await,
            ImageKey::Avatar(chat, _) => {
                let p = self.client.resolve_peer(self.peer(chat).await?).await?;
                let photo = p.photo(false).await?.context("Аватар не задан")?;
                (self.collect(&photo, 4 * 1024 * 1024).await?, 144)
            }
            ImageKey::Preview(chat, id)
            | ImageKey::Photo(chat, id)
            | ImageKey::Web(chat, id, _) => {
                let msg = self.one(chat, id).await?;
                let normalized = convert::message(&msg);
                ensure!(
                    !normalized.media.expiring
                        && normalized
                            .expires
                            .is_none_or(|v| v > chrono::Utc::now().timestamp()),
                    "Временное вложение недоступно"
                );
                let item = msg.media().context("Вложение удалено")?;
                let item = if let ImageKey::Web(_, _, expected) = key {
                    let Attachment::WebPage(w) = item else {
                        bail!("Превью ссылки изменилось")
                    };
                    let te::WebPage::Page(p) = w.raw.webpage else {
                        bail!("Нет карточки ссылки")
                    };
                    let Some(photo @ te::Photo::Photo(_)) = p.photo else {
                        bail!("Нет миниатюры")
                    };
                    ensure!(
                        matches!(&photo, te::Photo::Photo(data) if data.id==expected),
                        "Миниатюра изменилась"
                    );
                    Attachment::Photo(grammers_client::media::Photo::from_raw(photo))
                } else {
                    item
                };
                if matches!(key, ImageKey::Preview(..) | ImageKey::Web(..)) {
                    let sizes = match &item {
                        Attachment::Photo(p) => p.thumbs(),
                        Attachment::Document(d) => d.thumbs(),
                        Attachment::Sticker(s) => s.document.thumbs(),
                        _ => Vec::new(),
                    };
                    let best = sizes
                        .iter()
                        .filter(|s| {
                            matches!(
                                s,
                                PhotoSize::Size(_)
                                    | PhotoSize::Progressive(_)
                                    | PhotoSize::Cached(_)
                            )
                        })
                        .filter(|s| s.size() <= 2_000_000)
                        .min_by_key(|s| s.size().abs_diff(85_000));
                    let buf = if let Some(t) = best {
                        self.collect(t, 2_000_000).await?
                    } else if matches!(item, Attachment::Photo(_) | Attachment::Sticker(_))
                        && item.size().unwrap_or(usize::MAX) <= 2_000_000
                    {
                        self.collect(&item, 2_000_000).await?
                    } else {
                        bail!("Нет миниатюры");
                    };
                    (buf, 720)
                } else {
                    ensure!(
                        matches!(
                            item,
                            Attachment::Photo(_) | Attachment::Document(_) | Attachment::Sticker(_)
                        ),
                        "Предпросмотр недоступен"
                    );
                    ensure!(
                        item.size().unwrap_or_default() <= MAX_IMAGE,
                        "Изображение больше 24 МБ"
                    );
                    (self.collect(&item, MAX_IMAGE).await?, 3072)
                }
            }
        };
        let img = tokio::task::spawn_blocking(move || decode(&data, target)).await??;
        Ok(Reply::Picture(key, img))
    }
}

pub(crate) fn read_picture(data: &[u8]) -> Result<image::DynamicImage> {
    ensure!(data.len() <= MAX_IMAGE, "Изображение слишком большое");
    let mut reader = image::ImageReader::new(Cursor::new(data)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(12288);
    limits.max_image_height = Some(12288);
    limits.max_alloc = Some(160 * 1024 * 1024);
    reader.limits(limits);
    let mut decoder = reader.into_decoder()?;
    use image::ImageDecoder as _;
    ensure!(
        decoder.total_bytes() <= 128 * 1024 * 1024,
        "Слишком большое разрешение"
    );
    let (w, h) = decoder.dimensions();
    ensure!(
        w > 0 && h > 0 && u64::from(w) * u64::from(h) <= 33_554_432,
        "Слишком большое разрешение"
    );
    let orientation = decoder.orientation().ok();
    let mut im = image::DynamicImage::from_decoder(decoder)?;
    if let Some(orientation) = orientation {
        im.apply_orientation(orientation);
    }
    Ok(im)
}
pub(crate) fn decode(data: &[u8], edge: u32) -> Result<ColorImage> {
    let mut im = read_picture(data)?;
    if im.width() > edge || im.height() > edge {
        im = im.thumbnail(edge, edge);
    }
    let rgba = im.into_rgba8();
    Ok(ColorImage::from_rgba_unmultiplied(
        [rgba.width() as usize, rgba.height() as usize],
        rgba.as_raw(),
    ))
}

impl Service {
    pub(super) async fn card_content(
        &self,
        chat: ChatId,
        ids: Vec<MsgId>,
        photos: bool,
        reveal: bool,
    ) -> Result<Reply> {
        ensure!((1..=12).contains(&ids.len()), "Выберите до 12 сообщений");
        let p = self.peer(chat).await?;
        ensure!(
            !convert::peer(&self.client.resolve_peer(p).await?).protected,
            "Сохранение ограничено"
        );
        let mut messages = self.fetch(p, &ids).await?;
        messages.sort_unstable_by_key(|m| m.id);
        messages.dedup_by_key(|m| m.id);
        ensure!(
            messages.len() == ids.len() && messages.iter().all(Message::can_export),
            "Некоторые сообщения больше недоступны"
        );
        let mut images = std::collections::HashMap::new();
        if photos {
            for m in &messages {
                if m.media.kind != MediaKind::Photo || m.media.spoiler && !reveal {
                    continue;
                }
                if let Ok(Reply::Picture(_, img)) = self.image(ImageKey::Preview(chat, m.id)).await
                {
                    images.insert(m.id, std::sync::Arc::new(img));
                }
            }
        }
        Ok(Reply::Card(CardData { messages, images }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn invalid_image_and_downsampling() -> Result<()> {
        assert!(decode(&[77, 0, 1, 2], 12).is_err());
        let im = image::RgbaImage::new(1200, 800);
        let mut buf = Cursor::new(Vec::new());
        im.write_to(&mut buf, image::ImageFormat::Png)?;
        let decoded = decode(buf.get_ref(), 144)?;
        assert_eq!(decoded.resolution(), [144, 96]);
        Ok(())
    }
}
