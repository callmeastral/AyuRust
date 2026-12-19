mod attention;
mod calls;
pub use calls::*;
mod group;
mod moderation;
mod posting;
pub use group::*;
pub use posting::*;
mod roster;
pub use attention::*;
pub use moderation::*;
pub use roster::*;
mod formatting;
pub(crate) mod playback;
mod privacy;
mod stories;
pub use stories::*;
mod cross_reply;
mod delivery;
pub use cross_reply::CrossReply;
mod scheduling;
mod tones;
use crate::settings::Prefs;
use chrono::{DateTime, TimeZone};
pub use delivery::Delivery;
pub use privacy::*;
pub use scheduling::*;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use unicode_segmentation::UnicodeSegmentation;

pub type ChatId = i64;
pub type MsgId = i32;
pub type Ticket = u64;

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug, Serialize, Deserialize)]
pub enum Kind {
    #[default]
    User,
    Bot,
    Group,
    Channel,
    Saved,
}
impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Self::User => "Личный чат",
            Self::Bot => "Бот",
            Self::Group => "Группа",
            Self::Channel => "Канал",
            Self::Saved => "Личное облако",
        }
    }
    pub fn reaction_slot(self) -> usize {
        match self {
            Self::Group => 1,
            Self::Channel => 2,
            _ => 0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NotifyRule {
    pub until: Option<i32>,
    pub show: Option<bool>,
    pub sound: Option<bool>,
}
impl NotifyRule {
    pub fn with_defaults(self, d: Self) -> Self {
        Self {
            until: self.until.or(d.until),
            show: self.show.or(d.show),
            sound: self.sound.or(d.sound),
        }
    }
    pub fn muted(self, now: i64) -> bool {
        self.until.is_some_and(|t| i64::from(t) > now)
    }
}
mod paper;
pub use paper::*;
mod theme;
pub use theme::*;
mod reaction_rules;
pub use reaction_rules::*;
mod effects;
pub use effects::*;
mod accents;
pub use accents::*;
mod emoji_status;
pub use emoji_status::*;

/// Enough context to reapply local filters to an already truncated sidebar
/// preview, even for a chat that has never been opened on this computer.
#[derive(Clone, Copy, Debug, Default)]
pub struct PreviewSource {
    pub sender: ChatId,
    pub outgoing: bool,
    pub shortened: bool,
}
impl From<&Message> for PreviewSource {
    fn from(m: &Message) -> Self {
        Self {
            sender: m.sender,
            outgoing: m.outgoing,
            shortened: m.text.len() > PREVIEW_LIMIT && m.text.chars().nth(PREVIEW_LIMIT).is_some(),
        }
    }
}
const PREVIEW_LIMIT: usize = 170;
#[derive(Clone, Default, Debug)]
pub struct Chat {
    pub id: ChatId,
    pub kind: Kind,
    pub title: String,
    pub username: String,
    pub inline_hint: Option<String>,
    pub info: String,
    pub online: bool,
    pub photo_id: Option<i64>,
    pub preview: String,
    pub preview_source: PreviewSource,
    pub preview_expires: Option<i64>,
    pub time: i64,
    pub last_id: MsgId,
    pub unread: u32,
    pub alerts: AlertCounts,
    pub read_in: MsgId,
    pub read_out: MsgId,
    pub pinned: bool,
    pub pin_slot: u32,
    pub premium: bool,
    pub emoji_status: Option<StatusEmoji>,
    pub paint: Option<Arc<PeerPaint>>,
    pub warning: Option<PeerWarning>,
    pub archived: bool,
    pub muted: bool,
    pub notify: NotifyRule,
    pub locked: bool,
    pub protected: bool,
    pub verified: bool,
    pub contact: bool,
    pub left: bool,
    pub can_invite: bool,
    pub can_manage: bool,
    pub staff: Staff,
    pub posting: Posting,
    pub can_delete: bool,
    pub forum: bool,
    pub allow_comments: bool,
    pub room_active: bool,
    pub autotranslation: bool,
    pub search_key: Arc<str>,
}
impl Chat {
    pub fn indexed(mut self) -> Self {
        self.search_key = format!("{} @{} {}", self.title, self.username, self.id)
            .to_lowercase()
            .into();
        self
    }
    pub fn label(&self, streamer: bool) -> String {
        if streamer {
            format!(
                "{} · {:04}",
                self.kind.label(),
                self.id.unsigned_abs() % 10000
            )
        } else {
            self.title.clone()
        }
    }
    pub fn initials(&self) -> String {
        initials(&self.title)
    }
    pub fn apply_preview(&mut self, msg: &Message) {
        if (msg.time, msg.id) > (self.time, self.last_id) || msg.id == self.last_id {
            self.last_id = msg.id;
            self.time = msg.time;
            self.preview = msg.preview();
            self.preview_source = msg.into();
            self.preview_expires = msg.expires;
        }
    }
}

pub fn initials(title: &str) -> String {
    title
        .split_whitespace()
        .filter_map(|part| {
            part.graphemes(true)
                .find(|g| g.chars().any(char::is_alphanumeric))
        })
        .take(2)
        .collect::<String>()
        .to_uppercase()
}

#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub enum MediaKind {
    #[default]
    None,
    Photo,
    Video,
    Round,
    Animation,
    Voice,
    Music,
    Sticker,
    File,
    Contact,
    Location,
    Poll,
    Web,
    Other,
}
impl MediaKind {
    pub fn label(&self) -> &'static str {
        match self {
            Self::None => "",
            Self::Photo => "Фотография",
            Self::Video => "Видео",
            Self::Round => "Видеосообщение",
            Self::Animation => "GIF",
            Self::Voice => "Голосовое сообщение",
            Self::Music => "Музыка",
            Self::Sticker => "Стикер",
            Self::File => "Документ",
            Self::Contact => "Контакт",
            Self::Location => "Геопозиция",
            Self::Poll => "Опрос",
            Self::Web => "Ссылка",
            Self::Other => "Вложение",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InlineTarget {
    User,
    Bot,
    SameBot,
    Group,
    Supergroup,
    Channel,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyAction {
    Link(String),
    Callback(Vec<u8>),
    Copy(String),
    User(ChatId),
    Draft(String),
    Query {
        query: String,
        same: bool,
        targets: Vec<InlineTarget>,
    },
    Poll(Option<bool>),
    Unavailable(&'static str),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BotKey {
    pub title: String,
    pub action: KeyAction,
    pub color: u8,
}
pub type BotBoard = Vec<Vec<BotKey>>;

mod polls;
pub use polls::*;

#[derive(Debug, Clone, PartialEq)]
pub struct AudioInfo {
    pub document: i64,
    pub name: String,
}
#[derive(Default, Debug, Clone, PartialEq)]
pub struct Media {
    pub object_id: i64,
    pub audio: Option<Arc<AudioInfo>>,
    pub kind: MediaKind,
    pub resolution: [u16; 2],
    pub title: String,
    pub size: usize,
    pub seconds: Option<u32>,
    pub spoiler: bool,
    pub expiring: bool,
    pub web: Option<Box<WebCard>>,
    pub thumb: Option<Arc<[u8]>>,
    pub survey: Option<Arc<Survey>>,
    pub waveform: Option<Arc<[u8]>>,
    pub sample_sticker: Option<i64>,
    pub animated_sticker: bool,
    pub caption_above: bool,
}
impl Media {
    pub fn animation_id(&self) -> Option<i64> {
        (self.kind == MediaKind::Sticker
            && self.animated_sticker
            && self.object_id != 0
            && !self.expiring
            && !self.spoiler)
            .then_some(self.object_id)
    }
    pub fn aspect(&self) -> Option<f32> {
        let [w, h] = self.resolution;
        (w > 0 && h > 0).then(|| w as f32 / h as f32)
    }
    pub fn is_file(&self) -> bool {
        matches!(
            self.kind,
            MediaKind::Photo
                | MediaKind::Video
                | MediaKind::Round
                | MediaKind::File
                | MediaKind::Music
                | MediaKind::Voice
                | MediaKind::Sticker
                | MediaKind::Animation
        )
    }
    pub fn label(&self) -> &str {
        if let Some(a) = &self.audio
            && !a.name.is_empty()
        {
            return &a.name;
        }
        if self.title.is_empty() {
            self.kind.label()
        } else {
            &self.title
        }
    }
    pub fn size_text(&self) -> String {
        if self.size == 0 {
            String::new()
        } else if self.size < 1024 {
            format!("{} Б", self.size)
        } else if self.size < 1024 * 1024 {
            format!("{:.0} КБ", self.size as f64 / 1024.)
        } else {
            format!("{:.1} МБ", self.size as f64 / 1_048_576.)
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EntityType {
    Bold,
    Italic,
    Strike,
    Underline,
    Code,
    Spoiler,
    Link(String),
    Quote,
    AutoLink(String),
    Pre(String),
    CollapsedQuote,
    CustomEmoji(i64),
    Mention(ChatId),
}
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Entity {
    pub start: usize,
    pub end: usize,
    pub kind: EntityType,
}

mod revisions;
pub(crate) use revisions::Revisions;
mod copies;
pub(crate) use copies::{Copies, CopyKind, CopyText};
mod media;
mod metadata;
pub use metadata::{MessageFields, MessageMetadata};
mod web;
pub use web::*;
mod reactions;
pub use media::MessageMedia;
pub use reactions::*;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Message {
    pub chat: ChatId,
    pub id: MsgId,
    pub sender: ChatId,
    pub author: Arc<str>,
    pub ink: Option<Arc<PeerInk>>,
    pub text: String,
    pub time: i64,
    pub outgoing: bool,
    pub service: bool,
    pub non_topic_reply: bool,
    pub edit_time: Option<i64>,
    /// Only local targets share this chat’s message index.
    pub reply: Option<MsgId>,
    pub forward: Arc<str>,
    pub meta: MessageMetadata,
    pub media: MessageMedia,
    /// Stored messages are snapshots. Resizable lists live in drafts and
    /// reaction updates, which replace these immutable-length arrays as a unit.
    pub entities: Box<[Entity]>,
    pub reactions: Box<[Reaction]>,
    pub attention: Attention,
    pub list_reactions: bool,
    pub reactions_as_tags: bool,
    pub views: Option<i32>,
    pub replies: Option<i32>,
    pub comments: bool,
    pub thread: Option<MsgId>,
    pub pinned: bool,
    pub protected: bool,
    pub silent_delivery: bool,
    pub expires: Option<i64>,
    pub failed: bool,
}
impl Message {
    #[cfg(test)]
    pub(crate) fn push_entity(&mut self, span: Entity) {
        let mut entities = std::mem::take(&mut self.entities).into_vec();
        entities.push(span);
        self.entities = entities.into();
    }
    pub(crate) fn clip_document(&self) -> Option<i64> {
        let media = &self.media;
        (self.id > 0
            && self.expires.is_none()
            && !media.spoiler
            && !media.expiring
            && media.object_id != 0
            && matches!(
                media.kind,
                MediaKind::Animation | MediaKind::Video | MediaKind::Round
            )
            && (1..=crate::video::AUTO_BYTES).contains(&media.size)
            && media
                .seconds
                .is_none_or(|s| s <= crate::video::AUTO_MS / 1000)
            && media.resolution.iter().all(|&v| v <= 1920))
        .then_some(media.object_id)
    }
    /// In forum supergroups an ordinary reply belongs to General. Its
    /// reply-to message ID must not be interpreted as a topic ID.
    pub fn forum_topic(&self) -> MsgId {
        if self.non_topic_reply {
            1
        } else {
            self.thread.filter(|&v| v > 0).unwrap_or(1)
        }
    }
    /// Posting in a forum topic uses its root as the MTProto reply target.
    /// This routes the message. Keep an explicitly selected quotation visible.
    pub fn topic_parent(&self, chat: &Chat) -> bool {
        chat.forum
            && self.chat == chat.id
            && !self.non_topic_reply
            && self
                .reply
                .is_some_and(|id| id > 0 && self.thread == Some(id))
            && self
                .meta
                .reply_extra
                .as_deref()
                .is_none_or(|e| e.quote.is_none() && matches!(e.origin, ReplyOrigin::Here))
    }
    pub fn in_thread(&self, top: MsgId, known: impl FnOnce(MsgId) -> bool) -> bool {
        if let Some(parent) = self.thread
            && (!self.non_topic_reply || parent == 1 || self.reply != Some(parent))
        {
            return parent == top;
        }
        self.thread == Some(top) || self.reply.is_some_and(|id| id == top || known(id))
    }
    pub fn preview(&self) -> String {
        self.preview_text(self.outgoing)
    }
    pub fn body_preview(&self) -> String {
        self.preview_text(false)
    }
    fn preview_text(&self, prefix: bool) -> String {
        if self.media.expiring {
            return "Временное сообщение".into();
        }
        if self.media.spoiler || self.entities.iter().any(|e| e.kind == EntityType::Spoiler) {
            return "Скрытое содержимое".into();
        }
        let text = if self.text.is_empty() {
            self.media.label()
        } else {
            self.text.as_str()
        };
        let mut result: String = text
            .chars()
            .take(PREVIEW_LIMIT)
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        if prefix {
            result.insert_str(0, "Вы: ");
        }
        result
    }
    pub fn can_delete(&self, chat: &Chat) -> bool {
        self.chat == chat.id
            && self.meta.pending.is_none()
            && self.id > 0
            && (self.outgoing || matches!(chat.kind, Kind::Saved | Kind::User) || chat.can_delete)
    }
    pub fn can_export(&self) -> bool {
        !self.protected
            && !self.media.expiring
            && self.expires.is_none()
            && self.meta.pending.is_none()
    }
}

/// Draft files stay local until Send. The clipboard variant has no disk path.
#[derive(Clone)]
pub struct Upload {
    pub id: u64,
    pub name: PathBuf,
    pub paste: Option<Arc<eframe::egui::ColorImage>>,
    pub(crate) adjustment: Option<Box<crate::photo::Edit>>,
}
impl Upload {
    pub fn disk(path: PathBuf) -> Self {
        Self {
            id: rand::random(),
            name: path,
            paste: None,
            adjustment: None,
        }
    }
    pub fn clipboard(image: Arc<eframe::egui::ColorImage>) -> Self {
        Self {
            id: rand::random(),
            name: format!(
                "Screenshot-{}.png",
                chrono::Local::now().format("%Y%m%d-%H%M%S")
            )
            .into(),
            paste: Some(image),
            adjustment: None,
        }
    }
    pub fn label(&self) -> String {
        if self.adjustment.is_some() {
            let stem = self.name.file_stem().unwrap_or_default().to_string_lossy();
            return format!("{stem}-edit.png");
        }
        self.name
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    }
    fn has_extension(&self, options: &[&str]) -> bool {
        self.name
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|ext| options.iter().any(|v| ext.eq_ignore_ascii_case(v)))
    }
    pub fn is_photo(&self) -> bool {
        self.has_extension(&["jpg", "jpeg", "png", "webp"])
    }
    pub fn is_movie(&self) -> bool {
        self.paste.is_none() && self.has_extension(&["mp4", "m4v"])
    }
}
impl std::fmt::Debug for Upload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.paste.is_some() {
            "Clipboard image"
        } else {
            "File"
        })
    }
}

/// A caption-only edit keeps the original media and can intentionally
/// remove all text. Never turn a missing or replaced attachment into a post.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptionTarget {
    pub chat: ChatId,
    pub id: MsgId,
    pub kind: MediaKind,
    media: i64,
    edited: Option<i64>,
    album: Option<i64>,
}
impl CaptionTarget {
    pub fn of(m: &Message) -> Option<Self> {
        if !m.outgoing
            || m.id <= 0
            || m.meta.pending.is_some()
            || m.media.expiring
            || m.service
            || !matches!(
                m.media.kind,
                MediaKind::Photo | MediaKind::Video | MediaKind::Animation
            )
        {
            return None;
        }
        Some(Self {
            chat: m.chat,
            id: m.id,
            kind: m.media.kind.clone(),
            media: m.media.object_id,
            edited: m.edit_time,
            album: m.meta.album,
        })
    }
    pub fn matches(&self, m: &Message) -> bool {
        Self::of(m).as_ref() == Some(self)
    }
}

#[derive(Default, Clone, Debug)]
pub struct Draft {
    pub delivery: Option<Arc<Delivery>>,
    pub effect: Option<EffectId>,
    pub text: String,
    pub entities: Vec<Entity>,
    pub no_preview: bool,
    pub web_choice: Option<Box<PreviewChoice>>,
    pub reply: Option<MsgId>,
    pub quote: Option<Arc<Quotation>>,
    pub edit: Option<MsgId>,
    pub caption_target: Option<Box<CaptionTarget>>,
    pub caption_above: bool,
    pub files: Vec<Upload>,
    pub thread: Option<MsgId>,
    pub forum: bool,
    pub as_files: bool,
    pub spoiler: bool,
    pub silent: bool,
    pub scheduled: Option<i64>,
    pub repeat: Option<i32>,
}

/// Ordinary replies only use Message::reply, so the metadata of an
/// external or quoted reply does not increase the size of each history row.
#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub enum ReplyOrigin {
    #[default]
    Here,
    Other {
        chat: ChatId,
        id: Option<MsgId>,
        author: ChatId,
        name: String,
    },
    Unavailable,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplyExtra {
    pub origin: ReplyOrigin,
    pub quote: Option<Arc<Quotation>>,
}
impl ReplyExtra {
    pub fn quoted(quote: &Option<Arc<Quotation>>) -> Option<Arc<Self>> {
        quote.as_ref().map(|q| {
            Arc::new(Self {
                origin: ReplyOrigin::Here,
                quote: Some(q.clone()),
            })
        })
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quotation {
    pub text: String,
    pub offset: i32,
}
impl Quotation {
    pub fn select(
        original: &str,
        a: usize,
        b: usize,
        selected: &str,
    ) -> Result<Arc<Self>, &'static str> {
        let lo = a.min(b);
        let hi = a.max(b);
        if lo == hi || selected.trim().is_empty() {
            return Err("Выделите часть сообщения");
        }
        if hi - lo > 1024 {
            return Err("Цитата не должна превышать 1024 символов");
        }
        if !original.chars().skip(lo).take(hi - lo).eq(selected.chars()) {
            return Err("Видимый текст отличается от оригинала. Выделите фрагмент заново");
        }
        let offset = original
            .chars()
            .take(lo)
            .map(char::len_utf16)
            .sum::<usize>();
        let offset = i32::try_from(offset).map_err(|_| "Цитата за пределами сообщения")?;
        Ok(Arc::new(Self {
            text: selected.to_owned(),
            offset,
        }))
    }
    pub fn matches(&self, text: &str) -> bool {
        self.offset >= 0
            && text
                .encode_utf16()
                .skip(self.offset as usize)
                .take(self.text.encode_utf16().count())
                .eq(self.text.encode_utf16())
    }
    pub fn preview(&self) -> String {
        let text: String = self
            .text
            .chars()
            .take(160)
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        format!("«{text}»")
    }
}
#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub struct ReplyTarget {
    pub id: Option<MsgId>,
    pub topic: Option<MsgId>,
    pub quote: Option<Arc<Quotation>>,
}

impl ReplyTarget {
    pub fn new(reply: Option<MsgId>, thread: Option<MsgId>, forum: bool) -> Self {
        let id = reply.or(thread.filter(|&v| !forum || v != 1));
        let topic = thread.filter(|&v| forum && v != 1 && id != Some(v));
        Self {
            id,
            topic,
            quote: None,
        }
    }
}
impl Draft {
    pub fn caption_first(&self) -> bool {
        self.caption_above
            && !self.text.trim().is_empty()
            && (self.send_media() || self.caption_target.is_some())
    }
    pub fn can_group_media(&self) -> bool {
        !self.files.is_empty()
            && self
                .files
                .iter()
                .all(|file| file.is_photo() || file.is_movie())
    }
    pub fn send_media(&self) -> bool {
        !self.as_files && self.can_group_media()
    }
    pub fn photos(&self) -> bool {
        !self.as_files && !self.files.is_empty() && self.files.iter().all(Upload::is_photo)
    }
    pub fn target(&self) -> ReplyTarget {
        self.in_thread(self.thread, self.forum)
    }
    pub fn in_thread(&self, thread: Option<MsgId>, forum: bool) -> ReplyTarget {
        let mut target = ReplyTarget::new(self.reply, thread, forum);
        if self.reply.is_some() {
            target.quote = self.quote.clone();
        }
        target
    }
    pub fn unreply(&mut self) {
        self.reply = None;
        self.quote = None;
    }
    pub fn empty(&self) -> bool {
        self.text.trim().is_empty() && self.files.is_empty() && self.caption_target.is_none()
    }
    pub fn validate(&self, now: i64) -> Result<(), &'static str> {
        if self.empty() {
            return Err("Напишите сообщение или прикрепите файл");
        }
        if self.effect.is_some()
            && (self.edit.is_some()
                || self.thread.is_some()
                || self.forum
                || self.caption_target.is_some())
        {
            return Err("Эффекты доступны для новых сообщений в личных чатах");
        }
        self.visible_entities()?;
        if let Some(target) = &self.caption_target
            && (self.edit != Some(target.id) || self.web_choice.is_some())
        {
            return Err("Откройте вложение для редактирования ещё раз");
        }
        let max = if self.files.is_empty() && self.caption_target.is_none() {
            4096
        } else {
            1024
        };
        if self.text.chars().count() > max {
            return Err(if max == 4096 {
                "Длина сообщения больше 4096 символов"
            } else {
                "Подпись длиннее 1024 символов"
            });
        }
        if self.spoiler && !self.files.is_empty() && !self.send_media() {
            return Err(
                "Вложения нельзя скрыть в режиме файлов. Откройте вложения и проверьте спойлер",
            );
        }
        if self.files.len() > 10 {
            return Err("Можно отправить до 10 вложений за раз");
        }
        if self.edit.is_some() && (!self.files.is_empty() || self.scheduled.is_some()) {
            return Err("При редактировании можно менять только текст");
        }
        if let Some(date) = self.scheduled {
            validate_time(date, now)?;
        }
        if let Some(period) = self.repeat {
            if self.files.len() > 1
                || self.scheduled.is_none()
                || self.scheduled == Some(WHEN_ONLINE)
            {
                return Err("Для повтора укажите дату одного сообщения");
            }
            if period == 0 || !INTERVALS.iter().any(|v| v.0 == period) {
                return Err("Недопустимый интервал повтора");
            }
        }
        Ok(())
    }
}

#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Local {
    pub owner: ChatId,
    pub(crate) copies: Copies,
    pub(crate) revisions: Revisions,
    pub stay_connected: bool,
    pub(crate) playback: playback::Playback,
    pub translation_language: String,
    pub translate_chats: HashMap<ChatId, String>,
    pub translate_excluded: HashSet<String>,
    pub drafts: HashMap<ChatId, String>,
    pub outbox: Vec<Arc<Delivery>>,
    pub retries: HashMap<String, Arc<Delivery>>,
    pub cloud_drafts: bool,
    pub formats: HashMap<ChatId, Vec<Entity>>,
    pub thread_formats: HashMap<String, Vec<Entity>>,
    pub quick_custom: Option<i64>,
    pub draft_effects: HashMap<ChatId, EffectId>,
    pub no_preview_drafts: HashSet<ChatId>,
    pub no_preview_topics: HashSet<String>,
    pub preview_choices: HashMap<String, PreviewChoice>,
    pub paused_drafts: HashSet<ChatId>,
    pub thread_drafts: HashMap<String, String>,
    pub favorites: HashSet<ChatId>,
    pub hidden: HashSet<(ChatId, MsgId)>,
    pub ignored: HashSet<ChatId>,
    pub keywords: Vec<String>,
    pub groups: Vec<Folder>,
    pub recent_emoji: Vec<String>,
    pub(crate) emoji_tones: HashMap<String, String>,
    pub aliases: HashMap<ChatId, String>,
    pub styles: HashMap<ChatId, crate::settings::ChatStyle>,
}
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Folder {
    pub title: String,
    pub peers: HashSet<ChatId>,
}

/// A Telegram filter. Explicit inclusion takes priority over dynamic criteria.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CloudFolder {
    pub shared: bool,
    pub id: i32,
    pub title: String,
    pub contacts: bool,
    pub strangers: bool,
    pub groups: bool,
    pub channels: bool,
    pub bots: bool,
    pub skip_muted: bool,
    pub skip_read: bool,
    pub skip_archived: bool,
    pub pinned: Vec<ChatId>,
    pub included: HashSet<ChatId>,
    pub excluded: HashSet<ChatId>,
}
impl CloudFolder {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.shared {
            return Err("Общие папки доступны только для просмотра");
        }
        if self.title.trim().is_empty() {
            return Err("Введите название папки");
        }
        if self.title.chars().count() > 12 {
            return Err("В названии допустимо до 12 символов");
        }
        if !self.contacts
            && !self.strangers
            && !self.groups
            && !self.channels
            && !self.bots
            && self.pinned.is_empty()
            && self.included.is_empty()
        {
            return Err("Добавьте чаты или выберите хотя бы один тип");
        }
        if !self.included.is_disjoint(&self.excluded)
            || self.pinned.iter().any(|id| self.excluded.contains(id))
        {
            return Err("Чат одновременно добавлен и исключён");
        }
        Ok(())
    }
    pub fn next_id(folders: &[Self]) -> Option<i32> {
        (2..=255).find(|&id| folders.iter().all(|f| f.id != id))
    }
    pub fn accepts(&self, c: &Chat) -> bool {
        if self.excluded.contains(&c.id) {
            return false;
        }
        if self.pinned.contains(&c.id) || self.included.contains(&c.id) {
            return true;
        }
        if self.skip_muted && c.muted
            || self.skip_read && c.unread == 0
            || self.skip_archived && c.archived
        {
            return false;
        }
        match c.kind {
            Kind::User => {
                if c.contact {
                    self.contacts
                } else {
                    self.strangers
                }
            }
            Kind::Group => self.groups,
            Kind::Bot => self.bots,
            Kind::Channel => self.channels,
            Kind::Saved => false,
        }
    }
}

