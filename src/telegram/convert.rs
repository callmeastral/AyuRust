use crate::model::*;
use grammers_client::{
    media::Media as TgMedia,
    message::Message as TgMessage,
    peer::{Dialog, Peer},
    tl::enums as te,
};
use grammers_session::types::PeerId;
mod paper;
pub(super) fn wallpaper(v: &te::WallPaper) -> Option<ChatPaper> {
    paper::describe(v)
}
mod accents;
pub(super) mod forum;
pub(super) mod web;

pub fn id(id: PeerId) -> ChatId {
    id.bot_api_dialog_id().unwrap_or_default()
}

pub fn status(status: &te::UserStatus) -> (bool, String) {
    let now = chrono::Utc::now().timestamp();
    (
        false,
        match status {
            te::UserStatus::Online(v) if v.expires as i64 > now => return (true, "в сети".into()),
            te::UserStatus::Offline(v) => {
                let last = v.was_online as i64;
                if now - last < 60 {
                    "только что".into()
                } else if now - last < 3600 {
                    format!("заходил(а) {} мин назад", (now - last) / 60)
                } else {
                    format!(
                        "{} в {}",
                        day_label(last, now).to_lowercase(),
                        time_label(last, false)
                    )
                }
            }
            te::UserStatus::Recently(_) => "был(а) недавно".into(),
            te::UserStatus::LastWeek(_) => "был(а) на этой неделе".into(),
            te::UserStatus::LastMonth(_) => "был(а) в этом месяце".into(),
            _ => "был(а) давно".into(),
        },
    )
}

pub(super) fn emoji_status(raw: &te::EmojiStatus) -> Option<StatusEmoji> {
    match raw {
        te::EmojiStatus::Status(v) if v.document_id != 0 => Some(StatusEmoji {
            doc: v.document_id,
            until: v.until,
            gift: None,
        }),
        te::EmojiStatus::Collectible(v) if v.document_id != 0 && v.collectible_id != 0 => {
            Some(StatusEmoji {
                doc: v.document_id,
                until: v.until,
                gift: Some(
                    Collectible {
                        id: v.collectible_id,
                        backdrop: [v.center_color, v.edge_color, v.pattern_color, v.text_color]
                            .map(|c| c as u32 & 0xffffff),
                        pattern: v.pattern_document_id,
                        title: v.title.clone(),
                    }
                    .into(),
                ),
            })
        }
        _ => None,
    }
}

pub fn peer(p: &Peer) -> Chat {
    let mut chat = Chat {
        id: id(p.id()),
        title: p.name().unwrap_or("Без имени").to_owned(),
        username: p.username().unwrap_or_default().to_owned(),
        ..Default::default()
    };
    chat.paint = accents::paint(p);
    match p {
        Peer::User(u) => {
            chat.kind = if u.is_self() {
                Kind::Saved
            } else if u.is_bot() {
                Kind::Bot
            } else {
                Kind::User
            };
            if u.is_self() {
                chat.title = "Избранное".into();
            } else if u.deleted() {
                chat.title = "Удалённый аккаунт".into();
                chat.locked = true;
            } else if !u.full_name().is_empty() {
                chat.title = u.full_name();
            }
            chat.premium = matches!(&u.raw,te::User::User(v) if v.premium);
            if let te::User::User(raw) = &u.raw {
                chat.inline_hint = raw.bot_inline_placeholder.clone();
                chat.emoji_status = raw.emoji_status.as_ref().and_then(emoji_status);
                chat.warning = PeerWarning::flags(raw.scam, raw.fake);
            }
            chat.photo_id = u.photo().map(|p| p.photo_id);
            chat.verified = u.verified();
            chat.contact = u.contact();
            if chat.kind == Kind::User {
                (chat.online, chat.info) = status(u.status());
            }
        }
        Peer::Group(g) => {
            chat.kind = Kind::Group;
            chat.photo_id = g.photo().map(|p| p.photo_id);
            match &g.raw {
                te::Chat::Channel(c) => {
                    chat.verified = c.verified;
                    chat.emoji_status = c.emoji_status.as_ref().and_then(emoji_status);
                    chat.warning = PeerWarning::flags(c.scam, c.fake);
                    chat.forum = c.forum;
                    chat.autotranslation = c.autotranslation;
                    chat.room_active = c.call_active;
                    chat.staff = staff(true, c.left, c.creator, &c.admin_rights);
                    chat.posting = posting(
                        chat.staff.admin,
                        &c.default_banned_rights,
                        &c.banned_rights,
                        c.slowmode_enabled,
                    );
                    chat.allow_comments = !c.join_to_send && !chat.posting.permanently_locked();
                    chat.protected = c.noforwards;
                    chat.left = c.left;
                    chat.can_invite = !c.left
                        && (c.creator || can_invite(&c.admin_rights, &c.default_banned_rights));
                    chat.can_delete = !c.left
                        && (c.creator
                            || matches!(&c.admin_rights,Some(te::ChatAdminRights::Rights(v)) if v.delete_messages));
                    chat.can_manage = !c.left && (c.creator || can_manage(&c.admin_rights));
                    chat.locked = c.left || chat.posting.permanently_locked();
                    if let Some(n) = c.participants_count {
                        chat.info = format!("Участники · {n}");
                    }
                }
                te::Chat::Chat(c) => {
                    chat.staff = staff(false, c.left || c.deactivated, c.creator, &c.admin_rights);
                    chat.room_active = c.call_active;
                    chat.left = c.left;
                    chat.can_invite = !c.left
                        && (c.creator || can_invite(&c.admin_rights, &c.default_banned_rights));
                    chat.can_delete = !c.left
                        && (c.creator
                            || matches!(&c.admin_rights,Some(te::ChatAdminRights::Rights(v)) if v.delete_messages));
                    chat.can_manage = !c.left && (c.creator || can_manage(&c.admin_rights));
                    chat.posting =
                        posting(chat.staff.admin, &c.default_banned_rights, &None, false);
                    chat.locked = c.left || c.deactivated || chat.posting.permanently_locked();
                    chat.protected = c.noforwards;
                    chat.info = format!("Участники · {}", c.participants_count);
                }
                _ => chat.locked = true,
            }
        }
        Peer::Channel(c) => {
            chat.kind = Kind::Channel;
            chat.autotranslation = c.raw.autotranslation;
            chat.room_active = c.raw.call_active;
            chat.left = c.raw.left;
            chat.staff = staff(true, c.raw.left, c.raw.creator, &c.raw.admin_rights);
            chat.can_invite =
                !chat.left && (c.raw.creator || c.admin_rights().is_some_and(|r| r.invite_users));
            chat.can_delete = !chat.left
                && (c.raw.creator || c.admin_rights().is_some_and(|r| r.delete_messages));
            chat.can_manage = !chat.left && (c.raw.creator || can_manage(&c.raw.admin_rights));
            chat.verified = c.raw.verified;
            chat.emoji_status = c.raw.emoji_status.as_ref().and_then(emoji_status);
            chat.warning = PeerWarning::flags(c.raw.scam, c.raw.fake);
            chat.photo_id = c.photo().map(|p| p.photo_id);
            chat.protected = c.raw.noforwards;
            chat.locked =
                chat.left || !(c.raw.creator || c.admin_rights().is_some_and(|r| r.post_messages));
            if let Some(n) = c.raw.participants_count {
                chat.info = format!("Подписчики · {n}");
            }
        }
        Peer::Community(_) => {
            chat.kind = Kind::Group;
            chat.info = "Сообщество".into();
        }
    }
    if chat.info.is_empty() {
        chat.info = chat.kind.label().into();
    }
    chat.indexed()
}

