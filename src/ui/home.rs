use super::{
    icons::*,
    launch::{Options, Perf},
    login::uv,
    theme::{Theme, *},
    widgets::*,
};
use crate::scroll::Scroll;
use crate::{
    history::History,
    model::*,
    settings::{Background, ChatStyle, Hotkey, IdFormat, Palette, Prefs, Visibility},
    storage::Profile,
    telegram::{
        Bridge, Command, DialogAction, Event as Wire, FindKind, ImageKey, Info, Reply, Request,
    },
};
use eframe::egui::{self, *};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::PathBuf,
    sync::mpsc,
    time::{Duration, Instant},
};

mod accents;
mod access;
mod account;
mod activity;
mod attachments;
mod attention;
mod audio;
mod badges;
mod calls;
mod cloud;
mod composer;
mod conversation;
mod copies;
mod demo;
mod directory;
mod drafts;
mod editor;
mod effects;
mod emoji_status;
mod forum;
mod forward;
mod gallery;
mod group;
mod inline;
mod inspector;
mod interactive;
mod locations;
mod lookup;
mod moderation;
mod movies;
mod notifications;
mod outbox;
mod packs;
mod passcode;
mod pictures;
mod post_links;
mod posting;
mod preferences;
mod previews;
mod privacy;
pub(super) mod profiles;
mod ranking;
mod reactions;
mod reconcile;
mod replies;
mod resume;
mod revisions;
mod rich;
mod rooms;
mod roster;
mod rounds;
mod saved;
mod schedule;
mod sheets;
mod shortcuts;
mod sidebar;
mod snapshot;
mod sponsored;
mod state;
mod stickers;
mod stories;
mod studio;
mod suggest;
mod sync_pages;
#[cfg(test)]
mod tests;
mod threads;
mod timecodes;
mod timeline;
mod transfers;
mod translation;
mod voice;
mod web;

use pictures::{Pictures, PortraitMode};
use timeline::Viewport;

pub enum Navigation {
    Stay,
    Login,
    Switch(u8),
    Logout,
    Lock,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Default)]