impl Local {
    pub fn accepts(&self, msg: &Message, kind: Kind, prefs: &Prefs) -> bool {
        if msg.outgoing {
            return !self.hidden.contains(&(msg.chat, msg.id))
                && !self.ignored.contains(&msg.sender);
        }
        self.accepts_text(msg.chat, msg.id, msg.sender, &msg.text, kind, prefs)
    }
    pub(crate) fn accepts_text(
        &self,
        chat: ChatId,
        id: MsgId,
        sender: ChatId,
        body: &str,
        kind: Kind,
        prefs: &Prefs,
    ) -> bool {
        !self.hidden.contains(&(chat, id))
            && !self.ignored.contains(&sender)
            && (!self.filter_words(kind, prefs) || self.allowed_words(body))
    }
    pub(crate) fn filter_words(&self, kind: Kind, prefs: &Prefs) -> bool {
        prefs.filters_enabled
            && !self.keywords.is_empty()
            && (prefs.filter_private || matches!(kind, Kind::Group | Kind::Channel))
    }
    pub(crate) fn allowed_words(&self, body: &str) -> bool {
        let lower = body.to_lowercase();
        !self
            .keywords
            .iter()
            .any(|k| !k.trim().is_empty() && lower.contains(k))
    }
    pub fn add_keyword(&mut self, s: &str) -> bool {
        let k = s.trim().to_lowercase();
        if k.is_empty() || k.len() > 256 || self.keywords.contains(&k) || self.keywords.len() >= 256
        {
            return false;
        }
        self.keywords.push(k);
        true
    }
    pub fn remember_emoji(&mut self, s: &str) {
        self.recent_emoji.retain(|v| v != s);
        self.recent_emoji.insert(0, s.to_owned());
        self.recent_emoji.truncate(16);
    }
}

