use super::*;

pub(super) fn chooser(
    ui: &mut Ui,
    r: Rect,
    t: Theme,
    reader: &mut Reader,
    multi: Option<&HashSet<String>>,
) -> Option<Language> {
    let p = ui.painter().clone();
    let keys = |k| ui.input_mut(|i| i.consume_key(Modifiers::NONE, k));
    let movement = if keys(Key::ArrowDown) {
        1
    } else if keys(Key::ArrowUp) {
        -1
    } else {
        0
    };
    let enter = keys(Key::Enter);
    let top = xy(r.left(), r.top(), r.width(), 42.);
    let back = icon_button(
        ui,
        "reader-back",
        top.left_center() + vec2(15., 0.),
        Icon::Back,
        "Вернуться к переводу",
        t,
    );
    if back.clicked() {
        reader.choosing = false;
        return None;
    }
    let start = std::mem::take(&mut reader.focus);
    let field = field(
        ui,
        "find-language",
        Rect::from_min_max(r.min + vec2(42., 0.), top.max),
        &mut reader.query,
        "Поиск языка или кода",
        false,
        t,
    );
    if start {
        field.request_focus();
    }
    if field.changed() {
        reader.cursor = 0;
    }
    let options = languages::search(&reader.query);
    let list = Rect::from_min_max(r.min + vec2(0., 53.), r.max);
    if options.is_empty() {
        text(
            &p,
            list.center(),
            Align2::CENTER_CENTER,
            "Язык не найден",
            normal(14.),
            t.soft,
        );
        return None;
    }
    let code = reader.language.unwrap_or(languages::ALL[0]).0;
    if start {
        reader.cursor = options.iter().position(|v| v.0 == code).unwrap_or(0);
    }
    reader.cursor = (reader.cursor as isize + movement).rem_euclid(options.len() as isize) as usize;
    if enter {
        return Some(options[reader.cursor]);
    }
    let mut target = None;
    let mut body = child(ui, "language-choices", list);
    body.spacing_mut().item_spacing.y = 0.;
    ScrollArea::vertical()
        .id_salt("language-scroll")
        .show(&mut body, |ui| {
            for (i, lang) in options.iter().enumerate() {
                let (r, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 42.), Sense::hover());
                if reader.cursor == i && (start || movement != 0 || field.changed()) {
                    ui.scroll_to_rect(r, None)
                }
                if !ui.is_rect_visible(r) {
                    continue;
                }
                let p = ui.painter();
                let row = r.shrink2(vec2(0., 1.));
                let res = hit(ui, ("choose-language", lang.0), row);
                if res.hovered() || reader.cursor == i {
                    p.rect_filled(
                        row,
                        10,
                        if reader.cursor == i {
                            t.selected
                        } else {
                            t.hover
                        },
                    );
                }
                if res.clicked() {
                    target = Some(*lang)
                }
                let badge = centered(row.left_center() + vec2(28., 0.), 35., 24.);
                p.rect_filled(badge, 7, t.surface);
                text(
                    p,
                    badge.center(),
                    Align2::CENTER_CENTER,
                    lang.0.to_ascii_uppercase(),
                    bold(12.),
                    t.soft,
                );
                line(
                    p,
                    row.left_center() + vec2(58., 0.),
                    row.width() - 99.,
                    lang.1,
                    normal(14.5),
                    t.text,
                );
                if multi.map_or(lang.0 == code, |selected| selected.contains(lang.0)) {
                    icon(
                        p,
                        Icon::Check,
                        row.right_center() - vec2(20., 0.),
                        19.,
                        t.accent,
                    );
                }
            }
        });
    target
}

fn reading(ui: &mut Ui, m: &Message, prefs: &Prefs, t: Theme) {
    let (mut job, _) = rich::text_job(m, ui.available_width().max(20.), prefs, t, true);
    for s in &mut job.sections {
        // Links in a translated sentence are for reading, never navigation.
        if s.format.underline.width > 0. {
            s.format.color = t.text;
        }
    }
    ui.add(Label::new(job).wrap().selectable(true));
}

