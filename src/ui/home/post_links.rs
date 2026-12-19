//! Telegram message links. Keep this parser narrower than the URL handler.
//! A link with unrelated actions must never be treated as a playback command.
use super::*;
use grammers_session::types::PeerId;
use url::Url;
mod topics;
pub(super) use topics::topic_link;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Peer {
    Public(String),
    Private(ChatId),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Post {
    pub id: MsgId,
    pub thread: Option<MsgId>,
    pub at: Option<u32>,
}

fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit())
}
fn positive(s: &str) -> Option<i32> {
    if !digits(s) {
        return None;
    }
    s.parse().ok().filter(|&v| v > 0)
}
fn small(s: &str) -> Option<u32> {
    if !digits(s) || s.len() > 2 {
        return None;
    }
    s.parse().ok().filter(|&v| v < 60)
}
fn seconds(s: &str) -> Option<u32> {
    if s.len() > 32 {
        return None;
    }
    if digits(s) {
        return s.parse().ok();
    }
    if let Some((minutes, secs)) = s.split_once(':') {
        if !digits(minutes) {
            return None;
        }
        return minutes
            .parse::<u32>()
            .ok()?
            .checked_mul(60)?
            .checked_add(small(secs)?);
    }
    let tail = s.strip_suffix('s')?;
    let (h, tail) = if let Some((hours, rest)) = tail.split_once('h') {
        if !digits(hours) {
            return None;
        }
        (hours.parse::<u32>().ok()?, rest)
    } else {
        (0, tail)
    };
    let (m, tail) = if let Some((m, rest)) = tail.split_once('m') {
        (small(m)?, rest)
    } else {
        (0, tail)
    };
    h.checked_mul(3600)?
        .checked_add(m * 60)?
        .checked_add(small(tail)?)
}

pub(super) fn username(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && !matches!(
            name.to_ascii_lowercase().as_str(),
            "joinchat"
                | "login"
                | "proxy"
                | "socks"
                | "share"
                | "addstickers"
                | "addemoji"
                | "iv"
                | "s"
                | "c"
                | "boost"
                | "setlanguage"
                | "bg"
                | "addtheme"
                | "giftcode"
                | "invoice"
                | "m"
                | "contact"
                | "addlist"
                | "confirmphone"
                | "msg"
                | "msg_url"
                | "passport"
                | "resolve"
                | "privatepost"
                | "user"
                | "settings"
                | "nft"
                | "gift"
                | "business"
                | "setemoji"
                | "link"
                | "addproxy"
        )
}
fn channel(s: &str) -> Option<Peer> {
    if !digits(s) {
        return None;
    }
    Some(Peer::Private(
        PeerId::channel(s.parse().ok()?)?.bot_api_dialog_id()?,
    ))
}

fn parse(link: &Url) -> Option<(Peer, Post)> {
    if link.as_str().len() > 2048
        || link.fragment().is_some()
        || link.port().is_some()
        || link.password().is_some()
        || !link.username().is_empty()
    {
        return None;
    }
    let host = link.host_str()?;
    let mut peer = None;
    let mut id = None;
    let mut thread = None;
    let mut at = None;
    let mut single = false;
    let native = link.scheme() == "tg";
    if native {
        if !matches!(link.path(), "" | "/") || !matches!(host, "privatepost" | "resolve") {
            return None;
        }
    } else {
        if !matches!(link.scheme(), "https" | "http")
            || !matches!(host, "t.me" | "telegram.me" | "telegram.dog")
        {
            return None;
        }
        let path = link.path().strip_prefix('/')?;
        let mut parts = path.strip_suffix('/').unwrap_or(path).split('/');
        let key = parts.next()?;
        peer = Some(if key == "c" {
            channel(parts.next()?)?
        } else if username(key) {
            Peer::Public(key.into())
        } else {
            return None;
        });
        let first = positive(parts.next()?)?;
        if let Some(last) = parts.next() {
            thread = Some(first);
            id = Some(positive(last)?);
        } else {
            id = Some(first)
        }
        if parts.next().is_some() {
            return None;
        }
    }
    for (key, value) in link.query_pairs() {
        match key.as_ref() {
            "domain" if native && host == "resolve" && peer.is_none() && username(&value) => {
                peer = Some(Peer::Public(value.into_owned()))
            }
            "channel" if native && host == "privatepost" && peer.is_none() => {
                peer = Some(channel(&value)?)
            }
            "post" if native && id.is_none() => id = Some(positive(&value)?),
            "thread" if thread.is_none() => thread = Some(positive(&value)?),
            "t" if at.is_none() => at = Some(seconds(&value)?.checked_mul(1000)?),
            "single" if !single && value.is_empty() => single = true,
            _ => return None,
        }
    }
    Some((
        peer?,
        Post {
            id: id?,
            thread,
            at,
        },
    ))
}

