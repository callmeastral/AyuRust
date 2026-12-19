use super::*;
use std::ops::Range;

#[derive(Debug, PartialEq, Eq)]
struct Token {
    chat: ChatId,
    top: Option<MsgId>,
    bytes: Range<usize>,
    mark: char,
    query: String,
}
fn part(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}
fn boundary(s: &str) -> bool {
    s.chars()
        .next_back()
        .is_none_or(|c| c.is_whitespace() || "([{«“\"',.!?—–".contains(c))
}
fn token(d: &Draft, caret: usize, chat: ChatId, top: Option<MsgId>) -> Option<Token> {
    let left = d.text.get(..caret)?;
    let (at, mark) = left
        .char_indices()
        .rev()
        .take(66)
        .find(|&(_, c)| !part(c))?;
    if !matches!(mark, '@' | '#' | '/' | ':') || !boundary(&left[..at]) {
        return None;
    }
    if mark == '/' && at != 0 {
        return None;
    }
    let query = left.get(at + 1..)?;
    if (mark == ':' && query.is_empty()) || query.len() > 192 {
        return None;
    }
    let suffix = d.text[caret..]
        .chars()
        .take(66)
        .take_while(|c| part(*c))
        .map(char::len_utf8)
        .sum::<usize>();
    let bytes = at..caret + suffix;
    if bytes.len() > 193
        || d.entities.iter().any(|e| {
            e.overlaps(&bytes)
                && !matches!(
                    e.kind,
                    EntityType::Bold
                        | EntityType::Italic
                        | EntityType::Strike
                        | EntityType::Underline
                        | EntityType::Quote
                        | EntityType::CollapsedQuote
                )
        })
    {
        return None;
    }
    Some(Token {
        chat,
        top,
        bytes,
        mark,
        query: query.to_lowercase(),
    })
}

#[derive(Default)]
struct Item {
    value: String,
    title: String,
    subtitle: String,
    person: Option<Chat>,
}
impl Item {
    fn same(&self, other: &Self) -> bool {
        self.value == other.value
            && self.person.as_ref().map(|c| c.id) == other.person.as_ref().map(|c| c.id)
    }
}

#[derive(Default)]
pub(super) struct Suggestions {
    current: Option<Token>,
    items: Vec<Item>,
    pos: usize,
    scroll: usize,
    dismissed: bool,
    pub dirty: bool,
    pending: Option<Ticket>,
    due: Option<Instant>,
    remote: Vec<Chat>,
    panel: Option<Rect>,
    wheel: f32,
}
impl Suggestions {
    pub fn over(&self, ctx: &Context) -> bool {
        self.panel
            .is_some_and(|r| ctx.pointer_interact_pos().is_some_and(|p| r.contains(p)))
    }
    pub fn receive(&mut self, ticket: Ticket, result: Result<Reply, String>) {
        if self.pending != Some(ticket) {
            return;
        }
        self.pending = None;
        if let Ok(Reply::People(rows)) = result {
            self.remote = rows;
            self.dirty = true;
        }
    }
    fn visible(&self) -> bool {
        !self.dismissed && !self.items.is_empty() && self.current.is_some()
    }
    fn shift(&mut self, down: bool) {
        let n = self.items.len();
        if n == 0 {
            return;
        }
        self.pos = if down {
            (self.pos + 1) % n
        } else {
            (self.pos + n - 1) % n
        };
    }
    fn keep_visible(&mut self, rows: usize) {
        self.scroll = self
            .scroll
            .min(self.pos)
            .max((self.pos + 1).saturating_sub(rows))
            .min(self.items.len().saturating_sub(rows));
    }
}

