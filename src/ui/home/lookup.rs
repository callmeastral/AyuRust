use super::locations::local_day_start;
use super::*;
use crate::telegram::SearchSpec;
use chrono::{Local as Clock, NaiveDate};

fn seconds(range: Option<(NaiveDate, NaiveDate)>) -> Option<(i32, i32)> {
    let Some((from, to)) = range else {
        return Some((0, 0));
    };
    if from > to {
        return None;
    }
    Some((
        local_day_start(from)?.checked_sub(1)?,
        local_day_start(to.succ_opt()?)?,
    ))
}
impl Desk {
    pub(super) fn reset_find(&mut self) {
        if let Some(ticket) = self.find.waiting.take() {
            self.cancel_read(ticket);
        }
        self.find = Find::default();
    }
    fn changed_find(&mut self) {
        if let Some(ticket) = self.find.waiting.take() {
            self.cancel_read(ticket);
        }
        self.find.dirty = Some(Instant::now());
        self.find.select_after = None;
        self.find.results.clear();
        self.find.snippets.clear();
        self.find.chosen = None;
        self.find.next = 0;
        self.find.failed = false;
    }
    pub(super) fn perform_find(&mut self, append: bool) {
        self.find.dirty = None;
        let Some(chat) = self.active else {
            return;
        };
        if let Some(ticket) = self.find.waiting.take() {
            self.cancel_read(ticket);
        }
        if !append {
            self.find.results.clear();
            self.find.snippets.clear();
            self.find.scroll = Scroll::default();
            self.find.next = 0;
            self.find.chosen = None;
            self.find.select_after = None;
        }
        self.find.failed = false;
        let before = if append { self.find.next } else { 0 };
        let kind = self.find.kind.unwrap_or(FindKind::Text);
        let query = self.find.query.trim().to_owned();
        let Some(interval) = seconds(self.find.interval) else {
            self.notify("Проверьте дату и часовой пояс");
            return;
        };
        if kind == FindKind::Text
            && query.is_empty()
            && self.find.from.is_none()
            && self.find.saved.is_none()
            && self.find.tags.is_empty()
            && self.find.interval.is_none()
        {
            return;
        }
        let spec = SearchSpec {
            chat,
            saved: self.find.saved.as_ref().map(|v| v.0),
            tags: self.find.tags.iter().map(|v| v.key.clone()).collect(),
            kind,
            query,
            before,
            interval,
            from: self.find.from,
        };
        self.find.waiting = Some(self.request(Request::Find(spec)));
    }
    pub(super) fn search_ready(
        &mut self,
        ticket: Ticket,
        spec: SearchSpec,
        rows: Vec<Message>,
        next: MsgId,
        prefs: &Prefs,
    ) {
        let chat = spec.chat;
        if self.find.waiting != Some(ticket) || self.active != Some(chat) {
            return;
        }
        self.find.waiting = None;
        let Some(c) = self.chats.get(&chat) else {
            return;
        };
        let now = chrono::Utc::now().timestamp();
        let h = self.histories.get(&chat);
        // The cursor moves even when a whole page expired or was filtered.
        self.find.next = if next > 0 && (spec.before == 0 || next < spec.before) {
            next
        } else {
            0
        };
        let old = self.find.results.len();
        let mut ids = HashSet::with_capacity(rows.len());
        for mut m in rows {
            if m.chat != chat || !spec.accepts(m.id, m.time) || !ids.insert(m.id) {
                continue;
            }
            if let Some(h) = h {
                if h.deleted.contains(&m.id) {
                    continue;
                }
                if let Some(current) = h.get(m.id)
                    && current.edit_time >= m.edit_time
                {
                    m = current.clone();
                }
            }
            if m.expires.is_none_or(|t| t > now) && self.local.accepts(&m, c.kind, prefs) {
                self.find.results.push(m);
            }
        }
        self.find.results[old..].sort_unstable_by_key(|m| std::cmp::Reverse(m.id));
        self.last_update = 0;
        if let Some(direction) = self.find.select_after.take()
            && self.find.results.len() > old
            && !self.obscured
        {
            self.search_step(direction);
        }
    }
    pub(super) fn search_step(&mut self, direction: i8) {
        if self.find.dirty.is_some() {
            self.perform_find(false);
        }
        if self.find.waiting.is_some() {
            self.find.select_after = Some(direction);
            return;
        }
        let n = self.find.results.len();
        let pos = self
            .find
            .chosen
            .and_then(|id| self.find.results.iter().position(|m| m.id == id));
        if self.find.next != 0 && (n == 0 || direction > 0 && pos == Some(n - 1)) {
            self.find.select_after = Some(direction);
            self.perform_find(true);
            return;
        }
        if n == 0 {
            return;
        }
        let idx = if direction > 0 {
            pos.map_or(0, |v| (v + 1) % n)
        } else {
            pos.unwrap_or(0).checked_sub(1).unwrap_or(n - 1)
        };
        self.choose_result(self.find.results[idx].id);
    }
    pub(super) fn choose_result(&mut self, id: MsgId) {
        let Some(chat) = self.active else {
            return;
        };
        if self.find.chosen.is_none() {
            self.remember_position();
        }
        self.find.chosen = Some(id);
        self.find.reveal = true;
        if self.details_visible && matches!(self.side, Side::Search | Side::Media) {
            self.find.return_to_results = Some(self.side);
        }
        self.jump(chat, id);
    }
}

