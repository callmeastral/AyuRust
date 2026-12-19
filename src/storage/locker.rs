//! Optional second layer over the Windows user protection. The Argon2id
//! parameters are fixed by format version, never read from untrusted input.
//! The gate file is the atomic selector between the two sets of files.
use super::*;
use anyhow::{anyhow, bail};
use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305, XNonce,
    aead::{Aead, Payload},
};
use serde::Deserialize;
use std::sync::{Arc, RwLock};

const GATE: &str = "passcode.v1";
const DATA: [&str; 4] = ["telegram.bin", "local.bin", "app.bin", "wallpaper.bin"];
type Key = Zeroizing<[u8; 32]>;
pub(super) type Secret = Arc<RwLock<Option<Key>>>;

#[derive(Serialize, Deserialize)]
struct Envelope {
    version: u8,
    slot: u8,
    salt: [u8; 16],
    wrapped: Vec<u8>,
}

fn derive(password: &str, salt: &[u8; 16]) -> Result<Key> {
    ensure!(
        !password.is_empty() && password.len() <= 1024,
        "Проверьте локальный пароль"
    );
    let params =
        Params::new(65536, 3, 4, Some(32)).map_err(|_| anyhow!("Ошибка параметров Argon2id"))?;
    let mut key = Key::default();
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(password.as_bytes(), salt, &mut key[..])
        .map_err(|_| anyhow!("Не удалось проверить пароль"))?;
    Ok(key)
}
fn seal(key: &Key, aad: &str, plain: &[u8]) -> Result<Vec<u8>> {
    let nonce = rand::random::<[u8; 24]>();
    let mut out = nonce.to_vec();
    let cipher = XChaCha20Poly1305::new((&**key).into());
    let data = cipher
        .encrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: plain,
                aad: aad.as_bytes(),
            },
        )
        .map_err(|_| anyhow!("Не удалось защитить данные профиля"))?;
    out.extend(data);
    Ok(out)
}
fn open(key: &Key, aad: &str, data: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    ensure!(data.len() >= 40, "Повреждены защищённые данные");
    let (nonce, ciphertext) = data.split_at(24);
    let cipher = XChaCha20Poly1305::new((&**key).into());
    let plain = cipher
        .decrypt(
            XNonce::from_slice(nonce),
            Payload {
                msg: ciphertext,
                aad: aad.as_bytes(),
            },
        )
        .map_err(|_| anyhow!("Неверный локальный пароль или файл повреждён"))?;
    Ok(Zeroizing::new(plain))
}
impl Envelope {
    fn create(slot: u8, password: &str, key: &Key) -> Result<Self> {
        ensure!(
            password.chars().count() >= 6 && !password.trim().is_empty(),
            "Используйте не менее шести символов"
        );
        let salt = rand::random::<[u8; 16]>();
        let wrapping = derive(password, &salt)?;
        let wrapped = seal(&wrapping, &format!("AyuRust/v1/key/{slot}"), &key[..])?;
        Ok(Self {
            version: 1,
            slot,
            salt,
            wrapped,
        })
    }
    fn unlock(&self, slot: u8, password: &str) -> Result<Key> {
        ensure!(
            self.version == 1 && self.slot == slot,
            "Файл принадлежит другому профилю или версии"
        );
        let wrapping = derive(password, &self.salt)?;
        let key = open(&wrapping, &format!("AyuRust/v1/key/{slot}"), &self.wrapped)?;
        ensure!(key.len() == 32, "Повреждены данные профиля");
        let mut out = Key::default();
        out.copy_from_slice(&key);
        Ok(out)
    }
}

fn remove_owned(p: &Path) -> Result<()> {
    match fs::remove_file(p) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e).context("Не удалось убрать прежнюю копию данных"),
    }
}

