use super::*;

fn fixture() -> (Desk, Prefs, ChatId, MsgId) {
    let d = Desk::demo(&Options::default());
    let chat = d.active.unwrap();
    let msg = d.histories[&chat].latest().unwrap().id;
    (d, Prefs::default(), chat, msg)
}
fn reply(text: &str) -> Result<Reply, String> {
    Ok(Reply::Translated(vec![Translation {
        text: text.into(),
        entities: Vec::new(),
    }]))
}

#[test]
fn old_language_and_closed_reader_cannot_reopen_or_replace_a_newer_translation() {
    let (mut d, p, c, id) = fixture();
    d.open_translation(c, id, &p);
    let first = d.tools.reader.pending.unwrap();
    d.request_translation(find("kk"), &p);
    let second = d.tools.reader.pending.unwrap();
    assert!(!d.queue.iter().any(|(t, _)| *t == first));
    assert_eq!(d.local.translation_language, "kk");
    d.translation_result(first, reply("stale"), &p);
    assert!(d.tools.translation.is_empty());
    assert_eq!(d.tools.reader.pending, Some(second));
    d.translation_result(second, reply("Жаңа мәтін"), &p);
    assert_eq!(d.tools.translation, "Жаңа мәтін");
    d.request_translation(find("en"), &p);
    let third = d.tools.reader.pending.unwrap();
    d.sheet = Sheet::None;
    d.translation_result(third, reply("late"), &p);
    assert!(d.tools.translation.is_empty() && d.tools.reader.pending.is_none() && !d.sheet.open());
}

#[test]
fn edits_drop_an_inflight_translation_even_with_unchanged_message_id() {
    let (mut d, p, c, id) = fixture();
    d.open_translation(c, id, &p);
    let ticket = d.tools.reader.pending.unwrap();
    let history = d.histories.get_mut(&c).unwrap();
    let mut edited = history.get(id).unwrap().clone();
    edited.text = "This is new text.".into();
    history.upsert(edited);
    d.translation_result(ticket, reply("old"), &p);
    assert!(d.tools.translation.is_empty());
    assert!(d.tools.reader.error.contains("изменился"));
    assert!(d.tools.reader.pending.is_none());
}

#[test]
fn protected_expiring_hidden_and_locked_text_never_reaches_translation() {
    for n in 0..6 {
        let (mut d, mut p, c, id) = fixture();
        let h = d.histories.get_mut(&c).unwrap();
        let mut item = h.get(id).unwrap().clone();
        match n {
            0 => item.protected = true,
            1 => item.expires = Some(i64::MAX),
            2 => d.obscured = true,
            3 => p.streamer = true,
            4 => d.chats.get_mut(&c).unwrap().protected = true,
            _ => {
                d.local.hidden.insert((c, id));
            }
        }
        h.upsert(item);
        d.open_translation(c, id, &p);
        assert!(
            !d.sheet.open() && d.tools.reader.pending.is_none(),
            "guard {n}"
        );
        assert!(
            d.queue
                .iter()
                .all(|(_, r)| !matches!(r, Request::Translate { .. }))
        );
    }
}

#[test]
fn spoiler_needs_an_explicit_click_and_entering_streamer_mode_clears_both_views() {
    let (mut d, mut p, ..) = fixture();
    d.translation_scene("translation-spoiler", &p);
    assert!(d.tools.reader.hidden && d.tools.reader.pending.is_none());
    d.tools.reader.hidden = false;
    d.request_translation(find("kk"), &p);
    let ticket = d.tools.reader.pending.unwrap();
    d.translation_result(ticket, reply("Дайын"), &p);
    assert_eq!(d.tools.translation, "Дайын");
    p.streamer = true;
    d.translation_tick(&p);
    assert!(d.tools.reader.key.is_none() && d.tools.translation.is_empty() && !d.sheet.open());
}
