//! Seekable, memory-only media. The player owns the session, decoder workers
//! have independent cursors and a single network task feeds the shared cache.
//! No network or blocking read runs on the UI or audio callback thread.
use std::{
    collections::{HashMap, HashSet, VecDeque},
    io::{self, Read, Seek, SeekFrom},
    sync::{Arc, Condvar, Mutex, MutexGuard},
    time::{Duration, Instant},
};
use tokio::sync::{Notify, watch};
use zeroize::Zeroizing;

mod mp4;
pub(crate) const BLOCK: u64 = 512 * 1024;
const CAPACITY: usize = 32;
const LOOK_AHEAD: u32 = 3;
const MAX_WAITERS: usize = 12;
type Bytes = Arc<Zeroizing<Vec<u8>>>;

#[derive(Default)]
struct Cache {
    blocks: HashMap<u32, Bytes>,
    recent: VecDeque<u32>,
    bytes: usize,
    received: u64,
}
impl Cache {
    fn visit(&mut self, key: u32) -> Option<Bytes> {
        let data = self.blocks.get(&key)?.clone();
        if self.recent.back() != Some(&key) {
            self.recent.retain(|v| *v != key);
            self.recent.push_back(key);
        }
        Some(data)
    }
    fn insert(&mut self, key: u32, bytes: Bytes, waiting: &HashMap<u32, usize>) {
        if self.blocks.contains_key(&key) {
            return;
        }
        while self.blocks.len() >= CAPACITY {
            let Some(i) = self.recent.iter().position(|v| !waiting.contains_key(v)) else {
                return;
            };
            if let Some(old) = self.recent.remove(i).and_then(|v| self.blocks.remove(&v)) {
                self.bytes -= old.len();
            }
        }
        self.received += bytes.len() as u64;
        self.bytes += bytes.len();
        self.blocks.insert(key, bytes);
        self.recent.push_back(key);
    }
}
#[derive(Default)]
struct State {
    generation: u64,
    closed: bool,
    error: Option<String>,
    cache: Cache,
    required: VecDeque<u32>,
    ahead: VecDeque<u32>,
    inflight: HashSet<u32>,
    defer: HashSet<u32>,
    waiters: HashMap<u32, usize>,
}
impl State {
    fn schedule(&mut self, index: u32, blocks: u32) {
        if !self.cache.blocks.contains_key(&index)
            && !self.inflight.contains(&index)
            && !self.required.contains(&index)
        {
            self.ahead.retain(|v| *v != index);
            self.required.push_back(index);
        }
        for next in index + 1..(index + 1 + LOOK_AHEAD).min(blocks) {
            if !self.cache.blocks.contains_key(&next)
                && !self.inflight.contains(&next)
                && !self.defer.contains(&next)
                && !self.required.contains(&next)
                && !self.ahead.contains(&next)
            {
                self.ahead.push_back(next);
            }
        }
        while self.ahead.len() > LOOK_AHEAD as usize * 2 {
            self.ahead.pop_front();
        }
    }
    fn invalid(&self, generation: u64) -> io::Result<()> {
        if self.closed || self.generation != generation {
            return Err(io::Error::other("Просмотр завершён"));
        }
        if let Some(msg) = self.error.as_ref() {
            return Err(io::Error::other(msg.clone()));
        }
        Ok(())
    }
    fn remove_waiter(&mut self, index: u32) {
        if let Some(count) = self.waiters.get_mut(&index) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                self.waiters.remove(&index);
            }
        }
    }
}
struct Shared {
    size: u64,
    change: watch::Sender<u64>,
    state: Mutex<State>,
    ready: Condvar,
    pending: Notify,
    view: std::sync::OnceLock<Option<Arc<mp4::View>>>,
}
impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn block(&self, index: u32, generation: u64, end: u64) -> io::Result<Bytes> {
        let mut state = self.lock();
        state.invalid(generation)?;
        if state.waiters.values().sum::<usize>() >= MAX_WAITERS {
            return Err(io::Error::other("Слишком много запросов декодера"));
        }
        state.schedule(index, end.min(self.size).div_ceil(BLOCK) as u32);
        self.pending.notify_one();
        if let Some(data) = state.cache.visit(index) {
            return Ok(data);
        }
        *state.waiters.entry(index).or_default() += 1;
        let deadline = Instant::now() + Duration::from_secs(75);
        loop {
            if let Err(error) = state.invalid(generation) {
                if state.generation == generation {
                    state.remove_waiter(index)
                }
                return Err(error);
            }
            if let Some(data) = state.cache.visit(index) {
                state.remove_waiter(index);
                return Ok(data);
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                state.remove_waiter(index);
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "Истекло время ожидания видео",
                ));
            }
            state = self
                .ready
                .wait_timeout(state, remaining)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }
    fn reset(&self, closed: bool) {
        let mut state = self.lock();
        if state.closed {
            return;
        }
        state.closed = closed;
        state.generation = state.generation.wrapping_add(1);
        state.required.clear();
        state.ahead.clear();
        state.waiters.clear();
        state.inflight.clear();
        state.defer.clear();
        self.change.send_replace(state.generation);
        drop(state);
        self.ready.notify_all();
        self.pending.notify_one();
    }
}

