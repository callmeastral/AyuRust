//! Search and set navigation reuse the regular sticker API, with their own
//! ticket and selection state so the composer does not inherit a reaction.
use super::*;
use crate::telegram::{Pack, Shelf};

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub(super) enum Page {
    #[default]
    All,
    Collection(ReactionSet),
    Packs,
    Pack(String),
    Search(String, i32),
}
impl Page {
    pub(super) fn packs(&self) -> bool {
        matches!(self, Self::Packs | Self::Pack(_) | Self::Search(..))
    }
    pub(super) fn allowed(&self, m: &ReactionMenu) -> bool {
        match self {
            Self::All => true,
            Self::Collection(ReactionSet::Tags) => m.tags,
            Self::Collection(_) => true,
            _ => m.custom && m.limit > 0,
        }
    }
    fn request(&self) -> Option<Request> {
        Some(match self {
            Self::All => return None,
            Self::Collection(set) => Request::ReactionChoices(*set),
            Self::Packs => Request::Stickers(Shelf::Emoji),
            Self::Pack(slug) => Request::Stickers(Shelf::Pack(slug.clone())),
            Self::Search(text, offset) => Request::Stickers(Shelf::Search {
                query: text.clone(),
                emojis: true,
                offset: *offset,
            }),
        })
    }
    pub(super) fn label(&self) -> &'static str {
        match self {
            Self::All => "Все реакции",
            Self::Collection(ReactionSet::Tags) => "Рекомендации",
            Self::Collection(ReactionSet::Recent) => "Недавние",
            Self::Collection(ReactionSet::Top) => "Популярные",
            Self::Packs => "Наборы эмодзи",
            Self::Pack(_) => "Набор",
            Self::Search(..) => "Поиск в Telegram",
        }
    }
}
#[derive(Default)]
pub(super) struct Browser {
    pub page: Page,
    pub title: String,
    pub ticket: Option<Ticket>,
    pub packs: Vec<Pack>,
    pub entries: Vec<ReactionItem>,
    pub error: Option<String>,
    pub next: Option<i32>,
}
impl Desk {
    pub(super) fn reaction_page(&mut self, page: Page) {
        if self.obscured || !matches!(self.sheet, Sheet::Reactions) {
            return;
        }
        let Some(panel) = self.reactions.panel.as_mut() else {
            return;
        };
        let Some(menu) = &panel.menu else {
            return;
        };
        if !page.allowed(menu) {
            return;
        }
        if let Page::Search(query, offset) = &page {
            if query.trim().is_empty() || query.chars().count() > 100 {
                return;
            }
            if *offset > 0 {
                if !matches!(&panel.browser.page,Page::Search(old,_)if query==old)
                    || panel.browser.next != Some(*offset)
                    || panel.browser.ticket.is_some()
                {
                    return;
                }
            } else {
                panel.browser = Browser {
                    ticket: panel.browser.ticket,
                    ..Default::default()
                };
            }
            panel.search = query.clone();
        } else {
            panel.browser = Browser {
                ticket: panel.browser.ticket,
                ..Default::default()
            };
            panel.search.clear();
        }
        let old = panel.browser.ticket.take();
        panel.browser.page = page.clone();
        panel.browser.error = None;
        if let Some(t) = old {
            self.cancel_read(t);
        }
        if let Some(req) = page.request() {
            let ticket = self.request(req);
            if let Some(panel) = self.reactions.panel.as_mut() {
                panel.browser.ticket = Some(ticket);
            }
        }
    }
    pub(in crate::ui::home) fn reaction_ticket(&self, t: Ticket) -> bool {
        self.reactions
            .panel
            .as_ref()
            .is_some_and(|p| p.browser.ticket == Some(t))
    }
    pub(in crate::ui::home) fn reaction_page_ready(
        &mut self,
        ticket: Ticket,
        result: Result<Reply, String>,
    ) {
        if !self.reaction_ticket(ticket) || self.obscured || !matches!(self.sheet, Sheet::Reactions)
        {
            return;
        }
        let Some(panel) = self.reactions.panel.as_mut() else {
            return;
        };
        let Some(menu) = &panel.menu else {
            return;
        };
        let b = &mut panel.browser;
        b.ticket = None;
        let mut seen: HashSet<_> = b.entries.iter().map(|v| v.key.clone()).collect();
        match result {
            Ok(Reply::ReactionChoices(keys)) if matches!(b.page, Page::Collection(_)) => {
                b.entries = keys
                    .into_iter()
                    .filter(|k| seen.insert(k.clone()))
                    .filter_map(|key| menu.suggestion(key, ""))
                    .collect();
            }
            Ok(Reply::Stickers(page)) if b.page == Page::Packs => {
                let mut slugs = HashSet::new();
                b.packs = page
                    .packs
                    .into_iter()
                    .filter(|s| s.emojis && !s.slug.is_empty() && slugs.insert(s.slug.clone()))
                    .take(500)
                    .collect();
                b.packs.sort_by_key(|s| !s.installed);
            }
            Ok(Reply::Stickers(page)) if b.page.packs() => {
                if let Some(info) = page.info {
                    if !info.emojis
                        || !matches!(&b.page,Page::Pack(slug)if info.slug.eq_ignore_ascii_case(slug))
                    {
                        b.error = Some("Набор изменился".into());
                        return;
                    }
                    b.title = info.title;
                }
                for item in page.items {
                    if b.entries.len() >= 512 {
                        break;
                    }
                    let Some(icon) = item.custom.filter(|v| v.id == item.id && v.id != 0) else {
                        continue;
                    };
                    let key = ReactionKey::Custom(icon.id);
                    if seen.insert(key.clone())
                        && let Some(mut reaction) = menu.suggestion(key, &icon.alt)
                    {
                        if !icon.alt.is_empty() {
                            reaction.title = icon.alt.clone();
                        }
                        b.entries.push(reaction);
                        self.images.remember_icon(icon);
                    }
                }
                b.next = page.next.filter(|n| {
                    b.entries.len() < 512 && matches!(b.page,Page::Search(_,off)if *n>off)
                });
            }
            other => {
                b.error = Some(
                    other
                        .err()
                        .unwrap_or_else(|| "Не удалось загрузить реакции".into()),
                )
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recent_and_pack_requests_track_their_own_tickets_and_stop_on_close() {
        let opts = Options::parse(["--demo".to_owned()].into_iter());
        let mut d = Desk::demo(&opts);
        let prefs = Prefs::default();
        d.preview_reactions("reaction-menu", &prefs);
        let panel = d.reactions.panel.as_ref().unwrap();
        let (id, chat) = (panel.ticket.unwrap(), panel.chat);
        let menu = d.demo_reactions(chat);
        d.handle_reactions(
            id,
            Request::ReactionMenu(chat),
            Ok(Reply::ReactionMenu(Arc::new(menu))),
        );
        d.reaction_page(Page::Collection(ReactionSet::Recent));
        let recent = d.reactions.panel.as_ref().unwrap().browser.ticket.unwrap();
        d.reaction_page(Page::Packs);
        let packs = d.reactions.panel.as_ref().unwrap().browser.ticket.unwrap();
        assert_ne!(recent, packs);
        assert!(!d.queue.iter().any(|(t, _)| *t == recent));
        d.reaction_page_ready(recent, Ok(Reply::ReactionChoices(vec!["🔥".into()])));
        assert!(
            d.reaction_ticket(packs)
                && d.reactions
                    .panel
                    .as_ref()
                    .unwrap()
                    .browser
                    .entries
                    .is_empty()
        );
        let mut collection = stickers::demo::collection(&Shelf::Emoji, &HashSet::new());
        collection.packs.push(collection.packs[0].clone());
        d.reaction_page_ready(packs, Ok(Reply::Stickers(collection)));
        assert_eq!(d.reactions.panel.as_ref().unwrap().browser.packs.len(), 1);
        d.reaction_page(Page::Pack("paperemoji".into()));
        let active = d.reactions.panel.as_ref().unwrap().browser.ticket.unwrap();
        d.dismiss_reactions();
        assert!(!d.queue.iter().any(|(t, _)| *t == active));
        d.reaction_page_ready(active, Err("late".into()));
        assert!(d.reactions.panel.is_none());
    }
}
