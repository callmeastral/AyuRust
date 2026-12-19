use super::*;
use crate::telegram::Origin;
use chrono::{Datelike, Local as Clock, NaiveDate, TimeZone};

#[derive(Default)]
pub(super) struct Calendar {
    selected: Option<NaiveDate>,
    month: Option<NaiveDate>,
    pub(super) filter: bool,
}

fn eligible(m: &Message, origin: Origin, c: &Chat, local: &Local, prefs: &Prefs, now: i64) -> bool {
    m.chat == c.id
        && m.id > 0
        && m.meta.pending.is_none()
        && origin.includes(m)
        && local.accepts(m, c.kind, prefs)
        && m.expires.is_none_or(|expiry| expiry > now)
}

impl Desk {
    pub(super) fn cancel_location(&mut self) {
        self.stop_post();
        if let Some(ticket) = self.travel.pending.take() {
            self.cancel_read(ticket);
            self.viewport.jump = None;
        }
        self.viewport.jump_offset = None;
        self.viewport.start_unread = false;
        self.viewport.retry = None;
        if let Some((ticket, _)) = self.viewport.locating.take() {
            self.cancel_read(ticket);
        }
    }
    pub(super) fn begin_unread_if_needed(&mut self, c: &Chat, prefs: &Prefs) {
        if !self.viewport.start_unread {
            return;
        }
        let Some(h) = self.histories.get(&c.id) else {
            return;
        };
        if self.viewport.jump.is_some()
            || self.viewport.restore.is_some()
            || h.lookback.is_some()
            || c.unread == 0
            || c.read_in >= c.last_id
        {
            self.viewport.start_unread = false;
            return;
        }
        if !h.initial || h.recovery.is_some() {
            return;
        }
        let point = Origin::Unread(c.read_in);
        let now = chrono::Utc::now().timestamp();
        self.viewport.start_unread = false;
        if h.end
            || h.first()
                .is_some_and(|m| m.id > 0 && m.id <= c.read_in.saturating_add(1))
            || h.after(c.read_in)
                .filter(|m| m.id > 0 && !m.outgoing)
                .take(c.unread as usize)
                .count()
                >= c.unread as usize
        {
            if let Some(id) = h
                .after(c.read_in)
                .find(|m| eligible(m, point, c, &self.local, prefs, now))
                .map(|v| v.id)
            {
                self.viewport.marker = Some(id);
                self.viewport.jump = Some(id);
                self.viewport.to_end = false;
            }
        } else {
            self.locate(c.id, point);
        }
    }
    pub(super) fn locate(&mut self, chat: ChatId, point: Origin) {
        if self.active != Some(chat) {
            return;
        }
        if let Some(top) = point.topic()
            && !self
                .threads
                .current
                .as_ref()
                .is_some_and(|v| v.chat == chat && v.top == top && v.post.is_none())
        {
            return;
        }
        self.cancel_location();
        if let Some(top) = point.topic() {
            self.cancel_thread_pages();
            let Some(l) = self
                .histories
                .get_mut(&chat)
                .and_then(|h| h.lookback.as_mut())
                .filter(|l| l.thread && l.anchor == top)
            else {
                return;
            };
            // 'Latest' must be able to load the tail even when the first request fails.
            if point.date().is_none() {
                l.latest = false;
            }
            self.viewport.to_end = false;
        } else if self.threads.current.is_some() {
            self.leave_thread();
        }
        self.update_read = None;
        self.viewport.jump = None;
        self.viewport.locating = Some((self.request(Request::Locate(chat, point)), point));
    }
    pub(super) fn location_ready(
        &mut self,
        chat: ChatId,
        origin: Origin,
        ticket: Ticket,
        result: Result<Reply, String>,
        ctx: &Context,
        prefs: &Prefs,
    ) {
        if self.active != Some(chat) || self.viewport.locating != Some((ticket, origin)) {
            return;
        }
        ctx.request_repaint();
        self.viewport.locating = None;
        let (messages, older_end, newer_end) = match result {
            Ok(Reply::Around {
                messages,
                older_end,
                newer_end,
            }) => (messages, older_end, newer_end),
            Err(reason) => {
                self.viewport.retry = Some(origin);
                self.notify(reason);
                return;
            }
            _ => return,
        };
        let previous = if origin.date().is_some() {
            self.reading_position()
        } else {
            None
        };
        let Some(c) = self.chats.get(&chat) else {
            return;
        };
        let mut messages = messages;
        let origin = match origin {
            Origin::Unread(after) => Origin::Unread(after.max(c.read_in)),
            Origin::TopicUnread { top, after } => {
                let Some(tab) = self
                    .threads
                    .current
                    .as_ref()
                    .filter(|v| v.chat == chat && v.top == top && v.post.is_none())
                else {
                    return;
                };
                messages.retain(|m| m.chat == chat && (m.id == top || m.forum_topic() == top));
                Origin::TopicUnread {
                    top,
                    after: after.max(tab.read),
                }
            }
            Origin::TopicDate { top, .. } => {
                if !self
                    .threads
                    .current
                    .as_ref()
                    .is_some_and(|v| v.chat == chat && v.top == top && v.post.is_none())
                {
                    return;
                }
                messages.retain(|m| m.chat == chat && (m.id == top || m.forum_topic() == top));
                origin
            }
            Origin::Date(_) => origin,
        };
        let h = self.histories.entry(chat).or_default();
        let now = chrono::Utc::now().timestamp();
        let target = messages
            .iter()
            .filter(|m| {
                !h.deleted.contains(&m.id) && eligible(m, origin, c, &self.local, prefs, now)
            })
            .min_by_key(|m| m.id)
            .map(|m| (m.id, m.time));
        let Some((id, time)) = target else {
            if origin.date().is_some() {
                self.notify("Начиная с этой даты доступных сообщений нет");
            } else if !newer_end
                && let Some(last) = messages.iter().map(|m| m.id).max()
                && let Some(next) = match origin {
                    Origin::Unread(after) if last > after => Some(Origin::Unread(last)),
                    Origin::TopicUnread { top, after } if last > after.max(top) => {
                        Some(Origin::TopicUnread { top, after: last })
                    }
                    _ => None,
                }
            {
                // Continue in the same topic when a page has only hidden/outgoing rows.
                self.viewport.retry = Some(next);
            } else {
                self.latest(chat);
            }
            return;
        };
        self.selected.clear();
        if origin.topic().is_none() && h.position(id).is_some() {
            h.lookback = None;
        } else if !h.show_around(id, messages, older_end, newer_end, now) {
            self.notify("Сообщение больше недоступно");
            if matches!(origin, Origin::TopicUnread { .. }) {
                self.latest(chat);
            }
            return;
        } else if let Some(top) = origin.topic()
            && let Some(page) = h.lookback.as_mut()
        {
            page.anchor = top;
            page.thread = true;
        }
        if let Some(pos) = previous {
            self.travel.forward.clear();
            Travel::record(&mut self.travel.back, pos);
        }
        self.viewport = Viewport::default();
        self.viewport.jump = Some(id);
        self.update_read = None;
        self.last_update = 0;
        if let Some(start) = origin.date() {
            if local_time(time).date_naive() != local_time(i64::from(start)).date_naive() {
                self.notify("В этот день сообщений нет. Показано ближайшее следующее");
            }
        } else {
            self.viewport.marker = Some(id);
        }
    }
    pub(super) fn locating_message(&mut self, ui: &mut Ui, r: Rect, t: Theme) -> bool {
        let loading = self.viewport.locating.map(|(_, o)| o);
        let Some(origin) = loading.or(self.viewport.retry) else {
            return false;
        };
        let top = r.center() - vec2(0., 42.);
        let title = match (loading.is_some(), origin) {
            (true, Origin::Date(_) | Origin::TopicDate { .. }) => "Ищем дату…",
            (true, Origin::Unread(_) | Origin::TopicUnread { .. }) => "Ищем первое непрочитанное…",
            (false, Origin::Date(_) | Origin::TopicDate { .. }) => "Переход к дате",
            (false, _) => "Переход к непрочитанным",
        };
        text(
            ui.painter(),
            top,
            Align2::CENTER_CENTER,
            title,
            normal(14.),
            t.soft,
        );
        if loading.is_none()
            && button(
                ui,
                "retry-locate",
                centered(top + vec2(0., 44.), 204., 38.),
                "Продолжить поиск",
                true,
                t,
            )
            .clicked()
            && let Some(chat) = self.active
        {
            self.locate(chat, origin);
        }
        if button(
            ui,
            "stop-locate",
            centered(
                top + vec2(0., if loading.is_some() { 44. } else { 91. }),
                204.,
                38.,
            ),
            if origin.date().is_some() {
                "Отмена"
            } else {
                "К последним"
            },
            false,
            t,
        )
        .clicked()
        {
            self.cancel_location();
            if origin.date().is_none()
                && let Some(chat) = self.active
            {
                self.latest(chat);
            }
        }
        true
    }
}

