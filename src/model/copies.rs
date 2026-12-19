//! Bounded, opt-in local text copies. A copy is not a Telegram Message and
//! carries no media references, actions, URL entities or delivery state.
//! An optional attachment category is the only stored media information.
use super::*;
use std::collections::VecDeque;

const CAP: usize = 512;
const BYTE_LIMIT: usize = 2 * 1024 * 1024;
const ONE: usize = 16 * 1024;
// A text copy cannot express a URL target, custom emoji id, mention or language tag.
// Offsets are UTF-8 byte positions, bounded by the 16 KiB message limit.
const MAX_MARKS: usize = 128;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Style {
    Bold,
    Italic,
    Strike,
    Underline,
    Code,
    Quote,
}
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Mark(u16, u16, Style);
impl Mark {
    fn capture(text: &str, entity: &Entity) -> Option<Self> {
        if entity.start >= entity.end || text.get(entity.start..entity.end).is_none() {
            return None;
        }
        let style = match &entity.kind {
            EntityType::Bold => Style::Bold,
            EntityType::Italic => Style::Italic,
            EntityType::Strike => Style::Strike,
            EntityType::Underline => Style::Underline,
            EntityType::Code | EntityType::Pre(_) => Style::Code,
            EntityType::Quote | EntityType::CollapsedQuote => Style::Quote,
            _ => return None,
        };
        Some(Self(
            entity.start.try_into().ok()?,
            entity.end.try_into().ok()?,
            style,
        ))
    }
    fn expand(&self, text: &str) -> Option<Entity> {
        let (start, end) = (self.0 as usize, self.1 as usize);
        if start >= end || text.get(start..end).is_none() {
            return None;
        }
        let kind = match self.2 {
            Style::Bold => EntityType::Bold,
            Style::Italic => EntityType::Italic,
            Style::Strike => EntityType::Strike,
            Style::Underline => EntityType::Underline,
            Style::Code => EntityType::Code,
            Style::Quote => EntityType::Quote,
        };
        Some(Entity { start, end, kind })
    }
}

