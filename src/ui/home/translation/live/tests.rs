use super::*;
#[test]
fn automatic_requires_incoming_text_and_excludes_spoilers() {
    let mut d = Desk::demo(&Options::default());
    let p = Prefs::default();
    let c = d.active.unwrap();
    let mut m = d.histories[&c].latest().unwrap().clone();
    assert!(supported_message(&m));
    m.outgoing = true;
    assert!(!supported_message(&m));
    m.outgoing = false;
    m.media.spoiler = true;
    assert!(!supported_message(&m));
    d.chats.get_mut(&c).unwrap().protected = true;
    d.change_translation(c, Some("kk"), &p);
    assert!(d.local.translate_chats.is_empty());
}

fn submitted() -> (Desk, Prefs, ChatId, MsgId, Ticket) {
    let mut d = Desk::demo(&Options::default());
    let p = Prefs::default();
    let c = d.active.unwrap();
    d.change_translation(c, Some("en"), &p);
    let scope = d.conversation_scope(&d.chats[&c], &p).unwrap();
    let mut flow = Flow::new(scope);
    let m = d.histories[&c].latest().unwrap();
    let id = m.id;
    let items = vec![(id, stamp(m))];
    let ticket = d.request(Request::Translate {
        chat: c,
        ids: vec![id],
        lang: "en".into(),
        automatic: true,
    });
    flow.job.pending = Some(Batch { ticket, items });
    d.tools.automatic.flow = Some(flow);
    (d, p, c, id, ticket)
}
fn answer(body: &str) -> Result<Reply, String> {
    Ok(Reply::Translated(vec![Translation {
        text: body.into(),
        ..Translation::default()
    }]))
}
#[test]
fn late_auto_results_after_lock_opt_out_edit_or_language_switch_are_ignored() {
    let ctx = Context::default();
    for mode in 0..8 {
        let (mut d, mut p, c, id, t) = submitted();
        match mode {
            0 => d.change_translation(c, None, &p),
            1 => d.change_translation(c, Some("fr"), &p),
            2 => p.streamer = true,
            3 => d.hide_for_lock(&ctx, None, &p),
            4 => d.chats.get_mut(&c).unwrap().protected = true,
            5 => d.active = None,
            6 => {
                let h = d.histories.get_mut(&c).unwrap();
                let mut m = h.get(id).unwrap().clone();
                m.text.push('!');
                h.upsert(m);
            }
            _ => {
                d.local.hidden.insert((c, id));
            }
        }
        d.automatic_result(t, answer("must not appear"), &p, &ctx);
        assert!(!d.viewport.translation_shown(id), "mode {mode}");
        if mode <= 5 {
            assert!(!d.queue.iter().any(|(ticket, _)| *ticket == t))
        }
    }
}
#[test]
fn translation_shutdown_keeps_manually_opened_translations() {
    let (mut d, p, c, id, t) = submitted();
    let other = d.histories[&c].iter().rev().nth(1).unwrap();
    let n = other.id;
    d.viewport.put_translation(
        other,
        "kk",
        Translation {
            text: "Сәлем".into(),
            ..Default::default()
        },
    );
    d.automatic_result(t, answer("different"), &p, &Context::default());
    assert!(d.viewport.translation_shown(id) && d.viewport.translation_shown(n));
    d.change_translation(c, None, &p);
    assert!(!d.viewport.translation_shown(id) && d.viewport.translation_shown(n));
}
#[test]
fn failed_or_incomplete_responses_pause_and_same_text_is_not_requested_twice() {
    let ctx = Context::default();
    for r in [
        Ok(Reply::Translated(vec![])),
        Err("Telegram недоступен".to_owned()),
    ] {
        let (mut d, p, _, id, t) = submitted();
        d.automatic_result(t, r, &p, &ctx);
        let flow = d.tools.automatic.flow.as_ref().unwrap();
        assert!(!flow.job.error.is_empty() && flow.job.pending.is_none());
        assert!(!d.viewport.translation_shown(id));
    }
    let (mut d, p, c, id, t) = submitted();
    let m = d.histories[&c].get(id).unwrap();
    let source = (id, stamp(m));
    d.automatic_result(t, answer(&m.text), &p, &ctx);
    assert!(!d.viewport.translation_shown(id));
    let q = &d.tools.automatic.flow.as_ref().unwrap().job;
    assert!(!q.eligible(source, Some("ru"), "en", &HashSet::new()));
}
#[test]
fn preferences_and_per_chat_hint_are_independent() {
    let mut d = Desk::demo(&Options::default());
    let p = Prefs::default();
    let c = d.active.unwrap();
    d.info = Some(Info {
        chat: c,
        translations_disabled: true,
        ..Default::default()
    });
    assert!(d.conversation_scope(&d.chats[&c], &p).is_none());
    d.change_translation(c, Some("kk"), &p);
    assert_eq!(
        d.conversation_scope(&d.chats[&c], &p).unwrap().target,
        Some("kk")
    );
    assert!(d.info.as_ref().unwrap().translations_disabled);
    assert!(!d.hint_in_progress(c));
    d.change_translation_hint(c, false);
    d.change_translation_hint(c, false);
    assert_eq!(
        d.queue
            .iter()
            .filter(|(_, r)| matches!(r, Request::TranslationHints { .. }))
            .count(),
        1
    );
    d.translation_hint_result(c, false, Err("Ошибка".into()));
    assert!(d.info.as_ref().unwrap().translations_disabled);
    d.translation_hint_result(c, false, Ok(Reply::Done));
    assert!(!d.info.as_ref().unwrap().translations_disabled);
    assert_eq!(d.chat_target(c), Some("kk"));
    let q = Queue::default();
    let excluded = HashSet::from(["de".into()]);
    assert!(!q.eligible((1, 0), Some("de"), "es", &excluded));
    assert!(!q.eligible((1, 0), Some("es"), "es", &excluded));
    assert!(!q.eligible((1, 0), None, "es", &excluded));
    assert!(q.eligible((1, 0), Some("en"), "es", &excluded));
}

#[test]
fn a_message_flood_cannot_postpone_the_first_translation_indefinitely() {
    let mut q = Queue::default();
    let start = Instant::now();
    for i in 0..2000 {
        let w = Window {
            revision: i,
            visibility: 1,
            first: 1,
            last: i as MsgId + 1,
        };
        q.schedule(w, start + Duration::from_millis(i * 2));
    }
    assert_eq!(q.ready, Some(start + QUIET));
}
impl Desk {
    pub(in crate::ui::home) fn expedite_translation(&mut self) {
        if let Some(flow) = self.tools.automatic.flow.as_mut() {
            if flow.job.ready.is_some() {
                flow.job.ready = Some(Instant::now())
            }
            flow.job.wait = None;
        }
    }
}