impl Profile {
    pub fn protected(&self) -> bool {
        self.dir.join(GATE).try_exists().unwrap_or(true)
    }
    pub fn unlocked(&self) -> bool {
        self.secret.read().is_ok_and(|k| k.is_some())
    }
    pub(super) fn session_path(&self) -> PathBuf {
        self.data_path("telegram.bin", self.protected())
    }
    fn data_path(&self, file: &str, locked: bool) -> PathBuf {
        if locked {
            self.dir.join(format!("{file}.sealed"))
        } else {
            self.dir.join(file)
        }
    }
    fn binding(&self, file: &str) -> String {
        format!("AyuRust/v1/{}/{file}", self.slot)
    }
    fn raw(&self, file: &str, key: Option<&Key>) -> Result<Option<Zeroizing<Vec<u8>>>> {
        let Some(bytes) = read_limited(&self.data_path(file, key.is_some()), 64 * 1024 * 1024)?
        else {
            return Ok(None);
        };
        let data = protect(&bytes, false).context("Не удалось открыть файл Windows")?;
        if let Some(k) = key {
            Ok(Some(open(k, &self.binding(file), &data)?))
        } else {
            Ok(Some(data))
        }
    }
    fn write_raw(&self, file: &str, key: Option<&Key>, plain: &[u8]) -> Result<()> {
        ensure!(
            plain.len() <= 60 * 1024 * 1024,
            "Превышен размер файла профиля"
        );
        let encrypted = if let Some(k) = key {
            Some(seal(k, &self.binding(file), plain)?)
        } else {
            None
        };
        let win = protect(encrypted.as_deref().unwrap_or(plain), true)?;
        atomic_write(&self.data_path(file, key.is_some()), &win)
    }
    pub fn wallpaper(&self, owner: i64) -> Result<Option<Zeroizing<Vec<u8>>>> {
        let Some(mut data) = self.read_sealed("wallpaper.bin")? else {
            return Ok(None);
        };
        if !data.starts_with(&owner.to_le_bytes()) {
            return Ok(None);
        }
        data.drain(..8);
        Ok(Some(data))
    }
    pub fn save_wallpaper(&self, owner: i64, bytes: Option<&[u8]>) -> Result<()> {
        if let Some(data) = bytes {
            let mut bound = Zeroizing::new(Vec::with_capacity(data.len() + 8));
            bound.extend_from_slice(&owner.to_le_bytes());
            bound.extend_from_slice(data);
            return self.write_sealed("wallpaper.bin", &bound);
        }
        let key = self.secret.read().map_err(|_| anyhow!("Ошибка профиля"))?;
        ensure!(key.is_some() == self.protected(), "Профиль заблокирован");
        remove_owned(&self.data_path("wallpaper.bin", key.is_some()))?;
        remove_owned(&self.data_path("wallpaper.bin", key.is_none()))
    }
    pub(super) fn read_sealed(&self, file: &str) -> Result<Option<Zeroizing<Vec<u8>>>> {
        let key = self.secret.read().map_err(|_| anyhow!("Ошибка профиля"))?;
        ensure!(key.is_some() == self.protected(), "Профиль заблокирован");
        self.raw(file, key.as_ref())
    }
    pub(super) fn write_sealed(&self, file: &str, plain: &[u8]) -> Result<()> {
        let key = self.secret.read().map_err(|_| anyhow!("Ошибка профиля"))?;
        ensure!(key.is_some() == self.protected(), "Профиль заблокирован");
        self.write_raw(file, key.as_ref(), plain)
    }
    fn envelope(&self) -> Result<Envelope> {
        let data = read_limited(&self.dir.join(GATE), 4096)?.context("Пароль не установлен")?;
        serde_json::from_slice(&protect(&data, false)?)
            .context("Не удалось открыть параметры блокировки")
    }
    pub fn unlock(&self, password: &str) -> Result<()> {
        let envelope = self.envelope()?;
        let key = envelope.unlock(self.slot, password)?;
        let mut active = self.secret.write().map_err(|_| anyhow!("Ошибка профиля"))?;
        ensure!(
            envelope.wrapped == self.envelope()?.wrapped,
            "Настройки пароля изменились. Повторите вход"
        );
        *active = Some(key);
        Ok(())
    }
}

impl Profile {
    /// Caller holds the profile's process lock. All in-process writers share
    /// this gate. KDF work is done off the UI and outside the file mutex.
    pub fn change_passcode(&self, old: &str, new: Option<&str>) -> Result<()> {
        let was = self.protected();
        let mut master = if was {
            self.envelope()?.unlock(self.slot, old)?
        } else {
            Zeroizing::new(rand::random::<[u8; 32]>())
        };
        ensure!(new.is_some() || was, "Пароль не установлен");
        let new_gate = new
            .map(|password| Envelope::create(self.slot, password, &master))
            .transpose()?;
        let mut state = self.secret.write().map_err(|_| anyhow!("Ошибка профиля"))?;
        ensure!(
            was == self.protected() && was == state.is_some(),
            "Повторите вход в профиль"
        );
        if let Some(stored) = state.as_ref() {
            ensure!(stored == &master, "Неверный локальный пароль");
        }
        let enabling = new_gate.is_some();
        if was != enabling {
            let src = state.as_ref();
            let dst = enabling.then_some(&master);
            let result = (|| -> Result<()> {
                for file in DATA {
                    if let Some(data) = self.raw(file, src)? {
                        self.write_raw(file, dst, &data)?;
                        let check = self.raw(file, dst)?.context("Проверка записи не удалась")?;
                        ensure!(*check == *data, "Не удалось проверить запись");
                    } else {
                        remove_owned(&self.data_path(file, enabling))?;
                    }
                }
                Ok(())
            })();
            if let Err(e) = result {
                for file in DATA {
                    let _ = remove_owned(&self.data_path(file, enabling));
                }
                return Err(e);
            }
        }
        if let Some(record) = new_gate {
            let gate = protect(&serde_json::to_vec(&record)?, true)?;
            atomic_write(&self.dir.join(GATE), &gate)?;
            *state = Some(std::mem::take(&mut master));
        } else {
            if let Err(e) = fs::remove_file(self.dir.join(GATE)) {
                for file in DATA {
                    let _ = remove_owned(&self.data_path(file, false));
                }
                return Err(e.into());
            }
            *state = None;
        }
        if was != enabling {
            let mut cleanup_ok = true;
            for file in DATA {
                cleanup_ok &= remove_owned(&self.data_path(file, was)).is_ok();
            }
            if !cleanup_ok {
                bail!(
                    "Пароль изменён, но Windows не удалила старую копию. Проверьте права доступа к профилю."
                );
            }
        }
        Ok(())
    }

