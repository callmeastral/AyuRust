use super::sidebar::menu_item;
use super::*;
mod panel;

const DELAY: Duration = Duration::from_millis(300);

#[derive(Default)]
pub(super) struct Roster {
    chat: Option<ChatId>,
    group: MemberGroup,
    query: String,
    remote: bool,
    loaded: Vec<Member>,
    seen: HashSet<ChatId>,
    shown: Vec<usize>,
    total: usize,
    next: Option<i32>,
    scroll: Scroll,
    busy: Option<Ticket>,
    dirty: Option<Instant>,
    error: Option<String>,
}

impl Roster {
    fn searchable(&self) -> String {
        self.query.trim().trim_start_matches('@').to_lowercase()
    }
    fn rebuild(&mut self, from: usize) {
        if from == 0 {
            self.shown.clear();
            self.scroll.jump(0.);
        }
        let q = self.searchable();
        self.shown
            .extend((from..self.loaded.len()).filter(|&index| {
                let item = &self.loaded[index];
                self.remote
                    || q.is_empty()
                    || item.person.search_key.contains(&q)
                    || item.title.to_lowercase().contains(&q)
            }));
    }
    fn accept(&mut self, page: MemberPage, offset: i32) {
        let old = self.loaded.len();
        self.loaded.extend(
            page.items
                .into_iter()
                .filter(|row| self.seen.insert(row.person.id)),
        );
        self.rebuild(old);
        self.total = page.count.max(self.loaded.len());
        // Do not loop if Telegram returns the same slice after a permission
        // change, a count change, or the server-side visibility limit.
        self.next = page.next.filter(|n| *n > offset && self.loaded.len() > old);
    }
}

impl Desk {
    pub(super) fn stop_roster(&mut self) {
        if let Some(ticket) = self.roster.busy.take() {
            self.cancel_read(ticket);
        }
        if self.roster.chat.is_some() {
            self.roster = Roster::default();
        }
    }
    pub(super) fn start_roster(&mut self, group: MemberGroup) {
        self.stop_roster();
        let Some(chat) = self.active.and_then(|id| self.chats.get(&id)) else {
            return;
        };
        if !group.allowed(chat) {
            return;
        }
        self.roster = Roster {
            chat: Some(chat.id),
            group,
            remote: group.remote_query(chat.staff.modern),
            next: Some(0),
            ..Default::default()
        };
        self.roster_more();
    }
    fn changed_roster_query(&mut self) {
        if self.roster.query.len() > 96 {
            self.roster.query = self.roster.query.chars().take(96).collect();
        }
        if !self.roster.remote {
            self.roster.rebuild(0);
            return;
        }
        if let Some(ticket) = self.roster.busy.take() {
            self.cancel_read(ticket);
        }
        let old = std::mem::take(&mut self.roster);
        self.roster = Roster {
            group: old.group,
            chat: old.chat,
            query: old.query,
            remote: true,
            dirty: Some(Instant::now()),
            next: Some(0),
            ..Default::default()
        };
    }
    fn roster_more(&mut self) {
        let r = &mut self.roster;
        let (Some(chat), Some(offset)) = (r.chat, r.next) else {
            return;
        };
        if r.busy.is_some() || self.side != Side::Members || self.active != Some(chat) {
            return;
        }
        r.error = None;
        r.dirty = None;
        let q = MemberQuery {
            chat,
            group: r.group,
            search: if r.remote {
                r.searchable()
            } else {
                String::new()
            },
            offset,
        };
        let ticket = self.request(Request::Roster(q));
        self.roster.busy = Some(ticket);
    }
    pub(super) fn roster_ready(
        &mut self,
        ticket: Ticket,
        q: MemberQuery,
        result: Result<Reply, String>,
    ) {
        if self.roster.busy != Some(ticket)
            || self.roster.chat != Some(q.chat)
            || self.roster.group != q.group
            || self.active != Some(q.chat)
            || self.side != Side::Members
        {
            return;
        }
        self.roster.busy = None;
        match result {
            Ok(Reply::Roster(page)) => {
                if q.group == MemberGroup::All && q.search.is_empty() && q.offset == 0 {
                    self.members = page
                        .items
                        .iter()
                        .filter(|m| m.person.id > 0)
                        .map(|m| m.person.clone())
                        .collect();
                    self.suggest.dirty = true;
                }
                self.roster.accept(page, q.offset);
            }
            Err(e) => self.roster.error = Some(e),
            _ => self.roster.error = Some("Не удалось загрузить участников".into()),
        }
    }
    pub(super) fn roster_tick(&mut self, ctx: &Context, prefs: &Prefs) {
        if self.roster.chat.is_none() {
            return;
        }
        if self.side != Side::Members || self.roster.chat != self.active {
            self.stop_roster();
            return;
        }
        if self
            .active
            .and_then(|id| self.chats.get(&id))
            .is_none_or(|chat| !self.roster.group.allowed(chat))
        {
            self.stop_roster();
            self.open_side(Side::Info);
            return;
        }
        if prefs.streamer && !self.roster.query.is_empty() {
            self.roster.query.clear();
            self.changed_roster_query();
        }
        if let Some(t) = self.roster.dirty {
            if t.elapsed() >= DELAY {
                self.roster_more();
            } else {
                ctx.request_repaint_after(DELAY.saturating_sub(t.elapsed()));
            }
        }
    }

