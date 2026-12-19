use super::*;

impl Desk {
    pub(in crate::ui::home) fn topic_panel(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
        chat: ChatId,
    ) {
        if !self.topic_admin(chat, prefs) {
            self.sheet = Sheet::None;
            return;
        }
        if self
            .forum
            .form
            .as_ref()
            .is_some_and(|f| f.chat == chat && f.choosing)
        {
            self.topic_icon_grid(ui, r, t, prefs);
            return;
        }
        let demo = self.offline();
        let Some(f) = self.forum.form.as_mut().filter(|f| f.chat == chat) else {
            self.sheet = Sheet::None;
            return;
        };
        let busy = self.forum.saving.is_some();
        let title = self
            .chats
            .get(&chat)
            .map(|c| c.title.as_str())
            .unwrap_or_default();
        let p = ui.painter().clone();
        let x = r.left();
        let y = r.top();
        let w = r.width();
        let footer = xy(x, r.bottom() - 43., w, 43.);
        let back = xy(x, footer.top(), (w - 9.) * 0.42, 43.);
        let submit = Rect::from_min_max(back.right_top() + vec2(9., 0.), footer.max);
        if let Some(change) = f.confirm.clone() {
            let caption = match &change.action {
                TopicAction::Create { name, .. } => {
                    format!("Новая тема «{name}» появится в группе «{title}».")
                }
                TopicAction::Edit {
                    before,
                    name,
                    previous,
                    emoji,
                } => {
                    if before == name {
                        format!("Участники группы «{title}» увидят новый значок темы «{before}».")
                    } else if previous != emoji {
                        format!(
                            "В группе «{title}» у темы «{before}» изменятся значок и название. Новое название — «{name}»."
                        )
                    } else {
                        format!("В группе «{title}» тема «{before}» получит название «{name}».")
                    }
                }
                action => {
                    let detail = match action {
                        TopicAction::Close(true) => {
                            "Участники смогут читать историю. Отправка сообщений в тему будет закрыта."
                        }
                        TopicAction::Close(false) => "Участники снова смогут писать в эту тему.",
                        TopicAction::Pin(true) => {
                            "Тема появится вверху списка у участников группы."
                        }
                        TopicAction::Pin(false) => "Тема вернётся в обычный список.",
                        TopicAction::Hide(true) => {
                            "Общая тема исчезнет из списка участников. История сохранится."
                        }
                        _ => "Общая тема вернётся в список участников.",
                    };
                    format!("Группа «{title}»\nТема «{}»\n\n{detail}", f.name_original())
                }
            };
            let mut inner = child(
                ui,
                "topic-confirmation",
                Rect::from_min_max(r.min, footer.right_top() - vec2(0., 12.)),
            );
            ScrollArea::vertical().show(&mut inner, |ui| {
                let (row, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 74.), Sense::hover());
                let glyph = match change.action {
                    TopicAction::Close(_) => Icon::Lock,
                    TopicAction::Pin(_) => Icon::Pin,
                    TopicAction::Edit { .. } => Icon::Pen,
                    TopicAction::Hide(_) => Icon::Eye,
                    _ => Icon::Hash,
                };
                ui.painter()
                    .circle_filled(row.center(), 30., alpha(t.accent, 35));
                if matches!(
                    change.action,
                    TopicAction::Edit { .. } | TopicAction::Create { .. }
                ) {
                    f.badge()
                        .paint(&mut self.images, ui.painter(), row.center(), t, prefs, demo);
                } else {
                    icon(ui.painter(), glyph, row.center(), 28., t.accent);
                }
                ui.add_space(9.);
                ui.label(
                    RichText::new(format!("{}?", change.label()))
                        .font(bold(20.))
                        .color(t.text),
                );
                ui.add_space(9.);
                ui.label(RichText::new(caption).font(normal(15.)).color(t.soft));
                if !f.error.is_empty() {
                    ui.add_space(14.);
                    ui.label(RichText::new(&f.error).color(t.red));
                }
                if !busy
                    && !f.error.is_empty()
                    && matches!(change.action, TopicAction::Create { .. })
                {
                    ui.label(RichText::new("Перед повтором проверьте список тем.").color(t.dim));
                }
            });
            if busy {
                text(
                    &p,
                    footer.center(),
                    Align2::CENTER_CENTER,
                    "Сохраняем изменения…",
                    normal(14.),
                    t.soft,
                );
                ui.ctx().request_repaint_after_secs(0.5);
            } else if button(ui, "review-back", back, "Назад", false, t).clicked() {
                f.confirm = None;
                f.error.clear();
            } else if button(ui, "review-submit", submit, change.label(), true, t).clicked() {
                self.submit_topic(prefs);
            }
            return;
        }