struct Owner(Arc<Shared>);
impl Drop for Owner {
    fn drop(&mut self) {
        self.0.reset(true)
    }
}

#[derive(Clone)]
pub struct Stream {
    owner: Arc<Owner>,
    pub(crate) document: i64,
}
impl std::fmt::Debug for Stream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Stream")
            .field("size", &self.owner.0.size)
            .finish_non_exhaustive()
    }
}
pub(crate) struct Stats {
    pub bytes: usize,
    pub total: u64,
    pub received: u64,
    pub waiting: bool,
    pub error: Option<String>,
}
impl Stream {
    pub(crate) fn pair(document: i64, size: u64) -> io::Result<(Self, Feeder)> {
        if !(1..=8 * 1024 * 1024 * 1024).contains(&size) {
            return Err(io::Error::other("Размер медиа недопустим"));
        }
        let shared = Arc::new(Shared {
            size,
            change: watch::channel(0).0,
            state: Mutex::default(),
            ready: Condvar::new(),
            pending: Notify::new(),
            view: Default::default(),
        });
        Ok((
            Self {
                document,
                owner: Arc::new(Owner(shared.clone())),
            },
            Feeder { shared },
        ))
    }
    pub(crate) fn restart(&self) {
        self.owner.0.reset(false);
    }
    pub(crate) fn stats(&self) -> Stats {
        let s = self.owner.0.lock();
        Stats {
            bytes: s.cache.bytes,
            total: self.owner.0.size,
            received: s.cache.received,
            waiting: !s.waiters.is_empty(),
            error: s.error.clone(),
        }
    }
    pub(crate) fn cursor(&self) -> Cursor {
        let shared = self.owner.0.clone();
        let generation = shared.lock().generation;
        Cursor {
            view: shared.view.get().cloned().flatten(),
            scanning: false,
            shared,
            generation,
            at: 0,
            hot: None,
        }
    }
}