fn staff(modern: bool, left: bool, creator: bool, rights: &Option<te::ChatAdminRights>) -> Staff {
    let r = rights.as_ref().map(|te::ChatAdminRights::Rights(r)| r);
    Staff {
        modern,
        admin: !left && (creator || r.is_some()),
        owner: !left && creator,
        ban: !left && (creator || r.is_some_and(|v| v.ban_users)),
        promote: !left && (creator || r.is_some_and(|v| v.add_admins)),
        topics: !left && modern && (creator || r.is_some_and(|v| v.manage_topics)),
    }
}
fn can_manage(a: &Option<te::ChatAdminRights>) -> bool {
    matches!(a,Some(te::ChatAdminRights::Rights(r)) if r.change_info)
}
fn can_invite(a: &Option<te::ChatAdminRights>, d: &Option<te::ChatBannedRights>) -> bool {
    matches!(a,Some(te::ChatAdminRights::Rights(r)) if r.invite_users)
        || !matches!(d,Some(te::ChatBannedRights::Rights(r)) if r.invite_users)
}
fn posting(
    admin: bool,
    defaults: &Option<te::ChatBannedRights>,
    personal: &Option<te::ChatBannedRights>,
    slow: bool,
) -> Posting {
    if admin {
        return Posting::default();
    }
    Posting {
        defaults: defaults
            .as_ref()
            .map(super::ops::denied)
            .unwrap_or_default(),
        personal: personal
            .as_ref()
            .map(super::ops::denied)
            .unwrap_or_default(),
        until: personal
            .as_ref()
            .map(|te::ChatBannedRights::Rights(v)| v.until_date)
            .unwrap_or_default(),
        slow,
    }
}

pub fn notification_rule(raw: te::PeerNotifySettings) -> NotifyRule {
    let te::PeerNotifySettings::Settings(n) = raw;
    NotifyRule {
        until: n.mute_until,
        show: n.show_previews,
        sound: n
            .other_sound
            .map(|s| !matches!(s, te::NotificationSound::None)),
    }
}

pub fn dialog(d: &Dialog) -> Chat {
    let mut c = peer(d.peer());
    if let te::Dialog::Dialog(raw) = &d.raw {
        dialog_fields(&mut c, raw);
    }
    if let Some(m) = &d.last_message {
        let last = message(m);
        if last
            .expires
            .is_none_or(|t| t > chrono::Utc::now().timestamp())
        {
            c.apply_preview(&last);
        }
    }
    c
}

pub(super) fn dialog_fields(c: &mut Chat, raw: &grammers_client::tl::types::Dialog) {
    c.pinned = raw.pinned;
    c.archived = raw.folder_id == Some(1);
    c.read_in = raw.read_inbox_max_id;
    c.read_out = raw.read_outbox_max_id;
    c.alerts = AlertCounts::new(
        raw.unread_mentions_count,
        raw.unread_reactions_count,
        raw.unread_poll_votes_count,
    );
    c.unread = raw.unread_count.max(i32::from(raw.unread_mark)) as u32;
    c.notify = notification_rule(raw.notify_settings.clone());
    c.muted = c.notify.muted(chrono::Utc::now().timestamp());
}

