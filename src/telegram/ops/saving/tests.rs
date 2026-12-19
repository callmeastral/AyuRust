use super::*;

use sha2::{Digest, Sha256};
use std::{
    fs,
    sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

struct Case {
    dir: std::path::PathBuf,
    job: Download,
    bytes: Vec<u8>,
}
impl Case {
    fn new(original: Option<&[u8]>) -> Self {
        let dir =
            std::env::temp_dir().join(format!("ayurust-save-test-{:016x}", rand::random::<u64>()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("Проверка 🌿.bin");
        if let Some(data) = original {
            fs::write(&path, data).unwrap()
        }
        let bytes = (0..(BLOCK * 4 + 317) as usize)
            .map(|i| (i % 241) as u8)
            .collect::<Vec<_>>();
        let source = Source {
            chat: 101,
            id: 87,
            object: 91,
            kind: MediaKind::File,
            bytes: bytes.len() as u64,
        };
        Self {
            dir,
            job: Download::selected(source, path).unwrap(),
            bytes,
        }
    }
    fn no_parts(&self) {
        for name in fs::read_dir(&self.dir).unwrap() {
            assert_eq!(name.unwrap().path(), self.job.path());
        }
    }
}
impl Drop for Case {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.job.path());
        let _ = fs::remove_dir(&self.dir);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Behavior {
    Good,
    FailOnce,
    Refresh,
    Hold,
    Wait,
    Corrupt,
    Short,
    Replaced,
    NoHash,
}
struct Fixture<'a> {
    case: &'a Case,
    behavior: Behavior,
    opens: AtomicUsize,
    requests: Mutex<Vec<i32>>,
    progress: Mutex<Vec<u64>>,
    notified: tokio::sync::Notify,
}
impl<'a> Fixture<'a> {
    fn new(case: &'a Case, behavior: Behavior) -> Self {
        Self {
            case,
            behavior,
            opens: AtomicUsize::new(0),
            requests: Mutex::new(vec![]),
            progress: Mutex::new(vec![]),
            notified: tokio::sync::Notify::new(),
        }
    }
    fn first_chunk_once(&self) {
        assert_eq!(
            self.requests
                .lock()
                .unwrap()
                .iter()
                .filter(|i| **i == 0)
                .count(),
            1
        );
    }
}
fn rpc(name: &str, code: i32) -> anyhow::Error {
    InvocationError::Rpc(
        tt::RpcError {
            error_code: code,
            error_message: name.into(),
        }
        .into(),
    )
    .into()
}
impl Remote for Fixture<'_> {
    type Item = usize;
    async fn open(&self, _: &Source) -> Result<usize> {
        let attempt = self.opens.fetch_add(1, Ordering::Relaxed);
        if self.behavior == Behavior::Replaced && attempt > 0 {
            bail!("Вложение изменилось")
        }
        Ok(attempt)
    }
    async fn chunk(&self, attempt: &usize, index: i32) -> Result<Vec<u8>> {
        self.requests.lock().unwrap().push(index);
        if index == 1 && *attempt == 0 {
            match self.behavior {
                Behavior::FailOnce => return Err(InvocationError::Dropped("test").into()),
                Behavior::Refresh => return Err(rpc("FILE_REFERENCE_EXPIRED", 400)),
                Behavior::Wait => return Err(rpc("FLOOD_PREMIUM_WAIT_40", 420)),
                Behavior::Hold => {
                    self.notified.notify_one();
                    std::future::pending::<()>().await;
                }
                _ => (),
            }
        }
        if index == 1 {
            tokio::task::yield_now().await
        }
        let from = index as usize * BLOCK as usize;
        let to = (from + BLOCK as usize).min(self.case.bytes.len());
        let mut data = self.case.bytes[from..to].to_owned();
        if index == 2 && self.behavior == Behavior::Corrupt {
            data[1] ^= 0x20
        }
        if index == 2 && self.behavior == Behavior::Short {
            data.pop();
        }
        Ok(data)
    }
    async fn hashes(&self, _: &usize, offset: u64) -> Result<Vec<RangeHash>> {
        if self.behavior == Behavior::NoHash {
            return Ok(vec![]);
        }
        // Ranges cross both individual requests and network batch boundaries.
        let mut page = Vec::new();
        let mut at = offset as usize;
        for _ in 0..2 {
            if at >= self.case.bytes.len() {
                break;
            }
            let len = 263_827;
            let end = (at + len).min(self.case.bytes.len());
            let sha = Sha256::digest(&self.case.bytes[at..end]);
            page.push(RangeHash {
                offset: at as u64,
                bytes: len as u64,
                sha: sha.into(),
            });
            at = end;
        }
        page.reverse();
        Ok(page)
    }
    fn report(&self, done: u64, _: u64) {
        self.progress.lock().unwrap().push(done)
    }
}

#[tokio::test]
async fn sequential_publication_with_non_aligned_hashes_and_overwrite_consent() {
    for original in [None, Some(&b"original"[..])] {
        let case = Case::new(original);
        let fixture = Fixture::new(&case, Behavior::Good);
        run(&fixture, &Lanes::default(), &case.job).await.unwrap();
        assert_eq!(fs::read(case.job.path()).unwrap(), case.bytes);
        let mut requests = fixture.requests.lock().unwrap().clone();
        requests.sort_unstable();
        assert_eq!(requests, [0, 1, 2, 3, 4]);
        assert_eq!(fixture.opens.load(Ordering::Relaxed), 2);
        assert!(!case.job.pause() && !case.job.cancel());
        case.no_parts();
    }
}
#[tokio::test]
async fn broken_connection_and_expired_reference_resume_on_a_block_boundary() {
    for b in [Behavior::FailOnce, Behavior::Refresh] {
        let case = Case::new(None);
        let fixture = Fixture::new(&case, b);
        run(&fixture, &Lanes::default(), &case.job).await.unwrap();
        fixture.first_chunk_once();
        assert_eq!(fixture.opens.load(Ordering::Relaxed), 3);
        assert!(
            fixture
                .progress
                .lock()
                .unwrap()
                .windows(2)
                .all(|v| v[1] >= v[0])
        );
        assert_eq!(fs::read(case.job.path()).unwrap(), case.bytes);
        case.no_parts();
    }
}
#[tokio::test]
async fn wrong_bytes_truncation_or_replaced_source_leave_existing_file_untouched() {
    for b in [
        Behavior::Corrupt,
        Behavior::Short,
        Behavior::Replaced,
        Behavior::NoHash,
    ] {
        let case = Case::new(Some(b"keep me"));
        let fixture = Fixture::new(&case, b);
        assert!(run(&fixture, &Lanes::default(), &case.job).await.is_err());
        assert_eq!(fs::read(case.job.path()).unwrap(), b"keep me");
        case.no_parts();
    }
}

#[tokio::test]
async fn pausing_a_stalled_request_frees_the_lane_and_resuming_keeps_progress() {
    let case = Case::new(None);
    let fixture = Fixture::new(&case, Behavior::Hold);
    let lanes = Lanes::default();
    let control = async {
        fixture.notified.notified().await;
        assert_eq!(lanes.small.available_permits(), 1);
        assert!(case.job.pause());
        let both = lanes.small.acquire_many(2).await.unwrap();
        assert_eq!(case.job.phase(), Phase::Paused);
        assert!(!case.job.path().exists());
        assert_eq!(fs::read_dir(&case.dir).unwrap().count(), 1);
        assert!(case.job.resume());
        drop(both)
    };
    let (result, ()) = timeout(Duration::from_secs(6), async {
        tokio::join!(run(&fixture, &lanes, &case.job), control)
    })
    .await
    .unwrap();
    result.unwrap();
    fixture.first_chunk_once();
    assert_eq!(fs::read(case.job.path()).unwrap(), case.bytes);
    case.no_parts();
}
#[tokio::test]
async fn new_or_changed_destination_while_paused_is_never_replaced() {
    for original in [None, Some(&b"old"[..])] {
        let case = Case::new(original);
        let fixture = Fixture::new(&case, Behavior::Hold);
        let lanes = Lanes::default();
        let control = async {
            fixture.notified.notified().await;
            assert!(case.job.pause());
            fs::write(case.job.path(), b"edited during download").unwrap();
            assert!(case.job.resume());
        };
        let (result, ()) = timeout(Duration::from_secs(5), async {
            tokio::join!(run(&fixture, &lanes, &case.job), control)
        })
        .await
        .unwrap();
        assert!(result.is_err());
        assert_eq!(
            fs::read(case.job.path()).unwrap(),
            b"edited during download"
        );
        case.no_parts();
    }
}
#[tokio::test]
async fn cancellation_while_suspended_cleans_partial_file() {
    let case = Case::new(None);
    let fixture = Fixture::new(&case, Behavior::Hold);
    let lanes = Lanes::default();
    let control = async {
        fixture.notified.notified().await;
        assert!(case.job.pause());
        tokio::task::yield_now().await;
        assert!(case.job.cancel());
        assert!(!case.job.resume());
    };
    let (result, ()) = timeout(Duration::from_secs(5), async {
        tokio::join!(run(&fixture, &lanes, &case.job), control)
    })
    .await
    .unwrap();
    assert!(result.is_err());
    assert!(!case.job.path().exists());
    case.no_parts();
}
#[tokio::test]
async fn server_wait_survives_pause_resume_and_cancellation_is_immediate() {
    let case = Case::new(None);
    let fixture = Fixture::new(&case, Behavior::Wait);
    let lanes = Lanes::default();
    let control = async {
        loop {
            let phase = case.job.phase();
            if matches!(phase, Phase::Waiting { server: true, .. }) {
                break;
            }
            case.job.leave(phase).await
        }
        let original = case.job.phase();
        assert!(case.job.pause());
        assert!(case.job.resume());
        case.job.leave(Phase::Queued).await;
        assert_eq!(case.job.phase(), original);
        assert!(case.job.cancel());
    };
    let (result, ()) = timeout(Duration::from_secs(5), async {
        tokio::join!(run(&fixture, &lanes, &case.job), control)
    })
    .await
    .unwrap();
    assert!(result.is_err());
    assert_eq!(fixture.opens.load(Ordering::Relaxed), 1);
    case.no_parts();
}
#[test]
fn retry_never_guesses_about_unrelated_rpc_and_local_write_errors() {
    assert_eq!(policy(&rpc("FLOOD_WAIT_34", 420)), Retry::Delay(34));
    assert_eq!(policy(&rpc("FILE_REFERENCE_INVALID", 400)), Retry::Refresh);
    assert_eq!(policy(&rpc("INTERNAL", 500)), Retry::Reconnect);
    assert_eq!(policy(&rpc("FILE_ID_INVALID", 400)), Retry::Never);
    assert_eq!(
        policy(&std::io::Error::other("full disk").into()),
        Retry::Never
    );
}
