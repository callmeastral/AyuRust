use super::*;
impl Editor {
    pub(super) fn custom(&mut self, ui: &mut Ui, r: Rect, t: Theme) {
        let p = ui.painter().clone();
        let row = (r.height() / 3.).clamp(29., 49.);
        let start = r.center().y - row;
        let l = r.left();
        let w = r.width();
        let part = (w - 8.) * 0.5;
        let btn = |x: f32| xy(x, start - row * 0.5 + 1., part, (row - 2.).min(39.));
        if button(ui, "paper-choose", btn(l), "Выбрать фото", false, t).clicked() {
            self.pick_file(ui.ctx())
        }
        if button(
            ui,
            "paper-color",
            btn(l + part + 8.),
            "Новый градиент",
            false,
            t,
        )
        .clicked()
        {
            self.choose(Some(ChatPaper::fill(
                if self.dark {
                    &[0x2d5982, 0x153044]
                } else {
                    &[0xe8ecfc, 0xb9d8d9]
                },
                45,
            )));
        }
        let Some(paper) = self.select.as_mut() else {
            message(
                &p,
                xy(l, start + row * 0.65, w, row * 1.7),
                "Загрузите фотографию или создайте фон из двух, трёх или четырёх цветов.",
                t.soft,
                14.,
            );
            return;
        };
        let center = start + row;
        if paper.photo() {
            line(
                &p,
                pos2(l, center),
                w - 75.,
                "Размытие",
                normal(14.),
                t.text,
            );
            toggle(
                ui,
                "paper-blur",
                centered(pos2(r.right() - 23., center), 46., row.min(34.)),
                &mut paper.blur,
                t,
            );
            let mut value = paper.intensity.unwrap_or(0).clamp(0, 100);
            if adjust(ui, xy(l, center + row * 0.5, w, row), t, &mut value, false) {
                paper.intensity = Some(value);
                self.dark = true;
            }
        } else if !paper.colors.is_empty() {
            let step = (w - 96.).min(220.) / 4.;
            self.slot = self.slot.min(paper.colors.len() - 1);
            for (i, value) in paper.colors.iter_mut().enumerate() {
                let area = centered(
                    pos2(l + step * (i as f32 + 0.5), center),
                    step - 7.,
                    (row - 5.).min(34.),
                );
                let mut child = child(ui, ("paper-color-picker", i), area);
                child.spacing_mut().interact_size = area.size();
                let [_, red, green, blue] = value.to_be_bytes();
                let mut s = [red, green, blue];
                let res = child
                    .color_edit_button_srgb(&mut s)
                    .on_hover_text(format!("#{:06X}", *value));
                if res.clicked() || res.changed() {
                    self.slot = i;
                }
                if res.changed() {
                    *value = u32::from_be_bytes([0, s[0], s[1], s[2]])
                }
                if self.slot == i {
                    p.rect_stroke(
                        area.expand(2.),
                        6,
                        Stroke::new(1., t.accent),
                        StrokeKind::Outside,
                    );
                }
            }
            if paper.colors.len() < 4
                && icon_button(
                    ui,
                    "paper-plus",
                    pos2(r.right() - 61., center),
                    Icon::Plus,
                    "Добавить цвет",
                    t,
                )
                .clicked()
            {
                let c = rgb(paper.colors[self.slot]);
                let new = mix(c, t.accent, 0.49);
                paper
                    .colors
                    .push(u32::from_be_bytes([0, new.r(), new.g(), new.b()]));
                self.slot = paper.colors.len() - 1;
                if paper.colors.len() != 2 {
                    paper.rotation = 0;
                }
            }
            if paper.colors.len() > 1
                && icon_button(
                    ui,
                    "paper-minus",
                    pos2(r.right() - 18., center),
                    Icon::Trash,
                    "Убрать выбранный цвет",
                    t,
                )
                .clicked()
            {
                paper.colors.remove(self.slot);
                self.slot = self.slot.min(paper.colors.len() - 1);
                if paper.colors.len() != 2 {
                    paper.rotation = 0;
                }
            }
            if paper.pattern() {
                let mut n = paper.intensity.unwrap_or(45);
                if adjust(ui, xy(l, center + row * 0.5, w, row), t, &mut n, true) {
                    paper.intensity = Some(n)
                }
            } else {
                let label = format!("Цвет {}    #{:06X}", self.slot + 1, paper.colors[self.slot]);
                line(
                    &p,
                    pos2(l + 4., center + row),
                    w - 125.,
                    &label,
                    normal(14.),
                    t.soft,
                );
                if paper.colors.len() == 2
                    && button(
                        ui,
                        "paper-angle",
                        centered(
                            pos2(r.right() - 50., center + row),
                            100.,
                            (row - 3.).min(36.),
                        ),
                        &format!("Угол {}°", paper.rotation),
                        false,
                        t,
                    )
                    .clicked()
                {
                    paper.rotation = (paper.rotation + 45) % 360;
                }
            }
        } else {
            message(
                &p,
                xy(l, start + row * 0.65, w, row * 1.7),
                "Цвета этой темы выбирает Telegram.",
                t.soft,
                14.,
            );
        }
    }
}
fn adjust(ui: &mut Ui, r: Rect, t: Theme, value: &mut i32, pattern: bool) -> bool {
    let p = ui.painter().clone();
    let name = if pattern {
        "Узор"
    } else {
        "Затемнение"
    };
    let width = if pattern { 61. } else { 103. };
    line(&p, r.left_center(), width - 3., name, normal(14.), t.text);
    text(
        &p,
        r.right_center(),
        Align2::RIGHT_CENTER,
        format!("{}%", *value),
        bold(13.),
        t.accent,
    );
    let inner = xy(
        r.left() + width,
        r.center().y - 12.,
        r.width() - width - 60.,
        24.,
    );
    let mut area = child(ui, "paper-strength", inner);
    area.spacing_mut().slider_width = inner.width() - 3.;
    area.place(
        inner,
        Slider::new(value, if pattern { -100..=100 } else { 0..=100 })
            .show_value(false)
            .trailing_fill(true),
    )
    .changed()
}
