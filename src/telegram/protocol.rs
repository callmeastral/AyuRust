use crate::model::*;
mod activity;
mod group_sets;
mod rooms;
pub use group_sets::*;
pub use rooms::*;
mod packs;
pub use activity::*;
pub use packs::*;
mod forum;
pub use forum::*;
mod inline;
pub use inline::*;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

#[derive(Clone, Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
pub struct Keys {
    pub id: i32,
    pub hash: String,
    #[serde(default)]
    pub proxy: String,
}

impl Keys {
    pub fn parse(id: &str, hash: &str, proxy: &str) -> Result<Self, &'static str> {
        let id = id
            .trim()
            .parse::<i32>()
            .ok()
            .filter(|v| *v > 0)
            .ok_or("Проверьте API ID")?;
        let hash = hash.trim();
        if hash.len() != 32 || !hash.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Err("API hash содержит 32 шестнадцатеричных символа");
        }
        let proxy = proxy.trim();
        if !proxy.is_empty() {
            let u = url::Url::parse(proxy).map_err(|_| "Ошибка в адресе SOCKS5")?;
            if u.scheme() != "socks5" || u.host().is_none() || u.port().is_none() {
                return Err("Используйте socks5://адрес:порт");
            }
        }
        Ok(Self {
            id,
            hash: hash.to_owned(),
            proxy: proxy.to_owned(),
        })
    }
}

