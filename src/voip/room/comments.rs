//! Volatile overlays for one joined group call. No history, disk cache,
//! drafts, notifications, retry queue, or regular chat message IDs.
use super::{ChatId, Control, Phase};
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::{Notify, mpsc};
use zeroize::Zeroizing;

const ROWS: usize = 32;
const TOMBSTONES: usize = 256;
#[derive(Clone, Copy)]
pub(crate) struct Limits {
    pub chars: usize,
    pub ttl: u32,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            chars: 128,
            ttl: 10,
        }
    }
}
#[derive(Clone, Copy, Default)]
pub(crate) struct Access {
    pub version: i32,
    pub enabled: bool,
    pub free: bool,
}
#[derive(Clone)]
pub(crate) struct Comment {
    pub id: i32,
    pub author: ChatId,
    pub admin: bool,
    pub text: Arc<Zeroizing<String>>,
    pub reaction: bool,
    pub seen: Instant,
    pub ends: Instant,
}
pub(crate) struct Update<'a> {
    pub id: i32,
    pub author: ChatId,
    pub admin: bool,
    pub date: i32,
    pub text: &'a str,
    pub custom: bool,
}

pub(crate) struct Snapshot {
    pub actor: ChatId,
    pub moderator: bool,
    pub free: bool,
    pub limit: usize,
    pub waiting: bool,
    pub delivered: u64,
    pub emoji: Arc<[String]>,
    pub rows: Vec<Comment>,
}
impl Snapshot {
    pub fn removable(&self, id: i32) -> bool {
        self.rows
            .iter()
            .any(|item| item.id == id && (item.author == self.actor || self.moderator))
    }
}
pub(crate) enum Operation {
    Send(Zeroizing<String>),
    Delete(i32),
}
pub(crate) struct Outgoing {
    pub token: u64,
    pub action: Operation,
}

pub(crate) struct Setup {
    pub actor: ChatId,
    pub moderator: bool,
    pub permissions: Access,
    pub limits: Limits,
    pub clock: i32,
    pub reactions: Vec<String>,
}
struct Board {
    actor: ChatId,
    moderator: bool,
    access: Access,
    limits: Limits,
    base: (Instant, i32),
    emoji: Arc<[String]>,
    rows: VecDeque<Comment>,
    gone: VecDeque<i32>,
    pending: Option<u64>,
    sent: u64,
    output: Option<mpsc::Sender<Outgoing>>,
    demo_id: i32,
}
impl Board {
    fn new(s: Setup, output: Option<mpsc::Sender<Outgoing>>) -> Self {
        Self {
            actor: s.actor,
            moderator: s.moderator,
            access: s.permissions,
            limits: s.limits,
            base: (Instant::now(), s.clock),
            emoji: s.reactions.into(),
            rows: VecDeque::new(),
            gone: VecDeque::new(),
            pending: None,
            sent: 0,
            output,
            demo_id: 9000,
        }
    }
    fn now(&self, at: Instant) -> i64 {
        i64::from(self.base.1) + at.saturating_duration_since(self.base.0).as_secs() as i64
    }
    fn accepts(&self, action: &Operation) -> bool {
        self.access.enabled
            && match action {
                Operation::Delete(id) => self
                    .rows
                    .iter()
                    .any(|row| row.id == *id && (row.author == self.actor || self.moderator)),
                Operation::Send(s) => self.access.free && valid(s, self.limits.chars),
            }
    }
    fn expire(&mut self, now: Instant) {
        self.rows.retain(|c| c.ends > now);
    }
    fn push(&mut self, u: Update<'_>, now: Instant) -> bool {
        self.expire(now);
        if !self.access.enabled
            || u.id <= 0
            || u.author == 0
            || !valid(u.text, self.limits.chars)
            || self.rows.iter().any(|c| c.id == u.id)
            || self.gone.contains(&u.id)
        {
            return false;
        }
        let age = self.now(now) - i64::from(u.date);
        let ttl = self.limits.ttl.min(120);
        if age < -3 || age >= i64::from(ttl) {
            return false;
        }
        let offset = (i64::from(u.date) - i64::from(self.base.1)) + i64::from(ttl);
        if offset <= 0 {
            return false;
        }
        let duration = Duration::from_secs(u64::from(ttl));
        let ends = (self.base.0 + Duration::from_secs(offset as u64)).min(now + duration);
        if ends <= now {
            return false;
        }
        if self.rows.len() >= ROWS {
            self.rows.pop_front();
        }
        let reaction = u.custom || self.emoji.iter().any(|r| r == u.text);
        self.rows.push_back(Comment {
            id: u.id,
            author: u.author,
            admin: u.admin,
            text: Arc::new(Zeroizing::new(u.text.into())),
            reaction,
            seen: now,
            ends,
        });
        true
    }
    fn erase(&mut self, ids: &[i32]) {
        if ids.len() > TOMBSTONES {
            self.rows.clear();
        }
        for &id in ids.iter().rev().take(TOMBSTONES) {
            if id <= 0 || self.gone.contains(&id) {
                continue;
            }
            self.rows.retain(|v| v.id != id);
            if self.gone.len() >= TOMBSTONES {
                self.gone.pop_front();
            }
            self.gone.push_back(id);
        }
    }
    fn demo(&mut self, action: Operation, token: u64, now: Instant) {
        match action {
            Operation::Delete(id) => self.erase(&[id]),
            Operation::Send(text) => {
                self.demo_id += 1;
                self.push(
                    Update {
                        id: self.demo_id,
                        author: self.actor,
                        admin: self.moderator,
                        text: &text,
                        custom: false,
                        date: self.now(now) as i32,
                    },
                    now,
                );
                self.sent = token;
            }
        }
    }
}
fn valid(text: &str, limit: usize) -> bool {
    text.len() <= 4096
        && !text.trim().is_empty()
        && text.chars().count() <= limit.min(1024)
        && !text.chars().any(|v| v.is_control() && v != '\n')
}

