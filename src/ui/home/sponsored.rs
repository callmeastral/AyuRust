use super::*;
use crate::telegram::{Choices, SponsoredCard};

const LIFETIME: Duration = Duration::from_secs(300);
#[derive(Default)]
pub(super) struct Ads {
    slots: HashMap<ChatId, Slot>,
    pub opened: bool,
    detail: Option<(ChatId, Vec<u8>)>,
    pub report: Option<(Vec<u8>, Choices)>,
}
struct Slot {
    at: Instant,
    cards: Vec<Card>,
    current: usize,
}
struct Card {
    entry: SponsoredCard,
    photo: Option<TextureHandle>,
    preview: Option<TextureHandle>,
    seen: bool,
}
impl Ads {
    pub fn should_load(&mut self, chat: ChatId) -> bool {
        self.slots.retain(|_, s| s.at.elapsed() < LIFETIME);
        !self.slots.contains_key(&chat)
    }
    pub fn received(&mut self, chat: ChatId, cards: Vec<SponsoredCard>, ctx: &Context) {
        let texture = |img| ctx.load_texture("sponsor-photo", img, TextureOptions::LINEAR);
        let cards = cards
            .into_iter()
            .map(|mut entry| Card {
                photo: entry.photo.take().map(texture),
                preview: entry.preview.take().map(texture),
                entry,
                seen: false,
            })
            .collect();
        self.slots.insert(
            chat,
            Slot {
                at: Instant::now(),
                cards,
                current: 0,
            },
        );
    }
    pub fn dismiss(&mut self, key: &[u8]) {
        for slot in self.slots.values_mut() {
            slot.cards.retain(|c| c.entry.key != key);
            slot.current = 0;
        }
        self.report = None;
        self.detail = None;
    }
}