const KINDS: &[(FindKind, &str)] = &[
    (FindKind::Text, "Все сообщения"),
    (FindKind::Photos, "Фото"),
    (FindKind::Videos, "Видео"),
    (FindKind::Files, "Файлы"),
    (FindKind::Links, "Ссылки"),
    (FindKind::Voice, "Голосовые"),
    (FindKind::Music, "Музыка"),
    (FindKind::Animations, "GIF"),
    (FindKind::Round, "Кружки"),
    (FindKind::Polls, "Опросы"),
    (FindKind::Places, "Геопозиция"),
    (FindKind::Contacts, "Контакты"),
    (FindKind::Pinned, "Закреплённые"),
    (FindKind::Mentions, "Упоминания"),
];

fn chip(ui: &mut Ui, id: &str, r: Rect, name: &str, selected: bool, t: Theme) -> Response {
    let response = hit(ui, id, r);
    let p = ui.painter();
    let ink = if selected { t.accent } else { t.soft };
    let fill = if selected {
        mix(t.surface, t.accent, 0.15)
    } else {
        t.surface
    };
    p.rect_filled(
        r,
        10,
        if response.hovered() {
            mix(fill, t.accent, 0.11)
        } else {
            fill
        },
    );
    line(
        p,
        r.left_center() + vec2(11., 0.),
        r.width() - 35.,
        name,
        normal(13.),
        ink,
    );
    icon(p, Icon::Down, r.right_center() - vec2(14., 0.), 14., ink);
    response
}

