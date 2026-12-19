//! Topic icons are requested only from the dedicated Telegram set.
//! The offline demo has its own Unicode samples and never resolves documents.
use super::*;
use crate::telegram::EmojiDoc;

const SAMPLE: i64 = -8_300_000;
const SAMPLES: &[&str] = &[
    "🖼️", "🎨", "📢", "💬", "💡", "📚", "📝", "📌", "🔥", "⭐️", "🎯", "🚀", "🛠️", "🎉", "📷", "🎬",
    "🎵", "🎮", "🍎", "☕️", "🏠", "🌍", "✈️", "⛷️", "⚽️", "🎁", "🖥️", "📈", "🎓", "👥", "📅", "🎤",
    "🏆", "🌈", "🧩", "🤝", "💎", "🎟️", "🗂️", "❤️", "🌱", "🏕️", "🎭", "🧠", "✍️", "🐾", "🧳", "🔔",
];
pub(super) fn sample_for(top: MsgId) -> Option<i64> {
    match top {
        84 => Some(SAMPLE),
        41 => Some(SAMPLE + 1),
        23 => Some(SAMPLE + 2),
        _ => None,
    }
}
pub(in crate::ui::home) fn sample_icons() -> Vec<EmojiDoc> {
    SAMPLES
        .iter()
        .enumerate()
        .map(|(at, face)| EmojiDoc {
            id: SAMPLE + at as i64,
            alt: face.to_string(),
            inline_animation: false,
            monochrome: false,
            free: true,
            sample: None,
        })
        .collect()
}

#[derive(Default)]
pub(super) struct Icons {
    pub(super) items: Vec<EmojiDoc>,
    request: Option<Ticket>,
    error: bool,
}

impl Icons {
    pub(super) fn permits(&self, action: &TopicAction) -> bool {
        let next = match action {
            TopicAction::Create { emoji, .. } => emoji,
            TopicAction::Edit {
                previous, emoji, ..
            } if previous != emoji => emoji,
            _ => return true,
        };
        next.is_none_or(|id| id != 0 && self.items.iter().any(|item| item.id == id))
    }
}

pub(in crate::ui::home) struct Badge<'a> {
    pub(super) emoji: Option<i64>,
    pub(super) color: u32,
    pub(super) label: &'a str,
    pub(super) general: bool,
}

impl<'a> From<&'a Topic> for Badge<'a> {
    fn from(topic: &'a Topic) -> Self {
        Self {
            emoji: topic.emoji,
            color: topic.color,
            label: &topic.title,
            general: topic.id == 1,
        }
    }
}

impl<'a> From<&'a threads::Visible> for Badge<'a> {
    fn from(current: &'a threads::Visible) -> Self {
        Self {
            emoji: current.emoji,
            color: current.color,
            label: &current.title,
            general: current.top == 1,
        }
    }
}
impl Badge<'_> {
    pub(in crate::ui::home) fn paint(
        &self,
        images: &mut Pictures,
        p: &Painter,
        center: Pos2,
        t: Theme,
        prefs: &Prefs,
        demo: bool,
    ) {
        if prefs.streamer {
            icon(p, Icon::Hash, center, 23., t.soft);
            return;
        }
        let raw = if self.color == 0 {
            t.accent
        } else {
            rgb(self.color)
        };
        let color = if t.dark { raw } else { mix(raw, t.text, 0.27) };
        if let Some(id) = self.emoji.filter(|&id| id != 0) {
            if demo
                && let Some(i) = id.checked_sub(SAMPLE).and_then(|n| usize::try_from(n).ok())
                && let Some(face) = SAMPLES.get(i)
            {
                text(
                    p,
                    center,
                    Align2::CENTER_CENTER,
                    *face,
                    emoji_font(24.),
                    t.text,
                );
                return;
            }
            if images.draw_emoji(p, centered(center, 32., 32.), id, color, prefs) {
                return;
            }
            if let Some(alt) = images
                .emoji_alt(id)
                .filter(|v| crate::ui::emoji::find(v).is_some())
            {
                text(
                    p,
                    center,
                    Align2::CENTER_CENTER,
                    alt,
                    emoji_font(24.),
                    t.text,
                );
                return;
            }
        }
        if self.general {
            icon(p, Icon::Hash, center, 23., t.soft);
            return;
        }
        p.circle_filled(center, 14., raw);
        p.add(Shape::convex_polygon(
            vec![
                center + vec2(-10., 5.),
                center + vec2(-12., 15.),
                center + vec2(-1., 11.),
            ],
            raw,
            Stroke::NONE,
        ));
        let letter = self
            .label
            .trim_start()
            .chars()
            .next()
            .unwrap_or('#')
            .to_uppercase()
            .to_string();
        text(
            p,
            center,
            Align2::CENTER_CENTER,
            letter,
            bold(15.),
            rgb(0x172939),
        );
    }
}

