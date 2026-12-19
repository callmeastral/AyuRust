use super::*;
use crate::telegram::{ANONYMOUS_SAVED, SavedOffset, saved_source};
mod panel;
mod tags;

#[derive(Default)]
pub(super) struct Browser {
    tags: tags::Picker,
    rows: Vec<Chat>,
    selected: Vec<usize>,
    cursors: HashSet<SavedOffset>,
    next: Option<SavedOffset>,
    query: String,
    error: String,
    loading: Option<Ticket>,
    pin: Option<Ticket>,
    demo: HashMap<MsgId, ChatId>,
    pinned: Vec<ChatId>,
}
impl Browser {
    fn filter(&mut self) {
        let q = self.query.trim().to_lowercase();
        self.selected.clear();
        self.selected.extend(
            self.rows
                .iter()
                .enumerate()
                .filter_map(|(i, c)| (q.is_empty() || c.search_key.contains(&q)).then_some(i)),
        );
    }
    pub fn demo_peer(&self, id: MsgId, me: ChatId) -> ChatId {
        self.demo.get(&id).copied().unwrap_or(me)
    }
    pub fn demo_add(&mut self, id: MsgId, source: ChatId) {
        self.demo.insert(id, source);
    }
    pub fn demo_pin(&mut self, id: ChatId, on: bool) -> Result<Reply, String> {
        self.pinned.retain(|&v| v != id);
        if on {
            self.pinned.insert(0, id);
        }
        Ok(Reply::Done)
    }
    pub fn seed(&mut self, messages: &mut [Message], me: ChatId, chats: &HashMap<ChatId, Chat>) {
        const CITY: ChatId = -1_000_000_000_401;
        let sources = [me, -201, 101, CITY, 102, ANONYMOUS_SAVED, -202, 103];
        self.tags.seed(messages);
        let examples = [
            "Взять в дорогу зарядку, билеты и наушники",
            "Финал макета ждём к пятнице",
            "Встречаемся у озера в субботу в 18:30",
            "Выставка городских фотографий откроется в мае",
            "Выложил фотографии с поездки",
            "Увидимся на открытии мастерской",
            "Сбор у моста, начало маршрута в 9:00",
            "Кофейня рядом с городской библиотекой",
        ];
        for (i, m) in messages.iter_mut().rev().enumerate() {
            let index = i % sources.len();
            let id = sources[index];
            self.demo_add(m.id, id);
            if i < examples.len() {
                m.text = examples[i].into();
            }
            if id != me {
                m.forward = saved_source(id, me, chats.get(&id)).title.into();
            }
        }
        self.pinned = vec![me, -201];
    }
}

