use super::super::sidebar::menu_item;
use super::*;
pub(in crate::ui::home) enum Press {
    Jump(AlertKind),
    Clear(AlertKind),
}

pub(in crate::ui::home) fn symbol(kind: AlertKind) -> Icon {
    match kind {
        AlertKind::Mention => Icon::Mention,
        AlertKind::Reaction => Icon::Heart,
        AlertKind::Vote => Icon::Poll,
    }
}
fn hint(kind: AlertKind) -> &'static str {
    match kind {
        AlertKind::Mention => "Перейти к упоминанию",
        AlertKind::Reaction => "Перейти к новой реакции",
        AlertKind::Vote => "Перейти к новым голосам",
    }
}
impl Inbox {
    pub(in crate::ui::home) fn buttons(
        &self,
        ui: &mut Ui,
        area: Rect,
        below: u32,
        counts: AlertCounts,
        t: Theme,
    ) -> Option<Press> {
        if !counts.any() || area.height() < 94. {
            return None;
        }
        let mut action = None;
        let height = (((area.height() - 36.) / 57.).floor() as u32).max(1);
        let mut slot = below;
        let kinds = AlertKind::ALL
            .into_iter()
            .filter(|&kind| counts.get(kind) > 0)
            .count() as u32;
        if height < below + kinds {
            let at = area.right_bottom()
                - vec2(
                    if below < height { 36. } else { 90. },
                    36. + 57. * below.min(height - 1) as f32,
                );
            let res = hit(ui, "unread-activity-menu", centered(at, 43., 43.))
                .on_hover_text("Непрочитанные сообщения");
            let p = ui.painter();
            p.circle_filled(at, 21., if res.hovered() { t.surface } else { t.panel });
            p.circle_stroke(at, 21., Stroke::new(1., t.border));
            icon(p, Icon::Bell, at, 22., t.accent);
            Popup::menu(&res).show(|ui| {
                for kind in AlertKind::ALL {
                    let n = counts.get(kind);
                    if n > 0
                        && menu_item(
                            ui,
                            symbol(kind),
                            &format!("{}  ·  {}", kind.label(), n),
                            false,
                        )
                    {
                        action = Some(Press::Jump(kind));
                    }
                }
            });
            return action;
        }
        for kind in AlertKind::ALL {
            let n = counts.get(kind);
            if n == 0 {
                continue;
            }
            let center = area.right_bottom()
                - vec2(
                    36. + 54. * (slot / height) as f32,
                    36. + 57. * (slot % height) as f32,
                );
            let res = hit(ui, ("unread-activity", kind), centered(center, 43., 43.))
                .on_hover_text(format!("{}  ·  {}", hint(kind), n));
            let busy = self.navigating.is_some_and(|(_, v)| v.kind == kind)
                || self.clear.iter().any(|v| v.kind == kind);
            let p = ui.painter();
            p.circle_filled(center, 21., if res.hovered() { t.surface } else { t.panel });
            p.circle_stroke(center, 21., Stroke::new(1., t.border));
            let col = if kind == AlertKind::Reaction {
                t.red
            } else {
                t.accent
            };
            icon(p, symbol(kind), center, 22., if busy { t.dim } else { col });
            let tag = center - vec2(0., 20.);
            let label = if n > 99 { "99+".into() } else { n.to_string() };
            let w = (label.len() as f32 * 7. + 8.).max(20.);
            p.rect_filled(centered(tag, w, 20.), 10, t.action);
            text(
                p,
                tag,
                Align2::CENTER_CENTER,
                label,
                bold(11.),
                Color32::WHITE,
            );
            if !busy {
                if res.clicked() {
                    action = Some(Press::Jump(kind));
                }
                res.context_menu(|ui| {
                    if menu_item(ui, symbol(kind), hint(kind), false) {
                        action = Some(Press::Jump(kind));
                    }
                    if menu_item(ui, Icon::DoubleCheck, "Отметить все как прочитанные", false)
                    {
                        action = Some(Press::Clear(kind));
                    }
                });
            }
            slot += 1;
        }
        action
    }
}
impl Desk {
    pub(in crate::ui::home) fn perform_alert(&mut self, act: Press) {
        match act {
            Press::Jump(k) => self.go_to_alert(k),
            Press::Clear(k) => self.clear_alert_kind(k),
        }
    }
}
