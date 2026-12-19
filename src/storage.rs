//! Files owned by this application only. Sensitive payloads never touch disk
//! unencrypted. The Windows user is the DPAPI principal.
use anyhow::{Context, Result, ensure};
use serde::{Serialize, de::DeserializeOwned};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use zeroize::Zeroizing;

mod locker;
mod writer;
pub use writer::Writer;

pub const MAX_PROFILES: u8 = 6;

const TEXT_CHOICE: &str = "enable-text-copies";
const MEDIA_CHOICE: &str = "enable-media-marks";

#[derive(Clone)]
pub struct Profile {
    pub dir: PathBuf,
    pub slot: u8,
    secret: locker::Secret,
}

impl Profile {
    pub fn at(root: &Path, slot: u8) -> Result<Self> {
        ensure!(slot < MAX_PROFILES, "Такого профиля нет");
        Ok(Self {
            dir: root.join(format!("profile-{}", slot + 1)),
            slot,
            secret: Default::default(),
        })
    }

    pub fn lock(&self) -> Result<File> {
        fs::create_dir_all(&self.dir)?;
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.dir.join("active.lock"))?;
        file.try_lock()
            .context("Профиль уже открыт в другом окне")?;
        Ok(file)
    }

    pub fn has_session(&self) -> bool {
        self.session_path().is_file()
    }

    pub fn app_scope(&self) -> Result<Self> {
        let root = self.dir.parent().context("Нет каталога приложения")?;
        Ok(Self {
            dir: root.to_owned(),
            slot: self.slot,
            secret: Default::default(),
        })
    }

    pub fn read_private<T: DeserializeOwned>(&self, file: &str) -> Result<Option<T>> {
        let Some(plain) = self.read_sealed(file)? else {
            return Ok(None);
        };
        Ok(Some(
            serde_json::from_slice(&plain).context("Не удалось прочитать данные профиля")?,
        ))
    }

    pub fn write_private<T: Serialize>(&self, file: &str, value: &T) -> Result<()> {
        let bytes = Zeroizing::new(serde_json::to_vec(value)?);
        self.write_sealed(file, &bytes)
    }

    /// Consume the local opt-in once. A media preference alone cannot enable
    /// retention. Neither choice may survive signing out of this profile.
    pub(crate) fn take_copy_choice(&self) -> Option<bool> {
        fn take_on(path: PathBuf) -> bool {
            matches!(read_limited(&path, 4), Ok(Some(value)) if value == b"on")
                && fs::remove_file(path).is_ok()
        }
        if !self.has_session() || !take_on(self.dir.join(TEXT_CHOICE)) {
            return None;
        }
        Some(take_on(self.dir.join(MEDIA_CHOICE)))
    }

    pub fn forget_session(&self) -> Result<()> {
        self.clear_passcode_on_logout()?;
        for name in [
            "local.bin",
            TEXT_CHOICE,
            MEDIA_CHOICE,
            "telegram.bin",
            "local.bin.sealed",
            "telegram.bin.sealed",
            "wallpaper.bin",
            "wallpaper.bin.sealed",
        ] {
            match fs::remove_file(self.dir.join(name)) {
                Ok(_) => (),
                Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                Err(e) => return Err(e.into()),
            }
        }
        Ok(())
    }
}

pub fn user_root() -> Result<PathBuf> {
    let dirs =
        directories::ProjectDirs::from("", "", "AyuRust").context("Папка профиля недоступна")?;
    Ok(dirs.data_local_dir().to_path_buf())
}

pub fn read_limited(path: &Path, max: u64) -> Result<Option<Vec<u8>>> {
    let mut f = match File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    use std::io::Read;
    let mut raw = Vec::new();
    Read::by_ref(&mut f).take(max + 1).read_to_end(&mut raw)?;
    ensure!(raw.len() as u64 <= max, "Превышен допустимый размер файла");
    Ok(Some(raw))
}

pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let temp = path.with_extension(format!(
        "{}.{}.tmp",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let mut f = File::create_new(&temp)?;
    let r = (|| -> io::Result<()> {
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&temp, path)
    })();
    if r.is_err() {
        let _ = fs::remove_file(temp);
    }
    r.context("Не удалось сохранить файл")
}

#[cfg(windows)]
fn protect(bytes: &[u8], encrypt: bool) -> Result<Zeroizing<Vec<u8>>> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    };
    use zeroize::Zeroize;
    let input = CRYPT_INTEGER_BLOB {
        cbData: bytes.len().try_into()?,
        pbData: bytes.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: DPAPI consumes the input synchronously. Both calls allocate
    // the output with LocalAlloc. No machine-wide key or interactive prompt.
    let ok = unsafe {
        if encrypt {
            CryptProtectData(
                &input,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        }
    };
    if ok == 0 {
        return Err(io::Error::last_os_error().into());
    }
    ensure!(!output.pbData.is_null(), "Windows вернула пустой буфер");
    // SAFETY: success guarantees cbData initialized bytes. Wipe the system
    // allocation before freeing it and transfer a zeroizing copy to the caller.
    unsafe {
        let slice = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
        let owned = Zeroizing::new(slice.to_vec());
        slice.zeroize();
        LocalFree(output.pbData.cast());
        Ok(owned)
    }
}

#[cfg(not(windows))]
fn protect(_: &[u8], _: bool) -> Result<Zeroizing<Vec<u8>>> {
    anyhow::bail!("Хранилище текущей сборки требует Windows DPAPI")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[cfg(windows)]
    fn dpapi_round_trip_and_corrupt_payload() -> Result<()> {
        let a = b"Non-sensitive test fixture for AyuRust";
        let mut b = protect(a, true)?;
        assert!(!b.windows(a.len()).any(|x| x == a));
        assert_eq!(protect(&b, false)?.as_slice(), a);
        let half = b.len() / 2;
        b.truncate(half);
        assert!(protect(&b, false).is_err());
        Ok(())
    }

    #[test]
    fn logout_discards_both_pending_copy_choices_in_this_profile_only() -> Result<()> {
        let root =
            std::env::temp_dir().join(format!("ayu-copy-logout-{:x}", rand::random::<u64>()));
        fs::create_dir(&root)?;
        let first = Profile::at(&root, 0)?;
        let second = Profile::at(&root, 1)?;
        for profile in [&first, &second] {
            fs::create_dir(&profile.dir)?;
            fs::write(profile.dir.join("telegram.bin"), b"fixture")?;
            fs::write(profile.dir.join("enable-media-marks"), b"on")?;
            assert_eq!(profile.take_copy_choice(), None);
            fs::write(profile.dir.join("enable-text-copies"), b"on")?;
        }
        first.forget_session()?;
        assert!(!first.has_session());
        assert!(!first.dir.join("enable-text-copies").exists());
        assert!(!first.dir.join("enable-media-marks").exists());
        fs::write(first.dir.join("telegram.bin"), b"replacement")?;
        assert_eq!(first.take_copy_choice(), None);
        fs::write(first.dir.join("enable-text-copies"), b"on")?;
        assert_eq!(first.take_copy_choice(), Some(false));
        assert_eq!(second.take_copy_choice(), Some(true));
        assert_eq!(second.take_copy_choice(), None);
        for profile in [&first, &second] {
            profile.forget_session()?;
            fs::remove_dir(&profile.dir)?;
        }
        fs::remove_dir(root)?;
        Ok(())
    }

    #[test]
    fn slot_bounds() {
        assert!(Profile::at(Path::new("."), MAX_PROFILES).is_err());
        assert!(Profile::at(Path::new("."), MAX_PROFILES - 1).is_ok());
    }
}
