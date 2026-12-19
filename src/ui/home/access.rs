use super::*;
use crate::telegram::{AccessLink, AccessOp, AccessPage, Applicant, InviteOffset, PersonOffset};

mod demo;
mod panel;

#[derive(Default, PartialEq, Eq, Clone)]
enum Tab {
    #[default]
    Requests,
    Links(bool),
    ForLink {
        link: String,
        pending: bool,
        revoked: bool,
    },
}
impl Tab {
    fn pending(&self) -> bool {
        matches!(self, Self::Requests | Self::ForLink { pending: true, .. })
    }
}
enum Detail {
    Person(Box<Applicant>),
    Decide(Box<Applicant>, bool),
    Link(AccessLink, Option<TextureHandle>),
    Revoke(AccessLink),
}

#[derive(Default)]
struct List {
    chat: ChatId,
    tab: Tab,
    people: Vec<Applicant>,
    links: Vec<AccessLink>,
    next_person: Option<PersonOffset>,
    next_link: Option<InviteOffset>,
    search: String,
    search_at: Option<Instant>,
    total: i32,
    loading: Option<Ticket>,
    changing: Option<Ticket>,
    error: Option<String>,
    detail: Option<Detail>,
    stale: bool,
    scroll_id: u64,
}
#[derive(Default)]
pub(super) struct Access {
    list: Option<Box<List>>,
    demos: HashMap<ChatId, demo::Examples>,
}
impl List {
    fn op(&self, more: bool) -> AccessOp {
        match &self.tab {
            Tab::Links(revoked) => AccessOp::Links {
                revoked: *revoked,
                offset: if more { self.next_link.clone() } else { None },
            },
            tab => AccessOp::Applicants {
                pending: tab.pending(),
                link: if let Tab::ForLink { link, .. } = tab {
                    Some(link.clone())
                } else {
                    None
                },
                query: if *tab == Tab::Requests {
                    self.search.trim().to_owned()
                } else {
                    String::new()
                },
                offset: if more { self.next_person } else { None },
            },
        }
    }
    fn load(&mut self, data: AccessPage, more: bool) {
        if !more {
            self.next_person = None;
            self.next_link = None;
            self.people.clear();
            self.links.clear();
        }
        match data {
            AccessPage::People { items, count, next } => {
                let mut known: HashSet<_> = self.people.iter().map(|v| v.user.id).collect();
                self.people
                    .extend(items.into_iter().filter(|v| known.insert(v.user.id)));
                self.total = count;
                self.next_person = next
                    .filter(|v| Some(*v) != self.next_person && self.people.len() < count as usize);
            }
            AccessPage::Links { items, count, next } => {
                let mut known: HashSet<_> = self.links.iter().map(|v| v.link.clone()).collect();
                self.links
                    .extend(items.into_iter().filter(|v| known.insert(v.link.clone())));
                self.total = count;
                self.next_link = next.filter(|v| {
                    Some(v) != self.next_link.as_ref() && self.links.len() < count as usize
                });
            }
        }
    }
    fn decide(&self) -> Option<AccessOp> {
        match self.detail.as_ref()? {
            Detail::Decide(person, approved)
                if person.requested
                    && self.tab.pending()
                    && !self.stale
                    && self.people.iter().any(|p| {
                        p.user.id == person.user.id && p.date == person.date && p.requested
                    }) =>
            {
                Some(AccessOp::Decide {
                    user: person.user.id,
                    approved: *approved,
                })
            }
            Detail::Revoke(link) if !link.revoked && !link.paid && self.links.contains(link) => {
                Some(AccessOp::Revoke(Box::new(link.clone())))
            }
            _ => None,
        }
    }
}

