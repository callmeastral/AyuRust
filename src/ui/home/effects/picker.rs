use super::*;
use crate::telegram::StickerSource;

#[derive(Default)]
pub(super) struct Pick {
    selected: Option<EffectId>,
    play: bool,
    free: bool,
    query: String,
    pub(super) error: bool,
}
impl Pick {
    pub(super) fn clear(&mut self) {
        if self.play || self.selected.is_some() || self.free || !self.query.is_empty() || self.error
        {
            *self = Self::default();
        }
    }
}
impl Desk {
    pub(in crate::ui::home) fn open_effects(&mut self, chat: ChatId, prefs: &Prefs) {
        if prefs.streamer
            || self.obscured
            || self.active != Some(chat)
            || self.threads.current.is_some()
            || self.draft.edit.is_some()
            || self.draft.empty()
            || !self
                .chats
                .get(&chat)
                .is_some_and(|c| c.allows_effects(self.me))
        {
            return;
        }
        self.emoji_open = false;
        self.stop_effect();
        self.sheet = Sheet::Effects(chat);
        self.images.effects.pick = Pick {
            selected: self.draft.effect,
            play: self.draft.effect.is_some(),
            ..Default::default()
        };
        self.effects_list(self.draft.effect, false);
    }
    pub(in crate::ui::home) fn apply_effect(
        &mut self,
        choice: Option<EffectId>,
        ctx: &Context,
        prefs: &Prefs,
    ) {
        if let Some(id) = choice {
            let Sheet::Effects(chat) = self.sheet else {
                return;
            };
            if self.active != Some(chat)
                || self.obscured
                || self.draft.edit.is_some()
                || self.draft.empty()
                || self.images.effects.item(id).is_none()
                || !self.validate_effect(chat, id, prefs)
            {
                return;
            }
        }
        if self.draft.effect != choice {
            self.draft.effect = choice;
            self.draft.delivery = None;
            self.changed();
            self.draft_input(ctx, prefs);
        }
        self.sheet = Sheet::None;
        self.focus_composer = true;
        self.stop_effect();
    }

    fn effect_preview(&mut self, ui: &Ui, r: Rect, t: Theme, prefs: &Prefs) {
        let p = ui.painter();
        p.rect_filled(r, 14, t.back);
        let Some(id) = self.images.effects.pick.selected else {
            let c = r.center() - vec2(0., 14.);
            p.circle_filled(c, 23., t.selected);
            icon(p, Icon::Star, c, 26., t.accent);
            text(
                p,
                c + vec2(0., 44.),
                Align2::CENTER_CENTER,
                "Выберите эффект для предпросмотра",
                normal(14.),
                t.soft,
            );
            return;
        };
        let bubble = centered(r.center(), r.width().min(311.) - 32., 52.);
        soft_rect(p, bubble, 16, t.outgoing, t.border);
        let label = if self.draft.text.trim().is_empty() {
            format!("Вложений · {}", self.draft.files.len())
        } else {
            self.draft.text.lines().next().unwrap_or("").to_owned()
        };
        line(
            p,
            bubble.left_center() + vec2(14., 0.),
            bubble.width() - 64.,
            label,
            normal(15.),
            t.text,
        );
        self.images.effect_icon(
            p,
            centered(bubble.right_center() - vec2(25., 0.), 25., 25.),
            id,
            t.accent,
            prefs,
        );
        let button_pos = r.right_top() + vec2(-21., 21.);
        let a = hit(ui, "repeat-effect", r);
        icon(
            p,
            Icon::Refresh,
            button_pos,
            17.,
            if a.hovered() { t.accent } else { t.soft },
        );
        let manual = std::mem::take(&mut self.images.effects.pick.play) || a.clicked();
        a.on_hover_text("Повторить эффект");
        if self.images.effects.pick.error {
            text(
                p,
                r.center_bottom() - vec2(0., 15.),
                Align2::CENTER_CENTER,
                "Предпросмотр недоступен",
                normal(13.),
                t.red,
            );
        } else if self.images.effects.fetching.is_some() {
            text(
                p,
                r.center_bottom() - vec2(0., 15.),
                Align2::CENTER_CENTER,
                "Загружаем…",
                normal(13.),
                t.soft,
            );
        }
        let target = Target { key: None, id };
        if self.images.effects.focused && (manual || self.images.effects.target == Some(target)) {
            let size = r.height() * 1.18;
            self.images.effects.anchor = Some(Anchor {
                target,
                manual,
                slot: centered(r.center(), size, size),
                p: p.with_clip_rect(r),
            });
        }
    }
    fn effect_grid(&mut self, ui: &mut Ui, area: Rect, t: Theme, prefs: &Prefs) {
        let state = &self.images.effects;
        if state.list.is_empty() && state.error.is_some() {
            if button(
                ui,
                "retry-effects",
                centered(area.center(), 194., 38.),
                "Попробовать ещё",
                false,
                t,
            )
            .clicked()
            {
                self.effects_list(None, true);
            }
            return;
        }
        let list = state.list.clone();
        let premium = self.has_effect_premium();
        let free = state.pick.free;
        let selected = state.pick.selected;
        let query = state.pick.query.clone();
        let items: Vec<_> = list
            .iter()
            .filter(|e| (!free || !e.premium || premium) && e.matches(&query))
            .collect();
        if items.is_empty() {
            text(
                ui.painter(),
                area.center(),
                Align2::CENTER_CENTER,
                if state.loading.is_some() {
                    "Загрузка…"
                } else {
                    "Нет подходящих эффектов"
                },
                normal(14.),
                t.soft,
            );
            return;
        }
        let mut grid = child(ui, "effect-grid", area);
        let mut chosen = None;
        let offline = self.offline();
        ScrollArea::vertical()
            .id_salt(("effects", free, &query))
            .show(&mut grid, |ui| {
                let n = (ui.available_width() / 62.).floor().max(3.) as usize;
                let step = (ui.available_width() - 4.) / n as f32;
                for group in items.chunks(n) {
                    let (row, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), step), Sense::hover());
                    if !ui.is_rect_visible(row) {
                        continue;
                    }
                    for (i, effect) in group.iter().enumerate() {
                        let slot =
                            xy(row.left() + step * i as f32, row.top(), step, step).shrink(2.);
                        let a = hit(ui, ("effect", effect.id), slot);
                        let p = ui.painter();
                        if selected == Some(effect.id) {
                            soft_rect(p, slot, 12, t.selected, t.accent);
                        } else if a.hovered() {
                            p.rect_filled(slot, 12, t.hover);
                        }
                        let doc = effect.preview;
                        let animation = if a.hovered() || selected == Some(effect.id) {
                            self.images
                                .animations
                                .get(p.ctx(), doc, StickerSource::Document(doc))
                        } else {
                            None
                        };
                        let r = if offline { slot } else { slot.shrink(6.) };
                        if let Some(tex) =
                            animation.or_else(|| self.images.get(ImageKey::Sticker(doc), true))
                        {
                            pictures::picture(p, pictures::fit(r, &tex), &tex, 0, false);
                        } else if !offline {
                            text(
                                p,
                                r.center(),
                                Align2::CENTER_CENTER,
                                &effect.emoji,
                                normal(30.),
                                t.text,
                            );
                        }
                        if offline {
                            self.images.effect_icon(
                                p,
                                centered(slot.center(), 31., 31.),
                                effect.id,
                                t.text,
                                prefs,
                            );
                        } else {
                            let at = slot.right_bottom() - vec2(10., 10.);
                            p.circle_filled(at, 11., t.panel);
                            self.images.effect_icon(
                                p,
                                centered(at, 19., 19.),
                                effect.id,
                                t.text,
                                prefs,
                            );
                        }
                        if effect.premium && !premium {
                            let at = slot.left_bottom() + vec2(8., -8.);
                            p.circle_filled(at, 9., t.action);
                            icon(p, Icon::Lock, at, 12., Color32::WHITE);
                        }
                        if a.clicked() {
                            chosen = Some(effect.id);
                        }
                    }
                }
            });
        if let Some(id) = chosen {
            let pick = &mut self.images.effects.pick;
            pick.selected = Some(id);
            pick.play = true;
            pick.error = false;
            ui.ctx().request_repaint();
        }
    }
}