    pub(super) fn clear_passcode_on_logout(&self) -> Result<()> {
        let mut state = self.secret.write().map_err(|_| anyhow!("Ошибка профиля"))?;
        if !self.protected() {
            return Ok(());
        }
        ensure!(state.is_some(), "Профиль заблокирован");
        for file in DATA {
            remove_owned(&self.data_path(file, true))?;
            remove_owned(&self.data_path(file, false))?;
        }
        remove_owned(&self.dir.join(GATE))?;
        *state = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wrong_key_or_swapped_file_never_returns_plaintext() {
        let key = Zeroizing::new(rand::random::<[u8; 32]>());
        let other = Zeroizing::new(rand::random::<[u8; 32]>());
        let mut data = seal(&key, "profile1", "тест".as_bytes()).unwrap();
        assert!(open(&key, "profile2", &data).is_err());
        assert!(open(&other, "profile1", &data).is_err());
        assert!(open(&key, "profile1", &data[..12]).is_err());
        data[24] ^= 1;
        assert!(open(&key, "profile1", &data).is_err());
    }
    #[test]
    #[cfg(windows)]
    fn profile_locks_reopens_rekeys_and_unlocks_without_losing_drafts() -> Result<()> {
        let dir =
            std::env::temp_dir().join(format!("ayurust-locktest-{:x}", rand::random::<u64>()));
        let p = Profile::at(&dir, 1)?;
        let _lock = p.lock()?;
        p.write_private("local.bin", &"Выдуманный текст")?;
        p.write_private("telegram.bin", &143u64)?;
        p.save_wallpaper(100, Some(b"synthetic image"))?;
        assert!(
            !fs::read(p.dir.join("wallpaper.bin"))?
                .windows(15)
                .any(|w| w == b"synthetic image")
        );
        p.change_passcode("", Some("per-test-1"))?;
        assert!(p.has_session() && p.protected());
        assert!(!p.dir.join("local.bin").exists());
        let q = Profile::at(&dir, 1)?;
        assert!(q.read_private::<String>("local.bin").is_err());
        assert!(q.wallpaper(100).is_err() && q.save_wallpaper(100, None).is_err());
        assert!(q.write_private("local.bin", &"замена").is_err());
        assert!(q.unlock("incorrect").is_err());
        assert!(!q.unlocked());
        q.unlock("per-test-1")?;
        assert_eq!(
            q.read_private::<String>("local.bin")?.as_deref(),
            Some("Выдуманный текст")
        );
        assert_eq!(q.wallpaper(100)?.unwrap().as_slice(), b"synthetic image");
        assert!(q.wallpaper(200)?.is_none());
        let old = fs::read(q.data_path("telegram.bin", true))?;
        q.change_passcode("per-test-1", Some("per-test-2"))?;
        assert_eq!(old, fs::read(q.data_path("telegram.bin", true))?);
        let r = Profile::at(&dir, 1)?;
        assert!(r.unlock("per-test-1").is_err());
        r.unlock("per-test-2")?;
        r.change_passcode("per-test-2", None)?;
        assert!(!r.protected());
        assert!(!r.data_path("telegram.bin", true).exists());
        assert_eq!(r.read_private::<u64>("telegram.bin")?, Some(143));
        assert_eq!(
            r.read_private::<String>("local.bin")?.as_deref(),
            Some("Выдуманный текст")
        );
        assert_eq!(r.wallpaper(100)?.unwrap().as_slice(), b"synthetic image");
        r.save_wallpaper(100, None)?;
        assert!(r.wallpaper(100)?.is_none());
        r.save_wallpaper(100, Some(b"replacement"))?;
        r.forget_session()?;
        assert!(r.wallpaper(100)?.is_none());
        drop(_lock);
        fs::remove_file(r.dir.join("active.lock"))?;
        fs::remove_dir(r.dir)?;
        fs::remove_dir(dir)?;
        Ok(())
    }
}
