//! Shared state for user-initiated saves. No paths or partial contents are persisted
//! in preferences. A job only refers to the attachment the user actually selected.
use crate::model::{ChatId, MediaKind, Message, MsgId};
use anyhow::{Context, Result, ensure};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Instant, SystemTime},
};
use tokio::sync::watch;

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Phase {
    Queued,
    Running,
    Paused,
    Waiting { until: Instant, server: bool },
    Interrupted,
    Finalizing,
    Cancelled,
}
impl Phase {
    pub fn can_pause(self) -> bool {
        matches!(self, Self::Queued | Self::Running | Self::Waiting { .. })
    }
    pub fn resumable(self) -> bool {
        matches!(self, Self::Paused | Self::Interrupted)
    }
}

#[derive(Debug, PartialEq, Eq, Clone)]
pub struct Source {
    pub chat: ChatId,
    pub id: MsgId,
    pub kind: MediaKind,
    pub object: i64,
    pub bytes: u64,
}
impl Source {
    pub fn from_message(m: &Message) -> Option<Self> {
        (m.can_export()
            && m.media.is_file()
            && m.media.object_id != 0
            && m.id > 0
            && m.media.size != 0)
            .then_some(Self {
                chat: m.chat,
                id: m.id,
                kind: m.media.kind.clone(),
                object: m.media.object_id,
                bytes: m.media.size as u64,
            })
    }
    pub fn validate(&self, m: &Message, protected: bool) -> Result<()> {
        ensure!(
            !protected && m.can_export(),
            "Сохранение этого сообщения ограничено"
        );
        ensure!(
            Self::from_message(m).as_ref() == Some(self),
            "Вложение изменилось. Выберите его заново"
        );
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    size: u64,
    changed: SystemTime,
    created: Option<SystemTime>,
}
fn stamp(path: &Path) -> Result<Option<Stamp>> {
    let file = match std::fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        value => value.context("Не удалось проверить выбранный файл")?,
    };
    ensure!(
        file.is_file(),
        "Место сохранения не является обычным файлом"
    );
    Ok(Some(Stamp {
        size: file.len(),
        changed: file.modified()?,
        created: file.created().ok(),
    }))
}

#[derive(Clone)]
pub struct Download(Arc<Inner>);
struct Inner {
    source: Source,
    path: PathBuf,
    original: Option<Stamp>,
    phase: watch::Sender<Phase>,
    demo: bool,
}
impl std::fmt::Debug for Download {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Download")
            .field("phase", &self.phase())
            .field("bytes", &self.source().bytes)
            .finish_non_exhaustive()
    }
}
impl Download {
    /// Called by the file chooser thread, immediately after any overwrite consent.
    pub fn selected(source: Source, path: PathBuf) -> Result<Self> {
        ensure!(
            path.is_absolute() && path.file_name().is_some(),
            "Укажите полный путь к файлу"
        );
        let original = stamp(&path)?;
        Ok(Self::create(source, path, original, false))
    }
    fn create(source: Source, path: PathBuf, original: Option<Stamp>, demo: bool) -> Self {
        Self(Arc::new(Inner {
            source,
            path,
            original,
            phase: watch::channel(Phase::Queued).0,
            demo,
        }))
    }
    pub fn demo(name: &str, source: Source) -> Self {
        Self::create(source, PathBuf::from(name), None, true)
    }
    pub fn simulated(&self) -> bool {
        self.0.demo
    }
    pub fn source(&self) -> &Source {
        &self.0.source
    }
    pub fn path(&self) -> &Path {
        &self.0.path
    }
    pub fn phase(&self) -> Phase {
        *self.0.phase.borrow()
    }
    fn change(&self, when: impl FnOnce(Phase) -> bool, next: Phase) -> bool {
        self.0.phase.send_if_modified(|current| {
            if !when(*current) {
                return false;
            }
            *current = next;
            true
        })
    }
    pub fn pause(&self) -> bool {
        self.change(Phase::can_pause, Phase::Paused)
    }
    pub fn resume(&self) -> bool {
        self.change(Phase::resumable, Phase::Queued)
    }
    pub fn cancel(&self) -> bool {
        self.change(
            |s| !matches!(s, Phase::Cancelled | Phase::Finalizing),
            Phase::Cancelled,
        )
    }
    pub(crate) fn transition(&self, from: Phase, to: Phase) -> bool {
        self.change(|s| s == from, to)
    }
    pub(super) async fn leave(&self, phase: Phase) {
        let mut rx = self.0.phase.subscribe();
        let _ = rx.wait_for(|s| *s != phase).await;
    }
    pub(super) fn replacing(&self) -> Result<bool> {
        ensure!(!self.simulated(), "Демонстрация не записывает файлы");
        ensure!(
            stamp(self.path())? == self.0.original,
            "Файл назначения изменился. Сохраните под другим именем"
        );
        Ok(self.0.original.is_some())
    }
}
