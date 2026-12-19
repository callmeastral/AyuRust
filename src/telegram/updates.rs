use super::{DialogAction, StoryEvent, StoryKey};
use super::{Event, TopicNotice, convert};
use crate::model::{ChatId, Kind};
use grammers_client::tl::enums::{DialogPeer, NotifyPeer};
use grammers_client::{
    tl::enums::{SendMessageAction as Action, Update as T},
    update::Update,
};
use grammers_session::types::PeerId;

fn channel(n: i64) -> Option<ChatId> {
    PeerId::channel(n).map(convert::id)
}
fn typing(a: &Action) -> bool {
    !matches!(
        a,
        Action::SendMessageCancelAction | Action::SendMessageStopDraftAction(_)
    )
}

pub fn incoming(update: Update) -> Option<Event> {
    Some(match update {
        Update::NewMessage(m)
            if matches!(
                m.action(),
                Some(
                    grammers_client::tl::enums::MessageAction::SetChatTheme(_)
                        | grammers_client::tl::enums::MessageAction::SetChatWallPaper(_)
                )
            ) =>
        {
            Event::NewTheme(Box::new(convert::message(&m)))
        }
        Update::NewMessage(m) => {
            let msg = Box::new(convert::message(&m));
            use grammers_client::tl::enums::MessageAction;
            match m.action() {
                Some(MessageAction::PhoneCall(a)) => {
                    let call = convert::call(a, msg.outgoing);
                    Event::NewCall(msg, call)
                }
                Some(MessageAction::SetMessagesTtl(a)) => Event::TimerChanged {
                    chat: msg.chat,
                    seconds: a.period,
                    service: Some(msg),
                },
                _ => Event::New(msg),
            }
        }
        Update::MessageEdited(m) => Event::Edited(Box::new(convert::message(&m))),
        Update::MessageDeleted(d) => {
            Event::Deleted(d.channel_id().and_then(channel), d.into_messages())
        }
        Update::Raw(raw) => match raw.raw {
            event @ (T::GroupCall(_) | T::GroupCallParticipants(_)) => {
                Event::Room(Box::new(super::ops::rooms::pulse(&event)?))
            }
            T::PeerWallpaper(v) => Event::PaperChanged(convert::id(v.peer.into())),
            T::PeerHistoryTtl(v) => Event::TimerChanged {
                chat: convert::id(v.peer.into()),
                seconds: v.ttl_period.unwrap_or_default(),
                service: None,
            },
            T::WebPage(v) => Event::Web(convert::web::refresh(None, &v.webpage)?),
            T::ChannelWebPage(v) => Event::Web(convert::web::refresh(
                Some(channel(v.channel_id)?),
                &v.webpage,
            )?),
            T::Story(v) => {
                let chat = convert::id(v.peer.into());
                Event::Story(match &v.story {
                    grammers_client::tl::enums::StoryItem::Deleted(v) => {
                        StoryEvent::Removed(StoryKey { chat, id: v.id })
                    }
                    item => StoryEvent::Post(chat, convert::story_mark(item)?),
                })
            }
            T::ReadStories(v) => {
                Event::Story(StoryEvent::Seen(convert::id(v.peer.into()), v.max_id))
            }
            T::SentStoryReaction(v) => Event::Story(StoryEvent::Reacted(
                StoryKey {
                    chat: convert::id(v.peer.into()),
                    id: v.story_id,
                },
                convert::story_reaction(&v.reaction),
            )),
            T::ReadHistoryInbox(r) if r.top_msg_id.is_some() => Event::ReadTopic {
                chat: convert::id(r.peer.into()),
                top: r.top_msg_id?,
                through: r.max_id,
            },
            T::ReadChannelDiscussionInbox(r) => Event::ReadTopic {
                chat: channel(r.channel_id)?,
                top: r.top_msg_id,
                through: r.read_max_id,
            },
            T::ReadHistoryInbox(r) => Event::Read {
                chat: convert::id(r.peer.into()),
                through: r.max_id,
                outgoing: false,
                remaining: Some(r.still_unread_count.max(0) as u32),
            },
            T::ReadHistoryOutbox(r) => Event::Read {
                chat: convert::id(r.peer.into()),
                through: r.max_id,
                outgoing: true,
                remaining: None,
            },
            T::ReadChannelInbox(r) => Event::Read {
                chat: channel(r.channel_id)?,
                through: r.max_id,
                outgoing: false,
                remaining: Some(r.still_unread_count.max(0) as u32),
            },
            T::ReadChannelOutbox(r) => Event::Read {
                chat: channel(r.channel_id)?,
                through: r.max_id,
                outgoing: true,
                remaining: None,
            },
            T::DialogUnreadMark(r) if r.saved_peer_id.is_none() => {
                let DialogPeer::Peer(peer) = r.peer else {
                    return None;
                };
                Event::StateChanged(
                    convert::id(peer.peer.into()),
                    DialogAction::MarkUnread(r.unread),
                )
            }
            T::DialogPinned(r) => {
                let DialogPeer::Peer(peer) = r.peer else {
                    return None;
                };
                Event::StateChanged(convert::id(peer.peer.into()), DialogAction::Pin(r.pinned))
            }
            T::PendingJoinRequests(v) => {
                Event::JoinRequests(convert::id(v.peer.into()), v.requests_pending.max(0))
            }
            T::SavedReactionTags => Event::TagsChanged,
            T::SavedDialogPinned(_) | T::PinnedSavedDialogs(_) => Event::SavedOrder,
            T::PinnedDialogs(_) => Event::Reordered,
            T::PinnedForumTopic(v) => Event::Topic(
                convert::id(v.peer.into()),
                TopicNotice::Pinned(v.topic_id, v.pinned),
            ),
            T::PinnedForumTopics(v) => {
                Event::Topic(convert::id(v.peer.into()), TopicNotice::Order(v.order))
            }
            T::EditForumTopic(v) => Event::Topic(
                convert::id(v.peer.into()),
                TopicNotice::Edited {
                    top: v.topic_id,
                    title: v.title,
                    emoji: v.icon_emoji_id,
                    closed: v.closed,
                    hidden: v.hidden,
                },
            ),
            T::ChatDefaultBannedRights(v) => Event::PeerChanged(convert::id(v.peer.into())),
            T::Channel(v) => Event::PeerChanged(channel(v.channel_id)?),
            T::Chat(v) => Event::PeerChanged(convert::id(PeerId::chat(v.chat_id)?)),
            T::UserName(v) => Event::PeerChanged(v.user_id),
            T::PinnedMessages(v) => {
                Event::PinnedMessages(convert::id(v.peer.into()), v.messages, v.pinned)
            }
            T::PinnedChannelMessages(v) => {
                Event::PinnedMessages(channel(v.channel_id)?, v.messages, v.pinned)
            }
            T::NewScheduledMessage(v) => {
                let grammers_client::tl::enums::Message::Message(m) = v.message else {
                    return None;
                };
                Event::ScheduledChange {
                    chat: convert::id(m.peer_id.into()),
                    removed: Vec::new(),
                }
            }
            T::DeleteScheduledMessages(v) => Event::ScheduledChange {
                chat: convert::id(v.peer.into()),
                removed: v.messages,
            },
            T::FolderPeers(r) => Event::ArchiveChanges(
                r.folder_peers
                    .into_iter()
                    .map(|entry| {
                        let grammers_client::tl::enums::FolderPeer::Peer(folder) = entry;
                        (convert::id(folder.peer.into()), folder.folder_id == 1)
                    })
                    .collect(),
            ),
            T::NotifySettings(r) => {
                let (chat, kind) = match r.peer {
                    NotifyPeer::Peer(v) => (Some(convert::id(v.peer.into())), Kind::User),
                    NotifyPeer::NotifyUsers => (None, Kind::User),
                    NotifyPeer::NotifyForumTopic(v) => {
                        return Some(Event::TopicRule(
                            convert::id(v.peer.into()),
                            v.top_msg_id,
                            convert::notification_rule(r.notify_settings),
                        ));
                    }
                    NotifyPeer::NotifyChats => (None, Kind::Group),
                    NotifyPeer::NotifyBroadcasts => (None, Kind::Channel),
                    _ => return None,
                };
                Event::NotificationRule {
                    chat,
                    kind,
                    rule: convert::notification_rule(r.notify_settings),
                }
            }
            T::ChatUserTyping(v) => Event::Typing {
                chat: convert::id(PeerId::chat(v.chat_id)?),
                active: typing(&v.action),
            },
            T::UserTyping(v) => Event::Typing {
                chat: v.user_id,
                active: typing(&v.action),
            },
            T::ChannelUserTyping(v) => Event::Typing {
                chat: channel(v.channel_id)?,
                active: typing(&v.action),
            },
            T::DraftMessage(d) if d.top_msg_id.is_none() && d.saved_peer_id.is_none() => {
                Event::DraftChanged(convert::id(d.peer.into()), convert::cloud_text(d.draft))
            }
            T::DialogFilter(_) | T::DialogFilterOrder(_) | T::DialogFilters => {
                Event::FoldersChanged
            }
            T::SavedGifs => Event::SavedGifsChanged,
            T::StickerSets(v) if !v.masks => Event::PacksChanged(v.emojis),
            T::StickerSetsOrder(v) if !v.masks => Event::PacksChanged(v.emojis),
            T::NewStickerSet(v) => {
                use grammers_client::tl::enums as te;
                let te::messages::StickerSet::Set(data) = v.stickerset else {
                    return None;
                };
                let te::StickerSet::Set(set) = data.set;
                if set.masks {
                    return None;
                }
                Event::PacksChanged(set.emojis)
            }
            T::RecentEmojiStatuses => Event::RecentStatusesChanged,
            T::UserEmojiStatus(v) => {
                Event::EmojiChanged(v.user_id, convert::emoji_status(&v.emoji_status))
            }
            T::UserStatus(v) => {
                let (online, info) = convert::status(&v.status);
                Event::Presence {
                    user: v.user_id,
                    online,
                    info,
                }
            }
            T::MessagePoll(v) => Event::PollChanged {
                chat: v.peer.map(|p| convert::id(p.into())),
                id: v.msg_id,
                poll: v.poll_id,
            },
            T::ReadMessagesContents(v) => Event::ReadContents {
                chat: None,
                ids: v.messages,
            },
            T::ChannelReadMessagesContents(v) => Event::ReadContents {
                chat: Some(channel(v.channel_id)?),
                ids: v.messages,
            },
            T::MessageReactions(v) => Event::Reactions {
                chat: convert::id(v.peer.into()),
                change: convert::reaction_update(v.msg_id, &v.reactions),
            },
            _ => return None,
        },
        _ => return None,
    })
}

