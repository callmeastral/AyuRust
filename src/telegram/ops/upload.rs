use super::*;
use crate::video::mp4;
use std::{
    pin::Pin,
    sync::atomic::{AtomicU8, Ordering},
    task::{Context as TaskContext, Poll},
    time::Instant,
};
use tokio::io::{AsyncRead, ReadBuf};

/// Only a pending byte upload may be cancelled. Once ownership has passed
/// to send_message we must keep the request alive for its real outcome.
#[derive(Clone, Default)]
pub(in crate::telegram) struct UploadControl(Arc<AtomicU8>);
impl UploadControl {
    pub(in crate::telegram) fn cancel(&self) -> bool {
        self.0
            .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }
    fn commit(&self) -> bool {
        self.0
            .compare_exchange(0, 2, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }
}

struct Stream<'a, R> {
    inner: R,
    position: u64,
    total: u64,
    last: Instant,
    report: Option<&'a (Ticket, Mailbox)>,
}
impl<R: AsyncRead + Unpin> AsyncRead for Stream<'_, R> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut TaskContext<'_>,
        b: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let n = b.filled().len();
        let result = Pin::new(&mut self.inner).poll_read(cx, b);
        if matches!(result, Poll::Ready(Ok(()))) {
            self.position += (b.filled().len() - n) as u64;
            if let Some((ticket, ui)) = self.report
                && self.last.elapsed() > Duration::from_millis(80)
            {
                ui.emit(Event::Progress(
                    *ticket,
                    self.position.saturating_sub(1),
                    self.total,
                ));
                self.last = Instant::now();
            }
        }
        result
    }
}
type Reader = Box<dyn AsyncRead + Unpin + Send>;

fn png(picture: &eframe::egui::ColorImage) -> Result<Vec<u8>> {
    use image::ImageEncoder;
    let (w, h) = (picture.width(), picture.height());
    ensure!(
        w > 0 && h > 0 && w.saturating_mul(h) <= 32_000_000 && w <= 12288 && h <= 12288,
        "Слишком большое изображение"
    );
    let raw: Vec<u8> = picture
        .pixels()
        .iter()
        .flat_map(|p| p.to_srgba_unmultiplied())
        .collect();
    let mut bytes = Vec::new();
    image::codecs::png::PngEncoder::new(&mut bytes).write_image(
        &raw,
        w as u32,
        h as u32,
        image::ExtendedColorType::Rgba8,
    )?;
    Ok(bytes)
}

pub(super) struct Ready {
    pub file: te::InputFile,
    pub movie: Option<(mp4::Details, Option<te::InputFile>)>,
}
struct Source {
    reader: Reader,
    size: u64,
    name: String,
    movie: Option<(mp4::Details, Option<Vec<u8>>)>,
}

async fn prepare(input: &Upload, media: bool) -> Result<Source> {
    let mut movie = None;
    let (reader, size): (Reader, u64) = if media && input.is_movie() {
        let path = input.name.clone();
        let (file, length, details, thumb) = tokio::task::spawn_blocking(move || -> Result<_> {
            let local = mp4::open(&path)?;
            let thumb = local.poster.and_then(|img| mp4::thumbnail(img).ok());
            Ok((local.file, local.length, local.details, thumb))
        })
        .await?
        .context("Не удалось прочитать MP4. Проверьте видео или выберите «Как файлы»")?;
        movie = Some((details, thumb));
        (Box::new(tokio::fs::File::from_std(file)), length)
    } else if input.adjustment.is_some() {
        let owned = input.clone();
        let bytes =
            tokio::task::spawn_blocking(move || crate::photo::encode(&owned, media)).await??;
        let len = bytes.len() as u64;
        (Box::new(std::io::Cursor::new(bytes)), len)
    } else if let Some(image) = input.paste.clone() {
        let bytes = tokio::task::spawn_blocking(move || png(&image)).await??;
        let len = bytes.len() as u64;
        (Box::new(std::io::Cursor::new(bytes)), len)
    } else {
        let f = tokio::fs::File::open(&input.name)
            .await
            .context("Не удалось открыть вложение")?;
        let metadata = f.metadata().await?;
        ensure!(metadata.is_file(), "Выберите файл");
        (Box::new(f), metadata.len())
    };
    ensure!(
        (1..=2_000_000_000).contains(&size),
        "Поддерживаются непустые файлы до 2 ГБ"
    );
    Ok(Source {
        reader,
        size,
        name: if media && input.adjustment.is_some() {
            "picture.jpg".into()
        } else {
            input.label()
        },
        movie,
    })
}