impl Desk {
    pub(super) fn drop_access(&mut self) {
        if let Some(list) = self.access.list.take()
            && let Some(ticket) = list.loading
        {
            self.cancel_read(ticket);
        }
    }
    fn access_tab(&mut self, chat: ChatId, tab: Tab) {
        self.drop_access();
        self.access.list = Some(Box::new(List {
            chat,
            tab,
            ..Default::default()
        }));
        self.access_load(false);
    }
    pub(super) fn open_access(&mut self, chat: ChatId, pending: bool) {
        if !self
            .chats
            .get(&chat)
            .is_some_and(|v| v.can_invite && !v.left)
        {
            return;
        }
        self.sheet = Sheet::Access(chat);
        self.access_tab(
            chat,
            if pending {
                Tab::Requests
            } else {
                Tab::Links(false)
            },
        );
    }
    fn access_load(&mut self, more: bool) {
        let Some(list) = self.access.list.as_mut() else {
            return;
        };
        if list.changing.is_some() {
            return;
        }
        let old = list.loading.take();
        if !more {
            list.stale = false;
            list.error = None;
            list.scroll_id += 1;
            list.detail = None;
        }
        list.search_at = None;
        let req = Request::Access(list.chat, list.op(more));
        if let Some(ticket) = old {
            self.cancel_read(ticket);
        }
        let ticket = self.request(req);
        if let Some(list) = self.access.list.as_mut() {
            list.loading = Some(ticket);
        }
    }
    pub(super) fn join_request_update(&mut self, chat: ChatId, count: i32, ctx: &Context) {
        if let Some(info) = self.info.as_mut().filter(|v| v.chat == chat) {
            info.awaiting = count;
        }
        if let Some(list) = self.access.list.as_mut().filter(|v| v.chat == chat) {
            list.stale = true;
            ctx.request_repaint();
        }
    }
    fn access_commit(&mut self) {
        let Some(list) = self.access.list.as_ref() else {
            return;
        };
        if list.loading.is_some() || list.changing.is_some() {
            return;
        }
        let chat = list.chat;
        if !matches!(self.sheet,Sheet::Access(id) if id==chat)
            || self
                .chats
                .get(&chat)
                .is_none_or(|c| !c.can_invite || c.left)
        {
            return;
        }
        let Some(op) = list.decide() else {
            self.notify("Список изменился. Проверьте заявку заново");
            self.access_load(false);
            return;
        };
        let ticket = self.request(Request::Access(chat, op));
        if let Some(list) = self.access.list.as_mut() {
            list.changing = Some(ticket);
        }
    }
    pub(super) fn access_result(
        &mut self,
        chat: ChatId,
        op: AccessOp,
        ticket: Ticket,
        result: Result<Reply, String>,
        ctx: &Context,
        prefs: &Prefs,
    ) {
        if prefs.streamer || self.obscured {
            return;
        }
        let Some(list) = self
            .access
            .list
            .as_mut()
            .filter(|v| v.chat == chat && matches!(self.sheet,Sheet::Access(id) if id==chat))
        else {
            return;
        };
        if list.loading == Some(ticket) {
            list.loading = None;
            let more = matches!(
                op,
                AccessOp::Links {
                    offset: Some(_),
                    ..
                } | AccessOp::Applicants {
                    offset: Some(_),
                    ..
                }
            );
            match result {
                Ok(Reply::Access(page)) => {
                    list.error = None;
                    list.load(page, more);
                    if list.tab == Tab::Requests
                        && list.search.trim().is_empty()
                        && !list.stale
                        && let Some(info) = self.info.as_mut().filter(|v| v.chat == chat)
                    {
                        info.awaiting = list.total;
                    }
                }
                Err(e) => {
                    list.error = Some(e);
                    if !more {
                        list.people.clear();
                        list.links.clear();
                        list.total = 0;
                        list.next_link = None;
                        list.next_person = None;
                    }
                }
                _ => (),
            }
        } else if list.changing == Some(ticket) {
            list.changing = None;
            list.detail = None;
            match result {
                Ok(Reply::Done) => {
                    self.notify(match op {
                        AccessOp::Decide { approved: true, .. } => "Заявка одобрена",
                        AccessOp::Decide {
                            approved: false, ..
                        } => "Заявка отклонена",
                        _ => "Ссылка отозвана",
                    });
                    if self.active == Some(chat) {
                        self.request(Request::Profile(chat));
                    }
                }
                Err(e) => self.notify(e),
                _ => (),
            }
            self.access_load(false);
        }
        ctx.request_repaint();
    }
}

#[cfg(test)]
impl Access {
    pub(super) fn state(&self) -> Option<(usize, usize, bool)> {
        self.list
            .as_ref()
            .map(|l| (l.people.len(), l.links.len(), l.detail.is_some()))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> (Desk, Prefs, Context) {
        let mut d = Desk::demo(&Options::parse(["--demo".into()].into_iter()));
        let prefs = Prefs::default();
        let ctx = Context::default();
        d.open_access(-201, true);
        d.dispatch(&ctx, &prefs, None);
        (d, prefs, ctx)
    }
    #[test]
    fn refreshed_requests_cannot_apply_a_decision_about_an_obsolete_item() {
        let (mut d, p, ctx) = sample();
        let list = d.access.list.as_mut().unwrap();
        list.detail = Some(Detail::Decide(Box::new(list.people[0].clone()), true));
        d.join_request_update(-201, 2, &ctx);
        d.access_commit();
        assert!(
            !d.queue
                .iter()
                .any(|(_, op)| matches!(op, Request::Access(_, AccessOp::Decide { .. })))
        );
        d.dispatch(&ctx, &p, None);
        let list = d.access.list.as_mut().unwrap();
        assert!(list.detail.is_none() && !list.stale);
        let mut item = list.people[0].clone();
        item.date -= 2;
        list.detail = Some(Detail::Decide(Box::new(item), true));
        assert!(list.decide().is_none());
        let item = list.people[0].clone();
        list.detail = Some(Detail::Decide(Box::new(item), true));
        d.access_commit();
        d.access_commit();
        assert_eq!(
            d.queue
                .iter()
                .filter(|(_, op)| matches!(op, Request::Access(_, AccessOp::Decide { .. })))
                .count(),
            1
        );
        d.dispatch(&ctx, &p, None);
        assert_eq!(d.access.state(), Some((2, 0, false)));
    }
    #[test]
    fn invite_panels_keep_pages_separate_and_ignore_late_results() {
        let (mut d, p, ctx) = sample();
        d.access_load(false);
        let t = d.next_ticket;
        d.open_access(-201, false);
        d.dispatch(&ctx, &p, None);
        let old = AccessOp::Applicants {
            pending: true,
            query: String::new(),
            link: None,
            offset: None,
        };
        d.access_result(-201, old, t, Err("late".into()), &ctx, &p);
        assert_eq!(d.access.state(), Some((0, 3, false)));
        let list = d.access.list.as_mut().unwrap();
        assert!(list.error.is_none());
        let link = list.links[1].clone();
        list.detail = Some(Detail::Revoke(link.clone()));
        d.access_commit();
        d.dispatch(&ctx, &p, None);
        assert_eq!(d.access.state(), Some((0, 2, false)));
        d.access_tab(-201, Tab::Links(true));
        d.dispatch(&ctx, &p, None);
        let list = d.access.list.as_mut().unwrap();
        let revoked = list
            .links
            .iter()
            .find(|v| v.link == link.link)
            .unwrap()
            .clone();
        assert!(revoked.revoked && !revoked.active(0));
        list.detail = Some(Detail::Revoke(revoked));
        assert!(list.decide().is_none());
    }
}
