use super::movies::Movie;
use super::*;
use crate::telegram::{
    StoryContent, StoryEvent, StoryKey, StoryMark, StoryMedia, StoryOp, StoryPeer, StoryReply,
};
use std::sync::Arc;

mod editor;
mod player;
mod strip;

#[derive(Default)]
pub(super) struct Stories {
    feeds: [Feed; 2],
    samples: HashMap<i32, (Arc<ColorImage>, StoryCrop, String)>,
    editor: Option<Box<editor::Composer>>,
    outgoing: Option<Ticket>,
    deleted: Option<(Ticket, i32)>,
    viewer: Option<Viewer>,
    seen: HashMap<StoryKey, Attempt>,
    muted: bool,
    last_tick: i64,
}

#[derive(Default)]
struct Feed {
    peers: Vec<StoryPeer>,
    state: Option<String>,
    updated: Option<Instant>,
    pending: Option<Ticket>,
    stage: Vec<StoryPeer>,
    changes: Vec<StoryEvent>,
    offset: usize,
    wheel: f32,
    pages: usize,
    next: Option<String>,
}

#[derive(Default)]
struct Attempt {
    ticket: Option<Ticket>,
    count: u8,
    retry: Option<Instant>,
}

struct Viewer {
    key: StoryKey,
    owner: Arc<Chat>,
    mark: StoryMark,
    posts: Vec<StoryMark>,
    loading: Option<Ticket>,
    caption: String,
    spoiler: bool,
    expanded: bool,
    photo: Option<TextureHandle>,
    movie: Option<Box<Movie>>,
    reaction: Option<String>,
    reacting: Option<Ticket>,
    own: bool,
    failed: Option<String>,
    elapsed: f32,
    clock: Option<Instant>,
    paused: bool,
    watched: bool,
    deleting: bool,
}
impl Viewer {
    fn new(peer: &StoryPeer, mark: StoryMark, ticket: Ticket) -> Self {
        Self {
            key: StoryKey {
                chat: peer.peer.id,
                id: mark.id,
            },
            owner: peer.peer.clone(),
            mark,
            posts: peer.posts.clone(),
            loading: Some(ticket),
            caption: String::new(),
            spoiler: false,
            expanded: false,
            photo: None,
            movie: None,
            reaction: None,
            reacting: None,
            own: false,
            failed: None,
            elapsed: 0.,
            clock: None,
            paused: false,
            watched: false,
            deleting: false,
        }
    }
    fn accept(&mut self, ctx: &Context, content: StoryContent, muted: bool) {
        self.mark = content.mark;
        self.caption = content.caption;
        self.spoiler = content.spoiler;
        self.reaction = content.reaction;
        self.own = content.own;
        match content.media {
            StoryMedia::Photo(image) => {
                self.photo = Some(ctx.load_texture("story", image, TextureOptions::LINEAR))
            }
            StoryMedia::Video(data, ms) => {
                self.movie = Some(Box::new(Movie::for_story(ctx, self.key, data, ms, muted)))
            }
        }
    }
}

impl Feed {
    fn expire(&mut self, now: i64) {
        self.peers.retain_mut(|peer| {
            peer.posts.retain(|mark| mark.until > now);
            !peer.posts.is_empty()
        });
        self.offset = self.offset.min(self.peers.len().saturating_sub(1));
    }
    fn apply(&mut self, ev: &StoryEvent) {
        match ev {
            StoryEvent::Removed(key) => {
                if let Some(peer) = self.peers.iter_mut().find(|p| p.peer.id == key.chat) {
                    peer.posts.retain(|s| s.id != key.id);
                    if peer.posts.is_empty() {
                        self.peers.retain(|p| p.peer.id != key.chat);
                    }
                }
            }
            StoryEvent::Post(chat, mark) => {
                if let Some(peer) = self.peers.iter_mut().find(|p| p.peer.id == *chat) {
                    match peer.posts.binary_search_by_key(&mark.id, |s| s.id) {
                        Ok(i) => peer.posts[i] = *mark,
                        Err(i) => peer.posts.insert(i, *mark),
                    }
                }
            }
            StoryEvent::Seen(chat, through) => {
                if let Some(peer) = self.peers.iter_mut().find(|p| p.peer.id == *chat) {
                    peer.seen = peer.seen.max(*through);
                }
            }
            StoryEvent::Reacted(..) => (),
        }
    }
    fn finish(&mut self, state: String, replace: bool) {
        if replace {
            let old: HashMap<_, _> = self.peers.iter().map(|p| (p.peer.id, p.seen)).collect();
            let mut added = HashSet::new();
            self.peers = std::mem::take(&mut self.stage);
            self.peers.retain_mut(|p| {
                if let Some(&previous) = old.get(&p.peer.id) {
                    p.seen = p.seen.max(previous);
                }
                added.insert(p.peer.id)
            });
        }
        for ev in std::mem::take(&mut self.changes) {
            self.apply(&ev);
        }
        self.expire(chrono::Utc::now().timestamp());
        self.updated = Some(Instant::now());
        self.state = Some(state);
        self.stage.clear();
        self.pages = 0;
        self.next = None;
    }
    fn abort(&mut self) {
        self.next = None;
        self.stage.clear();
        self.changes.clear();
        self.pages = 0;
        self.updated = Some(Instant::now());
    }
}

