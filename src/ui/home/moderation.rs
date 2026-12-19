use super::*;
mod demo;
mod panel;

#[derive(Default)]
pub(super) struct Roles {
    view: Option<Box<Editor>>,
    demo: HashMap<(ChatId, ChatId), MemberState>,
}
struct Editor {
    chat: ChatId,
    user: ChatId,
    name: String,
    stage: Stage,
    snapshot: Option<Box<MemberAccess>>,
    loading: Option<Ticket>,
    pending: Option<Ticket>,
    title: String,
    grants: Grants,
    denied: Restrictions,
    expiry: Expiry,
    review: Option<ChangeRole>,
    scroll: Scroll,
    error: Option<String>,
}
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
enum Stage {
    #[default]
    Overview,
    Admin,
    Limits,
    Remove,
}
impl Editor {
    fn set_stage(&mut self, stage: Stage) {
        let Some(a) = self.snapshot.as_deref() else {
            return;
        };
        self.stage = stage;
        self.title = if a.modern {
            a.before.title.clone()
        } else {
            String::new()
        };
        self.grants = a.before.grants;
        self.denied = a.before.denied;
        self.expiry = if !a.modern {
            Expiry::Forever
        } else if stage == Stage::Limits && a.before.role == Rank::Restricted {
            Expiry::Existing
        } else if stage == Stage::Remove {
            Expiry::Day
        } else {
            Expiry::Hour
        };
        self.scroll.jump(0.);
        self.error = None;
        self.review = None;
    }
    fn check(&mut self, change: ChangeRole) {
        let Some(a) = self.snapshot.as_deref() else {
            return;
        };
        match a.check(&change, chrono::Utc::now().timestamp()) {
            Ok(()) => {
                self.error = None;
                self.review = Some(change);
                self.scroll.jump(0.);
            }
            Err(e) => self.error = Some(e.into()),
        }
    }
}

pub(super) fn available(c: &Chat, me: ChatId, m: &Member) -> bool {
    if !c.staff.admin || c.left || m.person.id == me || m.person.id <= 0 || m.role == Rank::Owner {
        return false;
    }
    match m.role {
        Rank::Admin => c.staff.owner || c.staff.promote && c.staff.modern && m.editable,
        Rank::Restricted | Rank::Removed => c.staff.ban && c.staff.modern,
        _ => c.staff.ban || c.staff.promote || c.staff.owner,
    }
}

impl Desk {
    pub(super) fn close_roles(&mut self) {
        if let Some(e) = self.roles.view.take()
            && let Some(t) = e.loading
        {
            self.cancel_read(t);
        }
    }
    pub(super) fn edit_role(&mut self, chat: ChatId, user: ChatId, name: String) {
        if self.active != Some(chat)
            || user <= 0
            || user == self.me
            || self
                .chats
                .get(&chat)
                .is_none_or(|c| c.left || !c.staff.admin)
        {
            return;
        }
        if self.pending.values().chain(self.queue.iter().map(|(_,r)|r)).any(|r|matches!(r,Request::Moderation(Moderation::Apply{expected,..}) if expected.chat==chat && expected.user==user)){
            self.notify("Дождитесь предыдущего изменения прав");
            return;
        }
        self.close_roles();
        let t = self.request(Request::Moderation(Moderation::Load { chat, user }));
        self.roles.view = Some(Box::new(Editor {
            chat,
            user,
            name,
            loading: Some(t),
            stage: Stage::Overview,
            pending: None,
            title: String::new(),
            grants: Grants::default(),
            denied: Restrictions::default(),
            expiry: Expiry::Hour,
            review: None,
            snapshot: None,
            scroll: Scroll::default(),
            error: None,
        }));
        self.sheet = Sheet::Moderation;
    }
    pub(super) fn role_result(&mut self, op: Moderation, t: Ticket, result: Result<Reply, String>) {
        match op {
            Moderation::Load { chat, user } => {
                let Some(e) = self
                    .roles
                    .view
                    .as_mut()
                    .filter(|e| e.chat == chat && e.user == user && e.loading == Some(t))
                else {
                    return;
                };
                e.loading = None;
                match result {
                    Ok(Reply::MemberAccess(a)) if a.chat == chat && a.user == user => {
                        e.snapshot = Some(a);
                        e.set_stage(e.stage);
                    }
                    Err(s) => e.error = Some(s),
                    _ => e.error = Some("Не удалось получить права участника".into()),
                }
            }
            Moderation::Apply { expected, .. } => {
                let current = self.roles.view.as_mut().filter(|e| e.pending == Some(t));
                let err = match result {
                    Ok(Reply::Done) => None,
                    Err(s) => Some(s),
                    _ => Some("Обновите права и проверьте результат".to_owned()),
                };
                if let Some(err) = err {
                    if let Some(e) = current {
                        e.pending = None;
                        e.review = None;
                        e.snapshot = None;
                        e.error = Some(err);
                    } else {
                        self.notify(err);
                    }
                    return;
                }
                if current.is_some() {
                    self.roles.view = None;
                    if matches!(self.sheet, Sheet::Moderation) {
                        self.sheet = Sheet::None;
                    }
                }
                let chat = expected.chat;
                if self.active == Some(chat) {
                    self.members.clear();
                    self.suggest.dirty = true;
                    if self.side == Side::Members {
                        self.start_roster(self.roster_group());
                    }
                    self.request(Request::Profile(chat));
                }
                self.notify("Права участника обновлены");
            }
        }
    }
}