        line(&p, pos2(x, y + 9.), w, title, bold(13.), t.accent);
        let can_choose = f.topic.as_ref().is_none_or(|v| v.id > 1);
        let offset = if can_choose {
            let rect = xy(x, y + 32., 48., 46.);
            let a = hit(ui, "open-topic-icons", rect);
            p.rect_filled(rect, 11, if a.hovered() { t.selected } else { t.surface });
            f.badge()
                .paint(&mut self.images, &p, rect.center(), t, prefs, demo);
            let badge = rect.right_bottom() - vec2(4., 4.);
            p.circle_filled(badge, 8., t.action);
            icon(&p, Icon::Pen, badge, 10., Color32::WHITE);
            if a.on_hover_text("Выбрать значок темы").clicked() {
                self.choose_topic_icon(prefs);
                return;
            }
            59.
        } else {
            0.
        };
        let entry = xy(x + offset, y + 32., w - offset, 46.);
        let field = field(
            ui,
            "topic-title",
            entry,
            &mut f.name,
            "Название темы",
            false,
            t,
        );
        if std::mem::take(&mut f.focus) {
            field.request_focus();
        }
        if field.changed() {
            f.error.clear();
        }
        let count = f.name.trim().chars().count();
        line(
            &p,
            pos2(x, y + 97.),
            w - 93.,
            if f.error.is_empty() {
                "Название видно всем участникам"
            } else {
                &f.error
            },
            normal(12.5),
            if f.error.is_empty() { t.dim } else { t.red },
        );
        text(
            &p,
            pos2(r.right(), y + 97.),
            Align2::RIGHT_CENTER,
            format!("{count} / 128"),
            normal(12.),
            if count > 128 { t.red } else { t.dim },
        );
        p.hline(r.x_range(), y + 119., Stroke::new(1., t.border));
        if let Some(v) = f.topic.clone() {
            let actions = [
                (
                    Icon::Pin,
                    TopicAction::Pin(!v.pinned),
                    if v.pinned {
                        "Открепить тему"
                    } else {
                        "Закрепить тему"
                    },
                ),
                (
                    Icon::Lock,
                    TopicAction::Close(!v.closed),
                    if v.closed {
                        "Снова открыть тему"
                    } else {
                        "Закрыть тему"
                    },
                ),
                (
                    if v.hidden { Icon::Eye } else { Icon::EyeOff },
                    TopicAction::Hide(!v.hidden),
                    if v.hidden {
                        "Показать общую тему"
                    } else {
                        "Скрыть общую тему"
                    },
                ),
            ];
            for (i, (glyph, action, label)) in actions
                .into_iter()
                .take(if v.id == 1 { 3 } else { 2 })
                .enumerate()
            {
                let row = xy(x, y + 132. + 53. * i as f32, w, 48.);
                let resp = hit(ui, ("topic-action", i), row);
                p.rect_filled(row, 11, if resp.hovered() { t.hover } else { t.surface });
                icon(&p, glyph, row.left_center() + vec2(23., 0.), 19., t.accent);
                line(
                    &p,
                    row.left_center() + vec2(46., 0.),
                    w - 81.,
                    label,
                    normal(14.),
                    t.text,
                );
                icon(
                    &p,
                    Icon::Next,
                    row.right_center() - vec2(21., 0.),
                    15.,
                    t.dim,
                );
                if resp.clicked() {
                    f.review(action);
                    return;
                }
            }
        } else {
            text(
                &p,
                pos2(x, y + 144.),
                Align2::LEFT_CENTER,
                "Цвет значка",
                bold(14.),
                t.text,
            );
            let step = w / 6.;
            for (i, shade) in TOPIC_COLORS.into_iter().enumerate() {
                let at = pos2(x + step * (i as f32 + 0.5), y + 189.);
                let choice = hit(ui, ("topic-color", i), centered(at, step.min(48.), 48.));
                if choice.clicked() {
                    f.color = shade;
                }
                p.circle_filled(at, 17., rgb(shade));
                if f.color == shade || choice.hovered() {
                    p.circle_stroke(at, 21., Stroke::new(2., rgb(shade)));
                }
                if f.color == shade {
                    icon(&p, Icon::Check, at, 20., rgb(0x182934));
                }
            }
            let example = xy(x, y + 232., w, 59.);
            p.rect_filled(example, 12, t.surface);
            let pos = example.left_center() + vec2(30., 0.);
            f.badge().paint(&mut self.images, &p, pos, t, prefs, demo);
            line(
                &p,
                pos + vec2(32., 0.),
                w - 79.,
                if count == 0 {
                    "Новая тема"
                } else {
                    f.name.trim()
                },
                bold(14.),
                t.text,
            );
        }
        let label = match &f.topic {
            Some(topic) if f.emoji != topic.emoji => "Сохранить",
            Some(_) => "Переименовать",
            None => "Создать тему",
        };
        if button(ui, "leave-topic-form", back, "К списку", false, t).clicked() {
            self.reset_topics(chat);
        } else if button(ui, "edit-topic-name", submit, label, true, t).clicked()
            || field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
        {
            f.name_review();
        }
    }
}

impl Form {
    fn badge(&self) -> Badge<'_> {
        Badge {
            emoji: self.emoji,
            color: self.color,
            label: if self.name.trim().is_empty() {
                "Н"
            } else {
                &self.name
            },
            general: self.topic.as_ref().is_some_and(|v| v.id == 1),
        }
    }

    fn name_original(&self) -> &str {
        self.topic.as_ref().map_or("", |t| t.title.as_str())
    }
}
