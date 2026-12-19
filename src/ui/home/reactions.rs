use super::*;
use crate::telegram::ReactionUpdate;
use std::sync::Arc;

mod browser;
mod panel;
mod rules;
mod toolbar;
use browser::{Browser, Page};

#[derive(Default)]
pub(super) struct Reactions {
    rules: Option<rules::Editor>,
    demo_rules: HashMap<ChatId, ReactionRules>,
    panel: Option<Picker>,
    due: Option<(ChatId, Instant)>,
    checking: Option<(Ticket, ChatId)>,
    newer: HashSet<MsgId>,
}
#[derive(Default)]
struct Picker {
    chat: ChatId,
    id: MsgId,
    ticket: Option<Ticket>,
    menu: Option<Arc<ReactionMenu>>,
    error: String,
    search: String,
    large: bool,
    browser: Browser,
    start: Option<Page>,
}
impl Reactions {
    pub(super) fn due(&mut self, ctx: &Context, chat: ChatId) -> bool {
        let now = Instant::now();
        if self.due.is_none_or(|v| v.0 != chat) {
            self.due = Some((chat, now + Duration::from_secs(20)));
        }
        let Some((_, at)) = self.due else {
            return false;
        };
        if self.checking.is_some() {
            return false;
        }
        if at > now {
            ctx.request_repaint_after(at - now);
            return false;
        }
        self.due = Some((chat, now + Duration::from_secs(20)));
        ctx.request_repaint_after_secs(20.);
        true
    }
}
impl Desk {
    pub(super) fn check_reactions(&mut self, chat: ChatId, ids: Vec<MsgId>) {
        if ids.is_empty() || self.reactions.checking.is_some() {
            return;
        }
        let ticket = self.request(Request::ReactionCheck { chat, ids });
        self.reactions.checking = Some((ticket, chat));
        self.reactions.newer.clear();
    }
    pub(super) fn accept_reaction(&mut self, chat: ChatId, mut update: ReactionUpdate) {
        let id = update.id;
        if self.reactions.checking.is_some_and(|(_, c)| c == chat) {
            self.reactions.newer.insert(id);
        }
        let Some(old) = self.histories.get(&chat).and_then(|h| h.get(id)) else {
            return;
        };
        if update.partial {
            for item in &mut update.reactions {
                if item.order.is_none() {
                    item.order = old
                        .reactions
                        .iter()
                        .find(|r| r.key == item.key)
                        .and_then(|r| r.order);
                }
            }
        }
        if old.reactions.as_ref() == update.reactions.as_slice()
            && old.reactions_as_tags == update.tags
            && old.list_reactions == update.can_list
            && update.unread.is_none_or(|v| v == old.attention.reaction)
        {
            return;
        }
        if update.unread == Some(old.attention.reaction) {
            update.unread = None;
        }
        self.unread_reaction(
            chat,
            id,
            update.reactions,
            update.unread,
            update.can_list,
            update.tags,
        );
        if self.active == Some(self.me) && chat == self.me && !self.find.tags.is_empty() {
            self.tags_dirty();
        }
    }
    pub(super) fn dismiss_reactions(&mut self) {
        if let Some(panel) = self.reactions.panel.take() {
            for t in [panel.ticket, panel.browser.ticket].into_iter().flatten() {
                self.cancel_read(t);
            }
        }
    }
    pub(super) fn reset_reactions(&mut self) {
        self.close_reaction_rules();
        self.dismiss_reactions();
        if let Some((t, _)) = self.reactions.checking.take() {
            self.cancel_read(t);
        }
        self.reactions = Reactions::default();
    }
    fn reaction_message(&self, chat: ChatId, id: MsgId, prefs: &Prefs) -> Option<&Message> {
        if prefs.streamer || self.obscured || self.active != Some(chat) || id <= 0 {
            return None;
        }
        let c = self.chats.get(&chat)?;
        if !prefs.show_reactions[c.kind.reaction_slot()] {
            return None;
        }
        let m = self.histories.get(&chat)?.get(id)?;
        if m.meta.pending.is_some()
            || m.service
            || m.media.expiring
            || m.expires
                .is_some_and(|t| t <= chrono::Utc::now().timestamp())
        {
            return None;
        }
        Some(m)
    }
    pub(super) fn open_reactions(&mut self, chat: ChatId, id: MsgId, prefs: &Prefs) {
        if self.reaction_message(chat, id, prefs).is_none() {
            return;
        }
        self.dismiss_reactions();
        let ticket = self.request(Request::ReactionMenu(chat));
        self.reactions.panel = Some(Picker {
            chat,
            id,
            ticket: Some(ticket),
            ..Default::default()
        });
        self.sheet = Sheet::Reactions;
    }
    pub(super) fn quick_react(&mut self, chat: ChatId, id: MsgId, prefs: &Prefs) {
        let key = quick_key(&self.local, prefs);
        self.toggle_reaction(chat, id, key, false, prefs);
    }
    pub(super) fn toggle_reaction(
        &mut self,
        chat: ChatId,
        id: MsgId,
        key: ReactionKey,
        large: bool,
        prefs: &Prefs,
    ) {
        if !key.ordinary() {
            return;
        }
        let Some(m) = self.reaction_message(chat, id, prefs) else {
            return;
        };
        let chosen = m
            .reactions
            .iter()
            .any(|v| v.key == key && v.order.is_some());
        let pending = self
            .pending
            .iter()
            .map(|(&k, q)| (k, q))
            .chain(self.queue.iter().map(|(k, q)| (*k, q)))
            .filter_map(|(ticket, req)| match req {
                Request::Reaction {
                    chat: c,
                    id: i,
                    change,
                } if *c == chat && *i == id && change.key == key => Some((ticket, change.add)),
                _ => None,
            })
            .max_by_key(|v| v.0);
        let add = !pending.map_or(chosen, |v| v.1);
        if add && !self.check_posting(chat, Limit::Reactions, false) {
            return;
        }
        self.request(Request::Reaction {
            chat,
            id,
            change: ReactionChange { key, add, large },
        });
    }
    pub(super) fn handle_reactions(
        &mut self,
        ticket: Ticket,
        req: Request,
        result: Result<Reply, String>,
    ) {
        match req {
            Request::ReactionMenu(chat) => {
                let Some(panel) = self
                    .reactions
                    .panel
                    .as_mut()
                    .filter(|p| p.chat == chat && p.ticket == Some(ticket))
                else {
                    return;
                };
                panel.ticket = None;
                match result {
                    Ok(Reply::ReactionMenu(menu)) => {
                        panel.menu = Some(menu);
                        if let Some(page) = panel.start.take() {
                            self.reaction_page(page);
                        }
                    }
                    Err(e) => panel.error = e,
                    _ => panel.error = "Список реакций недоступен".into(),
                }
            }
            Request::ReactionCheck { chat, ids } => {
                if self.reactions.checking != Some((ticket, chat)) {
                    return;
                }
                self.reactions.checking = None;
                if self.active == Some(chat)
                    && let Ok(Reply::ReactionList(items)) = result
                {
                    for item in items {
                        if ids.contains(&item.id) && !self.reactions.newer.contains(&item.id) {
                            self.accept_reaction(chat, item);
                        }
                    }
                }
                self.reactions.newer.clear();
            }
            Request::Reaction { chat, id, .. } => match result {
                Ok(Reply::ReactionList(items)) => {
                    for item in items.into_iter().filter(|v| v.id == id) {
                        self.accept_reaction(chat, item);
                    }
                }
                Err(e) => self.notify(e),
                _ => {}
            },
            _ => {}
        }
    }
    pub(super) fn demo_reactions(&self, chat: ChatId) -> ReactionMenu {
        let mut m = self.base_reaction_menu(chat);
        if self.reactions.demo_rules.contains_key(&chat) {
            let c = self.demo_config(chat);
            m.entries = c.permitted();
            m.custom = matches!(c.current.allowed, Allowed::All { custom: true });
            m.unique = c.current.unique;
        }
        m
    }
    fn base_reaction_menu(&self, chat: ChatId) -> ReactionMenu {
        let choices = [
            ("❤", "Сердце"),
            ("👍", "Нравится"),
            ("🔥", "Огонь"),
            ("😁", "Улыбка"),
            ("👏", "Аплодисменты"),
            ("🎉", "Праздник"),
            ("🤩", "Восторг"),
            ("💯", "Сто процентов"),
            ("😍", "Влюблённость"),
            ("🥰", "Любовь"),
            ("🤝", "Рукопожатие"),
            ("🙏", "Спасибо"),
            ("🤔", "Размышления"),
            ("👀", "Глаза"),
            ("😱", "Удивление"),
            ("💔", "Разбитое сердце"),
            ("🤣", "Смех"),
            ("😂", "Слёзы радости"),
            ("😢", "Грусть"),
            ("🤯", "Взрыв мозга"),
            ("🥱", "Зевок"),
            ("😎", "Круто"),
            ("🥳", "Вечеринка"),
            ("🍾", "Шампанское"),
            ("🏆", "Кубок"),
            ("⚡", "Молния"),
            ("🫡", "Приветствие"),
            ("🤓", "Очки"),
            ("🌚", "Луна"),
            ("🍓", "Клубника"),
            ("🍌", "Банан"),
            ("☃", "Снеговик"),
            ("💋", "Поцелуй"),
            ("🕊", "Мир"),
            ("🐳", "Кит"),
            ("🦄", "Единорог"),
            ("😇", "Ангел"),
            ("🤗", "Объятия"),
            ("😴", "Сон"),
            ("🤷", "Пожимает плечами"),
        ];
        let tiny = chat == -202;
        let entries = choices
            .into_iter()
            .take(if tiny { 6 } else { 40 })
            .map(|(s, n)| ReactionItem {
                key: s.into(),
                title: n.into(),
                premium: false,
            })
            .collect();
        ReactionMenu {
            entries,
            limit: if tiny { 1 } else { 3 },
            unique: if tiny { 2 } else { 11 },
            premium: !tiny,
            custom: !tiny,
            tags: chat == self.me,
        }
    }
    pub(super) fn demo_react(
        &self,
        chat: ChatId,
        id: MsgId,
        change: &ReactionChange,
    ) -> Result<Reply, String> {
        let m = self
            .histories
            .get(&chat)
            .and_then(|h| h.get(id))
            .ok_or("Сообщение недоступно")?;
        let mut rows = m.reactions.to_vec();
        let chosen = self.demo_reactions(chat).edit(&rows, change)?;
        set_chosen(&mut rows, &chosen);
        Ok(Reply::ReactionList(vec![ReactionUpdate {
            tags: chat == self.me,
            id,
            can_list: true,
            partial: false,
            reactions: rows,
            unread: None,
        }]))
    }
    pub(super) fn preview_reactions(&mut self, scene: &str, prefs: &Prefs) {
        let chat = if scene == "reaction-limit" {
            -202
        } else {
            -201
        };
        self.select(chat);
        let Some(h) = self.histories.get_mut(&chat) else {
            return;
        };
        let Some(id) = h.last_remote().map(|m| m.id) else {
            return;
        };
        h.update(id, |m| {
            m.reactions = vec![
                Reaction {
                    key: "👍".into(),
                    count: 4,
                    order: None,
                },
                Reaction {
                    key: "🔥".into(),
                    count: 3,
                    order: Some(0),
                },
            ]
            .into();
            m.list_reactions = true;
        });
        self.open_reactions(chat, id, prefs);
        if let Some(panel) = self.reactions.panel.as_mut() {
            panel.start = match scene {
                "reaction-sets" => Some(Page::Packs),
                "reaction-custom" => Some(Page::Pack("paperemoji".into())),
                "reaction-recent" => Some(Page::Collection(ReactionSet::Recent)),
                "reaction-top" => Some(Page::Collection(ReactionSet::Top)),
                _ => None,
            };
        }
    }
}

