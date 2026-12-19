use super::*;
impl Desk {
    pub(super) fn simple_form(&mut self, ui: &mut Ui, r: Rect, t: Theme, sheet: Sheet) {
        let x = r.left();
        let y = r.top();
        let w = r.width();
        match sheet {
            Sheet::Alias(id) => {
                paragraph(
                    ui,
                    r.min,
                    w,
                    "Видно только вам. Оставьте поле пустым, чтобы вернуть исходное имя.",
                    t,
                );
                field(
                    ui,
                    "alias",
                    xy(x, y + 50., w, 43.),
                    &mut self.tools.query,
                    "Имя собеседника",
                    false,
                    t,
                );
                if footer(ui, r, t, "Сохранить") {
                    let name = self.tools.query.trim().chars().take(72).collect::<String>();
                    if name.is_empty() {
                        self.local.aliases.remove(&id);
                    } else {
                        self.local.aliases.insert(id, name);
                    }
                    self.list_dirty = true;
                    self.changed();
                    self.sheet = Sheet::None;
                }
            }
            Sheet::AddFilter => {
                paragraph(
                    ui,
                    r.min,
                    w,
                    "Сообщения с этой фразой скроются в выбранных типах чатов. Регистр не важен.",
                    t,
                );
                field(
                    ui,
                    "keyword",
                    xy(x, y + 60., w, 43.),
                    &mut self.tools.keyword,
                    "Слово или фраза",
                    false,
                    t,
                );
                if footer(ui, r, t, "Добавить") {
                    if self.local.add_keyword(&self.tools.keyword) {
                        self.viewport.invalidate();
                        self.changed();
                        self.sheet = Sheet::None;
                    } else {
                        self.notify("Введите новую фразу длиной до 256 байт");
                    }
                }
            }
            Sheet::NewChat => {
                paragraph(
                    ui,
                    r.min,
                    w,
                    "Укажите @имя, ссылку t.me или номер с кодом страны. При поиске номер передаётся Telegram.",
                    t,
                );
                let res = field(
                    ui,
                    "name",
                    xy(x, y + 60., w, 42.),
                    &mut self.tools.query,
                    "@username, +7… или t.me/…",
                    false,
                    t,
                );
                if footer(ui, r, t, "Открыть чат")
                    || res.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
                {
                    self.open_destination();
                }
            }

            _ => (),
        }
    }

    pub(super) fn details_form(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
        chat: ChatId,
        id: MsgId,
    ) {
        if prefs.streamer {
            paragraph(ui, r.min, r.width(), "В режиме стримера данные скрыты.", t);
            return;
        }
        let Some(m) = self.histories.get(&chat).and_then(|h| h.get(id)) else {
            return;
        };
        let mut inner = child(ui, "details", r);
        ScrollArea::vertical().show(&mut inner, |ui| {
            let when = |stamp| local_time(stamp).format("%d.%m.%Y %H:%M:%S").to_string();
            let mut rows = vec![
                ("ID сообщения", id.to_string()),
                ("ID чата", chat.to_string()),
                ("ID автора", m.sender.to_string()),
                ("Отправлено", when(m.time)),
            ];
            if let Some(time) = m.edit_time {
                rows.push(("Изменено", when(time)));
            }
            if let Some(reply) = m.reply {
                rows.push(("Ответ на", reply.to_string()));
            }
            if let Some(views) = m.views {
                rows.push(("Просмотры", views.to_string()));
            }
            if let Some(replies) = m.replies {
                rows.push(("Ответы", replies.to_string()));
            }
            if m.media.kind != MediaKind::None {
                rows.push(("Вложение", m.media.kind.label().to_owned()));
            }
            if m.media.size > 0 {
                rows.push(("Размер", m.media.size_text()));
            }
            rows.push(("Символы", m.text.chars().count().to_string()));
            if m.protected {
                rows.push(("Копирование", "Ограничено".into()));
            }
            for (name, value) in rows {
                let (row, res) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 35.), Sense::click());
                if res.hovered() {
                    ui.painter().rect_filled(row, 8, t.hover);
                }
                text(
                    ui.painter(),
                    row.left_center() + vec2(7., 0.),
                    Align2::LEFT_CENTER,
                    name,
                    normal(13.),
                    t.dim,
                );
                text(
                    ui.painter(),
                    row.right_center() - vec2(8., 0.),
                    Align2::RIGHT_CENTER,
                    &value,
                    bold(13.),
                    t.text,
                );
                if res.on_hover_text("Скопировать значение").clicked() {
                    ui.ctx().copy_text(value);
                }
            }
        });
    }
}