pub enum Login {
    Resume,
    Phone(Zeroizing<String>),
    Qr,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RepeatCode {
    pub at: std::time::Instant,
    pub label: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodePrompt {
    pub length: Option<usize>,
    pub hint: String,
    pub repeat: Option<RepeatCode>,
    pub fragment: Option<String>,
}

pub enum Challenge {
    Code(CodePrompt),
    SetupEmail,
    Password(String),
    Qr {
        modules: usize,
        bits: Zeroizing<Vec<bool>>,
        expires: i64,
    },
    QrScanned,
    Retry(String),
    RepeatUnavailable,
    RepeatDelayed(std::time::Instant),
    Wait(std::time::Instant),
}

pub use crate::voip::{VoiceCall, VoiceControl, VoiceEvent, VoicePhase, VoiceRequest};
pub enum Command {
    Voice(VoiceRequest),
    JoinRoom(crate::voip::room::Join),
    CancelCode,
    Resend,
    SetupEmail(Zeroizing<String>),
    Code(Zeroizing<String>),
    Password(Zeroizing<String>),
    Job(Ticket, Request),
    CancelRead(Ticket),
    Logout,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DialogAction {
    Pin(bool),
    Archive(bool),
    Mute(bool),
    MuteUntil(i32),
    MarkUnread(bool),
    Join,
    Leave,
    Block(bool),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FindKind {
    Text,
    Photos,
    Files,
    Music,
    Voice,
    Links,
    Pinned,
    Videos,
    Animations,
    Polls,
    Contacts,
    Places,
    Round,
    Mentions,
}

#[derive(Clone, Debug)]
pub struct SearchSpec {
    pub tags: Vec<ReactionKey>,
    pub chat: ChatId,
    pub saved: Option<ChatId>,
    pub query: String,
    pub kind: FindKind,
    pub from: Option<ChatId>,
    /// Exclusive UTC second boundaries as used by messages.search. Zero means unbounded.
    pub interval: (i32, i32),
    pub before: MsgId,
}

impl SearchSpec {
    pub fn accepts(&self, id: i32, time: i64) -> bool {
        id > 0
            && (self.before == 0 || id < self.before)
            && (self.interval.0 == 0 || time > i64::from(self.interval.0))
            && (self.interval.1 == 0 || time < i64::from(self.interval.1))
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ImageKey {
    Sticker(i64),
    WebGif(i64),
    Pack(PackThumb),
    Avatar(ChatId, i64),
    Photo(ChatId, MsgId),
    Preview(ChatId, MsgId),
    Web(ChatId, MsgId, i64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Unread(MsgId),
    TopicUnread { top: MsgId, after: MsgId },
    TopicDate { top: MsgId, start: i32 },
    Date(i32),
}

impl Origin {
    pub fn topic(self) -> Option<MsgId> {
        match self {
            Self::TopicUnread { top, .. } | Self::TopicDate { top, .. } => Some(top),
            _ => None,
        }
    }
    pub fn date(self) -> Option<i32> {
        match self {
            Self::Date(start) | Self::TopicDate { start, .. } => Some(start),
            _ => None,
        }
    }
    pub fn includes(self, m: &Message) -> bool {
        match self {
            Self::Unread(after) => m.id > after && !m.outgoing,
            Self::TopicUnread { top, after } => {
                m.id > after.max(top) && !m.outgoing && m.forum_topic() == top
            }
            Self::TopicDate { top, start } => {
                m.time >= i64::from(start) && (m.id == top || m.forum_topic() == top)
            }
            Self::Date(start) => m.time >= i64::from(start),
        }
    }
}

#[derive(Clone, Debug)]
pub enum Request {
    Activity(ActivityRequest),
    InlineSearch(InlineSearch),
    InlineThumb(std::sync::Arc<grammers_client::media::PhotoSize>),
    InlineSend(InlineSend),
    Dialogs,
    RefreshPeers(Vec<ChatId>),
    NotificationDefaults,
    Story(StoryOp),
    Portraits {
        chat: ChatId,
        offset: i32,
    },
    Portrait(Portrait),
    Card {
        chat: ChatId,
        ids: Vec<MsgId>,
        photos: bool,
        reveal: bool,
    },
    History {
        chat: ChatId,
        before: MsgId,
    },
    CatchUp {
        chat: ChatId,
        after: MsgId,
    },
    DeliveryDetails(ChatId, Vec<MsgId>),
    Locate(ChatId, Origin),
    Find(SearchSpec),
    SavedDialogs(Option<SavedOffset>),
    SavedPin(ChatId, bool),
    SavedTags(Option<ChatId>),
    RenameTag {
        key: ReactionKey,
        title: String,
    },
    Resolve(String),
    OpenPost {
        username: String,
        id: MsgId,
    },
    Send {
        chat: ChatId,
        draft: Draft,
        markdown: bool,
        preview: bool,
    },
    Delete {
        chat: ChatId,
        ids: Vec<MsgId>,
    },
    CrossReply(Box<CrossReply>),
    Forward {
        chat: ChatId,
        ids: Vec<MsgId>,
        to: ChatId,
        options: ForwardOptions,
    },
    Effects(Option<EffectId>),
    EffectAnimation(EffectId),
    StatusChoices(StatusGroup),
    SetStatusEmoji {
        before: Option<StatusEmoji>,
        next: Option<StatusEmoji>,
    },
    CustomEmoji(Vec<i64>),
    ReactionChoices(ReactionSet),
    ReactionMenu(ChatId),
    ReactionCheck {
        chat: ChatId,
        ids: Vec<MsgId>,
    },
    Reaction {
        chat: ChatId,
        id: MsgId,
        change: ReactionChange,
    },
    Pin {
        chat: ChatId,
        id: MsgId,
        pin: bool,
    },
    Read {
        chat: ChatId,
        through: MsgId,
    },
    Typing {
        chat: ChatId,
        top: Option<MsgId>,
        cancel: bool,
    },
    Dialog(ChatId, DialogAction),
    Image(ImageKey),
    WebPreview {
        url: String,
        photo: bool,
    },
    Save(crate::telegram::download::Download),
    Around {
        chat: ChatId,
        id: MsgId,
    },
    InWindow {
        chat: ChatId,
        anchor: MsgId,
        offset: MsgId,
        newer: bool,
    },
    Pinned(ChatId),
    Profile(ChatId),
    TranslationHints {
        chat: ChatId,
        disabled: bool,
    },
    Translate {
        automatic: bool,
        chat: ChatId,
        ids: Vec<MsgId>,
        lang: String,
    },
    Contacts,
    Discussion {
        origin: ChatId,
        post: MsgId,
    },
    ThreadWindow {
        chat: ChatId,
        top: MsgId,
        id: MsgId,
        newer: bool,
    },
    ThreadPage {
        chat: ChatId,
        top: MsgId,
        before: MsgId,
    },
    ReadThread {
        chat: ChatId,
        top: MsgId,
        through: MsgId,
    },
    Forum {
        chat: ChatId,
        offset: Option<TopicOffset>,
        query: String,
    },
    Views {
        chat: ChatId,
        ids: Vec<MsgId>,
    },
    LookupPhone(String),
    SetContact {
        chat: ChatId,
        name: Option<(String, String)>,
    },
    CreateRoom {
        channel: bool,
        title: String,
        about: String,
    },
    Calls(CallQuery),
    Accents(Option<ChatId>),
    ApplyAccent(Box<AccentChange>),
    ChatThemes {
        chat: ChatId,
        browse: bool,
    },
    ApplyTheme(Box<ThemeChange>),
    Papers(ChatId),
    PaperPixels(PaperFile, bool),
    ApplyPaper(Box<PaperChange>),
    Packs(Box<PackCmd>),
    GroupSets(Box<GroupSetCmd>),
    Room(Box<RoomCmd>),
    Stickers(Shelf),
    AnimatedSticker {
        source: StickerSource,
        doc: i64,
    },
    PreviewGif(GifKey),
    SendSticker {
        web_nonce: Option<std::num::NonZeroI64>,
        chat: ChatId,
        doc: i64,
        reply: ReplyTarget,
        silent: bool,
    },
    FavoriteSticker {
        source: StickerSource,
        save: bool,
    },
    InstallPack(Box<Pack>),
    CheckInvite(String),
    AcceptInvite(String),
    InviteMember {
        chat: ChatId,
        user: ChatId,
    },
    MakeLink {
        chat: ChatId,
        approval: bool,
        hours: i32,
        title: String,
        limit: Option<i32>,
    },
    Access(ChatId, AccessOp),
    Members(ChatId),
    Roster(MemberQuery),
    Moderation(Moderation),
    ChangeTopic(TopicChange),
    TopicInfo(ChatId, MsgId),
    TopicIcons,
    TopicSummaries(ChatId, Vec<MsgId>),
    ForumLink {
        chat: ChatId,
        id: MsgId,
        top: Option<MsgId>,
    },
    SetTopicMute {
        chat: ChatId,
        top: MsgId,
        until: i32,
    },
    ReactionRules(ChatId),
    SetReactionRules(Box<ReactionSave>),
    Policy(PolicyOp),
    Mentions {
        chat: ChatId,
        top: Option<MsgId>,
        query: String,
    },
    Scheduled(ChatId),
    Reschedule(Box<Replan>),
    DeleteScheduled(ChatId, Vec<MsgId>),
    SendScheduled(ChatId, Vec<MsgId>),
    FetchDraft(ChatId),
    SyncDraft {
        chat: ChatId,
        expected: CloudText,
        value: CloudText,
    },
    Identity,
    UpdateProfile {
        base: Box<Identity>,
        next: Box<Identity>,
    },
    Username {
        old: String,
        next: String,
    },
    ChangeChat {
        chat: ChatId,
        change: ChatChange,
    },
    SetPhoto {
        chat: ChatId,
        source: std::sync::Arc<eframe::egui::ColorImage>,
        crop: Crop,
    },
    Status(bool),
    PollEdit {
        chat: ChatId,
        id: MsgId,
        poll: i64,
        change: PollEdit,
    },
    Vote {
        chat: ChatId,
        id: MsgId,
        options: Vec<Vec<u8>>,
    },
    RefreshPoll {
        chat: ChatId,
        id: MsgId,
    },
    Audio {
        chat: ChatId,
        id: MsgId,
        document: Option<i64>,
    },
    PreviewClip {
        chat: ChatId,
        id: MsgId,
        doc: i64,
    },
    Movie {
        chat: ChatId,
        id: MsgId,
    },
    ReadContents {
        chat: ChatId,
        ids: Vec<MsgId>,
    },
    UnreadAlerts {
        target: AlertTarget,
        before: MsgId,
    },
    ClearAlerts(AlertTarget),
    SendRound {
        chat: ChatId,
        note: std::sync::Arc<crate::video::round::Note>,
        reply: ReplyTarget,
        silent: bool,
        nonce: i64,
    },
    SendVoice {
        chat: ChatId,
        note: crate::sound::VoiceNote,
        reply: ReplyTarget,
        silent: bool,
    },
    PostPoll {
        chat: ChatId,
        poll: NewSurvey,
        silent: bool,
        reply: ReplyTarget,
    },
    Callback {
        chat: ChatId,
        id: MsgId,
        data: Vec<u8>,
    },
    UserChat(ChatId),
    Folders,
    Privacy(PrivacyKey),
    SetPrivacy {
        key: PrivacyKey,
        base: Box<Policy>,
        next: Box<Policy>,
    },
    Blocked(i32),
    SetFolder {
        base: Option<Box<CloudFolder>>,
        next: Option<Box<CloudFolder>>,
    },
    Directory {
        query: String,
        people: bool,
        more: bool,
    },
    Sponsored(ChatId),
    SponsoredSeen(Vec<u8>),
    SponsoredOpen {
        key: Vec<u8>,
        media: bool,
        fullscreen: bool,
    },
    SponsoredReport {
        key: Vec<u8>,
        option: Vec<u8>,
    },
}

impl Request {
    /// Applies only to immediate, new outgoing messages. Edits and the
    /// scheduled queue are intentionally excluded from the local cooldown.
    pub fn posting_to(&self) -> Option<ChatId> {
        match self {
            Self::Send { chat, draft, .. } if draft.edit.is_none() && draft.scheduled.is_none() => {
                Some(*chat)
            }
            Self::SendSticker { chat, .. }
            | Self::PostPoll { chat, .. }
            | Self::SendRound { chat, .. }
            | Self::SendVoice { chat, .. } => Some(*chat),
            Self::Forward { to, .. } => Some(*to),
            Self::CrossReply(answer) => Some(answer.to),
            Self::InlineSend(item) => Some(item.chat),
            _ => None,
        }
    }
    pub fn cancellable(&self) -> bool {
        if let Self::Room(op) = self {
            return op.read();
        }
        if let Self::GroupSets(op) = self {
            return op.read();
        }
        if let Self::Packs(op) = self {
            return op.read();
        }
        matches!(
            self,
            Self::Effects(_)
                | Self::OpenPost { .. }
                | Self::Translate { .. }
                | Self::Accents(None)
                | Self::PaperPixels(..)
                | Self::ChatThemes { browse: false, .. }
                | Self::EffectAnimation(_)
                | Self::CustomEmoji(_)
                | Self::ReactionChoices(_)
                | Self::ReactionMenu(_)
                | Self::ReactionCheck { .. }
                | Self::Activity(_)
                | Self::Roster(_)
                | Self::ReactionRules(_)
                | Self::Policy(PolicyOp::Load(_))
                | Self::Moderation(Moderation::Load { .. })
                | Self::UnreadAlerts { .. }
                | Self::InlineSearch(_)
                | Self::InlineThumb(_)
                | Self::Mentions { .. }
                | Self::CatchUp { .. }
                | Self::Around { .. }
                | Self::Locate(..)
                | Self::Access(_, AccessOp::Applicants { .. } | AccessOp::Links { .. })
                | Self::Story(StoryOp::Open(_) | StoryOp::List { .. })
                | Self::Portraits { .. }
                | Self::Portrait(_)
                | Self::Card { .. }
                | Self::Calls(_)
                | Self::Accents(_)
                | Self::Papers(_)
                | Self::ChatThemes { .. }
                | Self::Stickers(_)
                | Self::AnimatedSticker { .. }
                | Self::ThreadWindow { .. }
                | Self::ThreadPage { .. }
                | Self::Discussion { .. }
                | Self::Forum { .. }
                | Self::TopicInfo(..)
                | Self::TopicIcons
                | Self::TopicSummaries(..)
                | Self::ForumLink { .. }
                | Self::Movie { .. }
                | Self::StatusChoices(_)
                | Self::PreviewClip { .. }
                | Self::PreviewGif(_)
                | Self::Audio { .. }
                | Self::Save(_)
                | Self::Image(_)
                | Self::WebPreview { .. }
                | Self::Directory { .. }
                | Self::SavedDialogs(_)
                | Self::SavedTags(_)
                | Self::Find(_)
        )
    }
    pub fn background(&self) -> bool {
        matches!(
            self,
            Self::Effects(_)
                | Self::Translate { .. }
                | Self::Accents(None)
                | Self::PaperPixels(..)
                | Self::ChatThemes { browse: false, .. }
                | Self::EffectAnimation(_)
                | Self::CustomEmoji(_)
                | Self::ReactionCheck { .. }
                | Self::InlineThumb(_)
                | Self::AnimatedSticker { .. }
                | Self::DeliveryDetails(..)
                | Self::Mentions { .. }
                | Self::RefreshPeers(_)
                | Self::Story(StoryOp::List { .. } | StoryOp::Seen(_))
                | Self::FetchDraft(_)
                | Self::SyncDraft { .. }
                | Self::Views { .. }
                | Self::ReadThread { .. }
                | Self::Image(_)
                | Self::WebPreview { .. }
                | Self::Typing { .. }
                | Self::Status(_)
                | Self::NotificationDefaults
                | Self::Folders
                | Self::ReadContents { .. }
                | Self::RefreshPoll { .. }
                | Self::Sponsored(_)
                | Self::SponsoredSeen(_)
                | Self::SponsoredOpen { .. }
        )
    }
}

#[derive(Default, Clone, Debug)]
pub struct Info {
    pub commands: Vec<(String, String)>,
    pub translations_disabled: bool,
    pub chat: ChatId,
    pub bio: String,
    pub members: Option<i32>,
    pub common: Option<i32>,
    pub interval: i32,
    pub next_send: i32,
    pub blocked: bool,
    pub ttl: i32,
    pub invite: Option<String>,
    pub awaiting: i32,
    pub linked: Option<ChatId>,
}

#[derive(Debug, Default)]
pub struct SponsoredCard {
    pub key: Vec<u8>,
    pub recommended: bool,
    pub can_report: bool,
    pub url: String,
    pub title: String,
    pub body: Message,
    pub button: String,
    pub about: String,
    pub color: Option<i32>,
    pub photo: Option<eframe::egui::ColorImage>,
    pub preview: Option<eframe::egui::ColorImage>,
}
#[derive(Clone, Debug, Default)]
pub struct Choices {
    pub title: String,
    pub options: Vec<(String, Vec<u8>)>,
}

#[derive(Clone, Debug, Default)]
pub struct SponsoredLink {
    pub key: Vec<u8>,
    pub about: String,
}
#[derive(Clone, Debug, Default)]
pub struct DirectoryRow {
    pub peer: Chat,
    pub message: Option<Box<Message>>,
    pub sponsor: Option<SponsoredLink>,
}

#[derive(Debug, Clone, Default)]
pub struct Invitation {
    pub title: String,
    pub about: String,
    pub members: i32,
    pub channel: bool,
    pub request: bool,
    pub paid: bool,
    pub suspicious: bool,
    pub verified: bool,
}
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct TopicOffset {
    pub date: i32,
    pub last: i32,
    pub top: i32,
}
pub(crate) const TOPIC_SUMMARY_LIMIT: usize = 50;

#[derive(Default, Debug, Clone)]
pub struct Topic {
    pub title: String,
    pub notify: NotifyRule,
    pub hidden: bool,
    pub emoji: Option<i64>,
    pub id: MsgId,
    pub color: u32,
    pub closed: bool,
    pub pinned: bool,
    pub unread: i32,
    pub alerts: AlertCounts,
    pub read: i32,
    pub last: MsgId,
    pub date: i32,
    pub preview: Option<Box<TopicPreview>>,
}
#[derive(Default, Debug, Clone)]
pub struct TopicPreview {
    pub source: PreviewSource,
    pub author: String,
    pub body: String,
    pub expires: Option<i64>,
}
impl TopicPreview {
    pub fn from_message(m: &Message) -> Option<Box<Self>> {
        if m.expires
            .is_some_and(|until| until <= chrono::Utc::now().timestamp())
        {
            return None;
        }
        let author = if m.service {
            String::new()
        } else if m.outgoing {
            "Вы".into()
        } else {
            m.author
                .split_whitespace()
                .next()
                .unwrap_or_default()
                .chars()
                .take(40)
                .collect()
        };
        Some(Box::new(Self {
            author,
            source: m.into(),
            body: m.body_preview(),
            expires: m.expires,
        }))
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub enum Shelf {
    #[default]
    Recent,
    Favorites,
    SavedGifs,
    FindGifs(GifQuery),
    Packs,
    Emoji,
    InstalledEmoji,
    EmojiSources(Vec<i64>),
    Pack(String),
    FromMessage(ChatId, MsgId),
    Attached(AttachedSet),
    Search {
        query: String,
        offset: i32,
        emojis: bool,
    },
}
#[derive(Clone, Debug, PartialEq, Eq, Copy)]
pub enum StickerSource {
    Document(i64),
    Message(ChatId, MsgId),
}
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct GifQuery {
    pub query: String,
    pub category: Option<i64>,
    pub offset: String,
}
impl GifQuery {
    pub fn valid(&self) -> bool {
        !self.query.trim().is_empty()
            && self.query.chars().count() <= 256
            && self.offset.len() <= 1024
            && self.category != Some(0)
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GifGroup {
    pub title: String,
    pub icon: i64,
    pub emoji: String,
}
#[derive(Clone, Debug, Default)]
pub struct GifPage {
    pub provider: String,
    pub groups: Vec<GifGroup>,
    pub next: Option<String>,
    pub skipped: usize,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GifKey {
    pub id: i64,
    pub web: bool,
}
impl StickerItem {
    pub fn key(&self) -> GifKey {
        GifKey {
            id: self.id,
            web: self.web,
        }
    }
}
#[derive(Clone, Debug, Default)]
pub struct StickerItem {
    /// GIF frame dimensions from Telegram metadata. Zero if unavailable.
    pub resolution: [u16; 2],
    pub web: bool,
    pub custom: Option<EmojiDoc>,
    pub id: i64,
    pub emoji: String,
    pub gif: bool,
    pub animated: bool,
    pub inline_animation: bool,
}
#[derive(Clone, Debug, Default)]
pub struct Pack {
    pub art: Option<PackArt>,
    pub id: i64,
    pub archived: bool,
    pub emojis: bool,
    pub title: String,
    pub slug: String,
    pub count: i32,
    pub installed: bool,
}
#[derive(Clone, Debug, Default)]
pub struct Collection {
    pub attached: Option<AttachedSet>,
    pub sources: Vec<Vec<EmojiDoc>>,
    pub gifs: Option<Box<GifPage>>,
    pub emoji_limit: Option<usize>,
    pub info: Option<Pack>,
    pub packs: Vec<Pack>,
    pub items: Vec<StickerItem>,
    pub next: Option<i32>,
}
#[derive(Clone)]
pub struct Portrait {
    pub chat: ChatId,
    pub id: i64,
    pub time: i64,
    pub(super) photo: Option<std::sync::Arc<grammers_client::media::Photo>>,
    pub tiny: Option<std::sync::Arc<eframe::egui::ColorImage>>,
}
impl Portrait {
    pub fn current(chat: ChatId, id: i64) -> Self {
        Self {
            chat,
            id,
            time: 0,
            photo: None,
            tiny: None,
        }
    }
}
impl std::fmt::Debug for Portrait {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Portrait")
    }
}
pub struct CardData {
    pub messages: Vec<Message>,
    pub images: std::collections::HashMap<MsgId, std::sync::Arc<eframe::egui::ColorImage>>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Translation {
    pub text: String,
    pub entities: Vec<Entity>,
}
pub enum Reply {
    Activity(ActivityPage),
    Roster(MemberPage),
    MemberAccess(Box<MemberAccess>),
    ReactionConfig(Box<ReactionConfig>),
    GroupPolicy(GroupPolicy),
    Effects(std::sync::Arc<[Effect]>),
    StatusChoices(Vec<StatusEmoji>),
    StatusUpdated(Option<StatusEmoji>),
    StatusConflict(Option<StatusEmoji>),
    CustomEmoji(Vec<EmojiDoc>),
    ReactionChoices(Vec<ReactionKey>),
    ReactionMenu(std::sync::Arc<ReactionMenu>),
    ReactionList(Vec<ReactionUpdate>),
    Alerts {
        ids: Vec<MsgId>,
        total: u32,
    },
    Inline(Box<InlinePage>),
    InlineThumb(eframe::egui::ColorImage),
    Story(StoryReply),
    Card(CardData),
    Portraits {
        pictures: Vec<Portrait>,
        more: Option<i32>,
    },
    Portrait(eframe::egui::ColorImage),
    PackPage(PackPage),
    GroupSets(Box<GroupSets>),
    Room(Box<RoomPage>),
    RoomInvite(String),
    RoomActors(Vec<Chat>, Option<ChatId>),
    RoomApplied,
    PacksUpdated(usize),
    Stickers(Collection),
    Accents(std::sync::Arc<AccentBook>, Option<Box<AccentAccess>>),
    Calls(Box<CallPage>),
    AccentSaved,
    ThemePage(Box<ThemePage>),
    Papers(Box<ThemePage>, std::sync::Arc<Vec<ChatPaper>>),
    PaperPixels(
        Box<eframe::egui::ColorImage>,
        Option<Box<eframe::egui::ColorImage>>,
    ),
    PackChanged(usize),
    Discussion {
        target: Chat,
        top: MsgId,
        read: MsgId,
    },
    Forum {
        topics: Vec<Topic>,
        next: Option<TopicOffset>,
    },
    TopicInfo(Option<Topic>),
    Views(Vec<(MsgId, i32)>),
    Invite(Invitation),
    InviteLink(String),
    Access(AccessPage),
    Joined(Option<Chat>),
    Callback {
        text: String,
        alert: bool,
        url: Option<String>,
    },
    Delivered {
        chat: ChatId,
        messages: Vec<Message>,
        missing: Vec<MsgId>,
    },
    Folders(Vec<CloudFolder>),
    NotificationDefaults([NotifyRule; 3]),
    CloudText(CloudText),
    Privacy(Ruleset),
    Identity(Identity),
    PhotoChanged(Option<i64>),
    Blocked {
        users: Vec<Chat>,
        more: Option<i32>,
    },
    Directory {
        rows: Vec<DirectoryRow>,
        more: bool,
    },
    Sponsored(Vec<SponsoredCard>),
    SponsoredReported(Option<Choices>),
    Done,
    Dialogs(Vec<Chat>),
    Messages(Vec<Message>),
    History {
        messages: Vec<Message>,
        end: bool,
    },
    Around {
        messages: Vec<Message>,
        older_end: bool,
        newer_end: bool,
    },
    SavedTags(Vec<SavedTag>),
    SavedDialogs {
        rows: Vec<Chat>,
        next: Option<SavedOffset>,
    },
    Found {
        rows: Vec<Message>,
        next: MsgId,
    },
    Peer(Chat),
    People(Vec<Chat>),
    Picture(ImageKey, eframe::egui::ColorImage),
    WebPreview(MessageMedia, Option<eframe::egui::ColorImage>),
    Saved(PathBuf),
    Audio(crate::sound::AudioData),
    Movie(crate::sound::AudioData),
    Stream(crate::stream::Stream),
    Profile(Info),
    Translated(Vec<Translation>),
    Scheduled(Vec<Message>),
}

pub enum Event {
    Voice(VoiceEvent),
    Room(Box<RoomPulse>),
    Story(StoryEvent),
    Web(WebRefresh),
    Challenge(Challenge),
    Ready {
        me: Chat,
        name: String,
        slot: u8,
        local: Result<Option<Box<Local>>, ()>,
    },
    Notice(String),
    Failed(String),
    LoginDelayed(std::time::Instant),
    SignedOut,
    SignedOutFailed(String),
    Reply(Ticket, Result<Reply, String>),
    Progress(Ticket, u64, u64),
    Dialogs(Vec<Chat>),
    New(Box<Message>),
    NewCall(Box<Message>, CallInfo),
    NewTheme(Box<Message>),
    PaperChanged(ChatId),
    TimerChanged {
        chat: ChatId,
        seconds: i32,
        service: Option<Box<Message>>,
    },
    Edited(Box<Message>),
    Deleted(Option<ChatId>, Vec<MsgId>),
    Read {
        chat: ChatId,
        through: MsgId,
        outgoing: bool,
        remaining: Option<u32>,
    },
    ReadTopic {
        chat: ChatId,
        top: MsgId,
        through: MsgId,
    },
    SavedOrder,
    TagsChanged,
    Topic(ChatId, TopicNotice),
    TopicRule(ChatId, MsgId, NotifyRule),
    StateChanged(ChatId, DialogAction),
    ArchiveChanges(Vec<(ChatId, bool)>),
    Reordered,
    PeerChanged(ChatId),
    WaitBeforeSend(ChatId, u32),
    PinnedMessages(ChatId, Vec<MsgId>, bool),
    ScheduledChange {
        chat: ChatId,
        removed: Vec<MsgId>,
    },
    JoinRequests(ChatId, i32),
    NotificationRule {
        chat: Option<ChatId>,
        kind: Kind,
        rule: NotifyRule,
    },
    Typing {
        chat: ChatId,
        active: bool,
    },
    RecentStatusesChanged,
    PacksChanged(bool),
    SavedGifsChanged,
    EmojiChanged(ChatId, Option<StatusEmoji>),
    Presence {
        user: ChatId,
        online: bool,
        info: String,
    },
    ReadContents {
        chat: Option<ChatId>,
        ids: Vec<MsgId>,
    },
    Reactions {
        chat: ChatId,
        change: ReactionUpdate,
    },
    Connected(bool),
    DraftChanged(ChatId, CloudText),
    FoldersChanged,
    PollChanged {
        chat: Option<ChatId>,
        id: Option<MsgId>,
        poll: i64,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn credentials_are_validated_locally() {
        let sample = &"0123456789abcdef".repeat(2);
        assert!(Keys::parse("100", sample, "").is_ok());
        assert!(Keys::parse("-1", sample, "").is_err());
        assert!(Keys::parse("100", "bad", "").is_err());
        assert!(Keys::parse("100", sample, "http://example.org").is_err());
        assert!(Keys::parse("100", sample, "socks5://127.0.0.1:1080").is_ok());
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct StoryKey {
    pub chat: ChatId,
    pub id: i32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StoryMark {
    pub id: i32,
    pub started: i64,
    pub until: i64,
    pub close: bool,
}
#[derive(Clone)]
pub struct StoryPeer {
    pub peer: std::sync::Arc<Chat>,
    pub seen: i32,
    pub posts: Vec<StoryMark>,
}
#[derive(Clone, Debug)]
pub enum StoryOp {
    List {
        state: Option<String>,
        hidden: bool,
        next: bool,
    },
    Open(StoryKey),
    Limits {
        premium: bool,
    },
    Post(Box<StoryPost>),
    RemoveMine(i32),
    Seen(StoryKey),
    React(StoryKey, Option<String>),
}
pub enum StoryMedia {
    Photo(eframe::egui::ColorImage),
    Video(crate::sound::AudioData, u32),
}
pub struct StoryContent {
    pub mark: StoryMark,
    pub caption: String,
    pub spoiler: bool,
    pub media: StoryMedia,
    pub reaction: Option<String>,
    pub own: bool,
}
pub enum StoryReply {
    Page {
        peers: Vec<StoryPeer>,
        state: String,
        more: bool,
    },
    Current(String),
    Open(StoryContent),
    Gone,
    Limits {
        caption: usize,
        remaining: i32,
    },
    Posted(Option<StoryMark>),
}
#[derive(Clone)]
pub enum StoryEvent {
    Post(ChatId, StoryMark),
    Removed(StoryKey),
    Seen(ChatId, i32),
    Reacted(StoryKey, Option<String>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PersonOffset {
    pub user: ChatId,
    pub date: i32,
}
#[derive(Clone, PartialEq, Eq)]
pub struct InviteOffset {
    pub link: String,
    pub date: i32,
}
#[derive(Clone)]
pub struct Applicant {
    pub user: Chat,
    pub date: i32,
    pub about: String,
    pub approved_by: Option<String>,
    pub requested: bool,
}
#[derive(Clone, PartialEq, Eq)]
pub struct AccessLink {
    pub link: String,
    pub title: String,
    pub created: i32,
    pub until: Option<i32>,
    pub limit: Option<i32>,
    pub used: i32,
    pub pending: i32,
    pub approval: bool,
    pub main: bool,
    pub paid: bool,
    pub revoked: bool,
}
impl AccessLink {
    pub fn active(&self, now: i64) -> bool {
        !self.revoked
            && self.until.is_none_or(|v| i64::from(v) > now)
            && self.limit.is_none_or(|v| self.used < v)
    }
}
#[derive(Clone)]
pub enum AccessOp {
    Applicants {
        pending: bool,
        link: Option<String>,
        query: String,
        offset: Option<PersonOffset>,
    },
    Links {
        revoked: bool,
        offset: Option<InviteOffset>,
    },
    Decide {
        user: ChatId,
        approved: bool,
    },
    Revoke(Box<AccessLink>),
}
impl std::fmt::Debug for AccessOp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AccessOp")
    }
}
pub enum AccessPage {
    People {
        items: Vec<Applicant>,
        count: i32,
        next: Option<PersonOffset>,
    },
    Links {
        items: Vec<AccessLink>,
        count: i32,
        next: Option<InviteOffset>,
    },
}

#[derive(Clone, Debug)]
pub struct ReactionUpdate {
    pub tags: bool,
    pub id: MsgId,
    pub can_list: bool,
    pub unread: Option<bool>,
    pub partial: bool,
    pub reactions: Vec<Reaction>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmojiDoc {
    pub sample: Option<i64>,
    pub id: i64,
    pub alt: String,
    pub inline_animation: bool,
    pub monochrome: bool,
    pub free: bool,
}

pub const ANONYMOUS_SAVED: ChatId = 2_666_000;
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct SavedOffset {
    pub peer: ChatId,
    pub last: MsgId,
    pub date: i32,
}

pub fn saved_source(peer: ChatId, me: ChatId, c: Option<&Chat>) -> Chat {
    if peer == me || peer == ANONYMOUS_SAVED {
        let own = peer == me;
        Chat {
            id: peer,
            kind: if own { Kind::Saved } else { Kind::User },
            title: if own {
                "Мои заметки"
            } else {
                "Скрытые авторы"
            }
            .into(),
            ..Default::default()
        }
        .indexed()
    } else if let Some(c) = c.filter(|c| c.id == peer) {
        Chat {
            id: peer,
            kind: c.kind,
            title: c.title.clone(),
            username: c.username.clone(),
            photo_id: c.photo_id,
            ..Default::default()
        }
        .indexed()
    } else {
        Chat {
            id: peer,
            title: "Недоступный чат".into(),
            ..Default::default()
        }
        .indexed()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedTag {
    pub key: ReactionKey,
    pub title: String,
    pub count: i32,
}
impl SavedTag {
    pub fn new_name(value: &str) -> Result<Option<String>, &'static str> {
        let title = value.trim();
        if title
            .chars()
            .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
        {
            return Err("Введите название в одну строку");
        }
        if title.chars().count() > 12 {
            return Err("В названии метки может быть до 12 символов");
        }
        Ok((!title.is_empty()).then(|| title.to_owned()))
    }
    pub fn label(&self) -> String {
        if self.title.is_empty() {
            self.key.label().to_owned()
        } else {
            format!("{} {}", self.key.label(), self.title)
        }
    }
}
