use super::*;

impl Desk {
    pub(super) fn deleted_preview(&self, f: &mut Form, prefs: &Prefs) {
        let area = f.row(104.);
        if !f.ui.is_rect_visible(area) {
            return;
        }
        let style = prefs.style();
        let t = Theme::styled(prefs.dark, style);
        let painter = f.ui.painter();
        self.studio
            .backdrop(painter, area, t, style, prefs.streamer);
        let font = fonts::Letters::new(&prefs.lettering, prefs.font_size.clamp(13., 16.)).regular();
        let mark = copies::DeletedMark::layout(painter, &prefs.deleted_mark, area.width() - 96.);
        let w = (painter
            .layout_no_wrap("Удалённое сообщение".into(), font.clone(), t.text)
            .size()
            .x
            + 67.
            + mark.width())
        .min(area.width() - 22.);
        for (i, message) in ["Обычное сообщение", "Удалённое сообщение"]
            .into_iter()
            .enumerate()
        {
            let deleted = i == 1;
            let r = xy(area.left() + 10., area.top() + 9. + i as f32 * 44., w, 40.);
            let mut p = painter.clone();
            if deleted {
                p.multiply_opacity(prefs.copy_opacity());
            }
            p.rect_filled(r, prefs.bubble_radius.min(19), t.incoming);
            let stamp = r.right_center() + vec2(-9., 3.);
            let right = text(
                &p,
                stamp,
                Align2::RIGHT_CENTER,
                if deleted { "12:41" } else { "12:40" },
                normal(11.),
                t.dim,
            );
            if deleted {
                mark.paint(&p, right.left_center() - vec2(mark.width(), 0.), t.red);
            }
            let at = r.left_center() + vec2(12., 0.);
            line(
                &p,
                at,
                (right.left() - at.x - if deleted { mark.width() + 4. } else { 4. }).max(0.),
                message,
                font.clone(),
                t.text,
            );
        }
    }
    pub(super) fn design_preview(&self, f: &mut Form, style: &ChatStyle, prefs: &Prefs) {
        let preview = f.row(119.);
        let t = Theme::styled(prefs.dark, *style);
        let p = f.ui.painter();
        self.studio.backdrop(p, preview, t, *style, prefs.streamer);
        let size = prefs.font_size.min(18.);
        for (outgoing, txt) in [(false, "Как тебе новая тема?"), (true, "Так и оставим!")]
        {
            let natural =
                p.layout_no_wrap(
                    txt.into(),
                    fonts::Letters::new(&prefs.lettering, size).regular(),
                    t.text,
                )
                .size()
                .x + 29.;
            let width = natural.min(preview.width() - 28.);
            let x = if outgoing {
                preview.right() - 14. - width
            } else {
                preview.left() + 14.
            };
            let bubble = xy(
                x,
                preview.top() + if outgoing { 65. } else { 14. },
                width,
                40.,
            );
            let color = if outgoing { t.outgoing } else { t.incoming };
            p.rect_filled(bubble, prefs.bubble_radius.min(19), color);
            if prefs.tail {
                let sign = if outgoing { 1. } else { -1. };
                let base = if outgoing {
                    bubble.right_bottom()
                } else {
                    bubble.left_bottom()
                };
                p.add(Shape::convex_polygon(
                    vec![
                        base - vec2(sign * 10., 16.),
                        base + vec2(sign * 4., -1.),
                        base - vec2(sign * 16., 1.),
                    ],
                    color,
                    Stroke::NONE,
                ));
            }
            line(
                p,
                bubble.left_center() + vec2(14., 0.),
                width - 23.,
                txt,
                fonts::Letters::new(&prefs.lettering, size).regular(),
                t.text,
            );
        }
        p.rect_stroke(preview, 3, Stroke::new(1., f.t.border), StrokeKind::Inside);
    }
    pub(super) fn design_controls(&mut self, f: &mut Form, s: &mut ChatStyle, prefs: &Prefs) {
        let t = f.t;
        let cols = if f.w < 406. { 3 } else { 6 };
        f.header("Палитра");
        let w = (f.w + 6.) / cols as f32;
        let row = f.row(79. * (6 / cols) as f32);
        for (i, (palette, label, accent)) in Palette::ALL.into_iter().enumerate() {
            let choice = Theme::styled(
                t.dark,
                ChatStyle {
                    palette,
                    accent,
                    ..Default::default()
                },
            );
            let a = row.min + vec2((i % cols) as f32 * w, (i / cols) as f32 * 79.);
            let slot = Rect::from_min_size(a, vec2(w - 6., 74.));
            let res = hit(f.ui, ("palette", i), slot);
            let p = f.ui.painter();
            let item = xy(a.x, a.y, w - 6., 50.);
            p.rect_filled(item, 9, choice.back);
            p.rect_filled(
                xy(a.x + 7., a.y + 8., item.width() * 0.62, 13.),
                6,
                choice.incoming,
            );
            p.rect_filled(
                xy(
                    item.right() - 7. - item.width() * 0.53,
                    a.y + 28.,
                    item.width() * 0.53,
                    13.,
                ),
                6,
                choice.outgoing,
            );
            let selected = palette == s.palette;
            let ink = if selected {
                t.accent
            } else if res.hovered() {
                t.text
            } else {
                t.soft
            };
            p.rect_stroke(
                item,
                9,
                Stroke::new(
                    if selected { 2. } else { 1. },
                    if selected || res.hovered() {
                        ink
                    } else {
                        t.border
                    },
                ),
                StrokeKind::Inside,
            );
            text(
                p,
                item.center_bottom() + vec2(0., 13.),
                Align2::CENTER_CENTER,
                label,
                normal(11.8),
                ink,
            );
            if res.clicked() {
                s.palette = palette;
                s.accent = accent;
                s.tint = None;
            }
        }
        f.header("Цвет акцента");
        let colors = f.row(43.);
        let delta = (colors.width() / 7.).min(52.);
        for (i, &(dark, light)) in ACCENTS.iter().enumerate() {
            let center = colors.left_center() + vec2(delta * (0.5 + i as f32), 0.);
            let shade = rgb(if t.dark { dark } else { light });
            let radius = (delta * 0.37).min(14.);
            f.ui.painter().circle_filled(center, radius, shade);
            if i == s.accent && s.tint.is_none() {
                f.ui.painter()
                    .circle_stroke(center, radius + 3.5, Stroke::new(1.6, shade));
                icon(f.ui.painter(), Icon::Check, center, 15., Color32::WHITE);
            }
            if hit(f.ui, ("accent", i), centered(center, delta - 1., 39.)).clicked() {
                s.accent = i;
                s.tint = None;
            }
        }
        let c = colors.left_center() + vec2(delta * 6.5, 0.);
        let area = centered(c, delta.min(38.), 30.);
        let mut u = child(f.ui, "custom-accent", area);
        u.spacing_mut().interact_size = area.size();
        let mut value = s
            .tint
            .unwrap_or_else(|| rgb(ACCENTS[s.accent].1).to_array()[..3].try_into().unwrap());
        if u.color_edit_button_srgb(&mut value)
            .on_hover_text("Свой цвет")
            .changed()
        {
            s.tint = Some(value);
        }
        if s.tint.is_some() {
            f.ui.painter().rect_stroke(
                area.expand(3.),
                6,
                Stroke::new(1.5, t.accent),
                StrokeKind::Outside,
            );
        }
        f.header("Фон чата");
        let mut choices = vec![
            (Background::Soft, "Градиент"),
            (Background::Plain, "Сплошной"),
            (Background::Pattern, "Узор"),
            (Background::Mountains, "Горы"),
            (Background::Tides, "Волны"),
        ];
        if self.studio.photos.available() && !prefs.streamer {
            choices.push((Background::Photo, "Своё фото"));
        }
        let row = f.row(146.);
        let w = (row.width() + 8.) / 3.;
        for (i, (background, name)) in choices.into_iter().enumerate() {
            let slot = Rect::from_min_size(
                row.min + vec2((i % 3) as f32 * w, (i / 3) as f32 * 72.),
                vec2(w - 8., 69.),
            );
            let item = xy(slot.left(), slot.top(), slot.width(), 44.);
            let selected = s.background == background;
            let res = hit(f.ui, ("wall-tile", i), slot);
            let ink = if selected {
                t.accent
            } else if res.hovered() {
                t.text
            } else {
                t.soft
            };
            let p = f.ui.painter();
            let style = ChatStyle {
                background,
                strength: 78,
                ..*s
            };
            self.studio
                .backdrop(p, item, Theme::styled(t.dark, style), style, prefs.streamer);
            p.rect_stroke(
                item,
                3,
                Stroke::new(
                    if selected { 2. } else { 1. },
                    if selected || res.hovered() {
                        ink
                    } else {
                        t.border
                    },
                ),
                StrokeKind::Inside,
            );
            text(
                p,
                item.center_bottom() + vec2(0., 13.),
                Align2::CENTER_CENTER,
                name,
                normal(12.),
                ink,
            );
            if res.clicked() {
                s.background = background;
            }
        }
        if !prefs.streamer && matches!(self.sheet, Sheet::Settings) {
            if self.studio.photos.busy() {
                f.note("Загрузка фотографии…");
            } else {
                if f.action(
                    Icon::Image,
                    if self.studio.photos.available() {
                        "Заменить своё фото"
                    } else {
                        "Выбрать фото с компьютера"
                    },
                    false,
                ) {
                    self.pick_wallpaper(f.ui.ctx());
                }
                if self.studio.photos.available()
                    && f.action(Icon::Trash, "Убрать своё фото из профиля", true)
                {
                    self.sheet = Sheet::Confirm(Confirm::ClearWallpaper);
                }
            }
        }
        if s.background == Background::Photo && !prefs.streamer {
            if self.studio.photos.available() {
                f.switch("Размытие фона", "", &mut s.blur_photo);
            } else {
                f.note("Загрузите своё фото в настройках оформления профиля.");
            }
        }
        if s.background != Background::Plain {
            let mut n = f32::from(s.strength);
            f.slider(
                "Насыщенность фона",
                format!("{}%", s.strength),
                &mut n,
                0.0..=100.,
                1.,
            );
            s.strength = n.round() as u8;
        }
    }
    pub(in crate::ui::home) fn room_style_form(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
        chat: ChatId,
    ) {
        if self.active != Some(chat) {
            self.sheet = Sheet::None;
            return;
        }
        let viewport = Rect::from_min_max(r.min, r.max - vec2(0., 58.));
        let mut u = child(ui, "room-style", viewport);
        if !Popup::is_any_open(ui.ctx()) {
            scroll_input(&u, viewport, &mut self.studio.scroll, prefs.motion(), true);
        }
        let top = viewport.top() - self.studio.scroll.offset() as f32;
        let mut f = Form::new(&mut u, viewport.expand2(vec2(17., 0.)), top - 8., t);
        let mut style = self.studio.room;
        if self.shared_available(chat, prefs) && f.action(Icon::Cloud, "Общая тема Telegram", false)
        {
            self.open_shared(chat, prefs);
            return;
        }
        if self.shared_available(chat, prefs) && f.action(Icon::Image, "Фон чата в Telegram", false)
        {
            self.open_papers(chat, None, prefs);
            return;
        }
        self.design_preview(&mut f, &style, prefs);
        self.design_controls(&mut f, &mut style, prefs);
        f.note("Эти цвета видны только вам в этом чате.");
        self.studio.room = style;
        self.studio
            .scroll
            .resize((f.y - top) as f64, viewport.height() as f64);
        scrollbar(&u, "room-style-bar", viewport, &mut self.studio.scroll, t);
        let reset = xy(r.left(), r.bottom() - 43., r.width() * 0.44, 43.);
        if button(ui, "reset-room", reset, "Как у всех", false, t).clicked() {
            self.local.styles.remove(&chat);
            self.changed();
            self.sheet = Sheet::None;
        }
        if button(
            ui,
            "apply-room",
            Rect::from_min_max(reset.right_top() + vec2(10., 0.), r.max),
            "Применить",
            true,
            t,
        )
        .clicked()
        {
            self.local.styles.insert(chat, style);
            self.changed();
            self.sheet = Sheet::None;
        }
    }
}

