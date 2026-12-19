//! The composer popup shares the document cache and permissions of the full
//! catalogue. Search text and category selections stay separate from the draft.
use super::*;
use crate::ui::emoji;
mod dock;
mod faces;
mod hover;
mod keyboard;
mod media;
mod pack_bar;
mod palette;
mod review;

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    #[default]
    Emoji,
    Stickers,
    Gifs,
}
#[derive(Default)]
pub(in crate::ui::home) struct Picker {
    tab: Tab,
    review: Option<crate::telegram::GifKey>,
    dock: bool,
    can_dock: bool,
    keys: keyboard::Keys,
    hover: hover::Hover,
    search: String,
    delay: search::Delay,
    section: usize,
    tones: Option<usize>,
    before_tones: Scroll,
    visible: Vec<usize>,
    scroll: Scroll,
    gif_bar: Scroll,
    target: Option<(ChatId, Option<MsgId>)>,
}
impl Picker {
    pub(in crate::ui::home) fn shows_gallery(&self) -> bool {
        self.tab != Tab::Emoji
    }
    pub(in crate::ui::home) fn dismiss(&mut self) {
        self.delay.clear();
        self.review = None;
        if self.target.take().is_some() {
            if self.hover.automatic() {
                self.hover.pin();
            }
            self.keys = keyboard::Keys::default();
            self.dock = false;
            self.search.clear();
            self.visible.clear();
            self.tones = None;
            self.scroll.jump(0.);
        }
    }
    fn switch(&mut self, d: &mut Desk, tab: Tab) {
        self.delay.clear();
        self.review = None;
        self.tab = tab;
        self.keys = keyboard::Keys::default();
        self.search.clear();
        self.tones = None;
        self.visible.clear();
        self.scroll.jump(0.);
        match tab {
            Tab::Emoji => {
                d.close_shelf();
                self.filter(d)
            }
            Tab::Stickers => {
                d.load_shelf(Shelf::Recent);
                d.warm_sticker_bar();
            }
            Tab::Gifs => d.load_shelf(Shelf::SavedGifs),
        }
    }
    fn geometry(owner: Rect, screen: Rect) -> Rect {
        let width = (screen.width() - 16.).clamp(260., 388.);
        let edge = (owner.top() - 9.).min(screen.bottom() - 8.);
        let height = (edge - screen.top() - 8.)
            .clamp(226., 466.)
            .min(screen.height() - 16.);
        let left = (owner.right() + 18. - width)
            .max(screen.left() + 8.)
            .min(screen.right() - width - 8.);
        xy(left, (edge - height).max(screen.top() + 8.), width, height)
    }
    fn header(&mut self, d: &mut Desk, ui: &mut Ui, r: Rect, t: Theme, prefs: &Prefs) -> bool {
        let p = ui.painter().clone();
        let tools = if self.can_dock { 125. } else { 88. };
        let row = xy(r.left() + 9., r.top() + 3., r.width() - tools, 44.);
        let cy = row.center().y;
        let buttons = [
            (Tab::Emoji, "Эмодзи", 0.35),
            (Tab::Stickers, "Стикеры", 0.39),
            (Tab::Gifs, "GIF", 0.26),
        ];
        let mut x = row.left();
        for (i, (tab, label, portion)) in buttons.into_iter().enumerate() {
            let slot = xy(x, row.top(), row.width() * portion, row.height());
            let active = tab == self.tab;
            let disabled = prefs.streamer && tab != Tab::Emoji;
            let a = hit(ui, ("quick-tab", i), slot);
            if active {
                p.rect_filled(
                    xy(
                        slot.left() + 10.,
                        slot.bottom() - 3.,
                        slot.width() - 20.,
                        3.,
                    ),
                    2,
                    t.accent,
                );
            } else if a.hovered() && !disabled {
                p.rect_filled(slot.shrink2(vec2(2., 6.)), 9, t.surface);
            }
            text(
                &p,
                slot.center(),
                Align2::CENTER_CENTER,
                label,
                bold(14.),
                if disabled {
                    t.dim
                } else if active {
                    t.accent
                } else {
                    t.soft
                },
            );
            if disabled {
                a.on_hover_text("Недоступно в режиме стримера");
            } else {
                if a.clicked() && !active {
                    self.switch(d, tab);
                }
                let tip = match tab {
                    Tab::Emoji => prefs.hotkeys.tip(Hotkey::QuickEmoji, "Эмодзи · Ctrl+E"),
                    Tab::Stickers => prefs.hotkeys.tip(Hotkey::QuickSticker, "Стикеры · Ctrl+S"),
                    Tab::Gifs => prefs.hotkeys.tip(Hotkey::QuickGif, "GIF · Ctrl+Shift+G"),
                };
                a.on_hover_text(tip.as_ref());
            }
            x += slot.width();
        }
        if self.column_toggle(ui, r, cy, t) {
            return false;
        }
        if !prefs.streamer
            && icon_button(
                ui,
                "quick-expand",
                pos2(r.right() - 61., cy),
                Icon::FullView,
                if self.tab == Tab::Emoji {
                    "Наборы эмодзи"
                } else {
                    "Развернуть каталог"
                },
                t,
            )
            .clicked()
        {
            if self.tab == Tab::Emoji {
                d.open_shelf(Shelf::Emoji)
            } else {
                if !d.stickers.query_matches(&self.search) {
                    d.stickers.query.clone_from(&self.search);
                }
                self.delay.clear();
                d.emoji_open = false;
                d.sheet = Sheet::Stickers;
            }
            return false;
        }
        if icon_button(
            ui,
            "quick-close",
            pos2(r.right() - 24., cy),
            Icon::Close,
            "Закрыть · Esc",
            t,
        )
        .clicked()
        {
            d.emoji_open = false;
            d.focus_composer = true;
            return false;
        }
        p.hline(r.x_range(), row.bottom(), Stroke::new(1., t.border));
        true
    }
    fn query(&mut self, d: &mut Desk, ui: &mut Ui, r: Rect, t: Theme, prefs: &Prefs) {
        let hint = match self.tab {
            Tab::Emoji => "Найти эмодзи",
            Tab::Stickers => "Найти стикеры",
            Tab::Gifs => "Найти GIF",
        };
        let face = self.tab == Tab::Emoji;
        let current = face
            || d.stickers.query_matches(&self.search)
                && (!d.stickers.data.items.is_empty() || !d.stickers.data.packs.is_empty());
        self.keys.read(ui.ctx(), face, current);
        let has = !self.search.is_empty();
        let extra = if face { 0. } else { 37. } + if has { 36. } else { 0. };
        let input = field(
            ui,
            ("quick-search", self.tab as u8),
            xy(r.left(), r.top(), r.width() - extra, r.height()),
            &mut self.search,
            hint,
            false,
            t,
        );
        self.keys.bind(&input);
        if input.has_focus() || input.clicked() {
            self.hover.pin();
        }
        if input.changed() {
            search::limit(&mut self.search);
            if face {
                self.filter(d)
            }
        }
        let mut end = r.right() - 17.;
        if !face {
            let submit = icon_button(
                ui,
                "quick-search-submit",
                pos2(end, r.center().y),
                Icon::Search,
                "Найти · Enter",
                t,
            )
            .clicked()
                || input.lost_focus()
                    && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
            let editing = !d.stickers.query_matches(&self.search);
            let auto = self.delay.submit(
                &input,
                &self.search,
                prefs.media_search_as_you_type
                    && !d.obscured
                    && !prefs.streamer
                    && editing
                    && d.emoji_open,
            );
            if submit || auto || input.changed() && editing && self.search.is_empty() {
                self.delay.clear();
                self.keys.clear();
                input.request_focus();
                if self.search.trim().is_empty() {
                    self.switch(d, self.tab)
                } else {
                    self.scroll.jump(0.);
                    d.load_shelf(search::destination(
                        &self.search,
                        self.tab == Tab::Gifs,
                        false,
                    ));
                }
            }
            end -= 37.;
        }
        if has
            && icon_button(
                ui,
                "quick-clear",
                pos2(end, r.center().y),
                Icon::Close,
                "Очистить поиск",
                t,
            )
            .clicked()
        {
            self.switch(d, self.tab);
            input.request_focus();
        }
    }
    fn render(&mut self, d: &mut Desk, ui: &mut Ui, r: Rect, t: Theme, prefs: &Prefs) {
        ui.set_min_size(r.size());
        if d.emoji_dock.is_none() {
            let p = ui.painter().clone();
            p.rect_filled(
                r.translate(vec2(0., 4.)).expand(2.),
                19,
                alpha(Color32::BLACK, 25),
            );
            soft_rect(&p, r, 17, t.panel, t.border);
        }
        if !self.header(d, ui, r, t, prefs) {
            return;
        }
        self.query(
            d,
            ui,
            xy(r.left() + 12., r.top() + 58., r.width() - 24., 36.),
            t,
            prefs,
        );
        let body = xy(
            r.left() + 7.,
            r.top() + 103.,
            r.width() - 14.,
            r.height() - 110.,
        );
        if self.tab == Tab::Emoji {
            self.faces(d, ui, body, t, prefs)
        } else {
            self.media(d, ui, body, t, prefs)
        }
    }
}
impl Desk {
    pub(super) fn find_by_emoji(&mut self, face: usize) {
        let value = emoji::entries()[face].value;
        self.emoji_open = true;
        self.picker.dismiss();
        self.picker.tab = Tab::Stickers;
        self.picker.search = value.to_owned();
        self.picker.target = self
            .active
            .map(|chat| (chat, self.threads.current.as_ref().map(|v| v.top)));
        self.load_shelf(Shelf::Search {
            query: value.to_owned(),
            offset: 0,
            emojis: false,
        });
    }
    pub(in crate::ui::home) fn show_picker(&mut self, prefs: &Prefs) {
        self.picker.hover.pin();
        self.emoji_open = true;
        let mut picker = std::mem::take(&mut self.picker);
        let tab = if prefs.streamer {
            Tab::Emoji
        } else {
            picker.tab
        };
        picker.target = self
            .active
            .map(|chat| (chat, self.threads.current.as_ref().map(|v| v.top)));
        picker.switch(self, tab);
        self.picker = picker;
    }
    pub(in crate::ui::home) fn quick_picker(
        &mut self,
        ui: &Ui,
        owner: Rect,
        t: Theme,
        prefs: &Prefs,
    ) {
        let chat = self
            .active
            .map(|chat| (chat, self.threads.current.as_ref().map(|v| v.top)));
        if self.sheet.open()
            || self.obscured
            || chat.is_none()
            || self.picker.target.is_some() && self.picker.target != chat
        {
            self.emoji_open = false;
            return;
        }
        if self.picker.target.is_none() || prefs.streamer && self.picker.shows_gallery() {
            self.show_picker(prefs);
        }
        if self.emoji_dock.is_some() {
            return;
        }
        let r = Picker::geometry(owner, ui.ctx().content_rect());
        if ui.input(|i| {
            i.pointer.any_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| !r.contains(p) && !owner.contains(p))
        }) {
            self.emoji_open = false;
            return;
        }
        let mut picker = std::mem::take(&mut self.picker);
        Area::new(Id::unique("emoji-picker"))
            .order(Order::Foreground)
            .movable(false)
            .fixed_pos(r.min)
            .show(ui.ctx(), |ui| {
                picker.render(self, ui, r, t, prefs);
            });
        self.picker = picker;
    }
    pub(in crate::ui::home) fn picker_scene(&mut self, scene: &str, prefs: &Prefs) {
        self.picker.tab = match scene {
            "quick-stickers" | "quick-packs" | "hold-sticker" | "dock-stickers" => Tab::Stickers,
            "quick-gifs" | "quick-gif-search" | "hold-gif" | "dock-gifs" => Tab::Gifs,
            _ => Tab::Emoji,
        };
        self.show_picker(prefs);
        self.picker.dock = matches!(scene, "dock-stickers" | "dock-emoji" | "dock-gifs");
        match scene {
            "quick-packs" => self.load_shelf(Shelf::Packs),
            "hold-sticker" | "hold-gif" if self.offline() => self.media_hold.sample(1),
            "quick-gif-search" => {
                self.picker.search = "радость".into();
                self.load_shelf(Shelf::FindGifs(GifQuery {
                    query: self.picker.search.clone(),
                    ..Default::default()
                }))
            }
            "quick-tones" => self.picker.tones = emoji::find("👍"),
            "quick-two-tones" => self.picker.tones = emoji::find("🤝"),
            "quick-emoji-search" => {
                let mut picker = std::mem::take(&mut self.picker);
                picker.search = "сердце".into();
                picker.filter(self);
                self.picker = picker;
            }
            _ => (),
        }
    }
}