    pub(super) fn roster_group(&self) -> MemberGroup {
        self.roster.group
    }
    fn decorate_demo_member(&self, chat: ChatId, m: &mut Member) {
        let state = self.roles.example(chat, m.person.id);
        m.role = state.role;
        m.title = state.title;
        m.editable = state.editable;
        m.until = state.until;
    }
    pub(super) fn demo_roster(&self, q: &MemberQuery) -> MemberPage {
        let now = chrono::Utc::now().timestamp() as i32;
        let mut data = vec![Member {
            person: Chat {
                id: self.me,
                title: self.name.clone(),
                username: "artem_demo".into(),
                ..Default::default()
            }
            .indexed(),
            role: Rank::Owner,
            title: "Команда".into(),
            ..Default::default()
        }];
        for person in self.contacts.iter().chain(self.chats.get(&109)) {
            data.push(Member {
                person: person.clone(),
                since: now - 86400 * 13,
                ..Default::default()
            });
        }
        for m in data.iter_mut().skip(1) {
            self.decorate_demo_member(q.chat, m);
        }
        let extra = if q.chat == -201 {
            218
        } else {
            let count = self
                .chats
                .get(&q.chat)
                .and_then(|c| c.info.split_whitespace().next()?.parse::<usize>().ok())
                .unwrap_or(13)
                .min(250);
            data.truncate(count);
            count.saturating_sub(data.iter().filter(|m| m.role != Rank::Removed).count()) as i64
        };
        for i in 0..extra {
            let person = Chat {
                id: 6100 + i,
                title: format!("Участник {:03}", i + 1),
                username: format!("studio_{i:03}"),
                info: "недавно".into(),
                ..Default::default()
            }
            .indexed();
            let mut m = Member {
                person,
                since: now - 86400 * 7,
                ..Default::default()
            };
            self.decorate_demo_member(q.chat, &mut m);
            data.push(m);
        }
        data.retain(|m| q.group.accepts(m) && m.person.search_key.contains(&q.search));
        let count = data.len();
        let items: Vec<_> = data.into_iter().skip(q.offset as usize).take(40).collect();
        let end = q.offset + items.len() as i32;
        MemberPage {
            items,
            next: ((end as usize) < count).then_some(end),
            count,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn group() -> Desk {
        let opts = Options::parse(["--demo".to_owned()].into_iter());
        let mut d = Desk::demo(&opts);
        d.select(-201);
        d.open_side(Side::Members);
        d
    }
    #[test]
    fn member_pages_cross_200_and_stale_replies_never_replace_new_search() {
        let mut d = group();
        let ctx = Context::default();
        let prefs = Prefs::default();
        for _ in 0..7 {
            d.dispatch(&ctx, &prefs, None);
            d.roster_more();
        }
        assert_eq!(d.roster.loaded.len(), 231);
        assert_eq!(d.roster.seen.len(), 231);
        assert!(d.roster.next.is_none());
        d.roster.query = "Алиса".into();
        d.changed_roster_query();
        d.roster_more();
        let old_ticket = d.roster.busy.unwrap();
        d.roster.query = "@studio_217".into();
        d.changed_roster_query();
        d.roster_more();
        d.roster_ready(
            old_ticket,
            MemberQuery {
                chat: -201,
                group: MemberGroup::All,
                search: "алиса".into(),
                offset: 0,
            },
            Ok(Reply::Roster(page(&[77]))),
        );
        assert!(d.roster.loaded.is_empty());
        d.dispatch(&ctx, &prefs, None);
        assert_eq!(d.roster.loaded.len(), 1);
        assert_eq!(d.roster.loaded[0].person.id, 6317);
        assert!(d.members.len() > 1);
        d.select(101);
        assert!(d.roster.loaded.is_empty());
    }
    #[test]
    fn role_changes_restrict_available_tabs_and_search_is_local_for_admins() {
        let ctx = Context::default();
        let mut d = group();
        let prefs = Prefs::default();
        d.start_roster(MemberGroup::Admins);
        d.dispatch(&ctx, &prefs, None);
        assert_eq!(d.roster.loaded.len(), 3);
        d.roster.query = "модератор".into();
        d.changed_roster_query();
        assert_eq!(d.roster.shown.len(), 1);
        assert!(d.roster.busy.is_none());
        d.start_roster(MemberGroup::Restricted);
        d.dispatch(&ctx, &prefs, None);
        assert_eq!(d.roster.loaded[0].person.id, 106);
        d.chats.get_mut(&-201).unwrap().staff = Staff {
            modern: true,
            ..Default::default()
        };
        d.roster_tick(&ctx, &prefs);
        assert_eq!(d.side, Side::Info);
        assert!(d.roster.loaded.is_empty());
        d.start_roster(MemberGroup::Removed);
        assert!(d.roster.busy.is_none());
    }

    fn page(ids: &[ChatId]) -> MemberPage {
        MemberPage {
            items: ids
                .iter()
                .map(|&id| Member {
                    person: Chat {
                        id,
                        title: format!("Имя {id}"),
                        ..Default::default()
                    }
                    .indexed(),
                    ..Default::default()
                })
                .collect(),
            count: 401,
            next: Some(300),
        }
    }
    #[test]
    fn local_member_search_combines_pages_and_stops_repeated_offsets() {
        let mut r = Roster {
            query: "иМя 2".into(),
            ..Default::default()
        };
        r.accept(page(&[1, 21, 3]), 0);
        r.accept(page(&[3, 4, 20]), 3);
        assert_eq!(r.shown, vec![1, 4]);
        assert_eq!(r.next, Some(300));
        r.accept(page(&[21, 20]), 5);
        assert_eq!(r.next, None);
        assert_eq!(r.loaded.len(), 5);
    }
}
