use super::*;

impl Roles {
    pub(in crate::ui::home) fn example(&self, chat: ChatId, user: ChatId) -> MemberState {
        if let Some(stored) = self.demo.get(&(chat, user)) {
            if stored.until > 0 && i64::from(stored.until) <= chrono::Utc::now().timestamp() {
                return MemberState::default();
            }
            return stored.clone();
        }
        match user {
            101 | 102 => MemberState {
                role: Rank::Admin,
                title: if user == 101 {
                    "Дизайн"
                } else {
                    "Модератор"
                }
                .into(),
                grants: Grants::default().with(&[Power::Delete, Power::Pin, Power::Invite]),
                editable: true,
                ..Default::default()
            },
            106 => MemberState {
                role: Rank::Restricted,
                denied: Restrictions::default().mute(),
                until: chrono::Utc::now().timestamp() as i32 + 3600,
                ..Default::default()
            },
            108 => MemberState {
                role: Rank::Removed,
                denied: Restrictions::default().with(&[Limit::View]),
                ..Default::default()
            },
            _ => MemberState::default(),
        }
    }
}

impl Desk {
    pub(in crate::ui::home) fn demo_moderate(&mut self, op: &Moderation) -> Result<Reply, String> {
        match op {
            Moderation::Load { chat, user } => {
                if *user == self.me || *user <= 0 {
                    return Err("Выберите другого участника".into());
                }
                let c = self.chats.get(chat).ok_or("Нет чата")?;
                let before = self.roles.example(*chat, *user);
                self.roles.demo.insert((*chat, *user), before.clone());
                Ok(Reply::MemberAccess(Box::new(MemberAccess {
                    chat: *chat,
                    user: *user,
                    modern: c.staff.modern,
                    channel: c.kind == Kind::Channel,
                    forum: c.forum,
                    owner: c.staff.owner,
                    my: Grants::default().with(Power::ALL),
                    defaults: self.example_policy(*chat).defaults,
                    before,
                })))
            }
            Moderation::Apply { expected, change } => {
                let a = expected.as_ref();
                if a.defaults != self.example_policy(a.chat).defaults
                    || self.roles.example(a.chat, a.user) != a.before
                    || self
                        .chats
                        .get(&a.chat)
                        .is_none_or(|c| !c.staff.admin || !c.staff.owner)
                {
                    return Err("Права изменились. Обновите данные".into());
                }
                let now = chrono::Utc::now().timestamp();
                a.check(change, now)?;
                use ChangeRole::*;
                let mut after = MemberState::default();
                match change {
                    Promote { grants, title } => {
                        after.role = Rank::Admin;
                        after.editable = true;
                        after.title = title.clone();
                        after.grants = *grants;
                    }
                    Restrict { denied, term } => {
                        after.role = Rank::Restricted;
                        after.denied = *denied;
                        after.until = term.end(a.before.until, now).ok_or("Срок истёк")?;
                    }
                    Remove(term) => {
                        after.role = Rank::Removed;
                        after.denied.set(Limit::View, true);
                        after.until = term.end(0, now).ok_or("Срок истёк")?;
                    }
                    Restore | Demote => {}
                }
                self.roles.demo.insert((a.chat, a.user), after);
                if a.chat == -201 {
                    let count = self
                        .demo_roster(&MemberQuery {
                            chat: a.chat,
                            group: MemberGroup::All,
                            search: String::new(),
                            offset: 0,
                        })
                        .count;
                    if let Some(c) = self.chats.get_mut(&a.chat) {
                        c.info = format!("Участники · {count}");
                    }
                }
                Ok(Reply::Done)
            }
        }
    }

    pub(in crate::ui::home) fn role_scene(&mut self, scene: &str) {
        self.select(-201);
        self.open_side(Side::Members);
        let (user, stage) = match scene {
            "admin-rights" => (101, Stage::Admin),
            "remove-member" => (103, Stage::Remove),
            "user-rights" => (106, Stage::Limits),
            _ => (103, Stage::Overview),
        };
        self.edit_role(-201, user, self.chats[&user].title.clone());
        if let Some(e) = self.roles.view.as_mut() {
            e.stage = stage;
        }
    }
}