impl Desk {
    pub(in crate::ui::home) fn effects_form(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
        chat: ChatId,
    ) {
        if self.active != Some(chat)
            || prefs.streamer
            || self.obscured
            || self.draft.empty()
            || self.draft.edit.is_some()
            || self.threads.current.is_some()
        {
            self.sheet = Sheet::None;
            return;
        }
        let h = (r.height() * 0.315).clamp(105., 186.);
        self.effect_preview(ui, xy(r.left(), r.top(), r.width(), h), t, prefs);
        let y = r.top() + h + 13.;
        let pick = &mut self.images.effects.pick;
        field(
            ui,
            "effect-search",
            xy(r.left(), y, r.width() - 144., 37.),
            &mut pick.query,
            "Поиск по эмодзи",
            false,
            t,
        );
        if pick.query.len() > 96 {
            pick.query = pick.query.chars().take(24).collect();
        }
        if button(
            ui,
            "available-effects",
            xy(r.right() - 134., y, 134., 37.),
            "Доступные",
            pick.free,
            t,
        )
        .clicked()
        {
            pick.free = !pick.free;
        }
        let bottom = r.bottom() - 44.;
        self.effect_grid(
            ui,
            xy(r.left(), y + 48., r.width(), bottom - y - 60.),
            t,
            prefs,
        );
        let v = self
            .images
            .effects
            .pick
            .selected
            .and_then(|id| self.images.effects.item(id));
        let label = if v.is_some_and(|v| v.premium && !self.has_effect_premium()) {
            "Нужен Premium"
        } else {
            "Применить"
        };
        let w = (r.width() - 10.) * 0.5;
        let action = xy(r.right() - w, bottom, w, 44.);
        if let Some(effect) = v.filter(|v| !v.premium || self.has_effect_premium()) {
            if button(ui, "apply-effect", action, label, true, t).clicked() {
                self.apply_effect(Some(effect.id), ui.ctx(), prefs);
            }
        } else {
            ui.painter().rect_filled(action, 11, t.surface);
            text(
                ui.painter(),
                action.center(),
                Align2::CENTER_CENTER,
                label,
                bold(14.),
                t.dim,
            );
        }
        if button(
            ui,
            "no-effect",
            xy(r.left(), bottom, w, 44.),
            if self.draft.effect.is_some() {
                "Убрать эффект"
            } else {
                "Отмена"
            },
            false,
            t,
        )
        .clicked()
        {
            self.apply_effect(None, ui.ctx(), prefs);
        }
    }
    pub(in crate::ui::home) fn preview_effects(&mut self, prefs: &Prefs, menu: bool) {
        let Some(id) = self.active else {
            return;
        };
        self.draft.text = "С днём рождения! 🎉".into();
        self.draft.effect = EffectId::new(101);
        if menu {
            self.open_effects(id, prefs);
        }
    }
}
