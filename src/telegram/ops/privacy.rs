use super::*;
use std::collections::HashMap;

fn key(k: PrivacyKey) -> te::InputPrivacyKey {
    use te::InputPrivacyKey as Input;
    match k {
        PrivacyKey::Phone => Input::PhoneNumber,
        PrivacyKey::Lookup => Input::AddedByPhone,
        PrivacyKey::LastSeen => Input::StatusTimestamp,
        PrivacyKey::Avatar => Input::ProfilePhoto,
        PrivacyKey::Bio => Input::About,
        PrivacyKey::Forward => Input::Forwards,
        PrivacyKey::Calls => Input::PhoneCall,
        PrivacyKey::DirectCall => Input::PhoneP2P,
        PrivacyKey::Invite => Input::ChatInvite,
        PrivacyKey::Voice => Input::VoiceMessages,
        PrivacyKey::Birthday => Input::Birthday,
        PrivacyKey::Music => Input::SavedMusic,
    }
}

fn policy(rules: Vec<te::PrivacyRule>) -> Policy {
    use te::PrivacyRule::*;
    let mut p = Policy::default();
    let mut base = None;
    for rule in rules {
        let next = match rule {
            PrivacyValueAllowAll => Some(Audience::All),
            PrivacyValueAllowContacts => Some(Audience::Contacts),
            PrivacyValueDisallowAll => Some(Audience::Nobody),
            PrivacyValueAllowUsers(v) => {
                p.always.extend(v.users.into_iter().map(Subject::User));
                None
            }
            PrivacyValueDisallowUsers(v) => {
                p.never.extend(v.users.into_iter().map(Subject::User));
                None
            }
            PrivacyValueAllowChatParticipants(v) => {
                p.always.extend(v.chats.into_iter().map(Subject::Group));
                None
            }
            PrivacyValueDisallowChatParticipants(v) => {
                p.never.extend(v.chats.into_iter().map(Subject::Group));
                None
            }
            other => {
                p.special.push(match other {
                    PrivacyValueDisallowContacts => "Запрет для контактов",
                    PrivacyValueAllowCloseFriends => "Доступ для близких друзей",
                    PrivacyValueAllowPremium => "Доступ для Premium",
                    PrivacyValueAllowBots => "Доступ для ботов",
                    PrivacyValueDisallowBots => "Запрет для ботов",
                    _ => unreachable!(),
                });
                None
            }
        };
        if let Some(v) = next {
            if base.is_some() && !(base == Some(Audience::Contacts) && v == Audience::Nobody) {
                p.special.push("Комбинация нескольких правил");
            }
            if base.is_none() {
                base = Some(v);
            }
        }
    }
    if base.is_none() && p.always.is_empty() {
        p.special.push("Особое правило Telegram");
    }
    p.audience = base.unwrap_or(Audience::Nobody);
    p
}

fn encode(
    k: PrivacyKey,
    p: &Policy,
    users: &HashMap<i64, te::InputUser>,
) -> Result<Vec<te::InputPrivacyRule>> {
    use te::InputPrivacyRule as Rule;
    ensure!(
        p.editable(k),
        "Это правило требует дополнительных параметров"
    );
    let mut rules = Vec::new();
    // Specific peer exceptions precede groups and the final audience.
    for groups in [false, true] {
        for (allow, set) in [(false, &p.never), (true, &p.always)] {
            if groups {
                let chats = set
                    .iter()
                    .filter_map(|v| {
                        if let Subject::Group(n) = *v {
                            Some(n)
                        } else {
                            None
                        }
                    })
                    .collect::<Vec<_>>();
                if !chats.is_empty() {
                    rules.push(if allow {
                        tt::InputPrivacyValueAllowChatParticipants { chats }.into()
                    } else {
                        tt::InputPrivacyValueDisallowChatParticipants { chats }.into()
                    });
                }
            } else {
                let users = set
                    .iter()
                    .filter_map(|v| {
                        if let Subject::User(n) = v {
                            Some(
                                users
                                    .get(n)
                                    .cloned()
                                    .context("Данные пользователя недоступны"),
                            )
                        } else {
                            None
                        }
                    })
                    .collect::<Result<Vec<_>>>()?;
                if !users.is_empty() {
                    rules.push(if allow {
                        tt::InputPrivacyValueAllowUsers { users }.into()
                    } else {
                        tt::InputPrivacyValueDisallowUsers { users }.into()
                    });
                }
            }
        }
    }
    rules.push(match p.audience {
        Audience::All => Rule::InputPrivacyValueAllowAll,
        Audience::Contacts => Rule::InputPrivacyValueAllowContacts,
        Audience::Nobody => Rule::InputPrivacyValueDisallowAll,
    });
    Ok(rules)
}

