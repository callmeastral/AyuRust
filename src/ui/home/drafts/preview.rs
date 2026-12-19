//! Bounded, single-line draft summaries. Never lay out a multi-kilobyte draft
//! in the chat list, or expose file paths, hidden text or an edit's contents.
use super::*;
use unicode_segmentation::UnicodeSegmentation;

pub(in crate::ui::home) fn summary(
    local: &Local,
    unsent: Option<&Draft>,
    chat: ChatId,
    topic: Option<MsgId>,
    active: bool,
    prefs: &Prefs,
) -> Option<String> {
    if active || prefs.streamer || !prefs.show_previews {
        return None;
    }
    if let Some(d) = unsent {
        if d.edit.is_some() || d.caption_target.is_some() {
            return Some("Правка сообщения".into());
        }
        if d.spoiler || !d.files.is_empty() && d.text.trim().is_empty() {
            return Some("Черновик · Вложение".into());
        }
        if d.text.trim().is_empty() && d.reply.is_some() {
            return Some("Черновик · Ответ".into());
        }
        return snippet(&d.text, &d.entities, prefs.filter_zalgo);
    }
    let (text, entities) = if let Some(top) = topic {
        if local.thread_drafts.is_empty() {
            return None;
        }
        let key = format!("{chat}:{top}");
        (
            local.thread_drafts.get(&key)?,
            local.thread_formats.get(&key),
        )
    } else {
        (local.drafts.get(&chat)?, local.formats.get(&chat))
    };
    snippet(
        text,
        entities.map_or(&[], Vec::as_slice),
        prefs.filter_zalgo,
    )
}

fn snippet(text: &str, entities: &[Entity], filter: bool) -> Option<String> {
    if entities
        .iter()
        .any(|e| matches!(e.kind, EntityType::Spoiler))
    {
        return Some("Черновик · Спойлер".into());
    }
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let mut result = String::with_capacity(32 + text.len().min(384));
    result.push_str("Черновик · ");
    let mut space = false;
    for (idx, cluster) in text.grapheme_indices(true) {
        if idx + cluster.len() > 384 {
            result.push('…');
            break;
        }
        if cluster.chars().all(|c| c.is_whitespace() || c.is_control()) {
            space = true;
            continue;
        }
        if space {
            result.push(' ');
            space = false;
        }
        result.push_str(cluster);
    }
    Some(if filter { clean_text(&result) } else { result })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn topic_lookup_is_scoped_and_masks_spoilers_after_reload() {
        let mut local = Local::default();
        let mut prefs = Prefs::default();
        local.drafts.insert(-7, "обычный".into());
        local
            .thread_drafts
            .insert("-7:12".into(), "  Привет\n\t  👋🏽   всем!".into());
        let read = |local: &Local, chat, topic, prefs: &Prefs| {
            summary(local, None, chat, topic, false, prefs)
        };
        assert_eq!(
            read(&local, -7, None, &prefs).as_deref(),
            Some("Черновик · обычный")
        );
        assert!(read(&local, -8, Some(12), &prefs).is_none());
        assert!(read(&local, -7, Some(13), &prefs).is_none());
        assert_eq!(
            read(&local, -7, Some(12), &prefs).as_deref(),
            Some("Черновик · Привет 👋🏽 всем!")
        );
        local.thread_formats.insert(
            "-7:12".into(),
            vec![Entity {
                start: 0,
                end: 2,
                kind: EntityType::Spoiler,
            }],
        );
        assert_eq!(
            read(&local, -7, Some(12), &prefs).as_deref(),
            Some("Черновик · Спойлер")
        );
        assert!(summary(&local, None, -7, Some(12), true, &prefs).is_none());
        prefs.show_previews = false;
        assert!(read(&local, -7, Some(12), &prefs).is_none());
        prefs.show_previews = true;
        prefs.streamer = true;
        assert!(read(&local, -7, Some(12), &prefs).is_none());
    }

    #[test]
    fn in_memory_drafts_take_precedence_and_are_clipped_by_complete_clusters() {
        let mut local = Local::default();
        local
            .thread_drafts
            .insert("-5:3".into(), "устаревший текст".into());
        let read = |d: &Draft| summary(&local, Some(d), -5, Some(3), false, &Prefs::default());
        let mut d = Draft::default();
        assert!(read(&d).is_none());
        d.reply = Some(53);
        assert_eq!(read(&d).as_deref(), Some("Черновик · Ответ"));
        d.text = "👩🏽‍🚀".repeat(512);
        let line = read(&d).unwrap();
        assert!(line.len() < 420 && line.ends_with("👩🏽‍🚀…"));
        d.edit = Some(78);
        assert_eq!(read(&d).as_deref(), Some("Правка сообщения"));
    }
}
