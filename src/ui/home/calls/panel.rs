use super::*;
pub(super) const HEIGHT: f32 = 68.;

fn tabs(ui: &Ui, r: Rect, tab: Tab, t: Theme) -> Option<Tab> {
    let mut chosen = None;
    let labels = [
        ("Все", Tab::All, 0.15),
        ("Пропущенные", Tab::Missed, 0.34),
        ("Видео", Tab::Video, 0.2),
        ("Исходящие", Tab::Outgoing, 0.31),
    ];
    let p = ui.painter();
    p.rect_filled(r, 11, t.surface);
    let mut x = r.left();
    for (i, (label, kind, width)) in labels.into_iter().enumerate() {
        let tile = xy(x, r.top(), r.width() * width, r.height()).shrink2(vec2(1.5, 2.));
        let response = hit(ui, ("calls-tab", i), tile);
        if response.clicked() {
            chosen = Some(kind)
        }
        if kind == tab || response.hovered() {
            p.rect_filled(tile, 9, if kind == tab { t.panel } else { t.hover });
        }
        center_text(
            p,
            tile.center(),
            tile.width() - 4.,
            label,
            bold(if r.width() < 350. { 11.5 } else { 13. }),
            if kind == tab { t.accent } else { t.soft },
        );
        x += r.width() * width;
    }
    chosen
}