/// A closed set of labels. Never accept a filename, URL, thumbnail, source id,
/// waveform, duration or Telegram document reference in the local archive.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum CopyKind {
    Photo,
    Video,
    Round,
    Animation,
    Voice,
    Music,
    Sticker,
    File,
}
impl CopyKind {
    fn capture(kind: &MediaKind) -> Option<Self> {
        Some(match kind {
            MediaKind::Photo => Self::Photo,
            MediaKind::Video => Self::Video,
            MediaKind::Round => Self::Round,
            MediaKind::Animation => Self::Animation,
            MediaKind::Voice => Self::Voice,
            MediaKind::Music => Self::Music,
            MediaKind::Sticker => Self::Sticker,
            MediaKind::File => Self::File,
            _ => return None,
        })
    }
    pub fn label(self) -> &'static str {
        self.kind().label()
    }
    pub fn kind(self) -> MediaKind {
        match self {
            Self::Photo => MediaKind::Photo,
            Self::Video => MediaKind::Video,
            Self::Round => MediaKind::Round,
            Self::Animation => MediaKind::Animation,
            Self::Voice => MediaKind::Voice,
            Self::Music => MediaKind::Music,
            Self::Sticker => MediaKind::Sticker,
            Self::File => MediaKind::File,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct CopyText {
    pub chat: ChatId,
    pub id: MsgId,
    pub sender: ChatId,
    pub author: String,
    pub body: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachment: Option<CopyKind>,
    // Reuse the geometry of a visible row during its fade. Discard on restart.
    #[serde(skip)]
    pub image_aspect: Option<f32>,
    #[serde(skip)]
    pub caption_above: bool,
    // Up to ten local message numbers in display order. A single allocation
    // is shared across staggered removals. No Telegram album id or file data.
    #[serde(skip)]
    pub tile_order: Option<Arc<[MsgId]>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub marks: Vec<Mark>,
    pub time: i64,
    pub removed: i64,
    pub topic: Option<MsgId>,
    // A local same-chat link only. Never persist Telegram's embedded quote,
    // external peer id or a second copy of the target's text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_to: Option<MsgId>,
    // A restored copy should never replay the transition on startup.
    #[serde(skip)]
    pub fade_started: Option<std::time::Instant>,
}
impl CopyText {
    pub(super) fn allowed(m: &Message, chat: &Chat) -> bool {
        !m.outgoing && Self::can_preview(m, chat)
    }
    pub(crate) fn can_preview(m: &Message, chat: &Chat) -> bool {
        !m.text.trim().is_empty() && Self::eligible(m, chat)
    }
    pub(crate) fn eligible(m: &Message, chat: &Chat) -> bool {
        // Standard cloud messages only. Self-destructs, protected media,
        // service messages, bots and service accounts are never copied.
        !(m.chat != chat.id
            || !matches!(chat.kind, Kind::User | Kind::Group | Kind::Channel)
            || chat.protected
            || chat.left
            || !m.can_export()
            || m.service
            || m.failed
            || m.id <= 0
            || m.time <= 0
            || m.text.len() > ONE
            || m.media.expiring
            || m.media.spoiler
            || m.meta.via_bot.is_some()
            || matches!(chat.id, 777000 | 42777)
            || matches!(m.sender, 777000 | 42777)
            || m.entities.iter().any(|e| e.kind == EntityType::Spoiler))
    }
    #[cfg(test)]
    pub fn from_message(m: &Message, chat: &Chat, removed: i64) -> Option<Self> {
        Self::capture(m, chat, removed, false)
    }
    pub fn capture(m: &Message, chat: &Chat, removed: i64, media: bool) -> Option<Self> {
        if m.outgoing || !Self::eligible(m, chat) {
            return None;
        }
        let attachment = if media {
            CopyKind::capture(&m.media.kind)
        } else {
            None
        };
        if attachment.is_none() && m.text.trim().is_empty() {
            return None;
        }
        let topic = if chat.forum {
            Some(m.forum_topic())
        } else {
            m.thread
        };
        Some(Self {
            chat: m.chat,
            id: m.id,
            sender: m.sender,
            author: m
                .author
                .chars()
                .filter(|c| !c.is_control())
                .take(100)
                .collect(),
            body: m.text.clone(),
            attachment,
            image_aspect: attachment.and(m.media.aspect()),
            caption_above: attachment.is_some() && m.media.caption_above,
            marks: m
                .entities
                .iter()
                .filter_map(|v| Mark::capture(&m.text, v))
                .take(MAX_MARKS)
                .collect(),
            time: m.time,
            removed,
            topic,
            reply_to: m.reply.filter(|&id| {
                id > 0
                    && id < m.id
                    && !m.topic_parent(chat)
                    && m.meta
                        .reply_extra
                        .as_deref()
                        .is_none_or(|e| matches!(e.origin, ReplyOrigin::Here))
            }),
            fade_started: None,
            tile_order: None,
        })
    }
    pub fn next_tile(&self) -> Option<MsgId> {
        let order = self.tile_order.as_deref()?;
        let index = order.iter().position(|id| *id == self.id)?;
        order.get(index + 1).copied()
    }
    pub fn visible(&self, chat: &Chat, local: &Local, prefs: &Prefs) -> bool {
        self.available(chat, local, prefs)
            && (!local.filter_words(chat.kind, prefs) || local.allowed_words(&self.body))
    }
    pub fn available(&self, chat: &Chat, local: &Local, prefs: &Prefs) -> bool {
        self.chat == chat.id
            && !chat.protected
            && !chat.left
            && !prefs.streamer
            && !local.hidden.contains(&(self.chat, self.id))
            && !local.ignored.contains(&self.sender)
    }
    pub fn styles(&self) -> Vec<Entity> {
        self.marks
            .iter()
            .take(MAX_MARKS)
            .filter_map(|v| v.expand(&self.body))
            .collect()
    }
    pub fn preview(&self) -> String {
        let mut out = String::new();
        if let Some(kind) = self.attachment {
            out.push_str(kind.label());
            if !self.body.trim().is_empty() {
                out.push_str(" · ");
            }
        }
        out.extend(
            self.body
                .trim()
                .chars()
                .take(220)
                .map(|ch| if ch.is_control() { ' ' } else { ch }),
        );
        out
    }
    pub(crate) fn bytes(&self) -> usize {
        self.author.len() + self.body.len() + self.marks.len() * std::mem::size_of::<Mark>()
    }
}

#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Copies {
    pub enabled: bool,
    pub media: bool,
    items: Arc<VecDeque<Arc<CopyText>>>,
    #[serde(skip)]
    pub generation: u64,
    #[serde(skip)]
    bytes: usize,
}
impl Copies {
    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &Arc<CopyText>> {
        self.items.iter()
    }
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
    pub fn restore(&mut self) {
        self.bytes = self.items.iter().map(|v| v.bytes()).sum();
        self.trim();
    }
    fn trim(&mut self) {
        while self.items.len() > CAP || self.bytes > BYTE_LIMIT {
            if let Some(old) = Arc::make_mut(&mut self.items).pop_front() {
                self.bytes = self.bytes.saturating_sub(old.bytes())
            } else {
                self.bytes = 0;
                break;
            }
        }
    }
    pub fn record(&mut self, entry: CopyText) -> bool {
        if !self.enabled
            || self
                .items
                .iter()
                .any(|x| x.chat == entry.chat && x.id == entry.id)
        {
            return false;
        }
        self.bytes += entry.bytes();
        Arc::make_mut(&mut self.items).push_back(Arc::new(entry));
        self.trim();
        self.generation = self.generation.wrapping_add(1);
        true
    }
    pub fn erase(&mut self, chat: Option<ChatId>, id: Option<MsgId>) -> bool {
        self.retain(|v| chat.is_some_and(|c| v.chat != c) || id.is_some_and(|i| v.id != i))
    }
    pub fn erase_topic(&mut self, chat: ChatId, topic: MsgId) -> bool {
        self.retain(|v| v.chat != chat || v.topic != Some(topic))
    }
    fn retain(&mut self, keep: impl Fn(&Arc<CopyText>) -> bool) -> bool {
        if self.items.iter().all(&keep) {
            return false;
        }
        Arc::make_mut(&mut self.items).retain(keep);
        self.restore();
        self.generation = self.generation.wrapping_add(1);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> (Chat, Message) {
        (
            Chat {
                id: 15,
                ..Default::default()
            },
            Message {
                chat: 15,
                sender: 15,
                time: 123,
                id: 12,
                text: "Уже получено".into(),
                ..Default::default()
            },
        )
    }
    #[test]
    fn ordinary_incoming_only_never_ttl_spoiler_bot_protected_or_service() {
        let (chat, m) = sample();
        assert!(CopyText::from_message(&m, &chat, 155).is_some());
        for variant in [
            Message {
                outgoing: true,
                ..m.clone()
            },
            Message {
                service: true,
                ..m.clone()
            },
            Message {
                expires: Some(9999),
                ..m.clone()
            },
            Message {
                protected: true,
                ..m.clone()
            },
            Message {
                sender: 777000,
                ..m.clone()
            },
            Message {
                failed: true,
                ..m.clone()
            },
            Message { id: 0, ..m.clone() },
        ] {
            assert!(CopyText::from_message(&variant, &chat, 155).is_none());
        }
        for blocked in [
            Chat {
                left: true,
                ..chat.clone()
            },
            Chat {
                protected: true,
                ..chat.clone()
            },
            Chat {
                kind: Kind::Saved,
                ..chat.clone()
            },
            Chat {
                kind: Kind::Bot,
                ..chat.clone()
            },
        ] {
            assert!(CopyText::from_message(&m, &blocked, 155).is_none());
        }
        let mut hidden = m.clone();
        hidden.media.expiring = true;
        assert!(CopyText::from_message(&hidden, &chat, 155).is_none());
        let mut hidden = m;
        hidden.push_entity(Entity {
            start: 0,
            end: 4,
            kind: EntityType::Spoiler,
        });
        assert!(CopyText::from_message(&hidden, &chat, 155).is_none());
    }
    #[test]
    fn copy_marks_keep_safe_display_styles_but_drop_destinations_and_metadata() {
        use EntityType::*;
        let (chat, mut msg) = sample();
        for kind in [
            Bold,
            Italic,
            Strike,
            Underline,
            Pre("private-language".into()),
            CollapsedQuote,
            AutoLink("https://example.org/drop".into()),
            Link("https://example.org/drop".into()),
            CustomEmoji(123456789),
            Mention(987654321),
        ] {
            msg.push_entity(Entity {
                start: 0,
                end: msg.text.len(),
                kind,
            });
        }
        msg.push_entity(Entity {
            start: 1,
            end: msg.text.len(),
            kind: Bold,
        });
        msg.push_entity(Entity {
            start: 4,
            end: 4,
            kind: Bold,
        });
        msg.push_entity(Entity {
            start: 4,
            end: usize::MAX,
            kind: Code,
        });
        let copy = CopyText::from_message(&msg, &chat, 152).unwrap();
        let raw = serde_json::to_string(&copy).unwrap();
        for private in ["example.org", "private-language", "123456789", "987654321"] {
            assert!(!raw.contains(private));
        }
        let restored: CopyText = serde_json::from_str(&raw).unwrap();
        assert_eq!(
            restored
                .styles()
                .into_iter()
                .map(|v| v.kind)
                .collect::<Vec<_>>(),
            [Bold, Italic, Strike, Underline, Code, Quote]
        );
        let mut old = serde_json::to_value(&copy).unwrap();
        old.as_object_mut().unwrap().remove("marks");
        let old: CopyText = serde_json::from_value(old).unwrap();
        assert_eq!(old.body, copy.body);
        assert!(old.styles().is_empty());
        assert!(old.bytes() < copy.bytes());
    }
    #[test]
    fn copy_marks_are_bounded_and_invalid_unicode_ranges_are_never_used() {
        let (chat, mut msg) = sample();
        msg.text = "🚀🛰️".into();
        msg.entities = vec![
            Entity {
                start: 0,
                end: 4,
                kind: EntityType::Bold
            };
            MAX_MARKS + 1
        ]
        .into();
        let mut copy = CopyText::from_message(&msg, &chat, 152).unwrap();
        assert_eq!(copy.marks.len(), MAX_MARKS);
        copy.marks = vec![
            Mark(0, 3, Style::Bold),
            Mark(4, 0, Style::Italic),
            Mark(0, 500, Style::Strike),
        ];
        assert!(copy.styles().is_empty());
    }
    #[test]
    fn copies_are_opt_in_deduplicated_per_chat_limited_and_removable() {
        let (chat, mut m) = sample();
        let mut c = Copies::default();
        assert!(!c.record(CopyText::from_message(&m, &chat, 155).unwrap()));
        c.enabled = true;
        for i in 1..=600 {
            m.id = i;
            let a = CopyText::from_message(&m, &chat, 155).unwrap();
            assert!(c.record(a.clone()));
            assert!(!c.record(a));
        }
        assert_eq!(c.items.len(), CAP);
        let mut old = c.clone();
        let mut entry = CopyText::from_message(&m, &chat, 155).unwrap();
        entry.chat = 12;
        assert!(c.record(entry));
        assert!(c.erase(Some(15), Some(600)));
        assert!(c.iter().any(|v| v.id == 600 && v.chat == 12));
        assert_eq!(old.items.len(), CAP);
        let mut r: Copies = serde_json::from_slice(&serde_json::to_vec(&c).unwrap()).unwrap();
        r.restore();
        assert_eq!(r.bytes, c.bytes);
        r.erase(Some(15), None);
        assert_eq!(r.items.len(), 1);
        old.erase(None, None);
        assert!(old.is_empty());
        m.text = "X".repeat(ONE);
        for i in 1..=200 {
            m.id = i;
            old.record(CopyText::from_message(&m, &chat, 155).unwrap());
        }
        assert!(old.bytes <= BYTE_LIMIT && old.items.len() < 200);
    }
}

#[cfg(test)]
mod reply_links {
    use super::*;

    #[test]
    fn copy_parent_link_is_local_backward_and_never_includes_embedded_text() {
        let chat = Chat {
            id: -201,
            kind: Kind::Group,
            forum: true,
            ..Default::default()
        };
        let mut m = Message {
            chat: chat.id,
            id: 21,
            sender: 103,
            author: "Мира".into(),
            text: "Успею".into(),
            time: 130,
            thread: Some(6),
            reply: Some(18),
            ..Default::default()
        };
        let make = |msg: &Message| CopyText::from_message(msg, &chat, 145).unwrap();
        for id in [-2, 0, 6, 21, 32] {
            m.reply = Some(id);
            assert!(make(&m).reply_to.is_none());
        }
        m.reply = Some(18);
        let extra = |origin| {
            MessageFields {
                reply_extra: Some(
                    ReplyExtra {
                        origin,
                        quote: Some(
                            Quotation {
                                text: "Встроенная цитата".into(),
                                offset: 1,
                            }
                            .into(),
                        ),
                    }
                    .into(),
                ),
                ..Default::default()
            }
            .into()
        };
        m.meta = extra(ReplyOrigin::Here);
        let copy = make(&m);
        assert_eq!(copy.reply_to, Some(18));
        let mut json = serde_json::to_value(&copy).unwrap();
        assert!(!json.to_string().contains("Встроенная"));
        assert_eq!(
            serde_json::from_value::<CopyText>(json.clone())
                .unwrap()
                .reply_to,
            Some(18)
        );
        json.as_object_mut().unwrap().remove("reply_to");
        assert!(
            serde_json::from_value::<CopyText>(json)
                .unwrap()
                .reply_to
                .is_none()
        );
        for origin in [
            ReplyOrigin::Unavailable,
            ReplyOrigin::Other {
                chat: -333,
                id: Some(18),
                author: 102,
                name: "Чужой чат".into(),
            },
        ] {
            m.meta = extra(origin);
            let value = serde_json::to_string(&make(&m)).unwrap();
            assert!(
                !value.contains("reply_to")
                    && !value.contains("Встроенная")
                    && !value.contains("Чужой")
                    && !value.contains("-333")
            );
        }
    }
}

#[cfg(test)]
mod attachments {
    use super::*;

    fn sample(kind: MediaKind) -> (Chat, Message) {
        let c = Chat {
            id: 700,
            ..Default::default()
        };
        let m = Message {
            chat: c.id,
            id: 22,
            sender: 700,
            time: 5000,
            media: Media {
                kind,
                title: "private-name.jpg".into(),
                object_id: 91734652108,
                resolution: [811, 413],
                seconds: Some(837),
                thumb: Some(vec![48, 98, 182, 59, 71].into()),
                waveform: Some(vec![13, 19, 41, 99, 101].into()),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        };
        (c, m)
    }
    #[test]
    fn no_media_identity_or_payload_enters_serialized_copies() {
        for kind in [
            MediaKind::Photo,
            MediaKind::Video,
            MediaKind::Sticker,
            MediaKind::Animation,
            MediaKind::Music,
            MediaKind::Round,
            MediaKind::Voice,
            MediaKind::File,
        ] {
            let (c, m) = sample(kind.clone());
            assert!(CopyText::capture(&m, &c, 5010, false).is_none());
            assert!(!CopyText::allowed(&m, &c));
            let copy = CopyText::capture(&m, &c, 5010, true).unwrap();
            assert_eq!(copy.preview(), kind.label());
            assert!(copy.body.is_empty());
            let data = serde_json::to_string(&copy).unwrap();
            for value in [
                "private-name",
                "91734652108",
                "thumb",
                "resolution",
                "waveform",
                "seconds",
                "title",
                "object_id",
                "48,98",
                "13,19",
                "837",
            ] {
                assert!(!data.contains(value), "{value}");
            }
            let loaded: CopyText = serde_json::from_str(&data).unwrap();
            assert_eq!(loaded.preview(), kind.label());
        }
        let old: Copies = serde_json::from_str(r#"{"enabled":true,"items":[]}"#).unwrap();
        assert!(old.enabled && !old.media);
    }
    #[test]
    fn separate_preference_keeps_the_existing_caption_policy() {
        let (c, mut m) = sample(MediaKind::Photo);
        m.text = "Вид с моста".into();
        let bare = CopyText::capture(&m, &c, 5010, false).unwrap();
        assert!(bare.attachment.is_none());
        assert_eq!(bare.preview(), "Вид с моста");
        let extended = CopyText::capture(&m, &c, 5010, true).unwrap();
        assert_eq!(extended.preview(), "Фотография · Вид с моста");
        assert_eq!(extended.body, bare.body);
        for kind in [
            MediaKind::None,
            MediaKind::Contact,
            MediaKind::Location,
            MediaKind::Web,
            MediaKind::Poll,
            MediaKind::Other,
        ] {
            let (c, m) = sample(kind);
            assert!(CopyText::capture(&m, &c, 5010, true).is_none());
        }
    }
}
