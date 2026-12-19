use super::*;

#[derive(Default)]
pub(super) struct Settings {
    pub(super) chat: Option<ChatId>,
    picker: Reader,
    exclusions: bool,
    confirm: Option<bool>,
}

fn row(ui: &Ui, r: Rect, t: Theme, glyph: Icon, label: &str, detail: &str) -> bool {
    let p = ui.painter();
    let res = hit(ui, ("language-option", glyph), r);
    soft_rect(
        p,
        r,
        12,
        if res.hovered() { t.hover } else { t.surface },
        t.border,
    );
    icon(p, glyph, r.left_center() + vec2(23., 0.), 21., t.accent);
    line(
        p,
        r.left_center() + vec2(46., -10.),
        r.width() - 84.,
        label,
        bold(14.),
        t.text,
    );
    line(
        p,
        r.left_center() + vec2(46., 10.),
        r.width() - 84.,
        detail,
        normal(12.5),
        t.soft,
    );
    icon(p, Icon::Next, r.right_center() - vec2(20., 0.), 16., t.dim);
    res.clicked()
}
impl Settings {
    fn select(&mut self, exclude: bool) {
        self.exclusions = exclude;
        self.picker.choosing = true;
        self.picker.focus = true;
        self.picker.cursor = 0;
        self.picker.query.clear();
    }
}
impl Desk {
    pub(in crate::ui::home) fn translation_menu(&self, c: &Chat, prefs: &Prefs) -> bool {
        supports(c) && !prefs.streamer && !self.obscured && !self.checking_out && c.id != self.me
    }
    pub(in crate::ui::home) fn open_translation_settings(&mut self, id: ChatId, prefs: &Prefs) {
        if self.active != Some(id)
            || !self
                .chats
                .get(&id)
                .is_some_and(|c| self.translation_menu(c, prefs))
        {
            return;
        }
        self.stop_translation();
        let code = self
            .chat_target(id)
            .unwrap_or_else(|| find(&self.local.translation_language).0);
        self.tools.automatic.settings = Settings {
            chat: Some(id),
            picker: Reader {
                language: Some(find(code)),
                ..Default::default()
            },
            ..Default::default()
        };
        if self.translation_premium() {
            self.info_for_translation(id)
        }
        self.sheet = Sheet::TranslateChat(id)
    }
    pub(in crate::ui::home) fn automatic_back(&mut self) -> bool {
        let s = &mut self.tools.automatic.settings;
        if s.confirm.take().is_some() {
            true
        } else {
            std::mem::take(&mut s.picker.choosing)
        }
    }
    fn translation_hint_confirm(&mut self, ui: &Ui, r: Rect, t: Theme, id: ChatId, disable: bool) {
        let p = ui.painter();
        let center = r.center() - vec2(0., 26.);
        icon(
            p,
            if disable { Icon::EyeOff } else { Icon::Eye },
            center - vec2(0., 85.),
            34.,
            t.accent,
        );
        let title = if disable {
            "Скрыть подсказку?"
        } else {
            "Вернуть подсказку?"
        };
        text(
            p,
            center - vec2(0., 39.),
            Align2::CENTER_CENTER,
            title,
            bold(18.),
            t.text,
        );
        let caption = if disable {
            "Telegram перестанет предлагать перевод этого чата на всех устройствах. Перевод вручную останется доступен."
        } else {
            "Telegram снова сможет предлагать перевод этого чата на всех устройствах. Сам перевод включается отдельно."
        };
        let mut job =
            egui::text::LayoutJob::simple(caption.into(), normal(14.), t.soft, r.width().min(320.));
        job.halign = Align::Center;
        let galley = p.layout_job(job);
        p.galley(center + vec2(0., -4.), galley, t.soft);
        let w = (r.width() - 10.) / 2.;
        let y = r.bottom() - 43.;
        if button(
            ui,
            "hint-cancel",
            xy(r.left(), y, w, 43.),
            "Назад",
            false,
            t,
        )
        .clicked()
        {
            self.tools.automatic.settings.confirm = None
        }
        if button(
            ui,
            "hint-confirm",
            xy(r.right() - w, y, w, 43.),
            if disable {
                "Скрыть"
            } else {
                "Вернуть"
            },
            true,
            t,
        )
        .clicked()
        {
            self.change_translation_hint(id, disable);
            self.tools.automatic.settings.confirm = None;
            self.sheet = Sheet::None;
        }
    }
    pub(in crate::ui::home) fn translation_settings(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
        id: ChatId,
    ) {
        let Some(chat) = self
            .chats
            .get(&id)
            .filter(|c| self.translation_menu(c, prefs))
        else {
            return;
        };
        let active = self.chat_target(id);
        let allowed = self.automatic_available(chat);
        let premium = self.translation_premium();
        let pending = self.hint_in_progress(id);
        let setup = &mut self.tools.automatic.settings;
        if setup.chat != Some(id) {
            return;
        }
        if let Some(disabled) = setup.confirm {
            self.translation_hint_confirm(ui, r, t, id, disabled);
            return;
        }
        if setup.picker.choosing {
            let mut area = r;
            if setup.exclusions {
                area.max.y -= 54.;
                let done = xy(r.left(), r.bottom() - 43., r.width(), 43.);
                if button(
                    ui,
                    "finish-exclusions",
                    done,
                    &format!("Готово · {}", self.local.translate_excluded.len()),
                    true,
                    t,
                )
                .clicked()
                {
                    setup.picker.choosing = false;
                    return;
                }
            }
            if let Some(target) = panel::chooser(
                ui,
                area,
                t,
                &mut setup.picker,
                setup.exclusions.then_some(&self.local.translate_excluded),
            ) {
                if setup.exclusions {
                    if !self.local.translate_excluded.remove(target.0) {
                        self.local.translate_excluded.insert(target.0.to_owned());
                    }
                    self.stop_automatic();
                    self.changed();
                } else {
                    setup.picker.choosing = false;
                    setup.picker.language = Some(target)
                }
            }
            return;
        }
        let lang = setup.picker.language.unwrap_or(languages::ALL[0]);
        let p = ui.painter();
        let action = xy(r.left(), r.bottom() - 43., r.width(), 43.);
        let top = xy(r.left(), r.top(), r.width(), 55.);
        if row(ui, top, t, Icon::Language, "Язык перевода", lang.1)
            || ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F))
        {
            setup.select(false);
            return;
        }
        let excluded = &self.local.translate_excluded;
        let description = if excluded.is_empty() {
            "Нет исключений".to_owned()
        } else {
            let names: Vec<_> = languages::ALL
                .iter()
                .filter(|v| excluded.contains(v.0))
                .map(|v| v.1)
                .take(3)
                .collect();
            if excluded.len() > 3 {
                format!("{} и ещё {}", names.join(", "), excluded.len() - 3)
            } else {
                names.join(", ")
            }
        };
        if row(
            ui,
            top.translate(vec2(0., 64.)),
            t,
            Icon::Filter,
            "Не переводить в этом профиле",
            &description,
        ) {
            setup.select(true);
            return;
        }
        let mut y = top.bottom() + 79.;
        if premium {
            let prior = self
                .info
                .as_ref()
                .filter(|v| v.chat == id)
                .map(|v| v.translations_disabled);
            let detail = match prior {
                _ if pending => "Сохраняем…",
                Some(true) => "Скрыта на всех устройствах",
                Some(false) => "Разрешена на всех устройствах",
                None => "Проверить настройку Telegram",
            };
            if row(
                ui,
                top.translate(vec2(0., 128.)),
                t,
                Icon::Bell,
                "Подсказка в этом чате",
                detail,
            ) && !pending
            {
                if let Some(old) = prior {
                    setup.confirm = Some(!old)
                } else {
                    self.info_for_translation(id)
                }
                return;
            }
            y += 64.;
        }
        let summary = if self.offline() {
            "Пример перевода"
        } else if allowed {
            "Как работает перевод"
        } else {
            "Нужен Telegram Premium"
        };
        let body = if !allowed {
            "В этом чате можно переводить отдельные сообщения. Нажмите правой кнопкой по тексту и выберите «Перевести»."
        } else if self.offline() {
            "В демо используются готовые пары фраз. Нажмите на заголовок перевода в сообщении, чтобы прочитать оригинал."
        } else {
            "Переводятся входящие сообщения на экране. Язык определяется на этом компьютере. Для перевода клиент передаёт Telegram номера сообщений и язык."
        };
        line(
            p,
            pos2(r.left() + 2., y + 12.),
            r.width() - 4.,
            summary,
            bold(13.5),
            t.accent,
        );
        let note = p.layout(body.into(), normal(13.5), t.soft, r.width() - 5.);
        p.galley(pos2(r.left() + 2., y + 29.), note, t.soft);
        if !allowed {
            if button(ui, "close-translation-options", action, "Понятно", true, t).clicked()
            {
                self.sheet = Sheet::None
            }
            return;
        }
        if active.is_some() {
            let half = (r.width() - 10.) / 2.;
            if button(
                ui,
                "stop-translation",
                xy(action.left(), action.top(), half, 43.),
                "Выключить",
                false,
                t,
            )
            .clicked()
            {
                self.change_translation(id, None, prefs);
                self.sheet = Sheet::None;
                return;
            }
        }
        let apply = if active.is_some() {
            xy(
                action.center().x + 5.,
                action.top(),
                (r.width() - 10.) / 2.,
                43.,
            )
        } else {
            action
        };
        if button(
            ui,
            "apply-translation",
            apply,
            if active.is_some() {
                "Сохранить"
            } else {
                "Перевести чат"
            },
            true,
            t,
        )
        .clicked()
        {
            if active != Some(lang.0) {
                self.change_translation(id, Some(lang.0), prefs)
            }
            self.sheet = Sheet::None
        }
    }
}

