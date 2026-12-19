use super::*;
use std::collections::HashSet;
const COUNT: i32 = 60;

fn request(q: CallQuery, peer: te::InputPeer) -> tf::messages::Search {
    tf::messages::Search {
        peer,
        q: String::new(),
        from_id: None,
        saved_peer_id: None,
        saved_reaction: None,
        top_msg_id: None,
        filter: tt::InputMessagesFilterPhoneCalls { missed: q.missed }.into(),
        min_date: 0,
        max_date: 0,
        offset_id: q.before,
        add_offset: 0,
        limit: COUNT,
        max_id: 0,
        min_id: 0,
        hash: 0,
    }
}
fn rows(q: CallQuery, messages: Vec<te::Message>, me: ChatId, now: i64, sliced: bool) -> CallPage {
    let mut page = CallPage::default();
    let mut seen = HashSet::new();
    let mut lowest = 0;
    for m in messages {
        let id = match &m {
            te::Message::Service(v) => v.id,
            te::Message::Message(v) => v.id,
            te::Message::Empty(v) => v.id,
        };
        if id <= 0 || (q.before > 0 && id >= q.before) {
            continue;
        }
        if lowest == 0 || id < lowest {
            lowest = id
        }
        let te::Message::Service(s) = m else { continue };
        let te::MessageAction::PhoneCall(call) = s.action else {
            continue;
        };
        let mut chat = convert::id(s.peer_id.into());
        if chat == me && !s.out {
            chat = s.from_id.map_or(0, |p| convert::id(p.into()))
        }
        if chat == me || chat <= 0 {
            continue;
        }
        let time = i64::from(s.date);
        let entry = CallEntry {
            chat,
            id,
            time,
            expires: s.ttl_period.map(|n| time + i64::from(n)),
            call: convert::call(&call, s.out),
        };
        if q.accepts(entry, now) && seen.insert((chat, id)) {
            page.records.push(entry)
        }
    }
    if sliced {
        page.next = lowest
    }
    page
}
impl Service {
    pub(super) async fn calls(&self, q: CallQuery) -> Result<Reply> {
        let me = convert::id(self.me.id);
        ensure!(q.before >= 0, "Некорректное смещение");
        let p = if let Some(peer) = q.peer {
            ensure!(peer > 0 && peer != me, "Звонки доступны в личных чатах");
            self.peer(peer).await?.into()
        } else {
            te::InputPeer::Empty
        };
        let data = self.client.invoke(&request(q, p)).await?;
        let (items, users, more) = match data {
            te::messages::Messages::Messages(p) => (p.messages, p.users, false),
            te::messages::Messages::Slice(p) => {
                let more = p.inexact
                    || p.messages.len() < (p.count.max(0) as usize)
                    || p.messages.len() >= COUNT as usize;
                (p.messages, p.users, more)
            }
            _ => bail!("Telegram не вернул историю звонков"),
        };
        let mut page = rows(q, items, me, chrono::Utc::now().timestamp(), more);
        let used: HashSet<_> = page.records.iter().map(|r| r.chat).collect();
        page.peers = self
            .peers_from(users, vec![])
            .await?
            .into_iter()
            .filter(|(n, peer)| used.contains(n) && peer.kind == Kind::User)
            .collect();
        Ok(Reply::Calls(Box::new(page)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn service(id: i32, out: bool, peer: ChatId) -> te::Message {
        tt::MessageService {
            out,
            mentioned: false,
            media_unread: false,
            reactions_are_possible: false,
            silent: false,
            post: false,
            legacy: false,
            id,
            from_id: Some(
                tt::PeerUser {
                    user_id: if out { 1 } else { 51 },
                }
                .into(),
            ),
            peer_id: tt::PeerUser { user_id: peer }.into(),
            saved_peer_id: None,
            reply_to: None,
            date: 1090,
            action: tt::MessageActionPhoneCall {
                video: true,
                call_id: 38,
                reason: Some(te::PhoneCallDiscardReason::Missed),
                duration: None,
            }
            .into(),
            reactions: None,
            ttl_period: Some(10),
        }
        .into()
    }
    #[test]
    fn phone_call_search_limits_peers_and_advances_over_filtered_expired_and_repeated_rows() {
        let q = CallQuery {
            peer: Some(51),
            missed: true,
            before: 101,
        };
        let response = vec![
            service(102, false, 51),
            service(100, false, 1),
            service(100, false, 51),
            service(98, true, 51),
            service(96, false, 52),
        ];
        let page = rows(q, response.clone(), 1, 1099, true);
        assert_eq!(page.records.len(), 1);
        assert_eq!(page.records[0].chat, 51);
        assert_eq!(page.records[0].id, 100);
        assert_eq!(page.next, 96);
        let page = rows(q, response, 1, 1100, true);
        assert!(page.records.is_empty());
        assert_eq!(page.next, 96);
        assert_eq!(
            rows(q, vec![service(101, false, 51)], 1, 1090, true).next,
            0
        );
    }
    #[test]
    fn global_journal_has_no_text_query_and_excludes_channels() {
        let req = request(
            CallQuery {
                missed: true,
                before: 82,
                ..Default::default()
            },
            te::InputPeer::Empty,
        );
        assert!(matches!(req.peer, te::InputPeer::Empty));
        assert!(
            matches!(req.filter,te::MessagesFilter::InputMessagesFilterPhoneCalls(v) if v.missed)
        );
        assert!(req.q.is_empty());
        assert_eq!(req.offset_id, 82);
    }
}
