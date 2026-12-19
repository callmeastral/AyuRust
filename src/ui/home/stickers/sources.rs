use super::*;

/// Only visibly referenced emoji are relevant. A pack name may give away
/// hidden text, so even partially overlapped spoilers are excluded here.
pub(in crate::ui::home) fn source_ids(m: &Message) -> Vec<i64> {
    if !m.can_export() || m.media.spoiler || m.service {
        return Vec::new();
    }
    let ids = m.entities.iter().filter_map(|e| {
        let EntityType::CustomEmoji(id) = e.kind else {
            return None;
        };
        if e.end <= e.start
            || m.text.get(e.start..e.end).is_none()
            || m.entities.iter().any(|s| {
                matches!(s.kind, EntityType::Spoiler) && s.start < e.end && s.end > e.start
            })
        {
            return None;
        }
        Some(id)
    });
    let mut seen = HashSet::new();
    ids.chain(m.reactions.iter().filter_map(|r| match r.key {
        ReactionKey::Custom(id) if r.count > 0 => Some(id),
        _ => None,
    }))
    .filter(|v| *v != 0 && seen.insert(*v))
    .take(128)
    .collect()
}
impl Desk {
    pub(in crate::ui::home) fn message_emojis(&mut self, chat: ChatId, id: MsgId, prefs: &Prefs) {
        if self.active != Some(chat)
            || prefs.streamer
            || self.obscured
            || self.chats.get(&chat).is_none_or(|v| v.protected)
        {
            return;
        }
        let Some(m) = self.histories.get(&chat).and_then(|h| h.get(id)) else {
            return;
        };
        let ids = source_ids(m);
        if !ids.is_empty() {
            self.open_shelf(Shelf::EmojiSources(ids));
        }
    }
    pub(super) fn confirm_pack(&mut self, ui: &Ui, r: Rect, t: Theme, prefs: &Prefs) {
        let Some(pack) = self.stickers.confirming.as_ref() else {
            return;
        };
        let Some(yes) = self
            .images
            .confirm_set(ui, r, t, prefs, (pack, pack.toggle()))
        else {
            return;
        };
        let Some(pack) = self.stickers.confirming.take() else {
            return;
        };
        if !yes
            || prefs.streamer
            || self.obscured
            || self.stickers.pending.is_some()
            || self
                .pending
                .values()
                .chain(self.queue.iter().map(|(_, r)| r))
                .any(|r| matches!(r, Request::InstallPack(_)))
        {
            return;
        }
        if pack.link().is_none()
            || !self.stickers.data.info.as_ref().is_some_and(|p| {
                p.id == pack.id
                    && p.emojis == pack.emojis
                    && p.slug == pack.slug
                    && p.toggle() == pack.toggle()
            })
        {
            self.notify("Список изменился. Откройте набор ещё раз");
            return;
        }
        self.request(Request::InstallPack(Box::new(pack)));
    }
}
impl Gallery {
    pub(super) fn sources(
        &self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
        images: &mut Pictures,
    ) -> Option<Shelf> {
        line(
            ui.painter(),
            r.left_top() + vec2(2., 15.),
            r.width(),
            "Эмодзи из сообщения и реакций",
            bold(14.),
            t.text,
        );
        let mut list = child(
            ui,
            "message-sources",
            Rect::from_min_max(r.min + vec2(0., 39.), r.max),
        );
        let mut pick = None;
        let source = &self.data.sources;
        ScrollArea::vertical().id_salt("message-emojis").show_rows(
            &mut list,
            75.,
            source.len(),
            |ui, rows| {
                for i in rows {
                    let icons = &source[i];
                    let Some(first) = icons.first() else { continue };
                    let (r, response) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 75.), Sense::click());
                    let p = ui.painter();
                    p.rect_filled(
                        r,
                        12,
                        if response.hovered() {
                            t.hover
                        } else {
                            t.surface
                        },
                    );
                    let n = ((r.width() - 95.) / 47.).floor().max(1.) as usize;
                    for (j, v) in icons.iter().take(n).enumerate() {
                        let slot =
                            centered(r.left_center() + vec2(33. + 47. * j as f32, 0.), 40., 40.);
                        if !images.draw_emoji(p, slot, v.id, t.text, prefs) {
                            center_text(
                                p,
                                slot.center(),
                                slot.width(),
                                &v.alt,
                                normal(24.),
                                t.text,
                            );
                        }
                    }
                    if icons.len() > n {
                        center_text(
                            p,
                            r.right_center() - vec2(61., 0.),
                            50.,
                            format!("+{}", icons.len() - n),
                            normal(13.),
                            t.soft,
                        );
                    }
                    icon(p, Icon::Next, r.right_center() - vec2(22., 0.), 17., t.soft);
                    if response
                        .on_hover_text("Открыть набор")
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                    {
                        pick = Some(Shelf::EmojiSources(vec![first.id]));
                    }
                }
            },
        );
        pick
    }
}
