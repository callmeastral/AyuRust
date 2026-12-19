//! Session backend for grammers. Network tasks only take an in-memory lock.
//! A periodic checkpoint serializes a snapshot and writes it outside the lock.
use crate::storage::Profile;
use anyhow::{Result, ensure};
use grammers_session::{BoxFuture, Session, SessionData, types::*};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    io,
    sync::Mutex,
    sync::atomic::{AtomicU64, Ordering},
};

#[derive(Clone, Serialize, Deserialize)]
struct Snapshot {
    api_id: i32,
    home: i32,
    dcs: HashMap<i32, DcOption>,
    peers: HashMap<PeerId, PeerInfo>,
    updates: UpdatesState,
}

impl Snapshot {
    fn new(api_id: i32) -> Self {
        let d = SessionData::default();
        Self {
            api_id,
            home: d.home_dc,
            dcs: d.dc_options,
            peers: d.peer_infos,
            updates: d.updates_state,
        }
    }
}

pub struct Vault {
    inner: Mutex<Snapshot>,
    change: AtomicU64,
    saved: AtomicU64,
}

impl Vault {
    pub fn fresh(api_id: i32) -> Self {
        Self {
            inner: Mutex::new(Snapshot::new(api_id)),
            change: AtomicU64::new(1),
            saved: AtomicU64::new(0),
        }
    }
    pub fn load(profile: &Profile, api_id: i32) -> Result<Self> {
        let snapshot = profile
            .read_private::<Snapshot>("telegram.bin")?
            .unwrap_or_else(|| Snapshot::new(api_id));
        ensure!(
            snapshot.api_id == api_id,
            "Профиль зарегистрирован с другим API ID"
        );
        ensure!(
            snapshot.dcs.contains_key(&snapshot.home),
            "Неизвестный центр данных"
        );
        Ok(Self {
            inner: Mutex::new(snapshot),
            change: AtomicU64::new(1),
            saved: AtomicU64::new(0),
        })
    }

    fn lock(&self) -> io::Result<std::sync::MutexGuard<'_, Snapshot>> {
        self.inner
            .lock()
            .map_err(|_| io::Error::other("Ошибка данных профиля"))
    }

    fn dirty(&self) {
        self.change.fetch_add(1, Ordering::Release);
    }

    pub fn checkpoint(&self, profile: &Profile) -> Result<()> {
        let version = self.change.load(Ordering::Acquire);
        if version == self.saved.load(Ordering::Acquire) {
            return Ok(());
        }
        let data = self.lock()?.clone();
        profile.write_private("telegram.bin", &data)?;
        self.saved.store(version, Ordering::Release);
        Ok(())
    }
}