impl Desk {
    pub(super) fn choose_topic_icon(&mut self, prefs: &Prefs) {
        let Sheet::TopicEditor(chat) = self.sheet else {
            return;
        };
        if self.obscured || !self.topic_admin(chat, prefs) || self.forum.saving.is_some() {
            return;
        }
        let Some(form) = self.forum.form.as_mut().filter(|f| {
            f.chat == chat && f.confirm.is_none() && f.topic.as_ref().is_none_or(|v| v.id > 1)
        }) else {
            return;
        };
        form.choosing = true;
        form.error.clear();
        if self.forum.icons.items.is_empty() && self.forum.icons.request.is_none() {
            self.forum.icons.error = false;
            self.forum.icons.request = Some(self.request(Request::TopicIcons));
        }
    }
    pub(in crate::ui::home) fn icons_ready(
        &mut self,
        ticket: Ticket,
        result: Result<Reply, String>,
        prefs: &Prefs,
    ) {
        if self.forum.icons.request != Some(ticket) {
            return;
        }
        self.forum.icons.request = None;
        let Sheet::TopicEditor(chat) = self.sheet else {
            return;
        };
        if self.obscured
            || !self.topic_admin(chat, prefs)
            || !self
                .forum
                .form
                .as_ref()
                .is_some_and(|f| f.chat == chat && f.choosing)
        {
            return;
        }
        let mut seen = HashSet::new();
        if let Ok(Reply::CustomEmoji(items)) = result {
            self.forum.icons.items = items
                .into_iter()
                .filter(|d| {
                    d.id != 0 && !d.alt.is_empty() && d.alt.len() <= 96 && seen.insert(d.id)
                })
                .take(256)
                .collect();
            if !self.offline() {
                self.images.install_topic_icons(&self.forum.icons.items);
            }
        }
        self.forum.icons.error = self.forum.icons.items.is_empty();
    }
    pub(in crate::ui::home) fn finish_topic_icons(&mut self, prefs: &Prefs) {
        if (prefs.streamer
            || self.obscured
            || !matches!(self.sheet, Sheet::TopicEditor(_))
            || self.forum.form.as_ref().is_none_or(|f| !f.choosing))
            && let Some(ticket) = self.forum.icons.request.take()
        {
            self.cancel_read(ticket);
        }
    }
    pub(in crate::ui::home) fn back_from_icons(&mut self) -> bool {
        matches!(self.sheet, Sheet::TopicEditor(_))
            && self
                .forum
                .form
                .as_mut()
                .is_some_and(|f| std::mem::take(&mut f.choosing))
    }
}

