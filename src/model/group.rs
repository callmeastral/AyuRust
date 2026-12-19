use super::*;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct GroupPolicy {
    pub chat: ChatId,
    pub modern: bool,
    pub forum: bool,
    pub public: bool,
    pub defaults: Restrictions,
    pub slow: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupChange {
    Defaults(Restrictions),
    Slow(i32),
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PolicyOp {
    Load(ChatId),
    Apply(GroupPolicy, GroupChange),
}
impl GroupPolicy {
    pub const INTERVALS: &'static [(i32, &'static str)] = &[
        (0, "Выкл."),
        (10, "10 с"),
        (30, "30 с"),
        (60, "1 мин"),
        (300, "5 мин"),
        (900, "15 мин"),
        (3600, "1 ч"),
    ];
    pub fn editable(self, k: Limit) -> bool {
        k.visible(self.forum) && !(self.public && matches!(k, Limit::Pin | Limit::Info))
    }
    pub fn changed(mut self, op: GroupChange) -> Result<Self, &'static str> {
        match op {
            GroupChange::Defaults(denied) => {
                if denied == self.defaults {
                    return Err("Разрешения не изменились");
                }
                if denied.has(Limit::View) {
                    return Err("Нельзя закрыть доступ всем участникам");
                }
                for &k in Limit::ALL {
                    if self.defaults.has(k) != denied.has(k)
                        && !self.editable(k)
                        && !Restrictions::EXTRA.contains(&k)
                    {
                        return Err("Правило недоступно в этой группе");
                    }
                }
                if (denied.has(Limit::Plain) && !denied.has(Limit::Links))
                    || (Restrictions::EXTRA
                        .iter()
                        .any(|&key| self.defaults.has(key) != denied.has(key))
                        && Restrictions::EXTRA
                            .iter()
                            .any(|&key| denied.has(key) != denied.has(Limit::Stickers)))
                {
                    return Err("Проверьте связанные разрешения");
                }
                self.defaults = denied;
            }
            GroupChange::Slow(seconds) => {
                if !self.modern || !Self::INTERVALS.iter().any(|p| p.0 == seconds) {
                    return Err("Интервал недоступен");
                }
                if self.slow == seconds {
                    return Err("Интервал не изменился");
                }
                self.slow = seconds;
            }
        }
        Ok(self)
    }
}

impl Chat {
    pub fn edit_defaults(&self) -> bool {
        self.kind == Kind::Group && !self.left && (self.staff.owner || self.staff.ban)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn default_member_permissions_cannot_restrict_view_or_change_public_locks() {
        let mut g = GroupPolicy {
            chat: -135,
            public: true,
            ..Default::default()
        };
        let default = Restrictions::default();
        for bad in [
            Limit::View,
            Limit::Info,
            Limit::Pin,
            Limit::Topics,
            Limit::Stickers,
            Limit::Plain,
        ] {
            assert!(
                g.changed(GroupChange::Defaults(default.with(&[bad])))
                    .is_err()
            );
        }
        assert!(g.changed(GroupChange::Slow(30)).is_err());
        g.modern = true;
        assert!(g.changed(GroupChange::Slow(2)).is_err());
        let a = g.changed(GroupChange::Slow(60)).unwrap();
        let b = a.changed(GroupChange::Defaults(default.mute())).unwrap();
        assert_eq!(b.slow, 60);
        assert_eq!(b.defaults, default.mute());
        assert_eq!(
            b.changed(GroupChange::Slow(0)).unwrap().defaults,
            default.mute()
        );
    }
}