const EMOJI: &[(&str, &str, &str)] = &[
    ("❤", "heart", "сердце"),
    ("💙", "blue_heart", "синее сердце"),
    ("😍", "love", "любовь"),
    ("🥰", "hearts", "влюблённость"),
    ("👍", "like", "класс"),
    ("👎", "dislike", "палец вниз"),
    ("🔥", "fire", "огонь"),
    ("👏", "clap", "аплодисменты"),
    ("😄", "smile", "улыбка"),
    ("😊", "happy", "радость"),
    ("😂", "joy", "смех"),
    ("😅", "sweat", "смущение"),
    ("😎", "cool", "круто"),
    ("🤔", "thinking", "думаю"),
    ("😉", "wink", "подмигивание"),
    ("😢", "cry", "грусть"),
    ("😭", "sob", "слёзы"),
    ("😴", "sleep", "сон"),
    ("😮", "wow", "удивление"),
    ("🙃", "upside_down", "вверх ногами"),
    ("💪", "strong", "сила"),
    ("👌", "ok", "окей"),
    ("🙏", "thanks", "спасибо"),
    ("👋", "wave", "привет"),
    ("🎉", "party", "праздник"),
    ("🚀", "rocket", "ракета"),
    ("☕", "coffee", "кофе"),
    ("💡", "idea", "идея"),
    ("🌙", "moon", "луна"),
    ("☀", "sun", "солнце"),
    ("🌈", "rainbow", "радуга"),
    ("⭐", "star", "звезда"),
    ("🐱", "cat", "кот"),
    ("🐶", "dog", "собака"),
    ("🍕", "pizza", "пицца"),
    ("🎵", "music", "музыка"),
];

fn add_tone(result: &mut Vec<Item>, local: &Local, id: usize) {
    let all = crate::emoji::entries();
    let entry = all[id];
    if entry.variants == 0 {
        return;
    }
    let preferred = local.preferred_tone(id);
    let idx = preferred.or_else(|| {
        local
            .recent_emoji
            .iter()
            .filter_map(|v| crate::emoji::find(v))
            .find(|&i| all[i].base == id && i != id)
    });
    if let Some(i) = idx {
        result.push(Item {
            value: all[i].value.into(),
            title: entry.name.into(),
            subtitle: if preferred.is_some() {
                "Ваш оттенок"
            } else {
                "Недавние"
            }
            .into(),
            ..Default::default()
        });
    }
}
fn suggest_emoji(query: &str, local: &Local) -> Vec<Item> {
    use crate::ui::emoji;
    let mut result = Vec::with_capacity(24);
    let mut seen = HashSet::new();
    let all = emoji::entries();
    let q = query.replace('ё', "е");
    // Preserve the familiar short aliases and their order for prefixes.
    for &(value, name, ru) in EMOJI {
        if (name.starts_with(&q)
            || ru
                .split_whitespace()
                .any(|s| s.replace('ё', "е").starts_with(&q)))
            && let Some(id) = emoji::find(value)
            && seen.insert(id)
        {
            add_tone(&mut result, local, id);
            result.push(Item {
                value: all[id].value.into(),
                title: ru.into(),
                subtitle: format!(":{name}"),
                ..Default::default()
            });
        }
    }
    let terms = q.replace('_', " ");
    if terms.trim().is_empty() {
        return result;
    }
    for id in emoji::search(&terms, None) {
        if !seen.insert(id) {
            continue;
        }
        let entry = all[id];
        let subtitle = if query.is_ascii() {
            let keyword = entry
                .words
                .split_whitespace()
                .find(|v| v.is_ascii() && v.starts_with(&q))
                .unwrap_or(query);
            format!(":{keyword}")
        } else {
            format!(":{}", entry.name.replace(' ', "_"))
        };
        add_tone(&mut result, local, id);
        result.push(Item {
            value: entry.value.into(),
            title: entry.name.into(),
            subtitle,
            ..Default::default()
        });
        if result.len() >= 40 {
            break;
        }
    }
    result.truncate(40);
    result
}

fn tags(s: &str) -> impl Iterator<Item = &str> {
    s.match_indices('#').filter_map(|(at, _)| {
        if !boundary(&s[..at]) {
            return None;
        }
        let body = &s[at + 1..];
        let size = body
            .chars()
            .take(65)
            .take_while(|c| part(*c))
            .map(char::len_utf8)
            .sum::<usize>();
        if size == 0 || size > 192 || body[size..].chars().next().is_some_and(part) {
            return None;
        }
        let tag = &s[at..at + 1 + size];
        tag.chars().any(char::is_alphabetic).then_some(tag)
    })
}
fn name_match(c: &Chat, q: &str) -> u8 {
    if q.is_empty()
        || c.username
            .trim_start_matches('@')
            .to_ascii_lowercase()
            .starts_with(q)
    {
        return 0;
    }
    let title = c.title.to_lowercase();
    if title.starts_with(q) {
        1
    } else if title.split_whitespace().any(|s| s.starts_with(q)) {
        2
    } else if title.contains(q) || c.username.to_ascii_lowercase().contains(q) {
        3
    } else {
        4
    }
}

