//! Reconstruct the neighbors from visible local rows. There is no snapshot
//! of private text to invalidate, and the cursor follows the same message
//! after new deletions arrive.
use super::*;

fn page_key(ctx: &Context) -> Option<Key> {
    if ctx.current_pass_index() != 0 || Popup::is_any_open(ctx) {
        return None;
    }
    ctx.input_mut(|i| {
        if !i.focused
            || i.pointer.any_down()
            || i.events.iter().any(|e| {
                matches!(
                    e,
                    Event::Text(_) | Event::Paste(_) | Event::Cut | Event::Ime(_)
                )
            })
        {
            return None;
        }
        let mut pressed = None;
        i.events.retain(|e| {
            let Event::Key {
                key: key @ (Key::ArrowLeft | Key::ArrowRight),
                pressed: true,
                repeat,
                modifiers,
                ..
            } = e
            else {
                return true;
            };
            if !modifiers.is_none() {
                return true;
            }
            if !repeat && pressed.is_none() {
                pressed = Some(*key);
            }
            false
        });
        pressed
    })
}

impl Browser {
    pub(super) fn pages(
        &mut self,
        d: &Desk,
        ui: &Ui,
        area: Rect,
        t: Theme,
        prefs: &Prefs,
        current: &CopyText,
    ) -> Option<Sheet> {
        let ctx = ui.ctx();
        if self.lookup.is_some() || self.nearby.is_some() || self.opening.is_some() {
            return None;
        }
        self.scan.begin(&self.query, d.local.copies.generation);
        self.scan.filters(&d.local.keywords);
        let key = (current.chat, current.id);
        let mut prev = None;
        let mut next = None;
        let mut index = None;
        let mut count = 0usize;
        for entry in d.local.copies.iter().rev() {
            let item = entry.as_ref();
            let same = match self.list {
                // Opening a message from the timeline must not cross threads.
                None => current.chat == item.chat && current.topic == item.topic,
                Some(chat) => {
                    chat.is_none_or(|c| item.chat == c)
                        && self.topic.is_none_or(|top| item.topic == Some(top))
                }
            };
            if !same || !self.filter.includes(item.attachment) {
                continue;
            }
            let Some(c) = d.chats.get(&item.chat) else {
                continue;
            };
            if !self.scan.eligible(item, c, &d.local, prefs) || self.scan.hit(d, c, item).is_none()
            {
                continue;
            }
            if key == (item.chat, item.id) {
                index = Some(count);
            } else if index.is_none() {
                prev = Some(item);
            } else if next.is_none() {
                next = Some(item);
            }
            count += 1;
        }
        if self.scan.pending {
            ctx.request_repaint();
            return None;
        }
        let index = index?;
        if count < 2 {
            return None;
        }
        let pressed = page_key(ctx);
        let gap = if area.width() >= 148. { 110. } else { 39. };
        let right = area.right_center() - vec2(18., 0.);
        let left = right - vec2(gap, 0.);
        if area.width() >= 148. {
            text(
                ui.painter(),
                left + vec2(gap * 0.5, 0.),
                Align2::CENTER_CENTER,
                format!("{} из {}", index + 1, count),
                normal(12.5),
                t.soft,
            );
        }
        #[cfg(test)]
        ctx.data_mut(|s| s.insert_temp(Id::unique("copy-page"), (index, count)));
        for (item, point, glyph, tip, k, at) in [
            (
                prev,
                left,
                Icon::Back,
                "Предыдущая копия · ←",
                Key::ArrowLeft,
                index.saturating_sub(1),
            ),
            (
                next,
                right,
                Icon::Next,
                "Следующая копия · →",
                Key::ArrowRight,
                index + 1,
            ),
        ] {
            let Some(target) = item else {
                if area.width() >= 75. {
                    icon(ui.painter(), glyph, point, 18., alpha(t.dim, 95));
                }
                continue;
            };
            let clicked = area.width() >= 75.
                && icon_button(
                    ui,
                    ("page-copy", key, target.chat, target.id),
                    point,
                    glyph,
                    tip,
                    t,
                )
                .clicked();
            #[cfg(test)]
            ctx.data_mut(|s| {
                s.insert_temp(Id::unique(("copy-neighbor", target.chat, target.id)), point)
            });
            if clicked || pressed == Some(k) {
                self.nav.select(target, at);
                self.show_hit = (!self.query.trim().is_empty()).then_some((target.chat, target.id));
                ctx.request_repaint();
                return Some(Sheet::Copies(Some(target.chat), Some(target.id)));
            }
        }
        None
    }
}
