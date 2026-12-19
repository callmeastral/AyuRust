use super::*;
use std::{
    fs::{File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};

/// File writes, flush, metadata checks and rename run on the blocking pool.
/// Keeping both the handle and its cleanup guard in one value ensures that
/// cancellation during a write cannot leave an ownerless file.
pub(super) struct Part {
    file: Option<File>,
    temporary: PathBuf,
    len: u64,
    published: bool,
}
impl Part {
    pub(super) fn start(task: &Download) -> Result<Self> {
        task.replacing()?;
        let nonce = getrandom::u64()
            .map_err(|_| anyhow::anyhow!("Не удалось создать имя временного файла"))?;
        let temporary = task
            .path()
            .with_file_name(format!(".ayu-{nonce:016x}.ayupart"));
        let mut open = OpenOptions::new();
        open.write(true).create_new(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            open.share_mode(0);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            open.mode(0o600);
        }
        let file = open
            .open(&temporary)
            .context("Не удалось создать временный файл в выбранной папке")?;
        Ok(Self {
            file: Some(file),
            temporary,
            len: 0,
            published: false,
        })
    }
    pub(super) fn append(&mut self, offset: u64, data: &[u8]) -> Result<()> {
        ensure!(
            self.len == offset && !data.is_empty(),
            "Пропущен блок загрузки"
        );
        self.file
            .as_mut()
            .context("Файл закрыт")?
            .write_all(data)
            .context("Ошибка записи. Проверьте свободное место")?;
        self.len += data.len() as u64;
        Ok(())
    }
    pub(super) fn commit(mut self, task: &Download) -> Result<()> {
        ensure!(task.phase() == Phase::Finalizing, "Сохранение отменено");
        ensure!(
            self.len > 0 && self.len == task.source().bytes,
            "Неполное вложение"
        );
        let mut file = self.file.take().context("Файл закрыт")?;
        file.flush().context("Ошибка записи")?;
        file.sync_all()
            .context("Не удалось записать файл на диск")?;
        ensure!(
            file.metadata()?.len() == self.len,
            "Размер записанного файла не совпал"
        );
        drop(file);
        let replacing = task.replacing()?;
        publish(&self.temporary, task.path(), replacing)
            .context("Не удалось завершить сохранение. Проверьте имя и права на папку")?;
        self.published = true;
        Ok(())
    }
}
impl Drop for Part {
    fn drop(&mut self) {
        drop(self.file.take());
        if !self.published {
            let _ = std::fs::remove_file(&self.temporary);
        }
    }
}

#[cfg(windows)]
fn publish(from: &Path, to: &Path, replacing: bool) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::MoveFileW;
    if replacing {
        return std::fs::rename(from, to);
    }
    // MoveFileW never overwrites a file that appeared after the last check.
    let wide = |p: &Path| {
        p.as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>()
    };
    let from = wide(from);
    let to = wide(to);
    // SAFETY: both paths are owned, NUL-terminated UTF-16 strings for this call.
    if unsafe { MoveFileW(from.as_ptr(), to.as_ptr()) } == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}
#[cfg(not(windows))]
fn publish(from: &Path, to: &Path, replacing: bool) -> std::io::Result<()> {
    if replacing {
        return std::fs::rename(from, to);
    }
    std::fs::hard_link(from, to)?;
    std::fs::remove_file(from)
}