impl Desk {
    pub(super) fn topic_icon_grid(&mut self, ui: &mut Ui, r: Rect, t: Theme, prefs: &Prefs) {
        let demo = self.offline();
        let Some(f) = self.forum.form.as_mut() else {
            return;
        };
        let icons = &self.forum.icons;
        let back = xy(r.left(), r.bottom() - 42., r.width(), 42.);
        if button(ui, "back-from-icons", back, "Назад", false, t).clicked() {
            f.choosing = false;
            return;
        }
        let reset = xy(r.left(), r.top(), r.width(), 52.);
        let a = hit(ui, "topic-icon-clear", reset);
        let p = ui.painter();
        p.rect_filled(
            reset,
            11,
            if f.emoji.is_none() {
                t.selected
            } else if a.hovered() {
                t.hover
            } else {
                t.surface
            },
        );
        Badge {
            emoji: None,
            color: f.color,
            label: &f.name,
            general: false,
        }
        .paint(
            &mut self.images,
            p,
            reset.left_center() + vec2(27., 0.),
            t,
            prefs,
            demo,
        );
        line(
            p,
            reset.left_center() + vec2(55., 0.),
            r.width() - 100.,
            "Буква на цветном фоне",
            normal(14.),
            t.text,
        );
        if f.emoji.is_none() {
            icon(
                p,
                Icon::Check,
                reset.right_center() - vec2(23., 0.),
                19.,
                t.accent,
            );
        }
        if a.clicked() {
            f.emoji = None;
            f.choosing = false;
            return;
        }
        let sub = if demo {
            "Примеры значков"
        } else {
            "Стандартные значки Telegram"
        };
        line(
            p,
            r.min + vec2(3., 73.),
            r.width() - 6.,
            sub,
            bold(14.),
            t.soft,
        );
        let view = Rect::from_min_max(r.min + vec2(0., 92.), back.right_top() - vec2(0., 12.));
        if icons.items.is_empty() {
            let message = if icons.error {
                "Не удалось загрузить значки"
            } else {
                "Загружаем значки…"
            };
            center_text(
                p,
                view.center() - vec2(0., 21.),
                view.width(),
                message,
                normal(14.),
                t.soft,
            );
            if icons.error
                && button(
                    ui,
                    "retry-topic-icons",
                    centered(view.center() + vec2(0., 24.), 164., 38.),
                    "Повторить",
                    true,
                    t,
                )
                .clicked()
            {
                self.choose_topic_icon(prefs);
            }
            return;
        }
        let grid = child(ui, "topic-symbols", view);
        let p = grid.painter();
        let cols = (((view.width() - 11.) / 46.) as usize).clamp(4, 10);
        let side = (view.width() - 11.) / cols as f32;
        f.scroll.resize(
            (icons.items.len().div_ceil(cols) as f32 * side) as f64,
            view.height() as f64,
        );
        scroll_input(&grid, view, &mut f.scroll, prefs.motion(), true);
        let y = f.scroll.offset() as f32;
        let from = (y / side) as usize * cols;
        let count = ((view.height() / side).ceil() as usize + 1) * cols;
        for (i, item) in icons.items.iter().enumerate().skip(from).take(count) {
            let tile = xy(
                view.left() + side * (i % cols) as f32,
                view.top() + side * (i / cols) as f32 - y,
                side,
                side,
            )
            .shrink(2.);
            if !tile.intersects(view) {
                continue;
            }
            let a = hit(&grid, ("topic-icon", item.id), tile);
            let selected = f.emoji == Some(item.id);
            if a.hovered() || selected {
                p.rect_filled(tile, 10, if selected { t.selected } else { t.hover });
            }
            let ready = !demo
                && self.images.paint_emoji(
                    p,
                    centered(tile.center(), 32., 32.),
                    item.id,
                    t.accent,
                    prefs.auto_photos,
                );
            if !ready {
                text(
                    p,
                    tile.center(),
                    Align2::CENTER_CENTER,
                    &item.alt,
                    emoji_font(24.),
                    t.text,
                );
            }
            if selected {
                p.rect_stroke(tile, 10, Stroke::new(1.6, t.accent), StrokeKind::Inside);
            }
            if a.clicked() {
                f.emoji = Some(item.id);
                f.choosing = false;
                return;
            }
        }
        scrollbar(&grid, "topic-icon-scroll", view, &mut f.scroll, t);
    }
}
