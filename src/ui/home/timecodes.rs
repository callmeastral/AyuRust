//! Media timestamps are structured, local playback commands. They never
//! enter the external URL handler or change the message's original text.
use super::*;
use std::ops::Range;

const LIMIT: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Cue {
    pub id: MsgId,
    pub document: i64,
    pub ms: u32,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Stamp {
    pub range: Range<usize>,
    pub cue: Cue,
}
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Chapter {
    pub ms: u32,
    pub name: String,
}

fn number(s: &str) -> Option<u32> {
    if s.is_empty() || !s.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}
fn clock(s: &str) -> Option<u32> {
    let mut fields = s.split(':');
    let a = number(fields.next()?)?;
    let b = fields.next()?;
    if b.len() != 2 {
        return None;
    }
    let b = number(b).filter(|v| *v < 60)?;
    let secs = if let Some(c) = fields.next() {
        if c.len() != 2 || fields.next().is_some() {
            return None;
        }
        let c = number(c).filter(|v| *v < 60)?;
        a.checked_mul(3600)?.checked_add(b * 60)?.checked_add(c)?
    } else {
        a.checked_mul(60)?.checked_add(b)?
    };
    secs.checked_mul(1000)
}

pub(super) fn playable(m: &Message) -> Option<u32> {
    if m.id <= 0
        || m.meta.pending.is_some()
        || m.media.object_id == 0
        || m.media.expiring
        || m.media.spoiler
        || m.expires.is_some()
        || !matches!(
            m.media.kind,
            MediaKind::Video | MediaKind::Round | MediaKind::Voice | MediaKind::Music
        )
    {
        return None;
    }
    m.media.seconds?.checked_mul(1000).filter(|v| *v > 0)
}

fn protected(m: &Message, span: &Range<usize>) -> bool {
    m.entities.iter().any(|e| {
        e.overlaps(span)
            && matches!(
                e.kind,
                EntityType::Code
                    | EntityType::Pre(_)
                    | EntityType::Spoiler
                    | EntityType::CustomEmoji(_)
                    | EntityType::Mention(_)
                    | EntityType::Link(_)
                    | EntityType::AutoLink(_)
            )
    })
}

fn delimiter(c: char) -> bool {
    !c.is_alphanumeric() && !matches!(c, '_' | '#' | '/' | '@' | '=' | '?' | '\\' | '%' | ':')
}

pub(super) fn scan(m: &Message, target: &Message) -> Vec<Stamp> {
    let mut stamps = vec![];
    let Some(limit) = playable(target) else {
        return stamps;
    };
    if m.chat != target.chat
        || !m.text.as_bytes().contains(&b':')
        || m.media.spoiler
        || m.media.expiring
        || m.expires.is_some()
        || m.text.len() > 65_536
        || m.entities.len() > 512
    {
        return stamps;
    }
    let s = &m.text;
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() && stamps.len() < LIMIT {
        if !bytes[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let start = i;
        while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b':') {
            i += 1;
        }
        if i - start < 4 || i - start > 12 {
            continue;
        }
        let Some(ms) = clock(&s[start..i]).filter(|v| *v < limit) else {
            continue;
        };
        if s[..start]
            .chars()
            .next_back()
            .is_some_and(|c| !delimiter(c))
            || s[i..].chars().next().is_some_and(|c| !delimiter(c))
        {
            continue;
        }
        // Ignore decimal fragments, URLs and invalid runs adjacent to digits.
        if (start >= 2 && bytes[start - 1] == b'.' && bytes[start - 2].is_ascii_digit())
            || (bytes.get(i) == Some(&b'.') && bytes.get(i + 1).is_some_and(u8::is_ascii_digit))
        {
            continue;
        }
        let range = start..i;
        if protected(m, &range) {
            continue;
        }
        stamps.push(Stamp {
            range,
            cue: Cue {
                id: target.id,
                document: target.media.object_id,
                ms,
            },
        });
    }
    stamps
}

pub(super) fn chapters(m: &Message) -> Vec<Chapter> {
    let mut out = vec![];
    let mut previous = None;
    for stamp in scan(m, m) {
        let begin = m.text[..stamp.range.start].rfind('\n').map_or(0, |v| v + 1);
        if previous == Some(begin) {
            continue;
        }
        previous = Some(begin);
        let prefix = m.text[begin..stamp.range.start].trim();
        if prefix.chars().count() > 3
            || !prefix.chars().all(|c| {
                matches!(
                    c,
                    '[' | '(' | '-' | '•' | '·' | '–' | '—' | '▶' | '⏱' | '\u{fe0f}' | ' '
                )
            })
        {
            continue;
        }
        let tail = &m.text[stamp.range.end..];
        let end = stamp.range.end + tail.find('\n').unwrap_or(tail.len());
        if m.entities.iter().any(|e| {
            e.overlaps(&(begin..end))
                && matches!(
                    e.kind,
                    EntityType::Spoiler | EntityType::Code | EntityType::Pre(_)
                )
        }) {
            continue;
        }
        let label = m.text[stamp.range.end..end]
            .trim_start_matches(|c: char| {
                c.is_whitespace()
                    || matches!(c, ']' | ')' | '.' | '·' | '•' | '-' | '–' | '—' | '|' | ':')
            })
            .trim();
        let name = label
            .chars()
            .filter(|c| {
                !c.is_control() && !matches!(*c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
            })
            .take(85)
            .collect::<String>();
        if name.is_empty() {
            continue;
        }
        out.push(Chapter {
            ms: stamp.cue.ms,
            name,
        });
    }
    out.sort_by_key(|c| c.ms);
    out.dedup_by_key(|c| c.ms);
    if out.len() < 2 {
        out.clear();
    }
    out
}

pub(super) fn for_body(
    m: &Message,
    history: &History,
    chat: &Chat,
    local: &Local,
    prefs: &Prefs,
) -> Vec<Stamp> {
    if prefs.streamer || m.media.spoiler || !m.text.as_bytes().contains(&b':') {
        return vec![];
    }
    if playable(m).is_some() {
        return scan(m, m);
    }
    if m.media.kind != MediaKind::None
        || m.topic_parent(chat)
        || m.meta
            .reply_extra
            .as_ref()
            .is_some_and(|r| !matches!(r.origin, ReplyOrigin::Here))
    {
        return vec![];
    }
    if let Some(id) = m.reply
        && let Some(target) = history.get(id)
        && local.accepts(target, chat.kind, prefs)
    {
        return scan(m, target);
    }
    vec![]
}

impl Desk {
    pub(super) fn play_cue(&mut self, ctx: &Context, chat: ChatId, cue: Cue, prefs: &Prefs) {
        if prefs.streamer || self.obscured || self.checking_out {
            return;
        }
        let Some(m) = self
            .histories
            .get(&chat)
            .and_then(|h| h.get(cue.id))
            .filter(|m| {
                m.chat == chat
                    && playable(m).is_some_and(|duration| cue.ms < duration)
                    && m.media.object_id == cue.document
                    && self
                        .chats
                        .get(&chat)
                        .is_some_and(|c| self.local.accepts(m, c.kind, prefs))
            })
        else {
            self.notify("Медиафайл изменился или недоступен");
            return;
        };
        if matches!(m.media.kind, MediaKind::Voice | MediaKind::Music) {
            self.audio_cue(chat, cue, prefs);
        } else {
            self.watch(chat, cue.id);
            if let Some(player) = &mut self.movie {
                player.cue(ctx, cue);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn video(body: &str) -> Message {
        Message {
            chat: 101,
            id: 9,
            text: body.to_owned(),
            media: Media {
                kind: MediaKind::Video,
                object_id: 81,
                seconds: Some(3605),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        }
    }
    #[test]
    fn clocks_accept_whole_seconds_and_reject_suffixes_fractions_overflow_and_false_matches() {
        let m = video(
            "🎧 00:00, 0:09 60:04 (1:00:02) [59:59] 1:00:05 60:05 1:60 4:60:12 0:60:00 2:01.2 0.1:00 ::1:00 а2:20 01:00б 1:00x #1:10 ?t=1:23 http://x/0:00 4:4 999999999:00 4294967296:00 0:12:33:50",
        );
        let result = scan(&m, &m);
        assert_eq!(
            result.iter().map(|s| s.cue.ms).collect::<Vec<_>>(),
            [0, 9000, 3_604_000, 3_602_000, 3_599_000]
        );
        assert_eq!(&m.text[result[0].range.clone()], "00:00");
        assert_eq!(clock("999999999:11:22"), None);
        let repeated = video(&"1:05 ".repeat(200));
        assert_eq!(scan(&repeated, &repeated).len(), LIMIT);
        let huge = video(&"0:01 ".repeat(17000));
        assert!(scan(&huge, &huge).is_empty());
    }

    #[test]
    fn chapter_titles_require_distinct_times_and_skip_hidden_lines_or_code() {
        let mut m = video(
            "См. 0:59 — не глава\n• 0:20 · Вторая\n[0:00]  Первая\n0:30 — Невидимо\n0:20 Повтор\n1:05\n(0:33) \u{202e}Третья\n1:00:05 Мимо",
        );
        let i = m.text.find("Невидимо").unwrap();
        m.push_entity(Entity {
            start: i,
            end: i + 2,
            kind: EntityType::Spoiler,
        });
        assert_eq!(
            chapters(&m),
            [
                Chapter {
                    ms: 0,
                    name: "Первая".into()
                },
                Chapter {
                    ms: 20000,
                    name: "Вторая".into()
                },
                Chapter {
                    ms: 33000,
                    name: "Третья".into()
                }
            ]
        );
        assert!(chapters(&video("0:00 Раз\n0:00 Два")).is_empty());
        m.media.spoiler = true;
        assert!(chapters(&m).is_empty() && scan(&m, &m).is_empty());
    }

    #[test]
    fn entity_precedence_and_rich_text_keep_scalar_offsets_after_combined_emoji() {
        let mut m = video("🌎 день 0:02 0:03 0:04 0:05 0:06 0:07 0:08 1:04");
        for (i, kind) in [
            EntityType::Spoiler,
            EntityType::Code,
            EntityType::Pre("ru".to_owned()),
            EntityType::Mention(1),
            EntityType::Link("https://example.org".into()),
            EntityType::AutoLink("https://example.com".into()),
            EntityType::CustomEmoji(4),
        ]
        .into_iter()
        .enumerate()
        {
            let start = m.text.find(&format!("0:0{}", i + 2)).unwrap();
            m.push_entity(Entity {
                start,
                end: start + 4,
                kind,
            });
        }
        let start = m.text.find("1:04").unwrap();
        m.push_entity(Entity {
            start,
            end: start + 2,
            kind: EntityType::Bold,
        });
        let stamps = scan(&m, &m);
        assert_eq!(stamps.len(), 1);
        let prefs = Prefs::default();
        let (job, targets, _) =
            rich::layout(&m, 360., &prefs, Theme::new(&prefs), true, true, &stamps);
        assert_eq!(job.text, m.text);
        let n = m.text[..start].chars().count();
        assert_eq!(
            &targets[targets.len() - 2..],
            &[
                (n..n + 2, rich::Destination::Cue(stamps[0].cue)),
                (n + 2..n + 4, rich::Destination::Cue(stamps[0].cue))
            ]
        );
        assert_eq!(stamps[0].cue.ms, 64000);
    }

    #[test]
    fn reply_must_point_to_the_visible_local_document_and_privacy_wins() {
        let p = Prefs::default();
        let chat = Chat {
            id: 101,
            ..Default::default()
        };
        let mut h = History::default();
        let mut l = Local::default();
        let mut m = video("");
        m.media.kind = MediaKind::Voice;
        h.upsert(m);
        let mut reply = Message {
            chat: 101,
            id: 30,
            reply: Some(9),
            text: "На 02:03".into(),
            ..Default::default()
        };
        let stamps = for_body(&reply, &h, &chat, &l, &p);
        assert_eq!(
            stamps[0].cue,
            Cue {
                id: 9,
                document: 81,
                ms: 123_000
            }
        );
        reply.meta.reply_extra = Some(
            ReplyExtra {
                origin: ReplyOrigin::Unavailable,
                quote: None,
            }
            .into(),
        );
        assert!(for_body(&reply, &h, &chat, &l, &p).is_empty());
        reply.meta.reply_extra = None;
        l.hidden.insert((101, 9));
        assert!(for_body(&reply, &h, &chat, &l, &p).is_empty());
        l.hidden.clear();
        let private = Prefs {
            streamer: true,
            ..Default::default()
        };
        assert!(for_body(&reply, &h, &chat, &l, &private).is_empty());
        h.update(9, |m| m.media.expiring = true);
        assert!(for_body(&reply, &h, &chat, &l, &p).is_empty());
    }
}
