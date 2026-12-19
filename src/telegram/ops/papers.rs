//! Account wallpaper library and per-chat choices. No upload is made during preview.
use super::*;
use grammers_client::media::PhotoSize;
use std::{collections::HashMap, time::Instant};
mod pixels;
pub(crate) use pixels::blur_image;
const MAX_FILE: usize = 10 * 1024 * 1024;

#[derive(Default)]
pub(super) struct Catalog {
    hash: i64,
    items: Arc<Vec<ChatPaper>>,
    docs: HashMap<PaperFile, Arc<tt::Document>>,
    refreshed: Option<Instant>,
}
impl Catalog {
    fn read(&mut self, list: tt::account::WallPapers) {
        let mut docs = HashMap::new();
        let mut seen = std::collections::HashSet::new();
        let mut items = Vec::new();
        for v in list.wallpapers {
            let Some(paper) = convert::wallpaper(&v) else {
                continue;
            };
            if !seen.insert(paper.clone()) {
                continue;
            }
            if let Some(file) = paper.file() {
                let te::WallPaper::Paper(raw) = v else {
                    continue;
                };
                let te::Document::Document(doc) = raw.document else {
                    continue;
                };
                if doc.size <= 0 || doc.size > MAX_FILE as i64 {
                    continue;
                }
                docs.insert(file, Arc::new(doc));
            }
            items.push(paper);
            if items.len() == 512 {
                break;
            }
        }
        self.hash = list.hash;
        self.docs = docs;
        self.items = Arc::new(items);
    }
}
fn settings(paper: &ChatPaper) -> te::WallPaperSettings {
    let mut colors = paper.colors.iter().map(|&v| v as i32);
    tt::WallPaperSettings {
        blur: paper.blur,
        motion: paper.motion,
        background_color: colors.next(),
        second_background_color: colors.next(),
        third_background_color: colors.next(),
        fourth_background_color: colors.next(),
        intensity: paper.intensity,
        // The second color and rotation share TL flag #4.
        rotation: (paper.colors.len() > 1).then_some(paper.rotation),
        emoticon: if let PaperSource::Channel(e) = &paper.source {
            Some(e.clone())
        } else {
            None
        },
    }
    .into()
}
fn file_input(file: PaperFile) -> te::InputWallPaper {
    tt::InputWallPaper {
        id: file.id,
        access_hash: file.hash,
    }
    .into()
}
fn build(
    target: te::InputPeer,
    change: &PaperChange,
    uploaded: Option<PaperFile>,
) -> Result<tf::messages::SetChatWallPaper> {
    let wallpaper = match change.next.as_ref().map(|p| &p.source) {
        Some(PaperSource::Upload) => Some(file_input(
            uploaded.context("Сначала загрузите фотографию")?,
        )),
        Some(PaperSource::File(key)) => Some(file_input(*key)),
        Some(PaperSource::Fill | PaperSource::Channel(_)) => {
            Some(tt::InputWallPaperNoFile { id: 0 }.into())
        }
        None => None,
    };
    Ok(tf::messages::SetChatWallPaper {
        peer: target,
        for_both: change.both,
        revert: change.revert,
        wallpaper,
        settings: change.next.as_ref().map(settings),
        id: change.message,
    })
}

