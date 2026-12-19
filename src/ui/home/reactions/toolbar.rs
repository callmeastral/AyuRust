use super::*;

impl Picker {
    pub(super) fn toolbar(&mut self, ui: &mut Ui, r: Rect, t: Theme) -> (bool, Option<Page>) {
        let Some(menu) = self.menu.as_ref() else {
            return (false, None);
        };
        let mut dest = None;
        let screen = &self.browser.page;
        let tabs = [
            (Page::All, Icon::Emoji),
            (
                Page::Collection(if menu.tags {
                    ReactionSet::Tags
                } else {
                    ReactionSet::Top
                }),
                Icon::Star,
            ),
            (Page::Collection(ReactionSet::Recent), Icon::Clock),
            (
                Page::Packs,
                if matches!(screen, Page::Pack(_) | Page::Search(..)) {
                    Icon::Back
                } else {
                    Icon::Folder
                },
            ),
        ];
        let count = if Page::Packs.allowed(menu) { 4 } else { 3 };
        let height = 39.;
        let y = r.top() + 35.;
        let step = if r.width() < 400. { 36. } else { 41. };
        let x = r.right() - step * count as f32;
        for (i, (target, symbol)) in tabs.into_iter().take(count).enumerate() {
            let slot = xy(x + step * i as f32, y, step, height).shrink(1.);
            let active = *screen == target || target == Page::Packs && screen.packs();
            let a = hit(ui, ("reaction-page", i), slot);
            let p = ui.painter();
            p.rect_filled(
                slot,
                11,
                if active {
                    t.selected
                } else if a.hovered() {
                    t.hover
                } else {
                    t.surface
                },
            );
            icon(
                p,
                symbol,
                slot.center(),
                20.,
                if active { t.accent } else { t.soft },
            );
            let tip = if target == Page::Packs && *screen != Page::Packs && screen.packs() {
                "К списку наборов"
            } else {
                target.label()
            };
            if a.clicked() && *screen != target {
                dest = Some(target);
            }
            a.on_hover_text(tip);
        }
        let packs = screen.packs();
        let reserve = if packs { 39. } else { 0. };
        let edit = field(
            ui,
            ("reaction-query", screen.packs()),
            xy(r.left(), y, x - r.left() - reserve - 6., height),
            &mut self.search,
            if packs {
                "Набор или эмодзи"
            } else if r.width() < 400. {
                "Найти реакцию"
            } else {
                "Название или эмодзи"
            },
            false,
            t,
        );
        if self.search.chars().count() > 100 {
            self.search = self.search.chars().take(100).collect();
        }
        if packs {
            let mut go = icon_button(
                ui,
                "query-reactions",
                pos2(x - 24., y + 19.),
                Icon::Search,
                "Найти эмодзи в Telegram · Enter",
                t,
            )
            .clicked();
            go |= edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if go && !self.search.trim().is_empty() {
                dest = Some(Page::Search(self.search.trim().to_string(), 0));
            }
        }
        (edit.changed(), dest)
    }
    pub(super) fn pack_listing(
        &self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        images: &mut Pictures,
        prefs: &Prefs,
    ) -> Option<Page> {
        let mut inner = child(ui, "reaction-sets", r);
        let mut click = None;
        let filter = self.search.trim().to_lowercase();
        let packs = self
            .browser
            .packs
            .iter()
            .filter(|p| {
                filter.is_empty()
                    || p.title.to_lowercase().contains(&filter)
                    || p.slug.to_lowercase().contains(&filter)
            })
            .collect::<Vec<_>>();
        if packs.is_empty() {
            let label = if filter.is_empty() {
                "Наборов пока нет"
            } else {
                "Искать в Telegram"
            };
            if filter.is_empty() {
                text(
                    ui.painter(),
                    r.center(),
                    Align2::CENTER_CENTER,
                    label,
                    normal(14.),
                    t.dim,
                );
            } else if button(
                ui,
                "search-online",
                centered(r.center(), 210., 40.),
                label,
                false,
                t,
            )
            .clicked()
            {
                click = Some(Page::Search(self.search.trim().to_string(), 0));
            }
            return click;
        }
        ScrollArea::vertical().id_salt(("sets", filter)).show_rows(
            &mut inner,
            59.,
            packs.len(),
            |ui, range| {
                for item in &packs[range] {
                    if stickers::pack_row(ui, item, t, images, prefs).clicked() {
                        click = Some(Page::Pack(item.slug.clone()));
                    }
                }
            },
        );
        click
    }
}