impl Desk {
    fn author_label(&self, id: ChatId, c: &Chat, prefs: &Prefs) -> String {
        if prefs.streamer {
            return "Участник".into();
        }
        if id == self.me {
            return "Вы".into();
        }
        if id == c.id {
            return c.title.clone();
        }
        if let Some(peer) = self
            .chats
            .get(&id)
            .or_else(|| self.members.iter().find(|v| v.id == id))
        {
            return peer.title.clone();
        }
        if let Some(m) = self.histories.get(&c.id).and_then(|h| {
            h.visible()
                .iter()
                .rev()
                .take(500)
                .find(|m| m.sender == id && !m.author.is_empty())
        }) {
            return m.author.to_string();
        }
        if let Some(m) = self
            .find
            .results
            .first()
            .filter(|m| m.sender == id && !m.author.is_empty())
        {
            return m.author.to_string();
        }
        "Автор".into()
    }
    fn author_menu(&mut self, ui: &mut Ui, r: Rect, c: &Chat, prefs: &Prefs, t: Theme) {
        let label = self
            .find
            .from
            .map_or_else(|| "Все авторы".into(), |id| self.author_label(id, c, prefs));
        let btn = chip(ui, "search-who", r, &label, self.find.from.is_some(), t);
        if btn.clicked() {
            self.find.author_query.clear();
        }
        Popup::menu(&btn)
            .width(234.)
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_min_width(211.);
                if ui
                    .selectable_label(self.find.from.is_none(), "Все авторы")
                    .clicked()
                {
                    self.find.from = None;
                    self.perform_find(false);
                    ui.close();
                }
                if prefs.streamer {
                    return;
                }
                let mut people = vec![(self.me, "Вы".to_owned())];
                if matches!(c.kind, Kind::Bot | Kind::User) {
                    people.push((c.id, c.title.clone()));
                }
                let mut seen = people.iter().map(|(id, _)| *id).collect::<HashSet<_>>();
                if let Some(h) = self.histories.get(&c.id) {
                    for m in h.visible().iter().rev().take(500) {
                        if m.sender != 0 && !m.author.is_empty() && seen.insert(m.sender) {
                            people.push((m.sender, m.author.to_string()));
                        }
                    }
                }
                for person in &self.members {
                    if seen.insert(person.id) {
                        people.push((person.id, person.title.clone()));
                    }
                }
                if c.kind == Kind::Group || people.len() > 7 {
                    ui.add(
                        TextEdit::singleline(&mut self.find.author_query)
                            .hint_text("Поиск автора")
                            .desired_width(210.),
                    );
                }
                let q = self.find.author_query.trim().to_lowercase();
                ScrollArea::vertical()
                    .id_salt("who-list")
                    .max_height(236.)
                    .show(ui, |ui| {
                        for (id, name) in people {
                            if !q.is_empty() && !name.to_lowercase().contains(&q) {
                                continue;
                            }
                            let label = RichText::new(&name).size(14.);
                            if ui
                                .add(
                                    Button::selectable(self.find.from == Some(id), label)
                                        .truncate(),
                                )
                                .clicked()
                            {
                                self.find.from = Some(id);
                                self.perform_find(false);
                                ui.close();
                            }
                        }
                    });
                if c.kind == Kind::Group && self.members.is_empty() {
                    if self
                        .pending
                        .values()
                        .any(|r| matches!(r,Request::Members(id)if *id==c.id))
                    {
                        ui.label("Загружаем участников…");
                    } else if ui.button("Загрузить участников").clicked() {
                        self.request(Request::Members(c.id));
                    }
                }
            });
    }
    fn period_menu(&mut self, ui: &mut Ui, r: Rect, chat: ChatId, t: Theme) {
        let today = Clock::now().date_naive();
        let yesterday = today.pred_opt().unwrap();
        let options = [
            (None, "Всё время"),
            (Some((today, today)), "Сегодня"),
            (Some((yesterday, yesterday)), "Вчера"),
            (
                Some((today - chrono::TimeDelta::days(6), today)),
                "За 7 дней",
            ),
            (
                Some((today - chrono::TimeDelta::days(29), today)),
                "За 30 дней",
            ),
            (
                Some((today - chrono::TimeDelta::days(364), today)),
                "За год",
            ),
        ];
        let name = options
            .iter()
            .find(|(span, _)| *span == self.find.interval)
            .map(|(_, s)| s.to_string())
            .unwrap_or_else(|| self.find.interval.unwrap().0.format("%d.%m.%Y").to_string());
        let btn = chip(ui, "search-time", r, &name, self.find.interval.is_some(), t);
        Popup::menu(&btn).show(|ui| {
            for (days, label) in options {
                if ui
                    .selectable_label(days == self.find.interval, label)
                    .clicked()
                {
                    self.find.interval = days;
                    self.perform_find(false);
                    ui.close();
                }
            }
            ui.separator();
            if ui.button("Выбрать день…").clicked() {
                self.search_day(chat);
                ui.close();
            }
        });
    }
    pub(super) fn search_inputs(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        c: &Chat,
        t: Theme,
        prefs: &Prefs,
    ) -> f32 {
        let x = r.left() + 14.;
        let w = r.width() - 28.;
        let mut top = r.top() + 12.;
        if c.id == self.me && !prefs.streamer {
            let name = self
                .find
                .saved
                .as_ref()
                .map_or("По исходным чатам", |v| v.1.as_str());
            let selected = self.find.saved.is_some();
            let btn = chip(
                ui,
                "saved-current",
                xy(x, top, w - if selected { 40. } else { 0. }, 34.),
                name,
                selected,
                t,
            );
            if btn.clicked() {
                self.open_saved_browser(prefs);
            }
            if selected
                && icon_button(
                    ui,
                    "clear-source",
                    pos2(x + w - 16., top + 17.),
                    Icon::Close,
                    "Все источники",
                    t,
                )
                .clicked()
            {
                self.find.saved = None;
                self.perform_find(false);
            }
            top += 42.;
        }
        if icon_button(
            ui,
            "calendar",
            pos2(x + w - 19., top + 20.),
            Icon::Calendar,
            &prefs
                .hotkeys
                .tip(Hotkey::Calendar, "Перейти к дате · Ctrl+G"),
            t,
        )
        .clicked()
        {
            self.open_calendar(c.id);
        }
        let input = field(
            ui,
            "message-search",
            xy(x, top, w - 44., 40.),
            &mut self.find.query,
            "Текст сообщения",
            false,
            t,
        );
        if self.focus_find {
            input.request_focus();
            self.focus_find = false;
        }
        if input.changed() {
            self.changed_find();
            ui.ctx().request_repaint_after_secs(0.31);
        }
        if input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            self.search_step(if ui.input(|i| i.modifiers.shift) {
                -1
            } else {
                1
            });
            if self.side != Side::None {
                input.request_focus();
            }
        }
        top += 49.;
        let half = (w - 8.) * 0.5;
        let active = self.find.kind.unwrap_or(FindKind::Text);
        let name = KINDS
            .iter()
            .find(|(kind, _)| *kind == active)
            .map_or("Все сообщения", |p| p.1);
        let rect = xy(x, top, half, 34.);
        let btn = chip(ui, "search-type", rect, name, active != FindKind::Text, t);
        Popup::menu(&btn).show(|ui| {
            ScrollArea::vertical().max_height(280.).show(ui, |ui| {
                for &(kind, name) in KINDS {
                    if ui.selectable_label(kind == active, name).clicked() {
                        self.find.kind = Some(kind);
                        self.perform_find(false);
                        ui.close();
                    }
                }
            });
        });
        let slot = rect.translate(vec2(half + 8., 0.));
        if c.id == self.me && !prefs.streamer {
            let label = match self.find.tags.as_slice() {
                [] => "Все метки".to_owned(),
                [one] => one.label(),
                many => format!("Метки · {}", many.len()),
            };
            if chip(
                ui,
                "tag-picker",
                slot,
                &label,
                !self.find.tags.is_empty(),
                t,
            )
            .clicked()
            {
                self.open_tags(prefs);
            }
        } else {
            self.author_menu(ui, slot, c, prefs, t);
        }
        top += 42.;
        self.period_menu(ui, xy(x, top, half, 34.), c.id, t);
        if (self.find.from.is_some()
            || !self.find.tags.is_empty()
            || active != FindKind::Text
            || self.find.interval.is_some())
            && button(
                ui,
                "reset-search",
                xy(x + half + 8., top, half, 34.),
                "Сбросить",
                false,
                t,
            )
            .clicked()
        {
            self.find.kind = None;
            self.find.tags.clear();
            self.find.from = None;
            self.find.interval = None;
            self.perform_find(false);
        }
        top + 45.
    }
}