impl Service {
    async fn paper_catalog(&self) -> Result<Arc<Vec<ChatPaper>>> {
        let mut cache = self.paper_cache.lock().await;
        if cache
            .refreshed
            .is_none_or(|t| t.elapsed() > Duration::from_secs(60))
        {
            if let te::account::WallPapers::Papers(v) = self
                .client
                .invoke(&tf::account::GetWallPapers { hash: cache.hash })
                .await?
            {
                cache.read(v);
            }
            cache.refreshed = Some(Instant::now());
        }
        Ok(cache.items.clone())
    }
    pub(super) async fn papers(&self, chat: ChatId) -> Result<Reply> {
        let (page, catalog) = tokio::try_join!(self.chat_themes(chat, true), self.paper_catalog())?;
        Ok(Reply::Papers(Box::new(page), catalog))
    }
    async fn fetch_paper(&self, file: PaperFile) -> Result<Arc<tt::Document>> {
        let raw = self
            .client
            .invoke(&tf::account::GetWallPaper {
                wallpaper: file_input(file),
            })
            .await?;
        let te::WallPaper::Paper(w) = raw else {
            bail!("Фон удалён")
        };
        let te::Document::Document(doc) = w.document else {
            bail!("Фон недоступен")
        };
        ensure!(
            w.id == file.id && w.pattern == file.pattern && doc.id == file.document,
            "Файл фона изменился"
        );
        Ok(Arc::new(doc))
    }
    async fn paper_bytes(&self, doc: &tt::Document, thumb: bool, pattern: bool) -> Result<Vec<u8>> {
        ensure!(
            doc.size > 0 && doc.size <= MAX_FILE as i64,
            "Файл фона слишком большой"
        );
        let item = stickers::as_document(doc);
        if thumb && !pattern {
            let sizes = item.thumbs();
            if let Some(best) = sizes
                .iter()
                .filter(|s| {
                    matches!(
                        s,
                        PhotoSize::Size(_) | PhotoSize::Progressive(_) | PhotoSize::Cached(_)
                    ) && s.size() <= 320_000
                })
                .min_by_key(|s| s.size().abs_diff(24_000))
            {
                return self.collect(best, 320_000).await;
            }
            ensure!(doc.size <= 320_000, "Нет миниатюры фона");
        }
        if thumb {
            ensure!(doc.size <= 512_000, "Нет миниатюры узора");
        }
        self.collect_with_size(&item, MAX_FILE, doc.size as usize)
            .await
    }
    pub(super) async fn paper_image(&self, file: PaperFile, thumb: bool) -> Result<Reply> {
        let saved = self.paper_cache.lock().await.docs.get(&file).cloned();
        let bytes = if let Some(doc) = saved {
            match self.paper_bytes(&doc, thumb, file.pattern).await {
                Ok(bytes) => bytes,
                Err(e) if !thumb && e.to_string().contains("FILE_REFERENCE") => {
                    let doc = self.fetch_paper(file).await?;
                    self.paper_bytes(&doc, false, file.pattern).await?
                }
                Err(e) => return Err(e),
            }
        } else {
            let doc = self.fetch_paper(file).await?;
            self.paper_bytes(&doc, thumb, file.pattern).await?
        };
        tokio::task::spawn_blocking(move || pixels::render(&bytes, file.pattern, thumb)).await?
    }
    pub(super) async fn apply_paper(&self, change: PaperChange) -> Result<Reply> {
        let chat = change.chat;
        let peer = self.peer(chat).await?;
        let mut page = self.chat_themes(chat, true).await?;
        ensure!(
            change.valid(&page),
            "Фон или права изменились. Обновите данные"
        );
        if let Some(id) = change.message {
            let m = self.one(chat, id).await?;
            let msg = convert::message(&m);
            ensure!(
                msg.id == id
                    && msg.chat == chat
                    && !msg.outgoing
                    && msg.service
                    && msg
                        .meta
                        .wallpaper
                        .as_deref()
                        .zip(change.next.as_ref())
                        .is_some_and(|(a, b)| b.matches_offer(a)),
                "Предложение фона изменилось"
            );
        }
        let uploaded = if let Some(jpeg) = &change.jpeg {
            let paper = change.next.as_ref().context("Выберите фон")?;
            ensure!(
                paper.source == PaperSource::Upload,
                "Неверный источник фона"
            );
            let mut stream = jpeg.as_slice();
            let file = self
                .client
                .upload_stream(&mut stream, jpeg.len(), "chat-wallpaper.jpg".into())
                .await?
                .raw;
            let uploaded = self
                .client
                .invoke(&tf::account::UploadWallPaper {
                    for_chat: true,
                    file,
                    mime_type: "image/jpeg".into(),
                    settings: settings(paper),
                })
                .await?;
            let key = convert::wallpaper(&uploaded)
                .and_then(|p| p.file())
                .filter(|k| !k.pattern)
                .context("Сервер не вернул фотографию")?;
            // The user may have changed their mind or lost rights during the upload.
            page = self.chat_themes(chat, false).await?;
            ensure!(
                change.valid(&page),
                "Фон или права изменились во время загрузки"
            );
            Some(key)
        } else {
            None
        };
        let request = build(peer.into(), &change, uploaded)?;
        let result = self.client.invoke(&request).await?;
        let updates = match result {
            te::Updates::Updates(v) => v.updates,
            te::Updates::Combined(v) => v.updates,
            te::Updates::UpdateShort(v) => vec![v.update],
            _ => Vec::new(),
        };
        for u in updates {
            if let te::Update::PeerWallpaper(p) = u
                && convert::id(p.peer.into()) == chat
            {
                page.wall.current = p.wallpaper.as_ref().and_then(convert::wallpaper);
                page.wall.overridden = p.wallpaper_overridden;
                return saved(page, &change, uploaded);
            }
        }
        // Telegram may return a service message without the new effective wallpaper.
        saved(self.chat_themes(chat, false).await?, &change, uploaded)
    }
}

