use super::*;
use std::collections::HashMap;

const PAGE: i32 = 100;

pub(super) fn participant_id(peer: &te::Peer) -> Option<ChatId> {
    match peer {
        te::Peer::User(p) => Some(p.user_id),
        te::Peer::Channel(p) => PeerId::channel(p.channel_id).map(convert::id),
        te::Peer::Chat(p) => Some(-p.chat_id),
    }
}

pub(super) fn channel_member(raw: &te::ChannelParticipant) -> Option<(ChatId, Member)> {
    use te::ChannelParticipant::*;
    let mut m = Member::default();
    let (id, rank) = match raw {
        Creator(v) => {
            m.role = Rank::Owner;
            (v.user_id, &v.rank)
        }
        Admin(v) => {
            m.role = Rank::Admin;
            m.since = v.date;
            m.editable = v.can_edit;
            (v.user_id, &v.rank)
        }
        Participant(v) => {
            m.since = v.date;
            (v.user_id, &v.rank)
        }
        ParticipantSelf(v) => {
            m.since = v.date;
            (v.user_id, &v.rank)
        }
        Banned(v) => {
            let te::ChatBannedRights::Rights(r) = &v.banned_rights;
            m.role = if r.view_messages {
                Rank::Removed
            } else {
                Rank::Restricted
            };
            m.until = r.until_date;
            (participant_id(&v.peer)?, &v.rank)
        }
        Left(_) => return None,
    };
    m.title = rank.clone().unwrap_or_default();
    Some((id, m))
}
pub(super) fn basic_member(raw: te::ChatParticipant) -> (ChatId, Member) {
    use te::ChatParticipant::*;
    let (id, role, title, since) = match raw {
        Participant(v) => (v.user_id, Rank::Member, v.rank, v.date),
        Creator(v) => (v.user_id, Rank::Owner, v.rank, 0),
        Admin(v) => (v.user_id, Rank::Admin, v.rank, v.date),
    };
    (
        id,
        Member {
            role,
            title: title.unwrap_or_default(),
            since,
            ..Default::default()
        },
    )
}

fn map_people(
    list: impl Iterator<Item = (ChatId, Member)>,
    mut people: HashMap<ChatId, Chat>,
) -> Vec<Member> {
    list.filter_map(|(id, mut item)| {
        item.person = people.remove(&id)?;
        Some(item)
    })
    .collect()
}

fn filter(q: &MemberQuery) -> te::ChannelParticipantsFilter {
    use te::ChannelParticipantsFilter::*;
    let search = q.search.trim().trim_start_matches('@').to_owned();
    match q.group {
        MemberGroup::All if search.is_empty() => ChannelParticipantsRecent,
        MemberGroup::All => tt::ChannelParticipantsSearch { q: search }.into(),
        MemberGroup::Admins => ChannelParticipantsAdmins,
        MemberGroup::Bots => ChannelParticipantsBots,
        MemberGroup::Restricted => tt::ChannelParticipantsBanned { q: search }.into(),
        MemberGroup::Removed => tt::ChannelParticipantsKicked { q: search }.into(),
    }
}

impl Service {
    pub(super) async fn member_page(&self, q: MemberQuery) -> Result<Reply> {
        ensure!(
            q.offset >= 0 && q.search.chars().count() <= 96,
            "Проверьте запрос участников"
        );
        let peer = self.peer(q.chat).await?;
        let page = match peer.id.kind() {
            PeerKind::Chat => {
                ensure!(q.offset == 0, "Неверная страница группы");
                let te::messages::ChatFull::Full(group) = self
                    .client
                    .invoke(&tf::messages::GetFullChat {
                        chat_id: peer.id.bare_id().context("Нет ID группы")?,
                    })
                    .await?;
                let te::ChatFull::Full(chat) = group.full_chat else {
                    bail!("Группа изменилась")
                };
                let te::ChatParticipants::Participants(rows) = chat.participants else {
                    bail!("Список участников скрыт");
                };
                let peers = self.peers_from(group.users, group.chats).await?;
                let mut items = map_people(rows.participants.into_iter().map(basic_member), peers);
                items.retain(|m| q.group.accepts(m));
                MemberPage {
                    count: items.len(),
                    items,
                    next: None,
                }
            }
            PeerKind::Channel => {
                let res = self
                    .client
                    .invoke(&tf::channels::GetParticipants {
                        channel: peer.into(),
                        filter: filter(&q),
                        offset: q.offset,
                        limit: PAGE,
                        hash: 0,
                    })
                    .await?;
                let te::channels::ChannelParticipants::Participants(page) = res else {
                    bail!("Повторите загрузку участников")
                };
                let n = i32::try_from(page.participants.len())?;
                let peers = self.peers_from(page.users, page.chats).await?;
                let items = map_people(page.participants.iter().filter_map(channel_member), peers);
                // Offsets refer to the raw API list, before partial entities
                // or duplicates are discarded by this client.
                let end = q.offset.saturating_add(n);
                let more = n > 0 && end > q.offset && end < page.count;
                MemberPage {
                    items,
                    next: more.then_some(end),
                    count: page.count.max(0) as usize,
                }
            }
            PeerKind::User => bail!("Выберите группу или канал"),
        };
        Ok(Reply::Roster(page))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roster_filters_and_roles_are_not_inferred_from_extra_user_objects() {
        use te::ChannelParticipantsFilter as F;
        let mut q = MemberQuery {
            chat: -8,
            search: " @al ".into(),
            group: MemberGroup::All,
            offset: 100,
        };
        assert!(matches!(filter(&q), F::ChannelParticipantsSearch(v) if v.q=="al"));
        q.group = MemberGroup::Restricted;
        assert!(matches!(filter(&q), F::ChannelParticipantsBanned(_)));
        q.group = MemberGroup::Removed;
        assert!(matches!(filter(&q), F::ChannelParticipantsKicked(_)));
        let raw = tt::ChannelParticipant {
            user_id: 21,
            date: 30,
            subscription_until_date: None,
            rank: Some("Куратор".into()),
        }
        .into();
        let roles = [raw];
        let peers = [21, 42].map(|id| {
            (
                id,
                Chat {
                    id,
                    ..Default::default()
                },
            )
        });
        let list = map_people(
            roles.iter().filter_map(channel_member),
            HashMap::from(peers),
        );
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].role, Rank::Member);
        assert_eq!(list[0].title, "Куратор");
        assert_eq!(list[0].since, 30);
    }
}
