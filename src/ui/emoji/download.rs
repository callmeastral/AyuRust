//! Optional, explicit download of the pinned image sheets. No user input is
//! part of a URL. WinHTTP receives no profile information or cookies.
use super::atlas;
use anyhow::{Result, ensure};
use std::sync::atomic::{AtomicU8, Ordering};

const BASE: &str =
    "/AyuGram/AyuGramDesktop/d4b7546e77f93ac4c9bb53a3fcf7e9ffbbecf1b5/Telegram/Resources/emoji";

fn object(page: usize) -> Result<String> {
    ensure!(page < atlas::N_PAGES, "Неизвестная часть набора");
    Ok(format!("{BASE}/emoji_{}.webp", page + 1))
}

fn append(data: &mut Vec<u8>, chunk: &[u8]) -> Result<()> {
    ensure!(
        data.len().saturating_add(chunk.len()) <= atlas::MAX_PAGE,
        "Превышен размер файла эмодзи"
    );
    data.extend_from_slice(chunk);
    Ok(())
}

pub(crate) const CANCELLED: u8 = u8::MAX;
pub(crate) const SAVING: u8 = atlas::N_PAGES as u8 + 1;

fn check(state: &AtomicU8) -> Result<()> {
    ensure!(
        state.load(Ordering::Acquire) != CANCELLED,
        "Загрузка отменена"
    );
    Ok(())
}

#[cfg(windows)]
pub(super) use win::Remote;

#[cfg(windows)]
mod win {
    use super::*;
    use std::{
        ffi::c_void,
        ptr::{null, null_mut},
    };
    use windows_sys::{Win32::Networking::WinHttp::*, core::w};

    /// Synchronous handles live on the worker thread. Fields drop in
    /// declaration order, so the connection closes before its parent.
    struct Handle(*mut c_void);
    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: each non-null handle has exactly one owner.
            unsafe {
                WinHttpCloseHandle(self.0);
            }
        }
    }
    impl Handle {
        fn new(p: *mut c_void) -> Result<Self> {
            ensure!(!p.is_null(), "Не удалось подключиться к GitHub");
            Ok(Self(p))
        }
    }
    pub(in crate::ui::emoji) struct Remote {
        host: Handle,
        _session: Handle,
    }

    impl Remote {
        pub(in crate::ui::emoji) fn connect() -> Result<Self> {
            // SAFETY: all strings are static UTF-16 with a trailing NUL, and
            // the session is synchronous. Default TLS verification is kept.
            unsafe {
                let session = Handle::new(WinHttpOpen(
                    w!("AyuRust/0.1"),
                    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                    null(),
                    null(),
                    0,
                ))?;
                ensure!(
                    WinHttpSetTimeouts(session.0, 8_000, 10_000, 10_000, 15_000) != 0,
                    "Не удалось задать время ожидания"
                );
                let host = Handle::new(WinHttpConnect(
                    session.0,
                    w!("raw.githubusercontent.com"),
                    443,
                    0,
                ))?;
                Ok(Self {
                    host,
                    _session: session,
                })
            }
        }
        pub(in crate::ui::emoji) fn page(&self, page: usize, state: &AtomicU8) -> Result<Vec<u8>> {
            check(state)?;
            let name: Vec<_> = object(page)?.encode_utf16().chain([0]).collect();
            // SAFETY: the request is closed before the connection. Buffer
            // lengths match the pointed-to storage on every synchronous call.
            unsafe {
                let req = Handle::new(WinHttpOpenRequest(
                    self.host.0,
                    w!("GET"),
                    name.as_ptr(),
                    null(),
                    null(),
                    null(),
                    WINHTTP_FLAG_SECURE,
                ))?;
                let disable = WINHTTP_DISABLE_REDIRECTS
                    | WINHTTP_DISABLE_AUTHENTICATION
                    | WINHTTP_DISABLE_COOKIES;
                ensure!(
                    WinHttpSetOption(
                        req.0,
                        WINHTTP_OPTION_DISABLE_FEATURE,
                        std::ptr::from_ref(&disable).cast(),
                        size_of::<u32>() as u32
                    ) != 0,
                    "Ошибка параметров подключения"
                );
                ensure!(
                    WinHttpSendRequest(req.0, null(), 0, null(), 0, 0, 0) != 0
                        && WinHttpReceiveResponse(req.0, null_mut()) != 0,
                    "Нет ответа от GitHub"
                );
                let mut code = 0u32;
                let mut size = size_of::<u32>() as u32;
                ensure!(
                    WinHttpQueryHeaders(
                        req.0,
                        WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                        null(),
                        std::ptr::from_mut(&mut code).cast(),
                        &mut size,
                        null_mut()
                    ) != 0
                        && size == size_of::<u32>() as u32,
                    "Нет статуса ответа"
                );
                ensure!(code == 200, "GitHub вернул HTTP {code}");
                let mut buf = [0u8; 16 * 1024];
                let mut data = Vec::with_capacity(256 * 1024);
                let started = std::time::Instant::now();
                loop {
                    check(state)?;
                    ensure!(started.elapsed().as_secs() < 60, "Превышено время загрузки");
                    let mut read = 0u32;
                    ensure!(
                        WinHttpReadData(
                            req.0,
                            buf.as_mut_ptr().cast(),
                            buf.len() as u32,
                            &mut read
                        ) != 0,
                        "Соединение с GitHub прервано"
                    );
                    if read == 0 {
                        break;
                    }
                    append(&mut data, &buf[..read as usize])?;
                }
                Ok(data)
            }
        }
    }
}