impl Desk {
    pub(super) fn clear_suggestions(&mut self) {
        if let Some(t) = self.suggest.pending.take() {
            self.cancel_read(t);
        }
        self.suggest = Default::default();
    }
    pub(super) fn dismiss_suggestions(&mut self) -> bool {
        if !self.suggest.visible() && self.suggest.pending.is_none() && self.suggest.due.is_none() {
            return false;
        }
        let current = self.suggest.current.take();
        self.clear_suggestions();
        self.suggest.current = current;
        self.suggest.dismissed = true;
        true
    }
    fn suggest_items(&self, token: &Token, c: &Chat, prefs: &Prefs) -> Vec<Item> {
        let q = token.query.as_str();
        let history = self.histories.get(&c.id).map(History::visible);
        let mut out = Vec::new();
        match token.mark {
            '@' => {
                let mut seen = HashSet::new();
                let mut found = Vec::new();
                let group = c.kind == Kind::Group;
                let recent = history
                    .into_iter()
                    .flat_map(|h| h.iter().rev().take(256))
                    .filter(|m| m.sender > 0 && self.local.accepts(m, c.kind, prefs))
                    .filter_map(|m| self.chats.get(&m.sender));
                for person in self
                    .suggest
                    .remote
                    .iter()
                    .chain(self.members.iter())
                    .chain(recent)
                    .chain(
                        self.contacts
                            .iter()
                            .filter(|p| !p.username.is_empty())
                            .take(2500),
                    )
                    .chain(self.chats.get(&c.id))
                {
                    if person.id <= 0
                        || person.id == self.me
                        || self.local.ignored.contains(&person.id)
                        || (person.username.is_empty() && !group)
                        || !seen.insert(person.id)
                    {
                        continue;
                    }
                    let rank = name_match(person, q);
                    if rank < 4 {
                        found.push((rank, person));
                    }
                }
                found.sort_by_key(|&(rank, _)| rank);
                for (_, person) in found.into_iter().take(40) {
                    let title = person
                        .title
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ");
                    if title.is_empty() {
                        continue;
                    }
                    let (value, subtitle) = if person.username.is_empty() {
                        (title.clone(), "Упомянуть по имени".to_owned())
                    } else {
                        let name = format!("@{}", person.username.trim_start_matches('@'));
                        (name.clone(), name)
                    };
                    out.push(Item {
                        title,
                        value,
                        subtitle,
                        person: Some(person.clone()),
                    });
                }
            }
            '/' => {
                if let Some(info) = self.info.as_ref().filter(|i| i.chat == c.id) {
                    for (value, subtitle) in info
                        .commands
                        .iter()
                        .filter(|(s, _)| {
                            s.trim_start_matches('/')
                                .to_ascii_lowercase()
                                .starts_with(q)
                        })
                        .take(64)
                    {
                        out.push(Item {
                            title: value.clone(),
                            value: value.clone(),
                            subtitle: subtitle.clone(),
                            person: None,
                        });
                    }
                }
            }
            '#' => {
                if let Some(h) = history.filter(|_| !c.protected) {
                    let mut seen = HashSet::new();
                    for m in h.iter().rev().take(400) {
                        if !m.can_export()
                            || !m.text.contains('#')
                            || !self.local.accepts(m, c.kind, prefs)
                            || m.entities.iter().any(|e| {
                                matches!(
                                    e.kind,
                                    EntityType::Spoiler | EntityType::Code | EntityType::Pre(_)
                                )
                            })
                        {
                            continue;
                        }
                        for tag in tags(&m.text) {
                            let key = tag[1..].to_lowercase();
                            if key.starts_with(q) && seen.insert(key) {
                                out.push(Item {
                                    title: tag.into(),
                                    value: tag.into(),
                                    ..Default::default()
                                });
                                if out.len() >= 40 {
                                    return out;
                                }
                            }
                        }
                    }
                }
            }
            ':' => out = suggest_emoji(q, &self.local),
            _ => (),
        }
        out
    }
    fn hint_token(&self, c: &Chat) -> Option<Token> {
        let top = self
            .threads
            .current
            .as_ref()
            .filter(|t| t.chat == c.id)
            .map(|t| t.top);
        token(&self.draft, self.editor.caret(&self.draft)?, c.id, top)
            .filter(|s| s.mark != '/' || matches!(c.kind, Kind::Bot | Kind::Group))
    }
    fn hint_refresh(&mut self, ctx: &Context, c: &Chat, prefs: &Prefs) {
        let current = self.hint_token(c);
        if current != self.suggest.current {
            self.clear_suggestions();
            let Some(s) = current else {
                return;
            };
            if s.mark == '@' && c.kind == Kind::Group {
                if c.id < -1_000_000_000_000 {
                    self.suggest.due = Some(Instant::now() + Duration::from_millis(260));
                } else if self.members.is_empty()
                    && !self
                        .pending
                        .values()
                        .any(|r| matches!(r,Request::Members(id)if *id==c.id))
                {
                    self.request(Request::Members(c.id));
                }
            }
            if s.mark == '/'
                && self.info.as_ref().is_none_or(|i| i.chat != c.id)
                && !self
                    .pending
                    .values()
                    .any(|r| matches!(r,Request::Profile(id)if *id==c.id))
            {
                self.request(Request::Profile(c.id));
            }
            self.suggest.current = Some(s);
            self.suggest.dirty = true;
        }
        if self.suggest.dismissed {
            return;
        }
        let Some(s) = self.suggest.current.as_ref() else {
            return;
        };
        if self.suggest.dirty {
            let items = self.suggest_items(s, c, prefs);
            self.suggest.pos = self
                .suggest
                .items
                .get(self.suggest.pos)
                .and_then(|last| items.iter().position(|item| item.same(last)))
                .unwrap_or_default();
            self.suggest.items = items;
            self.suggest.dirty = false;
        }
        if let Some(due) = self.suggest.due {
            if due <= Instant::now() {
                self.suggest.due = None;
                self.suggest.pending = Some(self.request(Request::Mentions {
                    chat: c.id,
                    top: s.top,
                    query: s.query.clone(),
                }));
            } else {
                ctx.request_repaint_after(due.saturating_duration_since(Instant::now()));
            }
        }
    }
    fn accept_hint(&mut self, ctx: &Context, c: &Chat, prefs: &Prefs) {
        if !self.suggest.visible() || self.hint_token(c) != self.suggest.current {
            return;
        }
        let Some(s) = &self.suggest.current else {
            return;
        };
        let Some(item) = self.suggest.items.get(self.suggest.pos) else {
            return;
        };
        let person = item
            .person
            .as_ref()
            .filter(|p| p.username.is_empty())
            .map(|p| p.id);
        let mut value = item.value.clone();
        let next = self.draft.text[s.bytes.end..].chars().next();
        if next.is_none_or(|c| !c.is_whitespace() && !",;.:!?)]}»".contains(c)) {
            value.push(' ');
        }
        let remember = (s.mark == ':').then(|| item.value.clone());
        let start = s.bytes.start;
        self.editor
            .substitute(&mut self.draft, ctx, s.bytes.clone(), &value, person);
        if let Some(icon) = remember
            && self.draft.text[start..].starts_with(&icon)
        {
            self.local.remember_emoji(&icon);
            self.changed();
        }
        self.clear_suggestions();
        self.focus_composer = true;
        self.typed(c.id, ctx);
        self.draft_input(ctx, prefs);
        ctx.request_repaint();
    }
    pub(super) fn hint_keys(&mut self, ctx: &Context, c: &Chat, prefs: &Prefs) -> bool {
        if !self.suggest.visible()
            || self.hint_token(c) != self.suggest.current
            || !prefs.suggest
            || prefs.streamer
            || self.picker_popup()
            || Popup::is_any_open(ctx)
        {
            return false;
        }
        let mut accept = false;
        ctx.input_mut(|i| {
            i.events.retain(|e| {
                let Event::Key {
                    key,
                    modifiers,
                    pressed: true,
                    repeat,
                    ..
                } = e
                else {
                    return true;
                };
                if !modifiers.is_none() {
                    return true;
                }
                match key {
                    Key::ArrowUp => self.suggest.shift(false),
                    Key::ArrowDown => self.suggest.shift(true),
                    Key::Tab | Key::Enter => accept |= !*repeat,
                    _ => return true,
                }
                false
            })
        });
        if accept {
            ctx.memory_mut(|m| m.move_focus(FocusDirection::None));
            self.accept_hint(ctx, c, prefs);
        }
        accept
    }
    pub(super) fn hint_menu(
        &mut self,
        ui: &Ui,
        anchor: Rect,
        id: Id,
        c: &Chat,
        t: Theme,
        prefs: &Prefs,
    ) {
        let ctx = ui.ctx();
        if !prefs.suggest
            || prefs.streamer
            || self.sheet.open()
            || self.picker_popup()
            || Popup::is_any_open(ctx)
            || (!self.offline() && !ctx.input(|i| i.focused))
            || (!ui.memory(|m| m.has_focus(id)) && !self.suggest.over(ctx))
        {
            if self.suggest.current.is_some() {
                self.clear_suggestions();
            }
            return;
        }
        self.hint_refresh(ctx, c, prefs);
        if !self.suggest.visible() {
            self.suggest.panel = None;
            return;
        }
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(
                id,
                EventFilter {
                    tab: true,
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    escape: true,
                },
            )
        });
        let sh = &mut self.suggest;
        let row_h = 47.;
        let rows = (((anchor.top() - ctx.content_rect().top() - 51.) / row_h).floor() as usize)
            .clamp(1, 5)
            .min(sh.items.len());
        let h = rows as f32 * row_h + 39.;
        let r = xy(
            anchor.left(),
            (anchor.top() - h - 7.).max(1.),
            anchor.width().min(477.),
            h,
        );
        sh.panel = Some(r);
        if sh.over(ctx) {
            sh.wheel += crate::ui::widgets::take_panel_delta(ctx).y;
            if sh.wheel.abs() >= 19. {
                let steps = (sh.wheel.abs() / 35.).ceil().clamp(1., 5.) as usize;
                sh.pos = if sh.wheel < 0. {
                    (sh.pos + steps).min(sh.items.len() - 1)
                } else {
                    sh.pos.saturating_sub(steps)
                };
                sh.wheel = 0.;
            }
        }
        sh.keep_visible(rows);
        let mut picked = None;
        Area::new(Id::unique(("suggestions", c.id)))
            .movable(false)
            .order(Order::Foreground)
            .fixed_pos(r.min)
            .show(ctx, |ui| {
                ui.set_min_size(r.size());
                let p = ui.painter().clone();
                soft_rect(&p, r, 17, t.panel, t.border);
                let mark = sh.current.as_ref().unwrap().mark;
                let head = match mark {
                    '@' => "Упомянуть",
                    '#' => "Хештеги",
                    '/' => "Команды",
                    _ => "Эмодзи",
                };
                line(
                    &p,
                    r.min + vec2(16., 18.),
                    r.width() * 0.42,
                    head,
                    bold(12.),
                    t.soft,
                );
                let detail = if r.width() > 335. {
                    format!(
                        "↑ ↓   Выбрать     Tab   Вставить      {} / {}",
                        sh.pos + 1,
                        sh.items.len()
                    )
                } else {
                    format!("{} / {}", sh.pos + 1, sh.items.len())
                };
                text(
                    &p,
                    r.right_top() + vec2(-15., 18.),
                    Align2::RIGHT_CENTER,
                    detail,
                    normal(11.5),
                    t.dim,
                );
                for (i, item) in sh.items.iter().enumerate().skip(sh.scroll).take(rows) {
                    let row = xy(
                        r.left() + 6.,
                        r.top() + 32. + (i - sh.scroll) as f32 * row_h,
                        r.width() - 12.,
                        row_h - 2.,
                    );
                    let resp = hit(ui, ("hint", i), row);
                    let active = i == sh.pos;
                    if resp.clicked() {
                        picked = Some(i);
                    }
                    if active || resp.hovered() {
                        p.rect_filled(
                            row,
                            11,
                            mix(t.panel, t.accent, if active { 0.16 } else { 0.085 }),
                        );
                    }
                    let at = row.left_center() + vec2(23., 0.);
                    if let Some(person) = &item.person {
                        self.images.avatar(&p, at, 33., person, prefs, t);
                    } else if mark == ':' {
                        text(
                            &p,
                            at,
                            Align2::CENTER_CENTER,
                            &item.value,
                            emoji_font(24.),
                            t.text,
                        );
                    } else {
                        icon(
                            &p,
                            match mark {
                                '#' => Icon::Hash,
                                '/' => Icon::CodeText,
                                _ => Icon::Emoji,
                            },
                            at,
                            19.,
                            t.accent,
                        );
                    }
                    let start = at + vec2(26., 0.);
                    let w = row.width() - 78.;
                    line(
                        &p,
                        start - vec2(0., if item.subtitle.is_empty() { 0. } else { 8. }),
                        w,
                        &item.title,
                        bold(13.5),
                        t.text,
                    );
                    if !item.subtitle.is_empty() {
                        line(
                            &p,
                            start + vec2(0., 9.),
                            w,
                            &item.subtitle,
                            normal(12.5),
                            t.soft,
                        );
                    }
                    if active {
                        icon(
                            &p,
                            Icon::ArrowRight,
                            row.right_center() - vec2(17., 0.),
                            16.,
                            t.accent,
                        );
                    }
                }
            });
        if let Some(i) = picked {
            sh.pos = i;
            self.accept_hint(ctx, c, prefs);
            ui.memory_mut(|m| m.request_focus(id));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn find(s: &str) -> Option<Token> {
        token(
            &Draft {
                text: s.to_string(),
                ..Default::default()
            },
            s.len(),
            -55,
            None,
        )
    }
    #[test]
    fn catalog_hints_cover_localized_terms_aliases_and_tone_with_no_duplicates() {
        for (q, icon) in [
            ("ог", "🔥"),
            ("heart", "❤️"),
            ("брокколи", "🥦"),
            ("скейт", "🛹"),
            ("желтое_сердце", "💛"),
            ("skateboard", "🛹"),
            ("ёлка", "🎄"),
        ] {
            let hits = suggest_emoji(q, &Local::default());
            assert!(hits.iter().any(|i| i.value == icon), "{q}");
            assert!(
                hits.len() <= 40
                    && hits.len() == hits.iter().map(|v| &v.value).collect::<HashSet<_>>().len()
            );
        }
        let mut local = Local::default();
        local.remember_emoji("👍🏼");
        let hits = suggest_emoji("thumbsup", &local);
        assert_eq!(hits[0].value, "👍🏼");
        assert_eq!(hits[1].value, "👍");
        local.choose_tone(crate::emoji::find("👍🏽").unwrap());
        local.remember_emoji("👍🏻");
        for query in ["лайк", "thumbsup", "like", "класс"] {
            let hits = suggest_emoji(query, &local);
            assert_eq!(hits[0].value, "👍🏽", "{query}");
            assert_eq!(hits[1].value, "👍");
            assert_eq!(hits.iter().filter(|v| v.value == "👍🏽").count(), 1);
        }
        assert_eq!(suggest_emoji("ог", &Local::default())[0].value, "🔥");
    }
    #[test]
    fn hints_skip_emails_urls_and_quoted_code() {
        for s in [
            "hello@domain",
            "https://telegram.org/#about",
            "мы /test",
            "3:15",
            "11 AM",
            "abc#tag",
            ":",
        ] {
            assert_eq!(find(s), None, "{s}");
        }
        let s = "✉ Привет, @Ива";
        let t = find(s).unwrap();
        assert_eq!(t.query, "ива");
        assert_eq!(&s[t.bytes], "@Ива");
        let d = Draft {
            text: s.into(),
            entities: vec![Entity {
                start: 0,
                end: s.len(),
                kind: EntityType::Code,
            }],
            ..Default::default()
        };
        assert!(token(&d, s.len(), 1, None).is_none());
        let mut d = Draft {
            text: "А @abc, тест".into(),
            ..Default::default()
        };
        let t = token(&d, "А @a".len(), 4, Some(8)).unwrap();
        assert_eq!(&d.text[t.bytes.clone()], "@abc");
        d.edit_text(t.bytes, "@user");
        assert_eq!(d.text, "А @user, тест");
        assert_eq!(
            tags("https://x.y/#a #22, #Дело_1 (#берег) #2026г").collect::<Vec<_>>(),
            vec!["#Дело_1", "#берег", "#2026г"]
        );
    }
    #[test]
    fn hints_late_list_cannot_override_current_search() {
        let mut state = Suggestions {
            pending: Some(3),
            ..Default::default()
        };
        state.receive(2, Ok(Reply::People(vec![Chat::default()])));
        assert_eq!(state.pending, Some(3));
        assert!(state.remote.is_empty());
        state.receive(
            3,
            Ok(Reply::People(vec![Chat {
                id: 44,
                ..Default::default()
            }])),
        );
        assert_eq!(state.pending, None);
        assert_eq!(state.remote[0].id, 44);
    }
}