mod interactive;
pub fn message(m: &TgMessage) -> Message {
    let chat = id(m.peer_id());
    let mut result = Message {
        chat,
        id: m.id(),
        sender: m.sender_id().map(id).unwrap_or(chat),
        ink: m.sender().and_then(accents::name),
        author: m
            .sender()
            .and_then(Peer::name)
            .or_else(|| m.post_author())
            .unwrap_or_default()
            .into(),
        text: m.text().to_owned(),
        time: m.date().as_second(),
        outgoing: m.outgoing(),
        edit_time: m
            .edit_date()
            .filter(|_| !m.edit_hide())
            .map(|v| v.as_second()),
        reply: m.reply_to_message_id(),
        media: media(m.media()).into(),
        views: m.view_count(),
        replies: m.reply_count(),
        pinned: m.pinned(),
        ..Default::default()
    };
    if let te::Message::Message(raw) = &m.raw {
        details(&mut result, raw);
    }
    if let te::Message::Service(s) = &m.raw {
        result.silent_delivery = s.silent;
        result.expires = s.ttl_period.map(|ttl| i64::from(s.date) + i64::from(ttl));
        result.thread = forum::service_thread(s);
    }
    if let Some(a) = m.action() {
        result.service = true;
        result.text = action_text(a, result.outgoing);
        if let te::MessageAction::SetChatWallPaper(v) = a {
            result.meta.wallpaper = wallpaper(&v.wallpaper).map(Into::into);
            if result.meta.wallpaper.is_some() && !result.outgoing && chat > 0 {
                result.text.push_str(" · Посмотреть");
            }
        }
    }
    if result.text.is_empty() && result.media.kind == MediaKind::None {
        result.text = "Сообщение нового формата".into();
    }
    result
}

fn details(result: &mut Message, raw: &grammers_client::tl::types::Message) {
    result.meta = MessageFields {
        via_bot: raw.via_bot_id,
        album: raw.grouped_id,
        effect: raw.effect.and_then(EffectId::new),
        buttons: raw
            .reply_markup
            .as_ref()
            .and_then(interactive::buttons)
            .map(std::sync::Arc::new),
        ..Default::default()
    }
    .into();
    if raw.invert_media
        && matches!(
            result.media.kind,
            MediaKind::Photo | MediaKind::Video | MediaKind::Animation
        )
    {
        result.media.caption_above = true;
    }
    if result.media.web.is_some()
        && let Some(page) = result.media.web.as_mut()
    {
        page.above = raw.invert_media;
    }
    result.attention.mention = !raw.out && raw.mentioned && raw.media_unread;
    if let Some(te::MessageMedia::Document(doc)) = &raw.media {
        let (mut voice, mut round) = (doc.voice, doc.round);
        if let Some(te::Document::Document(file)) = &doc.document {
            for attr in &file.attributes {
                match attr {
                    te::DocumentAttribute::Audio(a) => voice |= a.voice,
                    te::DocumentAttribute::Video(v) => round |= v.round_message,
                    _ => {}
                }
            }
        }
        if voice {
            result.media.kind = MediaKind::Voice;
        } else if round {
            result.media.kind = MediaKind::Round;
            result.media.title.clear();
            result.media.caption_above = false;
        }
        result.attention.playback = !raw.out && raw.media_unread && (voice || round);
    }
    result.protected = raw.noforwards;
    result.silent_delivery = raw.silent;
    result.comments = matches!(&raw.replies,Some(te::MessageReplies::Replies(v)) if v.comments);
    if let Some(te::MessageReplyHeader::Header(h)) = &raw.reply_to {
        reply_details(result, h);
    }
    if let Some(te::MessageMedia::Poll(data)) = &raw.media {
        let te::PollResults::Results(results) = &data.results;
        result.attention.vote = results.has_unread_votes;
        result.media.survey = Some(std::sync::Arc::new(interactive::poll(
            data,
            raw.fwd_from
                .as_ref()
                .map_or(result.time, |te::MessageFwdHeader::Header(h)| {
                    i64::from(h.date)
                }),
            raw.fwd_from.is_some(),
        )));
    }
    result.expires = raw
        .ttl_period
        .map(|ttl| result.time.saturating_add(ttl as i64));
    if let Some(te::MessageFwdHeader::Header(fwd)) = &raw.fwd_from {
        result.forward = fwd
            .from_name
            .as_ref()
            .or(fwd.post_author.as_ref())
            .map(|s| s.as_str().into())
            .unwrap_or_else(|| "Пересланное сообщение".into());
    }
    if let Some(reactions) = &raw.reactions {
        result.list_reactions = can_list_reactions(reactions);
        result.attention.reaction = reaction_unread(reactions).unwrap_or(false);
        result.reactions = reaction_list(reactions).into();
        let te::MessageReactions::Reactions(v) = reactions;
        result.reactions_as_tags = v.reactions_as_tags;
    }
    if let Some(e) = &raw.entities {
        result.entities = entities(&result.text, e).into();
    }
    if result.media.expiring {
        result.media.title = "Временное вложение".into();
        result.media.thumb = None;
    }
}

/// Decode full outgoing messages from the RPC itself without a second round
/// trip. The caller checks the destination and updateMessageID mapping.
pub(super) fn confirmed(m: grammers_client::tl::types::Message, me: ChatId) -> Message {
    let chat = id(m.peer_id.clone().into());
    let sender = m
        .from_id
        .clone()
        .map(|v| id(v.into()))
        .unwrap_or(if m.out && !m.post { me } else { chat });
    let reply = if let Some(te::MessageReplyHeader::Header(r)) = &m.reply_to {
        r.reply_to_msg_id
    } else {
        None
    };
    let replies = if let Some(te::MessageReplies::Replies(r)) = &m.replies {
        Some(r.replies)
    } else {
        None
    };
    let mut result = Message {
        chat,
        id: m.id,
        sender,
        author: m.post_author.as_deref().unwrap_or_default().into(),
        text: m.message.clone(),
        time: i64::from(m.date),
        outgoing: m.out,
        reply,
        views: m.views,
        replies,
        media: media(m.media.clone().and_then(TgMedia::from_raw)).into(),
        pinned: m.pinned,
        edit_time: m.edit_date.filter(|_| !m.edit_hide).map(i64::from),
        ..Default::default()
    };
    details(&mut result, &m);
    result
}