fn saved(page: ThemePage, change: &PaperChange, uploaded: Option<PaperFile>) -> Result<Reply> {
    let actual = page.wall.current.as_ref();
    if !change.revert {
        let expected = uploaded.or_else(|| change.next.as_ref().and_then(ChatPaper::file));
        let matches = if let Some(file) = expected {
            actual
                .and_then(ChatPaper::file)
                .is_some_and(|v| v.document == file.document && v.pattern == file.pattern)
        } else {
            match (&change.next, actual) {
                (None, None) => true,
                (Some(a), Some(b)) => {
                    a.source == b.source
                        && (matches!(a.source, PaperSource::Channel(_)) || a.colors == b.colors)
                }
                _ => false,
            }
        };
        ensure!(
            matches,
            "Telegram вернул другой фон. Обновите данные перед повтором"
        );
    }
    Ok(Reply::ThemePage(Box::new(page)))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn change() -> PaperChange {
        PaperChange {
            chat: 302,
            before: RoomPaper::default(),
            next: Some(ChatPaper::fill(&[0x8899aa, 0x334455], 315)),
            both: false,
            revert: false,
            message: None,
            jpeg: None,
        }
    }
    #[test]
    fn protocol_flags_keep_choice_and_source_together() {
        let mut c = change();
        c.message = Some(443);
        let req = build(te::InputPeer::Empty, &c, None).unwrap();
        assert!(matches!(req.wallpaper,Some(te::InputWallPaper::NoFile(v)) if v.id==0));
        assert_eq!(req.id, Some(443));
        let te::WallPaperSettings::Settings(s) = req.settings.unwrap();
        assert_eq!(s.rotation, Some(315));
        assert_eq!(s.second_background_color, Some(0x334455));
        c.next = Some(ChatPaper::fill(&[0x010203], 0));
        let req = build(te::InputPeer::Empty, &c, None).unwrap();
        let te::WallPaperSettings::Settings(s) = req.settings.unwrap();
        assert!(s.rotation.is_none() && s.second_background_color.is_none());
        c.message = None;
        c.next = None;
        for reset in [true, false] {
            c.revert = reset;
            let req = build(te::InputPeer::Empty, &c, None).unwrap();
            assert!(
                req.wallpaper.is_none()
                    && req.id.is_none()
                    && req.settings.is_none()
                    && !req.for_both
            );
            assert_eq!(req.revert, reset);
        }
    }
    #[test]
    fn upload_needs_server_file_and_does_not_log_photo_data() {
        let mut c = change();
        c.next = Some(ChatPaper {
            source: PaperSource::Upload,
            blur: true,
            ..Default::default()
        });
        c.jpeg = Some(Arc::new(zeroize::Zeroizing::new(vec![255, 216, 255, 181])));
        assert!(!format!("{c:?}").contains("181"));
        assert!(build(te::InputPeer::Empty, &c, None).is_err());
        let file = PaperFile {
            id: 4,
            hash: 17,
            document: 44,
            pattern: false,
        };
        let req = build(te::InputPeer::Empty, &c, Some(file)).unwrap();
        assert!(
            matches!(req.wallpaper,Some(te::InputWallPaper::Paper(v)) if v.id==4&&v.access_hash==17)
        );
        assert!(
            matches!(req.settings,Some(te::WallPaperSettings::Settings(v)) if v.blur&&v.rotation.is_none())
        );
    }
    #[test]
    fn server_reply_cannot_associate_uploaded_pixels_with_an_unrelated_document() {
        let mut c = change();
        c.next = Some(ChatPaper {
            source: PaperSource::Upload,
            ..Default::default()
        });
        let mut page = ThemePage::default();
        let file = PaperFile {
            id: 1,
            hash: 2,
            document: 3,
            pattern: false,
        };
        page.wall.current = Some(ChatPaper {
            source: PaperSource::File(file),
            ..Default::default()
        });
        assert!(
            saved(
                page.clone(),
                &c,
                Some(PaperFile {
                    document: 4,
                    ..file
                })
            )
            .is_err()
        );
        assert!(saved(page, &c, Some(file)).is_ok());
    }
    #[test]
    fn gradients_and_channel_emoticons_roundtrip() {
        for n in 1..=4 {
            let mut p = ChatPaper::fill(
                &[0, 0xffccaa, 0xccbbff, 0x123456][..n],
                if n == 2 { 225 } else { 0 },
            );
            if n == 3 {
                p.source = PaperSource::Channel("🌙".into())
            }
            let wall = tt::WallPaperNoFile {
                id: 0,
                default: false,
                dark: false,
                settings: Some(settings(&p)),
            }
            .into();
            assert_eq!(convert::wallpaper(&wall), Some(p))
        }
    }
}
