use super::saving::{Retry, policy};
use super::*;
pub(crate) mod sample;
use crate::stream::{BLOCK, Demand, Feeder, Stream};
use grammers_client::media::{Downloadable, Media as Attachment};
use std::time::Instant;
use tokio::{sync::Mutex, task::JoinSet, time::timeout};

pub(super) fn can_stream(m: &Message, item: &Attachment) -> bool {
    cfg!(windows)
        && m.media.kind == MediaKind::Video
        && m.media.object_id != 0
        && (2 * 1024 * 1024..=8u64 * 1024 * 1024 * 1024).contains(&(m.media.size as u64))
        && !m.media.expiring
        && m.expires.is_none()
        && matches!(item,Attachment::Document(doc) if matches!(doc.mime_type(),Some("video/mp4"|"video/quicktime"|"video/x-m4v")))
        && item.to_raw_input_location().is_some()
        && item.size() == Some(m.media.size)
}

#[derive(Clone)]
struct MediaRef {
    revision: u64,
    media: Arc<Attachment>,
}
struct Video {
    service: Service,
    chat: ChatId,
    id: MsgId,
    document: i64,
    size: usize,
    item: Mutex<MediaRef>,
    wait: Mutex<Option<Instant>>,
}

impl Video {
    async fn refresh(&self, observed: u64) -> Result<()> {
        let mut current = self.item.lock().await;
        if observed != current.revision {
            return Ok(());
        }
        let msg = self.service.one(self.chat, self.id).await?;
        let m = convert::message(&msg);
        let item = msg.media().context("Видео недоступно")?;
        ensure!(
            can_stream(&m, &item)
                && self.document == m.media.object_id
                && self.size == m.media.size,
            "Вложение изменилось. Откройте видео заново"
        );
        *current = MediaRef {
            revision: observed + 1,
            media: Arc::new(item),
        };
        Ok(())
    }
}
trait Fetch: Send + Sync + 'static {
    fn load(&self, index: u32) -> impl std::future::Future<Output = Result<Vec<u8>>> + Send;
}
impl Fetch for Video {
    async fn load(&self, index: u32) -> Result<Vec<u8>> {
        let mut refreshed = false;
        let mut failures = 0;
        loop {
            let delay = *self.wait.lock().await;
            if let Some(until) = delay
                && until > Instant::now()
            {
                tokio::time::sleep_until(until.into()).await
            }
            let item = self.item.lock().await.clone();
            let mut iter = self
                .service
                .client
                .iter_download(item.media.as_ref())
                .chunk_size(BLOCK as i32)
                .skip_chunks(index as i32);
            let err = match timeout(Duration::from_secs(15), iter.next()).await {
                Ok(Ok(bytes)) => return bytes.context("Недоступная часть видео"),
                Ok(Err(err)) => anyhow::Error::from(err),
                Err(limit) => anyhow::Error::from(limit),
            };
            match policy(&err) {
                Retry::Refresh if !refreshed => {
                    self.refresh(item.revision).await?;
                    refreshed = true;
                }
                Retry::Reconnect if failures < 2 => {
                    tokio::time::sleep(Duration::from_millis(if failures == 0 {
                        350
                    } else {
                        1200
                    }))
                    .await;
                    failures += 1;
                }
                Retry::Delay(secs) => {
                    ensure!(secs <= 60, "Telegram просит повторить через {secs} с");
                    let until = Instant::now() + Duration::from_secs(secs as u64);
                    let mut wait = self.wait.lock().await;
                    *wait = Some(wait.map_or(until, |v| v.max(until)));
                }
                _ => return Err(err),
            }
        }
    }
}

async fn drive<T: Fetch>(source: Arc<T>, feed: Feeder) {
    let mut generation = feed.current();
    let mut jobs = JoinSet::<(Demand, Result<Vec<u8>>)>::new();
    let mut limit = 1;
    loop {
        // Reserve the final slot for an actual decoder request. A seek by
        // one track must not wait behind three speculative reads by another.
        let allow_ahead = jobs.len() < 2;
        tokio::select! {
            biased;
            _=feed.changed(generation)=>{
                jobs.shutdown().await;
                generation=feed.current();
            }
            Some(result)=jobs.join_next(),if !jobs.is_empty()=>{
                let Ok((demand,part))=result else{feed.fail("Чтение видео прервалось".into());break};
                if demand.generation!=feed.current(){continue}
                match part{
                    Ok(data)=>{
                        feed.provide(demand,data);
                        limit=3;
                    }
                    Err(err)=>{
                        if feed.reject(demand,crate::telegram::describe_error(&err)){break}
                    }
                }
            }
            next=feed.next(allow_ahead),if jobs.len()<limit=>{
                let Some(demand)=next else{break};
                if demand.generation!=generation{
                    jobs.shutdown().await;
                    generation=demand.generation;
                }
                let source=source.clone();
                jobs.spawn(async move{
                    let result=match timeout(Duration::from_secs(70),source.load(demand.index)).await{
                        Ok(r)=>r,
                        Err(_)=>Err(anyhow::anyhow!("Нет ответа. Откройте видео ещё раз")),
                    };
                    (demand,result)
                });
            }
        }
    }
}

impl Service {
    pub(super) fn stream_movie(&self, m: Message, item: Attachment) -> Result<Reply> {
        ensure!(
            can_stream(&m, &item),
            "Видео недоступно для потокового просмотра"
        );
        let (stream, feed) = Stream::pair(m.media.object_id, m.media.size as u64)?;
        let source = Arc::new(Video {
            service: self.clone(),
            chat: m.chat,
            id: m.id,
            document: m.media.object_id,
            size: m.media.size,
            item: Mutex::new(MediaRef {
                revision: 0,
                media: Arc::new(item),
            }),
            wait: Mutex::new(None),
        });
        tokio::spawn(drive(source, feed));
        Ok(Reply::Stream(stream))
    }
}

#[cfg(test)]
mod tests;
