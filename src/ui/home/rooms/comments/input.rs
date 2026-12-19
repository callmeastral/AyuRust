use super::*;
impl Overlay {
    pub(super) fn review(
        &mut self,
        ui: &Ui,
        r: Rect,
        t: Theme,
        c: &Control,
        id: i32,
        waiting: bool,
    ) {
        let width = (r.width() - 9.) / 2.;
        let a = xy(r.left(), r.bottom() - 38., width, 37.);
        let b = a.translate(vec2(width + 9., 0.));
        line(
            ui.painter(),
            a.left_top() + vec2(0., -16.),
            r.width(),
            "Удалить эту реплику для всех?",
            bold(14.),
            t.text,
        );
        if button(ui, "live-keep", a, "Отмена", false, t).clicked() {
            self.delete = None
        }
        if !waiting
            && button(
                ui,
                "live-erase",
                b,
                "Удалить",
                true,
                Theme {
                    action: rgb(0xc83647),
                    ..t
                },
            )
            .clicked()
        {
            c.comment(Operation::Delete(id));
            self.delete = None
        }
    }
    pub(super) fn composer(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        c: &Control,
        s: &Snapshot,
    ) -> f32 {
        let compact = r.height() < 238.;
        let h = if compact { 35. } else { 41. };
        let field = xy(r.left(), r.bottom() - h, r.width() - 48., h);
        let id = ui.scope_id().with(("temporary-live-comment", s.actor));
        let limit = s.limit.min(1024);
        let input = ui.place(
            field.shrink2(vec2(11., 1.)),
            TextEdit::singleline(&mut *self.draft)
                .id(id)
                .interactive(!s.waiting)
                .char_limit(4096)
                .margin(0.)
                .align(Align2::LEFT_CENTER)
                .font(normal(14.))
                .text_color(t.text)
                .frame(Frame::NONE)
                .desired_width(field.width() - 22.)
                .hint_text(RichText::new("Сообщение в эфир…").color(t.dim)),
        );
        if self.focus && !s.waiting {
            input.request_focus();
            self.focus = false;
        }
        if let Some(mut state) = TextEdit::load_state(ui.ctx(), id) {
            state.clear_undoer();
            TextEdit::store_state(ui.ctx(), id, state)
        }
        let painter = ui.painter();
        painter.rect_stroke(
            field,
            10,
            Stroke::new(
                1.,
                if input.has_focus() {
                    t.accent
                } else {
                    t.border
                },
            ),
            StrokeKind::Inside,
        );
        let send = field.right_center() + vec2(26., 0.);
        let ready =
            !s.waiting && !self.draft.trim().is_empty() && self.draft.chars().count() <= limit;
        let enter = input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        let active = ready
            && hit(ui, "publish-live", centered(send, 40., h))
                .on_hover_text("Отправить в эфир")
                .clicked();
        painter.circle_filled(send, h * 0.48, if ready { t.action } else { t.surface });
        if s.waiting {
            ui.place(centered(send, 18., 18.), Spinner::new());
        } else {
            icon(
                ui.painter(),
                Icon::Send,
                send,
                h * 0.5,
                if ready { Color32::WHITE } else { t.dim },
            );
        }
        if ready && (active || enter) {
            self.sent = c.comment(Operation::Send(Zeroizing::new(self.draft.trim().into())));
            ui.ctx().request_repaint();
        }
        let painter = ui.painter();
        let mut space = h + 5.;
        let count = self.draft.chars().count();
        if !compact {
            let at = pos2(r.left() + 3., r.bottom() - space - 9.);
            line(
                painter,
                at,
                r.width() - 78.,
                format!("Профиль · {}", self.alias),
                normal(12.),
                t.soft,
            );
            center_text(
                painter,
                pos2(r.right() - 32., at.y),
                64.,
                format!("{count}/{limit}"),
                normal(12.),
                if count > limit { t.red } else { t.dim },
            );
            space += 23.;
        }
        if compact && count > 0 {
            let at = pos2(r.left() + 3., r.bottom() - space - 13.);
            line(
                painter,
                at,
                r.width() - 84.,
                format!("Профиль · {}", self.alias),
                normal(12.),
                t.soft,
            );
            center_text(
                painter,
                pos2(r.right() - 36., at.y),
                72.,
                format!("{count}/{limit}"),
                normal(12.),
                if count > limit { t.red } else { t.dim },
            );
            space += 25.;
        } else if !s.emoji.is_empty() {
            let n = s
                .emoji
                .len()
                .min((r.width() / 40.).floor().clamp(1., 7.) as usize);
            let gap = r.width() / n as f32;
            for (i, key) in s.emoji.iter().take(n).enumerate() {
                let at = pos2(r.left() + gap * (0.5 + i as f32), r.bottom() - space - 16.);
                let rect = centered(at, gap - 3., 32.);
                let action = hit(ui, ("live-react", i), rect).on_hover_text("Отправить реакцию");
                if action.hovered() {
                    painter.rect_filled(rect, 10, t.hover);
                }
                center_text(
                    painter,
                    at,
                    rect.width(),
                    key,
                    normal(21.),
                    if key == "❤" { t.red } else { t.text },
                );
                if !s.waiting && action.clicked() {
                    c.comment(Operation::Send(Zeroizing::new(key.clone())));
                    ui.ctx().request_repaint()
                }
            }
            space += 35.;
        }
        space
    }
}