use eframe::egui::Context;
use std::{
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
};

fn advance(state: &AtomicU8, phase: u8) -> Result<()> {
    state
        .try_update(Ordering::AcqRel, Ordering::Acquire, |old| {
            (old != CANCELLED).then_some(phase)
        })
        .map_err(|_| anyhow::anyhow!("Загрузка отменена"))?;
    Ok(())
}

fn fetch(root: &Path, state: &AtomicU8, repaint: impl Fn()) -> Result<()> {
    #[cfg(windows)]
    {
        check(state)?;
        let remote = Remote::connect()?;
        atlas::prepare_from(
            root,
            |page| {
                advance(state, page as u8 + 1)?;
                repaint();
                remote.page(page, state)
            },
            || {
                advance(state, SAVING)?;
                repaint();
                Ok(())
            },
        )
    }
    #[cfg(not(windows))]
    {
        let _ = (root, state, repaint);
        anyhow::bail!("Загрузка доступна в Windows")
    }
}

pub(crate) struct Task {
    state: Arc<AtomicU8>,
    rx: mpsc::Receiver<Result<PathBuf, String>>,
}
impl Task {
    pub(crate) fn start(root: PathBuf, ctx: &Context) -> Result<Self> {
        let state = Arc::new(AtomicU8::new(0));
        let current = state.clone();
        let repaint = ctx.clone();
        let (tx, rx) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("AyuRust emoji import".into())
            .spawn(move || {
                let res = fetch(&root, &current, || repaint.request_repaint())
                    .map(|()| root)
                    .map_err(|e| e.to_string());
                let _ = tx.send(res);
                repaint.request_repaint();
            })?;
        Ok(Self { state, rx })
    }
    pub(crate) fn step(&self) -> u8 {
        self.state.load(Ordering::Acquire)
    }
    pub(crate) fn cancel(&self) {
        let _ = self
            .state
            .try_update(Ordering::AcqRel, Ordering::Acquire, |v| {
                (v < SAVING).then_some(CANCELLED)
            });
    }
    pub(crate) fn poll(&self) -> Option<Result<PathBuf, String>> {
        match self.rx.try_recv() {
            Ok(out) => Some(out),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(_) => Some(Err("Не удалось закончить загрузку".into())),
        }
    }
}
impl Drop for Task {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[cfg(test)]
mod jobs {
    use super::*;
    #[test]
    fn cancellation_is_final_until_atomic_save_starts() {
        let (tx, rx) = mpsc::channel();
        let state = Arc::new(AtomicU8::new(1));
        let t = Task {
            state: state.clone(),
            rx,
        };
        t.cancel();
        assert!(advance(&state, 2).is_err());
        assert!(advance(&state, SAVING).is_err());
        assert!(check(&state).is_err());
        assert_eq!(t.step(), CANCELLED);
        assert!(t.poll().is_none());
        drop(tx);
        assert!(t.poll().unwrap().is_err());
        let (_, rx) = mpsc::channel();
        let t = Task {
            state: Arc::new(AtomicU8::new(SAVING)),
            rx,
        };
        t.cancel();
        assert_eq!(t.step(), SAVING);
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "downloads the eight pinned sheets over HTTPS into an isolated temporary directory"]
    fn download_and_verify_all_mac_cells_in_an_isolated_directory() {
        let root = std::env::temp_dir().join(format!(
            "ayurust-emoji-probe-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_micros()
        ));
        std::fs::create_dir(&root).unwrap();
        use crate::ui::emoji::{COUNT, Source, initial, reactivate, source, system};
        use eframe::egui::{Color32, FontId, RawInput};
        struct Cleanup(PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(self.0.join("emoji/mac-d4b7546e.rgba"));
                let _ = std::fs::remove_file(self.0.join("emoji/quick-d4b7546e.rgba"));
                let _ = std::fs::remove_dir(self.0.join("emoji"));
                let _ = std::fs::remove_dir(&self.0);
            }
        }
        let _cleanup = Cleanup(root.clone());
        let ctx = Context::default();
        initial(&ctx, &root, false);
        assert_eq!(source(&ctx), Source::Missing);
        let task = Task::start(root.clone(), &ctx).unwrap();
        assert_eq!(
            task.rx
                .recv_timeout(std::time::Duration::from_secs(240))
                .unwrap()
                .unwrap(),
            root
        );
        assert_eq!(task.step(), SAVING);
        let set = atlas::Atlas::open(&root).unwrap();
        for n in 0..COUNT {
            assert!(set.glyph(n, 24.).is_some(), "index {n}");
        }
        let width = || {
            let mut w = 0.;
            let mut frame = ctx.run_ui(RawInput::default(), |ui| {
                w = ui
                    .painter()
                    .layout_no_wrap("😀".into(), FontId::proportional(26.), Color32::WHITE)
                    .size()
                    .x;
            });
            frame.textures_delta.clear();
            w
        };
        initial(&ctx, &root, true);
        assert_eq!(source(&ctx), Source::Installed);
        let baseline = width();
        for _ in 0..2 {
            assert!(reactivate(&ctx));
            assert_eq!(source(&ctx), Source::Active);
            assert_eq!(width(), set.glyph(0, 26.).unwrap().advance_px);
            system(&ctx);
            assert_eq!(source(&ctx), Source::Installed);
            assert_eq!(width(), baseline);
        }
        drop(set);
        std::fs::remove_file(root.join("emoji/mac-d4b7546e.rgba")).unwrap();
        assert!(!reactivate(&ctx));
        assert_eq!(source(&ctx), Source::Missing);
        assert_eq!(width(), baseline);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_eight_pinned_paths_and_bounded_image_files_are_accepted() {
        for n in 0..8 {
            assert_eq!(object(n).unwrap(), format!("{BASE}/emoji_{}.webp", n + 1));
        }
        assert!(object(8).is_err());
        assert!(object(usize::MAX).is_err());
        let mut v = vec![0; atlas::MAX_PAGE - 1];
        append(&mut v, &[9]).unwrap();
        assert!(append(&mut v, &[10]).is_err());
        assert_eq!(v.len(), atlas::MAX_PAGE);
        assert_eq!(v.last(), Some(&9));
    }
}