enum Section {
    #[default]
    All,
    Unread,
    Favorites,
    People,
    Groups,
    Channels,
    Bots,
    Archive,
    Custom(usize),
    Cloud(i32),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum Side {
    #[default]
    None,
    Info,
    Search,
    Media,
    Members,
    Scheduled,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum SettingsPage {
    #[default]
    Appearance,
    Motion,
    Chat,
    Privacy,
    Filters,
    Buttons,
    Profiles,
    About,
}

#[derive(Clone, Debug)]
enum Confirm {
    ForgetDelivery(i64),
    ClearWallpaper,
    RemoveContact(ChatId),
    InviteMember(ChatId, ChatId),
    Delete(ChatId, Vec<MsgId>),
    Leave(ChatId),
    Block(ChatId, bool),
    Logout,
    SendNow(ChatId, Vec<MsgId>),
    RemoveScheduled(ChatId, Vec<MsgId>),
    Poll(ChatId, MsgId, i64, PollEdit),
    ClearHidden,
    ClearCopies(copies::Removal),
    ClearRevisions(Option<(ChatId, MsgId)>),
    External(String),
    ResetPrefs,
}
#[derive(Clone, Debug, Default)]
enum Sheet {
    Examples,
    Outbox,
    Copies(Option<ChatId>, Option<MsgId>),
    Revisions(ChatId, MsgId),
    Story,
    StoryCreate,
    Access(ChatId),
    Moderation,
    ReactionRules,
    GroupPolicy,
    Calendar(ChatId),
    RoomStyle(ChatId),
    Lettering,
    SharedTheme(ChatId),
    Papers(ChatId),
    Accents(ChatId),
    Wallpaper,
    #[default]
    None,
    Privacy,
    Cloud,
    Passcode,
    Stickers,
    ManagePacks,
    GroupSets(ChatId),
    Room(ChatId),
    StickerReview,
    Activity,
    Reactions,
    SavedDialogs,
    SavedTags,
    Topics(ChatId),
    TopicEditor(ChatId),
    Create(bool),
    ContactEdit(ChatId),
    InviteMember(ChatId),
    InviteLink(ChatId),
    CheckInvite(Ticket),
    Settings,
    Contacts,
    Calls,
    Voice(ChatId),
    NewChat,
    DraftLink,
    WebChoice,
    Mute(ChatId),
    TopicMute(ChatId, MsgId),
    Drafts(ChatId),
    Forward(ChatId, Vec<MsgId>),
    Details(ChatId, MsgId),
    Confirm(Confirm),
    Schedule,
    Portraits(ChatId),
    Translation(ChatId, MsgId),
    TranslateChat(ChatId),
    Photo(ChatId, MsgId),
    Folder(Option<usize>),
    Alias(ChatId),
    ProfileEdit,
    EmojiStatus,
    Effects(ChatId),
    Shortcuts,
    Profiles,
    AddFilter,
    Export(ChatId, Vec<MsgId>),
    SponsorInfo,
    Directory,
    Vote(ChatId, MsgId),
    NewPoll(ChatId),
    BotAnswer,
    Inline,
    Record(ChatId),
    RecordRound(ChatId),
    Playlist,
    Movie(ChatId, MsgId),
    Transfers,
    Attachments,
    AdjustPhoto(u64),
}
impl Sheet {
    fn open(&self) -> bool {
        !matches!(self, Self::None)
    }
}

enum LocalEvent {
    Attach(ChatId, Vec<PathBuf>),
    Thumbnail(u64, attachments::Preview),
    Snapshot(u64, Option<PathBuf>),
    Save(crate::telegram::download::Download),
    Notice(String),
}

#[derive(Default)]
struct Find {
    query: String,
    saved: Option<(ChatId, String)>,
    tags: Vec<crate::telegram::SavedTag>,
    kind: Option<FindKind>,
    from: Option<ChatId>,
    results: Vec<Message>,
    waiting: Option<Ticket>,
    dirty: Option<Instant>,
    scroll: Scroll,
    next: MsgId,
    chosen: Option<MsgId>,
    snippets: HashMap<MsgId, lookup::Snippet>,
    select_after: Option<i8>,
    failed: bool,
    return_to_results: Option<Side>,
    reveal: bool,
    error_append: bool,
    author_query: String,
    interval: Option<(chrono::NaiveDate, chrono::NaiveDate)>,
}
#[derive(Default)]
struct Tools {
    key_editor: shortcuts::Editor,
    query: String,
    first: String,
    last: String,
    about: String,
    translation: String,
    reader: translation::Reader,
    automatic: translation::Automatic,
    keyword: String,
    peers: HashSet<ChatId>,
    contact_query: String,
    invite: Option<(String, crate::telegram::Invitation)>,
    approval: bool,
    link_title: String,
    link_limit: Option<i32>,
    link_ticket: Option<Ticket>,
    link: String,
    hours: i32,
}
pub(super) struct Desk {
    name: String,
    me: ChatId,
    profile: Option<Profile>,
    slots: [bool; crate::storage::MAX_PROFILES as usize],
    pub(super) accounts: profiles::Book,
    writer: Option<crate::storage::Writer<Local>>,
    storage_error: bool,
    local: Local,
    dirty: Option<Instant>,
    last_update: i64,
    initialized: bool,
    next_example: Option<&'static str>,
    demo_deletion: Option<demo::Deletion>,
    navigation: Navigation,
    chats: HashMap<ChatId, Chat>,
    order: Vec<ChatId>,
    list: Vec<ChatId>,
    list_dirty: bool,
    ranking: ranking::Ranking,
    saves: saved::Browser,
    snapshot: snapshot::Snapshot,
    gallery: gallery::Gallery,
    calls: calls::Journal,
    voice: voice::PhoneUi,
    rooms: rooms::Rooms,
    planner: schedule::Planner,
    alerts: notifications::Alerts,
    filter: Section,
    sidebar_search: String,
    sidebar_scroll: Scroll,
    active: Option<ChatId>,
    histories: HashMap<ChatId, History>,
    in_flight: sync_pages::InFlight,
    viewport: Viewport,
    saved_anchors: HashMap<ChatId, (MsgId, f64)>,
    synchronizer: drafts::Drafts,
    drafts: HashMap<ChatId, Draft>,
    draft: Draft,
    editor: editor::Editor,
    suggest: suggest::Suggestions,
    focus_composer: bool,
    focus_search: bool,
    focus_find: bool,
    emoji_open: bool,
    emoji_dock: Option<Rect>,
    picker: stickers::Picker,
    media_hold: stickers::Hold,
    new_count: u32,
    composing: Option<(ChatId, Instant)>,
    typing: HashMap<ChatId, Instant>,
    selected: HashSet<MsgId>,
    passcode: passcode::Form,
    packs: packs::Manager,
    stickers: stickers::Gallery,
    sticker_hints: stickers::Hints,
    copy_browser: copies::Browser,
    recent_text: copies::Recent,
    copy_images: copies::Thumbnails,
    history_timers: HashMap<ChatId, (Ticket, i32)>,
    threads: threads::Threads,
    forum: forum::Control,
    side: Side,
    sheet: Sheet,
    settings_page: SettingsPage,
    settings_scroll: Scroll,
    settings_find: preferences::Finder,
    info: Option<Info>,
    contacts: Vec<Chat>,
    members: Vec<Chat>,
    roster: roster::Roster,
    scheduled: Vec<Message>,
    find: Find,
    tools: Tools,
    notice: Option<(String, Instant)>,
    queue: VecDeque<(Ticket, Request)>,
    pending: HashMap<Ticket, Request>,
    next_ticket: Ticket,
    failures: HashMap<Ticket, Draft>,
    images: Pictures,
    sponsored: sponsored::Ads,
    directory: directory::Directory,
    folders: Vec<CloudFolder>,
    cloud: cloud::Editor,
    privacy: privacy::Editor,
    account: account::Editor,
    status: emoji_status::Editor,
    accents: accents::State,
    forwarding: forward::Forward,
    interactive: interactive::Interaction,
    activity: activity::Activity,
    reactions: reactions::Reactions,
    inline: inline::Inline,
    link_options: web::Picker,
    inbox: attention::Inbox,
    audio: audio::Sound,
    movie: Option<movies::Movie>,
    cinema: Option<movies::Cinema>,
    last_progress: Option<resume::Sample>,
    round: Option<Box<rounds::Studio>>,
    stories: stories::Stories,
    access: access::Access,
    roles: moderation::Roles,
    policy: group::Editor,
    pace: HashMap<ChatId, posting::Pace>,
    calendar: locations::Calendar,
    studio: studio::Studio,
    travel: locations::Travel,
    previews: attachments::Thumbnails,
    cropper: Option<attachments::Cropper>,
    progress: HashMap<Ticket, (u64, u64)>,
    downloads: transfers::Panel,
    cancel_reads: VecDeque<Ticket>,
    local_audio: HashMap<(ChatId, MsgId), crate::sound::AudioData>,
    emoji_install: preferences::EmojiInstall,
    io_tx: mpsc::Sender<LocalEvent>,
    io_rx: mpsc::Receiver<LocalEvent>,
    connected: bool,
    checking_out: bool,
    obscured: bool,
    last_presence: Option<(bool, Instant)>,
    expiring_previews: HashMap<ChatId, (MsgId, i64)>,
    sync: reconcile::Pending,
    refresh_requested: bool,
    update_read: Option<(ChatId, MsgId, Instant)>,
    profile_error: Option<String>,
    badge: u32,
    virtual_width: f32,
    details_visible: bool,
}
impl Desk {
    fn new(me: Chat, name: String, profile: Option<Profile>) -> Self {
        let id = me.id;
        let local = Local {
            owner: id,
            ..Default::default()
        };
        let slots = std::array::from_fn(|i| {
            profile
                .as_ref()
                .and_then(|p| Profile::at(p.dir.parent()?, i as u8).ok())
                .is_some_and(|p| p.has_session())
        });
        let (io_tx, io_rx) = mpsc::channel();
        Self {
            name,
            me: id,
            accounts: profiles::Book::new(profile.as_ref()),
            profile,
            slots,
            writer: None,
            storage_error: false,
            local,
            dirty: None,
            last_update: 0,
            initialized: false,
            next_example: None,
            demo_deletion: None,
            navigation: Navigation::Stay,
            chats: HashMap::from([(id, me)]),
            order: vec![id],
            list: Vec::new(),
            list_dirty: true,
            saves: Default::default(),
            ranking: Default::default(),
            snapshot: Default::default(),
            gallery: Default::default(),
            calls: Default::default(),
            voice: Default::default(),
            rooms: Default::default(),
            planner: Default::default(),
            alerts: Default::default(),
            filter: Section::All,
            sidebar_search: String::new(),
            sidebar_scroll: Scroll::default(),
            active: None,
            histories: HashMap::new(),
            viewport: Viewport::default(),
            saved_anchors: HashMap::new(),
            synchronizer: Default::default(),
            drafts: HashMap::new(),
            draft: Draft::default(),
            editor: Default::default(),
            suggest: Default::default(),
            focus_composer: false,
            focus_search: false,
            focus_find: false,
            emoji_open: false,
            emoji_dock: None,
            picker: stickers::Picker::default(),
            media_hold: Default::default(),
            new_count: 0,
            composing: None,
            typing: HashMap::new(),
            selected: HashSet::new(),
            passcode: Default::default(),
            packs: Default::default(),
            stickers: Default::default(),
            sticker_hints: Default::default(),
            copy_browser: Default::default(),
            recent_text: Default::default(),
            copy_images: Default::default(),
            history_timers: Default::default(),
            threads: Default::default(),
            forum: Default::default(),
            side: Side::None,
            sheet: Sheet::None,
            settings_page: SettingsPage::Appearance,
            settings_scroll: Scroll::default(),
            settings_find: preferences::Finder::default(),
            info: None,
            contacts: Vec::new(),
            members: Vec::new(),
            roster: Default::default(),
            scheduled: Vec::new(),
            find: Find::default(),
            tools: Tools::default(),
            notice: None,
            queue: VecDeque::new(),
            pending: HashMap::new(),
            in_flight: Default::default(),
            next_ticket: 0,
            failures: HashMap::new(),
            images: Pictures::default(),
            sponsored: sponsored::Ads::default(),
            directory: directory::Directory::default(),
            folders: Vec::new(),
            cloud: Default::default(),
            privacy: Default::default(),
            account: Default::default(),
            status: Default::default(),
            accents: Default::default(),
            forwarding: Default::default(),
            interactive: interactive::Interaction::default(),
            activity: Default::default(),
            reactions: Default::default(),
            inline: Default::default(),
            link_options: Default::default(),
            inbox: Default::default(),
            audio: audio::Sound::default(),
            movie: None,
            cinema: None,
            last_progress: None,
            round: None,
            stories: Default::default(),
            access: Default::default(),
            roles: Default::default(),
            policy: Default::default(),
            pace: HashMap::new(),
            calendar: Default::default(),
            studio: Default::default(),
            travel: Default::default(),
            previews: Default::default(),
            cropper: None,
            progress: HashMap::new(),
            downloads: transfers::Panel::default(),
            cancel_reads: VecDeque::new(),
            local_audio: HashMap::new(),
            emoji_install: Default::default(),
            io_tx,
            io_rx,
            connected: true,
            checking_out: false,
            obscured: false,
            last_presence: None,
            expiring_previews: HashMap::new(),
            sync: Default::default(),
            refresh_requested: false,
            update_read: None,
            profile_error: None,
            badge: 0,
            virtual_width: 0.,
            details_visible: false,
        }
    }

    pub(super) fn connected(
        me: Chat,
        name: String,
        profile: Profile,
        local: Result<Option<Box<Local>>, ()>,
    ) -> Self {
        let mut s = Self::new(me, name, Some(profile));
        match local {
            Ok(Some(v)) if v.owner == s.me => s.local = *v,
            Err(()) => {
                s.storage_error = true;
                s.profile_error = Some(
                    "Не удалось открыть локальные черновики. Файл сохранён без изменений".into(),
                );
            }
            _ => (),
        }
        s.local.copies.restore();
        s.local.revisions.restore();
        s.consume_copy_choice();
        s.clean_positions();
        s.local.outbox.retain(|v| v.recoverable());
        if !s.local.outbox.is_empty() {
            s.notify("Есть неподтверждённые сообщения. Откройте «Исходящие»");
        }
        s.request(Request::NotificationDefaults);
        s.request(Request::Dialogs);
        s.request(Request::Folders);
        s
    }
    pub(super) fn offline(&self) -> bool {
        self.profile.is_none()
    }
    pub(super) fn notify(&mut self, text: impl Into<String>) {
        self.notice = Some((text.into(), Instant::now()));
    }
    fn changed(&mut self) {
        self.dirty = Some(Instant::now());
    }
    pub(super) fn flush(&mut self) {
        if self.dirty.is_none() || self.checking_out {
            return;
        }
        self.dirty = None;
        self.save_draft();
        if self.storage_error {
            return;
        }
        if let Some(p) = &self.profile {
            if self.writer.is_none() {
                let p = p.clone();
                self.writer = crate::storage::Writer::start("ayu-drafts", move |local| {
                    p.write_private("local.bin", &local)
                })
                .ok();
            }
            if !self
                .writer
                .as_ref()
                .is_some_and(|w| w.post(self.local.clone()))
            {
                self.notify("Не удалось сохранить черновики");
                self.dirty = Some(Instant::now());
            }
        }
    }
    pub(super) fn finish_storage(&mut self) {
        self.checkpoint(true);
        self.flush();
        self.studio.photos.finish_storage();
        self.writer = None;
    }

    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        prefs: &mut Prefs,
        t: Theme,
        logo: &TextureHandle,
        perf: &Perf,
        bridge: Option<&Bridge>,
    ) -> Navigation {
        let ctx = ui.ctx().clone();
        self.open_example(&ctx, prefs, bridge.is_none() && !perf.active());
        if let Some(err) = self.profile_error.take() {
            self.notify(err);
        }
        if !self.initialized {
            self.initialized = true;
            self.initial_scene(&perf.opts, prefs);
            if self.offline()
                && matches!(perf.opts.scene.as_str(), "story-create" | "story-confirm")
            {
                self.demo_story_editor(&ctx, perf.opts.scene == "story-confirm");
            }
            if self.offline() && matches!(perf.opts.scene.as_str(), "wallpaper" | "wall") {
                self.demo_background(&ctx, perf.opts.scene == "wallpaper", prefs);
            }
            if self.offline() && perf.opts.scene == "crop" {
                self.photo_loaded(&ctx, pictures::lake());
            }
        }
        if perf.active()
            && matches!(
                perf.opts.scene.as_str(),
                "stress"
                    | "deluge"
                    | "paging"
                    | "reflow"
                    | "typeahead"
                    | "translation-bench"
                    | "transfer-bench"
                    | "mini-bench"
                    | "avatars-bench"
                    | "prune"
                    | "scatter"
                    | "deleted-stress"
                    | "deleted-flood"
            )
            && self.offline()
        {
            self.stress(&ctx, prefs, perf);
            if perf.opts.scene == "transfer-bench" && perf.opts.isolated {
                self.bench_saves(perf);
            }
        }
        if self.demo_deletion.is_some() {
            self.tick_demo_deletion(&ctx, prefs, bridge.is_none() && !perf.active());
        }
        if perf.opts.scene == "deleted-search" {
            self.bench_copy_search(prefs, perf);
        }
        self.font_tick(&ctx, prefs);
        self.emoji_install_tick(&ctx, prefs);
        self.wallpaper_tick(&ctx, prefs);
        self.theme_tick(&ctx, prefs);
        self.paper_tick(&ctx, prefs);
        self.tick(&ctx, prefs);
        self.check_topic_search(prefs);
        self.audio_tick(&ctx, prefs, false);
        self.virtual_width = ui.max_rect().width();
        if self.virtual_width >= 740. || self.ranking.return_chat != self.active {
            self.ranking.return_chat = None;
        }
        self.media_hold.begin(
            &ctx,
            prefs,
            (self.active, self.threads.current.as_ref().map(|v| v.top)),
            self.obscured,
        );
        self.keys(&ctx, prefs);
        self.link_tick(&ctx, prefs);
        if self.sheet.open() || self.obscured || !prefs.show_emojis {
            self.emoji_open = false;
        }
        let media_sheet = if self.emoji_open && self.picker.shows_gallery() {
            &Sheet::Stickers
        } else {
            &self.sheet
        };
        self.images.clips.begin(
            &ctx,
            media_sheet,
            prefs,
            perf.opts.capture.is_some() || perf.active(),
        );
        self.images.effects.begin(
            &ctx,
            &self.sheet,
            prefs,
            perf.opts.capture.is_some() || perf.active(),
        );
        self.images.animations.begin(
            &ctx,
            media_sheet,
            prefs,
            perf.opts.capture.is_some() || perf.active(),
        );
        let mut r = ui.max_rect();
        self.voice_banner(ui, &mut r, t, prefs);
        self.group_banner(ui, &mut r, t, prefs);
        self.topic_list_tick(&ctx, prefs);
        self.repair_topic_rows(&ctx, prefs);
        let compact = r.width() < 740.;
        let in_forum = self.forum.pane_chat().is_some();
        let show_list = !compact || self.active.is_none() || self.ranking.return_chat.is_some();
        let rail_width = if !in_forum && prefs.buttons.rail && show_list && r.width() >= 1010. {
            66.
        } else {
            0.
        };
        let temporary = !compact
            && prefs.avatars_only
            && (self.focus_search
                || self.dialog_search_focused(&ctx)
                || !self.sidebar_search.is_empty());
        let slim = !in_forum && !compact && prefs.avatars_only && !temporary;
        let list_width = if compact {
            r.width()
        } else if slim {
            sidebar::slim::WIDTH
        } else if in_forum {
            prefs
                .topic_width
                .unwrap_or(prefs.sidebar_width)
                .clamp(228., 530_f32.min(r.width() * 0.43))
        } else {
            prefs.sidebar_width.min(r.width() * 0.43).max(245.)
        };
        #[cfg(test)]
        ctx.data_mut(|d| d.insert_temp(Id::unique("desktop-cols"), (slim, list_width, rail_width)));
        let mut x = r.left();
        if rail_width > 0. {
            let rect = xy(x, r.top(), rail_width, r.height());
            let mut u = child(ui, "rail", rect);
            self.rail(&mut u, rect, prefs, t, logo);
            x += rail_width;
        }
        let avatar_width = if show_list && in_forum && !compact && r.width() >= 850. {
            sidebar::slim::WIDTH
        } else {
            0.
        };
        if avatar_width > 0. {
            let rect = xy(x, r.top(), avatar_width, r.height());
            let mut strip = child(ui, "forum-dialogs", rect);
            std::mem::swap(&mut self.forum.nav, &mut self.sidebar_scroll);
            self.avatars(&mut strip, rect, prefs, t, false);
            std::mem::swap(&mut self.forum.nav, &mut self.sidebar_scroll);
            x += avatar_width;
        }
        if show_list {
            let rect = xy(x, r.top(), list_width, r.height());
            let mut u = child(ui, "dialogs", rect);
            if self.forum.pane_chat().is_some() {
                self.topic_list(&mut u, rect, t, prefs);
            } else if slim {
                self.avatars(&mut u, rect, prefs, t, rail_width > 0.);
            } else {
                self.dialogs(&mut u, rect, prefs, t, rail_width > 0.);
            }
            x += list_width;
        }
        if perf.active() && perf.opts.scene == "avatars-bench" && ctx.current_pass_index() == 0 {
            let mut stats = perf.avatars.get();
            let mode = u64::from(slim);
            if stats[0] + stats[1] > 0 && stats[4] != mode {
                stats[2] += 1;
            }
            stats[usize::from(!slim)] += 1;
            let row = if slim { 64. } else { prefs.row_height };
            stats[3] = stats[3].max((self.sidebar_scroll.offset() / f64::from(row)) as u64);
            stats[4] = mode;
            perf.avatars.set(stats);
        }
        let available = (r.right() - x).max(0.);
        let inspector = self.side != Side::None && self.active.is_some() && available > 0.;
        let side_w = if !inspector {
            0.
        } else if available >= 730. {
            (available * 0.36).clamp(301., 390.)
        } else {
            available
        };
        self.details_visible = inspector && side_w == available;
        let mut main = xy(x, r.top(), available - side_w, r.height());
        self.reserve_picker(&mut main, prefs);
        if main.width() > 1. {
            let mut u = child(ui, "conversation", main);
            self.conversation(&mut u, main, t, prefs, perf, compact);
        }
        self.draw_picker_column(ui, t, prefs);
        if inspector {
            let side = xy(r.right() - side_w, r.top(), side_w, r.height());
            let mut u = child(ui, "inspector", side);
            self.inspector(&mut u, side, t, prefs);
        }
        if show_list && !compact {
            use sidebar::slim::Divider;
            let mode = if in_forum {
                Divider::Topics
            } else if temporary {
                Divider::Temporary
            } else {
                Divider::Dialogs
            };
            sidebar::slim::splitter(ui, r, x, rail_width + avatar_width, prefs, t, mode);
        }
        self.translation_tick(prefs);
        self.check_copy_opening(&ctx, prefs);
        self.sheets(&ctx, t, prefs, perf);
        self.show_media_hold(&ctx, t, prefs);
        self.check_copy_lookup(prefs);
        if self.obscured
            || prefs.streamer
            || !matches!(
                self.sheet,
                Sheet::Copies(..) | Sheet::Confirm(Confirm::ClearCopies(_))
            )
        {
            self.copy_browser.clear(&ctx);
        }
        if !matches!(self.sheet, Sheet::Shortcuts) {
            self.tools.key_editor.clear();
        }
        self.translation_tick(prefs);
        self.translation_watch(prefs);
        if !matches!(self.sheet, Sheet::SavedDialogs) {
            self.close_saved_browser();
        }
        if !matches!(self.sheet, Sheet::SavedTags) {
            self.close_tags();
        }
        if !matches!(self.sheet, Sheet::Reactions) {
            self.dismiss_reactions();
        }
        if !matches!(self.sheet, Sheet::Activity) {
            self.close_activity();
        }
        if !matches!(self.sheet, Sheet::WebChoice) {
            self.drop_link_options();
        }
        if !matches!(self.sheet, Sheet::Inline) {
            self.clear_inline();
        }
        if !matches!(self.sheet, Sheet::Story) {
            self.drop_story();
        }
        if !matches!(self.sheet, Sheet::Wallpaper) {
            self.studio.photos.discard();
        }
        if !matches!(self.sheet, Sheet::StoryCreate) {
            self.clear_story_editor();
        }
        self.finish_topic_icons(prefs);
        if !matches!(self.sheet, Sheet::TopicEditor(_)) {
            self.forum.form = None;
        }
        if !matches!(self.sheet, Sheet::ReactionRules) {
            self.close_reaction_rules();
        }
        if !matches!(self.sheet, Sheet::GroupPolicy) {
            self.close_policy();
        }
        if !matches!(self.sheet, Sheet::Moderation) {
            self.close_roles();
        }
        if !matches!(self.sheet, Sheet::Access(_)) {
            self.drop_access();
        }
        if !matches!(self.sheet, Sheet::InviteLink(_)) {
            self.tools.link.clear();
            self.tools.link_ticket = None;
        }
        if !matches!(self.sheet, Sheet::Photo(..) | Sheet::Portraits(_)) && self.gallery.active() {
            self.clear_gallery();
        }
        if !matches!(self.sheet, Sheet::Forward(..)) && self.forwarding.answering() {
            self.forwarding = forward::Forward::default();
        }
        if !matches!(self.sheet, Sheet::Export(..)) && self.snapshot.live() {
            self.clear_shot();
        }
        self.finish_picker_frame(prefs);
        self.prune_recent(prefs);
        if prefs.streamer || self.obscured {
            self.clear_sticker_bar();
        }
        if !prefs.sticker_hints || prefs.streamer || self.obscured {
            self.clear_sticker_hints();
        }
        if !(matches!(self.sheet, Sheet::Stickers | Sheet::StickerReview)
            || self.emoji_open && self.picker.shows_gallery())
            || prefs.streamer
        {
            self.close_shelf();
        }
        if !matches!(self.sheet, Sheet::ManagePacks) {
            self.close_packs();
        }
        if self.obscured
            || prefs.streamer
            || !matches!(self.sheet,Sheet::GroupSets(c) if self.active==Some(c))
        {
            self.close_group_sets();
        }
        self.room_tick(&ctx, prefs);
        self.sync_status_editor();
        self.sync_accents(prefs);
        if self.obscured || prefs.streamer || !matches!(self.sheet, Sheet::Calls) {
            self.close_calls()
        }
        if !matches!(self.sheet, Sheet::ProfileEdit) {
            self.account.clean();
        }
        self.passcode_tick();
        if self.adjusting_passcode() && !matches!(self.navigation, Navigation::Stay) {
            self.navigation = Navigation::Stay;
            self.checking_out = false;
            self.notify("Дождитесь завершения изменения пароля");
        }
        if !matches!(self.sheet, Sheet::Record(_)) {
            self.audio.reset_clip();
        }
        self.sync_media();
        self.cinema_tick(&ctx, prefs, perf);
        if !prefs.streamer {
            self.checkpoint(false);
        }
        self.request_emoji(prefs);
        self.animate_stickers(&ctx);
        self.update_effects(&ctx, prefs);
        self.update_clips(&ctx, prefs);
        if perf.active() {
            perf.retained.set(self.local.copies.iter().count());
            perf.stickers.set(self.images.animations.stats());
            perf.clips.set(self.images.clips.metrics);
        }
        self.voice_sync(&ctx, prefs, bridge);
        self.status_layer(&ctx, r, t, prefs, perf);
        self.dispatch(&ctx, prefs, bridge);
        std::mem::replace(&mut self.navigation, Navigation::Stay)
    }

    fn status_layer(&mut self, ctx: &Context, r: Rect, t: Theme, prefs: &Prefs, perf: &Perf) {
        let p = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::unique("status")));
        if let Some((msg, since)) = &self.notice {
            let age = since.elapsed();
            if age < Duration::from_secs(4) {
                let g = p.layout(
                    msg.clone(),
                    normal(14.),
                    t.text,
                    (r.width() - 60.).min(560.),
                );
                let pos = r.center_top() + vec2(0., 47.);
                let rect = Rect::from_center_size(pos, g.size() + vec2(34., 24.));
                soft_rect(&p, rect, 13, t.surface, t.border);
                p.galley(pos - g.size() * 0.5, g, t.text);
                ctx.request_repaint_after(Duration::from_secs(4) - age);
            } else {
                self.notice = None;
            }
        }
        if prefs.show_fps {
            let c = r.right_top() + vec2(-65., 66.);
            p.rect_filled(centered(c, 116., 27.), 8, alpha(t.rail, 230));
            text(
                &p,
                c,
                Align2::CENTER_CENTER,
                format!("{:.0} FPS", perf.fps),
                FontId::monospace(13.),
                t.green,
            );
        }
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        self.stop_voice();
        self.finish_storage();
    }
}

fn center_text(
    p: &Painter,
    c: Pos2,
    width: f32,
    label: impl Into<String>,
    f: FontId,
    color: Color32,
) {
    let mut job = egui::text::LayoutJob::simple_singleline(label.into(), f, color);
    job.wrap.max_width = width;
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let g = p.layout_job(job);
    p.galley(c - g.size() * 0.5, g, color);
}