/// Full content from messages.getReplies, sharing raw fields with sent
/// message confirmation. These replies already include the peer directory.
pub(super) fn thread_content(
    raw: te::Message,
    me: ChatId,
    peers: &std::collections::HashMap<ChatId, Chat>,
) -> Option<Message> {
    let mut m = match raw {
        te::Message::Message(m) => confirmed(m, me),
        te::Message::Empty(_) => return None,
        te::Message::Service(m) => {
            let top = forum::service_thread(&m);
            let reply = match &m.reply_to {
                Some(te::MessageReplyHeader::Header(h)) => h.reply_to_msg_id,
                _ => None,
            };
            let silent = m.silent;
            let mut body = brief(te::Message::Service(m), me, peers)?;
            body.thread = top;
            body.reply = reply;
            body.silent_delivery = silent;
            body
        }
    };
    if let Some(c) = peers.get(&m.sender) {
        if !c.title.is_empty() {
            m.author = c.title.as_str().into();
        }
        m.ink = c.ink(false).cloned().map(std::sync::Arc::new);
    }
    if m.text.is_empty() && m.media.kind == MediaKind::None {
        m.text = "Сообщение нового формата".into();
    }
    Some(m)
}

pub(super) fn call(
    a: &grammers_client::tl::types::MessageActionPhoneCall,
    outgoing: bool,
) -> CallInfo {
    use te::PhoneCallDiscardReason as Reason;
    CallInfo {
        video: a.video,
        outgoing,
        seconds: a.duration.unwrap_or_default().max(0) as u32,
        end: match a.reason {
            Some(Reason::Missed) => CallEnd::Missed,
            Some(Reason::Busy) => CallEnd::Busy,
            Some(Reason::Disconnect) => CallEnd::Disconnected,
            Some(Reason::MigrateConferenceCall(_)) => CallEnd::Conference,
            _ => CallEnd::Normal,
        },
    }
}
fn action_text(a: &te::MessageAction, outgoing: bool) -> String {
    use te::MessageAction as A;
    match a {
        A::ChatCreate(a) => format!("Создана группа «{}»", a.title),
        A::ChannelCreate(a) => format!("Создан канал «{}»", a.title),
        A::ChatEditTitle(a) => format!("Новое название · {}", a.title),
        A::SetChatWallPaper(a) if a.same => "Выбран тот же фон чата".into(),
        A::SetChatWallPaper(a) if a.for_both => "Фон установлен для обоих".into(),
        A::SetChatWallPaper(_) => "Изменён фон чата".into(),
        A::SetChatTheme(a) => match &a.theme {
            te::ChatTheme::Theme(v) if v.emoticon.is_empty() => {
                "Восстановлена стандартная тема".into()
            }
            te::ChatTheme::Theme(v) => format!("Изменена тема чата · {}", v.emoticon),
            te::ChatTheme::UniqueGift(_) => "Установлена тема подарка".into(),
        },
        A::ChatEditPhoto(_) => "Фотография изменена".into(),
        A::ChatDeletePhoto => "Фотография удалена".into(),
        A::ChatAddUser(_) => "Добавлен участник".into(),
        A::ChatDeleteUser(_) => "Участник покинул группу".into(),
        A::ChatJoinedByLink(_) | A::ChatJoinedByRequest => "Новый участник".into(),
        A::PinMessage => "Закреплено сообщение".into(),
        A::PhoneCall(a) => call(a, outgoing).label(),
        A::GroupCall(a) => match a.duration {
            Some(n) => format!("Видеочат завершён · {}:{:02}", n.max(0) / 60, n.max(0) % 60),
            None => "Видеочат начался".into(),
        },
        A::GroupCallScheduled(a) => chrono::DateTime::from_timestamp(a.schedule_date.into(), 0)
            .map(|time| {
                format!(
                    "Запланирован видеочат · {}",
                    time.with_timezone(&chrono::Local).format("%d.%m.%Y %H:%M")
                )
            })
            .unwrap_or_else(|| "Запланирован видеочат".into()),
        A::InviteToGroupCall(_) => "Приглашение в видеочат".into(),
        A::ContactSignUp => "Теперь в Telegram".into(),
        A::CustomAction(a) => a.message.clone(),
        A::TopicCreate(a) => format!("Новая тема · {}", a.title),
        A::TopicEdit(a) => {
            if let Some(v) = &a.title {
                format!("Новое название темы · {v}")
            } else if let Some(v) = a.hidden {
                if v {
                    "Общая тема скрыта"
                } else {
                    "Общая тема снова видна"
                }
                .into()
            } else if let Some(v) = a.closed {
                if v {
                    "Тема закрыта"
                } else {
                    "Тема открыта"
                }
                .into()
            } else {
                "Значок темы изменён".into()
            }
        }
        A::HistoryClear => "История очищена".into(),
        A::SetMessagesTtl(_) => "Изменена настройка автоудаления".into(),
        _ => "Служебное сообщение".into(),
    }
}