impl Desk {
    pub(super) fn sponsor_strip(
        &mut self,
        ui: &mut Ui,
        space: Rect,
        c: &Chat,
        t: Theme,
        prefs: &Prefs,
    ) -> f32 {
        if !matches!(c.kind, Kind::Channel | Kind::Bot) || space.height() < 130. {
            return 0.;
        }
        let bot = c.kind == Kind::Bot;
        let enabled = !self.sheet.open() && !self.picker_popup();
        let Some(slot) = self.sponsored.slots.get_mut(&c.id) else {
            return 0.;
        };
        if slot.cards.is_empty() {
            return 0.;
        }
        if !bot {
            if self
                .histories
                .get(&c.id)
                .is_some_and(|h| h.lookback.is_some())
            {
                return 0.;
            }
            let at_end = self.viewport.scroll.at_end();
            let (up, down) = ui.input(|i| {
                let wheel = if enabled && i.pointer.hover_pos().is_some_and(|p| space.contains(p)) {
                    i.events
                        .iter()
                        .filter_map(|e| match e {
                            egui::Event::MouseWheel {
                                delta, modifiers, ..
                            } if !modifiers.command && !modifiers.ctrl => Some(delta.y),
                            _ => None,
                        })
                        .sum::<f32>()
                } else {
                    0.
                };
                (
                    wheel > 0. || enabled && i.key_pressed(Key::PageUp),
                    wheel < 0. || enabled && i.key_pressed(Key::PageDown),
                )
            });
            if up || !at_end {
                self.sponsored.opened = false;
            } else if down {
                self.sponsored.opened = true;
            }
            if !self.sponsored.opened {
                return 0.;
            }
        }
        let count = slot.cards.len();
        let Some(card) = slot.cards.get_mut(slot.current) else {
            return 0.;
        };
        let item = &card.entry;
        let w = if bot {
            space.width()
        } else {
            space.width().min(600.) - 28.
        };
        let text_w = (w - if card.photo.is_some() { 107. } else { 60. }).max(85.);
        let style = Prefs {
            font_size: 13.5,
            ..Default::default()
        };
        let (job, links) = rich::text_job(&item.body, text_w, &style, t, true);
        let body = ui.painter().layout_job(job);
        let extra = if !bot && card.preview.is_some() {
            (space.height() * 0.19).min(118.)
        } else {
            0.
        };
        let height =
            (body.size().y + 52. + if bot { 0. } else { 46. } + extra).min(space.height() - 16.);
        let y = if bot {
            space.top()
        } else {
            space.bottom() - height - 5.
        };
        let r = xy(space.center().x - w / 2., y, w, height);
        let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
        soft_rect(&p, r, if bot { 0 } else { 14 }, t.panel, t.border);
        let accent = match item.color {
            Some(0) => rgb(0xe17076),
            Some(1) => rgb(0xe39441),
            Some(2) => rgb(0xa07adb),
            Some(3) => rgb(0x4caf63),
            Some(4) => rgb(0x32a5bb),
            Some(5) => rgb(0x4398dd),
            Some(6) => rgb(0xd86a9c),
            _ => t.accent,
        };
        let mut x = r.left() + 15.;
        if let Some(photo) = &card.photo {
            let px = if bot { r.right() - 88. } else { x };
            pictures::picture(&p, xy(px, r.top() + 13., 38., 38.), photo, 19, true);
            if !bot {
                x += 47.;
            }
        }
        let mark = if item.recommended {
            "Рекомендация"
        } else {
            "Реклама"
        };
        let prefix = p.layout_no_wrap(mark.into(), bold(12.), accent);
        let label_x = x + prefix.size().x + 9.;
        p.galley(pos2(x, y + 10.), prefix, accent);
        let controls = if count > 1 { 83. } else { 44. };
        line(
            &p,
            pos2(label_x, y + 18.),
            text_w + x - label_x - controls + 34.,
            item.title.clone(),
            bold(13.),
            t.text,
        );
        let info = icon_button(
            ui,
            "sponsor-about",
            r.right_top() + vec2(-22., 21.),
            Icon::Info,
            "Об объявлении",
            t,
        )
        .clicked();
        let next = count > 1
            && icon_button(
                ui,
                "sponsor-next",
                r.right_top() + vec2(-58., 21.),
                Icon::Next,
                "Следующее",
                t,
            )
            .clicked();
        let at = pos2(x, y + 32.);
        let body_rect = Rect::from_min_size(at, body.size());
        let body_end = body_rect.bottom() + 8.;
        let fully_visible = p.clip_rect().contains_rect(body_rect)
            && body_end <= r.bottom() - if bot { 0. } else { 39. };
        let response = hit(
            ui,
            "sponsor-open",
            xy(
                r.left(),
                y + 1.,
                w - controls,
                (body_end - y).min(height) - 1.,
            ),
        );
        let mut click = None;
        if response.clicked() {
            let href = response
                .interact_pointer_pos()
                .filter(|point| body_rect.contains(*point))
                .and_then(|pt| {
                    let cursor = body.cursor_from_pos(pt - at).index.0;
                    links
                        .iter()
                        .find(|(span, _)| span.contains(&cursor))
                        .map(|(_, url)| url.clone())
                });
            click = Some((href.unwrap_or_else(|| item.url.clone()), false));
        }
        p.galley(at, body, t.text);
        if !bot {
            if let Some(image) = &card.preview
                && extra > 15.
                && body_end + extra <= r.bottom() - 43.
            {
                let media = xy(x, body_end, text_w, extra - 5.);
                pictures::picture(&p, media, image, 8, true);
                if hit(ui, "sponsor-media", media).clicked() {
                    click = Some((item.url.clone(), true));
                }
            }
            let b = xy(r.left() + 12., r.bottom() - 43., w - 24., 34.);
            let label = if item.button.is_empty() {
                "Открыть"
            } else {
                &item.button
            };
            if button(ui, "sponsor-button", b, label, false, t).clicked() {
                click = Some((item.url.clone(), false));
            }
        }
        let seen = fully_visible
            && enabled
            && !card.seen
            && ui.input(|i| i.focused && !i.viewport().minimized.unwrap_or(false))
            && !Popup::is_any_open(ui.ctx());
        if seen {
            card.seen = true;
        }
        let key = if seen || info || click.is_some() {
            item.key.clone()
        } else {
            Vec::new()
        };
        if next {
            slot.current = (slot.current + 1) % count;
        }
        if seen && !self.offline() {
            self.request(Request::SponsoredSeen(key.clone()));
        }
        if info {
            self.sponsored.detail = Some((c.id, key));
            self.sponsored.report = None;
            self.sheet = Sheet::SponsorInfo;
        } else if let Some((url, media)) = click {
            if !self.offline() {
                self.request(Request::SponsoredOpen {
                    key,
                    media,
                    fullscreen: false,
                });
            }
            self.open_sponsor_link(url, prefs);
        }
        height + if bot { 0. } else { 12. }
    }

