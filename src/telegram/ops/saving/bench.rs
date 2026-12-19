//! Opt-in isolated replay. Exercises the real scheduler, hash checker, file
//! writer and publication with synthetic bytes and zero Telegram requests.
use super::*;
use sha2::{Digest, Sha256};
use std::{sync::mpsc, thread};
pub(crate) const TOTAL: u64 = 72 * 1024 * 1024;
pub(crate) enum Sample {
    Start(Download),
    Progress(u64),
    End { ok: bool, millis: u64 },
}

struct Local {
    tx: mpsc::Sender<Sample>,
    block: Vec<u8>,
    sha: [u8; 32],
}
impl Remote for Local {
    type Item = ();
    async fn open(&self, _: &Source) -> Result<()> {
        Ok(())
    }
    async fn chunk(&self, _: &(), index: i32) -> Result<Vec<u8>> {
        ensure!(
            index >= 0 && u64::from(index as u32) < TOTAL / BLOCK,
            "Неверный номер части"
        );
        tokio::time::sleep(Duration::from_millis(140)).await;
        Ok(self.block.clone())
    }
    async fn hashes(&self, _: &(), offset: u64) -> Result<Vec<RangeHash>> {
        Ok((offset..TOTAL)
            .step_by(BLOCK as usize)
            .take(10)
            .map(|offset| RangeHash {
                offset,
                bytes: BLOCK,
                sha: self.sha,
            })
            .collect())
    }
    fn report(&self, done: u64, _: u64) {
        let _ = self.tx.send(Sample::Progress(done));
    }
}
fn replay(tx: &mpsc::Sender<Sample>) -> Result<()> {
    let dir = std::env::temp_dir().join(format!("ayurust-bench-{:032x}", rand::random::<u128>()));
    std::fs::create_dir(&dir)?;
    let path = dir.join("sample.bin");
    let run_once = || -> Result<()> {
        let task = Download::selected(
            Source {
                chat: 101,
                id: 991,
                object: 1,
                kind: MediaKind::File,
                bytes: TOTAL,
            },
            path.clone(),
        )?;
        let block = (0..BLOCK).map(|i| (i % 239) as u8).collect::<Vec<_>>();
        let remote = Local {
            tx: tx.clone(),
            sha: Sha256::digest(&block).into(),
            block,
        };
        tx.send(Sample::Start(task.clone()))
            .map_err(|_| anyhow::anyhow!("Тест завершён"))?;
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()?;
        rt.block_on(run(&remote, &Lanes::default(), &task))?;
        ensure!(std::fs::metadata(&path)?.len() == TOTAL, "Неполная запись");
        Ok(())
    };
    let result = run_once();
    let cleanup = if result.is_ok() {
        std::fs::remove_file(&path)
    } else {
        Ok(())
    };
    let folder = std::fs::remove_dir(dir);
    result?;
    cleanup?;
    folder?;
    Ok(())
}
pub(crate) struct Bench {
    pub events: mpsc::Receiver<Sample>,
    handle: Option<thread::JoinHandle<()>>,
    pub ticket: Option<Ticket>,
    pub task: Option<Download>,
}
impl Bench {
    pub(crate) fn start() -> Self {
        let (tx, events) = mpsc::channel();
        let handle = thread::Builder::new()
            .name("save-benchmark".into())
            .spawn(move || {
                let start = Instant::now();
                let ok = replay(&tx).is_ok();
                let _ = tx.send(Sample::End {
                    ok,
                    millis: start.elapsed().as_millis() as u64,
                });
            })
            .ok();
        Self {
            events,
            handle,
            ticket: None,
            task: None,
        }
    }
}
impl Drop for Bench {
    fn drop(&mut self) {
        if let Some(task) = self.task.take() {
            task.cancel();
        }
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}
