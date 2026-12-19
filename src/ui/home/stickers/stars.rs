//! A dedicated hit target for each Telegram document. It owns the press
//! independently of the tile. Hovering it never creates a network request.
use super::*;
use crate::telegram::GifKey;

pub(super) enum Corner {
    Outside,
    Reserved,
    Change(bool),
}

pub(super) fn label(gif: bool, save: bool, busy: bool) -> &'static str {
    if busy {
        return "Обновляем коллекцию…";
    }
    match (gif, save) {
        (true, true) => "Сохранить GIF",
        (true, false) => "Удалить из моих GIF",
        (false, true) => "В любимые",
        (false, false) => "Удалить из любимых",
    }
}

fn eligible(item: &StickerItem) -> bool {
    !item.web && item.id != 0 && item.custom.is_none()
}

impl Gallery {
    // Reuse only lists explicitly opened by the user. Seeing a tile never
    // fetches a private favorite list just to fill in this icon.
    pub(super) fn sync_stars(&mut self, data: &Collection) {
        if !self.can_remove() {
            return;
        }
        let gif = self.gifs();
        self.stars.retain(|(_, kind)| *kind != gif);
        self.stars.extend(
            data.items
                .iter()
                .filter(|v| eligible(v))
                .map(|v| (v.id, v.gif)),
        );
    }

    pub(super) fn should_save(&self, item: &StickerItem) -> bool {
        !self.can_remove() && !self.stars.contains(&(item.id, item.gif))
    }

    pub(super) fn saved(&mut self, id: i64, save: bool) {
        if !self.live {
            return;
        }
        if save {
            if let Some(item) = self.data.items.iter().find(|v| v.id == id && eligible(v)) {
                self.stars.insert((id, item.gif));
            }
        } else {
            self.stars.remove(&(id, true));
            self.stars.remove(&(id, false));
            if self.can_remove() {
                self.data.items.retain(|v| v.id != id || v.web);
            }
        }
    }
}

impl Desk {
    pub(super) fn favorite_waiting(&self, id: i64) -> bool {
        self.pending.values().chain(self.queue.iter().map(|(_,r)|r)).any(|r| {
            matches!(r, Request::FavoriteSticker {source: StickerSource::Document(doc), ..} if *doc == id)
        })
    }

    pub(super) fn quick_favorite(&mut self, key: GifKey, save: bool, prefs: &Prefs) {
        if self.obscured
            || prefs.streamer
            || self.sheet.open()
            || !self.emoji_open
            || !self.stickers.live
            || self.favorite_waiting(key.id)
            || self.stickers.target.is_none()
            || self.stickers.target
                != self
                    .active
                    .map(|chat| (chat, self.threads.current.as_ref().map(|t| t.top)))
            || !self
                .stickers
                .data
                .items
                .iter()
                .any(|v| v.key() == key && eligible(v) && self.stickers.should_save(v) == save)
        {
            return;
        }
        self.request(Request::FavoriteSticker {
            source: StickerSource::Document(key.id),
            save,
        });
    }

    pub(super) fn collection_button(
        &self,
        ui: &Ui,
        tile: &Response,
        index: usize,
        item: &StickerItem,
        t: Theme,
    ) -> Corner {
        if !eligible(item) {
            return Corner::Outside;
        }
        let at = tile.rect.right_top() + vec2(-13., 13.);
        let slot = centered(at, 24., 24.).intersect(tile.interact_rect);
        let save = self.stickers.should_save(item);
        // Register even before hover, so a rapid click in this corner can
        // never fall through to Send. The id changes with item and action.
        let action = hit(ui, ("quick-favorite", item.key(), index, save), slot);
        let over = action.contains_pointer() || action.is_pointer_button_down_on();
        let reserved = over
            || action.clicked()
            || tile
                .interact_pointer_pos()
                .is_some_and(|p| slot.contains(p));
        if !reserved && !tile.hovered() && !action.has_focus() {
            return Corner::Outside;
        }
        let busy = self.favorite_waiting(item.id);
        let p = ui.painter();
        let glyph = if busy {
            Icon::Clock
        } else if !save {
            Icon::Close
        } else if item.gif {
            Icon::Bookmark
        } else {
            Icon::Heart
        };
        let bg = if over && !busy {
            if save { t.accent } else { t.red }
        } else {
            alpha(Color32::BLACK, 159)
        };
        p.circle_filled(at, 10.5, bg);
        icon(p, glyph, at, 14., Color32::WHITE);
        #[cfg(test)]
        ui.ctx()
            .data_mut(|d| d.insert_temp(Id::unique(("quick-star", item.key())), at));
        let clicked = action.clicked()
            && action
                .interact_pointer_pos()
                .is_none_or(|p| slot.contains(p));
        action.on_hover_text(label(item.gif, save, busy));
        if clicked && !busy {
            Corner::Change(save)
        } else if reserved {
            Corner::Reserved
        } else {
            Corner::Outside
        }
    }
}
