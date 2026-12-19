use super::*;
use crate::telegram::{Event, Topic, TopicNotice};
use grammers_client::tl::types as tt;

pub(super) fn service_thread(m: &tt::MessageService) -> Option<MsgId> {
    if matches!(m.action, te::MessageAction::TopicCreate(_)) {
        return Some(m.id);
    }
    if let Some(te::MessageReplyHeader::Header(h)) = &m.reply_to
        && h.forum_topic
    {
        return h.reply_to_top_id.or(h.reply_to_msg_id).filter(|&v| v > 0);
    }
    matches!(m.action, te::MessageAction::TopicEdit(_)).then_some(1)
}

pub(in crate::telegram) fn service_notice(m: &te::Message) -> Option<Event> {
    let te::Message::Service(s) = m else {
        return None;
    };
    let top = service_thread(s)?;
    let update = match &s.action {
        te::MessageAction::TopicCreate(a) if top > 1 => TopicNotice::Created(Topic {
            id: top,
            title: a.title.clone(),
            color: a.icon_color as u32,
            emoji: a.icon_emoji_id,
            last: top,
            date: s.date,
            ..Default::default()
        }),
        te::MessageAction::TopicEdit(a) => TopicNotice::Edited {
            top,
            title: a.title.clone(),
            emoji: a.icon_emoji_id,
            closed: a.closed,
            hidden: a.hidden,
        },
        _ => return None,
    };
    Some(Event::Topic(id(s.peer_id.clone().into()), update))
}
