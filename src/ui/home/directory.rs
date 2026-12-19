use super::*;
use crate::telegram::DirectoryRow;

#[derive(Default)]
pub(super) struct Directory {
    query: String,
    people: bool,
    dirty: Option<Instant>,
    pending: Option<Ticket>,
    more: bool,
    focused: bool,
    error: String,
    rows: Vec<DirectoryRow>,
    scroll: Scroll,
    seen: HashSet<Vec<u8>>,
}
impl Directory {
    pub fn start_now(&mut self) {
        self.dirty = Some(Instant::now() - Duration::from_secs(1));
    }
    pub fn clear(&mut self) {
        if self.focused || !self.rows.is_empty() || self.pending.is_some() || !self.query.is_empty()
        {
            *self = Self::default();
        }
    }
    fn changed(&mut self) {
        self.rows.clear();
        self.scroll.jump(0.);
        self.pending = None;
        self.error.clear();
        self.more = false;
        self.seen.clear();
        self.dirty = Some(Instant::now());
    }
    pub fn failed(&mut self, ticket: Ticket, err: String) -> bool {
        if self.pending != Some(ticket) {
            return false;
        }
        self.pending = None;
        self.error = err;
        self.more = false;
        true
    }
    pub fn receive(&mut self, ticket: Ticket, rows: Vec<DirectoryRow>, more: bool) {
        if self.pending != Some(ticket) {
            return;
        }
        self.pending = None;
        let mut ids = self
            .rows
            .iter()
            .filter_map(|row| row.message.as_ref().map(|m| (m.chat, m.id)))
            .collect::<HashSet<_>>();
        let old = self.rows.len();
        self.rows.extend(rows.into_iter().filter(|r| {
            r.message
                .as_ref()
                .is_none_or(|m| ids.insert((m.chat, m.id)))
        }));
        self.more = more && self.rows.len() > old;
    }
    pub fn web(&mut self, update: &WebRefresh) {
        for msg in self
            .rows
            .iter_mut()
            .filter_map(|r| r.message.as_deref_mut())
        {
            update.apply(msg);
        }
    }
    pub fn edit(&mut self, m: &Message) {
        for row in &mut self.rows {
            if let Some(v) = row.message.as_deref_mut()
                && v.id == m.id
                && v.chat == m.chat
                && v.edit_time <= m.edit_time
            {
                v.clone_from(m);
            }
        }
    }
    pub fn remove_private(&mut self, ids: &[MsgId]) {
        self.rows.retain(|r| {
            r.message
                .as_ref()
                .is_none_or(|m| m.chat <= -1_000_000_000_000 || !ids.contains(&m.id))
        });
    }
    pub fn remove(&mut self, chat: ChatId, ids: &[MsgId]) {
        self.rows.retain(|r| {
            r.message
                .as_ref()
                .is_none_or(|m| m.chat != chat || !ids.contains(&m.id))
        });
    }
}

impl Desk {
    pub(super) fn open_directory(&mut self, people: bool) {
        self.sheet = Sheet::Directory;
        self.directory = Directory {
            people,
            query: self.sidebar_search.trim().to_owned(),
            dirty: Some(Instant::now()),
            ..Default::default()
        };
    }