// Only the file currently being transferred needs an encoded image.
// Disk documents and movies use bounded readers. For future image slots we
// keep references to the originals instead of every compressed byte vector.
enum Slot<'a> {
    File(Source),
    Picture(&'a Upload),
}
struct Batch<'a> {
    items: std::collections::VecDeque<Slot<'a>>,
    known: u64,
    pending: usize,
    media: bool,
}
impl<'a> Batch<'a> {
    async fn check(inputs: &'a [Upload], media: bool) -> Result<Self> {
        let mut batch = Self {
            items: std::collections::VecDeque::with_capacity(inputs.len()),
            known: 0,
            pending: 0,
            media,
        };
        for (i, input) in inputs.iter().enumerate() {
            if i > 0 && (input.adjustment.is_some() || input.paste.is_some()) {
                if input.paste.is_none() {
                    let owned = input.clone();
                    tokio::task::spawn_blocking(move || crate::photo::verify(&owned)).await??;
                }
                if let Some(image) = &input.paste {
                    ensure!(
                        image.width() > 0
                            && image.height() > 0
                            && image.width() <= 12288
                            && image.height() <= 12288
                            && image.pixels().len() <= 32_000_000,
                        "Слишком большое изображение"
                    );
                }
                batch.pending += 1;
                batch.items.push_back(Slot::Picture(input));
            } else {
                let src = prepare(input, media).await?;
                batch.known += src.size
                    + src
                        .movie
                        .as_ref()
                        .and_then(|(_, thumb)| thumb.as_ref())
                        .map_or(0, |v| v.len() as u64);
                batch.items.push_back(Slot::File(src));
            }
        }
        Ok(batch)
    }
    fn total(&self) -> u64 {
        if self.pending == 0 { self.known } else { 0 }
    }
    async fn next(&mut self) -> Result<Option<Source>> {
        Ok(match self.items.pop_front() {
            None => None,
            Some(Slot::File(src)) => Some(src),
            Some(Slot::Picture(input)) => {
                let src = prepare(input, self.media).await?;
                self.known += src.size;
                self.pending -= 1;
                Some(src)
            }
        })
    }
}

