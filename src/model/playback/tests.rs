use super::*;

fn media(kind: MediaKind, seconds: u32) -> Message {
    Message {
        chat: 144,
        id: 24,
        text: "PRIVATE CAPTION".into(),
        media: Media {
            kind,
            object_id: 854,
            seconds: Some(seconds),
            title: "PRIVATE FILENAME".into(),
            ..Default::default()
        }
        .into(),
        ..Default::default()
    }
}
#[test]
fn playback_disabled_for_short_private_pending_or_vanishing_messages() {
    for (kind, n) in [
        (MediaKind::Music, 600),
        (MediaKind::Voice, 60),
        (MediaKind::Video, 60),
    ] {
        let base = media(kind.clone(), n);
        assert!(Content::from_message(&base).is_some());
        assert!(Content::from_message(&media(kind, n - 1)).is_none());
        for i in 0..7 {
            let mut m = base.clone();
            match i {
                0 => m.protected = true,
                1 => m.media.spoiler = true,
                2 => m.media.expiring = true,
                3 => m.expires = Some(i64::MAX),
                4 => m.meta.pending = Some(2),
                5 => m.media.object_id = 0,
                _ => m.media.seconds = Some(u32::MAX),
            }
            assert!(Content::from_message(&m).is_none());
        }
    }
    assert!(Content::from_message(&media(MediaKind::Animation, 600)).is_none());
}

#[test]
fn playback_positions_are_bounded_opt_in_and_tied_to_each_document() {
    let mut m = media(MediaKind::Video, 120);
    let key = Content::from_message(&m).unwrap();
    let mut local: Local = serde_json::from_str(r#"{"owner":12}"#).unwrap();
    let book = &mut local.playback;
    assert!(!book.enabled);
    assert!(!book.record(key, 20_000, 10));
    book.enabled = true;
    for id in 1..=300 {
        book.record(Content { id, ..key }, 20_000, 10);
    }
    assert_eq!(book.count(), CAP);
    assert_eq!(book.start(key, 10), None);
    assert!(book.record(key, 50_000, 11));
    assert!(!book.record(key, 50_000, 11));
    assert_eq!(book.start(key, 11), Some(50_000));
    assert_eq!(
        book.start(
            Content {
                document: 123,
                ..key
            },
            11
        ),
        None
    );
    let bytes = serde_json::to_string(&local).unwrap();
    assert!(!bytes.contains("PRIVATE"));
    let mut back: Local = serde_json::from_str(&bytes).unwrap();
    assert_eq!(back.owner, 12);
    assert_eq!(back.playback.start(key, 12), Some(50_000));
    m.text.clear();
    assert!(!back.playback.edit(&m));
    m.media.object_id += 1;
    assert!(back.playback.edit(&m));
    assert_eq!(back.playback.start(key, 12), None);
    assert!(back.playback.remove(144, None));
    assert_eq!(back.playback.count(), 0);
}
#[test]
fn playback_completion_rewind_and_expiry_clear_the_position() {
    let key = Content::from_message(&media(MediaKind::Voice, 150)).unwrap();
    let mut book = Playback {
        enabled: true,
        ..Default::default()
    };
    for at in [0, 4999, 140_000, 150_000, u32::MAX] {
        assert!(book.record(key, 50_000, 10));
        assert!(book.record(key, at, 10));
        assert_eq!(book.count(), 0);
    }
    book.record(key, 5_000, 10);
    assert_eq!(book.start(key, 39), Some(5000));
    assert_eq!(book.start(key, 40), None);
    assert!(book.clean(40));
    assert!(!book.clean(40));
    book.record(key, 22_000, 100);
    assert_eq!(book.start(key, 99), None);
    book.enabled = false;
    assert!(book.clean(100));
    assert_eq!(book.count(), 0);
}
