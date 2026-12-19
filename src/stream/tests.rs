use super::*;
use tokio::{task::spawn_blocking, time::timeout};

#[test]
fn independent_readers_obey_end_of_stream_and_negative_seek_rules() {
    let data = (0..BLOCK + 7).map(|i| (i % 251) as u8).collect::<Vec<_>>();
    let (video, _net) = fixture(&data);
    let mut a = video.cursor();
    let mut b = a.clone();
    a.seek(SeekFrom::Start(BLOCK - 5)).unwrap();
    let mut bytes = [0u8; 12];
    a.read_exact(&mut bytes).unwrap();
    assert_eq!(&bytes[..], &data[BLOCK as usize - 5..]);
    assert_eq!(a.read(&mut bytes).unwrap(), 0);
    assert!(b.seek(SeekFrom::Current(-1)).is_err());
    assert_eq!(b.position(), 0);
    b.seek(SeekFrom::End(-7)).unwrap();
    assert_eq!(b.read(&mut bytes).unwrap(), 7);
    assert_eq!(a.seek(SeekFrom::End(10)).unwrap(), BLOCK + 17);
    assert_eq!(a.read(&mut bytes).unwrap(), 0);
    assert_eq!(video.stats().bytes, data.len());
    assert!(Stream::pair(1, 0).is_err());
}

#[tokio::test]
async fn seeking_cancels_blocked_reads_and_drops_stale_packets_without_losing_cache() {
    let (video, feed) = Stream::pair(123, BLOCK * 12).unwrap();
    let mut first = video.cursor();
    let old = spawn_blocking(move || first.read(&mut [0; 16]));
    let start = feed.next(true).await.unwrap();
    assert_eq!(start.index, 0);
    assert!(video.stats().waiting);
    video.restart();
    assert!(
        timeout(Duration::from_secs(1), old)
            .await
            .unwrap()
            .unwrap()
            .is_err()
    );
    feed.provide(start, vec![8; BLOCK as usize]);
    assert_eq!(video.stats().bytes, 0);
    let mut new = video.cursor();
    let read = spawn_blocking(move || {
        new.seek(SeekFrom::Start(BLOCK * 9 + 444)).unwrap();
        let mut result = [0; 30];
        new.read_exact(&mut result).unwrap();
        result
    });
    let ask = feed.next(true).await.unwrap();
    assert_eq!(ask.index, 9);
    assert_ne!(start.generation, ask.generation);
    feed.provide(ask, vec![5; BLOCK as usize]);
    assert_eq!(read.await.unwrap(), [5; 30]);
    video.restart();
    let mut cache = video.cursor();
    cache.seek(SeekFrom::Start(BLOCK * 9 + 1)).unwrap();
    cache.read_exact(&mut [0; 5]).unwrap();
    assert_eq!(video.stats().received, BLOCK);
    drop(video);
    assert!(cache.read(&mut [0; 1]).is_err());
    assert!(feed.next(true).await.is_none());
}

#[tokio::test]
async fn concurrent_readers_coalesce_ranges_and_shutdown_releases_them() {
    let (video, feed) = Stream::pair(123, BLOCK * 8).unwrap();
    let mut a = video.cursor();
    let mut b = video.cursor();
    let first = spawn_blocking(move || a.read(&mut [0; 5]));
    let second = spawn_blocking(move || b.read(&mut [0; 5]));
    let demand = feed.next(true).await.unwrap();
    assert_eq!(demand.index, 0);
    timeout(Duration::from_secs(1), async {
        while feed.shared.lock().waiters.get(&0).copied() != Some(2) {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(feed.next(true).await.unwrap().index, 1);
    feed.provide(demand, vec![1; BLOCK as usize]);
    assert_eq!(first.await.unwrap().unwrap(), 5);
    assert_eq!(second.await.unwrap().unwrap(), 5);
    let mut c = video.cursor();
    c.seek(SeekFrom::Start(BLOCK * 7)).unwrap();
    let blocked = spawn_blocking(move || c.read(&mut [0; 7]));
    drop(video);
    assert!(blocked.await.unwrap().is_err());
}
#[tokio::test]
async fn lru_caps_memory_and_truncation_wakes_all_decoders() {
    let (video, feed) = Stream::pair(987, 100 * BLOCK).unwrap();
    let mut reader = video.cursor();
    let result = spawn_blocking(move || {
        for index in 0..44 {
            reader.seek(SeekFrom::Start(index * BLOCK)).unwrap();
            let mut bytes = [0u8; 9];
            reader.read_exact(&mut bytes).unwrap();
            assert_eq!(bytes, [index as u8; 9]);
        }
        reader.seek(SeekFrom::Start(BLOCK * 44)).unwrap();
        reader.read(&mut [0; 10])
    });
    loop {
        let demand = feed.next(true).await.unwrap();
        if demand.index == 44 {
            timeout(Duration::from_secs(1), async {
                while !feed.shared.lock().waiters.contains_key(&44) {
                    tokio::task::yield_now().await
                }
            })
            .await
            .unwrap();
            feed.provide(demand, vec![0; 5]);
            break;
        }
        feed.provide(demand, vec![demand.index as u8; BLOCK as usize]);
        assert!(video.stats().bytes <= CAPACITY * BLOCK as usize)
    }
    assert!(result.await.unwrap().is_err());
    assert_eq!(video.stats().bytes, CAPACITY * BLOCK as usize);
    assert!(video.stats().error.is_some());
}

#[tokio::test]
async fn stream_prefetch_errors_are_retried_only_on_demand_and_old_failures_are_ignored() {
    let (video, feed) = Stream::pair(111, 14 * BLOCK).unwrap();
    let mut a = video.cursor();
    let first = spawn_blocking(move || a.read(&mut [0; 3]));
    let start = feed.next(true).await.unwrap();
    feed.provide(start, vec![1; BLOCK as usize]);
    assert_eq!(first.await.unwrap().unwrap(), 3);
    let failed = feed.next(true).await.unwrap();
    let stale = feed.next(true).await.unwrap();
    assert!(!feed.reject(failed, "Transient".into()));
    assert!(video.stats().error.is_none());
    assert!(feed.shared.lock().defer.contains(&failed.index));
    let mut b = video.cursor();
    let pending = spawn_blocking(move || {
        b.seek(SeekFrom::Start(BLOCK)).unwrap();
        b.read(&mut [0; 2])
    });
    let retry = feed.next(false).await.unwrap();
    assert_eq!(retry.index, failed.index);
    feed.provide(retry, vec![2; BLOCK as usize]);
    assert_eq!(pending.await.unwrap().unwrap(), 2);
    video.restart();
    let mut c = video.cursor();
    let waiting = spawn_blocking(move || {
        c.seek(SeekFrom::Start(2 * BLOCK)).unwrap();
        c.read(&mut [0; 2])
    });
    let current = feed.next(false).await.unwrap();
    assert_eq!(current.index, stale.index);
    assert!(!feed.reject(stale, "Late".into()));
    assert!(feed.reject(current, "Gone".into()));
    assert_eq!(waiting.await.unwrap().unwrap_err().to_string(), "Gone");
    assert_eq!(video.stats().error.as_deref(), Some("Gone"));
}