pub(super) struct Pending {
    pub ticket: Ticket,
    post: Post,
    since: Instant,
}
pub(super) struct Jump {
    chat: ChatId,
    post: Post,
    document: Option<i64>,
    since: Instant,
}

const TIMEOUT: Duration = Duration::from_secs(20);

impl Desk {
    pub(super) fn post_link(&mut self, link: &Url) -> bool {
        let Some((peer, post)) = parse(link) else {
            return false;
        };
        if self.obscured || self.checking_out || self.accounts.parked {
            return true;
        }
        self.cancel_location();
        self.sheet = Sheet::None;
        let chat = match peer {
            Peer::Private(chat) => {
                if self.chats.get(&chat).is_none_or(|c| {
                    !matches!(c.kind, Kind::Channel | Kind::Group)
                        || c.left && !username(&c.username)
                }) {
                    self.notify("Этого чата нет в списке доступных диалогов");
                    return true;
                }
                chat
            }
            Peer::Public(name) => {
                if let Some(c) = self
                    .chats
                    .values()
                    .find(|c| c.username.eq_ignore_ascii_case(&name))
                {
                    c.id
                } else {
                    let ticket = self.request(Request::OpenPost {
                        username: name,
                        id: post.id,
                    });
                    self.travel.resolving = Some(Pending {
                        ticket,
                        post,
                        since: Instant::now(),
                    });
                    return true;
                }
            }
        };
        self.navigate_post(chat, post);
        true
    }

