use super::*;
pub(super) struct Roster {
    actor: ChatId,
    own: i32,
    version: i32,
    peers: HashMap<ChatId, RoomMember>,
    pub mine: Option<RoomMember>,
    pub self_revision: u64,
    pub dirty: bool,
    pub missing: Vec<i32>,
}
fn route(v: &RoomMember, enabled: bool) -> Source {
    Source {
        id: v.source,
        enabled: enabled && !v.muted_here && !v.muted,
        gain: if v.volume == 0 {
            1.
        } else {
            (v.volume as f32 * 0.0001).clamp(0., 2.)
        },
    }
}
impl Roster {
    pub fn new(actor: ChatId, own: i32, version: i32) -> Self {
        Self {
            actor,
            own,
            version,
            peers: Default::default(),
            mine: None,
            self_revision: 0,
            dirty: false,
            missing: vec![],
        }
    }
    pub fn voices(&self) -> impl Iterator<Item = i32> + '_ {
        self.peers
            .values()
            .filter(|m| !m.muted && m.source != 0)
            .map(|m| m.source)
    }
    pub fn lookup(&mut self, source: i32) {
        if source != 0
            && source != self.own
            && self.missing.len() < 24
            && !self.missing.contains(&source)
            && !self.peers.values().any(|p| p.source == source)
        {
            self.missing.push(source)
        }
    }
    pub fn accept(
        &mut self,
        m: RoomMember,
        left: bool,
        partial: bool,
        ctl: &Control,
        mut update: impl FnMut(Source),
    ) -> Result<()> {
        if m.peer == self.actor {
            if left {
                if m.source == self.own || m.source == 0 {
                    ctl.stop();
                    bail!("Участник вышел из звонка");
                }
                return Ok(());
            }
            if m.source != self.own {
                if self.mine.is_some() && m.mine {
                    ctl.stop();
                    bail!("Подключение изменилось");
                }
                return Ok(());
            }
            if !m.mine || partial {
                if m.muted && !m.can_unmute {
                    ctl.permission(false);
                }
                self.dirty = true;
                return Ok(());
            }
            ctl.permission(!m.muted || m.can_unmute);
            if !m.video && ctl.camera().is_some() {
                ctl.request_camera(false);
            }
            if m.muted && ctl.speaking() {
                ctl.speak(false);
            }
            if self.mine.as_ref().is_none_or(|old| m.hand != old.hand) {
                ctl.raise(m.hand);
            }
            self.self_revision = self.self_revision.wrapping_add(1);
            self.mine = Some(m);
            return Ok(());
        }
        if m.mine || m.source == self.own || m.peer == 0 {
            return Ok(());
        }
        let mut m = m;
        if let Some(old) = self.peers.get(&m.peer) {
            if left && m.source != 0 && m.source != old.source {
                return Ok(());
            }
            if old.source != m.source || left {
                update(route(old, false));
            }
            if partial {
                m.muted_here = old.muted_here;
                m.volume = old.volume;
            }
        } else if partial && !left {
            self.lookup(m.source);
            return Ok(());
        }
        if left || m.source == 0 {
            self.peers.remove(&m.peer);
        } else if self.peers.len() < 1024 || self.peers.contains_key(&m.peer) {
            update(route(&m, true));
            self.peers.insert(m.peer, m);
        }
        Ok(())
    }
    pub fn apply(
        &mut self,
        pulse: RoomPulse,
        ctl: &Control,
        mut update: impl FnMut(Source),
    ) -> Result<()> {
        match pulse.change {
            RoomChange::End => {
                ctl.stop();
                bail!("Видеочат завершён");
            }
            RoomChange::Refresh => self.dirty = true,
            RoomChange::Info(v) => {
                ctl.observe_recording(v.version, v.recording);
                if v.version >= self.version {
                    ctl.allow_camera(v.can_start_video);
                }
                if v.version > self.version.saturating_add(1) {
                    self.dirty = true;
                }
                self.version = self.version.max(v.version)
            }
            RoomChange::Guests {
                changes,
                version,
                versioned,
            } => {
                if versioned && version < self.version {
                    return Ok(());
                }
                if versioned {
                    if version > self.version.saturating_add(1) {
                        self.dirty = true;
                    }
                    self.version = version;
                }
                for (m, left, partial) in changes {
                    self.accept(m, left, partial, ctl, &mut update)?;
                }
            }
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_voice_source_is_authorized_by_the_roster_and_local_mute_survives_a_partial_record()
    -> Result<()> {
        let c = Control::new();
        let mut r = Roster::new(45, 3, 2);
        let member = RoomMember {
            source: 15,
            peer: 51,
            muted_here: true,
            volume: 2500,
            ..Default::default()
        };
        let mut routes = vec![];
        r.accept(member.clone(), false, false, &c, |s| routes.push(s))?;
        r.accept(
            RoomMember {
                muted_here: false,
                ..member.clone()
            },
            false,
            true,
            &c,
            |s| routes.push(s),
        )?;
        assert!(routes.iter().all(|s| !s.enabled));
        r.accept(
            RoomMember {
                muted_here: false,
                source: 33,
                ..member.clone()
            },
            false,
            false,
            &c,
            |s| routes.push(s),
        )?;
        assert!(routes.last().unwrap().enabled);
        assert_eq!(routes.last().unwrap().gain, 0.25);
        r.accept(member, true, false, &c, |_| {
            panic!("late leave removed the new speaker")
        })?;
        assert_eq!(r.peers[&51].source, 33);
        Ok(())
    }
    #[test]
    fn only_a_complete_self_record_for_the_joined_source_may_allow_capture() -> Result<()> {
        let c = Control::new();
        c.set_phase(Phase::Live);
        let mut r = Roster::new(45, 3, 2);
        let own = RoomMember {
            peer: 45,
            source: 3,
            mine: true,
            muted: true,
            can_unmute: true,
            ..Default::default()
        };
        r.accept(own.clone(), false, true, &c, |_| unreachable!())?;
        assert!(!c.can_speak());
        r.accept(own.clone(), false, false, &c, |_| unreachable!())?;
        assert!(c.can_speak() && !c.speaking());
        c.speak(true);
        c.acknowledged(c.intent());
        assert!(c.speaking());
        r.accept(
            RoomMember {
                can_unmute: false,
                ..own.clone()
            },
            false,
            false,
            &c,
            |_| unreachable!(),
        )?;
        assert!(!c.can_speak() && !c.speaking());
        assert!(r.accept(own, true, false, &c, |_| unreachable!()).is_err());
        assert!(c.stopped());
        Ok(())
    }
}
