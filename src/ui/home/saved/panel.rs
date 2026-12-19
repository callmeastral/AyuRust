use super::*;
impl Desk {
    pub(in crate::ui::home) fn saved_panel(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
    ) {
        if self.active != Some(self.me) || prefs.streamer {
            self.sheet = Sheet::None;
            return;
        }
        let p = ui.painter().clone();
        let input = field(
            ui,
            "saved-filter",
            xy(r.left(), r.top(), r.width() - 48., 41.),
            &mut self.saves.query,
            "Найти исходный чат",
            false,
            t,
        );
        if input.changed() {
            self.saves.filter();
        }
        if icon_button(
            ui,
            "saved-reload",
            r.right_top() + vec2(-18., 20.),
            Icon::Refresh,
            "Обновить",
            t,
        )
        .clicked()
        {
            self.fetch_saved(false);
        }
        let now = chrono::Utc::now().timestamp();
        let y = r.top() + 62.;
        let n = self.saves.selected.len();
        let status = if self.saves.loading.is_some() {
            "Загружаем чаты…".to_string()
        } else if self.saves.pin.is_some() {
            "Обновляем закрепление…".into()
        } else if n == 0 && self.saves.query.is_empty() {
            "Сохранённых сообщений пока нет".into()
        } else if n == 0 {
            "Совпадений нет".into()
        } else {
            format!(
                "По чатам · {n}{}",
                if self.saves.next.is_some() { "+" } else { "" }
            )
        };
        line(
            &p,
            pos2(r.left() + 3., y),
            r.width() - 6.,
            status,
            bold(13.),
            t.soft,
        );
        let mut list = child(
            ui,
            "saved-rows",
            Rect::from_min_max(pos2(r.left(), y + 18.), r.max),
        );
        let mut picked = None;
        let mut pin = None;
        let mut more = false;
        let loading = self.saves.loading.is_some();
        let extra = self.saves.next.is_some() || !self.saves.error.is_empty();
        ScrollArea::vertical()
            .id_salt(("saved-sources", &self.saves.query))
            .show_rows(&mut list, 60., n + usize::from(extra), |ui, range| {
                for i in range {
                    let Some(&idx) = self.saves.selected.get(i) else {
                        if !self.saves.error.is_empty() {
                            ui.colored_label(t.red, &self.saves.error);
                        }
                        if !loading
                            && ui
                                .button(if self.saves.error.is_empty() {
                                    "Загрузить ещё"
                                } else {
                                    "Повторить"
                                })
                                .clicked()
                        {
                            more = true;
                        }
                        continue;
                    };
                    let row = &mut self.saves.rows[idx];
                    let (area, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 60.), Sense::hover());
                    let body = Rect::from_min_max(area.min, area.max - vec2(44., 0.));
                    let res = hit(ui, ("saved-row", row.id), body);
                    let p = ui.painter();
                    if res.hovered() {
                        p.rect_filled(area, 11, t.hover);
                    }
                    let center = body.left_center() + vec2(25., 0.);
                    if row.id == ANONYMOUS_SAVED {
                        p.circle_filled(center, 20., alpha(t.dim, 40));
                        icon(p, Icon::Eye, center, 20., t.soft);
                    } else {
                        self.images.avatar(p, center, 41., row, prefs, t);
                    }
                    let at = body.left_center() + vec2(56., 0.);
                    let width = body.width() - 58.;
                    line(p, at - vec2(0., 10.), width, &row.title, bold(14.5), t.text);
                    if let Some(end) = row.preview_expires {
                        if end <= now {
                            row.preview.clear();
                            row.preview_expires = None;
                        } else {
                            ui.ctx()
                                .request_repaint_after(Duration::from_secs((end - now) as u64));
                        }
                    }
                    let policy = previews::Filter {
                        local: &self.local,
                        prefs,
                        history: self.histories.get(&self.me),
                        now,
                    };
                    let summary = if row.preview.is_empty()
                        || !policy.allows(
                            (self.me, Kind::Saved),
                            row.last_id,
                            row.preview_source,
                            &row.preview,
                            row.preview_expires,
                        ) {
                        row.kind.label()
                    } else {
                        &row.preview
                    };
                    line(p, at + vec2(0., 11.), width, summary, normal(13.), t.soft);
                    let pin_at = area.right_center() - vec2(20., 0.);
                    let toggle = hit(ui, ("source-pin", row.id), centered(pin_at, 36., 36.))
                        .on_hover_text(if row.pinned {
                            "Открепить в «Избранном»"
                        } else {
                            "Закрепить в «Избранном»"
                        });
                    if toggle.hovered() {
                        ui.painter().circle_filled(pin_at, 17., t.surface);
                    }
                    icon(
                        ui.painter(),
                        Icon::Pin,
                        pin_at,
                        17.,
                        if row.pinned || toggle.hovered() {
                            t.accent
                        } else {
                            alpha(t.dim, 140)
                        },
                    );
                    if res.clicked() {
                        picked = Some((row.id, row.title.clone()));
                    }
                    if toggle.clicked() {
                        pin = Some((row.id, !row.pinned));
                    }
                }
            });
        if input.lost_focus()
            && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter))
            && let Some(&idx) = self.saves.selected.first()
        {
            let v = &self.saves.rows[idx];
            picked = Some((v.id, v.title.clone()));
        }
        if let Some((id, title)) = picked {
            self.browse_source(id, title);
        } else if let Some((id, on)) = pin {
            self.pin_saved(id, on);
        } else if more {
            self.fetch_saved(self.saves.next.is_some());
        }
    }
}
