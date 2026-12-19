//! Single-writer mailbox. At most one pending snapshot is kept, even if the
//! filesystem is briefly busy. Closing the mailbox drains the last snapshot.
use std::{
    io,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
};

pub struct Writer<T> {
    wake: Option<mpsc::SyncSender<()>>,
    snapshot: Arc<Mutex<Option<T>>>,
    failed: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl<T: Send + 'static> Writer<T> {
    pub fn start(
        name: &str,
        mut persist: impl FnMut(T) -> anyhow::Result<()> + Send + 'static,
    ) -> io::Result<Self> {
        let (wake, events) = mpsc::sync_channel(1);
        let snapshot = Arc::new(Mutex::new(None));
        let failed = Arc::new(AtomicBool::new(false));
        let slot = Arc::clone(&snapshot);
        let status = Arc::clone(&failed);
        let handle = thread::Builder::new()
            .name(name.to_owned())
            .spawn(move || {
                while let Ok(()) = events.recv() {
                    let state = slot.lock().unwrap_or_else(|e| e.into_inner()).take();
                    if let Some(state) = state {
                        let error = persist(state).is_err();
                        status.store(error, Ordering::Release);
                    }
                }
            })?;
        Ok(Self {
            wake: Some(wake),
            snapshot,
            failed,
            handle: Some(handle),
        })
    }
    pub fn post(&self, value: T) -> bool {
        let Some(wake) = &self.wake else {
            return false;
        };
        *self.snapshot.lock().unwrap_or_else(|e| e.into_inner()) = Some(value);
        !matches!(wake.try_send(()), Err(mpsc::TrySendError::Disconnected(())))
    }
    pub fn failed(&self) -> bool {
        self.failed.swap(false, Ordering::AcqRel)
            || self
                .handle
                .as_ref()
                .is_none_or(thread::JoinHandle::is_finished)
    }
}
impl<T> Drop for Writer<T> {
    fn drop(&mut self) {
        self.wake.take();
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn newest_snapshot_survives_coalescing_shutdown_and_busy_io() {
        let (acked, started) = mpsc::channel();
        let (unblock, wait) = mpsc::channel();
        let (written, values) = mpsc::channel();
        let writer = Writer::start("test-file", move |n| {
            if n == 0 {
                acked.send(())?;
                wait.recv()?;
            }
            written.send(n)?;
            Ok(())
        })
        .unwrap();
        assert!(writer.post(0));
        started.recv().unwrap();
        for n in 1..=512 {
            assert!(writer.post(n));
        }
        unblock.send(()).unwrap();
        drop(writer);
        assert_eq!(values.into_iter().collect::<Vec<_>>(), vec![0, 512]);
    }
}