impl Desk {
    pub(super) fn demo_saved_dialogs(&self, offset: Option<SavedOffset>) -> Result<Reply, String> {
        let mut seen = HashSet::new();
        let mut rows = Vec::new();
        let now = chrono::Utc::now().timestamp();
        if let Some(h) = self.histories.get(&self.me) {
            for m in h.iter().rev() {
                let id = self.saves.demo_peer(m.id, self.me);
                if m.id <= 0 || m.expires.is_some_and(|t| t <= now) || !seen.insert(id) {
                    continue;
                }
                let mut c = saved_source(id, self.me, self.chats.get(&id));
                c.last_id = m.id;
                c.time = m.time;
                c.preview = m.body_preview();
                c.preview_source = PreviewSource::from(m);
                c.pinned = self.saves.pinned.contains(&id);
                c.preview_expires = m.expires;
                rows.push(c);
            }
        }
        rows.sort_by_key(|c| {
            self.saves
                .pinned
                .iter()
                .position(|v| *v == c.id)
                .unwrap_or(usize::MAX)
        });
        if let Some(v) = offset {
            let skip = rows
                .iter()
                .position(|row| row.id == v.peer)
                .map_or(rows.len(), |i| i + 1);
            rows.drain(..skip);
        }
        Ok(Reply::SavedDialogs { rows, next: None })
    }
    pub(super) fn open_saved_browser(&mut self, prefs: &Prefs) {
        if prefs.streamer || self.active != Some(self.me) {
            return;
        }
        self.sheet = Sheet::SavedDialogs;
        self.saves.query.clear();
        self.fetch_saved(false);
    }
    pub(super) fn close_saved_browser(&mut self) {
        if let Some(ticket) = self.saves.loading.take() {
            self.cancel_read(ticket);
        }
        if !self.saves.rows.is_empty() {
            self.saves.rows.clear();
            self.saves.selected.clear();
        }
        self.saves.query.clear();
        self.saves.cursors.clear();
        self.saves.error.clear();
        self.saves.next = None;
    }
    fn fetch_saved(&mut self, append: bool) {
        if let Some(ticket) = self.saves.loading.take() {
            self.cancel_read(ticket);
        }
        if !append {
            self.saves.cursors.clear();
            self.saves.next = None;
            self.saves.rows.clear();
            self.saves.selected.clear();
        }
        self.saves.error.clear();
        self.saves.loading = Some(self.request(Request::SavedDialogs(self.saves.next)));
    }
    pub(super) fn refresh_saved(&mut self) {
        if matches!(self.sheet, Sheet::SavedDialogs) && self.active == Some(self.me) {
            self.fetch_saved(false);
        }
    }
    pub(super) fn saved_ready(
        &mut self,
        ticket: Ticket,
        result: Result<Reply, String>,
        prefs: &Prefs,
    ) {
        if self.saves.loading != Some(ticket) {
            return;
        }
        self.saves.loading = None;
        if prefs.streamer
            || !matches!(self.sheet, Sheet::SavedDialogs)
            || self.active != Some(self.me)
        {
            return;
        }
        match result {
            Ok(Reply::SavedDialogs { rows, next }) => {
                let h = self.histories.get(&self.me);
                let mut ids: HashSet<_> = self.saves.rows.iter().map(|c| c.id).collect();
                let now = chrono::Utc::now().timestamp();
                for mut c in rows {
                    if c.id == 0 || c.last_id <= 0 || !ids.insert(c.id) {
                        continue;
                    }
                    if c.preview_expires.is_some_and(|at| at <= now)
                        || h.is_some_and(|v| v.deleted.contains(&c.last_id))
                    {
                        c.preview.clear();
                        c.preview_expires = None;
                    }
                    self.saves.rows.push(c);
                }
                self.saves.next = next.filter(|v| self.saves.cursors.insert(*v));
                self.saves.filter();
            }
            Err(e) => self.saves.error = e,
            _ => {}
        }
    }
    fn pin_saved(&mut self, chat: ChatId, on: bool) {
        if self.saves.pin.is_some()
            || !matches!(self.sheet, Sheet::SavedDialogs)
            || self.active != Some(self.me)
            || !self
                .saves
                .rows
                .iter()
                .any(|v| v.id == chat && v.pinned != on)
        {
            return;
        }
        self.saves.pin = Some(self.request(Request::SavedPin(chat, on)));
    }
    pub(super) fn saved_pin_ready(&mut self, ticket: Ticket, result: Result<Reply, String>) {
        if self.saves.pin != Some(ticket) {
            return;
        }
        self.saves.pin = None;
        if let Err(why) = result {
            self.notify(why);
            return;
        }
        self.refresh_saved();
    }
    pub(super) fn browse_source(&mut self, id: ChatId, title: String) {
        if id == 0 || self.active != Some(self.me) {
            return;
        }
        self.sheet = Sheet::None;
        if !matches!(self.side, Side::Search | Side::Media) {
            self.open_side(Side::Search);
        }
        self.find.saved = Some((id, title));
        self.focus_find = false;
        self.perform_find(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saving_source_pin_cannot_modify_original_chat_or_survive_the_wrong_page() {
        let mut d = Desk::demo(&Options::parse(["--demo".to_string()].into_iter()));
        let p = Prefs::default();
        let ctx = Context::default();
        d.select(d.me);
        let before = d.chats[&102].pinned;
        d.open_saved_browser(&p);
        let stale = d.saves.loading.unwrap();
        d.refresh_saved();
        d.saved_ready(stale, Err("Поздний ответ".into()), &p);
        assert!(d.saves.error.is_empty());
        d.dispatch(&ctx, &p, None);
        assert_eq!(d.saves.rows.len(), 8);
        assert!(d.saves.rows.iter().all(|v| !v.preview.starts_with("Вы:")));
        d.pin_saved(102, true);
        d.pin_saved(102, true);
        assert_eq!(
            d.queue
                .iter()
                .filter(|(_, r)| matches!(r, Request::SavedPin(102, true)))
                .count(),
            1
        );
        d.dispatch(&ctx, &p, None);
        assert_eq!(d.saves.rows[0].id, 102);
        assert!(d.saves.rows[0].pinned);
        assert_eq!(d.chats[&102].pinned, before);
        d.sheet = Sheet::None;
        d.close_saved_browser();
        assert!(d.saves.rows.is_empty());
    }
}