    pub(super) fn search_directory(&mut self, ui: &mut Ui, r: Rect, prefs: &Prefs, t: Theme) {
        let mut d = std::mem::take(&mut self.directory);
        let p = ui.painter().clone();
        let w = (r.width() - 10.) / 2.;
        for (i, title) in ["Сообщения", "Люди и каналы"].iter().enumerate() {
            let tile = xy(r.left() + i as f32 * (w + 10.), r.top(), w, 35.);
            let active = d.people == (i == 1);
            if button(ui, ("scope", i), tile, title, active, t).clicked() && !active {
                d.people = i == 1;
                d.changed();
            }
        }
        let resp = field(
            ui,
            "directory-query",
            xy(r.left(), r.top() + 47., r.width(), 42.),
            &mut d.query,
            if d.people {
                "Имя пользователя или название"
            } else {
                "Найти в переписках"
            },
            false,
            t,
        );
        if !d.focused {
            d.focused = true;
            resp.request_focus();
        }
        if resp.changed() {
            d.changed();
        }
        let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        let complete = d
            .dirty
            .is_some_and(|at| at.elapsed() >= Duration::from_millis(360));
        let q = d.query.trim();
        let area = Rect::from_min_max(r.min + vec2(0., 103.), r.max);
        let mut run = enter || complete;
        if d.dirty.is_some() {
            ui.ctx().request_repaint_after_secs(0.38);
        }
        if !d.error.is_empty() {
            let msg = p.layout(d.error.clone(), normal(14.), t.soft, r.width() - 22.);
            p.galley(area.left_top() + vec2(10., 16.), msg, t.soft);
            if button(
                ui,
                "repeat",
                centered(area.center(), 150., 39.),
                "Повторить",
                false,
                t,
            )
            .clicked()
            {
                run = true;
            }
        }
        if run {
            d.dirty = None;
            if d.pending.is_none() && !q.is_empty() {
                d.rows.clear();
                d.scroll.jump(0.);
                d.more = false;
                d.error.clear();
                d.pending = Some(self.request(Request::Directory {
                    query: q.to_owned(),
                    people: d.people,
                    more: false,
                }));
            }
        }
        let now = chrono::Utc::now().timestamp();
        d.rows.retain(|row| {
            row.message.as_ref().is_none_or(|m| {
                m.expires.is_none_or(|at| {
                    if at > now {
                        ui.ctx()
                            .request_repaint_after(Duration::from_secs((at - now) as u64));
                        true
                    } else {
                        false
                    }
                }) && !self
                    .histories
                    .get(&m.chat)
                    .is_some_and(|h| h.deleted.contains(&m.id))
            })
        });
        if d.rows.is_empty() && d.error.is_empty() {
            let msg = if q.is_empty() {
                "Введите запрос"
            } else if d.pending.is_some() || d.dirty.is_some() {
                "Поиск…"
            } else {
                "Ничего не найдено"
            };
            text(
                &p,
                area.center(),
                Align2::CENTER_CENTER,
                msg,
                normal(15.),
                t.dim,
            );
        }
        let view = child(ui, "directory-results", area);
        let p = view.painter().with_clip_rect(area);
        let height = 64.;
        d.scroll
            .resize(d.rows.len() as f64 * height, area.height() as f64);
        scroll_input(&view, area, &mut d.scroll, prefs.motion(), true);
        let start = (d.scroll.offset() / height) as usize;
        let end = (start + (area.height() as f64 / height).ceil() as usize + 1).min(d.rows.len());
        let mut selected = None;
        for i in start..end {
            let row = &d.rows[i];
            let chat = &row.peer;
            let y = (i as f64 * height - d.scroll.offset()) as f32 + area.top();
            let r = xy(area.left(), y, area.width() - 11., height as f32);
            let has_info = row.sponsor.as_ref().is_some_and(|s| !s.about.is_empty());
            let hot = if has_info {
                Rect::from_min_max(r.min, r.max - vec2(40., 0.))
            } else {
                r
            };
            let click = hit(&view, ("result", i), hot);
            if click.hovered() {
                p.rect_filled(r, 11, t.hover);
            }
            self.images
                .avatar(&p, r.left_center() + vec2(28., 0.), 41., chat, prefs, t);
            let x = r.left() + 59.;
            let mut limit = hot.right() - 7.;
            let label = if let Some(s) = &row.sponsor {
                if has_info {
                    let info = icon_button(
                        &view,
                        ("ad-info", i),
                        r.right_center() - vec2(19., 0.),
                        Icon::Info,
                        "Рекламодатель",
                        t,
                    );
                    Popup::menu(&info).show(|ui| {
                        ui.set_max_width(278.);
                        ui.label(&s.about);
                    });
                }
                if area.contains_rect(r)
                    && ui.input(|i| i.focused)
                    && !self.offline()
                    && !Popup::is_any_open(ui.ctx())
                    && d.seen.insert(s.key.clone())
                {
                    self.request(Request::SponsoredSeen(s.key.clone()));
                }
                "Реклама".to_owned()
            } else if let Some(m) = &row.message {
                time_label(m.time, false)
            } else {
                chat.kind.label().to_owned()
            };
            if hot.width() > 257. {
                let badge = text(
                    &p,
                    pos2(limit, y + 20.),
                    Align2::RIGHT_CENTER,
                    label,
                    normal(11.5),
                    if row.sponsor.is_some() {
                        t.accent
                    } else {
                        t.dim
                    },
                );
                limit = badge.left() - 7.;
            }
            line(
                &p,
                pos2(x, y + 21.),
                limit - x,
                self.title(chat, prefs),
                bold(14.5),
                t.text,
            );
            let desc = if prefs.streamer {
                "Скрыто".into()
            } else if let Some(m) = &row.message {
                m.preview()
            } else if !chat.username.is_empty() {
                format!("@{}", chat.username)
            } else {
                chat.info.clone()
            };
            line(
                &p,
                pos2(x, y + 43.),
                hot.right() - x - 7.,
                desc,
                normal(13.),
                t.soft,
            );
            if click.clicked() {
                selected = Some(i);
            }
        }
        scrollbar(&view, "directory-scroll", area, &mut d.scroll, t);
        if d.pending.is_none() && d.more && d.scroll.remaining() < 140. {
            d.pending = Some(self.request(Request::Directory {
                query: q.to_owned(),
                people: false,
                more: true,
            }));
        }
        if let Some(i) = selected {
            let row = &d.rows[i];
            if let Some(s) = &row.sponsor
                && !self.offline()
            {
                self.request(Request::SponsoredOpen {
                    key: s.key.clone(),
                    media: false,
                    fullscreen: false,
                });
            }
            let chat = row.peer.id;
            if let std::collections::hash_map::Entry::Vacant(e) = self.chats.entry(chat) {
                e.insert(row.peer.clone());
                self.order.push(chat);
                self.list_dirty = true;
            }
            self.sheet = Sheet::None;
            if let Some(m) = &row.message {
                self.jump(chat, m.id);
            } else {
                self.select(chat);
            }
            self.sidebar_search.clear();
            self.list_dirty = true;
        } else {
            self.directory = d;
        }
    }
}
