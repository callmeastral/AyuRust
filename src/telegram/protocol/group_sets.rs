//! The group association and an account subscription to a pack are independent.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AttachedSet {
    pub chat: ChatId,
    pub id: i64,
    pub emojis: bool,
}

#[derive(Clone, Debug, Default)]
pub struct GroupSets {
    pub chat: ChatId,
    pub can_manage: bool,
    pub set_stickers: bool,
    pub level: i32,
    pub needed: i32,
    pub stickers: Option<Pack>,
    pub emoji: Option<Pack>,
    pub choices: Vec<Pack>,
}
impl GroupSets {
    pub fn get(&self, emojis: bool) -> Option<&Pack> {
        if emojis {
            self.emoji.as_ref()
        } else {
            self.stickers.as_ref()
        }
    }
    pub fn selected(&self, emojis: bool) -> Option<AttachedSet> {
        self.get(emojis).map(|p| AttachedSet {
            chat: self.chat,
            id: p.id,
            emojis,
        })
    }
    pub fn editable(&self, emojis: bool, remove: bool) -> bool {
        self.can_manage
            && if emojis {
                self.level >= self.needed || remove && self.emoji.is_some()
            } else {
                self.set_stickers
            }
    }
}

#[derive(Clone, Debug)]
pub enum GroupSetAction {
    Load,
    Inspect {
        slug: String,
        expected: Option<i64>,
    },
    Apply {
        previous: Option<i64>,
        next: Option<Pack>,
    },
}
#[derive(Clone, Debug)]
pub struct GroupSetCmd {
    pub chat: ChatId,
    pub emojis: bool,
    pub action: GroupSetAction,
}
impl GroupSetCmd {
    pub fn read(&self) -> bool {
        !matches!(self.action, GroupSetAction::Apply { .. })
    }
    pub fn valid(&self, page: &GroupSets) -> bool {
        if page.chat != self.chat {
            return false;
        }
        let GroupSetAction::Apply { previous, next } = &self.action else {
            return false;
        };
        if !page.editable(self.emojis, next.is_none())
            || page.get(self.emojis).map(|p| p.id) != *previous
        {
            return false;
        }
        if let Some(p) = next {
            p.emojis == self.emojis
                && p.id != 0
                && Some(p.id) != *previous
                && p.count > 0
                && p.link().is_some()
        } else {
            previous.is_some()
        }
    }
}

pub fn pack_slug(raw: &str, emojis: bool) -> Option<String> {
    let value = raw.trim();
    if value.is_empty() || value.len() > 512 || value.chars().any(char::is_control) {
        return None;
    }
    let command = if emojis { "addemoji" } else { "addstickers" };
    let name = if value.contains('/') || value.contains(':') {
        let url = if value.starts_with("t.me/") || value.starts_with("telegram.me/") {
            url::Url::parse(&format!("https://{value}")).ok()?
        } else {
            url::Url::parse(value).ok()?
        };
        if !url.username().is_empty()
            || url.password().is_some()
            || url.port().is_some()
            || url.fragment().is_some()
        {
            return None;
        }
        match (url.scheme(), url.host_str()) {
            ("https" | "http", Some("t.me" | "telegram.me")) => {
                let path = url.path().trim_end_matches('/').strip_prefix('/')?;
                let (prefix, name) = path.split_once('/')?;
                if prefix != command {
                    return None;
                }
                name.to_string()
            }
            ("tg", Some(op)) if op == command && matches!(url.path(), "" | "/") => {
                let mut names = url.query_pairs().filter(|(k, _)| k == "set");
                let v = names.next()?.1.into_owned();
                if names.next().is_some() {
                    return None;
                }
                v
            }
            _ => return None,
        }
    } else {
        value.to_string()
    };
    (!name.is_empty()
        && name.len() <= 128
        && name.bytes().all(|v| v == b'_' || v.is_ascii_alphanumeric()))
    .then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pack(id: i64, emojis: bool) -> Pack {
        Pack {
            id,
            emojis,
            count: 10,
            slug: "Test_Set".into(),
            title: "Test".into(),
            art: None,
            installed: false,
            archived: false,
        }
    }
    #[test]
    fn set_choice_requires_membership_rights_and_an_unchanged_group() {
        let mut page = GroupSets {
            chat: -1,
            can_manage: true,
            set_stickers: true,
            level: 3,
            needed: 4,
            emoji: Some(pack(10, true)),
            ..Default::default()
        };
        let mut change = GroupSetCmd {
            chat: -1,
            emojis: true,
            action: GroupSetAction::Apply {
                previous: Some(10),
                next: Some(pack(12, true)),
            },
        };
        assert!(!change.valid(&page));
        page.level = 4;
        assert!(change.valid(&page));
        page.chat = -4;
        assert!(!change.valid(&page));
        page.chat = -1;
        page.emoji = Some(pack(22, true));
        assert!(!change.valid(&page));
        page.emoji = Some(pack(10, true));
        page.can_manage = false;
        assert!(!change.valid(&page));
        page.can_manage = true;
        change.action = GroupSetAction::Apply {
            previous: Some(10),
            next: Some(pack(8, false)),
        };
        assert!(!change.valid(&page));
        change.action = GroupSetAction::Apply {
            previous: Some(10),
            next: None,
        };
        assert!(change.valid(&page));
        change.emojis = false;
        assert!(!change.valid(&page));
        change.action = GroupSetAction::Apply {
            previous: None,
            next: Some(pack(8, false)),
        };
        assert!(change.valid(&page));
        page.set_stickers = false;
        assert!(!change.valid(&page));
    }
    #[test]
    fn links_only_resolve_the_expected_set_type_and_never_open_a_browser() {
        for s in [
            "Set_42",
            " t.me/addemoji/Set_42/ ",
            "https://telegram.me/addemoji/Set_42?from=app",
            "tg://addemoji?set=Set_42",
        ] {
            assert_eq!(pack_slug(s, true).as_deref(), Some("Set_42"));
        }
        for s in [
            "",
            "@username",
            "https://t.me.evil.test/addemoji/Test",
            "tg://addemoji?set=x&set=y",
            "https://t.me/addstickers/X",
            "https://t.me/addemoji/a/b",
            "https://user@t.me/addemoji/a",
            "https://t.me/addemoji/a%2Fb",
        ] {
            assert!(pack_slug(s, true).is_none(), "{s}");
        }
        assert!(pack_slug("t.me/addstickers/Fox", false).is_some());
    }
}
