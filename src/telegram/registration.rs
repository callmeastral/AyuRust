//! One application identity can serve all profiles. The optional developer
//! build reads only a file explicitly selected at compile time. At runtime
//! an adjacent file must never be able to override a saved application.
use super::Keys;
use crate::storage::Profile;
use anyhow::Result;

#[cfg(any(test, ayurust_registered))]
fn parse_registration(text: &str) -> Option<Keys> {
    let mut lines = text.trim_start_matches('\u{feff}').trim().lines();
    let (id, hash) = (lines.next()?.trim(), lines.next()?.trim());
    if lines.next().is_some() || !id.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Keys::parse(id, hash, "").ok()
}

impl Keys {
    #[cfg(ayurust_registered)]
    fn bundled() -> Option<Self> {
        parse_registration(include_str!(env!("AYURUST_APP_FILE")))
    }
    #[cfg(not(ayurust_registered))]
    fn bundled() -> Option<Self> {
        None
    }

    pub(crate) fn load_for(profile: &Profile) -> Result<Option<Self>> {
        if let Some(slot) = profile.read_private::<Self>("app.bin")? {
            return Ok(Some(slot));
        }
        Ok(profile
            .app_scope()?
            .read_private("app.bin")?
            .or_else(Self::bundled))
    }

    pub(super) fn share(&self, profile: &Profile, replace: bool) -> Result<()> {
        let app = profile.app_scope()?;
        if let Some(existing) = app.read_private::<Self>("app.bin")?
            && (!replace
                || existing.id == self.id
                    && existing.hash == self.hash
                    && existing.proxy.is_empty())
        {
            return Ok(());
        }
        let registration = Self {
            id: self.id,
            hash: self.hash.clone(),
            proxy: String::new(),
        };
        app.write_private("app.bin", &registration)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn developer_identity_contains_only_the_registered_pair() {
        let h = "f".repeat(32);
        let valid = parse_registration(&format!("\u{feff}12345\r\n{h}\r\n")).unwrap();
        assert!(valid.id == 12345 && valid.hash == h && valid.proxy.is_empty());
        for bad in [
            format!("1\n{h}\nmore"),
            format!("0\n{h}"),
            "1\nabc".to_owned(),
            format!("+1\n{h}"),
            format!("invalid\n{h}"),
        ] {
            assert!(parse_registration(&bad).is_none());
        }
    }

    #[test]
    fn compiled_identity_appears_only_in_explicit_registration_builds() {
        assert_eq!(Keys::bundled().is_some(), cfg!(ayurust_registered));
    }

    #[cfg(windows)]
    #[test]
    fn sharing_uses_dpapi_without_proxy_and_preserves_slot_overrides() -> Result<()> {
        use std::fs;
        let root =
            std::env::temp_dir().join(format!("ayurust-registration-{}", rand::random::<u64>()));
        let a = Profile::at(&root, 0)?;
        let b = Profile::at(&root, 1)?;
        let initial = Keys::parse("12345", &"a".repeat(32), "socks5://localhost:9091").unwrap();
        let other = Keys::parse("24680", &"b".repeat(32), "").unwrap();
        initial.share(&a, false)?;
        let encrypted = fs::read(root.join("app.bin"))?;
        assert!(
            !encrypted
                .windows(initial.hash.len())
                .any(|v| v == initial.hash.as_bytes())
        );
        assert!(
            Keys::load_for(&b)?.is_some_and(|keys| keys.id == initial.id && keys.proxy.is_empty())
        );
        other.share(&b, false)?;
        assert!(Keys::load_for(&a)?.is_some_and(|keys| keys.id == initial.id));
        a.write_private("app.bin", &initial)?;
        other.share(&b, true)?;
        assert!(
            Keys::load_for(&a)?
                .is_some_and(|keys| keys.id == initial.id && keys.proxy == initial.proxy)
        );
        assert!(
            Keys::load_for(&b)?.is_some_and(|keys| keys.id == other.id && keys.proxy.is_empty())
        );
        fs::remove_file(a.dir.join("app.bin"))?;
        fs::remove_dir(a.dir)?;
        fs::remove_file(root.join("app.bin"))?;
        fs::remove_dir(root)?;
        Ok(())
    }
}