impl Desk {
    pub(in crate::ui::home) fn translation_strip(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        chat: &Chat,
        t: Theme,
        prefs: &Prefs,
    ) -> f32 {
        let Some(scope) = self.conversation_scope(chat, prefs) else {
            return 0.;
        };
        let current = self
            .tools
            .automatic
            .flow
            .as_ref()
            .filter(|v| v.scope == scope);
        let offer = current.and_then(|v| v.offer);
        if scope.target.is_none()
            && (offer.is_none()
                || !self
                    .info
                    .as_ref()
                    .is_some_and(|v| v.chat == chat.id && !v.translations_disabled))
        {
            return 0.;
        }
        let r = xy(area.left(), area.top(), area.width(), 42.);
        let settings = r.right_center() - vec2(24., 0.);
        let area = xy(r.left() + 5., r.top() + 3., r.width() - 56., 36.);
        let tap = hit(ui, "translation-strip", area);
        let p = ui.painter().clone();
        p.rect_filled(r, 0, t.panel);
        p.hline(r.x_range(), r.bottom(), Stroke::new(1., t.border));
        if tap.hovered() {
            p.rect_filled(area, 9, t.hover);
        }
        let busy = current.is_some_and(|v| v.job.pending.is_some());
        let error = current.map(|v| v.job.error.as_str()).unwrap_or_default();
        let center = area.left_center() + vec2(21., 0.);
        if busy {
            ui.place(
                centered(center, 20., 20.),
                Spinner::new().size(17.).color(t.accent),
            );
        } else {
            icon(
                &p,
                if error.is_empty() {
                    Icon::Language
                } else {
                    Icon::Refresh
                },
                center,
                19.,
                t.accent,
            );
        }
        let can_stop = scope.target.is_some() && area.width() > 205.;
        let tail = if can_stop { 102. } else { 0. };
        let caption = if !error.is_empty() {
            "Повторить перевод".to_owned()
        } else if let Some(tag) = scope.target {
            if area.width() > 300. {
                format!("Перевод  ·  {}", find(tag).1)
            } else {
                format!("Перевод · {}", tag.to_ascii_uppercase())
            }
        } else {
            let source = offer.unwrap_or_default();
            format!(
                "Перевести чат  ·  {}",
                if area.width() > 320. {
                    find(source).1.to_owned()
                } else {
                    source.to_ascii_uppercase()
                }
            )
        };
        line(
            &p,
            center + vec2(19., 0.),
            area.width() - 48. - tail,
            caption,
            bold(14.),
            t.accent,
        );
        let stop = if can_stop {
            let rect = centered(area.right_center() - vec2(51., 0.), 97., 29.);
            p.rect_filled(
                rect,
                9,
                if ui.rect_contains_pointer(rect) {
                    t.selected
                } else {
                    t.surface
                },
            );
            text(
                &p,
                rect.center(),
                Align2::CENTER_CENTER,
                "Оригинал",
                bold(13.),
                t.accent,
            );
            rect
        } else {
            Rect::NOTHING
        };
        if tap.clicked() {
            if scope.target.is_some()
                && tap.interact_pointer_pos().is_some_and(|p| stop.contains(p))
            {
                self.change_translation(chat.id, None, prefs);
            } else if !error.is_empty() {
                self.stop_automatic();
            } else {
                self.open_translation_settings(chat.id, prefs);
            }
            ui.ctx().request_repaint()
        } else if ui.rect_contains_pointer(stop) {
            tap.on_hover_text("Выключить перевод и вернуться к оригиналу");
        } else if !error.is_empty() {
            tap.on_hover_text(error);
        }
        if icon_button(
            ui,
            "automatic-settings",
            settings,
            Icon::Sliders,
            "Настроить перевод чата",
            t,
        )
        .clicked()
        {
            self.open_translation_settings(chat.id, prefs)
        }
        43.
    }
}