pub(super) struct Snippet {
    text: String,
    mark: std::ops::Range<usize>,
}
impl Snippet {
    pub(super) fn new(m: &Message, q: &str) -> Self {
        use unicode_segmentation::UnicodeSegmentation;
        let plain = || Self {
            text: m.body_preview(),
            mark: 0..0,
        };
        if q.trim().is_empty()
            || m.media.expiring
            || m.media.spoiler
            || m.entities.iter().any(|e| e.kind == EntityType::Spoiler)
        {
            return plain();
        }
        let query = q.trim().to_lowercase();
        let Some((value, at)) = [m.text.as_str(), m.media.title.as_str()]
            .into_iter()
            .find_map(|v| v.to_lowercase().find(&query).map(|at| (v, at)))
        else {
            return plain();
        };
        // Lowercasing may change byte lengths. Recover original boundaries by
        // grapheme, including combining marks and joined emoji.
        let mut begin = 0;
        let mut end = value.len();
        let mut offset = 0;
        for (index, grapheme) in value.grapheme_indices(true) {
            let size = grapheme
                .chars()
                .flat_map(char::to_lowercase)
                .map(char::len_utf8)
                .sum::<usize>();
            if offset <= at {
                begin = index;
            }
            offset += size;
            if offset >= at + query.len() {
                end = index + grapheme.len();
                break;
            }
        }
        let start = value[..begin]
            .grapheme_indices(true)
            .rev()
            .nth(10)
            .map_or(0, |(i, _)| i);
        let mut text = if start != 0 {
            "…".to_owned()
        } else {
            String::new()
        };
        let clean = |s: &str| {
            s.chars()
                .take(128)
                .map(|v| if v.is_control() { ' ' } else { v })
                .collect::<String>()
        };
        text.push_str(&clean(&value[start..begin]));
        let left = text.len();
        text.push_str(&clean(&value[begin..end]));
        let mark = left..text.len();
        text.push_str(&clean(&value[end..]));
        Self { text, mark }
    }
    pub(super) fn draw(&self, p: &Painter, at: Pos2, width: f32, t: Theme) {
        if self.mark.is_empty() {
            line(p, at, width, &self.text, normal(13.5), t.text);
            return;
        }
        let mut job = text::LayoutJob::default();
        let normal = TextFormat {
            font_id: normal(13.5),
            color: t.text,
            ..Default::default()
        };
        job.append(&self.text[..self.mark.start], 0., normal.clone());
        job.append(
            &self.text[self.mark.clone()],
            0.,
            TextFormat {
                font_id: bold(13.5),
                color: t.text,
                background: alpha(t.accent, 80),
                ..Default::default()
            },
        );
        job.append(&self.text[self.mark.end..], 0., normal);
        job.wrap.max_width = width;
        job.wrap.max_rows = 1;
        job.wrap.break_anywhere = true;
        let g = p.layout_job(job);
        p.galley(at - vec2(0., g.size().y * 0.5), g, t.text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn snippets_highlight_the_original_graphemes_and_keep_hidden_text_private() {
        let mut m = Message {
            text: format!("{}İ🙌🏾\nВеЧерОм и завтра", "январь ".repeat(90)),
            ..Default::default()
        };
        let snippet = Snippet::new(&m, "вечером");
        assert_eq!(&snippet.text[snippet.mark], "ВеЧерОм");
        assert!(snippet.text.starts_with('…') && !snippet.text.contains('\n'));
        let snippet = Snippet::new(&m, "🙌");
        assert_eq!(&snippet.text[snippet.mark], "🙌🏾");
        m.media.spoiler = true;
        assert_eq!(Snippet::new(&m, "вечером").text, "Скрытое содержимое");
        m.media.expiring = true;
        assert_eq!(Snippet::new(&m, "вечером").text, "Временное сообщение");
    }
}