impl Service {
    async fn ruleset(
        &self,
        te::account::PrivacyRules::Rules(v): te::account::PrivacyRules,
    ) -> Result<Ruleset> {
        let peers = self.peers_from(v.users, v.chats).await?;
        Ok(Ruleset {
            policy: policy(v.rules),
            people: peers
                .into_values()
                .filter_map(|c| Subject::from_chat(&c).map(|s| (s, c)))
                .collect(),
        })
    }
    pub(super) async fn privacy(
        &self,
        k: PrivacyKey,
        update: Option<(Policy, Policy)>,
    ) -> Result<Reply> {
        let current = self
            .ruleset(
                self.client
                    .invoke(&tf::account::GetPrivacy { key: key(k) })
                    .await?,
            )
            .await?;
        let Some((base, next)) = update else {
            return Ok(Reply::Privacy(current));
        };
        ensure!(
            base.editable(k) && next.editable(k),
            "Особые правила доступны для просмотра"
        );
        ensure!(
            current.policy == base,
            "Приватность изменилась на другом устройстве. Загрузите настройки заново"
        );
        let mut users = HashMap::new();
        for user in next.always.iter().chain(&next.never) {
            if let Subject::User(id) = *user {
                ensure!(
                    id > 0 && id != convert::id(self.me.id),
                    "Проверьте список исключений"
                );
                let peer = self.peer(id).await?;
                users.insert(id, te::InputUser::from(peer));
            }
        }
        let rules = encode(k, &next, &users)?;
        let reply = self
            .client
            .invoke(&tf::account::SetPrivacy { key: key(k), rules })
            .await?;
        Ok(Reply::Privacy(self.ruleset(reply).await?))
    }
    pub(super) async fn blocked(&self, offset: i32) -> Result<Reply> {
        ensure!(offset >= 0, "Некорректная позиция");
        let result = self
            .client
            .invoke(&tf::contacts::GetBlocked {
                my_stories_from: false,
                offset,
                limit: 64,
            })
            .await?;
        let (list, users, chats, more) = match result {
            te::contacts::Blocked::Blocked(v) => (v.blocked, v.users, v.chats, None),
            te::contacts::Blocked::Slice(v) => {
                let end = offset.saturating_add(v.blocked.len() as i32);
                (
                    v.blocked,
                    v.users,
                    v.chats,
                    (end > offset && end < v.count).then_some(end),
                )
            }
        };
        let mut peers = self.peers_from(users, chats).await?;
        let users = list
            .into_iter()
            .filter_map(|te::PeerBlocked::Blocked(b)| peers.remove(&convert::id(b.peer_id.into())))
            .collect();
        Ok(Reply::Blocked { users, more })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use te::PrivacyRule::*;
    #[test]
    fn special_rules_are_never_implicitly_replaced() {
        let p = policy(vec![PrivacyValueAllowCloseFriends, PrivacyValueDisallowAll]);
        assert!(!p.editable(PrivacyKey::Phone));
        assert!(encode(PrivacyKey::Phone, &p, &HashMap::new()).is_err());
        assert!(encode(PrivacyKey::Lookup, &Policy::default(), &HashMap::new()).is_err());
        assert!(encode(PrivacyKey::Phone, &policy(vec![]), &HashMap::new()).is_err());
    }
    #[test]
    fn simple_policy_preserves_individual_and_group_exceptions() {
        let mut p = policy(vec![
            tt::PrivacyValueAllowChatParticipants { chats: vec![9, 8] }.into(),
            tt::PrivacyValueDisallowUsers { users: vec![123] }.into(),
            PrivacyValueAllowContacts,
            PrivacyValueDisallowAll,
        ]);
        assert_eq!(p.audience, Audience::Contacts);
        assert_eq!(p.exception(Subject::User(123)), Some(false));
        assert_eq!(p.exception(Subject::Group(9)), Some(true));
        assert!(encode(PrivacyKey::Avatar, &p, &HashMap::new()).is_err());
        p.set(Subject::User(123), Some(true));
        let map = HashMap::from([(
            123,
            tt::InputUser {
                user_id: 123,
                access_hash: 0,
            }
            .into(),
        )]);
        let result = encode(PrivacyKey::Avatar, &p, &map).unwrap();
        assert_eq!(result.len(), 3);
        assert!(matches!(
            result[0],
            te::InputPrivacyRule::InputPrivacyValueAllowUsers(_)
        ));
        assert!(matches!(
            result[2],
            te::InputPrivacyRule::InputPrivacyValueAllowContacts
        ));
    }
}