impl Session for Vault {
    type Error = io::Error;
    fn home_dc_id(&self) -> io::Result<i32> {
        Ok(self.lock()?.home)
    }
    fn set_home_dc_id(&self, dc_id: i32) -> BoxFuture<'_, io::Result<()>> {
        Box::pin(async move {
            let mut data = self.lock()?;
            if data.home != dc_id {
                data.home = dc_id;
                self.dirty();
            }
            Ok(())
        })
    }

    fn dc_option(&self, id: i32) -> io::Result<Option<DcOption>> {
        Ok(self.lock()?.dcs.get(&id).cloned())
    }

    fn set_dc_option(&self, option: &DcOption) -> BoxFuture<'_, io::Result<()>> {
        let entry = option.clone();
        Box::pin(async move {
            let mut data = self.lock()?;
            if data.dcs.get(&entry.id) != Some(&entry) {
                data.dcs.insert(entry.id, entry);
                self.dirty();
            }
            Ok(())
        })
    }

    fn peer(&self, id: PeerId) -> BoxFuture<'_, io::Result<Option<PeerInfo>>> {
        Box::pin(async move {
            let data = self.lock()?;
            // The updates receiver checks this sentinel before requesting
            // the initial state. Stored records use the real user id.
            if id == PeerId::self_user() {
                return Ok(data
                    .peers
                    .values()
                    .find(|p| {
                        matches!(
                            p,
                            PeerInfo::User {
                                is_self: Some(true),
                                ..
                            }
                        )
                    })
                    .cloned());
            }
            Ok(data.peers.get(&id).cloned())
        })
    }

    fn cache_peer(&self, info: PeerInfo) -> BoxFuture<'_, io::Result<()>> {
        Box::pin(async move {
            use std::collections::hash_map::Entry;
            match self.lock()?.peers.entry(info.id()) {
                Entry::Vacant(slot) => {
                    slot.insert(info);
                    self.dirty();
                }
                Entry::Occupied(mut slot) => {
                    let previous = slot.get().clone();
                    slot.get_mut().extend_info(&info);
                    if slot.get() != &previous {
                        self.dirty();
                    }
                }
            }
            Ok(())
        })
    }

    fn updates_state(&self) -> BoxFuture<'_, io::Result<UpdatesState>> {
        Box::pin(async { Ok(self.lock()?.updates.clone()) })
    }

    fn set_update_state(&self, update: UpdateState) -> BoxFuture<'_, io::Result<()>> {
        Box::pin(async move {
            let mut snapshot = self.lock()?;
            let state = &mut snapshot.updates;
            match update {
                UpdateState::All(values) => {
                    if *state == values {
                        return Ok(());
                    }
                    *state = values;
                }
                UpdateState::Secondary { qts } => {
                    if state.qts == qts {
                        return Ok(());
                    }
                    state.qts = qts;
                }
                UpdateState::Primary { pts, date, seq } => {
                    if (state.pts, state.date, state.seq) == (pts, date, seq) {
                        return Ok(());
                    }
                    state.pts = pts;
                    state.date = date;
                    state.seq = seq;
                }
                UpdateState::Channel { id, pts } => {
                    if let Some(c) = state.channels.iter_mut().find(|c| c.id == id) {
                        if c.pts == pts {
                            return Ok(());
                        }
                        c.pts = pts;
                    } else {
                        state.channels.push(ChannelState { id, pts });
                    }
                }
            }
            self.dirty();
            Ok(())
        })
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    #[tokio::test]
    async fn round_trip_isolated_profile() -> Result<()> {
        let root = std::env::temp_dir().join(format!(
            "ayurust-test-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default()
        ));
        let a = Profile::at(&root, 0)?;
        let b = Profile::at(&root, 1)?;
        let guard = a.lock()?;
        assert!(a.lock().is_err());
        let session = Vault::load(&a, 12345)?;
        session
            .set_update_state(UpdateState::Channel { id: 42, pts: 27 })
            .await?;
        let peer = PeerInfo::Chat { id: 321 };
        assert_eq!(session.peer(PeerId::self_user()).await?, None);
        let me = PeerInfo::User {
            id: 12345,
            auth: None,
            bot: Some(false),
            is_self: Some(true),
        };
        let remote = PeerInfo::User {
            id: 98765,
            auth: None,
            bot: Some(false),
            is_self: Some(false),
        };
        session.cache_peer(me.clone()).await?;
        session.cache_peer(remote).await?;
        assert_eq!(session.peer(PeerId::self_user()).await?, Some(me.clone()));
        session.cache_peer(peer.clone()).await?;
        session.checkpoint(&a)?;
        let second = Vault::load(&a, 12345)?;
        assert_eq!(second.peer(peer.id()).await?, Some(peer.clone()));
        assert_eq!(second.peer(PeerId::self_user()).await?, Some(me.clone()));
        assert_eq!(second.peer(me.id()).await?, Some(me.clone()));
        let count = second.change.load(Ordering::Acquire);
        second
            .set_update_state(UpdateState::All(second.updates_state().await?))
            .await?;
        second
            .set_update_state(UpdateState::Channel { id: 42, pts: 27 })
            .await?;
        second.cache_peer(peer).await?;
        second.cache_peer(me).await?;
        assert_eq!(second.change.load(Ordering::Acquire), count);
        assert_eq!(
            second
                .updates_state()
                .await?
                .channels
                .first()
                .map(|c| c.pts),
            Some(27)
        );
        assert!(Vault::load(&a, 12346).is_err());
        assert!(!b.has_session());
        second
            .set_update_state(UpdateState::Channel { id: 42, pts: 28 })
            .await?;
        second.checkpoint(&a)?;
        let third = Vault::load(&a, 12345)?;
        assert_eq!(third.updates_state().await?.channels.len(), 1);
        a.forget_session()?;
        assert!(!a.has_session());
        drop(guard);
        std::fs::remove_file(a.dir.join("active.lock"))?;
        std::fs::remove_dir(a.dir)?;
        std::fs::remove_dir(root)?;
        Ok(())
    }
}
