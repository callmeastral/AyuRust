use super::*;
use catalog::{Entry, find};

const ITEM: f32 = 61.;

#[derive(Default)]
pub(in crate::ui::home) struct Finder {
    pub(super) active: bool,
    focus: bool,
    query: String,
    selected: usize,
    scroll: Scroll,
    results: Vec<&'static Entry>,
    mark: Option<Mark>,
}
struct Mark {
    label: &'static str,
    started: Option<Instant>,
}

impl Finder {
    pub(super) fn anchor(&self) -> Option<&'static str> {
        self.mark.as_ref().map(|m| m.label)
    }
    pub(super) fn locate(
        &mut self,
        p: &Painter,
        area: Rect,
        row: Option<Rect>,
        scroll: &mut Scroll,
        t: Theme,
    ) {
        let (Some(mark), Some(row)) = (&mut self.mark, row) else {
            self.mark = None;
            return;
        };
        let now = Instant::now();
        if mark.started.is_none() {
            mark.started = Some(now);
            let before = scroll.offset();
            scroll.jump(before + (row.center().y - area.center().y) as f64);
            if before != scroll.offset() {
                p.ctx().request_repaint();
                return;
            }
        }
        let lifetime = Duration::from_secs(2);
        let elapsed = now.duration_since(mark.started.unwrap_or(now));
        if elapsed >= lifetime {
            self.mark = None;
            return;
        }
        let rect = row.expand2(vec2(10., 1.));
        p.rect_filled(rect, 10, t.accent.gamma_multiply(0.08));
        p.rect_stroke(
            rect,
            10,
            Stroke::new(1.3, t.accent.gamma_multiply(0.85)),
            StrokeKind::Inside,
        );
        p.ctx().request_repaint_after(lifetime - elapsed);
    }
    fn edit(&mut self, ui: &mut Ui, r: Rect, t: Theme, demo: bool) -> Option<&'static Entry> {
        let center = r.center().y;
        if icon_button(
            ui,
            "back-prefs",
            pos2(r.left() + 28., center),
            Icon::Back,
            "Назад  ·  Esc",
            t,
        )
        .clicked()
            || ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
        {
            *self = Self::default();
            return None;
        }
        let rect = xy(r.left() + 53., center - 20., r.width() - 110., 40.);
        let (up, down, enter) = ui.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, Key::ArrowUp),
                i.consume_key(Modifiers::NONE, Key::ArrowDown),
                i.consume_key(Modifiers::NONE, Key::Enter),
            )
        });
        let response = field(
            ui,
            "settings-query",
            rect,
            &mut self.query,
            "Поиск по настройкам",
            false,
            t,
        );
        if std::mem::take(&mut self.focus) || up || down {
            response.request_focus();
        }
        if response.changed() {
            if self.query.len() > 256 {
                self.query.truncate(self.query.floor_char_boundary(256));
            }
            self.results = find(&self.query, demo);
            self.selected = 0;
            self.scroll.jump(0.);
        }
        if up {
            self.selected = self.selected.saturating_sub(1);
        }
        if down {
            self.selected = (self.selected + 1).min(self.results.len().saturating_sub(1));
        }
        if up || down {
            let top = ITEM as f64 * self.selected as f64;
            let visible =
                (self.results.len() as f64 * ITEM as f64 - self.scroll.limit()).max(ITEM as f64);
            self.scroll
                .jump(self.scroll.offset().clamp(top + ITEM as f64 - visible, top));
        }
        if enter {
            return self.results.get(self.selected).copied();
        }
        None
    }
    fn list(&mut self, ui: &mut Ui, area: Rect, t: Theme, prefs: &Prefs) -> Option<&'static Entry> {
        let u = child(ui, "settings-matches", area);
        let p = u.painter().clone();
        if self.results.is_empty() {
            let center = area.center() - vec2(0., 20.);
            icon(&p, Icon::Search, center - vec2(0., 45.), 32., t.dim);
            text(
                &p,
                center,
                Align2::CENTER_CENTER,
                "Совпадений нет",
                bold(18.),
                t.text,
            );
            text(
                &p,
                center + vec2(0., 28.),
                Align2::CENTER_CENTER,
                "Попробуйте другое название",
                normal(14.),
                t.dim,
            );
            return None;
        }
        let n = self.results.len();
        self.scroll
            .resize((n as f32 * ITEM) as f64, area.height() as f64);
        scroll_input(&u, area, &mut self.scroll, prefs.motion(), false);
        let offset = self.scroll.offset() as f32;
        let start = (offset / ITEM) as usize;
        let end = (((offset + area.height()) / ITEM).ceil() as usize).min(n);
        for i in start..end {
            let entry = self.results[i];
            let r = xy(
                area.left() + 11.,
                area.top() + i as f32 * ITEM - offset + 3.,
                area.width() - 24.,
                ITEM - 5.,
            );
            let res = hit(&u, ("match", i), r);
            let current = i == self.selected;
            if current || res.hovered() {
                p.rect_filled(r, 11, if current { t.selected } else { t.hover });
            }
            let iconpos = r.left_center() + vec2(25., 0.);
            if !current {
                p.rect_filled(centered(iconpos, 33., 33.), 10, t.surface);
            }
            icon(&p, entry.icon, iconpos, 19., t.accent);
            let start = r.left_center() + vec2(53., 0.);
            let w = r.width() - 91.;
            line(
                &p,
                start - vec2(0., 10.),
                w,
                entry.label,
                bold(14.2),
                t.text,
            );
            line(
                &p,
                start + vec2(0., 10.),
                w,
                entry.section,
                normal(12.5),
                if current { t.accent } else { t.dim },
            );
            icon(
                &p,
                if current {
                    Icon::ArrowRight
                } else {
                    Icon::Next
                },
                r.right_center() - vec2(19., 0.),
                16.,
                if current { t.accent } else { t.dim },
            );
            if res.clicked() {
                return Some(entry);
            }
        }
        scrollbar(&u, "prefs-results", area, &mut self.scroll, t);
        None
    }
}