pub(super) fn deleted_mark_editor(f: &mut Form, prefs: &mut Prefs) {
    let r = f.row(67.);
    f.mark("Метка удаления", r);
    let t = f.t;
    line(
        f.ui.painter(),
        r.left_top() + vec2(0., 12.),
        r.width(),
        "Метка удаления",
        normal(14.5),
        t.text,
    );
    let row = xy(r.left(), r.top() + 28., r.width(), 37.);
    let custom = Rect::from_min_max(row.min, row.max - vec2(86., 0.));
    let edit = field(
        f.ui,
        "deleted-mark",
        custom,
        &mut prefs.deleted_mark,
        "До 8 символов",
        false,
        t,
    );
    if edit.changed() {
        prefs.limit_deleted_mark();
    }
    for (i, (item, tip)) in [("🧹", "Метка AyuGram"), ("", "Вернуть значок корзины")]
        .into_iter()
        .enumerate()
    {
        let at = row.right_center() - vec2(60. - 42. * i as f32, 0.);
        let slot = centered(at, 36., 36.);
        let resp = hit(f.ui, ("deleted-mark-preset", i), slot).on_hover_text(tip);
        let p = f.ui.painter();
        p.rect_filled(
            slot,
            10,
            if resp.hovered() {
                t.hover
            } else if prefs.deleted_mark.trim() == item {
                t.selected
            } else {
                t.surface
            },
        );
        if item.is_empty() {
            icon(p, Icon::Trash, at, 17., t.red);
        } else {
            text(
                p,
                at,
                Align2::CENTER_CENTER,
                item,
                crate::ui::theme::emoji_font(19.),
                t.text,
            );
        }
        if resp.clicked() {
            prefs.deleted_mark = item.to_owned();
        }
    }
}