    pub(super) fn post_ready(&mut self, ticket: Ticket, id: MsgId, result: Result<Reply, String>) {
        if self
            .travel
            .resolving
            .as_ref()
            .is_none_or(|p| p.ticket != ticket)
        {
            return;
        }
        let Some(p) = self.travel.resolving.take() else {
            return;
        };
        if p.post.id != id
            || self.obscured
            || self.checking_out
            || self.accounts.parked
            || self.sheet.open()
            || p.since.elapsed() >= TIMEOUT
        {
            return;
        }
        let c = match result {
            Ok(Reply::Peer(c)) => c,
            Err(e) => {
                self.notify(e);
                return;
            }
            _ => return,
        };
        let chat = c.id;
        if !self.chats.contains_key(&chat) {
            self.merge_dialogs(vec![c]);
        }
        if self.chats.contains_key(&chat) {
            self.navigate_post(chat, p.post);
        }
    }
    fn navigate_post(&mut self, chat: ChatId, post: Post) {
        if (post.at.is_some() || post.thread.is_some())
            && self.chats.get(&chat).and_then(channel_id).is_none()
        {
            self.notify("Для такой ссылки нужен канал или супергруппа");
            return;
        }
        if self
            .chats
            .get(&chat)
            .is_some_and(|c| c.forum && c.kind == Kind::Group)
        {
            self.follow_forum_link(chat, post);
            return;
        }
        self.follow_message(chat, post.id);
        if post.at.is_some() && self.active == Some(chat) {
            let document = self
                .histories
                .get(&chat)
                .and_then(|h| h.get(post.id))
                .map(|m| m.media.object_id);
            self.travel.media_link = Some(Jump {
                chat,
                post,
                document,
                since: Instant::now(),
            });
        }
    }
    pub(super) fn stop_post(&mut self) {
        if let Some(p) = self.travel.resolving.take() {
            self.cancel_read(p.ticket);
        }
        self.travel.media_link = None;
    }
    pub(super) fn link_tick(&mut self, ctx: &Context, prefs: &Prefs) {
        if self.travel.media_link.is_none() && self.travel.resolving.is_none() {
            return;
        }
        if self.obscured
            || self.checking_out
            || self.accounts.parked
            || prefs.streamer
            || self.sheet.open()
        {
            self.stop_post();
            return;
        }
        if let Some(p) = &self.travel.resolving {
            if p.since.elapsed() >= TIMEOUT {
                self.stop_post();
                self.notify("Не удалось открыть сообщение вовремя");
            } else {
                ctx.request_repaint_after(TIMEOUT.saturating_sub(p.since.elapsed()));
            }
            return;
        }
        let Some(link) = self.travel.media_link.take() else {
            return;
        };
        let chat = link.chat;
        let id = link.post.id;
        if self.active != Some(chat) || self.viewport.jump != Some(id) {
            return;
        }
        if link.since.elapsed() >= TIMEOUT {
            self.notify("Истекло время ожидания медиафайла");
            return;
        }
        if self.travel.pending.is_some() {
            ctx.request_repaint_after(TIMEOUT.saturating_sub(link.since.elapsed()));
            self.travel.media_link = Some(link);
            return;
        }
        // Isolated demo previews render in a hidden window using a silent fixture.
        if !self.offline() && !ctx.input(|i| i.focused) {
            return;
        }
        let Some(ms) = link.post.at else { return };
        let Some(m) = self.histories.get(&chat).and_then(|h| h.visible().get(id)) else {
            return;
        };
        if link.document.is_some_and(|doc| doc != m.media.object_id)
            || link.post.thread.is_some_and(|top| {
                let actual = if self.chats.get(&chat).is_some_and(|c| c.forum) {
                    Some(m.forum_topic())
                } else {
                    m.thread
                };
                actual != Some(top) && m.id != top
            })
        {
            self.notify("Сообщение или тема изменились");
            return;
        }
        self.play_cue(
            ctx,
            chat,
            timecodes::Cue {
                id,
                document: m.media.object_id,
                ms,
            },
            prefs,
        );
    }
}

fn channel_id(chat: &Chat) -> Option<i64> {
    if !matches!(chat.kind, Kind::Channel | Kind::Group) || chat.id >= -1_000_000_000_000 {
        return None;
    }
    let bare = PeerId::from_bot_api_dialog_id(chat.id)?.bare_id()?;
    (PeerId::channel(bare)?.bot_api_dialog_id()? == chat.id).then_some(bare)
}

pub(super) fn shareable(chat: &Chat, m: &Message, prefs: &Prefs) -> bool {
    !prefs.streamer
        && chat.id == m.chat
        && !chat.protected
        && m.can_export()
        && m.id > 0
        && m.meta.schedule.is_none()
        && !m.service
        && channel_id(chat).is_some()
        && (!chat.left || username(&chat.username))
}

fn share_link(chat: &Chat, m: &Message, prefs: &Prefs, ms: Option<u32>) -> Option<String> {
    if !shareable(chat, m, prefs) {
        return None;
    }
    if let Some(ms) = ms
        && !timecodes::playable(m).is_some_and(|duration| ms < duration)
    {
        return None;
    }
    let mut path = if username(&chat.username) {
        format!("https://t.me/{}", chat.username)
    } else {
        format!("https://t.me/c/{}", channel_id(chat)?)
    };
    if let Some(top) = (chat.forum && m.thread.is_some())
        .then(|| m.forum_topic())
        .filter(|&id| id != m.id)
    {
        path.push_str(&format!("/{top}"));
    }
    path.push_str(&format!("/{}", m.id));
    if m.meta.album.is_some() {
        path.push_str("?single")
    }
    if let Some(ms) = ms {
        path.push(if m.meta.album.is_some() { '&' } else { '?' });
        path.push_str(&format!("t={}", ms / 1000));
    }
    Some(path)
}