pub(crate) struct Feeder {
    shared: Arc<Shared>,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Demand {
    pub index: u32,
    pub generation: u64,
}
impl Feeder {
    pub fn size(&self) -> u64 {
        self.shared.size
    }
    pub fn current(&self) -> u64 {
        self.shared.lock().generation
    }
    pub async fn next(&self, allow_ahead: bool) -> Option<Demand> {
        loop {
            {
                let mut s = self.shared.lock();
                if s.closed || s.error.is_some() {
                    return None;
                }
                if let Some(index) = s.required.pop_front().or_else(|| {
                    if allow_ahead {
                        s.ahead.pop_front()
                    } else {
                        None
                    }
                }) {
                    s.inflight.insert(index);
                    return Some(Demand {
                        index,
                        generation: s.generation,
                    });
                }
            }
            self.shared.pending.notified().await;
        }
    }
    pub async fn changed(&self, generation: u64) {
        let mut rx = self.shared.change.subscribe();
        let _ = rx.wait_for(|v| *v != generation).await;
    }
    // A failed speculative read must not interrupt playback. Retry that
    // range on demand and do not prefetch it again before the next seek.
    pub fn reject(&self, demand: Demand, reason: String) -> bool {
        let mut s = self.shared.lock();
        if s.invalid(demand.generation).is_err() || !s.inflight.remove(&demand.index) {
            return false;
        }
        if !s.waiters.contains_key(&demand.index) {
            s.defer.insert(demand.index);
            return false;
        }
        s.error = Some(reason);
        drop(s);
        self.shared.ready.notify_all();
        self.shared.pending.notify_one();
        true
    }
    pub fn provide(&self, demand: Demand, data: Vec<u8>) {
        let data = Arc::new(Zeroizing::new(data));
        if data.len() as u64
            != self
                .size()
                .saturating_sub(demand.index as u64 * BLOCK)
                .min(BLOCK)
        {
            self.reject(demand, "Сервер вернул неполный фрагмент".into());
            return;
        }
        let mut s = self.shared.lock();
        if s.invalid(demand.generation).is_err() || !s.inflight.remove(&demand.index) {
            return;
        }
        s.defer.remove(&demand.index);
        let State { cache, waiters, .. } = &mut *s;
        cache.insert(demand.index, data, waiters);
        drop(s);
        self.shared.ready.notify_all();
    }
    pub fn fail(&self, reason: String) {
        let mut s = self.shared.lock();
        if s.error.is_none() && !s.closed {
            s.error = Some(reason)
        }
        drop(s);
        self.shared.ready.notify_all();
        self.shared.pending.notify_one();
    }
}
impl Drop for Feeder {
    fn drop(&mut self) {
        self.fail("Соединение для просмотра закрыто".into())
    }
}

/// Clone retains the immutable byte source but not ownership of the player.
/// A blocked read ends when the viewer closes or chooses a new time.
#[derive(Clone)]
pub(crate) struct Cursor {
    view: Option<Arc<mp4::View>>,
    scanning: bool,
    shared: Arc<Shared>,
    generation: u64,
    at: u64,
    hot: Option<(u32, Bytes)>,
}
impl Cursor {
    pub fn len(&self) -> u64 {
        self.view.as_ref().map_or(self.shared.size, |v| v.size)
    }
    pub fn prepare(mut self) -> io::Result<Self> {
        if self.shared.view.get().is_none() {
            self.scanning = true;
            let size = self.shared.size;
            let view = mp4::plan(&mut self, size).map(Arc::new);
            self.scanning = false;
            self.shared.lock().invalid(self.generation)?;
            let _ = self.shared.view.set(view);
        }
        self.view = self.shared.view.get().cloned().flatten();
        self.at = 0;
        self.hot = None;
        Ok(self)
    }
    #[cfg(test)]
    pub fn position(&self) -> u64 {
        self.at
    }
}
impl Cursor {
    pub fn copy_piece(&mut self, limit: usize, copy: impl FnOnce(&[u8])) -> io::Result<usize> {
        if limit == 0 || self.at >= self.len() {
            return Ok(0);
        }
        let (physical, end) = if let Some(view) = &self.view {
            if self.at < (view.header.len() as u64) {
                self.shared.lock().invalid(self.generation)?;
                let from = self.at as usize;
                let count = limit.min(view.header.len() - from);
                copy(&view.header[from..from + count]);
                self.at += count as u64;
                return Ok(count);
            }
            view.resolve(self.at)
                .ok_or_else(|| io::Error::from(io::ErrorKind::UnexpectedEof))?
        } else {
            (self.at, self.shared.size)
        };
        let number = (physical / BLOCK) as u32;
        let from = (physical % BLOCK) as usize;
        let bytes = match &self.hot {
            Some((key, bytes)) if *key == number => {
                self.shared.lock().invalid(self.generation)?;
                bytes
            }
            _ => {
                let bytes = self.shared.block(
                    number,
                    self.generation,
                    if self.scanning { physical + 1 } else { end },
                )?;
                &self.hot.insert((number, bytes)).1
            }
        };
        let count = limit
            .min(bytes.len().saturating_sub(from))
            .min((end - physical) as usize);
        if count == 0 {
            return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
        }
        copy(&bytes[from..from + count]);
        self.at += count as u64;
        Ok(count)
    }
}
impl Read for Cursor {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        self.copy_piece(out.len(), |piece| out[..piece.len()].copy_from_slice(piece))
    }
}
impl Seek for Cursor {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let at = match to {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::Current(n) => self.at.checked_add_signed(n),
            SeekFrom::End(n) => self.len().checked_add_signed(n),
        }
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "За пределами файла"))?;
        self.shared.lock().invalid(self.generation)?;
        self.at = at;
        Ok(at)
    }
}
impl symphonia::core::io::MediaSource for Cursor {
    fn is_seekable(&self) -> bool {
        true
    }
    fn byte_len(&self) -> Option<u64> {
        Some(self.len())
    }
}
#[cfg(test)]
pub(crate) fn fixture(data: &[u8]) -> (Stream, Feeder) {
    let (stream, feeder) = Stream::pair(42, data.len() as u64).unwrap();
    for (idx, bytes) in data.chunks(BLOCK as usize).enumerate() {
        let index = idx as u32;
        feeder.shared.lock().inflight.insert(index);
        feeder.provide(
            Demand {
                generation: 0,
                index,
            },
            bytes.to_vec(),
        );
    }
    (stream, feeder)
}
#[cfg(test)]
mod tests;
