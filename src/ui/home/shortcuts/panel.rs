use super::*;

fn header(ui: &mut Ui, name: &str, t: Theme) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 31.), Sense::hover());
    text(
        ui.painter(),
        r.left_center() + vec2(5., 1.),
        Align2::LEFT_CENTER,
        name,
        bold(13.),
        t.accent,
    );
}
fn choice(
    ui: &mut Ui,
    t: Theme,
    name: &str,
    key: &str,
    action: Option<Hotkey>,
    changed: bool,
) -> bool {
    let (r, _) = ui.allocate_exact_size(
        vec2(
            ui.available_width(),
            if action.is_some() { 40. } else { 33. },
        ),
        Sense::hover(),
    );
    let Some(a) = action else {
        if ui.is_rect_visible(r) {
            let h = text(
                ui.painter(),
                r.right_center() - vec2(9., 0.),
                Align2::RIGHT_CENTER,
                key,
                normal(13.),
                t.soft,
            );
            line(
                ui.painter(),
                r.left_center() + vec2(6., 0.),
                h.left() - r.left() - 16.,
                name,
                normal(14.),
                t.text,
            );
        }
        return false;
    };
    let res = hit(ui, ("shortcut", a), r).on_hover_text(format!("Изменить · {name}"));
    if ui.is_rect_visible(r) {
        let p = ui.painter();
        if res.hovered() || res.has_focus() {
            p.rect_filled(r, 10, t.hover);
        }
        let fg = if changed { t.accent } else { t.soft };
        let galley = p.layout_no_wrap(key.into(), bold(13.), fg);
        let pill = centered(
            r.right_center() - vec2(17. + galley.size().x * 0.5, 0.),
            galley.size().x + 20.,
            26.,
        );
        soft_rect(
            p,
            pill,
            8,
            if changed { t.selected } else { t.surface },
            if changed {
                alpha(t.accent, 120)
            } else {
                t.border
            },
        );
        p.galley(pill.center() - galley.size() * 0.5, galley, fg);
        let mut right = pill.left() - 12.;
        if changed {
            p.circle_filled(pos2(right, r.center().y), 2.6, t.accent);
            right -= 8.;
        }
        line(
            p,
            r.left_center() + vec2(6., 0.),
            right - r.left() - 6.,
            name,
            normal(14.5),
            t.text,
        );
    }
    res.clicked()
}
impl Editor {
    fn list(&mut self, ui: &mut Ui, r: Rect, t: Theme, map: &mut Hotkeys) -> bool {
        let input = field(
            ui,
            "key-filter",
            xy(r.left(), r.top(), r.width(), 40.),
            &mut self.query,
            "Поиск по команде или сочетанию",
            false,
            t,
        );
        if crate::settings::shortcuts::fixed(ui.ctx(), Modifiers::COMMAND, Key::F) {
            input.request_focus()
        }
        let enter = input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        self.query.truncate(
            self.query
                .char_indices()
                .nth(128)
                .map_or(self.query.len(), |v| v.0),
        );
        let query = normalize(self.query.trim());
        let alternate = preferences::wrong_layout(&query);
        let matches_query = |s: &str| {
            if query.is_empty() {
                return true;
            }
            let n = normalize(s);
            n.contains(&query) || alternate != query && n.contains(&alternate)
        };
        let mut area = child(
            ui,
            "hotkey-list",
            xy(r.left(), r.top() + 50., r.width(), r.height() - 106.),
        );
        let mut scroll = ScrollArea::vertical().id_salt("hotkeys");
        if input.changed() || std::mem::take(&mut self.top) {
            scroll = scroll.vertical_scroll_offset(0.);
        }
        let reveal = self.reveal.take();
        let mut selected = None;
        scroll.show(&mut area, |ui| {
            ui.spacing_mut().item_spacing.y = 2.;
            let mut last = "";
            for &a in Hotkey::ALL {
                let key = label(map.get(a));
                if !matches_query(a.title())
                    && !matches_query(&key)
                    && !matches_query(a.group())
                    && !(a == Hotkey::Smooth
                        && matches_query("плавная прокрутка колесо мыши сглаживание"))
                {
                    continue;
                }
                if a.group() != last {
                    last = a.group();
                    header(ui, last, t)
                }
                let start = ui.cursor().min;
                if choice(ui, t, a.title(), &key, Some(a), map.changed(a))
                    || enter && selected.is_none()
                {
                    selected = Some(a)
                }
                if Some(a) == reveal {
                    ui.scroll_to_rect(Rect::from_min_size(start, vec2(20., 40.)), None)
                }
            }
            let mut fixed = false;
            for &(name, key) in FIXED {
                if !matches_query(name) && !matches_query(key) {
                    continue;
                }
                if !fixed {
                    header(ui, "Другие сочетания", t);
                    fixed = true
                }
                choice(ui, t, name, key, None, false);
            }
            if !fixed && last.is_empty() {
                text(
                    ui.painter(),
                    r.center(),
                    Align2::CENTER_CENTER,
                    "Команда не найдена",
                    normal(14.),
                    t.dim,
                );
            }
        });
        if let Some(a) = selected {
            input.surrender_focus();
            self.open(a);
            ui.ctx().request_repaint();
            return false;
        }
        let mut done = xy(r.left(), r.bottom() - 43., r.width(), 43.);
        if map.count() > 0 {
            done.min.x = r.center().x + 5.;
            let reset = xy(r.left(), done.top(), done.width(), 43.);
            if button(ui, "reset-hotkeys", reset, "Сбросить всё", false, t).clicked() {
                self.reset = true
            }
        }
        button(ui, "close-hotkeys", done, "Готово", true, t).clicked()
    }
    fn reset_all(&mut self, ui: &Ui, r: Rect, t: Theme, map: &mut Hotkeys) {
        let center = r.center() - vec2(0., 40.);
        icon(
            ui.painter(),
            Icon::Refresh,
            center - vec2(0., 57.),
            34.,
            t.accent,
        );
        text(
            ui.painter(),
            center,
            Align2::CENTER_CENTER,
            "Вернуть стандартные клавиши?",
            bold(17.),
            t.text,
        );
        text(
            ui.painter(),
            center + vec2(0., 32.),
            Align2::CENTER_CENTER,
            format!("Своих настроек · {}", map.count()),
            normal(14.),
            t.dim,
        );
        let back = xy(r.left(), r.bottom() - 43., r.width() * 0.5 - 5., 43.);
        if button(ui, "reset-no", back, "Отмена", false, t).clicked() {
            self.reset = false
        }
        if button(
            ui,
            "reset-yes",
            back.translate(vec2(back.width() + 10., 0.)),
            "Сбросить",
            true,
            t,
        )
        .clicked()
        {
            *map = Hotkeys::default();
            self.reset = false;
            self.top = true;
        }
    }
    fn details(&mut self, ui: &mut Ui, r: Rect, t: Theme, map: &mut Hotkeys) {
        let c = self.capture.as_mut().unwrap();
        let a = c.action;
        let current = map.get(a);
        let p = ui.painter();
        let center = r.center().x;
        let top = r.top() + (r.height() - 423.).clamp(0., 60.) * 0.5;
        text(
            p,
            pos2(center, top + 17.),
            Align2::CENTER_CENTER,
            a.title(),
            bold(19.),
            t.text,
        );
        text(
            p,
            pos2(center, top + 48.),
            Align2::CENTER_CENTER,
            format!("Сейчас · {}", label(current)),
            normal(14.),
            t.soft,
        );
        let box_r = xy(r.left(), top + 82., r.width(), 84.);
        let result = if c.clipboard {
            Err("Копирование, вырезание и вставка закреплены за редактором.")
        } else {
            c.proposed.map_or(Ok(None), |key| map.validate(a, key))
        };
        let color = if result.is_err() { t.red } else { t.accent };
        soft_rect(
            p,
            box_r,
            14,
            if result.is_err() {
                alpha(color, 15)
            } else {
                t.selected
            },
            alpha(color, 122),
        );
        let msg = match c.proposed {
            None if c.clipboard => "Зарезервировано".into(),
            None => "Нажмите сочетание".into(),
            Some(None) => "Без сочетания".into(),
            Some(Some(key)) => key.label(),
        };
        text(
            p,
            box_r.center(),
            Align2::CENTER_CENTER,
            msg,
            bold(20.),
            color,
        );
        let first = xy(r.left(), box_r.bottom() + 12., r.width() * 0.5 - 5., 38.);
        let second = first.translate(vec2(first.width() + 10., 0.));
        let mut next = None;
        if button(ui, "clear-key", first, "Снять", false, t)
            .on_hover_text("Backspace")
            .clicked()
        {
            next = Some(None)
        }
        if button(ui, "default-key", second, "По умолчанию", false, t)
            .on_hover_text(a.default_chord().label())
            .clicked()
        {
            next = Some(Some(a.default_chord()))
        }
        let swapped = result.ok().flatten();
        let hint=match result{
            Err(reason)=>reason.to_owned(),
            Ok(Some(other))=>if current.is_some(){
                format!("Уже занято командой «{}». После обмена она получит {}.",other.title(),label(current))
            }else{
                format!("Команда «{}» останется без сочетания.",other.title())
            },
            Ok(None) if c.proposed==Some(current)=>"Это сочетание уже используется для этой команды.".into(),
            Ok(None) if c.proposed==Some(None)=>"Кнопка в интерфейсе останется доступной.".into(),
            Ok(None) if c.proposed.is_some()=>"Нажмите Enter, чтобы сохранить. Нажмите Esc для отмены.".into(),
            Ok(None)=>"Зажмите Ctrl или Alt и нажмите клавишу. Клавиши F1–F24 можно использовать отдельно, кроме F3 и F10.".into(),
        };
        let available = r.bottom() - first.bottom() - 72.;
        let galley = p.layout(
            hint,
            normal(14.),
            if result.is_err() { t.red } else { t.soft },
            r.width() - 12.,
        );
        p.galley(pos2(r.left() + 6., first.bottom() + 18.), galley, t.soft);
        if available > 124. {
            text(
                p,
                pos2(center, r.bottom() - 87.),
                Align2::CENTER_CENTER,
                "Сочетания работают только в окне AyuRust",
                normal(13.),
                t.dim,
            );
        }
        let left = xy(r.left(), r.bottom() - 43., first.width(), 43.);
        let save = left.translate(vec2(first.width() + 10., 0.));
        let mut back = button(ui, "cancel-key", left, "Назад", false, t).clicked();
        let ok = if swapped.is_none() {
            "Сохранить"
        } else if current.is_none() {
            "Переназначить"
        } else {
            "Обменять"
        };
        let enabled = result.is_ok() && c.proposed.is_some() && c.proposed != Some(current);
        let clicked = if enabled {
            button(ui, "save-key", save, ok, true, t).clicked()
        } else {
            p.rect_filled(save, 11, t.surface);
            text(
                p,
                save.center(),
                Align2::CENTER_CENTER,
                ok,
                bold(14.),
                t.dim,
            );
            false
        };
        let apply = std::mem::take(&mut c.apply);
        if let Some(key) = next {
            c.proposed = Some(key);
            c.clipboard = false;
        } else if enabled
            && (clicked || apply && swapped.is_none())
            && let Some(key) = c.proposed
        {
            back = map.assign(a, key, clicked).is_ok();
        }
        if back {
            self.back();
            ui.ctx().request_repaint()
        }
    }
}

impl Desk {
    pub(in crate::ui::home) fn shortcuts(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &mut Prefs,
    ) {
        let editor = &mut self.tools.key_editor;
        let map = &mut prefs.hotkeys;
        if editor.reset {
            editor.reset_all(ui, r, t, map)
        } else if editor.capture.is_some() {
            editor.details(ui, r, t, map)
        } else if editor.list(ui, r, t, map) {
            self.sheet = Sheet::None
        }
    }
}