pub(super) fn copy_menu(response: &Response, ms: u32, keyboard: bool) -> Option<u32> {
    let id = response.id.with("link-time");
    let ctx = &response.ctx;
    if response.secondary_clicked() {
        ctx.data_mut(|d| d.insert_temp(id, ms));
    }
    let mut copy = None;
    if keyboard
        && !Popup::is_any_open(ctx)
        && ctx.input_mut(|i| {
            i.focused && i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::C)
        })
    {
        copy = Some(ms);
    }
    response.context_menu(|menu| {
        let saved = ctx.data(|d| d.get_temp::<u32>(id)).unwrap_or(ms);
        let label = format!("Ссылка с {}", movies::mmss(saved));
        if sidebar::menu_item(menu, Icon::Link, &label, false) {
            copy = Some(saved);
        }
    });
    copy
}

impl Desk {
    pub(super) fn copy_post(
        &mut self,
        ctx: &Context,
        prefs: &Prefs,
        source: (ChatId, MsgId),
        time: Option<(i64, u32)>,
    ) {
        let (chat, id) = source;
        if self.obscured || prefs.streamer || self.accounts.parked || self.checking_out {
            return;
        }
        let Some(c) = self.chats.get(&chat) else {
            return;
        };
        let Some(m) = self.histories.get(&chat).and_then(|h| h.get(id)) else {
            return;
        };
        if time.is_some_and(|(doc, _)| doc != m.media.object_id)
            || !self.local.accepts(m, c.kind, prefs)
        {
            return;
        }
        let Some(link) = share_link(c, m, prefs, time.map(|(_, ms)| ms)) else {
            return;
        };
        if self.offline() {
            self.notify("Демо · копирование ссылок доступно после входа");
            return;
        }
        ctx.copy_text(link);
        self.notify(if username(&c.username) {
            "Ссылка скопирована"
        } else {
            "Ссылка скопирована · откроется у участников чата"
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const CITY: ChatId = -1_000_000_000_401;
    fn link(s: &str) -> Option<(Peer, Post)> {
        parse(&Url::parse(s).ok()?)
    }
    fn video() -> Message {
        Message {
            chat: CITY,
            id: 88,
            media: Media {
                kind: MediaKind::Video,
                object_id: 115,
                seconds: Some(6500),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        }
    }
    #[test]
    fn post_links_normalize_time_units_private_and_public_and_topics() {
        for url in [
            "https://t.me/c/401/88?t=4981",
            "https://telegram.me/c/401/88?single&t=83:1",
            "tg://privatepost?post=88&channel=401&t=1h23m01s",
            "https://t.me/c/401/88/?t=83%3A01&single",
        ] {
            assert_eq!(
                link(url),
                Some((
                    Peer::Private(CITY),
                    Post {
                        id: 88,
                        thread: None,
                        at: Some(4981000)
                    }
                )),
                "{url}"
            );
        }
        for url in [
            "https://t.me/city_arts/17/88?t=0",
            "https://telegram.dog/city_arts/88?thread=17&single&t=0:0",
            "tg://resolve?domain=city_arts&post=88&t=00s&thread=17",
        ] {
            assert_eq!(
                link(url),
                Some((
                    Peer::Public("city_arts".into()),
                    Post {
                        id: 88,
                        thread: Some(17),
                        at: Some(0)
                    }
                )),
                "{url}"
            );
        }
        assert_eq!(seconds("59s"), Some(59));
        assert_eq!(seconds("1h5s"), Some(3605));
        assert_eq!(seconds("30m42s"), Some(1842));
        assert_eq!(seconds("12:02"), Some(722));
        assert_eq!(seconds("99999999999h00m00s"), None);
    }
    #[test]
    fn post_links_ignore_ambiguous_actions_noncanonical_authorities_and_overflow() {
        for bad in [
            "https://t.me/c/401/88?t=2&t=0",
            "https://t.me/c/401/88?t=6:66",
            "https://t.me/c/401/88?t=1m",
            "https://t.me/c/401/88?t=+1",
            "https://t.me/c/401/88?t=0.25",
            "https://t.me/c/401/88?t=11111111",
            "https://t.me/c/401/88?t=999999999h12m05s",
            "https://t.me/c/401/88?t=12:99",
            "https://t.me/c/401/88?t=59:50:10",
            "https://t.me/c/401/88?t=1&t=2",
            "https://t.me/c/401/88?comment=2&t=2",
            "https://t.me/c/401/88?start=1",
            "https://t.me/c/401/3/88?thread=4",
            "https://t.me/c/0/88",
            "https://t.me/c/-401/88",
            "https://t.me/c/401/0",
            "https://t.me/c/401/-2",
            "https://t.me/c/401/88#t=1",
            "https://user@t.me/c/401/88",
            "https://t.me.evil.invalid/c/401/88",
            "http://t.me:877/c/401/88",
            "https://t.me/LOGIN/1234?t=2",
            "https://t.me/+foo/123",
            "https://t.me/abc%2Fdef/1",
            "tg://privatepost?domain=city_arts&post=88",
            "tg://privatepost?channel=401&channel=1&post=88",
            "tg://resolve/other?domain=city_arts&post=88",
            "tg://resolve?post=88&domain=foo&post=88",
            "tg://resolve?domain=foo&post=1&attach=app",
            "tg://resolve?domain=%20foo&post=1",
            "tg://resolve?domain=city_arts&post=2147483648",
            "ftp://t.me/c/401/88?t=1",
        ] {
            assert_eq!(link(bad), None, "{bad}");
        }
    }
    #[test]
    fn post_links_copy_single_album_item_group_thread_and_whole_seconds_or_decline_export() {
        let mut c = Chat {
            id: CITY,
            kind: Kind::Group,
            forum: true,
            ..Default::default()
        };
        let mut m = video();
        let mut p = Prefs::default();
        assert_eq!(
            share_link(&c, &m, &p, None).as_deref(),
            Some("https://t.me/c/401/88")
        );
        m.meta.album = Some(17);
        m.thread = Some(20);
        let path = share_link(&c, &m, &p, Some(398_970)).unwrap();
        assert_eq!(path, "https://t.me/c/401/20/88?single&t=398");
        assert_eq!(
            link(&path).unwrap().1,
            Post {
                id: 88,
                thread: Some(20),
                at: Some(398_000)
            }
        );
        c.username = "city_arts".into();
        assert_eq!(
            share_link(&c, &m, &p, Some(0)).as_deref(),
            Some("https://t.me/city_arts/20/88?single&t=0")
        );
        assert!(share_link(&c, &m, &p, Some(6_500_000)).is_none());
        m.media.spoiler = true;
        assert!(share_link(&c, &m, &p, Some(0)).is_none());
        m.media.spoiler = false;
        c.protected = true;
        assert!(share_link(&c, &m, &p, None).is_none());
        c.protected = false;
        m.protected = true;
        assert!(share_link(&c, &m, &p, Some(0)).is_none());
        m.protected = false;
        p.streamer = true;
        assert!(share_link(&c, &m, &p, None).is_none());
        p.streamer = false;
        c.kind = Kind::User;
        assert!(share_link(&c, &m, &p, None).is_none());
        c.kind = Kind::Group;
        c.id = -1234;
        m.chat = -1234;
        assert!(share_link(&c, &m, &p, None).is_none());
    }
}