#[derive(Default)]
pub(crate) struct Panel {
    inner: Mutex<Option<Board>>,
    changed: Notify,
}
impl Panel {
    fn with<T>(&self, f: impl FnOnce(&mut Board) -> T) -> Option<T> {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_mut()
            .map(f)
    }
    pub fn attach(&self, setup: Setup, output: Option<mpsc::Sender<Outgoing>>) {
        *self.inner.lock().unwrap_or_else(|e| e.into_inner()) = Some(Board::new(setup, output));
        self.changed.notify_one();
    }
    pub fn clear(&self) {
        *self.inner.lock().unwrap_or_else(|e| e.into_inner()) = None;
        self.changed.notify_one();
    }
    pub fn observe(&self, a: Access) {
        self.with(|b| {
            if a.version >= b.access.version {
                if !a.enabled {
                    b.rows.clear();
                    b.pending = None;
                }
                b.access = a;
            }
        });
        self.changed.notify_one();
    }
    pub fn receive(&self, u: Update<'_>) -> bool {
        let added = self.with(|b| b.push(u, Instant::now())).unwrap_or(false);
        if added {
            self.changed.notify_one()
        }
        added
    }
    pub fn erase(&self, ids: &[i32]) {
        self.with(|b| b.erase(ids));
    }
    pub async fn expire(&self) {
        loop {
            let now = Instant::now();
            let due = self
                .with(|b| {
                    b.expire(now);
                    b.rows.iter().map(|r| r.ends).min()
                })
                .flatten();
            if let Some(at) = due {
                tokio::select! {
                    _=self.changed.notified()=>(),
                    _=tokio::time::sleep_until(at.into())=>(),
                }
            } else {
                self.changed.notified().await
            }
        }
    }
    pub fn enabled(&self) -> bool {
        self.with(|b| b.access.enabled).unwrap_or(false)
    }
    pub fn pending(&self, o: &Outgoing) -> bool {
        self.with(|b| {
            b.expire(Instant::now());
            b.pending == Some(o.token) && b.accepts(&o.action)
        })
        .unwrap_or(false)
    }
    pub fn finish(&self, o: &Outgoing, ok: bool) {
        self.with(|b| {
            if b.pending == Some(o.token) {
                b.pending = None;
                if ok {
                    match o.action {
                        Operation::Send(_) => b.sent = o.token,
                        Operation::Delete(id) => b.erase(&[id]),
                    }
                }
            }
        });
    }
    fn snapshot(&self) -> Option<Snapshot> {
        self.with(|b| {
            if !b.access.enabled {
                return None;
            }
            b.expire(Instant::now());
            Some(Snapshot {
                actor: b.actor,
                moderator: b.moderator,
                free: b.access.free,
                limit: b.limits.chars,
                waiting: b.pending.is_some(),
                delivered: b.sent,
                emoji: b.emoji.clone(),
                rows: b.rows.iter().cloned().collect(),
            })
        })
        .flatten()
    }
    fn submit(&self, action: Operation) -> Option<u64> {
        self.with(|b| {
            let now = Instant::now();
            b.expire(now);
            if !b.accepts(&action) || b.pending.is_some() {
                return None;
            }
            let token = rand::random::<u64>().max(1);
            if let Some(tx) = &b.output {
                tx.try_send(Outgoing { token, action }).ok()?;
                b.pending = Some(token);
            } else {
                b.demo(action, token, now)
            }
            Some(token)
        })
        .flatten()
    }
}
impl Control {
    pub(crate) fn panel(&self) -> &Panel {
        &self.shared.comments
    }
    pub(crate) fn comments(&self) -> Option<Snapshot> {
        if self.stopped() || self.phase() != Phase::Live {
            return None;
        }
        self.panel().snapshot()
    }
    pub(crate) fn comment(&self, action: Operation) -> Option<u64> {
        if self.stopped() || self.phase() != Phase::Live {
            return None;
        }
        self.panel().submit(action)
    }
}
#[cfg(test)]
mod tests;
