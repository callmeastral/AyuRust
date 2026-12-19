//! Live comments are rendered inside the current room, never in a
//! conversation timeline. The editor belongs to this open sheet only.
use super::*;
use crate::voip::room::{
    Control, Phase,
    comments::{Comment, Operation, Snapshot},
};
use zeroize::{Zeroize, Zeroizing};

#[derive(Default)]
pub(super) struct Overlay {
    pub open: bool,
    focus: bool,
    draft: Zeroizing<String>,
    sent: Option<u64>,
    delete: Option<i32>,
    pub animate: bool,
    pub alias: String,
}

impl Overlay {
    pub fn back(&mut self) -> bool {
        if self.delete.take().is_some() {
            return true;
        }
        std::mem::take(&mut self.open)
    }
    pub fn toggle(&mut self, ui: &Ui, at: Pos2, t: Theme, ctl: &Control) -> f32 {
        if !ctl.panel().enabled() || ctl.phase() != Phase::Live || ctl.stopped() {
            return 0.;
        }
        let tip = if self.open {
            "Свернуть сообщения"
        } else {
            "Сообщения и реакции"
        };
        let theme = if self.open {
            Theme {
                soft: t.accent,
                ..t
            }
        } else {
            t
        };
        if self.open {
            ui.painter().circle_filled(at, 17., alpha(t.accent, 22));
        }
        if icon_button(ui, "room-comments", at, Icon::Chat, tip, theme).clicked() {
            self.open = !self.open;
            self.focus = self.open;
            self.delete = None;
            ui.ctx().request_repaint()
        }
        43.
    }
    pub fn for_list(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        p: &RoomPage,
        c: &Control,
    ) -> Option<Rect> {
        let Some(s) = c.comments() else {
            return Some(r);
        };
        if self.open {
            self.panel(ui, r, t, p, c, &s);
            return None;
        }
        if s.rows.is_empty() {
            return Some(r);
        }
        let bar = xy(r.left(), r.bottom() - 42., r.width(), 42.);
        let go = hit(ui, "recent-room-comment", bar);
        ui.painter()
            .rect_filled(bar, 12, if go.hovered() { t.selected } else { t.surface });
        let item = s.rows.last()?;
        let who = author(item, p, &s);
        let width = (r.width() * 0.31).min(130.);
        line(
            ui.painter(),
            bar.left_center() + vec2(13., 0.),
            width,
            who,
            bold(13.),
            t.accent,
        );
        self.text(
            ui,
            item,
            bar.left_center() + vec2(20. + width, 0.),
            bar.width() - width - 28.,
            t.text,
        );
        repaint(ui, &s);
        if go.clicked() {
            self.open = true;
            self.focus = true;
        }
        Some(Rect::from_min_max(r.min, bar.right_top() - vec2(0., 4.)))
    }
    pub fn split(&mut self, ui: &mut Ui, area: Rect, t: Theme, p: &RoomPage, c: &Control) -> Rect {
        if !self.open {
            return area;
        }
        let Some(s) = c.comments() else { return area };
        let mut video = area;
        let mut panel = area;
        if area.width() >= 750. {
            panel.min.x = area.right() - 319.;
            video.max.x = panel.left() - 13.;
        } else {
            panel.min.y = area.bottom()
                - (area.height() * 0.58)
                    .clamp(198., 300.)
                    .min(area.height() - 58.);
            video.max.y = panel.top() - 7.;
        }
        self.panel(ui, panel, t, p, c, &s);
        video
    }
    pub fn bubbles(&self, ui: &Ui, area: Rect, p: &RoomPage, c: &Control) {
        if self.open {
            return;
        }
        let Some(s) = c.comments() else { return };
        let view = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
        let width = (area.width() - 24.).clamp(50., 406.);
        let count = if area.height() >= 410. { 3 } else { 1 };
        let mut bottom = area.bottom() - 44.;
        for row in s.rows.iter().rev().take(count) {
            let name = author(row, p, &s);
            let text = self.inline(
                ui,
                row,
                name,
                width - 24.,
                3,
                [rgb(0x8cf1d6), Color32::WHITE],
            );
            let h = text.size().y.max(20.) + 14.;
            if bottom - h < area.top() {
                break;
            }
            let start = pos2(area.left() + 12., bottom - h);
            let rect = Rect::from_min_size(start, vec2((text.size().x + 24.).min(width), h));
            view.rect_filled(rect, 13, Color32::from_black_alpha(182));
            view.galley(
                start + vec2(12., (h - text.size().y) * 0.5),
                text,
                Color32::WHITE,
            );
            bottom -= h + 7.;
        }
        repaint(ui, &s)
    }
    fn inline(
        &self,
        ui: &Ui,
        item: &Comment,
        who: &str,
        w: f32,
        lines: usize,
        colors: [Color32; 2],
    ) -> std::sync::Arc<Galley> {
        let mut layout = eframe::egui::text::LayoutJob::default();
        layout.wrap.max_width = w;
        layout.wrap.max_rows = lines;
        layout.wrap.break_anywhere = false;
        let name: String = who.chars().take(28).collect();
        layout.append(
            &name,
            0.,
            TextFormat {
                font_id: bold(13.),
                color: colors[0],
                ..Default::default()
            },
        );
        let mut size = if item.reaction { 18. } else { 13.5 };
        let age = item.seen.elapsed().as_secs_f32();
        if item.reaction && self.animate && age < 0.65 {
            size += 3. * (std::f32::consts::PI * age / 0.65).sin();
            ui.ctx().request_repaint_after_secs(1. / 60.);
        }
        layout.append(
            item.text.as_str(),
            8.,
            TextFormat {
                font_id: normal(size),
                color: if item.reaction && item.text.as_str() == "❤" {
                    rgb(0xf3455d)
                } else {
                    colors[1]
                },
                ..Default::default()
            },
        );
        ui.painter().layout_job(layout)
    }
    fn text(&self, ui: &Ui, item: &Comment, at: Pos2, w: f32, color: Color32) {
        let age = item.seen.elapsed().as_secs_f32();
        let (rise, font) = if item.reaction {
            let k = if self.animate && age < 0.65 {
                ui.ctx().request_repaint_after_secs(1. / 60.);
                (std::f32::consts::PI * age / 0.65).sin()
            } else {
                0.
            };
            (3. * k, normal(21. + k * 4.))
        } else {
            (0., normal(14.))
        };
        line(
            ui.painter(),
            at - vec2(0., rise),
            w,
            item.text.as_str(),
            font,
            if item.reaction && item.text.as_str() == "❤" {
                rgb(0xf3455d)
            } else {
                color
            },
        )
    }
    fn panel(&mut self, ui: &mut Ui, r: Rect, t: Theme, p: &RoomPage, c: &Control, s: &Snapshot) {
        if !r.is_positive() {
            return;
        }
        let mut child_ui = child(ui, "ephemeral", r);
        let ui = &mut child_ui;
        let painter = ui.painter().clone();
        let width = r.width();
        let head = r.left_top() + vec2(3., 17.);
        line(
            &painter,
            head,
            width - 40.,
            "Сообщения в эфире",
            bold(15.),
            t.text,
        );
        if icon_button(
            ui,
            "hide-live-comments",
            r.right_top() + vec2(-18., 16.),
            Icon::Close,
            "Свернуть",
            t,
        )
        .clicked()
        {
            self.open = false;
            self.delete = None;
        }
        if self
            .sent
            .take_if(|token| !s.waiting && *token == s.delivered)
            .is_some()
        {
            self.draft.zeroize();
            self.focus = true;
        }
        if !s.waiting {
            self.sent = None
        }
        if self.delete.is_some_and(|id| !s.removable(id)) {
            self.delete = None
        }
        let bottom = if let Some(id) = self.delete {
            self.review(ui, r, t, c, id, s.waiting);
            72.
        } else if s.free {
            self.composer(ui, r, t, c, s)
        } else {
            line(
                &painter,
                r.left_bottom() + vec2(2., -20.),
                width,
                "Отправка за звёзды отключена",
                normal(13.),
                t.dim,
            );
            43.
        };
        let area = Rect::from_min_max(r.min + vec2(0., 37.), r.max - vec2(0., bottom + 4.));
        if area.height() < 18. {
            return;
        }
        let mut pane = child(ui, "live-rows", area);
        if s.rows.is_empty() {
            center_text(
                &painter,
                area.center(),
                area.width(),
                "Сообщения появляются ненадолго",
                normal(13.),
                t.dim,
            );
        } else {
            ScrollArea::vertical()
                .id_salt("live-activity")
                .stick_to_bottom(true)
                .auto_shrink([false, false])
                .show(&mut pane, |ui| {
                    for item in &s.rows {
                        let w = (ui.available_width() - 9.).max(64.);
                        let removable = s.removable(item.id);
                        let box_width = w - 24. - if removable { 31. } else { 0. };
                        let compact = r.height() < 238.;
                        let who = author(item, p, s);
                        let tint = if item.admin { t.green } else { t.accent };
                        let text = if compact {
                            Some(self.inline(ui, item, who, box_width, usize::MAX, [tint, t.text]))
                        } else if item.reaction {
                            None
                        } else {
                            Some(ui.painter().layout(
                                item.text.to_string(),
                                normal(14.),
                                t.text,
                                box_width,
                            ))
                        };
                        let h = if compact {
                            text.as_ref().map_or(31., |g| (g.size().y + 11.).max(31.))
                        } else {
                            34. + text.as_ref().map_or(25., |g| g.size().y.max(19.))
                        };
                        let (rect, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
                        if !ui.is_rect_visible(rect) {
                            continue;
                        }
                        let paint = ui.painter();
                        let mine = item.author == s.actor;
                        paint.rect_filled(
                            rect,
                            11,
                            if mine {
                                mix(t.surface, t.accent, 0.09)
                            } else {
                                t.surface
                            },
                        );
                        let a = rect.left_top() + vec2(11., 15.);
                        if !compact {
                            line(paint, a, box_width, who, bold(12.5), tint);
                        }
                        if let Some(g) = text {
                            let y = if compact {
                                rect.center().y - g.size().y * 0.5
                            } else {
                                rect.top() + 25.
                            };
                            paint.galley(pos2(a.x, y), g, t.text);
                        } else {
                            self.text(ui, item, a + vec2(0., 23.), box_width, t.text)
                        }
                        if removable
                            && !s.waiting
                            && icon_button(
                                ui,
                                ("delete-comment", item.id),
                                rect.right_center() - vec2(19., 0.),
                                Icon::Trash,
                                "Удалить сообщение",
                                t,
                            )
                            .clicked()
                        {
                            self.delete = Some(item.id)
                        }
                    }
                });
        }
        repaint(ui, s)
    }
}
fn author<'a>(item: &Comment, page: &'a RoomPage, s: &Snapshot) -> &'a str {
    if item.author == s.actor {
        "Вы"
    } else if let Some(g) = page.guests.iter().find(|g| g.state.peer == item.author) {
        &g.person.title
    } else if item.admin {
        "Администратор"
    } else {
        "Участник"
    }
}
fn repaint(ui: &Ui, s: &Snapshot) {
    if let Some(at) = s.rows.iter().map(|r| r.ends).min() {
        ui.ctx()
            .request_repaint_after(at.saturating_duration_since(Instant::now()))
    }
}
mod input;
