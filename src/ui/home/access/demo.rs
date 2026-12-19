use super::*;

pub(super) struct Examples {
    links: Vec<AccessLink>,
    people: Vec<Applicant>,
    accepted: Vec<Applicant>,
}
impl Examples {
    fn new(chats: &HashMap<ChatId, Chat>) -> Self {
        let now = chrono::Utc::now().timestamp() as i32;
        let links = [
            "Основная ссылка",
            "Для участников встречи",
            "На выходные",
            "Тестовая группа",
        ]
        .into_iter()
        .enumerate()
        .map(|(i, title)| AccessLink {
            link: format!("https://example.invalid/invite/demo-{i}"),
            title: title.to_owned(),
            created: now - (i as i32 + 1) * 3600,
            until: (i > 0).then_some(now + 86400),
            limit: (i == 2).then_some(10),
            used: if i == 0 { 12 } else { 2 },
            pending: if i == 1 { 3 } else { 0 },
            approval: i == 1,
            main: i == 0,
            paid: false,
            revoked: i == 3,
        })
        .collect();
        let people = [
            (102, "Работаю в студии иллюстрации"),
            (105, "Участница встречи в субботу"),
            (107, "Дизайнер интерфейсов"),
        ]
        .into_iter()
        .enumerate()
        .filter_map(|(i, (id, about))| {
            Some(Applicant {
                user: chats.get(&id)?.clone(),
                date: now - 55 - i as i32 * 2220,
                about: about.into(),
                approved_by: None,
                requested: true,
            })
        })
        .collect();
        let accepted = [103, 106]
            .into_iter()
            .filter_map(|id| {
                Some(Applicant {
                    user: chats.get(&id)?.clone(),
                    date: now - 3700,
                    about: String::new(),
                    approved_by: Some("Артём Левин".into()),
                    requested: false,
                })
            })
            .collect();
        Self {
            links,
            people,
            accepted,
        }
    }
}

impl Desk {
    fn example_access(&mut self, chat: ChatId) -> &mut Examples {
        self.access
            .demos
            .entry(chat)
            .or_insert_with(|| Examples::new(&self.chats))
    }
    pub(in crate::ui::home) fn demo_link(
        &mut self,
        chat: ChatId,
        approval: bool,
        hours: i32,
        title: &str,
        limit: Option<i32>,
    ) -> Result<Reply, String> {
        let now = chrono::Utc::now().timestamp() as i32;
        let link = format!(
            "https://example.invalid/invite/created-{}",
            self.next_ticket
        );
        self.example_access(chat).links.push(AccessLink {
            link: link.clone(),
            title: title.to_owned(),
            created: now,
            until: Some(now + hours * 3600),
            limit,
            used: 0,
            pending: 0,
            main: false,
            approval,
            paid: false,
            revoked: false,
        });
        Ok(Reply::InviteLink(link))
    }
    pub(in crate::ui::home) fn demo_access(
        &mut self,
        chat: ChatId,
        op: &AccessOp,
    ) -> Result<Reply, String> {
        let data = self.example_access(chat);
        let page = match op {
            AccessOp::Applicants { query, pending, .. } => {
                let list = if *pending {
                    &data.people
                } else {
                    &data.accepted
                };
                let items: Vec<_> = list
                    .iter()
                    .filter(|v| v.user.title.to_lowercase().contains(&query.to_lowercase()))
                    .cloned()
                    .collect();
                AccessPage::People {
                    count: items.len() as i32,
                    items,
                    next: None,
                }
            }
            AccessOp::Links { revoked, .. } => {
                let items: Vec<_> = data
                    .links
                    .iter()
                    .filter(|v| v.revoked == *revoked)
                    .cloned()
                    .collect();
                AccessPage::Links {
                    count: items.len() as i32,
                    items,
                    next: None,
                }
            }
            AccessOp::Decide { user, approved } => {
                let i = data
                    .people
                    .iter()
                    .position(|v| v.user.id == *user)
                    .ok_or("Заявка уже рассмотрена")?;
                let mut item = data.people.remove(i);
                if *approved {
                    item.requested = false;
                    item.approved_by = Some("Вы".into());
                    data.accepted.push(item);
                }
                if let Some(link) = data.links.get_mut(1) {
                    link.pending = data.people.len() as i32;
                    link.used = data.accepted.len() as i32;
                }
                return Ok(Reply::Done);
            }
            AccessOp::Revoke(target) => {
                let row = data
                    .links
                    .iter_mut()
                    .find(|v| v.link == target.link)
                    .ok_or("Ссылка не найдена")?;
                row.revoked = true;
                return Ok(Reply::Done);
            }
        };
        Ok(Reply::Access(page))
    }
}
