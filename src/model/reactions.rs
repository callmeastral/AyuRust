use super::*;

#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub enum ReactionKey {
    Emoji(String),
    Custom(i64),
    Paid,
}
impl From<&str> for ReactionKey {
    fn from(v: &str) -> Self {
        Self::Emoji(v.into())
    }
}
impl ReactionKey {
    pub fn label(&self) -> &str {
        match self {
            Self::Emoji(v) => v,
            Self::Custom(_) => "✦",
            Self::Paid => "⭐",
        }
    }
    pub fn ordinary(&self) -> bool {
        match self {
            Self::Emoji(s) => !s.trim().is_empty() && s.len() <= 96,
            Self::Custom(id) => *id != 0,
            Self::Paid => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reaction {
    pub key: ReactionKey,
    pub count: i32,
    pub order: Option<i32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReactionItem {
    pub key: ReactionKey,
    pub title: String,
    pub premium: bool,
}
#[derive(Clone, Debug)]
pub struct ReactionMenu {
    pub entries: Vec<ReactionItem>,
    pub limit: usize,
    pub unique: usize,
    pub premium: bool,
    pub custom: bool,
    pub tags: bool,
}
#[derive(Clone, Debug)]
pub struct ReactionChange {
    pub key: ReactionKey,
    pub add: bool,
    pub large: bool,
}
pub fn chosen_reactions(current: &[Reaction]) -> Vec<ReactionKey> {
    let mut ordered = current
        .iter()
        .filter_map(|v| Some((v.order?, &v.key)))
        .filter(|(_, k)| k.ordinary())
        .collect::<Vec<_>>();
    ordered.sort_by_key(|v| v.0);
    let mut out = Vec::with_capacity(ordered.len());
    for (_, key) in ordered {
        if !out.contains(key) {
            out.push(key.clone());
        }
    }
    out
}
impl ReactionMenu {
    pub fn edit(
        &self,
        current: &[Reaction],
        change: &ReactionChange,
    ) -> Result<Vec<ReactionKey>, &'static str> {
        let key = &change.key;
        if !key.ordinary() {
            return Err("Эту реакцию нельзя выбрать");
        }
        let mut chosen = chosen_reactions(current);
        if !change.add {
            chosen.retain(|v| v != key);
            return Ok(chosen);
        }
        if chosen.contains(key) {
            return Ok(chosen);
        }
        if self.tags && !self.premium {
            return Err("Для меток в «Избранном» нужен Premium");
        }
        if self.limit == 0 {
            return Err("Здесь нельзя ставить реакции");
        }
        if let Some(entry) = self.entries.iter().find(|v| &v.key == key) {
            if entry.premium && !self.premium {
                return Err("Эта реакция доступна с Premium");
            }
        } else if let ReactionKey::Custom(_) = key {
            if !self.custom || !self.premium {
                return Err("Эта реакция здесь недоступна");
            }
        } else {
            return Err("В этом чате нет такой реакции");
        }
        chosen.push(key.clone());
        if chosen.len() > self.limit {
            chosen.drain(..chosen.len() - self.limit);
        }
        // An existing choice can disappear as the oldest selection is evicted.
        let mut distinct = HashSet::new();
        for item in current {
            if item.key.ordinary() && item.count > i32::from(item.order.is_some()) {
                distinct.insert(&item.key);
            }
        }
        distinct.extend(chosen.iter());
        if distinct.len() > self.unique && !current.iter().any(|v| v.count > 0 && v.key == *key) {
            return Err("Лимит разных реакций исчерпан. Выберите одну из существующих");
        }
        Ok(chosen)
    }
}

pub fn set_chosen(rows: &mut Vec<Reaction>, chosen: &[ReactionKey]) {
    for v in rows.iter_mut().filter(|v| v.key.ordinary()) {
        let index = chosen.iter().position(|k| k == &v.key).map(|i| i as i32);
        v.count = v
            .count
            .saturating_add(i32::from(index.is_some()) - i32::from(v.order.is_some()));
        v.order = index;
    }
    rows.retain(|v| v.count > 0);
    for (i, key) in chosen.iter().enumerate() {
        if key.ordinary() && !rows.iter().any(|v| v.key == *key) {
            rows.push(Reaction {
                key: key.clone(),
                count: 1,
                order: Some(i as i32),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn menu() -> ReactionMenu {
        ReactionMenu {
            entries: ["❤", "👍", "🔥", "👀"]
                .map(|s| ReactionItem {
                    key: s.into(),
                    title: String::new(),
                    premium: s == "👀",
                })
                .to_vec(),
            limit: 2,
            unique: 5,
            premium: false,
            custom: false,
            tags: false,
        }
    }
    fn add(key: ReactionKey) -> ReactionChange {
        ReactionChange {
            key,
            add: true,
            large: false,
        }
    }
    #[test]
    fn oldest_is_evicted_first_and_only_mine_changes() {
        let mut rows = vec![
            Reaction {
                key: "👍".into(),
                count: 1,
                order: Some(22),
            },
            Reaction {
                key: "❤".into(),
                count: 3,
                order: Some(8),
            },
        ];
        let m = menu();
        let pick = m.edit(&rows, &add("🔥".into())).unwrap();
        assert_eq!(pick, vec![ReactionKey::from("👍"), ReactionKey::from("🔥")]);
        set_chosen(&mut rows, &pick);
        assert_eq!(rows[1].count, 2);
        assert_eq!(rows[1].order, None);
        assert_eq!(rows[0].order, Some(0));
        let remove = ReactionChange {
            key: "👍".into(),
            add: false,
            large: false,
        };
        let pick = m.edit(&rows, &remove).unwrap();
        set_chosen(&mut rows, &pick);
        assert_eq!(rows.len(), 2);
        assert_eq!(chosen_reactions(&rows), vec![ReactionKey::from("🔥")]);
        assert_eq!(rows[1].count, 1);
    }
    #[test]
    fn unique_limit_counts_keys_after_replacing_existing_choice() {
        let mut m = menu();
        m.limit = 1;
        m.unique = 1;
        let mut rows = vec![Reaction {
            key: "🔥".into(),
            count: 1,
            order: Some(3),
        }];
        assert!(m.edit(&rows, &add("❤".into())).is_ok());
        rows[0].count += 1;
        assert!(m.edit(&rows, &add("❤".into())).is_err());
        assert!(m.edit(&rows, &add("🔥".into())).is_ok());
    }
    #[test]
    fn never_spend_stars_or_conflate_custom_reactions() {
        let mut m = menu();
        assert!(m.edit(&[], &add("👀".into())).is_err());
        m.premium = true;
        m.custom = true;
        let mut rows = vec![Reaction {
            key: ReactionKey::Paid,
            count: 30,
            order: Some(0),
        }];
        assert!(m.edit(&rows, &add(ReactionKey::Paid)).is_err());
        for id in [15, 19] {
            let pick = m.edit(&rows, &add(ReactionKey::Custom(id))).unwrap();
            set_chosen(&mut rows, &pick);
        }
        assert_eq!(rows[0].count, 30);
        assert_eq!(
            chosen_reactions(&rows),
            vec![ReactionKey::Custom(15), ReactionKey::Custom(19)]
        );
        assert!(m.edit(&rows, &add(ReactionKey::Custom(0))).is_err());
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ReactionSet {
    Top,
    Recent,
    Tags,
}
impl ReactionMenu {
    /// Filter a global list against this dialog's rules. The user may
    /// remove their previous choice even when it is no longer available.
    pub fn suggestion(&self, key: ReactionKey, alt: &str) -> Option<ReactionItem> {
        if !key.ordinary() {
            return None;
        }
        if let Some(item) = self.entries.iter().find(|item| item.key == key) {
            return Some(item.clone());
        }
        if self.custom && matches!(key, ReactionKey::Custom(_)) {
            return Some(ReactionItem {
                key,
                premium: true,
                title: if alt.is_empty() {
                    "Эмодзи из набора".to_string()
                } else {
                    alt.to_string()
                },
            });
        }
        None
    }
}