pub(super) fn local_day_start(day: NaiveDate) -> Option<i32> {
    // Some time zones skip local midnight at a daylight saving transition.
    (0..24 * 60).find_map(|minute| {
        let local = day.and_hms_opt(minute / 60, minute % 60, 0)?;
        let seconds = Clock.from_local_datetime(&local).earliest()?.timestamp();
        i32::try_from(seconds).ok()
    })
}
fn move_month(first: NaiveDate, delta: i32) -> Option<NaiveDate> {
    let index = first
        .year()
        .checked_mul(12)?
        .checked_add(first.month0() as i32)?
        .checked_add(delta)?;
    NaiveDate::from_ymd_opt(index.div_euclid(12), index.rem_euclid(12) as u32 + 1, 1)
}
impl Desk {
    pub(super) fn open_calendar(&mut self, chat: ChatId) {
        if self.active != Some(chat) {
            return;
        }
        let today = Clock::now().date_naive();
        let day = self
            .viewport
            .anchor()
            .and_then(|(id, _)| self.histories.get(&chat)?.get(id))
            .map(|m| local_time(m.time).date_naive())
            .unwrap_or(today)
            .min(today);
        self.calendar = Calendar {
            selected: Some(day),
            month: day.with_day(1),
            filter: false,
        };
        self.sheet = Sheet::Calendar(chat);
    }
    pub(super) fn search_day(&mut self, chat: ChatId) {
        self.open_calendar(chat);
        self.calendar.filter = true;
        if let Some((start, _)) = self.find.interval {
            self.calendar.selected = Some(start);
            self.calendar.month = start.with_day(1);
        }
    }
    pub(super) fn calendar_form(&mut self, ui: &mut Ui, r: Rect, t: Theme, chat: ChatId) {
        const MONTHS: [&str; 12] = [
            "Январь",
            "Февраль",
            "Март",
            "Апрель",
            "Май",
            "Июнь",
            "Июль",
            "Август",
            "Сентябрь",
            "Октябрь",
            "Ноябрь",
            "Декабрь",
        ];
        if self.active != Some(chat) {
            self.sheet = Sheet::None;
            return;
        }
        let p = ui.painter().clone();
        let today = Clock::now().date_naive();
        let min = NaiveDate::from_ymd_opt(2013, 1, 1).unwrap();
        let mut day = self.calendar.selected.unwrap_or(today).clamp(min, today);
        let mut month = self
            .calendar
            .month
            .unwrap_or(today)
            .with_day(1)
            .unwrap()
            .clamp(min, today);
        let top = r.top() + 18.;
        let mut delta = 0;
        for (direction, x, icon, tip, key) in [
            (
                -1,
                r.left() + 18.,
                Icon::Back,
                "Предыдущий месяц",
                Key::PageUp,
            ),
            (
                1,
                r.right() - 18.,
                Icon::Next,
                "Следующий месяц",
                Key::PageDown,
            ),
        ] {
            if icon_button(
                ui,
                ("calendar-slide", direction),
                pos2(x, top),
                icon,
                tip,
                t,
            )
            .clicked()
                || ui.input_mut(|i| i.consume_key(Modifiers::NONE, key))
            {
                delta = direction;
            }
        }
        let center = r.center().x;
        let name = MONTHS[month.month0() as usize];
        let title = centered(pos2(center - 45., top), 107., 34.);
        Popup::menu(&button(ui, "month-menu", title, name, false, t)).show(|ui| {
            for (i, name) in MONTHS.iter().enumerate() {
                let date = month.with_month0(i as u32).unwrap();
                if date <= today && ui.selectable_label(date == month, *name).clicked() {
                    delta = date.month() as i32 - month.month() as i32;
                    ui.close();
                }
            }
        });
        let years = centered(pos2(center + 58., top), 79., 34.);
        Popup::menu(&button(
            ui,
            "year-menu",
            years,
            &month.year().to_string(),
            false,
            t,
        ))
        .show(|ui| {
            ScrollArea::vertical().max_height(296.).show(ui, |ui| {
                for year in (min.year()..=today.year()).rev() {
                    if ui
                        .selectable_label(year == month.year(), year.to_string())
                        .clicked()
                    {
                        delta = (year - month.year()) * 12;
                        ui.close();
                    }
                }
            });
        });
        if delta != 0
            && let Some(next) = move_month(month, delta)
        {
            month = next.clamp(min, today.with_day(1).unwrap());
            let end = move_month(month, 1).unwrap().pred_opt().unwrap();
            day = month.with_day(day.day().min(end.day())).unwrap().min(today);
        }
        let step = r.width() / 7.;
        let row = ((r.height() - 162.) / 6.).clamp(22., 43.);
        for (i, name) in ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"]
            .into_iter()
            .enumerate()
        {
            text(
                &p,
                pos2(r.left() + step * (i as f32 + 0.5), r.top() + 65.),
                Align2::CENTER_CENTER,
                name,
                bold(12.),
                t.dim,
            );
        }
        let offset = i64::from(month.weekday().num_days_from_monday());
        let mut picked = None;
        let mut accept = false;
        for i in 0..42 {
            let date = month + chrono::TimeDelta::days(i - offset);
            let at = pos2(
                r.left() + step * ((i % 7) as f32 + 0.5),
                r.top() + 83. + row * ((i / 7) as f32 + 0.5),
            );
            let disabled = date > today || date < min;
            let fill = date == day;
            let radius = (row * 0.44).min(18.);
            let button = (!disabled)
                .then(|| hit(ui, ("calendar-day", i), centered(at, step - 3., row - 2.)));
            if fill {
                p.circle_filled(at, radius, t.action);
            } else if date == today {
                p.circle_stroke(at, radius, Stroke::new(1.4, t.accent));
            } else if button.as_ref().is_some_and(Response::hovered) {
                p.circle_filled(at, radius, t.surface);
            }
            let ink = if fill {
                Color32::WHITE
            } else if disabled {
                alpha(t.dim, 91)
            } else if date.month() != month.month() {
                t.dim
            } else {
                t.text
            };
            text(&p, at, Align2::CENTER_CENTER, date.day(), normal(14.), ink);
            if let Some(button) = button
                && button.clicked()
            {
                picked = Some(date);
                accept = button.double_clicked();
            }
        }
        if let Some(date) = picked {
            day = date;
            month = date.with_day(1).unwrap();
        }
        self.calendar.selected = Some(day);
        self.calendar.month = Some(month);
        let y = r.bottom() - 43.;
        let today_area = xy(r.left(), y, 92., 43.);
        if button(ui, "go-today", today_area, "Сегодня", false, t).clicked() {
            self.calendar = Calendar {
                selected: Some(today),
                month: today.with_day(1),
                filter: self.calendar.filter,
            };
        }
        let go = Rect::from_min_max(today_area.right_top() + vec2(10., 0.), r.max);
        let verb = if self.calendar.filter {
            "Найти за"
        } else {
            "К"
        };
        let target = format!("{verb} {}", day.format("%d.%m.%Y"));
        if accept
            || button(ui, "date-jump", go, &target, true, t).clicked()
            || ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter))
        {
            if let Some(start) = local_day_start(day) {
                self.sheet = Sheet::None;
                if self.calendar.filter {
                    self.find.interval = Some((day, day));
                    self.perform_find(false);
                    return;
                }
                if self.details_visible {
                    self.side = Side::None;
                }
                let origin = self
                    .threads
                    .current
                    .as_ref()
                    .filter(|v| v.chat == chat && v.post.is_none())
                    .map_or(Origin::Date(start), |v| Origin::TopicDate {
                        top: v.top,
                        start,
                    });
                self.locate(chat, origin);
            } else {
                self.notify("Проверьте дату и часовой пояс");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn calendar_local_midnight_and_month_changes_are_valid() {
        for (y, m, d) in [
            (2013, 1, 1),
            (2024, 2, 29),
            (2024, 3, 31),
            (2025, 10, 26),
            (2026, 12, 31),
        ] {
            let date = NaiveDate::from_ymd_opt(y, m, d).unwrap();
            let at = local_day_start(date).unwrap();
            assert_eq!(local_time(i64::from(at)).date_naive(), date);
            assert!(local_time(i64::from(at) - 1).date_naive() < date);
            assert_eq!(
                move_month(move_month(date, 1).unwrap(), -1),
                date.with_day(1)
            );
        }
        assert_eq!(
            move_month(NaiveDate::from_ymd_opt(2024, 1, 31).unwrap(), -1),
            NaiveDate::from_ymd_opt(2023, 12, 1)
        );
    }
}

#[derive(Clone, Copy)]
struct Position {
    chat: ChatId,
    id: MsgId,
    offset: f64,
    primary: bool,
    marker: Option<MsgId>,
}
#[derive(Default)]
pub(super) struct Travel {
    back: VecDeque<Position>,
    forward: VecDeque<Position>,
    pub(super) pending: Option<Ticket>,
    pub(super) resolving: Option<post_links::Pending>,
    pub(super) media_link: Option<post_links::Jump>,
}
impl Travel {
    pub(super) fn clear(&mut self) {
        self.back.clear();
        self.forward.clear();
    }
    pub(super) fn can_back(&self) -> bool {
        !self.back.is_empty()
    }
    pub(super) fn removed(&mut self, chat: ChatId, ids: &[MsgId]) {
        for list in [&mut self.back, &mut self.forward] {
            list.retain(|p| p.chat != chat || !ids.contains(&p.id));
            for p in list {
                if p.chat == chat && p.marker.is_some_and(|id| ids.contains(&id)) {
                    p.marker = None;
                }
            }
        }
    }
    fn record(stack: &mut VecDeque<Position>, position: Position) {
        if stack.back().is_some_and(|last| {
            last.chat == position.chat
                && last.id == position.id
                && (last.offset - position.offset).abs() < 1.
        }) {
            return;
        }
        if stack.len() == 32 {
            stack.pop_front();
        }
        stack.push_back(position);
    }
}
impl Desk {
    fn reading_position(&self) -> Option<Position> {
        let chat = self.active?;
        let h = self.histories.get(&chat)?;
        let (id, offset) = self.viewport.history_anchor(true)?;
        if id <= 0 || h.visible().position(id).is_none() {
            return None;
        }
        Some(Position {
            chat,
            id,
            offset,
            primary: h.lookback.is_none(),
            marker: self.viewport.marker,
        })
    }
    pub(super) fn remember_position(&mut self) {
        if self.viewport.jump.is_some() || self.viewport.locating.is_some() {
            return;
        }
        if let Some(pos) = self.reading_position() {
            self.travel.forward.clear();
            Travel::record(&mut self.travel.back, pos);
        }
    }
    pub(super) fn follow_message(&mut self, chat: ChatId, id: MsgId) {
        if self.active == Some(chat) {
            self.remember_position();
        }
        self.jump(chat, id);
    }
    pub(super) fn move_in_history(&mut self, forward: bool) {
        let start = self.reading_position();
        let stack = if forward {
            &mut self.travel.forward
        } else {
            &mut self.travel.back
        };
        let Some(position) = stack.pop_back() else {
            return;
        };
        let chat = position.chat;
        if self.active != Some(chat) {
            self.travel.clear();
            return;
        }
        if self.travel.pending.is_none()
            && let Some(pos) = start
        {
            Travel::record(
                if forward {
                    &mut self.travel.back
                } else {
                    &mut self.travel.forward
                },
                pos,
            );
        }
        if position.primary
            && let Some(h) = self.histories.get_mut(&chat)
            && h.lookback.take().is_some()
        {
            self.viewport = Viewport::default();
            self.selected.clear();
        }
        if let Some(v) = &self.threads.current {
            self.thread_jump(chat, v.top, position.id);
        } else {
            self.jump(chat, position.id);
        }
        self.viewport.jump_offset = Some(position.offset);
        self.viewport.marker = position.marker;
    }
}