pub fn can_list_reactions(v: &te::MessageReactions) -> bool {
    let te::MessageReactions::Reactions(raw) = v;
    raw.can_see_list
}
pub fn reaction_unread(reactions: &te::MessageReactions) -> Option<bool> {
    let te::MessageReactions::Reactions(raw) = reactions;
    if let Some(recent) = &raw.recent_reactions {
        Some(
            recent
                .iter()
                .any(|te::MessagePeerReaction::Reaction(r)| r.unread && !r.my),
        )
    } else {
        (!raw.min).then_some(false)
    }
}
pub fn reaction_update(
    id: MsgId,
    reactions: &te::MessageReactions,
) -> super::protocol::ReactionUpdate {
    let te::MessageReactions::Reactions(data) = reactions;
    super::protocol::ReactionUpdate {
        id,
        can_list: can_list_reactions(reactions),
        tags: data.reactions_as_tags,
        unread: reaction_unread(reactions),
        partial: data.min,
        reactions: reaction_list(reactions),
    }
}

pub fn reaction_key(v: &te::Reaction) -> Option<ReactionKey> {
    match v {
        te::Reaction::Emoji(a) => Some(ReactionKey::Emoji(a.emoticon.clone())),
        te::Reaction::CustomEmoji(v) => Some(ReactionKey::Custom(v.document_id)),
        te::Reaction::Paid => Some(ReactionKey::Paid),
        te::Reaction::Empty => None,
    }
}
pub fn reaction_list(reactions: &te::MessageReactions) -> Vec<Reaction> {
    let te::MessageReactions::Reactions(r) = reactions;
    r.results
        .iter()
        .filter_map(|te::ReactionCount::Count(v)| {
            Some(Reaction {
                key: reaction_key(&v.reaction)?,
                count: v.count,
                order: v.chosen_order,
            })
        })
        .collect()
}

fn dimensions((w, h): (i32, i32)) -> [u16; 2] {
    [
        u16::try_from(w).unwrap_or_default(),
        u16::try_from(h).unwrap_or_default(),
    ]
}

fn photo_size(photo: &grammers_client::tl::types::Photo) -> [u16; 2] {
    photo
        .sizes
        .iter()
        .filter_map(|s| match s {
            te::PhotoSize::Size(v) => Some((v.w, v.h)),
            te::PhotoSize::Progressive(v) => Some((v.w, v.h)),
            te::PhotoSize::PhotoCachedSize(v) => Some((v.w, v.h)),
            _ => None,
        })
        .filter(|&(w, h)| w > 0 && h > 0)
        .max_by_key(|&(w, h)| i64::from(w) * i64::from(h))
        .map(dimensions)
        .unwrap_or_default()
}
fn reply_details(result: &mut Message, h: &grammers_client::tl::types::MessageReplyHeader) {
    let chat = h
        .reply_to_peer_id
        .clone()
        .map(|p| id(p.into()))
        .unwrap_or(result.chat);
    let target = h.reply_to_msg_id.filter(|id| *id > 0);
    let origin = if h.reply_to_ephemeral || h.reply_to_scheduled {
        ReplyOrigin::Unavailable
    } else if chat != result.chat || h.reply_from.is_some() && h.reply_to_peer_id.is_none() {
        let (author, name) = if let Some(te::MessageFwdHeader::Header(f)) = &h.reply_from {
            (
                f.from_id.clone().map(|v| id(v.into())).unwrap_or_default(),
                f.from_name
                    .clone()
                    .or_else(|| f.post_author.clone())
                    .unwrap_or_default(),
            )
        } else {
            (0, String::new())
        };
        ReplyOrigin::Other {
            chat: if h.reply_to_peer_id.is_some() {
                chat
            } else {
                0
            },
            id: target,
            author,
            name,
        }
    } else {
        ReplyOrigin::Here
    };
    result.reply = if matches!(origin, ReplyOrigin::Here) {
        target
    } else {
        None
    };
    result.thread = h.reply_to_top_id.or(result.reply);
    result.non_topic_reply = !h.forum_topic;
    let quote = h
        .quote_text
        .as_ref()
        .filter(|v| !v.is_empty() && origin != ReplyOrigin::Unavailable)
        .map(|text| {
            let hidden = h
                .quote_entities
                .as_ref()
                .is_some_and(|v| v.iter().any(|e| matches!(e, te::MessageEntity::Spoiler(_))));
            std::sync::Arc::new(Quotation {
                text: if hidden {
                    "Скрытое содержимое".into()
                } else {
                    text.clone()
                },
                offset: h.quote_offset.unwrap_or_default(),
            })
        });
    if quote.is_some() || origin != ReplyOrigin::Here {
        result.meta.reply_extra = Some(std::sync::Arc::new(ReplyExtra { origin, quote }));
    } else if result.meta.reply_extra.is_some() {
        result.meta.reply_extra = None;
        result.meta.compact();
    }
}
fn audio_name(performer: Option<&str>, title: Option<&str>, filename: &str) -> String {
    let name = title
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .unwrap_or(filename.trim());
    match performer.map(str::trim).filter(|v| !v.is_empty()) {
        Some(artist) if !name.is_empty() && artist != name => format!("{artist} — {name}"),
        Some(artist) => artist.to_owned(),
        None => name.to_owned(),
    }
}
pub(super) fn media(m: Option<TgMedia>) -> Media {
    use MediaKind as K;
    let mut out = Media::default();
    let Some(m) = m else { return out };
    out.size = m.size().unwrap_or_default();
    out.kind = match m {
        TgMedia::Photo(p) => {
            out.spoiler = p.is_spoiler();
            out.expiring = p.ttl_seconds().is_some();
            if let Some(te::Photo::Photo(photo)) = &p.raw.photo {
                out.object_id = photo.id;
                out.resolution = photo_size(photo);
            }
            K::Photo
        }
        TgMedia::Document(d) => {
            let mime = d.mime_type().unwrap_or_default();
            out.title = d.name().or(d.audio_title()).unwrap_or_default().to_owned();
            out.spoiler = d.is_spoiler();
            out.resolution = d.resolution().map(dimensions).unwrap_or_default();
            out.expiring = d.raw.ttl_seconds.is_some();
            out.seconds = d.duration().map(|d| d.round() as u32);
            let mut voice = d.raw.voice;
            let mut round = d.raw.round;
            if let Some(te::Document::Document(doc)) = &d.raw.document {
                out.object_id = doc.id;
                round |= doc
                    .attributes
                    .iter()
                    .any(|attr| matches!(attr,te::DocumentAttribute::Video(v) if v.round_message));
                let attr = doc.attributes.iter().find_map(|attr| match attr {
                    te::DocumentAttribute::Audio(a) => Some(a),
                    _ => None,
                });
                if let Some(a) = attr {
                    voice |= a.voice;
                    out.waveform = a.waveform.clone().map(Into::into);
                }
                if voice || attr.is_some() || mime.starts_with("audio/") {
                    let name = if voice {
                        String::new()
                    } else {
                        audio_name(
                            attr.and_then(|a| a.performer.as_deref()),
                            attr.and_then(|a| a.title.as_deref()),
                            &out.title,
                        )
                    };
                    out.audio = Some(
                        AudioInfo {
                            document: doc.id,
                            name,
                        }
                        .into(),
                    );
                }
            }
            if voice {
                K::Voice
            } else if round {
                out.title.clear();
                K::Round
            } else if d.is_animated() || mime == "image/gif" {
                K::Animation
            } else if mime.starts_with("video/") {
                K::Video
            } else if out.audio.is_some() || mime.starts_with("audio/") {
                K::Music
            } else {
                K::File
            }
        }
        TgMedia::Sticker(s) => {
            out.title = format!("{} Стикер", s.emoji());
            out.spoiler = s.document.is_spoiler();
            out.expiring = s.document.raw.ttl_seconds.is_some();
            if let Some(te::Document::Document(doc)) = &s.document.raw.document {
                out.object_id = doc.id;
                out.animated_sticker = matches!(
                    doc.mime_type.as_str(),
                    "application/x-tgsticker" | "video/webm"
                );
            }
            K::Sticker
        }
        TgMedia::Contact(c) => {
            out.title = format!("{} {}", c.first_name(), c.last_name());
            K::Contact
        }
        TgMedia::Poll(p) => {
            let te::TextWithEntities::Entities(t) = p.question();
            out.title = t.text.clone();
            K::Poll
        }
        TgMedia::Geo(_) | TgMedia::GeoLive(_) => K::Location,
        TgMedia::Venue(v) => {
            out.title = v.title().to_owned();
            K::Location
        }
        TgMedia::WebPage(w) => return web::from_message(&w.raw),
        TgMedia::Dice(d) => {
            out.title = format!("{} {}", d.emoji(), d.value());
            K::Other
        }
        _ => K::Other,
    };
    out
}