fn round_media(
    note: &crate::video::round::Note,
    file: te::InputFile,
    thumb: te::InputFile,
) -> tt::InputMediaUploadedDocument {
    let side = crate::video::round::SIDE as i32;
    let attr = tt::DocumentAttributeVideo {
        round_message: true,
        supports_streaming: note.streaming,
        nosound: !note.sound,
        duration: f64::from(note.duration) / 1000.,
        w: side,
        h: side,
        preload_prefix_size: None,
        video_start_ts: None,
        video_codec: Some("h264".into()),
    };
    tt::InputMediaUploadedDocument {
        nosound_video: !note.sound,
        force_file: false,
        spoiler: false,
        file,
        thumb: Some(thumb),
        mime_type: "video/mp4".into(),
        attributes: vec![attr.into()],
        stickers: None,
        video_cover: None,
        video_timestamp: None,
        ttl_seconds: None,
    }
}
impl Service {
    pub(super) async fn send_round(
        &self,
        chat: ChatId,
        note: Arc<crate::video::round::Note>,
        reply: ReplyTarget,
        silent: bool,
        nonce: i64,
    ) -> Result<Reply> {
        ensure!(note.valid() && nonce != 0, "Проверьте видеосообщение");
        let image = note.cover.clone();
        let cover = tokio::task::spawn_blocking(move || mp4::thumbnail((*image).clone())).await??;
        let bytes = note.data.as_ref();
        let total = (bytes.len() + cover.len()) as u64;
        let report = |done| {
            if let Some((id, ui)) = &self.progress {
                ui.emit(Event::Progress(*id, done, total));
            }
        };
        report(0);
        let mut stream = Stream {
            inner: bytes,
            position: 0,
            total,
            last: Instant::now(),
            report: self.progress.as_ref(),
        };
        let file = self
            .client
            .upload_stream(&mut stream, bytes.len(), "video.mp4".into())
            .await
            .context("Не удалось передать видеосообщение")?;
        ensure!(
            stream.position == bytes.len() as u64,
            "Запись передана не полностью"
        );
        report(stream.position);
        let mut data = cover.as_slice();
        let thumb = self
            .client
            .upload_stream(&mut data, cover.len(), "preview.jpg".into())
            .await
            .context("Не удалось передать обложку видеосообщения")?;
        ensure!(data.is_empty(), "Обложка передана не полностью");
        ensure!(
            self.transfer.as_ref().is_none_or(UploadControl::commit),
            "Отправка отменена"
        );
        report(total);
        let media = round_media(&note, file.raw, thumb.raw);
        self.post_media_id(chat, media.into(), String::new(), silent, reply, nonce)
            .await
    }
    pub(super) async fn uploads(&self, inputs: &[Upload], media: bool) -> Result<Vec<Ready>> {
        if inputs.is_empty() {
            return Ok(Vec::new());
        }
        let mut batch = Batch::check(inputs, media).await?;
        let mut finished = 0;
        let mut uploaded = Vec::with_capacity(inputs.len());
        let report = |done, total| {
            if let Some((id, ui)) = &self.progress {
                ui.emit(Event::Progress(*id, done, total));
            }
        };
        report(0, batch.total());
        while let Some(Source {
            reader: inner,
            size,
            name,
            movie,
        }) = batch.next().await?
        {
            let total = batch.total();
            let mut stream = Stream {
                inner,
                total,
                last: Instant::now(),
                position: finished,
                report: self.progress.as_ref(),
            };
            let f = self
                .client
                .upload_stream(&mut stream, size as usize, name)
                .await
                .context("Не удалось передать файл")?;
            ensure!(
                stream.position == finished + size,
                "Размер вложения изменился при отправке"
            );
            finished += size;
            report(finished, total);
            let movie = if let Some((details, poster)) = movie {
                let thumb = if let Some(bytes) = poster {
                    let n = bytes.len();
                    let mut data = std::io::Cursor::new(bytes);
                    let thumb = self
                        .client
                        .upload_stream(&mut data, n, "preview.jpg".into())
                        .await
                        .context("Не удалось передать обложку видео")?;
                    finished += n as u64;
                    report(finished, total);
                    Some(thumb.raw)
                } else {
                    None
                };
                Some((details, thumb))
            } else {
                None
            };
            uploaded.push(Ready { file: f.raw, movie });
        }
        ensure!(
            self.transfer.as_ref().is_none_or(UploadControl::commit),
            "Отправка отменена"
        );
        Ok(uploaded)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn video_note_serializes_as_its_own_document_with_cover_and_native_duration() -> Result<()> {
        use grammers_client::tl::{Deserializable, Serializable};
        let mut note = crate::video::round::Note::demo()?;
        let uploaded = |id| {
            tt::InputFile {
                id,
                parts: 1,
                name: "round".into(),
                md5_checksum: String::new(),
            }
            .into()
        };
        for sound in [true, false] {
            note.duration = 1799;
            note.sound = sound;
            let raw: te::InputMedia = round_media(&note, uploaded(1), uploaded(2)).into();
            let te::InputMedia::UploadedDocument(doc) =
                te::InputMedia::from_bytes(&raw.to_bytes()).unwrap()
            else {
                panic!()
            };
            assert_eq!(doc.mime_type, "video/mp4");
            assert!(!doc.spoiler && !doc.force_file && doc.thumb.is_some());
            assert_eq!(doc.nosound_video, !sound);
            let [te::DocumentAttribute::Video(video)] = doc.attributes.as_slice() else {
                panic!()
            };
            assert!(video.round_message && video.supports_streaming);
            assert_eq!(video.nosound, !sound);
            assert_eq!((video.w, video.h, video.duration), (512, 512, 1.799));
        }
        Ok(())
    }
    #[tokio::test]
    async fn large_album_encodes_one_photo_at_a_time_and_reports_actual_bytes() -> Result<()> {
        use tokio::io::AsyncReadExt;
        let mut files = Vec::new();
        for i in 0..10 {
            let image = eframe::egui::ColorImage::new(
                [8, 5],
                vec![eframe::egui::Color32::from_rgb(i, 128, 33); 40],
            );
            let mut input = Upload::clipboard(Arc::new(image));
            let (mut edit, _) = crate::photo::open(&input)?;
            edit.plan.rotate();
            input.set_edit(edit);
            files.push(input);
        }
        let mut batch = Batch::check(&files, false).await?;
        assert_eq!(batch.pending, 9);
        assert_eq!(
            batch
                .items
                .iter()
                .filter(|s| matches!(s, Slot::File(_)))
                .count(),
            1
        );
        let mut sent = 0;
        for i in 0..10 {
            assert_eq!(batch.total(), 0);
            let mut src = batch.next().await?.unwrap();
            let mut buf = Vec::new();
            src.reader.read_to_end(&mut buf).await?;
            assert_eq!(buf.len() as u64, src.size);
            let decoded = image::load_from_memory(&buf)?.into_rgba8();
            assert_eq!(decoded.dimensions(), (5, 8));
            assert_eq!(decoded.get_pixel(0, 0)[0], i);
            assert!(src.name.ends_with("-edit.png"));
            sent += src.size;
        }
        assert_eq!(batch.total(), sent);
        assert!(batch.next().await?.is_none());
        let mut media = prepare(&files[0], true).await?;
        assert!(media.name.ends_with(".jpg"));
        let mut magic = [0; 2];
        media.reader.read_exact(&mut magic).await?;
        assert_eq!(magic, [0xff, 0xd8]);
        files.push(Upload::disk(
            std::env::temp_dir().join(format!("missing-{}.mp4", rand::random::<u64>())),
        ));
        assert!(Batch::check(&files, true).await.is_err());
        Ok(())
    }

    #[test]
    fn cancellation_is_exclusive_with_confirmation() {
        let t = UploadControl::default();
        assert!(t.cancel());
        assert!(!t.commit());
        let t = UploadControl::default();
        assert!(t.commit());
        assert!(!t.cancel());
        for _ in 0..64 {
            let t = UploadControl::default();
            let b = t.clone();
            let cancel = std::thread::spawn(move || b.cancel());
            assert_ne!(t.commit(), cancel.join().unwrap());
        }
    }
    #[test]
    fn clipboard_png_preserves_alpha() -> Result<()> {
        let src = eframe::egui::ColorImage::from_rgba_unmultiplied(
            [2, 1],
            &[17, 99, 54, 255, 255, 0, 0, 128],
        );
        let data = png(&src)?;
        let out = image::load_from_memory(&data)?.into_rgba8();
        assert_eq!(out.get_pixel(0, 0).0, [17, 99, 54, 255]);
        assert_eq!(out.get_pixel(1, 0).0, [255, 0, 0, 128]);
        Ok(())
    }
}