impl Desk {
    pub(in crate::ui::home) fn call_panel(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
    ) {
        if prefs.streamer || self.obscured || !self.calls.active {
            self.sheet = Sheet::None;
            self.close_calls();
            return;
        }
        let p = ui.painter().clone();
        let now = chrono::Utc::now().timestamp();
        let top = xy(r.left(), r.top(), r.width() - 46., 39.);
        if let Some(id) = self.calls.source {
            let back = icon_button(
                ui,
                "calls-all",
                top.left_center() + vec2(16., 0.),
                Icon::Back,
                "Все звонки",
                t,
            );
            let name = self
                .chats
                .get(&id)
                .or_else(|| self.calls.peers.get(&id))
                .map_or_else(|| "Личный чат".into(), |v| self.title(v, prefs));
            line(
                &p,
                top.left_center() + vec2(40., 0.),
                top.width() - 43.,
                name,
                bold(15.),
                t.text,
            );
            if back.clicked() {
                self.load_calls(None, self.calls.tab)
            }
        } else {
            let res = field(
                ui,
                "calls-query",
                top,
                &mut self.calls.query,
                "Поиск по имени или @username",
                false,
                t,
            );
            if res.changed() {
                self.calls.dirty = true;
                self.calls.scroll.jump(0.);
            }
        }
        if icon_button(
            ui,
            "refresh-calls",
            r.right_top() + vec2(-18., 19.),
            Icon::Refresh,
            "Обновить журнал",
            t,
        )
        .clicked()
        {
            let tab = self.calls.tab;
            let query = std::mem::take(&mut self.calls.query);
            self.open_calls(self.calls.source, tab == Tab::Missed);
            self.calls.query = query;
            self.calls.tab = tab;
        }
        let band = xy(r.left(), top.bottom() + 10., r.width(), 36.);
        if let Some(tab) = tabs(ui, band, self.calls.tab, t) {
            self.load_calls(self.calls.source, tab)
        }
        self.calls.reindex(now);
        if let Some(at) = self.calls.expires {
            ui.ctx()
                .request_repaint_after(Duration::from_secs((at - now).max(1) as u64))
        }
        let bottom = xy(r.left(), r.bottom() - 40., r.width(), 40.);
        let area = Rect::from_min_max(
            band.left_bottom() + vec2(0., 9.),
            bottom.right_top() - vec2(0., 6.),
        );
        let journal = &mut self.calls;
        let count = journal.shown.len();
        let view = child(ui, "phone-log", area);
        let paint = view.painter();
        journal
            .scroll
            .resize(count as f64 * HEIGHT as f64, area.height() as f64);
        scroll_input(&view, area, &mut journal.scroll, prefs.motion(), true);
        let offset = journal.scroll.offset() as f32;
        let first = (offset / HEIGHT) as usize;
        let last = count.min(first + (area.height() / HEIGHT).ceil() as usize + 1);
        let mut redial = None;
        let mut visit = None;
        let mut peer = None;
        for i in first..last {
            let item = journal.entries[journal.shown[i]];
            let Some(person) = journal.peers.get(&item.chat) else {
                continue;
            };
            let call = item.call;
            let row = xy(
                area.left(),
                area.top() + i as f32 * HEIGHT - offset,
                area.width() - 11.,
                HEIGHT - 2.,
            );
            let compact = row.width() < 335.;
            let filter = journal.source.is_none() && !compact;
            let meta_w = if filter { 40. } else { 0. };
            let slot = xy(
                row.left(),
                row.top(),
                row.width() - meta_w - 40.,
                row.height(),
            );
            let res = hit(&view, ("jump-call", item.chat, item.id), slot);
            if res.hovered() {
                paint.rect_filled(row, 12, t.hover);
            }
            if res.clicked() {
                visit = Some(item)
            }
            let date = local_time(item.time);
            res.on_hover_text(format!(
                "{}  ·  {}\nОткрыть в чате",
                call.label(),
                date.format("%d.%m.%Y %H:%M")
            ));
            let avatar = row.left_center() + vec2(28., 0.);
            self.images.avatar(paint, avatar, 43., person, prefs, t);
            let shade = if call.missed() { t.red } else { t.text };
            let start = row.left() + 59.;
            let end = slot.right() - 6.;
            let stamp = if date.date_naive() == local_time(now).date_naive() {
                time_label(item.time, false)
            } else if compact {
                date.format("%d.%m.%y").to_string()
            } else {
                date.format("%d.%m  %H:%M").to_string()
            };
            let mark = text(
                paint,
                pos2(end, row.top() + 21.),
                Align2::RIGHT_CENTER,
                stamp,
                normal(12.),
                t.dim,
            );
            let label = self.local.aliases.get(&item.chat).unwrap_or(&person.title);
            line(
                paint,
                pos2(start, row.top() + 21.),
                (mark.left() - start - 8.).max(15.),
                label,
                bold(15.),
                shade,
            );
            let y = row.bottom() - 21.;
            let cue = if call.missed() {
                t.red
            } else if call.outgoing {
                t.accent
            } else {
                t.green
            };
            icon(
                paint,
                if call.outgoing {
                    Icon::Outgoing
                } else {
                    Icon::Incoming
                },
                pos2(start + 7., y),
                15.5,
                cue,
            );
            let mut sub = call.direction().to_string();
            if let Some(reason) = call.detail() {
                sub.push_str(" · ");
                sub.push_str(reason)
            }
            if call.seconds != 0 {
                sub.push_str(" · ");
                sub.push_str(&call.duration())
            }
            line(
                paint,
                pos2(start + 19., y),
                end - start - 21.,
                sub,
                normal(13.),
                if call.missed() { t.red } else { t.soft },
            );
            if icon_button(
                &view,
                ("redial", item.chat, item.id),
                row.right_center() - vec2(18. + meta_w, 0.),
                if call.video {
                    Icon::VideoCall
                } else {
                    Icon::Phone
                },
                if call.video {
                    "Видеозвонок"
                } else {
                    "Позвонить по аудио"
                },
                t,
            )
            .clicked()
            {
                redial = Some((person.clone(), call.video));
            }
            if filter
                && icon_button(
                    &view,
                    ("calls-peer", item.chat, item.id),
                    row.right_center() - vec2(17., 0.),
                    Icon::Filter,
                    "Звонки с этим человеком",
                    t,
                )
                .clicked()
            {
                peer = Some(item.chat)
            }
            if i + 1 < count {
                paint.hline(
                    start..=row.right() - 3.,
                    row.bottom(),
                    Stroke::new(0.7, alpha(t.border, 137)),
                );
            }
        }
        scrollbar(&view, "calls-scroll", area, &mut journal.scroll, t);
        if count == 0 {
            let label = if journal.pending.is_some() {
                "Загружаю звонки…"
            } else if !journal.error.is_empty() {
                "Не удалось загрузить звонки"
            } else if !journal.query.is_empty() {
                "В загруженных звонках совпадений нет"
            } else if journal.tab == Tab::Missed {
                "Нет пропущенных звонков"
            } else {
                "Здесь пока нет звонков"
            };
            icon(
                paint,
                Icon::Phone,
                area.center() - vec2(0., 21.),
                33.,
                t.dim,
            );
            center_text(
                paint,
                area.center() + vec2(0., 21.),
                area.width() - 12.,
                label,
                normal(14.),
                t.dim,
            );
        }
        let mut load = false;
        if !journal.error.is_empty() {
            line(
                &p,
                bottom.left_center(),
                bottom.width() - 135.,
                &journal.error,
                normal(12.),
                t.red,
            );
            load = button(
                ui,
                "retry-calls",
                xy(bottom.right() - 120., bottom.top(), 120., 40.),
                "Повторить",
                false,
                t,
            )
            .clicked();
        } else if journal.pending.is_some() {
            center_text(
                &p,
                bottom.center(),
                bottom.width(),
                "Загрузка…",
                normal(13.),
                t.dim,
            );
        } else if journal.next > 0 {
            load = button(ui, "more-calls", bottom, "Загрузить предыдущие", false, t).clicked()
                || (journal.query.trim().is_empty()
                    && count > 0
                    && journal.scroll.limit() > 0.
                    && journal.scroll.remaining() < HEIGHT as f64 * 2.
                    && ui.rect_contains_pointer(area));
        } else {
            center_text(
                &p,
                bottom.center(),
                bottom.width(),
                format!("Показано звонков · {count}"),
                normal(13.),
                t.dim,
            );
        }
        if let Some((person, video)) = redial {
            self.voice_contact(person, video, prefs)
        } else if let Some(item) = visit {
            self.visit_call(item, prefs)
        } else if let Some(id) = peer {
            self.load_calls(Some(id), self.calls.tab)
        } else if load {
            self.more_calls()
        }
    }
}