    fn open_sponsor_link(&mut self, url: String, _prefs: &Prefs) {
        if let Ok(parsed) = url::Url::parse(&url)
            && parsed.scheme() == "https"
            && parsed.port().is_none()
            && parsed.username().is_empty()
            && parsed.password().is_none()
            && let Some(host) = parsed.host_str()
        {
            let trusted = [
                "telegram.org",
                "telegram.me",
                "telegram.dog",
                "t.me",
                "telegra.ph",
                "te.legra.ph",
                "graph.org",
                "fragment.com",
                "telesco.pe",
            ];
            if trusted
                .iter()
                .any(|domain| host == *domain || host.ends_with(&format!(".{domain}")))
            {
                if self.internal_link(&parsed) {
                    return;
                }
                if webbrowser::open(parsed.as_str()).is_err() {
                    self.notify("Не удалось открыть сайт");
                }
                return;
            }
        }
        self.open_link(url);
    }

    pub(super) fn sponsor_form(&mut self, ui: &mut Ui, area: Rect, t: Theme) {
        let mut content = child(ui, "sponsor-info", area);
        let mut report = None;
        ScrollArea::vertical().show(&mut content, |ui| {
            ui.set_width(area.width() - 14.);
            if let Some((key, choices)) = &self.sponsored.report {
                ui.label(
                    RichText::new(&choices.title)
                        .color(t.text)
                        .size(16.)
                        .strong(),
                );
                ui.add_space(12.);
                for (s, opt) in &choices.options {
                    if ui
                        .add_sized([ui.available_width(), 36.], Button::new(s))
                        .clicked()
                    {
                        report = Some((key.clone(), opt.clone()));
                    }
                    ui.add_space(7.);
                }
            } else if let Some((chat, key)) = &self.sponsored.detail
                && let Some(slot) = self.sponsored.slots.get(chat)
                && let Some(card) = slot.cards.iter().find(|v| v.entry.key == *key)
            {
                let entry = &card.entry;
                ui.label(RichText::new(&entry.title).color(t.text).size(16.).strong());
                ui.add_space(10.);
                ui.label(&entry.body.text);
                ui.add_space(15.);
                ui.label(RichText::new(&entry.about).color(t.soft));
                ui.add_space(18.);
                if entry.can_report
                    && ui
                        .add_sized([ui.available_width(), 38.], Button::new("Пожаловаться…"))
                        .clicked()
                {
                    report = Some((key.clone(), Vec::new()));
                }
            }
        });
        if let Some((key, option)) = report
            && !self.offline()
        {
            self.request(Request::SponsoredReport { key, option });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn empty_results_are_cached_and_expire() {
        let mut state = Ads::default();
        let ctx = Context::default();
        assert!(state.should_load(7));
        state.received(7, Vec::new(), &ctx);
        assert!(!state.should_load(7));
        state.slots.get_mut(&7).unwrap().at -= LIFETIME;
        assert!(state.should_load(7));
    }
}