impl Desk {
    pub(super) fn refresh_stories(&mut self) {
        for feed in &mut self.stories.feeds {
            feed.state = None;
            feed.updated = None;
        }
    }
    fn feed_index(&self) -> usize {
        usize::from(self.filter == Section::Archive)
    }
    pub(super) fn drop_story(&mut self) {
        if let Some(view) = self.stories.viewer.take()
            && let Some(ticket) = view.loading
        {
            self.cancel_read(ticket);
        }
    }
    fn close_story(&mut self) {
        self.drop_story();
        if matches!(self.sheet, Sheet::Story) {
            self.sheet = Sheet::None;
        }
    }
    pub(super) fn story_event(&mut self, change: StoryEvent, ctx: &Context) {
        let known = if let StoryEvent::Post(chat, _) = change {
            self.stories
                .feeds
                .iter()
                .any(|f| f.peers.iter().any(|p| p.peer.id == chat))
        } else {
            true
        };
        for f in &mut self.stories.feeds {
            if !known
                && f.updated
                    .is_some_and(|at| at.elapsed() > Duration::from_secs(6))
            {
                f.updated = None;
            }
            if f.pending.is_some() {
                f.changes.push(change.clone());
            }
            f.apply(&change);
        }
        if let StoryEvent::Removed(k) = &change
            && k.chat == self.me
        {
            self.stories.samples.remove(&k.id);
        }
        if let Some(view) = self.stories.viewer.as_mut() {
            match change {
                StoryEvent::Removed(k) if k == view.key => self.close_story(),
                StoryEvent::Removed(k) if k.chat == view.key.chat => {
                    view.posts.retain(|m| m.id != k.id)
                }
                StoryEvent::Reacted(k, reaction) if k == view.key => view.reaction = reaction,
                StoryEvent::Post(chat, mark) if view.key == (StoryKey { chat, id: mark.id }) => {
                    // Clear stale media on edits. Only a fresh response may display it.
                    let key = view.key;
                    let watched = view.watched;
                    self.close_story();
                    self.open_story(key);
                    if let Some(v) = self.stories.viewer.as_mut() {
                        v.watched = watched;
                    }
                }
                _ => (),
            }
        }
        ctx.request_repaint();
    }
    fn feed_request(&mut self, index: usize, next: Option<String>) {
        let hidden = index == 1;
        let op = StoryOp::List {
            hidden,
            next: next.is_some(),
            state: next
                .clone()
                .or_else(|| self.stories.feeds[index].state.clone()),
        };
        let ticket = self.request(Request::Story(op));
        let feed = &mut self.stories.feeds[index];
        feed.pending = Some(ticket);
        feed.next = next;
    }
    pub(super) fn story_tick(&mut self, ctx: &Context, prefs: &Prefs) {
        let now = chrono::Utc::now().timestamp();
        if self.stories.last_tick != now {
            for f in &mut self.stories.feeds {
                f.expire(now);
            }
            if !self.stories.samples.is_empty() {
                self.stories.samples.retain(|id, _| {
                    self.stories.feeds[0].peers.iter().any(|peer| {
                        peer.peer.id == self.me && peer.posts.iter().any(|m| m.id == *id)
                    })
                });
            }
            if let Some(view) = &mut self.stories.viewer {
                view.posts.retain(|s| s.until > now);
                if view.mark.until <= now {
                    self.close_story();
                }
            }
            let retry: Vec<_> = self
                .stories
                .seen
                .iter()
                .filter_map(|(key, item)| {
                    item.retry
                        .filter(|at| *at <= Instant::now() && self.connected)
                        .map(|_| *key)
                })
                .collect();
            for k in retry {
                self.story_seen(k);
            }
            self.stories.last_tick = now;
        }
        if !prefs.stories || prefs.streamer || self.obscured {
            self.close_story();
            self.stories.samples.clear();
            for i in 0..2 {
                if let Some(ticket) = self.stories.feeds[i].pending.take() {
                    self.cancel_read(ticket);
                }
                if !self.stories.feeds[i].peers.is_empty()
                    || self.stories.feeds[i].updated.is_some()
                    || !self.stories.feeds[i].stage.is_empty()
                {
                    self.stories.feeds[i] = Feed::default();
                }
            }
            return;
        }
        if self.offline() || !self.connected {
            return;
        }
        let index = self.feed_index();
        let f = &self.stories.feeds[index];
        if f.pending.is_none()
            && f.updated
                .is_none_or(|at| at.elapsed() >= Duration::from_secs(180))
        {
            self.feed_request(index, None);
        }
        ctx.request_repaint_after_secs(60.);
    }
    fn open_story(&mut self, key: StoryKey) {
        let now = chrono::Utc::now().timestamp();
        let Some(peer) = self
            .stories
            .feeds
            .iter()
            .flat_map(|f| &f.peers)
            .find(|p| p.peer.id == key.chat)
            .cloned()
        else {
            return;
        };
        let Some(mark) = peer
            .posts
            .iter()
            .copied()
            .find(|v| v.id == key.id && v.until > now)
        else {
            return;
        };
        self.drop_story();
        self.stop_audio();
        let ticket = self.request(Request::Story(StoryOp::Open(key)));
        self.stories.viewer = Some(Viewer::new(&peer, mark, ticket));
        self.sheet = Sheet::Story;
    }
    fn story_seen(&mut self, key: StoryKey) {
        if self
            .stories
            .seen
            .get(&key)
            .is_some_and(|v| v.ticket.is_some())
        {
            return;
        }
        let ticket = self.request(Request::Story(StoryOp::Seen(key)));
        let item = self.stories.seen.entry(key).or_default();
        item.retry = None;
        item.ticket = Some(ticket);
        item.count += 1;
    }
    pub(super) fn story_result(
        &mut self,
        op: StoryOp,
        ticket: Ticket,
        result: Result<Reply, String>,
        ctx: &Context,
        prefs: &Prefs,
    ) {
        match op {
            StoryOp::Limits { .. } | StoryOp::Post(_) | StoryOp::RemoveMine(_) => {
                self.publish_result(op, ticket, result, ctx)
            }
            StoryOp::List { hidden, .. } => {
                let index = usize::from(hidden);
                let f = &mut self.stories.feeds[index];
                if f.pending != Some(ticket) {
                    return;
                }
                f.pending = None;
                if !prefs.stories || prefs.streamer {
                    *f = Feed::default();
                    return;
                }
                match result {
                    Ok(Reply::Story(StoryReply::Page { peers, state, more })) => {
                        f.stage.extend(peers);
                        f.pages += 1;
                        if more {
                            if f.pages > 128 || f.next.as_deref() == Some(&state) {
                                f.abort();
                            } else {
                                self.feed_request(index, Some(state));
                            }
                        } else {
                            f.finish(state, true);
                        }
                    }
                    Ok(Reply::Story(StoryReply::Current(state))) if f.stage.is_empty() => {
                        f.finish(state, false)
                    }
                    _ => f.abort(),
                }
            }
            StoryOp::Open(key) => {
                if !prefs.stories
                    || prefs.streamer
                    || self.obscured
                    || !matches!(self.sheet, Sheet::Story)
                {
                    return;
                }
                let Some(v) = self
                    .stories
                    .viewer
                    .as_mut()
                    .filter(|v| v.key == key && v.loading == Some(ticket))
                else {
                    return;
                };
                v.loading = None;
                match result {
                    Ok(Reply::Story(StoryReply::Open(content)))
                        if content.mark.id == key.id
                            && content.mark.until > chrono::Utc::now().timestamp() =>
                    {
                        v.accept(ctx, content, self.stories.muted);
                    }
                    Err(reason) => v.failed = Some(reason),
                    _ => {
                        self.story_event(StoryEvent::Removed(key), ctx);
                        self.notify("История больше недоступна");
                    }
                }
            }
            StoryOp::Seen(key) => {
                let Some(a) = self
                    .stories
                    .seen
                    .get_mut(&key)
                    .filter(|v| v.ticket == Some(ticket))
                else {
                    return;
                };
                if result.is_ok() {
                    self.stories.seen.remove(&key);
                    self.story_event(StoryEvent::Seen(key.chat, key.id), ctx);
                } else if a.count < 3 {
                    a.ticket = None;
                    a.retry = Some(Instant::now() + Duration::from_secs(10 * a.count as u64));
                    ctx.request_repaint_after_secs(10.);
                } else {
                    self.stories.seen.remove(&key);
                    self.notify("Не удалось синхронизировать просмотр истории");
                }
            }
            StoryOp::React(key, reaction) => {
                let Some(v) = self
                    .stories
                    .viewer
                    .as_mut()
                    .filter(|v| v.key == key && v.reacting == Some(ticket))
                else {
                    return;
                };
                v.reacting = None;
                match result {
                    Ok(_) => v.reaction = reaction,
                    Err(error) => self.notify(error),
                }
            }
        }
        ctx.request_repaint();
    }
}

