use super::*;
use crate::telegram::{InlinePage, InlineResult, InlineSearch, InlineSend, valid_bot_name};
mod panel;

#[derive(Default)]
pub(super) struct Inline {
    open: bool,
    pub(super) demo_review: bool,
    origin: ChatId,
    chat: Option<ChatId>,
    bot: Option<ChatId>,
    targets: Vec<InlineTarget>,
    filter: String,
    username: String,
    query: String,
    original: Option<String>,
    topic: Option<MsgId>,
    reply: ReplyTarget,
    silent: bool,
    ticket: Option<Ticket>,
    sending: Option<Ticket>,
    error: String,
    owner: Option<Chat>,
    next: Option<String>,
    gallery: bool,
    pm: Option<(String, String)>,
    items: Vec<InlineResult>,
    selected: Option<usize>,
    nonce: i64,
    retries: HashMap<usize, i64>,
    images: HashMap<usize, TextureHandle>,
    thumbnails: HashMap<Ticket, usize>,
    failed: HashSet<usize>,
    focus: bool,
    turn: u64,
}

fn allowed(c: &Chat, bot: Option<ChatId>, targets: &[InlineTarget]) -> bool {
    if c.locked || c.left || c.denies(Limit::Inline) {
        return false;
    }
    targets.is_empty()
        || targets.iter().any(|target| match target {
            InlineTarget::User => matches!(c.kind, Kind::User | Kind::Saved),
            InlineTarget::Bot => c.kind == Kind::Bot,
            InlineTarget::SameBot => Some(c.id) == bot,
            InlineTarget::Group => c.kind == Kind::Group && c.id > -1_000_000_000_000,
            InlineTarget::Supergroup => c.kind == Kind::Group && c.id < -1_000_000_000_000,
            InlineTarget::Channel => c.kind == Kind::Channel,
        })
}
fn parse(d: &Draft) -> Option<(&str, &str)> {
    if !d.files.is_empty() || d.edit.is_some() || !d.entities.is_empty() {
        return None;
    }
    let (name, query) = d.text.strip_prefix('@')?.split_once(' ')?;
    if !valid_bot_name(name)
        || name.starts_with('@')
        || query.contains(['\r', '\n'])
        || query.chars().count() > 256
    {
        return None;
    }
    Some((name, query))
}

