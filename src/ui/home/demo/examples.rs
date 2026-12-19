//! A small, fixed list of offline examples. No command-line strings supplied by
//! the user or by a message are executed here.
use super::*;
type Example = (&'static str, Icon, &'static str, &'static str);
const EXAMPLES: &[Example] = &[
    (
        "deleted",
        Icon::Trash,
        "Удалённые сообщения",
        "Две реплики станут полупрозрачными",
    ),
    (
        "quick-stickers",
        Icon::Heart,
        "Стикеры",
        "Недавние стикеры и обложки наборов",
    ),
    (
        "deleted-media",
        Icon::Image,
        "Удалённые вложения",
        "Фото и голосовое сообщение",
    ),
    (
        "quick-gif-search",
        Icon::Play,
        "GIF",
        "Поиск и просмотр перед отправкой",
    ),
    (
        "deleted-album",
        Icon::Image,
        "Удалённый альбом",
        "Три снимка на своих местах",
    ),
    (
        "quick-emoji-search",
        Icon::Emoji,
        "Эмодзи",
        "Поиск на русском и английском",
    ),
    (
        "deleted-filter",
        Icon::Filter,
        "Поиск в копиях",
        "Фильтр по типу сообщения",
    ),
    (
        "quick-two-tones",
        Icon::Emoji,
        "Оттенки эмодзи",
        "Палитра для рукопожатий",
    ),
    (
        "deleted-replies",
        Icon::Reply,
        "Цепочка ответов",
        "Обычное и удалённое сообщение",
    ),
    (
        "forum-list",
        Icon::Hash,
        "Темы группы",
        "Список тем, поиск и непрочитанные",
    ),
    (
        "deleted-settings",
        Icon::Sliders,
        "Прозрачность",
        "Непрозрачность локальных копий",
    ),
    (
        "forum-quick",
        Icon::Search,
        "Поиск тем",
        "Темы разных групп в одном списке",
    ),
    (
        "edit-history",
        Icon::Pen,
        "История правок",
        "Сравнение версий одного сообщения",
    ),
    (
        "motion",
        Icon::Down,
        "Плавная прокрутка",
        "Скорость и длительность движения",
    ),
    (
        "",
        Icon::Chat,
        "Обычный чат",
        "Вернуться к началу деморежима",
    ),
];

impl Desk {
    pub(in crate::ui::home) fn demo_examples(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        standalone: bool,
    ) {
        if !self.offline() {
            self.sheet = Sheet::None;
            return;
        }
        let p = ui.painter().clone();
        let note = p.layout(
            "При смене примера изменения в вымышленных чатах сбросятся.".into(),
            normal(13.5),
            t.soft,
            r.width() - 4.,
        );
        let height = note.size().y + 14.;
        p.galley(r.left_top() + vec2(2., 0.), note, t.soft);
        let bottom = r.bottom() - 40.;
        let list_area = Rect::from_min_max(
            r.left_top() + vec2(0., height),
            pos2(r.right(), bottom - 14.),
        );
        let mut list = child(ui, "demo-examples", list_area);
        let columns = if r.width() >= 675. { 2 } else { 1 };
        ScrollArea::vertical()
            .id_salt(("example-grid", columns))
            .auto_shrink([false, false])
            .show(&mut list, |ui| {
                ui.spacing_mut().item_spacing.y = 7.;
                let gap = 10.;
                let full = (ui.available_width() - 5.).max(160.);
                let width = if columns == 2 {
                    (full - gap) * 0.5
                } else {
                    full
                };
                for items in EXAMPLES[..EXAMPLES.len() - 1].chunks(columns) {
                    let (row, _) = ui.allocate_exact_size(vec2(full, 58.), Sense::hover());
                    if !ui.is_rect_visible(row) {
                        continue;
                    }
                    for (col, &(key, glyph, label, detail)) in items.iter().enumerate() {
                        let tile = xy(
                            row.left() + (width + gap) * col as f32,
                            row.top(),
                            width,
                            row.height(),
                        );
                        let response = hit(ui, ("example", key), tile)
                            .on_hover_cursor(CursorIcon::PointingHand);
                        let p = ui.painter();
                        let hot = response.hovered() || response.has_focus();
                        p.rect_filled(tile, 12, if hot { t.hover } else { t.surface });
                        if response.has_focus() {
                            p.rect_stroke(tile, 12, Stroke::new(1.4, t.accent), StrokeKind::Inside);
                        }
                        let c = tile.left_center() + vec2(28., 0.);
                        p.rect_filled(centered(c, 36., 36.), 11, t.selected);
                        icon(p, glyph, c, 19., t.accent);
                        let x = c.x + 28.;
                        let w = tile.right() - x - 26.;
                        line(p, pos2(x, c.y - 10.), w, label, bold(14.), t.text);
                        line(p, pos2(x, c.y + 11.), w, detail, normal(12.5), t.soft);
                        icon(
                            p,
                            Icon::Next,
                            tile.right_center() - vec2(15., 0.),
                            14.,
                            if hot { t.accent } else { t.dim },
                        );
                        #[cfg(test)]
                        ui.ctx()
                            .data_mut(|s| s.insert_temp(Id::unique(("example", key)), tile));
                        if response.on_hover_text(detail).clicked() {
                            self.next_example = Some(key);
                            ui.ctx().request_repaint();
                        }
                    }
                }
            });
        let w = (r.width() - 10.) * 0.5;
        let left = xy(r.left(), bottom, w, 40.);
        let right = xy(r.right() - w, bottom, w, 40.);
        if button(ui, "start-demo", left, "Обычный чат", standalone, t).clicked() {
            self.next_example = Some("");
            ui.ctx().request_repaint();
        }
        let exit = if standalone {
            "Закрыть демо"
        } else {
            "Ко входу"
        };
        if button(ui, "leave-demo", right, exit, !standalone, t).clicked() {
            self.navigation = Navigation::Login;
        }
        #[cfg(test)]
        ui.ctx()
            .data_mut(|s| s.insert_temp(Id::unique("demo-footer"), (left, right)));
    }

    // Defer replacement until the previous frame is complete. Only a demo desk
    // can request the switch, and a live account or connection always blocks it.
    pub(in crate::ui::home) fn open_example(
        &mut self,
        ctx: &Context,
        prefs: &mut Prefs,
        can_replace: bool,
    ) {
        let Some(key) = self.next_example.take() else {
            return;
        };
        if !self.offline()
            || !can_replace
            || !matches!(self.sheet, Sheet::Examples)
            || !EXAMPLES.iter().any(|v| v.0 == key)
        {
            return;
        }
        let o = Options {
            demo: true,
            isolated: true,
            scene: if key == "deleted" {
                "deleted-live"
            } else {
                key
            }
            .into(),
            ..Default::default()
        };
        ctx.memory_mut(|m| {
            if let Some(id) = m.focused() {
                m.surrender_focus(id)
            }
        });
        let mut sample = Self::demo(&o);
        sample.accounts = std::mem::take(&mut self.accounts);
        sample.slots = self.slots;
        sample.name = std::mem::take(&mut self.name);
        *self = sample;
        self.initialized = true;
        self.virtual_width = ctx.content_rect().width();
        self.initial_scene(&o, prefs);
        ctx.request_repaint();
    }
}
