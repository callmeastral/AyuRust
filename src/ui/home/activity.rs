use super::*;
use crate::telegram::{
    ActivityKind as What, ActivityPage, ActivityRequest as Query, Participant, Participation,
};

mod panel;

const LIMIT: usize = 2400;

pub(super) fn tabs(c: &Chat, m: &Message, prefs: &Prefs) -> Vec<What> {
    if prefs.streamer {
        return vec![];
    }
    let now = chrono::Utc::now().timestamp();
    [What::Reactions(None), What::Read, What::Votes(None)]
        .into_iter()
        .filter(|v| {
            !matches!(v, What::Reactions(_)) || prefs.show_reactions[c.kind.reaction_slot()]
        })
        .filter(|v| v.permits(c, m, now))
        .collect()
}
fn tab(v: &What) -> What {
    match v {
        What::Read => What::Read,
        What::Votes(_) => What::Votes(None),
        What::Reactions(_) => What::Reactions(None),
    }
}
#[derive(Default)]
pub(super) struct Activity {
    chat: ChatId,
    id: MsgId,
    kind: Option<What>,
    poll: Option<i64>,
    ticket: Option<Ticket>,
    rows: Vec<Labelled>,
    distinct: HashSet<(ChatId, Participation)>,
    next: Option<String>,
    pages: HashSet<String>,
    count: usize,
    error: String,
    filter: String,
    return_to_poll: bool,
    generation: u64,
}
struct Labelled {
    peer: Chat,
    clickable: bool,
    note: String,
    date: String,
    heart: Option<ReactionKey>,
}
fn describe(action: &Participation, poll: Option<&Survey>) -> (String, Option<ReactionKey>) {
    match action {
        Participation::Read => ("Прочитано".into(), None),
        Participation::Reaction(emoji) => {
            if matches!(emoji, ReactionKey::Custom(_)) {
                ("Пользовательская реакция".into(), Some(emoji.clone()))
            } else {
                ("Реакция".into(), Some(emoji.clone()))
            }
        }
        Participation::Vote(keys) => {
            let text = keys
                .iter()
                .filter_map(|k| {
                    poll?
                        .choices
                        .iter()
                        .find(|v| v.key == *k)
                        .map(|v| v.text.as_str())
                })
                .collect::<Vec<_>>()
                .join("  ·  ");
            (
                if text.is_empty() {
                    "Голос учтён".into()
                } else {
                    text
                },
                None,
            )
        }
    }
}
impl Desk {
    pub(super) fn close_activity(&mut self) {
        if let Some(t) = self.activity.ticket.take() {
            self.cancel_read(t);
        }
        if self.activity.kind.is_some() {
            self.activity = Activity::default();
        }
    }
    pub(super) fn open_activity(
        &mut self,
        chat: ChatId,
        id: MsgId,
        from_poll: bool,
        prefs: &Prefs,
    ) {
        if self.active != Some(chat) || prefs.streamer || self.obscured {
            return;
        }
        let Some(c) = self.chats.get(&chat) else {
            return;
        };
        let Some(m) = self.histories.get(&chat).and_then(|h| h.get(id)) else {
            return;
        };
        let Some(what) = tabs(c, m, prefs)
            .into_iter()
            .find(|v| !from_poll || matches!(v, What::Votes(_)))
        else {
            self.notify("Для сообщения нет доступных списков");
            return;
        };
        let poll = m.media.survey.as_ref().map(|p| p.id);
        self.close_activity();
        self.activity = Activity {
            chat,
            id,
            poll,
            return_to_poll: from_poll,
            ..Default::default()
        };
        self.sheet = Sheet::Activity;
        self.load_activity(what, false, prefs);
    }
    fn activity_source(&self, kind: &What, prefs: &Prefs) -> Option<&Message> {
        let a = &self.activity;
        if self.active != Some(a.chat) || !matches!(self.sheet, Sheet::Activity) || self.obscured {
            return None;
        }
        let m = self.histories.get(&a.chat)?.get(a.id)?;
        let c = self.chats.get(&a.chat)?;
        if !tabs(c, m, prefs).contains(&tab(kind))
            || !kind.permits(c, m, chrono::Utc::now().timestamp())
            || a.poll != m.media.survey.as_ref().map(|p| p.id)
        {
            return None;
        }
        Some(m)
    }
    pub(super) fn load_activity(&mut self, what: What, more: bool, prefs: &Prefs) {
        if self.activity_source(&what, prefs).is_none() {
            return;
        }
        if more
            && (self.activity.ticket.is_some()
                || self.activity.kind.as_ref() != Some(&what)
                || self.activity.next.is_none()
                || self.activity.rows.len() >= LIMIT)
        {
            return;
        }
        if let Some(t) = self.activity.ticket.take() {
            self.cancel_read(t);
        }
        let a = &mut self.activity;
        if !more {
            a.rows.clear();
            a.distinct.clear();
            a.pages.clear();
            a.next = None;
            a.count = 0;
            a.generation = a.generation.wrapping_add(1);
        }
        a.kind = Some(what.clone());
        a.error.clear();
        let req = Query {
            chat: a.chat,
            id: a.id,
            kind: what,
            offset: a.next.clone(),
            poll: a.poll,
        };
        self.activity.ticket = Some(self.request(Request::Activity(req)));
    }
    pub(super) fn activity_ready(
        &mut self,
        ticket: Ticket,
        q: Query,
        r: Result<Reply, String>,
        prefs: &Prefs,
    ) {
        if self.activity.ticket != Some(ticket) {
            return;
        }
        self.activity.ticket = None;
        if self.activity.chat != q.chat
            || self.activity.id != q.id
            || self.activity.kind.as_ref() != Some(&q.kind)
            || self.activity.poll != q.poll
            || self.activity.next != q.offset
            || self.activity_source(&q.kind, prefs).is_none()
        {
            self.close_activity();
            return;
        }
        let page = match r {
            Ok(Reply::Activity(v)) => v,
            Err(e) => {
                self.activity.error = e;
                return;
            }
            _ => return,
        };
        let a = &mut self.activity;
        let poll = self
            .histories
            .get(&q.chat)
            .and_then(|h| h.get(q.id))
            .and_then(|m| m.media.survey.as_deref());
        a.count = page.total;
        if let Some(offset) = q.offset {
            a.pages.insert(offset);
        }
        a.next = page.next.filter(|s| !s.is_empty() && !a.pages.contains(s));
        for row in page.rows {
            if a.rows.len() >= LIMIT {
                a.next = None;
                break;
            }
            if row.id == 0 || !a.distinct.insert((row.id, row.action.clone())) {
                continue;
            }
            let (note, heart) = describe(&row.action, poll);
            let entry = row
                .peer
                .filter(|c| c.id == row.id)
                .or_else(|| self.chats.get(&row.id).cloned())
                .or_else(|| self.members.iter().find(|c| c.id == row.id).cloned())
                .or_else(|| self.contacts.iter().find(|c| c.id == row.id).cloned());
            let clickable = entry.is_some();
            let peer = entry.unwrap_or_else(|| {
                Chat {
                    id: row.id,
                    title: format!("Участник · {:04}", row.id.unsigned_abs() % 10_000),
                    ..Default::default()
                }
                .indexed()
            });
            let date = if row.date > 0 {
                local_time(i64::from(row.date))
                    .format(if prefs.seconds {
                        "%d.%m · %H:%M:%S"
                    } else {
                        "%d.%m · %H:%M"
                    })
                    .to_string()
            } else {
                String::new()
            };
            a.rows.push(Labelled {
                peer,
                clickable,
                note,
                date,
                heart,
            });
        }
        if a.rows.len() >= LIMIT {
            a.next = None;
        }
    }