pub fn local_time(stamp: i64) -> DateTime<chrono::Local> {
    chrono::Local
        .timestamp_opt(stamp, 0)
        .single()
        .unwrap_or_else(|| DateTime::UNIX_EPOCH.with_timezone(&chrono::Local))
}
pub fn time_label(stamp: i64, seconds: bool) -> String {
    local_time(stamp)
        .format(if seconds { "%H:%M:%S" } else { "%H:%M" })
        .to_string()
}

pub fn day_label(stamp: i64, now: i64) -> String {
    const MONTHS: [&str; 12] = [
        "января",
        "февраля",
        "марта",
        "апреля",
        "мая",
        "июня",
        "июля",
        "августа",
        "сентября",
        "октября",
        "ноября",
        "декабря",
    ];
    use chrono::Datelike;
    let stamp = local_time(stamp).date_naive();
    let today = local_time(now).date_naive();
    match (today - stamp).num_days() {
        0 => "Сегодня".into(),
        1 => "Вчера".into(),
        _ if stamp.year() == today.year() => {
            format!("{} {}", stamp.day(), MONTHS[stamp.month0() as usize])
        }
        _ => format!(
            "{} {} {}",
            stamp.day(),
            MONTHS[stamp.month0() as usize],
            stamp.year()
        ),
    }
}

