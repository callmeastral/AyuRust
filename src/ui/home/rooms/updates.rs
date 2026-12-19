use super::*;
#[derive(Default)]
pub(super) struct Changes {
    pub(super) ended: Option<i64>,
    received_roster: bool,
    queued: Vec<RoomChange>,
    missing: Option<Instant>,
    refresh: Option<Instant>,
    throttle: Option<Instant>,
}
impl Changes {
    pub(super) fn loaded(&mut self) {
        self.received_roster = false;
        self.queued.clear();
        self.missing = None;
        self.ended = None;
        self.throttle = Some(Instant::now() + Duration::from_secs(3));
    }
    pub(super) fn deadline(&self) -> Option<Instant> {
        self.missing.into_iter().chain(self.refresh).min()
    }
    pub(super) fn reset_wait(&mut self) {
        self.missing = None;
        self.refresh = None;
        self.queued.clear();
    }
    pub(super) fn refetch(&mut self) {
        let due = Instant::now() + Duration::from_millis(400);
        self.refresh
            .get_or_insert(self.throttle.map_or(due, |last| last.max(due)));
    }
    fn apply(&mut self, p: &mut RoomPage, change: RoomChange) {
        let Some(info) = p.info.as_mut() else { return };
        let version = match &change {
            RoomChange::Info(i) => Some((i.version, false)),
            RoomChange::Guests {
                version,
                versioned: true,
                ..
            } => Some((*version, !self.received_roster)),
            _ => None,
        };
        if let Some((version, first)) = version {
            if version < info.version || version == info.version && !first {
                return;
            }
            if version > info.version.saturating_add(1) {
                if self.queued.len() < 32 {
                    self.queued.push(change);
                }
                self.missing
                    .get_or_insert_with(|| Instant::now() + Duration::from_secs(1));
                return;
            }
            info.version = version;
        }
        match change {
            RoomChange::Info(new) => {
                if new.listeners_hidden && !info.listeners_hidden {
                    p.guests.clear();
                    p.next.clear();
                    self.refetch();
                }
                if info.scheduled != new.scheduled {
                    self.refetch();
                }
                *info = new;
            }
            RoomChange::Guests { changes, .. } => {
                self.received_roster = true;
                for (state, left, partial) in changes {
                    let at = p.guests.iter().position(|g| g.state.peer == state.peer);
                    if left {
                        if let Some(i) = at {
                            p.guests.remove(i);
                            info.count = info.count.saturating_sub(1);
                        }
                    } else if let Some(i) = at
                        && !partial
                    {
                        p.guests[i].state = state;
                    } else {
                        // A min record cannot safely overwrite per-user mute settings.
                        self.refetch();
                    }
                }
            }
            RoomChange::Refresh => self.refetch(),
            RoomChange::End => (),
        }
    }
    fn accept(&mut self, p: &mut RoomPage, change: RoomChange) {
        self.apply(p, change);
        while let Some(version) = p.info.as_ref().map(|i| i.version.saturating_add(1)) {
            let Some(idx) = self.queued.iter().position(|c| match c {
                RoomChange::Info(v) => v.version <= version,
                RoomChange::Guests { version: n, .. } => *n <= version,
                _ => true,
            }) else {
                break;
            };
            let c = self.queued.remove(idx);
            self.apply(p, c);
        }
        if self.queued.is_empty() {
            self.missing = None;
        }
    }
}
impl Desk {
    pub(in crate::ui::home) fn room_event(
        &mut self,
        event: RoomPulse,
        ctx: &Context,
        prefs: &Prefs,
    ) {
        if let Some(s) = self.rooms.live.as_ref().filter(|s| s.join.id == event.id) {
            match &event.change {
                RoomChange::Info(i) => {
                    s.join.control.observe_recording(i.version, i.recording);
                    s.join.control.panel().observe(i.access());
                }
                RoomChange::End => s.join.control.stop(),
                _ => (),
            }
        }
        let owner = event.chat.or_else(|| {
            if matches!(event.change, RoomChange::End) {
                self.rooms
                    .known
                    .iter()
                    .find(|(_, id)| **id == event.id)
                    .map(|(key, _)| *key)
            } else {
                None
            }
        });
        if let Some(chat) = owner {
            match &event.change {
                RoomChange::End if self.rooms.known.get(&chat).is_none_or(|v| *v == event.id) => {
                    self.update_room_mark(chat, None)
                }
                RoomChange::Info(_) => self.update_room_mark(chat, Some(event.id)),
                _ => (),
            }
        }
        if prefs.streamer || self.obscured {
            return;
        }
        let Some(v) = self.rooms.view.as_mut() else {
            return;
        };
        if event.chat.is_some_and(|id| id != v.chat) {
            return;
        }
        if v.page.as_ref().and_then(RoomPage::id) != Some(event.id) {
            if event.chat == Some(v.chat)
                && matches!(event.change, RoomChange::Info(_) | RoomChange::Refresh)
            {
                v.stale = true;
                v.mode = Mode::List;
                v.updates.refetch();
                ctx.request_repaint();
            }
            return;
        }
        let Some(p) = v.page.as_mut() else {
            return;
        };
        if matches!(event.change, RoomChange::End) {
            v.mode = Mode::List;
            v.stale = true;
            v.updates.reset_wait();
            v.updates.ended = Some(event.id);
            p.info = None;
            p.next.clear();
            p.guests.clear();
            v.updates.refetch();
            let chat = v.chat;
            if self.rooms.known.get(&chat) == Some(&event.id) {
                self.update_room_mark(chat, None);
            }
        } else {
            v.updates.accept(p, event.change);
            if let Mode::Confirm(a) = &v.mode {
                let cmd = RoomCmd {
                    chat: p.chat,
                    id: p.id(),
                    action: a.clone(),
                };
                if !cmd.valid(p, chrono::Utc::now().timestamp()) {
                    v.mode = Mode::List;
                }
            }
        }
        ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn out_of_order_updates_wait_for_the_gap_and_do_not_undo_local_mutes() {
        let mut state = Changes::default();
        let s = RoomMember {
            peer: 32,
            muted_here: true,
            ..Default::default()
        };
        let mut page = RoomPage {
            info: Some(RoomInfo {
                id: 19,
                version: 50,
                count: 1,
                ..Default::default()
            }),
            guests: vec![Guest {
                person: Chat::default(),
                state: s.clone(),
            }],
            ..Default::default()
        };
        let info = |version| {
            RoomChange::Info(RoomInfo {
                id: 19,
                version,
                count: 1,
                ..Default::default()
            })
        };
        state.accept(&mut page, info(52));
        assert_eq!(page.info.as_ref().unwrap().version, 50);
        assert!(state.deadline().is_some());
        state.accept(&mut page, info(51));
        assert_eq!(page.info.as_ref().unwrap().version, 52);
        assert!(state.deadline().is_none());
        let change = |v, left, partial| RoomChange::Guests {
            version: v,
            versioned: true,
            changes: vec![(
                RoomMember {
                    muted_here: false,
                    ..s.clone()
                },
                left,
                partial,
            )],
        };
        state.accept(&mut page, change(52, false, true));
        assert!(page.guests[0].state.muted_here);
        state.accept(&mut page, change(52, true, false));
        assert_eq!(page.guests.len(), 1);
        state.accept(&mut page, change(53, true, false));
        assert!(page.guests.is_empty());
        state.accept(&mut page, info(52));
        assert_eq!(page.info.as_ref().unwrap().version, 53);
    }
}
