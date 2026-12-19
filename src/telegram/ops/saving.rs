//! User-initiated saves use bounded batches independent of media playback.
//! A network retry re-resolves the message and resumes at the first missing
//! block. A partial file is never opened by the UI or treated as complete.
use super::*;
use crate::telegram::download::{Download, Phase, Source};
use grammers_client::{
    InvocationError,
    media::{Downloadable, Media as Attachment},
};
use std::time::Instant;
use tokio::{sync::Semaphore, time::timeout};
pub(crate) mod bench;
mod part;
mod proof;
use part::Part;
use proof::{Proof, RangeHash};
#[cfg(test)]
mod tests;

const BLOCK: u64 = 512 * 1024;
const LARGE: u64 = 20 * 1024 * 1024;

pub(super) struct Lanes {
    small: Semaphore,
    large: Semaphore,
}
impl Default for Lanes {
    fn default() -> Self {
        Self {
            small: Semaphore::new(2),
            large: Semaphore::new(1),
        }
    }
}
impl Lanes {
    fn queue(&self, bytes: u64) -> &Semaphore {
        if bytes < LARGE {
            &self.small
        } else {
            &self.large
        }
    }
}

trait Remote {
    type Item;
    async fn open(&self, source: &Source) -> Result<Self::Item>;
    async fn chunk(&self, item: &Self::Item, index: i32) -> Result<Vec<u8>>;
    async fn hashes(&self, item: &Self::Item, offset: u64) -> Result<Vec<RangeHash>>;
    fn report(&self, done: u64, total: u64);
}
impl Remote for Service {
    type Item = Attachment;
    async fn open(&self, source: &Source) -> Result<Self::Item> {
        let peer = self.peer(source.chat).await?;
        let (peer, msg) = tokio::try_join!(
            async { Ok::<_, anyhow::Error>(self.client.resolve_peer(peer).await?) },
            self.one(source.chat, source.id)
        )?;
        source.validate(&convert::message(&msg), convert::peer(&peer).protected)?;
        let item = msg.media().context("Вложение удалено")?;
        ensure!(item.to_raw_input_location().is_some(), "Нет адреса файла");
        Ok(item)
    }
    async fn chunk(&self, item: &Attachment, index: i32) -> Result<Vec<u8>> {
        self.client
            .iter_download(item)
            .chunk_size(BLOCK as i32)
            .skip_chunks(index)
            .next()
            .await?
            .context("Вложение недоступно")
    }
    async fn hashes(&self, item: &Attachment, offset: u64) -> Result<Vec<RangeHash>> {
        let req = tf::upload::GetFileHashes {
            location: item.to_raw_input_location().context("Нет адреса файла")?,
            offset: i64::try_from(offset)?,
        };
        let reply = if let Some(dc) = item.dc_id() {
            self.client.invoke_in_dc(dc, &req).await?
        } else {
            self.client.invoke(&req).await?
        };
        reply
            .into_iter()
            .map(|te::FileHash::Hash(h)| {
                Ok(RangeHash {
                    offset: u64::try_from(h.offset)?,
                    bytes: u64::try_from(h.limit)?,
                    sha: h
                        .hash
                        .try_into()
                        .ok()
                        .context("Некорректная контрольная сумма")?,
                })
            })
            .collect()
    }
    fn report(&self, done: u64, total: u64) {
        if let Some((ticket, ui)) = &self.progress {
            ui.emit(Event::Progress(*ticket, done, total));
        }
    }
}
impl Service {
    pub(super) async fn save(&self, task: Download) -> Result<Reply> {
        run(self, &self.downloads, &task).await?;
        Ok(Reply::Saved(task.path().to_owned()))
    }
}

#[derive(Debug, PartialEq)]
pub(super) enum Retry {
    Reconnect,
    Refresh,
    Delay(u32),
    Never,
}
pub(super) fn policy(error: &anyhow::Error) -> Retry {
    if error.is::<tokio::time::error::Elapsed>() {
        return Retry::Reconnect;
    }
    match error.downcast_ref::<InvocationError>() {
        Some(
            InvocationError::Io(_) | InvocationError::Dropped(_) | InvocationError::Transport(_),
        ) => Retry::Reconnect,
        Some(InvocationError::Rpc(rpc)) => match rpc.name.as_str() {
            "FLOOD_WAIT" | "FLOOD_PREMIUM_WAIT" => Retry::Delay(rpc.value.unwrap_or(60).max(1)),
            "FILE_REFERENCE_EXPIRED" | "FILE_REFERENCE_INVALID" | "FILEREF_UPGRADE_NEEDED" => {
                Retry::Refresh
            }
            _ if rpc.code >= 500 => Retry::Reconnect,
            _ => Retry::Never,
        },
        _ => Retry::Never,
    }
}

#[derive(Default)]
struct Saved {
    part: Option<Part>,
    proof: Proof,
}
impl Saved {
    async fn write(&mut self, task: &Download, data: Vec<Vec<u8>>, proof: Proof) -> Result<()> {
        let previous = self.part.take();
        let task = task.clone();
        let mut at = self.proof.read;
        self.part = Some(
            tokio::task::spawn_blocking(move || {
                let mut p = match previous {
                    Some(p) => p,
                    None => Part::start(&task)?,
                };
                for block in data {
                    p.append(at, &block)?;
                    at += block.len() as u64;
                }
                Ok::<_, anyhow::Error>(p)
            })
            .await??,
        );
        self.proof = proof;
        Ok(())
    }
}

