use super::*;

fn fixture() -> Desk {
    let mut d = Desk::demo(&Options::default());
    d.demo_history(104, 90);
    d.playback_enabled(true);
    d
}
fn sample(d: &Desk) -> Sample {
    let msg = d.histories[&104].get(88).unwrap();
    Sample {
        source: (104, 88),
        document: msg.media.object_id,
        position: 275_000,
        duration: 902_400,
        paused: false,
    }
}
fn saved(d: &Desk) -> u32 {
    d.resume_at(d.histories[&104].get(88).unwrap())
}

#[test]
fn playback_partial_updates_throttle_while_running_and_commit_on_pause_and_stop() {
    let mut d = fixture();
    let mut s = sample(&d);
    d.remember(s, false);
    assert_eq!(saved(&d), 275000);
    d.dirty = None;
    for _ in 0..1000 {
        s.position += 4;
        d.remember(s, false);
    }
    assert!(d.dirty.is_none());
    s.paused = true;
    d.remember(s, false);
    assert_eq!(saved(&d), 279000);
    s.paused = false;
    d.remember(s, false);
    s.position += 151;
    d.remember(s, true);
    assert_eq!(saved(&d), 279151);
    s.position = s.duration - 4100;
    d.remember(s, false);
    assert_eq!(d.local.playback.count(), 0);
    d.playback_enabled(false);
    d.remember(sample(&d), true);
    assert_eq!(d.local.playback.count(), 0);
}

#[test]
fn playback_hidden_protected_replaced_and_deleted_items_are_not_restored() {
    let ctx = Context::default();
    for i in 0..6 {
        let mut d = fixture();
        let s = sample(&d);
        d.remember(s, true);
        assert_eq!(saved(&d), s.position);
        match i {
            0 => {
                d.local.hidden.insert(s.source);
            }
            1 => d.chats.get_mut(&104).unwrap().protected = true,
            2 => {
                let mut msg = d.histories[&104].get(88).unwrap().clone();
                msg.media.object_id += 1;
                msg.edit_time = Some(chrono::Utc::now().timestamp());
                d.event(Wire::Edited(Box::new(msg)), &ctx, &Prefs::default());
                assert_eq!(d.local.playback.count(), 0);
            }
            3 => {
                d.event(Wire::Deleted(Some(104), vec![88]), &ctx, &Prefs::default());
            }
            4 => {
                d.histories.remove(&104);
                d.event(Wire::Deleted(None, vec![88]), &ctx, &Prefs::default());
            }
            _ => {
                d.playback_enabled(false);
                d.playback_enabled(true);
            }
        }
        if i == 3 || i == 4 {
            assert_eq!(d.local.playback.count(), 0);
        } else {
            assert_eq!(saved(&d), 0);
        }
    }
}

#[test]
fn playback_only_saved_marks_for_matching_audio_documents_are_applied() {
    let mut d = fixture();
    let mut s = sample(&d);
    let h = d.histories.get_mut(&104).unwrap();
    h.update(88, |m| {
        m.media.kind = MediaKind::Music;
        m.media.audio = Some(
            AudioInfo {
                document: s.document,
                name: "Hidden".into(),
            }
            .into(),
        );
    });
    s.position = 76_538;
    d.remember(s, true);
    assert_eq!(saved(&d), s.position);
    s.document += 1;
    s.position = 666_000;
    d.remember(s, true);
    assert_eq!(saved(&d), 76_538);
}

#[cfg(windows)]
#[test]
fn playback_private_profile_reopens_independently_and_rejects_a_different_owner()
-> anyhow::Result<()> {
    let root =
        std::env::temp_dir().join(format!("ayurust-playback-{:016x}", rand::random::<u64>()));
    std::fs::create_dir(&root)?;
    let a = Profile::at(&root, 0)?;
    let b = Profile::at(&root, 1)?;
    let lock = a.lock()?;
    let mut d = fixture();
    d.local.owner = d.me;
    d.profile = Some(a.clone());
    let s = sample(&d);
    d.remember(s, true);
    d.finish_storage();
    let raw = std::fs::read(a.dir.join("local.bin"))?;
    assert!(!raw.windows(8).any(|w| w == b"position"));
    assert!(b.read_private::<Local>("local.bin")?.is_none());
    let back = a.read_private::<Local>("local.bin")?.unwrap();
    assert_eq!(back.playback.count(), 1);
    let mut account = d.chats[&d.me].clone();
    let owner = Desk::connected(
        account.clone(),
        String::new(),
        a.clone(),
        Ok(Some(Box::new(back.clone()))),
    );
    assert_eq!(owner.local.playback.count(), 1);
    account.id += 99;
    let other = Desk::connected(account, String::new(), b, Ok(Some(Box::new(back))));
    assert_eq!(other.local.playback.count(), 0);
    drop((other, owner, d, lock));
    std::fs::remove_file(a.dir.join("local.bin"))?;
    std::fs::remove_file(a.dir.join("active.lock"))?;
    std::fs::remove_dir(a.dir)?;
    std::fs::remove_dir(root)?;
    Ok(())
}
