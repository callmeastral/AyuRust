//! Collapsed chat list for a wide window. Search borrows the full sidebar
//! until dismissal and never changes the user's saved width.
use super::*;

pub(in crate::ui::home) const WIDTH: f32 = 78.;

#[derive(PartialEq, Eq, Clone, Copy)]
pub(in crate::ui::home) enum Divider {
    Dialogs,
    Temporary,
    Topics,
}
fn drag(prefs: &mut Prefs, requested: f32, limit: f32, original: f32) {
    if requested < (if prefs.avatars_only { 194. } else { 157. }) {
        prefs.avatars_only = true;
        prefs.sidebar_width = original;
    } else {
        prefs.avatars_only = false;
        prefs.sidebar_width = requested.clamp(245., limit);
    }
}

pub(in crate::ui::home) fn splitter(
    ui: &Ui,
    r: Rect,
    x: f32,
    left_width: f32,
    prefs: &mut Prefs,
    t: Theme,
    mode: Divider,
) {
    let bounds = xy(x - 3., r.top(), 6., r.height());
    let p = ui.painter();
    p.vline(x, r.y_range(), Stroke::new(1., t.border));
    if mode == Divider::Temporary {
        return;
    }
    let topics = mode == Divider::Topics;
    let id = if topics { "topic-split" } else { "split" };
    let res = ui
        .interact(bounds, ui.scope_id().with(id), Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::ResizeHorizontal);
    let original = res.id.with("start-width");
    if !topics && res.drag_started() {
        ui.ctx()
            .data_mut(|d| d.insert_temp(original, prefs.sidebar_width));
    }
    if res.dragged()
        && let Some(pos) = res.interact_pointer_pos()
    {
        let width = pos.x - r.left() - left_width;
        let limit = 530_f32.min(r.width() * 0.43);
        if topics {
            prefs.topic_width = Some(width.round().clamp(228., limit));
        } else {
            let before = ui
                .ctx()
                .data(|d| d.get_temp::<f32>(original))
                .unwrap_or(prefs.sidebar_width);
            drag(prefs, width, limit, before);
        }
        ui.ctx().request_repaint();
    // egui can classify a double click as a triple when another control
    // was clicked just before it. After toggling, the splitter moves away.
    } else if res.double_clicked() || res.triple_clicked() {
        if topics {
            prefs.topic_width = None;
        } else {
            prefs.avatars_only = !prefs.avatars_only;
        }
        ui.ctx().request_repaint();
    }
    if res.hovered() || res.dragged() {
        let shade = if res.dragged() {
            t.accent
        } else {
            alpha(t.accent, 127)
        };
        p.vline(x, r.y_range(), Stroke::new(2., shade));
        p.rect_filled(centered(bounds.center(), 5., 40.), 3, t.accent);
        if !res.dragged() {
            res.on_hover_text(if topics {
                "Потяните, чтобы изменить ширину тем. Двойной щелчок вернёт ширину списка чатов."
            } else if prefs.avatars_only {
                "Двойной щелчок · вернуть названия"
            } else {
                "Потяните влево или дважды щёлкните для режима аватаров"
            });
        }
    }
}

impl Desk {
    pub(in crate::ui::home) fn avatars(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        prefs: &mut Prefs,
        t: Theme,
        rail: bool,
    ) {
        let p = ui.painter().clone();
        p.rect_filled(r, 0, t.panel);
        let x = r.center().x;
        let top = r.top();
        let first = pos2(x, top + 32.);
        if !rail {
            self.compact_menu(ui, first, prefs, t);
        } else if icon_button(
            ui,
            "compose",
            first,
            Icon::Pen,
            &prefs.hotkeys.tip(Hotkey::Contact, "Новый чат · Ctrl+N"),
            t,
        )
        .clicked()
        {
            self.open_contacts();
        }
        let at = pos2(x, top + 77.);
        if icon_button(
            ui,
            // Same search control as the full sidebar. Reuse its id so the
            // text editor can pick up state without an extra frame on expand.
            "dialog-search",
            at,
            Icon::Search,
            &prefs
                .hotkeys
                .tip(Hotkey::FindDialogs, "Поиск по чатам · Ctrl+K"),
            t,
        )
        .clicked()
        {
            self.start_dialog_search();
            ui.ctx().request_repaint();
        }
        let center = pos2(x, top + 119.);
        let filters = icon_button(ui, "filter", center, Icon::Filter, "Папки и фильтры", t);
        if self.filter != Section::All {
            p.circle_filled(center + vec2(10., -9.), 3.5, t.accent);
        }
        self.folder_popup(&filters, prefs);
        let extra = if self.forum.pane_chat().is_none() && r.height() >= 278. {
            59.
        } else {
            0.
        };
        if extra > 0. {
            let at = pos2(x, r.bottom() - 29.);
            p.hline(r.x_range(), r.bottom() - extra, Stroke::new(1., t.border));
            if icon_button(
                ui,
                "expand",
                at,
                Icon::ExpandSidebar,
                &prefs
                    .hotkeys
                    .tip(Hotkey::Avatars, "Вернуть названия чатов · Ctrl+Shift+E"),
                t,
            )
            .clicked()
            {
                prefs.avatars_only = false;
                ui.ctx().request_repaint();
            }
        }
        if self.list_dirty {
            self.rebuild_list();
        }
        let y = top + 146.;
        let area = xy(r.left(), y, r.width(), r.bottom() - y - extra);
        if area.height() > 1. {
            self.dialog_rows(ui, area, prefs, t, None, true);
        }
    }
}

pub(super) fn badges(p: &Painter, row: Rect, chat: &Chat, prefs: &Prefs, t: Theme, bg: Color32) {
    if prefs.streamer {
        return;
    }
    let edge = row.right_bottom() - vec2(6., 11.);
    if prefs.counters && chat.unread > 0 {
        let label = if chat.unread > 99 {
            "99+".to_owned()
        } else {
            chat.unread.to_string()
        };
        let w = (label.len() as f32 * 6.5 + 9.).max(18.);
        let rect = centered(edge - vec2(w * 0.5, 0.), w, 18.);
        p.rect_filled(rect.expand(2.), 11, bg);
        p.rect_filled(rect, 9, if chat.muted { t.dim } else { t.action });
        text(
            p,
            rect.center(),
            Align2::CENTER_CENTER,
            label,
            bold(11.),
            Color32::WHITE,
        );
    } else if chat.pinned {
        let at = edge - vec2(7., 1.);
        p.circle_filled(at, 8.5, bg);
        icon(p, Icon::Pin, at, 14., t.soft);
    }
    if prefs.counters
        && let Some(kind) = AlertKind::ALL.into_iter().find(|&k| chat.alerts.get(k) > 0)
    {
        let at = row.right_top() + vec2(-12., 12.);
        p.circle_filled(at, 10., bg);
        p.circle_filled(
            at,
            8.,
            if kind == AlertKind::Reaction {
                t.red
            } else {
                t.action
            },
        );
        icon(p, attention::symbol(kind), at, 12., Color32::WHITE);
    }
}
