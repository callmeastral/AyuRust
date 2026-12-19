use super::*;
use std::{
    io::{Read, Seek, SeekFrom},
    sync::atomic::{AtomicUsize, Ordering::SeqCst},
};
use tokio::{
    sync::{mpsc, oneshot},
    task::spawn_blocking,
};

const WAIT: Duration = Duration::from_secs(4);
type Pending = (u32, oneshot::Sender<bool>);
struct Source {
    requests: mpsc::UnboundedSender<Pending>,
    active: AtomicUsize,
    peak: AtomicUsize,
}
struct Active<'a>(&'a Source);
impl Drop for Active<'_> {
    fn drop(&mut self) {
        self.0.active.fetch_sub(1, SeqCst);
    }
}
impl Fetch for Source {
    async fn load(&self, index: u32) -> Result<Vec<u8>> {
        let _hold = Active(self);
        let count = self.active.fetch_add(1, SeqCst) + 1;
        self.peak.fetch_max(count, SeqCst);
        let (tx, rx) = oneshot::channel();
        self.requests.send((index, tx)).unwrap();
        ensure!(rx.await?, "Offline");
        Ok(vec![index as u8; BLOCK as usize])
    }
}

fn at(session: &Stream, index: u32) -> tokio::task::JoinHandle<std::io::Result<[u8; 3]>> {
    let mut cursor = session.cursor();
    spawn_blocking(move || {
        cursor.seek(SeekFrom::Start(index as u64 * BLOCK + 77))?;
        let mut data = [0; 3];
        cursor.read_exact(&mut data)?;
        Ok(data)
    })
}
async fn ask(rx: &mut mpsc::UnboundedReceiver<Pending>) -> Pending {
    timeout(WAIT, rx.recv()).await.unwrap().unwrap()
}

#[tokio::test]
async fn streaming_reader_skips_stalled_prefetch_on_demand_and_cancels_stale_jobs() {
    let (requests, mut rx) = mpsc::unbounded_channel();
    let source = Arc::new(Source {
        requests,
        active: 0.into(),
        peak: 0.into(),
    });
    let (session, feed) = Stream::pair(123, 50 * BLOCK).unwrap();
    let service = tokio::spawn(drive(source.clone(), feed));
    let read = at(&session, 0);
    let (index, first) = ask(&mut rx).await;
    assert_eq!(index, 0);
    assert!(rx.is_empty());
    first.send(true).unwrap();
    assert_eq!(read.await.unwrap().unwrap(), [0; 3]);
    let mut speculative = [ask(&mut rx).await, ask(&mut rx).await];
    speculative.sort_by_key(|(key, _)| *key);
    assert_eq!([speculative[0].0, speculative[1].0], [1, 2]);
    let old = at(&session, 23);
    let (index, stale) = ask(&mut rx).await;
    assert_eq!(index, 23);
    assert_eq!(source.active.load(SeqCst), 3);
    for _ in 0..7 {
        session.restart();
    }
    assert!(timeout(WAIT, old).await.unwrap().unwrap().is_err());
    let fresh = at(&session, 39);
    let (index, ok) = ask(&mut rx).await;
    assert_eq!(index, 39);
    assert!(stale.is_closed() && speculative.iter().all(|(_, ch)| ch.is_closed()));
    ok.send(true).unwrap();
    assert_eq!(fresh.await.unwrap().unwrap(), [39; 3]);
    assert_eq!(session.stats().received, 2 * BLOCK);
    drop(session);
    timeout(WAIT, service).await.unwrap().unwrap();
    assert_eq!(source.active.load(SeqCst), 0);
    assert_eq!(source.peak.load(SeqCst), 3);
}
