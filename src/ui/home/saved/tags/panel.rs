use super::*;

impl Desk {
    fn tag_symbol(&mut self, p: &Painter, at: Pos2, key: &ReactionKey, t: Theme, prefs: &Prefs) {
        if let ReactionKey::Custom(id) = key
            && self
                .images
                .draw_emoji(p, centered(at, 28., 28.), *id, t.text, prefs)
        {
            return;
        }
        text(
            p,
            at,
            Align2::CENTER_CENTER,
            key.label(),
            normal(22.),
            t.text,
        );
    }
    fn edit_tag_panel(&mut self, ui: &mut Ui, r: Rect, t: Theme, prefs: &Prefs) {
        let Some(key) = self.saves.tags.edit.as_ref().map(|v| v.old.key.clone()) else {
            return;
        };
        let p = ui.painter().clone();
        let at = r.center_top() + vec2(0., 51.);
        p.circle_filled(at, 36., alpha(t.accent, 33));
        self.tag_symbol(&p, at, &key, t, prefs);
        let panel = &mut self.saves.tags;
        let Some(editor) = panel.edit.as_mut() else {
            return;
        };
        let x = r.left();
        let y = r.top() + 116.;
        let w = r.width();
        let footer = xy(x, r.bottom() - 43., w, 43.);
        let busy = panel.renaming.is_some() || panel.waiting.is_some();
        let heading = if editor.old.title.is_empty() {
            "Без названия".to_owned()
        } else {
            format!("Сейчас «{}»", editor.old.title)
        };
        line(&p, pos2(x, y - 16.), w, &heading, bold(14.), t.soft);
        if !busy {
            let input = field(
                ui,
                "new-name",
                xy(x, y, w, 45.),
                &mut editor.input,
                "Название метки",
                false,
                t,
            );
            if editor.focus {
                input.request_focus();
                editor.focus = false;
            }
            if input.changed() {
                panel.error.clear();
            }
        } else {
            line(
                &p,
                pos2(x + 11., y + 21.),
                w - 16.,
                &editor.input,
                normal(15.),
                t.text,
            );
        }
        let count = editor.input.trim().chars().count();
        text(
            &p,
            pos2(r.right(), y + 62.),
            Align2::RIGHT_CENTER,
            format!("{count} / 12"),
            normal(12.5),
            if count > 12 { t.red } else { t.dim },
        );
        if !busy && !editor.input.is_empty() {
            let clear = xy(x, y + 48., 130., 30.);
            let res = hit(ui, "clear-tag", clear);
            line(
                &p,
                clear.left_center(),
                clear.width(),
                "Очистить поле",
                normal(13.),
                t.accent,
            );
            if res.clicked() {
                editor.input.clear();
                editor.focus = true;
                panel.error.clear();
            }
        }
        let area = Rect::from_min_max(pos2(x, y + 89.), footer.right_top() - vec2(0., 12.));
        if area.height() > 10. {
            let mut body = child(ui, "tag-description", area);
            ScrollArea::vertical().show(&mut body,|ui|{
                ui.label(RichText::new("Название будет одинаковым для всех чатов в «Избранном». Пустое поле убирает название и оставляет метку на сообщениях.").font(normal(14.)).color(t.soft));
                if !panel.error.is_empty() {ui.add_space(12.);ui.colored_label(t.red,&panel.error);}
            });
        }
        if busy {
            text(
                &p,
                footer.center(),
                Align2::CENTER_CENTER,
                "Обновляем метку…",
                normal(14.),
                t.soft,
            );
            return;
        }
        let back = xy(x, footer.top(), w * 0.36, 43.);
        let save = Rect::from_min_max(back.right_top() + vec2(9., 0.), footer.max);
        let label = if editor.input.trim().is_empty() && !editor.old.title.is_empty() {
            "Убрать название"
        } else {
            "Сохранить"
        };
        if button(ui, "cancel-tag", back, "Назад", false, t).clicked() {
            panel.edit = None;
            panel.error.clear();
        } else if button(ui, "save-tag", save, label, true, t).clicked() {
            self.rename_saved_tag();
        }
    }
    pub(in crate::ui::home) fn tags_panel(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
    ) {
        if prefs.streamer || self.active != Some(self.me) {
            self.sheet = Sheet::None;
            return;
        }
        let editable = self.can_rename_tag();
        if editable && self.saves.tags.edit.is_some() {
            self.edit_tag_panel(ui, r, t, prefs);
            return;
        }
        let p = ui.painter().clone();
        let x = r.left();
        let y = r.top();
        let w = r.width();
        field(
            ui,
            "tag-query",
            xy(x, y, w - 46., 41.),
            &mut self.saves.tags.query,
            "Поиск по меткам",
            false,
            t,
        );
        if icon_button(
            ui,
            "reload-tags",
            pos2(r.right() - 18., y + 20.),
            Icon::Refresh,
            "Обновить",
            t,
        )
        .clicked()
        {
            self.fetch_tags();
        }
        let panel = &self.saves.tags;
        let q = panel.query.trim().to_lowercase();
        let matches = panel
            .all
            .iter()
            .enumerate()
            .filter_map(|(i, v)| {
                (q.is_empty() || v.title.to_lowercase().contains(&q) || v.key.label().contains(&q))
                    .then_some(i)
            })
            .collect::<Vec<_>>();
        let counter = !panel.chosen.is_empty() && panel.error.is_empty() && panel.waiting.is_none();
        if counter {
            text(
                &p,
                pos2(r.right() - 2., y + 62.),
                Align2::RIGHT_CENTER,
                format!("Выбрано · {}", panel.chosen.len()),
                bold(12.5),
                t.accent,
            );
        }
        let summary = if !panel.error.is_empty() {
            panel.error.clone()
        } else if panel.waiting.is_some() {
            "Загружаем метки…".into()
        } else if let Some((_, title)) = &self.find.saved {
            format!("Из чата «{title}»")
        } else {
            "Все сохранённые сообщения".into()
        };
        line(
            &p,
            pos2(x + 2., y + 62.),
            w - if counter { 99. } else { 4. },
            summary,
            normal(13.),
            if panel.error.is_empty() {
                t.soft
            } else {
                t.red
            },
        );
        let footer = xy(x, r.bottom() - 43., w, 43.);
        let body = Rect::from_min_max(pos2(x, y + 82.), footer.right_top() - vec2(0., 11.));
        let mut list = child(ui, "tags-body", body);
        let mut pick = None;
        let mut edit = None;
        if matches.is_empty() && panel.waiting.is_none() {
            let value = if !q.is_empty() {
                "Таких меток нет".to_owned()
            } else if !panel.error.is_empty() {
                panel.error.clone()
            } else {
                "Добавьте реакцию к сообщению в «Избранном», чтобы создать метку. Для этого нужен Telegram Premium.".into()
            };
            list.label(RichText::new(value).font(normal(14.)).color(t.soft));
        }
        ScrollArea::vertical()
            .id_salt(("saved-labels", &q))
            .show_rows(&mut list, 49., matches.len(), |ui, range| {
                for i in range {
                    let v = self.saves.tags.all[matches[i]].clone();
                    let selected = self.saves.tags.chosen.iter().any(|t| t.key == v.key);
                    let (area, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 49.), Sense::hover());
                    let row = Rect::from_min_max(
                        area.min,
                        area.max - vec2(if editable { 46. } else { 0. }, 0.),
                    );
                    let res = hit(ui, ("choose-tag", &v.key), row);
                    if res.hovered() || selected {
                        ui.painter().rect_filled(
                            area,
                            12,
                            if selected { t.selected } else { t.hover },
                        );
                    }
                    let dot = area.left_center() + vec2(17., 0.);
                    if selected {
                        ui.painter().circle_filled(dot, 10., t.action);
                        icon(ui.painter(), Icon::Check, dot, 14., Color32::WHITE);
                    } else {
                        ui.painter().circle_stroke(dot, 9., Stroke::new(1.2, t.dim));
                    }
                    self.tag_symbol(
                        ui.painter(),
                        area.left_center() + vec2(52., 0.),
                        &v.key,
                        t,
                        prefs,
                    );
                    line(
                        ui.painter(),
                        row.left_center() + vec2(78., 0.),
                        row.width() - 128.,
                        if v.title.is_empty() {
                            "Без названия"
                        } else {
                            &v.title
                        },
                        bold(14.),
                        if v.title.is_empty() { t.dim } else { t.text },
                    );
                    text(
                        ui.painter(),
                        row.right_center() - vec2(9., 0.),
                        Align2::RIGHT_CENTER,
                        v.count,
                        normal(13.),
                        t.soft,
                    );
                    if editable
                        && icon_button(
                            ui,
                            ("tag-name", &v.key),
                            area.right_center() - vec2(20., 0.),
                            Icon::Pen,
                            "Изменить название",
                            t,
                        )
                        .clicked()
                    {
                        edit = Some(v);
                    } else if res.clicked() {
                        pick = Some(v);
                    }
                }
            });
        if let Some(item) = pick {
            self.saves.tags.toggle(item);
        }
        if let Some(item) = edit {
            self.saves.tags.start_edit(item);
        }
        let reset = xy(x, footer.top(), w * 0.35, 43.);
        let apply = Rect::from_min_max(reset.right_top() + vec2(9., 0.), footer.max);
        let n = self.saves.tags.chosen.len();
        let label = if n == 0 {
            "Все сообщения"
        } else {
            "Показать записи"
        };
        if button(ui, "tags-reset", reset, "Сбросить", false, t).clicked() {
            self.saves.tags.chosen.clear();
        }
        if button(ui, "tags-apply", apply, label, true, t).clicked() {
            self.apply_tags();
        }
    }
}