/// Telegram offsets count UTF-16 code units. Convert all boundaries once and
/// discard spans that end inside a surrogate pair or outside the message.
pub fn entities(text: &str, raw: &[te::MessageEntity]) -> Vec<Entity> {
    if raw.is_empty() {
        return Vec::new();
    }
    let mut bytes = Vec::with_capacity(text.len() + 1);
    for (offset, c) in text.char_indices() {
        bytes.push(offset);
        if c.len_utf16() == 2 {
            bytes.push(usize::MAX);
        }
    }
    bytes.push(text.len());
    use EntityType as T;
    use te::MessageEntity as E;
    raw.iter()
        .take(512)
        .filter_map(|span| {
            let (at, len, mut kind) = match span {
                E::Bold(a) => (a.offset, a.length, T::Bold),
                E::Italic(a) => (a.offset, a.length, T::Italic),
                E::Underline(a) => (a.offset, a.length, T::Underline),
                E::Strike(a) => (a.offset, a.length, T::Strike),
                E::Code(a) => (a.offset, a.length, T::Code),
                E::Pre(a) => (a.offset, a.length, T::Pre(a.language.clone())),
                E::CustomEmoji(a) => (a.offset, a.length, T::CustomEmoji(a.document_id)),
                E::Spoiler(a) => (a.offset, a.length, T::Spoiler),
                E::Blockquote(a) => (
                    a.offset,
                    a.length,
                    if a.collapsed {
                        T::CollapsedQuote
                    } else {
                        T::Quote
                    },
                ),
                E::Url(a) => (a.offset, a.length, T::AutoLink(String::new())),
                E::TextUrl(a) => (a.offset, a.length, T::Link(a.url.clone())),
                E::MentionName(a) if a.user_id > 0 => (a.offset, a.length, T::Mention(a.user_id)),
                E::Mention(a) => (a.offset, a.length, T::AutoLink(String::new())),
                _ => return None,
            };
            let start = *bytes.get(usize::try_from(at).ok()?)?;
            let end = *bytes.get(usize::try_from(at.checked_add(len)?).ok()?)?;
            if start >= end {
                return None;
            }
            let s = text.get(start..end)?;
            if let T::AutoLink(url) = &mut kind
                && url.is_empty()
            {
                *url = if let Some(name) = s.strip_prefix('@') {
                    format!("https://t.me/{name}")
                } else if !s.contains("://") {
                    format!("https://{s}")
                } else {
                    s.to_owned()
                };
            }
            Some(Entity { start, end, kind })
        })
        .collect()
}