impl Desk {
    pub(in crate::ui::home) fn translation_panel(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
        c: ChatId,
        id: MsgId,
    ) {
        if self.tools.reader.choosing {
            if let Some(target) = chooser(ui, r, t, &mut self.tools.reader, None) {
                let reader = &mut self.tools.reader;
                reader.choosing = false;
                if reader.hidden {
                    reader.language = Some(target);
                } else if reader.language != Some(target) || !reader.error.is_empty() {
                    self.request_translation(target, prefs);
                }
            }
            return;
        }
        let Some(original) = self.source(c, id, prefs) else {
            return;
        };
        let reader = &self.tools.reader;
        let lang = reader.language.unwrap_or(languages::ALL[0]);
        let p = ui.painter().clone();
        let selector = xy(r.left(), r.top(), r.width(), 54.);
        let choose = hit(ui, "translation-target", selector);
        soft_rect(
            &p,
            selector,
            13,
            if choose.hovered() { t.hover } else { t.surface },
            t.border,
        );
        icon(
            &p,
            Icon::Language,
            selector.left_center() + vec2(25., 0.),
            23.,
            t.accent,
        );
        line(
            &p,
            selector.left_center() + vec2(49., -10.),
            selector.width() - 96.,
            "Язык перевода",
            normal(12.),
            t.soft,
        );
        line(
            &p,
            selector.left_center() + vec2(49., 10.),
            selector.width() - 96.,
            lang.1,
            bold(14.5),
            t.text,
        );
        icon(
            &p,
            Icon::Down,
            selector.right_center() - vec2(24., 0.),
            18.,
            t.soft,
        );
        if choose.clicked() || ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F)) {
            self.tools.reader.focus = true;
            self.tools.reader.query.clear();
            self.tools.reader.choosing = true;
            return;
        }
        let action = xy(r.left(), r.bottom() - 43., r.width(), 43.);
        let view = Rect::from_min_max(r.min + vec2(3., 75.), action.right_top() - vec2(3., 18.));
        if reader.hidden || !reader.error.is_empty() || reader.pending.is_some() {
            let center = view.center();
            let (info, cta) = if reader.hidden {
                icon(&p, Icon::EyeOff, center - vec2(0., 52.), 28., t.dim);
                (
                    "В сообщении есть спойлер. Перевод может раскрыть скрытый фрагмент.",
                    Some("Показать и перевести"),
                )
            } else if reader.pending.is_some() {
                ui.place(
                    centered(center - vec2(0., 43.), 39., 39.),
                    Spinner::new().size(26.).color(t.accent),
                );
                ("Получаем перевод из Telegram…", None)
            } else {
                (reader.error.as_str(), Some("Повторить перевод"))
            };
            let g = p.layout(info.into(), normal(14.), t.soft, view.width().min(323.));
            p.galley(center - g.size() * 0.5, g, t.soft);
            if let Some(cta) = cta
                && button(ui, "translate-again", action, cta, true, t).clicked()
            {
                self.tools.reader.hidden = false;
                self.request_translation(lang, prefs)
            }
            return;
        }
        let translated = Message {
            text: self.tools.translation.clone(),
            entities: reader.entities.clone().into(),
            ..Message::default()
        };
        let mut content = child(ui, "translated-message", view);
        ScrollArea::vertical()
            .id_salt(("reading", c, id, lang.0))
            .show(&mut content, |ui| {
                ui.label(
                    RichText::new(if self.offline() {
                        "Пример перевода"
                    } else {
                        "Перевод Telegram"
                    })
                    .font(bold(13.))
                    .color(t.accent),
                );
                ui.add_space(4.);
                reading(ui, &translated, prefs, t);
                ui.add_space(14.);
                ui.separator();
                ui.add_space(11.);
                ui.label(RichText::new("Оригинал").font(bold(13.)).color(t.soft));
                ui.add_space(4.);
                reading(ui, original, prefs, t);
            });
        let done = reader
            .copied
            .is_some_and(|t| t.elapsed() < Duration::from_millis(1200));
        let inline = inline_allowed(original) && !spoiler(&translated);
        let copy = if inline {
            let half = (action.width() - 10.) * 0.5;
            let show = xy(action.right() - half, action.top(), half, action.height());
            if button(ui, "show-translation", show, "Показать в чате", true, t).clicked()
            {
                self.show_in_chat(prefs);
                return;
            }
            xy(action.left(), action.top(), half, action.height())
        } else {
            action
        };
        let label = if done {
            "Скопировано"
        } else if inline {
            "Скопировать"
        } else {
            "Скопировать перевод"
        };
        if button(ui, "copy-translation", copy, label, !inline, t).clicked() {
            ui.ctx().copy_text(translated.text);
            self.tools.reader.copied = Some(Instant::now());
            ui.ctx().request_repaint_after(Duration::from_millis(1200));
        }
    }
}