async fn batch<R: Remote>(
    remote: &R,
    item: &R::Item,
    total: u64,
    mut proof: Proof,
) -> Result<(Vec<Vec<u8>>, Proof)> {
    let left = total - proof.read;
    let index = i32::try_from(proof.read / BLOCK)?;
    // The first call establishes the connection to the file DC. Subsequent
    // independent ranges can overlap without retaining an unbounded reorder queue.
    let count = if index == 0 {
        1
    } else {
        left.div_ceil(BLOCK).min(3)
    };
    let fetch = |n: i32| async move {
        if n as u64 >= count {
            return Ok(None);
        }
        let bytes = remote.chunk(item, index + n).await?;
        ensure!(
            bytes.len() as u64 == BLOCK.min(left - BLOCK * n as u64),
            "Telegram вернул неполный блок"
        );
        Ok::<_, anyhow::Error>(Some(bytes))
    };
    let (a, b, c) = tokio::try_join!(fetch(0), fetch(1), fetch(2))?;
    let data: Vec<_> = [a, b, c].into_iter().flatten().collect();
    for bytes in &data {
        proof.check(remote, item, total, bytes).await?;
    }
    Ok((data, proof))
}

async fn read_network<T>(
    task: &Download,
    work: impl std::future::Future<Output = Result<T>>,
) -> Result<Option<T>> {
    if task.phase() != Phase::Running {
        return Ok(None);
    }
    tokio::select! {
        biased;
        _=task.leave(Phase::Running)=>Ok(None),
        result=timeout(Duration::from_secs(60),work)=>Ok(Some(result??))
    }
}

async fn active<R: Remote>(remote: &R, task: &Download, saved: &mut Saved) -> Result<()> {
    let total = task.source().bytes;
    let Some(item) = read_network(task, remote.open(task.source())).await? else {
        return Ok(());
    };
    let mut reported = Instant::now();
    while saved.proof.read < total {
        let Some((bytes, proof)) =
            read_network(task, batch(remote, &item, total, saved.proof.clone())).await?
        else {
            return Ok(());
        };
        if task.phase() != Phase::Running {
            return Ok(());
        }
        saved.write(task, bytes, proof).await?;
        if saved.proof.read == total || reported.elapsed() >= Duration::from_millis(90) {
            remote.report(saved.proof.read, total);
            reported = Instant::now()
        }
    }
    ensure!(
        saved.proof.complete(total),
        "Не удалось проверить все части файла"
    );
    // Never publish an object removed or replaced during a long download.
    read_network(task, remote.open(task.source())).await?;
    Ok(())
}

async fn run<R: Remote>(remote: &R, lanes: &Lanes, task: &Download) -> Result<()> {
    let total = task.source().bytes;
    ensure!(
        !task.simulated() && total > 0 && total <= 8 * 1024 * 1024 * 1024,
        "Некорректный размер файла"
    );
    let mut saved = Saved::default();
    let mut hold = None;
    let mut failures: usize = 0;
    loop {
        let phase = task.phase();
        if phase == Phase::Cancelled {
            bail!("Загрузка отменена")
        }
        remote.report(saved.proof.read, total);
        match phase {
            Phase::Paused | Phase::Interrupted => {
                task.leave(phase).await;
                failures = 0;
                continue;
            }
            Phase::Waiting { until, .. } => {
                tokio::select! {
                    _=task.leave(phase)=>{},
                    _=tokio::time::sleep_until(until.into())=>{task.transition(phase,Phase::Queued);}
                }
                continue;
            }
            Phase::Queued => (),
            _ => bail!("Загрузка уже выполняется"),
        }
        if let Some(until) = hold
            && until > Instant::now()
        {
            task.transition(
                Phase::Queued,
                Phase::Waiting {
                    until,
                    server: true,
                },
            );
            continue;
        }
        let permit = tokio::select! {
            biased;
            _=task.leave(Phase::Queued)=>continue,
            result=lanes.queue(total).acquire()=>result?,
        };
        if !task.transition(Phase::Queued, Phase::Running) {
            continue;
        }
        let start = saved.proof.read;
        remote.report(start, total);
        let outcome = active(remote, task, &mut saved).await;
        drop(permit);
        if saved.proof.read > start {
            failures = 0
        }
        if let Err(error) = outcome {
            let request = policy(&error);
            let next = match request {
                Retry::Delay(secs) => {
                    let until = Instant::now()
                        .checked_add(Duration::from_secs(secs as u64))
                        .context("Не удалось рассчитать время ожидания")?;
                    hold = Some(until);
                    Phase::Waiting {
                        until,
                        server: true,
                    }
                }
                Retry::Reconnect | Retry::Refresh => {
                    let delay = [1, 3, 8].get(failures).copied();
                    failures += 1;
                    if request == Retry::Refresh && failures == 1 {
                        Phase::Queued
                    } else if let Some(seconds) = delay {
                        Phase::Waiting {
                            until: Instant::now() + Duration::from_secs(seconds),
                            server: false,
                        }
                    } else {
                        Phase::Interrupted
                    }
                }
                Retry::Never => return Err(error),
            };
            task.transition(Phase::Running, next);
            continue;
        }
        if !task.transition(Phase::Running, Phase::Finalizing) {
            continue;
        }
        ensure!(
            saved.proof.complete(total),
            "Не удалось проверить все части файла"
        );
        remote.report(total, total);
        let part = saved.part.take().context("Нет файла для сохранения")?;
        let job = task.clone();
        return tokio::task::spawn_blocking(move || part.commit(&job)).await?;
    }
}