pub fn cloud_text(d: te::DraftMessage) -> CloudText {
    let te::DraftMessage::Message(d) = d else {
        return CloudText::default();
    };
    let advanced = d.invert_media
        || d.reply_to.is_some()
        || d.media.is_some()
        || d.suggested_post.is_some()
        || d.rich_message.is_some()
        || d.entities.is_some_and(|v| !v.is_empty());
    if advanced {
        return CloudText {
            advanced: true,
            ..Default::default()
        };
    }
    if d.message.is_empty() {
        return CloudText::default();
    }
    CloudText {
        effect: d.effect.and_then(EffectId::new),
        text: d.message,
        no_preview: d.no_webpage,
        advanced: false,
    }
}

pub fn story_mark(v: &te::StoryItem) -> Option<super::StoryMark> {
    let (id, date, expire_date, close) = match v {
        te::StoryItem::Item(v) => (v.id, v.date, v.expire_date, v.close_friends),
        te::StoryItem::Skipped(v) => (v.id, v.date, v.expire_date, v.close_friends),
        te::StoryItem::Deleted(_) => return None,
    };
    (id > 0 && expire_date > date).then_some(super::StoryMark {
        id,
        started: date.into(),
        until: expire_date.into(),
        close,
    })
}
pub fn story_reaction(v: &te::Reaction) -> Option<String> {
    match v {
        te::Reaction::Emoji(e) => Some(e.emoticon.clone()),
        te::Reaction::CustomEmoji(_) => Some("✦".into()),
        _ => None,
    }
}