impl Desk {
    pub(in crate::ui::home) fn automatic_scene(&mut self, scene: &str, prefs: &Prefs) {
        if !self.offline() {
            return;
        }
        let Some(id) = self.active else { return };
        self.local.translation_language = "ru".to_owned();
        self.info = Some(Info {
            chat: id,
            ..Default::default()
        });
        if let Some(h) = self.histories.get_mut(&id) {
            let rows = h
                .iter()
                .rev()
                .take(10)
                .filter(|m| supported_message(m))
                .filter_map(|m| {
                    let text = sample::sample(&m.text, "en")?;
                    let mut m = m.clone();
                    m.text = text.into();
                    m.entities = Box::default();
                    Some(m)
                })
                .collect::<Vec<_>>();
            for m in rows {
                h.upsert(m);
            }
        }
        match scene {
            "translation-auto" | "translation-error" => {
                self.change_translation(id, Some("ru"), prefs);
                let Some(scope) = self.conversation_scope(&self.chats[&id], prefs) else {
                    return;
                };
                let mut flow = Flow::new(scope);
                let items = self.histories[&id]
                    .iter()
                    .rev()
                    .take(10)
                    .filter(|m| supported_message(m) && sample::sample(&m.text, "ru").is_some())
                    .map(|m| (m.id, stamp(m)))
                    .collect::<Vec<_>>();
                let ids = items.iter().map(|v| v.0).collect::<Vec<_>>();
                let answer = if scene == "translation-error" {
                    Err("Нет соединения. Повторите позже.".to_owned())
                } else {
                    self.demo_translation(id, &ids, "ru", true)
                };
                flow.job.pending = Some(Batch { ticket: 0, items });
                self.tools.automatic.flow = Some(flow);
                self.automatic_result(0, answer, prefs, &Context::default())
            }
            "translation-offer" => {
                if let Some(scope) = self.conversation_scope(&self.chats[&id], prefs) {
                    let mut flow = Flow::new(scope);
                    flow.offer = Some("en");
                    flow.inspected = true;
                    self.tools.automatic.flow = Some(flow);
                }
            }
            _ => {
                self.local.translate_excluded = HashSet::from(["de".into(), "kk".into()]);
                self.open_translation_settings(id, prefs);
                let setup = &mut self.tools.automatic.settings;
                if scene == "translation-exclusions" {
                    setup.select(true)
                }
                if scene == "translation-confirm" {
                    setup.confirm = Some(true)
                }
            }
        }
    }
}
