use super::*;

#[derive(Default, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum PackTab {
    #[default]
    Installed,
    Archive,
    Featured,
}
impl PackTab {
    pub const ALL: [(Self, &'static str); 3] = [
        (Self::Installed, "Мои"),
        (Self::Archive, "Архив"),
        (Self::Featured, "Популярные"),
    ];
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PackQuery {
    pub emojis: bool,
    pub tab: PackTab,
    pub cursor: i64,
}
#[derive(Default, Debug, Clone)]
pub struct PackPage {
    pub packs: Vec<Pack>,
    pub next: Option<i64>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackAction {
    Install,
    Archive,
    Restore,
    Remove,
}
impl Pack {
    pub fn toggle(&self) -> PackAction {
        if self.installed {
            PackAction::Remove
        } else if self.archived {
            PackAction::Restore
        } else {
            PackAction::Install
        }
    }
    pub fn link(&self) -> Option<String> {
        if self.slug.is_empty()
            || self.slug.len() > 128
            || !self
                .slug
                .bytes()
                .all(|v| v == b'_' || v.is_ascii_alphanumeric())
        {
            return None;
        }
        let command = if self.emojis {
            "addemoji"
        } else {
            "addstickers"
        };
        Some(format!("https://t.me/{command}/{}", self.slug))
    }
}
impl PackAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Install => "Добавить",
            Self::Archive => "В архив",
            Self::Restore => "Вернуть",
            Self::Remove => "Удалить",
        }
    }
    pub fn valid(self, pack: &Pack) -> bool {
        if pack.id == 0 || pack.slug.is_empty() {
            return false;
        }
        match self {
            Self::Install => !pack.installed && !pack.archived,
            Self::Archive => pack.installed && !pack.archived,
            Self::Restore => pack.archived && !pack.installed,
            Self::Remove => pack.installed != pack.archived,
        }
    }
}
#[derive(Debug, Clone)]
pub enum PackCmd {
    List(PackQuery),
    Order {
        emojis: bool,
        base: Vec<i64>,
        order: Vec<i64>,
    },
    Change(Pack, PackAction),
}
impl PackCmd {
    pub fn read(&self) -> bool {
        matches!(self, Self::List(_))
    }
    pub fn emojis(&self) -> bool {
        match self {
            Self::List(q) => q.emojis,
            Self::Order { emojis, .. } => *emojis,
            Self::Change(p, _) => p.emojis,
        }
    }
}
pub fn valid_order(base: &[i64], order: &[i64]) -> bool {
    use std::collections::HashSet;
    if base.len() < 2 || base.len() != order.len() || base == order {
        return false;
    }
    let mut ids: HashSet<i64> = base.iter().copied().collect();
    !ids.contains(&0) && ids.len() == base.len() && order.iter().all(|id| ids.remove(id))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PackArt {
    Thumbnail(PackThumb),
    Emoji(i64),
    Sample(i64),
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PackThumb {
    pub id: i64,
    pub hash: i64,
    pub version: i32,
    pub dc: i32,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reorder_requires_all_distinct_packs_exactly_once() {
        assert!(valid_order(&[-15, 7, 6], &[6, -15, 7]));
        for order in [
            vec![-15, 7, 6],
            vec![7, 7, 6],
            vec![7, 6],
            vec![0, 7, 6],
            vec![-15, 7, 8],
        ] {
            assert!(!valid_order(&[-15, 7, 6], &order));
        }
        assert!(!valid_order(&[0, 2], &[2, 0]));
        assert!(!valid_order(&[1, 2, 1], &[1, 1, 2]));
    }
}