impl Desk {
    pub(in crate::ui::home) fn find_setting(&mut self, q: &str) {
        self.settings_find = Finder {
            active: true,
            focus: true,
            query: q.into(),
            results: find(q, self.offline()),
            ..Default::default()
        };
    }
    pub(in crate::ui::home) fn jump_setting(&mut self, page: SettingsPage, label: &'static str) {
        self.settings(page);
        self.settings_find.mark = Some(Mark {
            label,
            started: None,
        });
    }
    pub(super) fn finder(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        area: Rect,
        t: Theme,
        prefs: &Prefs,
        wide: bool,
    ) -> bool {
        let top = xy(area.left(), r.top(), area.width(), 64.);
        if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F)) {
            if self.settings_find.active {
                self.settings_find.focus = true;
            } else {
                self.find_setting("");
            }
        }
        if !self.settings_find.active {
            let y = top.center().y;
            let show = if wide {
                let rect = xy(top.right() - 186., y - 16., 128., 32.);
                let res = hit(ui, "prefs-search", rect);
                let p = ui.painter();
                p.rect_filled(rect, 10, if res.hovered() { t.hover } else { t.surface });
                icon(
                    p,
                    Icon::Search,
                    rect.left_center() + vec2(17., 0.),
                    16.,
                    t.soft,
                );
                text(
                    p,
                    rect.left_center() + vec2(32., 0.),
                    Align2::LEFT_CENTER,
                    "Поиск",
                    normal(13.5),
                    t.soft,
                );
                text(
                    p,
                    rect.right_center() - vec2(10., 0.),
                    Align2::RIGHT_CENTER,
                    "Ctrl+F",
                    normal(11.5),
                    t.dim,
                );
                res.clicked()
            } else {
                icon_button(
                    ui,
                    "prefs-search",
                    pos2(top.right() - 115., y),
                    Icon::Search,
                    "Поиск по настройкам  ·  Ctrl+F",
                    t,
                )
                .clicked()
            };
            if show {
                self.find_setting("");
                ui.ctx().request_repaint();
            }
            return false;
        }
        let demo = self.offline();
        let entry = self.settings_find.edit(ui, top, t, demo);
        if !self.settings_find.active {
            return false;
        }
        let entry = entry.or_else(|| self.settings_find.list(ui, area, t, prefs));
        if let Some(entry) = entry {
            self.jump_setting(entry.page, entry.label);
            ui.ctx().request_repaint();
        }
        true
    }
}

#[cfg(test)]
impl Desk {
    pub(in crate::ui::home) fn settings_mark(&self) -> Option<&'static str> {
        self.settings_find.anchor()
    }
    pub(in crate::ui::home) fn settings_catalog()
    -> impl Iterator<Item = (SettingsPage, &'static str)> {
        catalog::catalog(true).iter().map(|e| (e.page, e.label))
    }
}
