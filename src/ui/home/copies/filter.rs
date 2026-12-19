//! A transient filter over the visible search hits. Counts never imply that
//! filtered senders or protected messages exist.
use super::*;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub(super) enum Filter {
    #[default]
    All,
    Text,
    Media,
    Kind(CopyKind),
}
impl Filter {
    const CHOICES: [Self; 11] = [
        Self::All,
        Self::Text,
        Self::Media,
        Self::Kind(CopyKind::Photo),
        Self::Kind(CopyKind::Video),
        Self::Kind(CopyKind::Round),
        Self::Kind(CopyKind::Voice),
        Self::Kind(CopyKind::Sticker),
        Self::Kind(CopyKind::Animation),
        Self::Kind(CopyKind::Music),
        Self::Kind(CopyKind::File),
    ];
    pub(super) fn includes(self, item: Option<CopyKind>) -> bool {
        match self {
            Self::All => true,
            Self::Text => item.is_none(),
            Self::Media => item.is_some(),
            Self::Kind(kind) => item == Some(kind),
        }
    }
    fn title(self) -> &'static str {
        match self {
            Self::All => "Все сообщения",
            Self::Text => "Только текст",
            Self::Media => "Все вложения",
            Self::Kind(CopyKind::Photo) => "Фотографии",
            Self::Kind(CopyKind::Video) => "Видео",
            Self::Kind(CopyKind::Round) => "Видеосообщения",
            Self::Kind(CopyKind::Voice) => "Голосовые",
            Self::Kind(CopyKind::Sticker) => "Стикеры",
            Self::Kind(CopyKind::Animation) => "GIF",
            Self::Kind(CopyKind::Music) => "Музыка",
            Self::Kind(CopyKind::File) => "Файлы",
        }
    }
}
impl Browser {
    pub(super) fn filter_by(&mut self, filter: Filter) {
        if self.filter != filter {
            self.filter = filter;
            self.reset_scroll = true;
        }
    }
    pub(super) fn choose_filter(
        &mut self,
        ui: &Ui,
        at: Pos2,
        t: Theme,
        rows: &[(&CopyText, usize)],
    ) {
        let menu = icon_button(ui, "copy-filter", at, Icon::Filter, "Тип сообщения", t);
        #[cfg(test)]
        ui.ctx()
            .data_mut(|s| s.insert_temp(Id::unique("copy-filter"), menu.rect));
        if self.filter != Filter::All {
            ui.painter()
                .circle_filled(at + vec2(8., -8.), 3.5, t.accent);
        }
        Popup::menu(&menu).show(|ui| {
            ui.set_width(212.);
            ScrollArea::vertical().max_height(300.).show(ui, |ui| {
                for kind in Filter::CHOICES {
                    let count = rows
                        .iter()
                        .filter(|(v, _)| kind.includes(v.attachment))
                        .count();
                    let active = self.filter == kind;
                    if count == 0 && !active && kind != Filter::All {
                        continue;
                    }
                    let (rect, act) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::click());
                    #[cfg(test)]
                    ui.ctx().data_mut(|s| {
                        s.insert_temp(Id::unique(("copy-filter-choice", kind.title())), rect)
                    });
                    let p = ui.painter();
                    if active || act.hovered() {
                        p.rect_filled(rect, 8, if active { t.selected } else { t.hover });
                    }
                    let start = rect.left_center();
                    if active {
                        icon(p, Icon::Check, start + vec2(14., 0.), 14., t.accent);
                    }
                    line(
                        p,
                        start + vec2(29., 0.),
                        rect.width() - 70.,
                        kind.title(),
                        normal(13.5),
                        t.text,
                    );
                    text(
                        p,
                        rect.right_center() - vec2(10., 0.),
                        Align2::RIGHT_CENTER,
                        if self.scan.pending {
                            "…".to_owned()
                        } else {
                            count.to_string()
                        },
                        normal(13.),
                        t.soft,
                    );
                    if act.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        self.filter_by(kind);
                        ui.close();
                    }
                }
            });
        });
    }
    pub(super) fn filter_chip(&mut self, ui: &Ui, bar: Rect, t: Theme) -> f32 {
        if self.filter == Filter::All {
            return 0.;
        }
        let p = ui.painter();
        let title = self.filter.title();
        let width = (p.layout_no_wrap(title.into(), bold(13.), t.text).size().x + 42.)
            .min((bar.width() - 91.).max(52.));
        let chip = xy(bar.left(), bar.top() + 1., width, bar.height() - 2.);
        let act = hit(ui, "copy-filter-clear", chip);
        #[cfg(test)]
        ui.ctx()
            .data_mut(|s| s.insert_temp(Id::unique("copy-filter-clear"), chip));
        p.rect_filled(chip, 9, if act.hovered() { t.hover } else { t.selected });
        line(
            p,
            chip.left_center() + vec2(10., 0.),
            width - 37.,
            title,
            bold(13.),
            t.accent,
        );
        icon(
            p,
            Icon::Close,
            chip.right_center() - vec2(15., 0.),
            13.,
            t.accent,
        );
        if act
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("Показать все типы")
            .clicked()
        {
            self.filter_by(Filter::All);
            ui.ctx().request_repaint();
        }
        width + 10.
    }
}

impl Browser {
    pub(in crate::ui::home) fn demo_query(&mut self, chat: ChatId, query: &str) {
        self.list = Some(Some(chat));
        self.query.push_str(query);
    }
    pub(in crate::ui::home) fn demo_photos(&mut self, chat: ChatId) {
        self.list = Some(Some(chat));
        self.filter_by(Filter::Kind(CopyKind::Photo));
    }
}