    pub(super) fn preview_activity(&mut self, mode: &str, prefs: &Prefs) {
        let chat = -201;
        self.select(chat);
        let Some(h) = self.histories.get_mut(&chat) else {
            return;
        };
        let Some(id) = h.last_remote().map(|m| m.id) else {
            return;
        };
        let poll = mode == "voters";
        h.update(id, |m| {
            m.outgoing = true;
            m.text = "Кто будет в субботу на открытии выставки?".into();
            m.reactions = if mode == "receipts" {
                Box::default()
            } else {
                [("❤", 3), ("👍", 2), ("🔥", 1)]
                    .map(|(emoji, count)| Reaction {
                        key: emoji.into(),
                        count,
                        order: None,
                    })
                    .into()
            };
            m.list_reactions = true;
            if poll {
                let choices = [
                    "Приду к открытию",
                    "Загляну после обеда",
                    "Только в воскресенье",
                ]
                .into_iter()
                .enumerate()
                .map(|(i, v)| PollOption {
                    text: v.into(),
                    key: vec![i as u8],
                    votes: Some([3, 2, 1][i]),
                    chosen: i == 0,
                    ..Default::default()
                })
                .collect();
                m.media = Media {
                    kind: MediaKind::Poll,
                    survey: Some(std::sync::Arc::new(Survey {
                        id: 673,
                        question: m.text.clone(),
                        choices,
                        public: true,
                        change_allowed: true,
                        total: 6,
                        ..Default::default()
                    })),
                    ..Default::default()
                }
                .into();
                m.text.clear();
            }
        });
        self.open_activity(chat, id, poll, prefs);
    }
    pub(super) fn demo_activity(&self, q: &Query) -> ActivityPage {
        let now = chrono::Utc::now().timestamp() as i32;
        let mut users = self
            .chats
            .values()
            .filter(|c| c.kind == Kind::User)
            .collect::<Vec<_>>();
        users.sort_by_key(|c| c.id);
        let limit = if q.chat > 0 { 1 } else { 6 };
        let list = users
            .into_iter()
            .take(limit)
            .enumerate()
            .filter_map(|(i, c)| {
                let action = match &q.kind {
                    What::Read => Participation::Read,
                    What::Reactions(filter) => {
                        let emoji = ["❤", "👍", "❤", "🔥", "👍", "❤"][i];
                        if filter.as_ref().is_some_and(|v| v.label() != emoji) {
                            return None;
                        }
                        Participation::Reaction(emoji.into())
                    }
                    What::Votes(filter) => {
                        let answer = vec![[0, 1, 0, 2, 1, 0][i]];
                        if filter.as_ref().is_some_and(|k| k != &answer) {
                            return None;
                        }
                        Participation::Vote(vec![answer])
                    }
                };
                let peer = if q.chat > 0 {
                    self.chats.get(&q.chat)?
                } else {
                    c
                };
                Some(Participant {
                    id: peer.id,
                    date: now - 94 - i as i32 * 131,
                    action,
                    peer: Some(peer.clone()),
                })
            })
            .collect::<Vec<_>>();
        ActivityPage {
            total: list.len(),
            rows: list,
            next: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> (Desk, Prefs) {
        let mut d = Desk::demo(&Options::parse(["--demo".to_string()].into_iter()));
        let p = Prefs::default();
        d.preview_activity("voters", &p);
        (d, p)
    }
    fn job(d: &Desk) -> (Ticket, Query) {
        d.queue
            .iter()
            .find_map(|(t, v)| {
                if let Request::Activity(q) = v {
                    Some((*t, q.clone()))
                } else {
                    None
                }
            })
            .unwrap()
    }
    #[test]
    fn audience_requires_explicit_server_permission() {
        let (d, mut p) = sample();
        let (c, id) = (d.activity.chat, d.activity.id);
        let mut chat = d.chats[&c].clone();
        let mut msg = d.histories[&c].get(id).unwrap().clone();
        assert_eq!(tabs(&chat, &msg, &p).len(), 3);
        let now = chrono::Utc::now().timestamp();
        assert!(!What::Votes(Some(vec![99])).permits(&chat, &msg, now));
        p.streamer = true;
        assert!(tabs(&chat, &msg, &p).is_empty());
        p.streamer = false;
        msg.list_reactions = false;
        let poll = std::sync::Arc::make_mut(msg.media.survey.as_mut().unwrap());
        poll.public = false;
        assert_eq!(tabs(&chat, &msg, &p), vec![What::Read]);
        let poll = std::sync::Arc::make_mut(msg.media.survey.as_mut().unwrap());
        poll.public = true;
        poll.hidden = true;
        assert_eq!(tabs(&chat, &msg, &p), vec![What::Read]);
        msg.outgoing = false;
        assert!(tabs(&chat, &msg, &p).is_empty());
        msg.outgoing = true;
        chat.kind = Kind::User;
        chat.read_out = id - 1;
        assert!(!What::Read.permits(&chat, &msg, now));
        chat.read_out = id;
        assert!(What::Read.permits(&chat, &msg, now));
        chat.kind = Kind::Channel;
        assert!(tabs(&chat, &msg, &p).is_empty());
        chat.kind = Kind::Group;
        msg.expires = Some(now);
        assert!(tabs(&chat, &msg, &p).is_empty());
    }
    #[test]
    fn switch_filter_discards_late_response_and_deduplicates_pages() {
        let (mut d, p) = sample();
        let (old, old_q) = job(&d);
        let late = d.demo_activity(&old_q);
        let what = What::Votes(Some(vec![1]));
        d.load_activity(what.clone(), false, &p);
        let (ticket, q) = job(&d);
        assert_ne!(old, ticket);
        d.activity_ready(old, old_q, Ok(Reply::Activity(late)), &p);
        assert!(d.activity.rows.is_empty());
        assert_eq!(d.activity.ticket, Some(ticket));
        let mut a = d.demo_activity(&q);
        a.next = Some("page-2".into());
        d.cancel_read(ticket);
        d.activity_ready(ticket, q, Ok(Reply::Activity(a)), &p);
        assert_eq!(d.activity.rows.len(), 2);
        assert_eq!(d.activity.rows[0].note, "Загляну после обеда");
        d.load_activity(what, true, &p);
        let (ticket, q) = job(&d);
        assert_eq!(q.offset.as_deref(), Some("page-2"));
        let mut a = d.demo_activity(&q);
        a.next = q.offset.clone();
        d.activity_ready(ticket, q, Ok(Reply::Activity(a)), &p);
        assert!(d.activity.next.is_none());
        assert_eq!(d.activity.rows.len(), 2);
        d.load_activity(What::Reactions(Some("🔥".into())), false, &p);
        d.dispatch(&Context::default(), &p, None);
        assert_eq!(d.activity.rows.len(), 1);
        assert_eq!(
            d.activity.rows[0].heart.as_ref().map(ReactionKey::label),
            Some("🔥")
        );
        d.load_activity(What::Read, false, &p);
        d.dispatch(&Context::default(), &p, None);
        assert_eq!(d.activity.rows.len(), 6);
        d.close_activity();
        assert!(d.activity.rows.is_empty());
    }
    #[test]
    fn votes_are_discarded_after_poll_replacement() {
        let (mut d, p) = sample();
        let (ticket, q) = job(&d);
        let result = d.demo_activity(&q);
        d.histories.get_mut(&q.chat).unwrap().update(q.id, |m| {
            std::sync::Arc::make_mut(m.media.survey.as_mut().unwrap()).id += 1;
        });
        d.activity_ready(ticket, q, Ok(Reply::Activity(result)), &p);
        assert!(d.activity.rows.is_empty());
        assert!(d.activity.kind.is_none());
    }
}
