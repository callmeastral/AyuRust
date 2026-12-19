//! Forum URLs use the topic creation message as their root. A bare link
//! may point either to that root or to an ordinary reply in a forum.
use super::*;
use crate::telegram::Topic;

pub(in crate::ui::home) fn topic_link(chat: &Chat, top: MsgId, prefs: &Prefs) -> Option<String> {
    if !chat.forum
        || chat.kind != Kind::Group
        || top <= 0
        || prefs.streamer
        || chat.protected
        || chat.left
    {
        return None;
    }
    let channel = channel_id(chat)?;
    Some(if username(&chat.username) {
        format!("https://t.me/{}/{top}", chat.username)
    } else {
        format!("https://t.me/c/{channel}/{top}")
    })
}

impl Desk {
    pub(in crate::ui::home) fn open_message_topic(
        &mut self,
        chat: ChatId,
        id: MsgId,
        prefs: &Prefs,
    ) {
        if prefs.streamer
            || self.obscured
            || self.active != Some(chat)
            || id <= 0
            || self.chats.get(&chat).is_none_or(|c| !c.forum)
        {
            return;
        }
        let Some(m) = self.histories.get(&chat).and_then(|h| h.get(id)) else {
            return;
        };
        let top = m.forum_topic();
        self.cancel_location();
        self.follow_forum_link(
            chat,
            Post {
                id,
                thread: Some(top),
                at: None,
            },
        );
    }
    pub(super) fn follow_forum_link(&mut self, chat: ChatId, post: Post) {
        let h = self.histories.get(&chat);
        let loaded = h.and_then(|h| h.get(post.id));
        let cached = self
            .threads
            .topics
            .iter()
            .find(|t| t.id == post.id && self.forum.list_chat == Some(chat));
        let inferred = if post.id == 1 || cached.is_some() {
            Some(post.id)
        } else {
            loaded.map(Message::forum_topic)
        };
        if let (Some(a), Some(b)) = (post.thread, inferred)
            && a != b
        {
            self.notify("Сообщение относится к другой теме");
            return;
        }
        let top = post.thread.or(inferred);
        if h.is_some_and(|h| h.deleted.contains(&post.id))
            || top.is_some_and(|t| {
                t > post.id
                    || self.forum.removed(chat, t)
                    || t > 1 && h.is_some_and(|h| h.deleted.contains(&t))
            })
        {
            self.notify("Тема или сообщение больше недоступны");
            return;
        }
        if let Some(top) = top {
            if self.active == Some(chat)
                && self
                    .threads
                    .current
                    .as_ref()
                    .is_some_and(|v| v.chat == chat && v.post.is_none() && v.top == top)
            {
                if post.id == top {
                    self.reload_thread_tail(chat);
                    self.viewport.to_end = true;
                } else {
                    self.remember_position();
                    self.jump_inside_topic(chat, post, top)
                }
                return;
            }
            if self.forum.list_chat == Some(chat)
                && let Some(topic) = self.threads.topics.iter().find(|t| t.id == top).cloned()
            {
                self.open_linked_topic(chat, post, topic);
                return;
            }
        }
        let ticket = self.request(Request::ForumLink {
            chat,
            id: post.id,
            top,
        });
        self.travel.resolving = Some(Pending {
            ticket,
            post,
            since: Instant::now(),
        });
    }
    fn jump_inside_topic(&mut self, chat: ChatId, post: Post, top: MsgId) {
        self.thread_jump(chat, top, post.id);
        self.pending_cue(chat, post, top);
    }
    fn pending_cue(&mut self, chat: ChatId, mut post: Post, top: MsgId) {
        if post.at.is_none() || post.id == top || self.active != Some(chat) {
            return;
        }
        post.thread = Some(top);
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
    fn open_linked_topic(&mut self, chat: ChatId, post: Post, topic: Topic) {
        let top = topic.id;
        if top <= 0
            || top > post.id
            || topic.hidden
            || self
                .chats
                .get(&chat)
                .is_none_or(|c| !c.forum || c.kind != Kind::Group)
            || self.forum.removed(chat, top)
            || post.thread.is_some_and(|supplied| supplied != top)
            || self.histories.get(&chat).is_some_and(|h| {
                h.deleted.contains(&post.id)
                    || top > 1 && h.deleted.contains(&top)
                    || h.get(post.id)
                        .is_some_and(|m| m.id != top && m.forum_topic() != top)
            })
        {
            self.notify("Тема или сообщение больше недоступны");
            return;
        }
        if self.forum.pane_chat() != Some(chat) {
            self.open_dialog(chat);
        }
        self.linked_topic(chat, topic, post.id);
        self.pending_cue(chat, post, top)
    }
    pub(in crate::ui::home) fn forum_link_ready(
        &mut self,
        ticket: Ticket,
        chat: ChatId,
        id: MsgId,
        top: Option<MsgId>,
        result: Result<Reply, String>,
        prefs: &Prefs,
    ) {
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
            || prefs.streamer
            || p.since.elapsed() >= TIMEOUT
        {
            return;
        }
        match result {
            Ok(Reply::TopicInfo(Some(t))) if top.is_none_or(|v| v == t.id) => {
                self.open_linked_topic(chat, p.post, t)
            }
            Err(e) => self.notify(e),
            _ => self.notify("Тема недоступна"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const ROOM: ChatId = -1_000_000_098_765;
    fn sample() -> Desk {
        let mut d = Desk::demo(&Options::parse(["--demo".to_owned()].into_iter()));
        let c = Chat {
            id: ROOM,
            username: "room_works".into(),
            title: "Проект".into(),
            forum: true,
            kind: Kind::Group,
            ..Default::default()
        }
        .indexed();
        d.chats.insert(ROOM, c);
        let mut h = History::default();
        h.page(
            vec![
                Message {
                    chat: ROOM,
                    id: 41,
                    time: 111,
                    service: true,
                    thread: Some(41),
                    ..Default::default()
                },
                Message {
                    chat: ROOM,
                    id: 48,
                    time: 123,
                    non_topic_reply: true,
                    reply: Some(44),
                    thread: Some(44),
                    ..Default::default()
                },
                Message {
                    chat: ROOM,
                    id: 91,
                    time: 145,
                    thread: Some(41),
                    text: "Готово".into(),
                    ..Default::default()
                },
            ],
            true,
            0,
        );
        d.histories.insert(ROOM, h);
        d
    }
    fn topic(id: MsgId) -> Topic {
        Topic {
            id,
            title: format!("Раздел {id}"),
            ..Default::default()
        }
    }
    fn begin(d: &mut Desk, s: &str) -> (Ticket, MsgId, Option<MsgId>) {
        assert!(d.post_link(&Url::parse(s).unwrap()));
        let p = d.travel.resolving.as_ref().unwrap();
        let (ticket, request) = d
            .queue
            .iter()
            .find(|(ticket, _)| *ticket == p.ticket)
            .unwrap();
        let Request::ForumLink { chat, id, top } = request else {
            panic!("no topic lookup")
        };
        assert_eq!(*chat, ROOM);
        (*ticket, *id, *top)
    }
    fn finish(d: &mut Desk, req: (Ticket, MsgId, Option<MsgId>), t: Topic) {
        d.forum_link_ready(
            req.0,
            ROOM,
            req.1,
            req.2,
            Ok(Reply::TopicInfo(Some(t))),
            &Prefs::default(),
        );
    }
    #[test]
    fn direct_topic_links_and_general_open_the_topic_list_not_the_overview() {
        for (url, top) in [
            ("https://t.me/room_works/41", 41),
            ("https://t.me/c/98765/1", 1),
            ("tg://resolve?domain=room_works&post=41", 41),
        ] {
            let mut d = sample();
            let req = begin(&mut d, url);
            assert_eq!(req.2, Some(top));
            finish(&mut d, req, topic(top));
            assert_eq!(d.threads.current.as_ref().unwrap().top, top);
            assert_eq!(d.forum.pane_chat(), Some(ROOM));
            assert_eq!(d.active, Some(ROOM));
            assert!(d.travel.pending.is_none());
            assert!(d.viewport.jump.is_none());
            d.thread_back();
            assert!(d.active.is_none());
            assert_eq!(d.forum.pane_chat(), Some(ROOM));
        }
    }
    #[test]
    fn message_url_targets_the_thread_window_with_drafts_preserved() {
        for (url, top, id) in [
            ("https://t.me/c/98765/41/91", 41, 91),
            ("https://t.me/room_works/91", 41, 91),
            (
                "tg://privatepost?channel=98765&post=91&thread=41&t=0",
                41,
                91,
            ),
            ("https://t.me/room_works/48", 1, 48),
            ("https://t.me/room_works/123", 41, 123),
        ] {
            let mut d = sample();
            d.local
                .thread_drafts
                .insert(format!("{ROOM}:{top}"), "Черновик темы".into());
            let req = begin(&mut d, url);
            assert_eq!(req.2, (id != 123).then_some(top));
            finish(&mut d, req, topic(top));
            let v = d.threads.current.as_ref().unwrap();
            assert_eq!((v.chat, v.top), (ROOM, top));
            assert_eq!(d.draft.text, "Черновик темы");
            assert_eq!(d.viewport.jump, Some(id));
            assert!(d.queue.iter().any(|(tk,r)|Some(*tk)==d.travel.pending&&matches!(r,Request::ThreadWindow{chat:ROOM,top:t,id:i,newer:false} if *i==id&&*t==top)));
            assert_eq!(d.travel.media_link.is_some(), url.contains("t=0"));
        }
    }
    #[test]
    fn topic_navigation_discards_stale_closed_deleted_and_mismatched_links() {
        let mut d = sample();
        let initial = d.active;
        assert!(d.post_link(&Url::parse("https://t.me/room_works/23/91").unwrap()));
        assert!(d.travel.resolving.is_none());
        assert_eq!(d.active, initial);
        let old = begin(&mut d, "https://t.me/room_works/41/91");
        let current = begin(&mut d, "https://t.me/room_works/1");
        finish(&mut d, old, topic(41));
        assert_eq!(d.active, initial);
        finish(&mut d, current, topic(84));
        assert_eq!(d.active, initial);
        let old = begin(&mut d, "https://t.me/room_works/41/91");
        d.select(102);
        finish(&mut d, old, topic(41));
        assert_eq!(d.active, Some(102));
        let old = begin(&mut d, "https://t.me/room_works/41/91");
        d.topic_notice(ROOM, crate::telegram::TopicNotice::Deleted(41));
        finish(&mut d, old, topic(41));
        assert_eq!(d.active, Some(102));
        assert!(d.threads.current.is_none());
        let mut d = sample();
        let req = begin(&mut d, "https://t.me/room_works/41");
        finish(
            &mut d,
            req,
            Topic {
                closed: true,
                ..topic(41)
            },
        );
        assert!(!d.thread_writable(ROOM));
    }
    #[test]
    fn opening_topic_from_combined_view_uses_known_metadata_and_respects_streamer() {
        let mut d = sample();
        d.select(ROOM);
        d.virtual_width = 1250.;
        d.reveal_topic_list(ROOM);
        assert_eq!(d.active, Some(ROOM));
        d.threads.topics = vec![topic(1), topic(41)];
        d.open_message_topic(
            ROOM,
            91,
            &Prefs {
                streamer: true,
                ..Default::default()
            },
        );
        assert!(d.threads.current.is_none());
        d.open_message_topic(ROOM, 91, &Prefs::default());
        assert_eq!(d.viewport.jump, Some(91));
        assert_eq!(d.threads.current.as_ref().unwrap().top, 41);
        assert!(d.travel.resolving.is_none());
        d.virtual_width = 420.;
        d.reveal_topic_list(ROOM);
        assert!(d.active.is_none());
        assert_eq!(d.forum.pane_chat(), Some(ROOM));
    }

    #[test]
    fn link_copy_uses_public_or_private_address_and_respects_protections() {
        let d = sample();
        let mut room = d.chats[&ROOM].clone();
        let p = Prefs::default();
        assert_eq!(
            topic_link(&room, 41, &p).as_deref(),
            Some("https://t.me/room_works/41")
        );
        let msg = d.histories[&ROOM].get(48).unwrap();
        assert_eq!(
            share_link(&room, msg, &p, None).as_deref(),
            Some("https://t.me/room_works/1/48")
        );
        room.username.clear();
        assert_eq!(
            topic_link(&room, 1, &p).as_deref(),
            Some("https://t.me/c/98765/1")
        );
        assert!(topic_link(&room, 0, &p).is_none());
        assert!(
            topic_link(
                &room,
                41,
                &Prefs {
                    streamer: true,
                    ..p.clone()
                }
            )
            .is_none()
        );
        room.protected = true;
        assert!(topic_link(&room, 41, &p).is_none());
    }
}
