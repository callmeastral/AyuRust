use super::sidebar::menu_item;
use super::*;

/// Match exact modifiers. egui's consume_key deliberately ignores extra
/// Shift/Alt keys and would otherwise send a message on Shift+Enter.
fn take_send_key(ctx: &Context, plain: bool) -> bool {
    ctx.input_mut(|input| {
        let mut send = false;
        input.events.retain(|event| {
            let egui::Event::Key {
                key: Key::Enter,
                pressed: true,
                repeat,
                modifiers,
                ..
            } = event
            else {
                return true;
            };
            let command = modifiers.command || modifiers.ctrl;
            let trigger = !modifiers.shift && !modifiers.alt && command != plain;
            send |= trigger && !repeat;
            !trigger
        });
        send
    })
}

pub(super) use crate::ui::emoji::DEFAULTS as EMOJI;

impl Desk {
    pub(super) fn attach(&mut self, files: Vec<PathBuf>) {
        if self.active.is_none_or(|id| !self.thread_writable(id)) || self.draft.edit.is_some() {
            self.notify("Выберите чат для отправки файлов");
            return;
        }
        let mut skipped = false;
        for path in files {
            if self.draft.files.len() >= 10 {
                skipped = true;
                break;
            }
            if !self
                .draft
                .files
                .iter()
                .any(|f| f.paste.is_none() && f.name == path)
            {
                self.draft.files.push(Upload::disk(path));
            }
        }
        if skipped {
            self.notify("К одному сообщению можно прикрепить до 10 файлов");
        }
        self.focus_composer = true;
        self.changed();
    }
    pub(super) fn pick(&mut self, ctx: &Context) {
        let Some(chat) = self.active else {
            return;
        };
        let tx = self.io_tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            if let Some(files) = rfd::FileDialog::new()
                .set_title("Прикрепить файлы")
                .pick_files()
            {
                let _ = tx.send(LocalEvent::Attach(chat, files));
                ctx.request_repaint();
            }
        });
    }
    pub(super) fn composer_height(&self, ui: &Ui, r: Rect, prefs: &Prefs) -> f32 {
        let mut h = 72.;
        if self.draft.web_choice.is_some() && self.can_preview(prefs) {
            h += 39.;
        }
        if self.editor.show(&self.draft, prefs) {
            h += 40.;
        }
        if self.draft.edit.is_some() || self.draft.reply.is_some() {
            h += 49.;
        }
        if !self.draft.files.is_empty() {
            h += 47.;
        }
        if !self.draft.text.is_empty() {
            // Match the actual input width, including optional actions. A wider
            // estimate hid the last line when a draft had an effect or was silent.
            let margin = (r.width() * 0.026).clamp(11., 27.);
            let mut w = (r.width() - margin * 2.).min(1190.) - 64. - 16. - 15.;
            if prefs.show_attach && self.draft.edit.is_none() {
                w -= 35.;
            }
            if prefs.show_emojis {
                w -= 36.;
            }
            if prefs.buttons.inline && !prefs.streamer && self.has_inline_query() {
                w -= 36.;
            }
            if self.draft.effect.is_some() {
                w -= 36.;
            }
            if self.draft.silent || prefs.silent {
                w -= 22.;
            }
            let w = w.max(32.);
            let letters = fonts::Letters::message(prefs);
            let g = if self.draft.entities.is_empty()
                && prefs.lettering == Default::default()
                && !crate::ui::emoji::runs::may_have_emoji(&self.draft.text)
                || prefs.streamer
            {
                ui.painter().layout(
                    self.draft.text.clone(),
                    letters.regular(),
                    Color32::WHITE,
                    w,
                )
            } else {
                editor::layout(
                    ui,
                    &self.draft.text,
                    &self.draft.entities,
                    letters,
                    w,
                    Theme::new(prefs),
                )
            };
            let height = g.size().y;
            // The base input area is 72 - 16 - 2 - 9 = 45 points tall.
            // Fit an integral number of rows at the bottom of a long draft.
            let extra = if height > 125. {
                g.rows
                    .iter()
                    .rev()
                    .map(|row| height - row.rect().top())
                    .take_while(|&y| y <= 149.5)
                    .last()
                    .unwrap_or(149.)
                    .ceil()
                    - 45.
            } else {
                height - 21.
            };
            h += extra.clamp(0., 104.);
        }
        h
    }

    pub(super) fn composer(&mut self, ui: &mut Ui, r: Rect, c: &Chat, t: Theme, prefs: &Prefs) {
        let p = ui.painter().clone();
        let margin = (r.width() * 0.026).clamp(11., 27.);
        let w = (r.width() - margin * 2.).min(1190.);
        let full = centered(r.center() - vec2(0., 4.), w, r.height() - 16.);
        let send_r = centered(full.right_bottom() - vec2(26., 27.), 50., 50.);
        let box_r = Rect::from_min_max(full.min, full.max - vec2(64., 0.));
        soft_rect(&p, box_r, 20, t.panel, t.border);
        let mut y = box_r.top() + 2.;
        let id = ui.scope_id().with((
            "editor",
            c.id,
            self.threads.current.as_ref().map(|topic| topic.top),
            self.draft.edit,
        ));
        self.editor.bind(&self.draft, ui.ctx(), id);
        let mut keep = false;
        if self.editor.show(&self.draft, prefs) {
            keep = self.style_row(
                ui,
                xy(box_r.left() + 11., y + 1., box_r.width() - 22., 37.),
                t,
                prefs,
            );
            y += 40.;
        }
        if self.draft.web_choice.is_some() && self.can_preview(prefs) {
            self.chosen_link_row(
                ui,
                xy(box_r.left() + 10., y + 5., box_r.width() - 20., 34.),
                t,
                prefs,
            );
            y += 39.;
        }
        if let Some(id) = self.draft.edit.or(self.draft.reply) {
            let strip = xy(box_r.left() + 10., y + 5., box_r.width() - 20., 43.);
            let editing = self.draft.edit.is_some();
            let source = replies::Resolver {
                histories: &self.histories,
                chats: &self.chats,
                chat: c,
                local: &self.local,
                prefs,
                now: chrono::Utc::now().timestamp(),
            }
            .here(id, self.draft.quote.as_deref());
            let caption_edit = self.draft.caption_target.is_some();
            let hint = if caption_edit {
                if self.draft.caption_above {
                    "Подпись над медиа"
                } else {
                    "Подпись под медиа"
                }
                .into()
            } else if editing {
                "Редактирование".into()
            } else if source.target.is_none() {
                "Ответ".into()
            } else if self.draft.quote.is_some() {
                format!("Цитата · {}", source.title)
            } else {
                format!("Ответ · {}", source.title)
            };
            let at = strip.left_center() + vec2(16., 0.);
            icon(
                &p,
                if editing { Icon::Pen } else { Icon::Reply },
                at,
                19.,
                t.accent,
            );
            line(
                &p,
                at + vec2(22., -9.),
                strip.width() - if caption_edit { 116. } else { 88. },
                hint,
                bold(12.),
                t.accent,
            );
            line(
                &p,
                at + vec2(22., 9.),
                strip.width() - if caption_edit { 116. } else { 88. },
                source.body,
                normal(12.5),
                t.soft,
            );
            if caption_edit
                && icon_button(
                    ui,
                    "switch-caption-position",
                    strip.right_center() - vec2(50., 0.),
                    if self.draft.caption_above {
                        Icon::Down
                    } else {
                        Icon::Up
                    },
                    if self.draft.caption_above {
                        "Перенести подпись вниз"
                    } else {
                        "Перенести подпись вверх"
                    },
                    t,
                )
                .clicked()
            {
                self.draft.caption_above = !self.draft.caption_above;
                self.changed();
            }
            if icon_button(
                ui,
                "cancel-edit",
                strip.right_center() - vec2(15., 0.),
                Icon::Close,
                "Отменить",
                t,
            )
            .clicked()
            {
                if editing {
                    self.draft = Draft::default();
                    self.editor = Default::default();
                    self.changed();
                }
                self.draft.edit = None;
                self.draft.unreply();
            }
            y += 49.;
        }
        if !self.draft.files.is_empty() {
            let row = xy(box_r.left() + 12., y + 6., box_r.width() - 24., 40.);
            let at = row.left_center() + vec2(14., 0.);
            let file = &self.draft.files[0];
            if let Some(preview) = self
                .previews
                .get(file, ui.ctx(), &self.io_tx, prefs.streamer)
            {
                pictures::picture(&p, centered(at, 34., 34.), &preview, 7, true);
            } else {
                icon(&p, Icon::File, at, 20., t.accent);
            }
            if hit(
                ui,
                "attachments",
                xy(row.left(), row.top(), row.width() - 39., 20.),
            )
            .on_hover_text("Просмотреть и изменить вложения")
            .clicked()
            {
                self.sheet = Sheet::Attachments;
            }
            let title = if self.draft.files.len() == 1 {
                file.label()
            } else {
                format!("Файлы · {}", self.draft.files.len())
            };
            line(
                &p,
                at + vec2(22., -9.),
                row.width() - 90.,
                if prefs.streamer {
                    "Вложение".into()
                } else {
                    title
                },
                bold(13.),
                t.text,
            );
            let toggle = xy(at.x + 20., at.y + 1., (row.width() - 97.).min(240.), 18.);
            line(
                &p,
                toggle.left_center(),
                toggle.width(),
                if self.draft.spoiler && !self.draft.send_media() {
                    "Проверьте спойлер"
                } else if self.draft.spoiler {
                    "Под спойлером"
                } else if self.draft.photos() {
                    "Фото сжимаются"
                } else if self.draft.send_media() && self.draft.files.len() > 1 {
                    "Медиаальбом"
                } else if self.draft.send_media() {
                    "Видео · исходное качество"
                } else {
                    "Как файл · без сжатия"
                },
                normal(12.),
                t.accent,
            );
            if self.draft.can_group_media()
                && hit(ui, "as-file", toggle)
                    .on_hover_text("Изменить способ отправки")
                    .clicked()
            {
                self.draft.as_files = !self.draft.as_files;
                self.changed();
            }
            if icon_button(
                ui,
                "clear-attachments",
                row.right_center() - vec2(15., 0.),
                Icon::Close,
                "Убрать вложения",
                t,
            )
            .clicked()
            {
                self.draft.files.clear();
                self.draft.as_files = false;
                self.draft.caption_above = false;
                self.draft.spoiler = false;
                self.changed();
            }
            y += 47.;
        }
        let cy = box_r.bottom() - 27.;
        let mut left = box_r.left() + 16.;
        if prefs.show_attach && self.draft.edit.is_none() {
            let attach = icon_button(
                ui,
                "attach",
                pos2(left + 10., cy),
                Icon::Paperclip,
                if prefs.buttons.attach_popup {
                    "Вложения"
                } else {
                    "Выбрать файлы · ПКМ для меню"
                },
                t,
            );
            let menu = |ui: &mut Ui| {
                if menu_item(ui, Icon::File, "Фотографии и файлы", false) {
                    self.pick(ui.ctx());
                }
                if !prefs.streamer
                    && !c.denies(Limit::Round)
                    && menu_item(ui, Icon::VideoNote, "Видеосообщение", false)
                {
                    self.open_round(c.id, prefs);
                }
                if !prefs.streamer && menu_item(ui, Icon::Search, "Поиск через бота", false)
                {
                    self.open_inline(c.id, prefs);
                }
                if menu_item(ui, Icon::Filter, "Создать опрос", false) {
                    self.new_poll(c.id);
                }
            };
            if prefs.buttons.attach_popup {
                Popup::menu(&attach).show(menu);
            } else {
                let clicked = attach.clicked();
                attach.context_menu(menu);
                if clicked {
                    self.pick(ui.ctx());
                }
            }
            left += 35.;
        }
        if c.kind == Kind::Bot
            && prefs.buttons.commands
            && prefs.suggest
            && !prefs.streamer
            && self.draft.empty()
            && self.draft.edit.is_none()
        {
            if icon_button(
                ui,
                "bot-commands",
                pos2(left + 10., cy),
                Icon::CodeText,
                "Команды бота",
                t,
            )
            .clicked()
            {
                self.editor.insert_emoji(&mut self.draft, ui.ctx(), "/");
                self.focus_composer = true;
                self.typed(c.id, ui.ctx());
                self.draft_input(ui.ctx(), prefs);
            }
            left += 35.;
        }
        let mut right = box_r.right() - 15.;
        if prefs.buttons.inline && !prefs.streamer && self.has_inline_query() {
            if icon_button(
                ui,
                "inline-search",
                pos2(right - 11., cy),
                Icon::Search,
                &prefs
                    .hotkeys
                    .tip(Hotkey::Inline, "Поиск через бота · Ctrl+Пробел"),
                t,
            )
            .clicked()
            {
                self.open_inline(c.id, prefs);
            }
            right -= 36.;
        }
        if prefs.show_emojis {
            self.picker_button(ui, pos2(right - 11., cy), t, prefs);
            right -= 36.;
        }
        if let Some(effect) = self.draft.effect {
            let area = centered(pos2(right - 11., cy), 32., 32.);
            let a = hit(ui, "draft-effect", area);
            p.circle_filled(
                area.center(),
                15.,
                if a.hovered() { t.hover } else { t.selected },
            );
            self.images
                .effect_icon(&p, area.shrink(5.), effect, t.accent, prefs);
            if a.clicked() {
                self.open_effects(c.id, prefs);
            }
            if a.secondary_clicked() {
                self.apply_effect(None, ui.ctx(), prefs);
            }
            a.on_hover_text("Изменить эффект · ПКМ для удаления");
            right -= 36.;
        }
        if self.draft.silent || prefs.silent {
            icon(&p, Icon::Mute, pos2(right - 9., cy), 17., t.dim);
            right -= 22.;
        }
        let entry = xy(left, y + 4., right - left, box_r.bottom() - y - 9.);
        let has_focus = ui.memory(|m| m.has_focus(id));
        let pasted = has_focus && !self.sheet.open() && self.paste_image(ui.ctx());
        let accepted =
            has_focus && !pasted && !self.sheet.open() && self.hint_keys(ui.ctx(), c, prefs);
        let should_send = has_focus
            && !pasted
            && !accepted
            && !self.sheet.open()
            && take_send_key(ui.ctx(), prefs.send_enter);
        if has_focus && crate::settings::shortcuts::fixed(ui.ctx(), Modifiers::COMMAND, Key::O) {
            self.pick(ui.ctx());
        }
        let multiline = entry.height() > 54.;
        let mut input = child(ui, "editor-clip", entry);
        let mut changed = false;
        let mut focus = self.focus_composer;
        if (focus || keep) && !self.sheet.open() {
            ui.memory_mut(|m| m.request_focus(id));
        }
        let return_key = KeyboardShortcut::new(
            if prefs.send_enter {
                Modifiers::SHIFT
            } else {
                Modifiers::NONE
            },
            Key::Enter,
        );
        ScrollArea::vertical()
            .id_salt(("compose-scroll", c.id))
            .max_height(entry.height())
            .show(&mut input, |ui| {
                let hint = if !self.draft.files.is_empty() || self.draft.caption_target.is_some() {
                    "Добавить подпись…"
                } else if c.denies(Limit::Plain) {
                    "Отправка текста запрещена"
                } else {
                    "Написать сообщение…"
                };
                let spans = self.draft.entities.clone();
                let plain = spans.is_empty()
                    && prefs.lettering == Default::default()
                    && !crate::ui::emoji::runs::may_have_emoji(&self.draft.text);
                let mut inline = vec![];
                let mut layouter = |ui: &Ui, buf: &dyn TextBuffer, width: f32| {
                    editor::compose_layout(
                        ui,
                        buf.as_str(),
                        &spans,
                        fonts::Letters::message(prefs),
                        width,
                        t,
                        Some(&mut inline),
                    )
                };
                let edit = TextEdit::multiline(&mut self.draft)
                    .id(id)
                    .font(fonts::Letters::message(prefs).regular())
                    .char_limit(8192)
                    .desired_rows(1)
                    .desired_width(entry.width())
                    .frame(Frame::NONE)
                    .margin(0.)
                    .align(if multiline {
                        Align2::LEFT_TOP
                    } else {
                        Align2::LEFT_CENTER
                    })
                    .return_key(return_key)
                    .hint_text(
                        RichText::new(hint)
                            .font(fonts::Letters::message(prefs).regular())
                            .color(t.dim),
                    );
                let edit = if prefs.streamer {
                    edit.password(true)
                } else if plain {
                    edit
                } else {
                    edit.layouter(&mut layouter)
                };
                let out = ui
                    .allocate_ui_with_layout(
                        entry.size(),
                        egui::Layout::centered_and_justified(ui.layout().main_dir()),
                        |ui| edit.show(ui),
                    )
                    .inner;
                self.editor.keep_visible(ui, entry, &out);
                let resp = out.response;
                if !inline.is_empty() {
                    let p = ui.painter().with_clip_rect(out.text_clip_rect);
                    self.images.paint_inline(
                        &p,
                        out.galley_pos,
                        &out.galley,
                        &inline,
                        prefs,
                        t.text,
                    );
                }
                changed = resp.changed();
                if focus {
                    resp.request_focus();
                    focus = false;
                }
            });
        self.editor.finish(
            &self.draft,
            ui.ctx(),
            id,
            changed,
            keep || self.emoji_open
                || matches!(
                    self.sheet,
                    Sheet::DraftLink | Sheet::Stickers | Sheet::WebChoice
                ),
        );
        self.focus_composer = focus;
        if changed {
            self.draft.check_preview();
            if self.draft.text.is_empty() {
                self.draft.no_preview = false;
            }
            self.typed(c.id, ui.ctx());
            self.draft_input(ui.ctx(), prefs);
        }
        self.hint_menu(ui, box_r, id, c, t, prefs);
        self.sticker_hint_row(ui, box_r, id, c, t, prefs);
        let send = hit(ui, "send", send_r);
        let vacant = self.draft.empty();
        let delay = if self.draft.edit.is_none() && self.draft.scheduled.is_none() {
            self.send_delay(c.id)
        } else {
            0
        };
        let denied = Limit::for_draft(&self.draft).any(|kind| c.denies(kind));
        let fill = if delay > 0 || denied {
            t.surface
        } else if send.hovered() && !vacant {
            mix(t.action, Color32::WHITE, 0.15)
        } else if vacant {
            t.surface
        } else {
            t.action
        };
        p.circle_filled(send_r.center(), 25., fill);
        let record = prefs.buttons.microphone
            && vacant
            && self.draft.edit.is_none()
            && !c.denies(Limit::Voice);
        if delay > 0 {
            ui.ctx().request_repaint_after(Duration::from_secs(1));
            text(
                &p,
                send_r.center(),
                Align2::CENTER_CENTER,
                posting::remaining(delay),
                bold(if delay >= 600 { 12. } else { 14. }),
                t.accent,
            );
        } else {
            icon(
                &p,
                if record {
                    Icon::Mic
                } else if self.draft.edit.is_some() {
                    Icon::Check
                } else {
                    Icon::Send
                },
                send_r.center() + vec2(0.6, 0.),
                23.,
                if vacant || denied {
                    t.dim
                } else {
                    Color32::WHITE
                },
            );
        }
        if delay > 0 && send.clicked() {
            self.notify(format!(
                "Медленный режим · осталось {}",
                posting::remaining(delay)
            ));
        } else if record && send.clicked() {
            self.record(ui.ctx(), c.id);
        } else if !vacant && (send.clicked() || should_send) {
            self.send(prefs);
        }
        send.on_hover_text(if delay > 0 {
            "Медленный режим · ПКМ для отложенной отправки"
        } else if record {
            if !prefs.streamer && !c.denies(Limit::Round) {
                "Голосовое сообщение · ПКМ для видеосообщения"
            } else {
                "Записать голосовое сообщение"
            }
        } else if vacant {
            "Введите текст · ПКМ для отложенных сообщений"
        } else {
            "Отправить · ПКМ для дополнительных действий"
        })
        .context_menu(|ui| {
            if !prefs.streamer
                && self.draft.edit.is_none()
                && !c.denies(Limit::Round)
                && menu_item(ui, Icon::VideoNote, "Видеосообщение", false)
            {
                self.open_round(c.id, prefs);
            }
            if !vacant && self.draft.edit.is_none() {
                if !prefs.streamer
                    && c.allows_effects(self.me)
                    && self.threads.current.is_none()
                    && menu_item(
                        ui,
                        Icon::Star,
                        if self.draft.effect.is_some() {
                            "Изменить эффект"
                        } else {
                            "Добавить эффект"
                        },
                        false,
                    )
                {
                    self.open_effects(c.id, prefs);
                }
                if menu_item(ui, Icon::Mute, "Отправить без звука", false) {
                    self.draft.silent = true;
                    self.send(prefs);
                }
                if menu_item(ui, Icon::Calendar, "Отправить позже", false) {
                    self.schedule_dialog();
                }
            }
            if !vacant
                && self.can_preview(prefs)
                && !self.draft.web_links().is_empty()
                && menu_item(ui, Icon::Sliders, "Настроить превью ссылки", false)
            {
                self.open_link_options(prefs);
            }
            if !vacant
                && prefs.link_preview
                && self.draft.files.is_empty()
                && menu_item(
                    ui,
                    Icon::Link,
                    if self.draft.no_preview {
                        "Вернуть превью ссылки"
                    } else {
                        "Без превью ссылки"
                    },
                    false,
                )
            {
                self.draft.no_preview = !self.draft.no_preview;
                self.draft.web_choice = None;
                self.changed();
                self.draft_input(ui.ctx(), prefs);
            }
            if menu_item(ui, Icon::Clock, "Отложенные сообщения", false) {
                self.open_side(Side::Scheduled);
            }
        });
    }
}