/// Polled as one long-lived future. Creating a new next() future per select
/// would abandon a partially processed update whenever an upload, keystroke
/// or checkpoint wins the race.
pub(super) async fn receive(
    stream: &mut grammers_client::client::UpdateStream,
    ui: &super::Mailbox,
    phone: &crate::voip::Phone,
    rooms: &super::ops::rooms::live::GroupAudio,
    link: &super::health::Link,
) -> anyhow::Result<()> {
    use std::time::{Duration, Instant};
    let mut sync_at = Instant::now();
    let mut burst = 0;
    loop {
        match stream.next().await {
            Ok(u) => {
                link.received();
                if let Update::NewMessage(m) = &u
                    && let Some(event) = convert::forum::service_notice(&(**m).raw)
                {
                    ui.emit(event);
                }
                if let Update::Raw(raw) = &u {
                    phone.incoming(&raw.raw);
                    if rooms.comment(&raw.raw) {
                        ui.ctx.request_repaint();
                    }
                }
                if let Some(event) = incoming(u) {
                    if let Event::Room(ref pulse) = event {
                        rooms.update(pulse);
                    }
                    ui.emit(event);
                }
                let now = Instant::now();
                if now >= sync_at {
                    stream
                        .sync_update_state()
                        .await
                        .map_err(anyhow::Error::from_boxed)?;
                    sync_at = now + Duration::from_secs(2);
                }
                burst += 1;
                if burst == 48 {
                    burst = 0;
                    tokio::task::yield_now().await;
                }
            }
            Err(e) if super::health::fatal(&e) => return Err(e.into()),
            Err(e) => tokio::time::sleep(link.stream_failure(&e)).await,
        }
    }
}