pub(super) fn sample_choices(group: ReactionSet) -> Vec<ReactionKey> {
    let emoji = match group {
        ReactionSet::Top => vec!["🔥", "👍", "😁", "🤩", "❤", "👏", "🎉", "🏆"],
        ReactionSet::Recent => vec!["👍", "🔥", "🤗", "🏆"],
        ReactionSet::Tags => vec!["❤", "👍", "🔥", "🏆", "🎉"],
    };
    let mut out = emoji.into_iter().map(ReactionKey::from).collect::<Vec<_>>();
    out.extend(
        [5001, 5004, 5012, 5018, 4001, 4009]
            .into_iter()
            .map(ReactionKey::Custom),
    );
    out
}

pub(super) fn quick_key(local: &Local, prefs: &Prefs) -> ReactionKey {
    local
        .quick_custom
        .filter(|n| *n != 0)
        .map(ReactionKey::Custom)
        .unwrap_or_else(|| ReactionKey::Emoji(prefs.quick_reaction.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refresh_never_overwrites_a_newer_reaction_update() {
        let mut d = Desk::demo(&Options::parse(["--demo".to_owned()].into_iter()));
        let chat = d.active.unwrap();
        let id = d.histories[&chat].last_remote().unwrap().id;
        d.check_reactions(chat, vec![id]);
        let (ticket, _) = d.reactions.checking.unwrap();
        let update = |count, partial, order| ReactionUpdate {
            tags: false,
            id,
            can_list: true,
            partial,
            unread: None,
            reactions: vec![Reaction {
                key: "🔥".into(),
                count,
                order,
            }],
        };
        d.accept_reaction(chat, update(8, false, Some(7)));
        d.accept_reaction(chat, update(9, true, None));
        d.handle_reactions(
            ticket,
            Request::ReactionCheck {
                chat,
                ids: vec![id],
            },
            Ok(Reply::ReactionList(vec![update(6, false, None)])),
        );
        let row = &d.histories[&chat].get(id).unwrap().reactions[0];
        assert_eq!(row.count, 9);
        assert_eq!(row.order, Some(7));
        assert!(d.reactions.checking.is_none() && d.reactions.newer.is_empty());
    }
    #[test]
    fn double_toggle_makes_distinct_requests_in_order() {
        let p = Prefs::default();
        let mut d = Desk::demo(&Options::parse(["--demo".to_owned()].into_iter()));
        d.preview_reactions("reaction-menu", &p);
        let panel = d.reactions.panel.as_ref().unwrap();
        let (chat, id) = (panel.chat, panel.id);
        d.toggle_reaction(chat, id, "👍".into(), false, &p);
        d.toggle_reaction(chat, id, "👍".into(), false, &p);
        let pending = d
            .queue
            .iter()
            .filter_map(|(_, v)| match v {
                Request::Reaction { change, .. } => Some(change.add),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(pending, [true, false]);
        d.dispatch(&Context::default(), &p, None);
        let rows = &d.histories[&chat].get(id).unwrap().reactions;
        assert_eq!(chosen_reactions(rows), [ReactionKey::from("🔥")]);
        assert_eq!(rows[0].count, 4);
    }
}