impl Desk {
    pub(super) fn has_inline_query(&self) -> bool {
        parse(&self.draft).is_some_and(|(name, _)| {
            name.as_bytes()
                .last_chunk::<3>()
                .is_some_and(|tail| tail.eq_ignore_ascii_case(b"bot"))
                || self.has_inline_bot(name)
        })
    }
    pub(super) fn open_inline(&mut self, chat: ChatId, prefs: &Prefs) {
        if !self.check_posting(chat, Limit::Inline, false) {
            return;
        }
        if prefs.streamer
            || self.active != Some(chat)
            || !self.thread_writable(chat)
            || self.draft.edit.is_some()
        {
            return;
        }
        self.clear_inline();
        let pair = parse(&self.draft);
        let mut username = String::new();
        let mut query = String::new();
        if let Some((name, q)) = pair {
            username = name.to_string();
            query = q.to_string();
        } else if let Some(c) = self.chats.get(&chat).filter(|c| c.kind == Kind::Bot) {
            username = c.username.clone();
        }
        self.inline = Inline {
            open: true,
            origin: chat,
            chat: Some(chat),
            username,
            query,
            original: pair.map(|_| self.draft.text.clone()),
            topic: self.threads.current.as_ref().map(|v| v.top),
            reply: self.reply_target(chat),
            silent: self.draft.silent || prefs.silent,
            focus: true,
            ..Default::default()
        };
        self.sheet = Sheet::Inline;
    }
    pub(super) fn inline_button(
        &mut self,
        chat: ChatId,
        id: MsgId,
        query: String,
        same: bool,
        targets: Vec<InlineTarget>,
    ) {
        let Some(m) = self.histories.get(&chat).and_then(|h| h.get(id)) else {
            return;
        };
        let bot = m.meta.via_bot.unwrap_or(m.sender);
        if bot <= 0 || self.active != Some(chat) {
            self.notify("У сообщения нет доступного бота");
            return;
        }
        let username = self
            .chats
            .get(&bot)
            .map(|c| c.username.clone())
            .unwrap_or_default();
        if same
            && !self
                .chats
                .get(&chat)
                .is_some_and(|c| allowed(c, Some(bot), &targets) && self.thread_writable(chat))
        {
            self.notify("Поиск бота недоступен в этом чате");
            return;
        }
        self.clear_inline();
        self.inline = Inline {
            open: true,
            origin: chat,
            chat: same.then_some(chat),
            bot: Some(bot),
            username,
            query,
            targets,
            topic: self.threads.current.as_ref().map(|t| t.top),
            reply: self.reply_target(chat),
            silent: self.draft.silent,
            focus: true,
            ..Default::default()
        };
        self.sheet = Sheet::Inline;
    }
    fn abort_list(&mut self) {
        if let Some(t) = self.inline.ticket.take() {
            self.cancel_read(t);
        }
        let old = std::mem::take(&mut self.inline.thumbnails);
        for t in old.keys() {
            self.cancel_read(*t);
        }
        let v = &mut self.inline;
        v.owner = None;
        v.selected = None;
        v.retries.clear();
        v.images.clear();
        v.failed.clear();
        v.items.clear();
        v.error.clear();
        v.pm = None;
        v.next = None;
        v.turn = v.turn.wrapping_add(1);
    }
    pub(super) fn clear_inline(&mut self) {
        if !self.inline.open {
            return;
        }
        self.abort_list();
        self.inline = Inline::default();
    }
    pub(super) fn run_inline(&mut self, more: bool) {
        if !matches!(self.sheet, Sheet::Inline) || self.inline.sending.is_some() {
            return;
        }
        let Some(chat) = self.inline.chat else {
            return;
        };
        if !self
            .chats
            .get(&chat)
            .is_some_and(|c| allowed(c, self.inline.bot, &self.inline.targets))
        {
            self.inline.error = "В выбранном чате больше нельзя писать".into();
            return;
        }
        if !more {
            self.abort_list();
        }
        let v = &self.inline;
        let offset = if more {
            let Some(s) = v
                .next
                .as_ref()
                .filter(|_| v.ticket.is_none() && v.items.len() < 300)
            else {
                return;
            };
            s.clone()
        } else {
            String::new()
        };
        let req = InlineSearch {
            chat,
            bot: v.bot.or_else(|| v.owner.as_ref().map(|c| c.id)),
            username: v.username.trim().to_owned(),
            query: v.query.clone(),
            offset,
        };
        if !req.valid() {
            self.inline.error = "Проверьте имя бота и запрос до 256 символов".into();
            return;
        }
        self.inline.error.clear();
        self.inline.ticket = Some(self.request(Request::InlineSearch(req)));
    }
    fn inline_arrived(&mut self, page: InlinePage, ctx: &Context) {
        let v = &mut self.inline;
        if v.bot
            .or_else(|| v.owner.as_ref().map(|c| c.id))
            .is_some_and(|id| id != page.bot.id)
        {
            v.error = "Изменился бот. Повторите поиск".into();
            return;
        }
        v.owner = Some(page.bot);
        v.next = page.next;
        v.gallery = page.gallery;
        if v.pm.is_none() {
            v.pm = page.switch_pm;
        }
        for item in page.rows {
            if v.items.len() >= 300 {
                v.next = None;
                break;
            }
            if !v.items.iter().any(|p| p.result_id == item.result_id) {
                v.items.push(item);
            }
        }
        if self.profile.is_none() {
            for i in 0..v.items.len().min(12) {
                v.images.entry(i).or_insert_with(|| {
                    ctx.load_texture(
                        "demo-inline",
                        pictures::landscape_at(i as i64, 240, 160),
                        TextureOptions::LINEAR,
                    )
                });
            }
        }
        if v.items.len() >= 300 {
            v.next = None;
        }
        if self.profile.is_none() && std::mem::take(&mut v.demo_review) {
            self.select_inline(0);
        }
        ctx.request_repaint();
    }
    pub(super) fn inline_response(
        &mut self,
        ticket: Ticket,
        result: Result<Reply, String>,
        ctx: &Context,
    ) {
        if !self.inline.open || !matches!(self.sheet, Sheet::Inline) {
            return;
        }
        if let Some(index) = self.inline.thumbnails.remove(&ticket) {
            if let Ok(Reply::InlineThumb(image)) = result {
                self.inline.images.insert(
                    index,
                    ctx.load_texture("inline", image, TextureOptions::LINEAR),
                );
            } else {
                self.inline.failed.insert(index);
            }
            return;
        }
        if self.inline.ticket != Some(ticket) {
            return;
        }
        self.inline.ticket = None;
        match result {
            Ok(Reply::Inline(page)) => self.inline_arrived(*page, ctx),
            Err(msg) => self.inline.error = msg,
            _ => self.inline.error = "Не удалось получить ответ бота".into(),
        }
    }
    fn load_inline_images(&mut self, visible: &[usize]) {
        for &i in visible {
            let v = &self.inline;
            if v.thumbnails.len() >= 4 {
                break;
            }
            if v.images.contains_key(&i)
                || v.failed.contains(&i)
                || v.thumbnails.values().any(|x| *x == i)
            {
                continue;
            }
            if let Some(thumb) = v.items.get(i).and_then(|r| r.thumb.clone()) {
                if v.images.len() >= 55
                    && let Some(old) = v.images.keys().find(|i| !visible.contains(i)).copied()
                {
                    self.inline.images.remove(&old);
                }
                let ticket = self.request(Request::InlineThumb(thumb));
                self.inline.thumbnails.insert(ticket, i);
            }
        }
    }
    pub(super) fn select_inline(&mut self, i: usize) {
        if i >= self.inline.items.len() || self.inline.sending.is_some() {
            return;
        }
        self.inline.selected = Some(i);
        self.inline.nonce = *self
            .inline
            .retries
            .entry(i)
            .or_insert_with(|| rand::random::<std::num::NonZeroI64>().get());
        self.inline.error.clear();
    }
    pub(super) fn send_inline(&mut self, prefs: &Prefs) {
        if !matches!(self.sheet, Sheet::Inline) || prefs.streamer || self.inline.sending.is_some() {
            return;
        }
        let v = &self.inline;
        let (Some(chat), Some(item)) = (v.chat, v.selected.and_then(|i| v.items.get(i))) else {
            return;
        };
        if v.owner.is_none() || item.unavailable.is_some() || v.nonce == 0 {
            return;
        }
        if self.active != Some(v.origin)
            || self.threads.current.as_ref().map(|t| t.top) != v.topic
            || !self
                .chats
                .get(&chat)
                .is_some_and(|c| allowed(c, v.bot, &v.targets))
            || chat == v.origin
                && (!self.thread_writable(chat) || self.reply_target(chat) != v.reply)
        {
            self.inline.error = "Чат или ответ изменились. Откройте поиск заново".into();
            return;
        }
        let reply = if chat == v.origin {
            v.reply.clone()
        } else {
            ReplyTarget::default()
        };
        let req = InlineSend {
            chat,
            reply,
            silent: v.silent || prefs.silent,
            nonce: v.nonce,
            query_id: item.query_id,
            result_id: item.result_id.clone(),
        };
        if let Some(err) = self.posting_issue(chat, Limit::Inline, true) {
            self.inline.error = err;
            return;
        }
        self.inline.error.clear();
        self.inline.sending = Some(self.request(Request::InlineSend(req)));
    }
    pub(super) fn inline_sent(
        &mut self,
        ticket: Ticket,
        send: &InlineSend,
        result: &Result<Reply, String>,
        ctx: &Context,
        prefs: &Prefs,
    ) {
        if self.inline.sending != Some(ticket) {
            return;
        }
        self.inline.sending = None;
        if let Err(s) = result {
            self.inline.error = s.clone();
            return;
        }
        if !matches!(self.sheet, Sheet::Inline) {
            return;
        }
        if self.active == Some(send.chat)
            && self.threads.current.as_ref().map(|t| t.top) == self.inline.topic
            && self.reply_target(send.chat) == send.reply
        {
            if self.inline.original.as_ref() == Some(&self.draft.text)
                && parse(&self.draft).is_some()
            {
                self.draft.text.clear();
                self.draft.entities.clear();
                self.draft_input(ctx, prefs);
            }
            self.draft.unreply();
            self.draft.silent = false;
            self.focus_composer = true;
            self.changed();
        }
        self.sheet = Sheet::None;
        self.clear_inline();
    }
}

impl Desk {
    pub(super) fn inline_demo(&self, q: &InlineSearch) -> InlinePage {
        let begin = if q.offset.is_empty() { 0 } else { 6 };
        let rows=["Голос гор","Акустика у озера","Вечерний джаз","Ночное небо","Поезд на север","Оркестр на крыше",
            "Камерная музыка","Зимний фестиваль","Живая гитара","Новые имена","Уличные музыканты","Ночной экспресс"]
            .iter().enumerate().skip(begin).take(6).map(|(i,title)|InlineResult{query_id:1234+begin as i64,
                result_id:title.to_string(),kind:"photo".into(),title:title.to_string(),
                description:format!("Суббота   ·   {:02}:30   ·   Открытая сцена",16+i%7),
                message:format!("{title} — концерт под открытым небом. Вход свободный. Встречаемся за полчаса до начала."),
                url:String::new(),buttons:vec!["Программа".into(),"Маршрут".into()],thumb:None,unavailable:None}).collect();
        InlinePage {
            bot: self.chats[&109].clone(),
            rows,
            next: (begin == 0).then_some("2".into()),
            gallery: q.query == "афиша",
            switch_pm: None,
        }
    }
}