impl Desk {
    pub(super) fn sample_feed(&mut self, scene: &str) {
        let now = chrono::Utc::now().timestamp();
        let peers = [101, 103, 102, -1000000000401, 104, 105, 108]
            .into_iter()
            .enumerate()
            .filter_map(|(i, id)| {
                let peer = Arc::new(self.chats.get(&id)?.clone());
                let posts = (1..=3 - i as i32 % 3)
                    .map(|id| StoryMark {
                        id,
                        started: now - 1820 + i64::from(id) * 433,
                        until: now + 5000,
                        close: i == 1,
                    })
                    .collect();
                Some(StoryPeer {
                    peer,
                    posts,
                    seen: if i >= 3 { 3 } else { 0 },
                })
            })
            .collect();
        self.stories.feeds[0].peers = peers;
        if scene != "stories" {
            self.open_story(StoryKey {
                chat: 101,
                id: if scene == "story-video" { 2 } else { 1 },
            });
        }
    }
    pub(super) fn sample_story(&self, op: &StoryOp, clip: &[u8]) -> Result<Reply, String> {
        if let StoryOp::Limits { .. } = op {
            return Ok(Reply::Story(StoryReply::Limits {
                caption: 200,
                remaining: 1,
            }));
        }
        if let StoryOp::Post(post) = op {
            let started = chrono::Utc::now().timestamp();
            return Ok(Reply::Story(StoryReply::Posted(Some(StoryMark {
                id: (self.next_ticket % 1_000_000) as i32 + 1,
                started,
                until: started + i64::from(post.period),
                close: post.audience == StoryAudience::Close,
            }))));
        }
        if let StoryOp::Open(k) = op {
            let mark = self
                .stories
                .feeds
                .iter()
                .flat_map(|f| &f.peers)
                .find(|p| p.peer.id == k.chat)
                .and_then(|p| p.posts.iter().copied().find(|s| s.id == k.id))
                .ok_or("История удалена")?;
            if k.chat == self.me
                && let Some((image, crop, caption)) = self.stories.samples.get(&k.id)
            {
                let media = StoryMedia::Photo(image.region_by_pixels(
                    [crop.x as usize, crop.y as usize],
                    [crop.unit as usize * 9, crop.unit as usize * 16],
                ));
                return Ok(Reply::Story(StoryReply::Open(StoryContent {
                    mark,
                    media,
                    caption: caption.clone(),
                    reaction: None,
                    own: true,
                    spoiler: false,
                })));
            }
            let (media, caption) = if k.id == 2 {
                (
                    StoryMedia::Video(crate::sound::AudioData::new(clip.to_vec()), 3000),
                    "А вот и закат",
                )
            } else {
                let photo = pictures::landscape((k.chat + i64::from(k.id)).rem_euclid(4))
                    .region_by_pixels([293, 0], [260, 360]);
                (
                    StoryMedia::Photo(photo),
                    "До озера всего сорок минут. Почти успели к закату!",
                )
            };
            Ok(Reply::Story(StoryReply::Open(StoryContent {
                mark,
                media,
                caption: caption.into(),
                reaction: None,
                own: false,
                spoiler: k.id == 3,
            })))
        } else {
            Ok(Reply::Done)
        }
    }
}
#[cfg(test)]
impl Stories {
    pub(super) fn active(&self) -> Option<(i32, bool, bool, bool)> {
        self.viewer
            .as_ref()
            .map(|v| (v.key.id, v.paused, v.watched, v.spoiler))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> (Desk, Prefs, Context) {
        let mut desk = Desk::demo(&Options::parse(["--demo".to_owned()].into_iter()));
        desk.sample_feed("stories");
        (desk, Prefs::default(), Context::default())
    }
    fn photo(mark: StoryMark) -> Reply {
        Reply::Story(StoryReply::Open(StoryContent {
            mark,
            caption: "Новая история".into(),
            spoiler: false,
            reaction: None,
            own: false,
            media: StoryMedia::Photo(ColorImage::new([2, 2], vec![Color32::BLUE; 4])),
        }))
    }
    #[test]
    fn obsolete_and_deleted_stories_are_never_shown_or_counted() {
        let (mut d, p, ctx) = sample();
        let a = StoryKey { chat: 101, id: 1 };
        let b = StoryKey { chat: 101, id: 3 };
        d.open_story(a);
        let ticket = d.next_ticket;
        let old = d.stories.viewer.as_ref().unwrap().mark;
        d.open_story(b);
        let current = d.next_ticket;
        d.story_result(StoryOp::Open(a), ticket, Ok(photo(old)), &ctx, &p);
        let v = d.stories.viewer.as_ref().unwrap();
        assert_eq!(v.key, b);
        assert!(v.photo.is_none());
        let new = v.mark;
        d.story_event(StoryEvent::Removed(b), &ctx);
        d.story_result(StoryOp::Open(b), current, Ok(photo(new)), &ctx, &p);
        assert!(d.stories.viewer.is_none());
        assert!(!d.sheet.open());
        assert!(d.stories.seen.is_empty());
        assert!(
            !d.queue
                .iter()
                .any(|(_, op)| matches!(op, Request::Story(StoryOp::Seen(_))))
        );
    }
    #[test]
    fn pending_page_cannot_resurrect_deleted_posts_or_lower_seen_id() {
        let (mut d, p, ctx) = sample();
        let batch = d.stories.feeds[0].peers.clone();
        d.feed_request(0, None);
        let ticket = d.next_ticket;
        d.story_event(StoryEvent::Removed(StoryKey { chat: 101, id: 2 }), &ctx);
        d.story_event(StoryEvent::Seen(101, 2), &ctx);
        let list = |next| StoryOp::List {
            state: None,
            next,
            hidden: false,
        };
        d.story_result(
            list(false),
            ticket,
            Ok(Reply::Story(StoryReply::Page {
                peers: batch[..2].to_vec(),
                state: "first".into(),
                more: true,
            })),
            &ctx,
            &p,
        );
        assert!(d.stories.feeds[0].pending.is_some());
        assert_eq!(d.stories.feeds[0].peers.len(), 7);
        d.story_result(
            list(true),
            d.next_ticket,
            Ok(Reply::Story(StoryReply::Page {
                peers: batch[1..].to_vec(),
                state: "done".into(),
                more: false,
            })),
            &ctx,
            &p,
        );
        let f = &d.stories.feeds[0];
        assert_eq!(f.peers.len(), 7);
        assert_eq!(f.peers[0].seen, 2);
        assert_eq!(f.peers[0].posts.len(), 2);
        assert_eq!(f.peers[0].posts[1].id, 3);
        assert_eq!(f.state.as_deref(), Some("done"));
    }
    #[test]
    fn streamer_and_expiry_discard_frames() {
        let (mut d, mut p, ctx) = sample();
        let key = StoryKey { chat: 101, id: 1 };
        d.open_story(key);
        d.dispatch(&ctx, &p, None);
        let v = d.stories.viewer.as_mut().unwrap();
        assert!(v.photo.is_some());
        assert!(!v.watched);
        v.mark.until = 1;
        d.story_tick(&ctx, &p);
        assert!(d.stories.viewer.is_none());
        d.open_story(key);
        d.dispatch(&ctx, &p, None);
        p.streamer = true;
        d.story_tick(&ctx, &p);
        assert!(d.stories.viewer.is_none());
        assert!(d.stories.feeds[0].peers.is_empty());
    }
    #[test]
    fn views_are_marked_only_on_success_with_bounded_retries() {
        let (mut d, p, ctx) = sample();
        let key = StoryKey { chat: 101, id: 1 };
        d.story_seen(key);
        let ticket = d.next_ticket;
        d.story_seen(key);
        assert_eq!(d.next_ticket, ticket);
        d.story_result(StoryOp::Seen(key), ticket, Err("offline".into()), &ctx, &p);
        assert_eq!(d.stories.feeds[0].peers[0].seen, 0);
        assert!(d.stories.seen[&key].retry.is_some());
        d.story_seen(key);
        d.story_result(StoryOp::Seen(key), d.next_ticket, Ok(Reply::Done), &ctx, &p);
        assert_eq!(d.stories.feeds[0].peers[0].seen, 1);
        assert!(d.stories.seen.is_empty());
    }
}