/// Lightweight search and dialog rows. Full chat actions always load the
/// original message in its own history before displaying it.
pub(super) fn brief(
    raw: te::Message,
    me: ChatId,
    peers: &std::collections::HashMap<ChatId, Chat>,
) -> Option<Message> {
    let m = match raw {
        te::Message::Message(m) => m,
        te::Message::Service(m) => {
            let chat = id(m.peer_id.into());
            let sender = m.from_id.map(|p| id(p.into())).unwrap_or(chat);
            let author = peers
                .get(&sender)
                .map(|p| p.title.clone())
                .unwrap_or_default();
            return Some(Message {
                chat,
                id: m.id,
                sender,
                author: author.into(),
                text: action_text(&m.action, m.out),
                service: true,
                time: i64::from(m.date),
                outgoing: m.out,
                expires: m.ttl_period.map(|ttl| i64::from(m.date) + i64::from(ttl)),
                ..Default::default()
            });
        }
        te::Message::Empty(_) => return None,
    };
    let chat = id(m.peer_id.into());
    let sender = m
        .from_id
        .map(|p| id(p.into()))
        .unwrap_or(if m.out && !m.post { me } else { chat });
    let author = peers
        .get(&sender)
        .map(|p| p.title.clone())
        .or(m.post_author)
        .unwrap_or_default();
    let mut media = media(m.media.and_then(TgMedia::from_raw));
    media.caption_above = m.invert_media
        && matches!(
            media.kind,
            MediaKind::Photo | MediaKind::Video | MediaKind::Animation
        );
    if let Some(page) = media.web.as_mut() {
        page.above = m.invert_media;
    }
    if media.expiring {
        media.title = "Временное вложение".into();
        media.thumb = None;
    }
    let entities = entities(&m.message, m.entities.as_deref().unwrap_or_default());
    let tags = matches!(m.reactions.as_ref(),Some(te::MessageReactions::Reactions(v)) if v.reactions_as_tags);
    let reactions = if tags {
        m.reactions.as_ref().map(reaction_list).unwrap_or_default()
    } else {
        Vec::new()
    };
    let forward = if m.fwd_from.is_some() {
        "Пересланное сообщение"
    } else {
        ""
    };
    Some(Message {
        forward: forward.into(),
        reactions: reactions.into(),
        reactions_as_tags: tags,
        chat,
        id: m.id,
        sender,
        author: author.into(),
        media: media.into(),
        entities: entities.into(),
        pinned: m.pinned,
        text: m.message,
        time: i64::from(m.date),
        outgoing: m.out,
        protected: m.noforwards,
        edit_time: m.edit_date.map(i64::from),
        expires: m.ttl_period.map(|ttl| i64::from(m.date) + i64::from(ttl)),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn telegram_text_and_local_reply_do_not_allocate_empty_fields() {
        use grammers_client::tl::{Deserializable, Serializable, types as tt};
        let peer: te::Peer = tt::PeerUser { user_id: 31 }.into();
        let mut bytes = vec![0; 8];
        bytes.extend(42i32.to_le_bytes());
        bytes.extend(peer.to_bytes());
        bytes.extend(550i32.to_le_bytes());
        bytes.extend("тест".to_owned().to_bytes());
        let mut raw = tt::Message::from_bytes(&bytes).unwrap();
        raw.ttl_period = Some(200);
        let mut result = Message {
            time: 550,
            ..Default::default()
        };
        details(&mut result, &raw);
        assert!(!result.meta.has_storage());
        assert_eq!(result.expires, Some(750));
        raw.reply_to = Some(
            tt::MessageReplyHeader {
                reply_to_scheduled: false,
                forum_topic: false,
                quote: false,
                reply_to_ephemeral: false,
                reply_to_msg_id: Some(23),
                reply_to_peer_id: None,
                reply_from: None,
                reply_media: None,
                reply_to_top_id: None,
                quote_text: None,
                quote_entities: None,
                quote_offset: None,
                todo_item_id: None,
                poll_option: None,
                quote_rich: None,
            }
            .into(),
        );
        details(&mut result, &raw);
        assert_eq!(result.reply, Some(23));
        assert!(!result.meta.has_storage());
        raw.via_bot_id = Some(76);
        raw.grouped_id = Some(-17);
        details(&mut result, &raw);
        assert!(result.meta.has_storage());
        assert_eq!(
            (result.meta.album, result.meta.via_bot),
            (Some(-17), Some(76))
        );
    }
    #[test]
    fn round_messages_are_identified_from_either_telegram_flag() {
        use grammers_client::tl::types as tt;
        for (top, attribute) in [(true, false), (false, true), (true, true), (false, false)] {
            let document = tt::Document {
                id: 45,
                access_hash: 0,
                file_reference: vec![],
                date: 0,
                mime_type: "video/mp4".into(),
                size: 2201,
                dc_id: 1,
                thumbs: None,
                video_thumbs: None,
                attributes: vec![
                    tt::DocumentAttributeFilename {
                        file_name: "take.mp4".into(),
                    }
                    .into(),
                    tt::DocumentAttributeVideo {
                        round_message: attribute,
                        supports_streaming: true,
                        nosound: false,
                        duration: 2.8,
                        w: 512,
                        h: 512,
                        preload_prefix_size: None,
                        video_start_ts: None,
                        video_codec: Some("h264".into()),
                    }
                    .into(),
                ],
            };
            let raw = tt::MessageMediaDocument {
                nopremium: false,
                spoiler: false,
                video: true,
                round: top,
                voice: false,
                document: Some(document.into()),
                alt_documents: None,
                video_cover: None,
                video_timestamp: None,
                ttl_seconds: None,
            };
            let m = media(TgMedia::from_raw(raw.into()));
            assert!(m.is_file());
            assert_eq!(m.seconds, Some(3));
            if top || attribute {
                assert_eq!(m.kind, MediaKind::Round);
                assert_eq!(m.label(), "Видеосообщение");
                assert_eq!(Limit::for_media(&m.kind), Limit::Round);
            } else {
                assert_eq!(m.kind, MediaKind::Video);
                assert_eq!(Limit::for_media(&m.kind), Limit::Videos);
            }
        }
    }
    #[test]
    fn music_metadata_uses_nonblank_tags_and_preserves_the_filename_as_a_fallback() {
        assert_eq!(
            audio_name(Some(" Duo "), Some("First "), "a.mp3"),
            "Duo — First"
        );
        assert_eq!(audio_name(None, Some("  "), "a.mp3"), "a.mp3");
        assert_eq!(audio_name(Some("Duo"), None, ""), "Duo");
        assert_eq!(audio_name(Some("Duo"), Some("Duo"), ""), "Duo");
    }
    #[test]
    fn external_reply_id_is_never_used_as_local_parent_or_thread() {
        use grammers_client::tl::types as tt;
        let mut h = tt::MessageReplyHeader {
            reply_to_scheduled: false,
            forum_topic: false,
            quote: true,
            reply_to_ephemeral: false,
            reply_to_msg_id: Some(17),
            reply_to_peer_id: Some(tt::PeerChannel { channel_id: 123 }.into()),
            reply_from: None,
            reply_media: None,
            reply_to_top_id: None,
            quote_text: Some("текст".into()),
            quote_entities: None,
            quote_offset: Some(4),
            todo_item_id: None,
            poll_option: None,
            quote_rich: None,
        };
        let mut m = Message {
            chat: 101,
            reply: Some(17),
            ..Default::default()
        };
        reply_details(&mut m, &h);
        assert_eq!((m.reply, m.thread), (None, None));
        let meta = m.meta.reply_extra.as_ref().unwrap();
        assert!(matches!(
            meta.origin,
            ReplyOrigin::Other {
                chat: -1_000_000_000_123,
                id: Some(17),
                ..
            }
        ));
        assert_eq!(meta.quote.as_ref().unwrap().offset, 4);
        h.reply_to_peer_id = None;
        h.quote_entities = Some(vec![
            tt::MessageEntitySpoiler {
                offset: 0,
                length: 5,
            }
            .into(),
        ]);
        reply_details(&mut m, &h);
        assert_eq!((m.reply, m.thread), (Some(17), Some(17)));
        assert_eq!(
            m.meta
                .reply_extra
                .as_ref()
                .unwrap()
                .quote
                .as_ref()
                .unwrap()
                .text,
            "Скрытое содержимое"
        );
        h.reply_to_ephemeral = true;
        reply_details(&mut m, &h);
        assert!(m.reply.is_none());
        assert!(m.meta.reply_extra.as_ref().unwrap().quote.is_none());
    }
    #[test]
    fn utf16_offsets_and_invalid_surrogates() {
        use grammers_client::tl::types::MessageEntityBold;
        let text = "🍋 Привет";
        let e = entities(
            text,
            &[
                MessageEntityBold {
                    offset: 3,
                    length: 6,
                }
                .into(),
                MessageEntityBold {
                    offset: 0,
                    length: 1,
                }
                .into(),
                MessageEntityBold {
                    offset: i32::MAX,
                    length: 2,
                }
                .into(),
            ],
        );
        assert_eq!(e.len(), 1);
        assert_eq!(&text[e[0].start..e[0].end], "Привет");
    }
}