pub fn clean_text(s: &str) -> String {
    let mut count = 0;
    s.chars().filter(|c|{
        if matches!(*c,'\u{0300}'..='\u{036f}'|'\u{1ab0}'..='\u{1aff}'|'\u{1dc0}'..='\u{1dff}'|'\u{20d0}'..='\u{20ff}'|'\u{fe20}'..='\u{fe2f}') {
            count+=1;
            count<=2
        } else {count=0;true}
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filters_respect_dialog_scope() {
        let mut local = Local::default();
        let prefs = Prefs::default();
        let message = Message {
            chat: 1,
            id: 2,
            text: "Внимание, РЕКЛАМА".into(),
            ..Default::default()
        };
        assert!(local.add_keyword("  реклама  "));
        assert!(!local.add_keyword("РЕКЛАМА"));
        assert!(!local.accepts(&message, Kind::Channel, &prefs));
        assert!(local.accepts(&message, Kind::User, &prefs));
        local.hidden.insert((1, 2));
        assert!(!local.accepts(&message, Kind::User, &prefs));
    }

    #[test]
    fn previews_respect_spoilers_and_protected_media() {
        let m = Message {
            text: "секрет".into(),
            media: Media {
                spoiler: true,
                ..Default::default()
            }
            .into(),
            protected: true,
            ..Default::default()
        };
        assert!(!m.preview().contains("секрет"));
        assert!(!m.can_export());
        assert_eq!(initials("Марина Зорина"), "МЗ");
        assert_eq!(initials("Проект «Север»"), "ПС");
        assert_eq!(initials("✨ École #Мир"), "ÉМ");
    }
    #[test]
    fn scheduled_validation() {
        let mut d = Draft {
            text: "Добрый день".into(),
            scheduled: Some(500),
            ..Default::default()
        };
        assert!(d.validate(200).is_ok());
        assert!(d.validate(499).is_err());
        d.text = " ".into();
        assert!(d.validate(0).is_err());
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Identity {
    pub first: String,
    pub last: String,
    pub bio: String,
    pub username: String,
    pub photo: Option<i64>,
}
impl Identity {
    pub fn name(&self) -> String {
        format!("{} {}", self.first, self.last).trim().to_owned()
    }
    pub fn validate_name(&self) -> Result<(), &'static str> {
        if self.first.trim().is_empty() {
            return Err("Укажите имя");
        }
        if self.first.chars().count() > 64 || self.last.chars().count() > 64 {
            return Err("В каждом поле имени допустимо до 64 символов");
        }
        if self.bio.chars().count() > 140 {
            return Err("Сократите описание до 140 символов");
        }
        Ok(())
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChatChange {
    Title(String),
    About(String),
    Timer(i32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Crop {
    pub x: u32,
    pub y: u32,
    pub size: u32,
}
impl Crop {
    pub fn square(width: usize, height: usize, zoom: f32, offset: [f32; 2]) -> Self {
        let size = ((width.min(height) as f32 / zoom.clamp(1., 6.)).round() as u32).max(1);
        let start = |length: usize, t: f32| {
            let border = (length as u32).saturating_sub(size);
            (border as f32 * 0.5 + t * size as f32)
                .round()
                .clamp(0., border as f32) as u32
        };
        Self {
            x: start(width, offset[0]),
            y: start(height, offset[1]),
            size,
        }
    }
    pub fn jpeg(self, source: &eframe::egui::ColorImage) -> anyhow::Result<Vec<u8>> {
        let [w, h] = source.resolution();
        let Self { x, y, size } = self;
        anyhow::ensure!(
            (32..=4096).contains(&size)
                && x as u64 + size as u64 <= w as u64
                && y as u64 + size as u64 <= h as u64,
            "Проверьте границы фотографии"
        );
        let pixels = image::RgbImage::from_fn(size, size, |col, row| {
            let p = source[((col + x) as usize, (row + y) as usize)];
            let a = 255 - p.a();
            image::Rgb([
                p.r().saturating_add(a),
                p.g().saturating_add(a),
                p.b().saturating_add(a),
            ])
        });
        let pixels = if size > 1024 {
            image::imageops::resize(&pixels, 1024, 1024, image::imageops::FilterType::Lanczos3)
        } else {
            pixels
        };
        let mut buf = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, 93).encode_image(&pixels)?;
        Ok(buf)
    }
}

pub fn valid_handle(s: &str) -> bool {
    s.is_empty()
        || ((5..=32).contains(&s.len())
            && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
}

#[cfg(test)]
mod portrait_tests {
    use super::*;
    use eframe::egui::{Color32, ColorImage};
    #[test]
    fn crop_bounds_and_pixels_match_preview() {
        let mut im = ColorImage::new([160, 80], vec![Color32::BLUE; 160 * 80]);
        for x in 80..160 {
            for y in 0..80 {
                im[(x, y)] = Color32::RED;
            }
        }
        let crop = Crop::square(160, 80, 1., [2., -1.]);
        assert_eq!(
            crop,
            Crop {
                x: 80,
                y: 0,
                size: 80
            }
        );
        let encoded = crop.jpeg(&im).unwrap();
        let image = image::load_from_memory(&encoded).unwrap().into_rgb8();
        assert_eq!(image.dimensions(), (80, 80));
        assert!(image.get_pixel(0, 0)[0] > 245 && image.get_pixel(79, 79)[2] < 8);
        assert!(!encoded.windows(4).any(|v| v == b"Exif"));
        assert!(
            Crop {
                x: u32::MAX,
                ..crop
            }
            .jpeg(&im)
            .is_err()
        );
        assert_eq!(
            Crop::square(80, 160, 2., [0., 0.]),
            Crop {
                x: 20,
                y: 60,
                size: 40
            }
        );
    }
    #[test]
    fn handles_are_ascii_and_can_be_removed() {
        assert!(
            valid_handle("ayu_1")
                && valid_handle("")
                && !valid_handle("@newname")
                && !valid_handle("test")
                && !valid_handle("фывфыв")
        );
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ForwardOptions {
    pub anonymous: bool,
    pub remove_captions: bool,
    pub silent: bool,
    pub topic: Option<MsgId>,
}
impl ForwardOptions {
    pub fn check(&self, ids: &[MsgId]) -> Result<(), &'static str> {
        if ids.is_empty() || ids.len() > 100 || ids[0] <= 0 || ids.windows(2).any(|w| w[0] >= w[1])
        {
            return Err("Проверьте список сообщений");
        }
        if self.remove_captions && !self.anonymous {
            return Err("Без подписей можно пересылать только без имени автора");
        }
        if self.topic.is_some_and(|v| v <= 0) {
            return Err("Неизвестная тема");
        }
        Ok(())
    }
    pub fn can_remove_caption(m: &Message) -> bool {
        !m.text.is_empty()
            && matches!(
                m.media.kind,
                MediaKind::Photo
                    | MediaKind::Video
                    | MediaKind::Animation
                    | MediaKind::File
                    | MediaKind::Music
                    | MediaKind::Voice
            )
    }
}

/// Only plain main-chat text is synchronized. A rich draft is deliberately
/// opaque so this editor never flattens or clears another client's data.
#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub struct CloudText {
    pub effect: Option<EffectId>,
    pub text: String,
    pub advanced: bool,
    pub no_preview: bool,
}
