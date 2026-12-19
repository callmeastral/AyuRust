use super::super::rich;
use super::*;

// The nearest insertion point can lie after the last character. Hit-test
// actual glyphs so the second half of the final digit remains clickable.
fn under_pointer(g: &Galley, point: Vec2) -> Option<usize> {
    let mut start = 0;
    for row in &g.rows {
        if row.rect().contains(point.to_pos2()) {
            let x = point.x - row.pos.x;
            return row
                .glyphs
                .iter()
                .position(|g| g.logical_rect().x_range().contains(x))
                .map(|i| start + i);
        }
        start += row.char_count_including_newline().0;
    }
    None
}

/// Live messages and freshly retained previews must reserve the same space.
pub(super) fn inline_size(inner: f32, kind: &MediaKind, aspect: Option<f32>) -> Vec2 {
    let width = inner.min(match kind {
        MediaKind::Sticker => 156.,
        MediaKind::Round => 216.,
        MediaKind::Web => 388.,
        _ => 354.,
    });
    let height = match kind {
        MediaKind::Photo | MediaKind::Video | MediaKind::Animation => {
            width / aspect.unwrap_or(1.90).clamp(0.83, 2.25)
        }
        MediaKind::Sticker | MediaKind::Round => width,
        _ => 57.,
    };
    vec2(width, height)
}

pub(super) struct Style<'a> {
    pub t: Theme,
    pub prefs: &'a Prefs,
    pub width: f32,
    pub chat: &'a Chat,
}
pub(super) struct Layout<'a> {
    pub copy_images: &'a copies::Thumbnails,
    pub local: &'a Local,
    pub histories: &'a HashMap<ChatId, History>,
    pub chats: &'a HashMap<ChatId, Chat>,
    pub history: &'a History,
    pub style: &'a Style<'a>,
    pub p: &'a Painter,
    pub now: i64,
}
#[derive(Default)]
pub(super) struct Bubble {
    pub height: f32,
    pub date: Option<String>,
    pub unread: bool,
    pub size: Vec2,
    pub top: f32,
    pub author: bool,
    pub forward: bool,
    pub reply: Option<replies::Preview>,
    pub source: Option<MsgId>,
    pub text: Option<Arc<Galley>>,
    pub inline: Vec<rich::InlineEmoji>,
    pub text_y: f32,
    pub large_emoji: bool,
    pub language: Option<(f32, &'static str, bool)>,
    pub media_y: f32,
    pub media_size: Vec2,
    pub grid: Option<album::Grid>,
    pub web: Option<Box<web::Card>>,
    pub reactions_y: f32,
    pub time: String,
    pub time_width: f32,
    pub deleted_mark: copies::DeletedMark,
    pub effect: Option<EffectId>,
    pub(super) extra: Option<Box<StampIcons>>,
    pub reactions: Vec<(Arc<Galley>, ReactionKey, f32, bool)>,
    pub links: rich::Spans,
    pub spoiler: bool,
    pub grouped: bool,
    pub keyboard: f32,
}

pub(super) struct StampIcons {
    views: Option<String>,
    views_width: f32,
    edited: bool,
    pinned: bool,
}
impl StampIcons {
    fn width(&self) -> f32 {
        self.views_width + if self.edited { 15. } else { 0. } + if self.pinned { 15. } else { 0. }
    }
    fn paint(&self, p: &Painter, mut at: Pos2, color: Color32) {
        if let Some(count) = &self.views {
            icon(p, Icon::Eye, at + vec2(6., 0.), 13.5, color);
            line(
                p,
                at + vec2(15., 0.),
                self.views_width - 17.,
                count,
                normal(11.),
                color,
            );
            at.x += self.views_width;
        }
        for (enabled, g) in [(self.pinned, Icon::Pin), (self.edited, Icon::Pen)] {
            if enabled {
                icon(p, g, at + vec2(6., 0.), 12., color);
                at.x += 15.;
            }
        }
    }
}

impl Layout<'_> {
    pub(super) fn bubble(
        &self,
        m: &Message,
        prev: Option<&Message>,
        retained: Option<(i64, ChatId)>,
        revealed: bool,
        items: &[&Message],
        layer: Option<&language::Layer>,
    ) -> Bubble {
        let Style {
            prefs,
            t,
            width,
            chat,
        } = *self.style;
        let mut b = Bubble::default();
        let same_day = prev
            .map(|p| p.time)
            .or_else(|| retained.map(|v| v.0))
            .is_some_and(|stamp| local_time(stamp).date_naive() == local_time(m.time).date_naive());
        b.grouped = same_day
            && (prev.is_some_and(|p| {
                !p.service
                    && p.outgoing == m.outgoing
                    && p.sender == m.sender
                    && m.time.abs_diff(p.time) < 220
            }) || retained.is_some_and(|(time, sender)| {
                !m.outgoing && sender == m.sender && m.time.abs_diff(time) < 220
            }));
        if !same_day {
            b.date = Some(day_label(m.time, self.now));
        }
        b.top = if b.date.is_some() {
            45.
        } else if b.grouped {
            3.
        } else {
            10.
        };
        let inner = (width - 28.).max(96.);
        if m.service {
            let s = if prefs.streamer {
                "Служебное сообщение"
            } else {
                m.text.as_str()
            };
            let shade = if !prefs.streamer
                && m.id > 0
                && ((m.meta.wallpaper.is_some() && !m.outgoing && m.chat > 0)
                    || (chat.forum && m.thread == Some(m.id)))
            {
                t.accent
            } else {
                t.soft
            };
            let g = self.p.layout(s.to_owned(), normal(13.), shade, inner);
            b.size = g.size() + vec2(26., 13.);
            b.height = b.size.y + b.top + 6.;
            b.text = Some(g);
            return b;
        }
        let mut y = 10.;
        let mut w = 43_f32;
        if !m.outgoing && !b.grouped && chat.kind == Kind::Group && !m.author.is_empty() {
            let name = if prefs.streamer {
                "Участник"
            } else {
                m.author.as_ref()
            };
            w = w.max(
                self.p
                    .layout_no_wrap(name.into(), bold(13.5), t.accent)
                    .size()
                    .x,
            );
            b.author = true;
            y += 21.;
        }
        if !m.forward.is_empty() {
            b.forward = true;
            w = w.max(180.);
            y += 20.;
        }
        let resolver = replies::Resolver {
            histories: self.histories,
            chats: self.chats,
            chat,
            local: self.local,
            prefs,
            now: self.now,
        };
        if let Some(card) = resolver.get(m) {
            w = w.max(card.width(self.p, prefs, t));
            y += card.height(prefs) + 7.;
            b.source = m.reply;
            b.reply = Some(card);
        }
        if let Some(a) = layer {
            b.language = Some((y, a.target, a.original));
            y += 23.;
            w = w.max(150_f32.min(inner));
        }
        b.spoiler = !revealed
            && (m.media.spoiler || m.entities.iter().any(|e| e.kind == EntityType::Spoiler));
        if m.media.kind != MediaKind::None {
            let tile = inline_size(inner, &m.media.kind, m.media.aspect());
            let media_w = if items.len() > 1 && m.media.kind != MediaKind::Web {
                inner.min(422.)
            } else {
                tile.x
            };
            let media_h =
                if prefs.streamer || m.media.expiring || (b.spoiler && m.media.web.is_some()) {
                    52.
                } else if let Some(page) = &m.media.web {
                    let card = web::Card::layout(
                        self.p,
                        web::theme(t, m.outgoing),
                        &m.media,
                        page,
                        media_w,
                        prefs.font_size,
                    );
                    let h = card.height;
                    b.web = Some(Box::new(card));
                    h
                } else if items.len() > 1 {
                    let grid = album::Grid::layout(items, media_w);
                    let h = grid.height;
                    b.grid = Some(grid);
                    h
                } else {
                    match m.media.kind {
                        MediaKind::Poll if m.media.survey.is_some() => {
                            82. + 29.
                                * m.media
                                    .survey
                                    .as_ref()
                                    .map_or(0, |s| s.choices.len().min(4))
                                    as f32
                        }
                        _ => tile.y,
                    }
                };
            b.media_y = y;
            b.media_size = vec2(media_w, media_h);
            w = w.max(media_w);
            y += media_h + 7.;
        }
        b.text_y = y;
        let mut last_line = 0.;
        if !m.text.is_empty() {
            let shown = layer.filter(|a| !a.original).map_or(m, |a| a.body.as_ref());
            let cues = if std::ptr::eq(m, shown) && !b.spoiler {
                timecodes::for_body(m, self.history, chat, self.local, prefs)
            } else {
                vec![]
            };
            let (mut job, links, inline) =
                rich::layout(shown, inner, prefs, t, revealed, true, &cues);
            if prefs.large_emoji
                && !prefs.streamer
                && shown.entities.is_empty()
                && std::ptr::eq(m, shown)
                && m.media.kind == MediaKind::None
                && !m.service
                && m.meta.buttons.is_none()
                && let Some(size) = crate::ui::emoji::large_size(&m.text, inner, prefs.font_size)
            {
                b.large_emoji = true;
                for s in &mut job.sections {
                    s.format.font_id.size = size;
                    s.format.line_height = Some((size * 1.28).ceil());
                    s.format.extra_letter_spacing = 0.;
                }
            }
            b.inline = inline;
            let galley = self.p.layout_job(job);
            w = w.max(galley.size().x);
            last_line = galley.rows.last().map_or(0., |r| r.size.x);
            y += galley.size().y;
            b.links = links;
            b.text = Some(galley);
        }
        let media_below = m.media.caption_above
            || (b.web.is_some() && m.media.web.as_ref().is_some_and(|page| !page.above));
        if media_below && let Some(text) = &b.text {
            b.text_y = b.media_y;
            b.media_y = b.text_y + text.size().y + 7.;
        }
        b.reactions_y = y + 6.;
        if prefs.show_reactions[chat.kind.reaction_slot()] && !prefs.streamer {
            let mut total = 0.;
            for v in m.reactions.iter().take(7) {
                let s = if v.count == 1 {
                    v.key.label().to_owned()
                } else {
                    format!("{} {}", v.key.label(), v.count)
                };
                let mut job = egui::text::LayoutJob::default();
                crate::ui::emoji::runs::append(
                    &mut job,
                    &s,
                    egui::TextFormat::simple(normal(14.), t.text),
                );
                let label = self.p.layout_job(job);
                let item = label.size().x + 19.;
                if total + item > inner {
                    break;
                }
                b.reactions
                    .push((label, v.key.clone(), item, v.order.is_some()));
                total += item + 5.;
            }
            if !b.reactions.is_empty() {
                w = w.max(total);
                last_line = total;
                y += 31.;
            }
        }
        let clock = time_label(m.time, prefs.seconds);
        let edit = m.edit_time.is_some() && !prefs.edited_mark.is_empty();
        let views = m.views.map(short_count);
        let measure = |s: &str| {
            self.p
                .layout_no_wrap(s.to_owned(), normal(11.), t.dim)
                .size()
                .x
        };
        b.time = if m.failed {
            "Не отправлено".to_owned()
        } else if prefs.info_icons {
            if views.is_some() || edit || m.pinned {
                let views_width = views.as_deref().map_or(0., |text| measure(text) + 21.);
                b.extra = Some(Box::new(StampIcons {
                    views,
                    edited: edit,
                    pinned: m.pinned,
                    views_width,
                }));
            }
            clock
        } else {
            let mut s = String::new();
            if let Some(n) = views {
                s.push_str(&n);
                s.push_str("  ·  ");
            }
            if edit {
                s.push_str(&prefs.edited_mark);
                s.push(' ');
            }
            s.push_str(&clock);
            s
        };
        b.effect = items.iter().find_map(|v| v.meta.effect);
        b.time_width = measure(&b.time)
            + if m.outgoing { 21. } else { 0. }
            + if b.effect.is_some() { 22. } else { 0. };

        if let Some(info) = &b.extra {
            if b.time_width + info.width() <= inner {
                b.time_width += info.width();
            } else {
                b.extra = None;
            }
        }
        let inline = last_line + b.time_width + 14.;
        if b.large_emoji && b.reactions.is_empty() {
            y += 24.;
        } else if media_below && b.text.is_some() && b.reactions.is_empty() {
            y += 21.;
        } else if b.text.is_none() && b.reactions.is_empty() {
            y += 11.;
        } else if inline > inner || inline > w + 90. && last_line > 180. {
            y += 16.;
        } else {
            w = w.max(inline);
        }
        if let Some(board) = &m.meta.buttons
            && !prefs.streamer
        {
            b.keyboard = board.len() as f32 * 38. + 3.;
            w = w.max(320.);
        }
        if m.comments && !prefs.streamer {
            w = w.max(221.);
            b.keyboard += 42.;
        }
        b.size = vec2(w.min(inner).max(b.time_width.min(inner)) + 28., y + 10.);
        b.height = b.top + b.size.y + 2. + b.keyboard;
        b
    }
}

fn short_count(v: i32) -> String {
    if v >= 1_000_000 {
        format!("{:.1}M", v as f32 / 1_000_000.)
    } else if v >= 10_000 {
        format!("{:.1}K", v as f32 / 1_000.)
    } else {
        v.to_string()
    }
}

pub(super) fn date_badge(p: &Painter, c: Pos2, label: &str, t: Theme) {
    let g = p.layout_no_wrap(label.into(), bold(12.), t.soft);
    p.rect_filled(
        Rect::from_center_size(c, g.size() + vec2(24., 11.)),
        15,
        alpha(t.surface, 218),
    );
    p.galley(c - g.size() * 0.5, g, t.soft);
}

impl Style<'_> {
    pub(super) fn background(
        &self,
        p: &Painter,
        r: Rect,
        b: &Bubble,
        outgoing: bool,
        isolated: bool,
    ) {
        let t = self.t;
        let prefs = self.prefs;
        let fill = if outgoing { t.outgoing } else { t.incoming };
        let mut corners = CornerRadius::same(prefs.bubble_radius.min((r.height() * 0.5) as u8));
        if b.grouped && !prefs.same_corners {
            if outgoing {
                corners.ne = corners.ne.min(7);
            } else {
                corners.nw = corners.nw.min(7);
            }
        }
        if prefs.tail && !isolated {
            let side = if outgoing { 1. } else { -1. };
            let edge = if outgoing { r.right() } else { r.left() };
            let base = pos2(edge, r.bottom());
            p.add(Shape::convex_polygon(
                vec![
                    base - vec2(side * 10., 15.),
                    base + vec2(side * 5., -1.),
                    base - vec2(side * 11., 1.),
                ],
                fill,
                Stroke::NONE,
            ));
            if outgoing {
                corners.se = 4;
            } else {
                corners.sw = 4;
            }
        }
        if !isolated {
            if outgoing {
                t.outgoing_rect(p, r, corners);
            } else {
                p.rect_filled(r, corners, fill);
            }
        }
        if !t.dark && !isolated {
            p.rect_stroke(
                r,
                corners,
                Stroke::new(0.7, alpha(t.dim, 25)),
                StrokeKind::Inside,
            );
        }
    }
    pub(super) fn paint(
        &self,
        ui: &mut Ui,
        paint: RowPaint<'_>,
        b: &Bubble,
        m: &Message,
        row: RowContent<'_>,
    ) -> Option<Action> {
        let RowPaint {
            colors,
            chats,
            audio,
            p,
            images,
            track,
            y,
            highlight,
        } = paint;
        let RowContent {
            items,
            selected: selection,
            revisions,
            view,
        } = row;
        let selected = selection.contains(&m.id);
        let t = self.t;
        let prefs = self.prefs;
        if let Some(label) = &b.date {
            date_badge(p, pos2(track.center().x, y + 23.), label, t);
        }
        if b.unread {
            let c = pos2(track.center().x, y + b.top - 19.);
            let label = "Непрочитанные сообщения";
            let g = p.layout_no_wrap(label.into(), bold(12.5), t.accent);
            let half = g.size().x * 0.5 + 15.;
            let stroke = Stroke::new(1., alpha(t.accent, 111));
            if track.width() > 2. * half {
                p.hline(track.left()..=c.x - half, c.y, stroke);
                p.hline(c.x + half..=track.right(), c.y, stroke);
            }
            p.galley(c - g.size() * 0.5, g, t.accent);
        }
        let x = if m.service {
            track.center().x - b.size.x / 2.
        } else if m.outgoing {
            track.right() - b.size.x
        } else {
            track.left()
        };
        let r = Rect::from_min_size(pos2(x, y + b.top), b.size);
        if m.service {
            if !prefs.streamer && self.chat.forum && m.id > 0 && m.thread == Some(m.id) {
                let hover = hit(ui, ("open-created-topic", m.chat, m.id), r)
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text("Перейти в тему");
                p.rect_filled(
                    r,
                    16,
                    alpha(if hover.hovered() { t.hover } else { t.surface }, 242),
                );
                if let Some(g) = &b.text {
                    p.galley(r.center() - g.size() * 0.5, g.clone(), t.accent);
                }
                return hover.clicked().then_some(Action::OpenTopic(m.id));
            }
            if !prefs.streamer
                && m.meta.wallpaper.is_some()
                && !m.outgoing
                && m.chat > 0
                && m.id > 0
            {
                let res = hit(ui, ("view-wallpaper", m.chat, m.id), r);
                let bg = if res.hovered() { t.hover } else { t.surface };
                p.rect_filled(r, 16, alpha(bg, 242));
                if let Some(g) = &b.text {
                    p.galley(r.center() - g.size() * 0.5, g.clone(), t.accent);
                }
                if res
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text("Открыть предпросмотр фона")
                    .clicked()
                {
                    return Some(Action::Wallpaper(m.id));
                }
                return None;
            }
            p.rect_filled(r, 16, alpha(t.surface, 212));
            if let Some(g) = &b.text {
                p.galley(r.center() - g.size() * 0.5, g.clone(), t.soft);
            }
            return None;
        }
        if selected && items.len() == 1 || highlight > 0. {
            let stripe = xy(
                track.left() - 9.,
                r.top() - 1.,
                track.width() + 18.,
                r.height() + 3.,
            );
            p.rect_filled(
                stripe,
                15,
                alpha(
                    t.accent,
                    if selected {
                        58
                    } else {
                        (highlight * 60.) as u8
                    },
                ),
            );
        }
        let response = ui.interact(
            r,
            ui.scope_id().with(("msg", m.chat, m.id)),
            Sense::click_and_drag(),
        );
        let isolated = ((matches!(m.media.kind, MediaKind::Sticker | MediaKind::Round)
            && b.text.is_none())
            || (b.large_emoji && b.reactions.is_empty()))
            && !b.spoiler
            && !prefs.streamer
            && !m.media.expiring
            && b.reply.is_none()
            && !b.author
            && !b.forward
            && !m.comments
            && m.meta.buttons.is_none();
        let fill = if m.outgoing { t.outgoing } else { t.incoming };
        let brush = |key: ChatId, ink: Option<&PeerInk>, normal: Color32| {
            if prefs.reply_style == crate::settings::ReplyStyle::Colorful
                && !prefs.streamer
                && key != 0
            {
                let source = match chats.get(&key) {
                    Some(c) => c.ink(false),
                    None => ink,
                };
                colors.brush(key, source, t.dark, fill)
            } else {
                accents::Brush::solid(normal)
            }
        };
        let dim = if m.outgoing && t.dark {
            rgb(0xb7d3f3)
        } else {
            t.dim
        };
        self.background(p, r, b, m.outgoing, isolated);
        let mut action = None;
        if m.comments && !prefs.streamer {
            let strip = xy(r.left(), r.bottom() + b.keyboard - 38., r.width(), 36.);
            let res = hit(ui, ("post-comments", m.id), strip);
            p.rect_filled(strip, 10, if res.hovered() { t.hover } else { t.incoming });
            icon(
                p,
                Icon::Chat,
                strip.left_center() + vec2(21., 0.),
                17.,
                t.accent,
            );
            let count = m.replies.unwrap_or(0);
            let caption = if count > 0 {
                format!("Комментарии  ·  {}", short_count(count))
            } else {
                "Комментировать".into()
            };
            line(
                p,
                strip.left_center() + vec2(38., 0.),
                strip.width() - 64.,
                caption,
                bold(13.),
                t.accent,
            );
            icon(
                p,
                Icon::Next,
                strip.right_center() - vec2(17., 0.),
                15.,
                t.accent,
            );
            if res.clicked() {
                action = Some(Action::Thread(m.id));
            }
        }
        let x = r.left() + 14.;
        let mut y = r.top() + 10.;
        let width = r.width() - 28.;
        if b.author {
            line(
                p,
                pos2(x, y + 8.),
                width,
                if prefs.streamer {
                    "Участник"
                } else {
                    &m.author
                },
                bold(13.5),
                brush(m.sender, m.ink.as_deref(), t.accent).main,
            );
            y += 21.;
        }
        if b.forward {
            line(
                p,
                pos2(x, y + 8.),
                width,
                if prefs.streamer {
                    "Переслано"
                } else {
                    &m.forward
                },
                normal(12.5),
                dim,
            );
            y += 20.;
        }
        if let Some(card) = &b.reply {
            // Resolve locally only during paint, outside the shared reply resolver.
            let retained = view.retained_reply(m, self.chat, prefs);
            let local = retained.map(|v| replies::Preview::retained(v, prefs));
            let card = local.as_ref().unwrap_or(card);
            let reply = xy(x - 4., y, width + 8., card.height(prefs));
            let normal = if m.outgoing && t.dark {
                rgb(0xaad7ff)
            } else {
                t.accent
            };
            card.paint(
                p,
                reply,
                t,
                prefs,
                brush(card.key, card.ink.as_deref(), normal),
                images,
            );
            if let Some(v) = retained {
                #[cfg(test)]
                ui.ctx()
                    .data_mut(|d| d.insert_temp(Id::unique(("local-reply", v.chat, m.id)), reply));
                if response.hovered() && ui.rect_contains_pointer(reply) {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
                if clicked_region(&response, reply) {
                    action = Some(Action::LocalCopy(v.id));
                }
            } else if let Some((target, id)) = card.target {
                if response.hovered() && ui.rect_contains_pointer(reply) {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
                if clicked_region(&response, reply) {
                    action = Some(if target == m.chat {
                        Action::Jump(id)
                    } else {
                        Action::Outside(target, id)
                    });
                }
            }
        }
        if m.media.kind != MediaKind::None {
            let rect = Rect::from_min_size(pos2(x, r.top() + b.media_y), b.media_size);
            #[cfg(test)]
            ui.ctx()
                .data_mut(|d| d.insert_temp(Id::unique(("live-attachment", m.chat, m.id)), rect));
            if b.grid.is_none() && p.clip_rect().intersects(rect) {
                view.peek.offer(&response, m, rect);
            }
            if let Some(grid) = &b.grid {
                if let Some(a) = self.tiles(
                    ui,
                    p,
                    images,
                    rect,
                    grid,
                    &mut RowContent {
                        items,
                        selected: selection,
                        revisions,
                        view,
                    },
                ) {
                    action = Some(a);
                }
            } else if prefs.streamer
                || m.media.expiring
                || (m.media.spoiler || m.media.web.is_some()) && b.spoiler
            {
                p.rect_filled(rect, 10, alpha(t.rail, 98));
                let label = if prefs.streamer {
                    "Вложение скрыто"
                } else if m.media.expiring {
                    "Временное вложение"
                } else {
                    "Открыть спойлер"
                };
                text(
                    p,
                    rect.center(),
                    Align2::CENTER_CENTER,
                    label,
                    normal(13.),
                    t.soft,
                );
            } else if m.media.kind == MediaKind::Round {
                let center = rect.center();
                let radius = rect.width() * 0.5;
                p.circle_filled(center, radius, alpha(t.rail, 132));
                let clip = images.clips.get(p, rect, m);
                let playing = clip.is_some();
                if let Some(texture) =
                    clip.or_else(|| images.get(ImageKey::Preview(m.chat, m.id), prefs.auto_photos))
                {
                    pictures::round(p, rect, &texture);
                }
                let hot = response.hovered()
                    && ui.input(|i| {
                        i.pointer
                            .hover_pos()
                            .is_some_and(|pos| pos.distance(center) <= radius)
                    });
                if hot {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
                if !playing || hot {
                    p.circle_filled(
                        center,
                        if hot { 26. } else { 23. },
                        alpha(Color32::BLACK, if hot { 150 } else { 105 }),
                    );
                    icon(p, Icon::Play, center, 23., Color32::WHITE);
                }
                if let Some(sec) = m.media.seconds {
                    let unread = m.attention.playback;
                    let mid = center + vec2(0., radius - 23.);
                    p.rect_filled(
                        centered(mid, if unread { 60. } else { 49. }, 22.),
                        11,
                        alpha(Color32::BLACK, 142),
                    );
                    text(
                        p,
                        mid - vec2(if unread { 6. } else { 0. }, 0.),
                        Align2::CENTER_CENTER,
                        format!("{}:{:02}", sec / 60, sec % 60),
                        bold(12.),
                        Color32::WHITE,
                    );
                    if unread {
                        p.circle_filled(mid + vec2(18., 0.), 3., Color32::WHITE);
                    }
                }
                if response.clicked()
                    && response
                        .interact_pointer_pos()
                        .is_some_and(|pos| pos.distance(center) <= radius)
                {
                    action = Some(Action::Movie(m.id));
                }
            } else if let (Some(card), Some(page)) = (&b.web, &m.media.web) {
                let hot =
                    !page.url.is_empty() && response.hovered() && ui.rect_contains_pointer(rect);
                if hot {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
                let texture = page.photo.filter(|_| card.wants_image()).and_then(|photo| {
                    images.get(ImageKey::Web(m.chat, m.id, photo), prefs.auto_photos)
                });
                let mut web = web::theme(t, m.outgoing);
                let style = brush(m.sender, m.ink.as_deref(), web.accent);
                web.accent = style.main;
                style.decor(p, rect, images, prefs.auto_photos);
                card.paint(p, rect, web, hot, texture.as_ref(), style);
                if !page.url.is_empty() && clicked_region(&response, rect) {
                    action = Some(Action::Link(page.url.clone()));
                }
            } else if matches!(m.media.kind, MediaKind::Voice | MediaKind::Music) {
                let wave = audio.preview(p, rect, m, t, dim);
                if clicked_region(&response, rect) {
                    action = Some(
                        if let Some(track) = wave
                            && let Some(at) = response.interact_pointer_pos()
                            && track.expand(3.).contains(at)
                        {
                            Action::Scrub(m.id, (at.x - track.left()) / track.width())
                        } else {
                            Action::Listen(m.id)
                        },
                    );
                }
            } else if let Some(survey) = &m.media.survey {
                super::super::interactive::poll_preview(p, rect, survey, t, dim);
                if clicked_region(&response, rect) {
                    action = Some(Action::Poll(m.id));
                }
            } else {
                let visual = matches!(
                    m.media.kind,
                    MediaKind::Photo | MediaKind::Animation | MediaKind::Video | MediaKind::Sticker
                );
                let key = ImageKey::Preview(m.chat, m.id);
                if visual {
                    if m.media.kind != MediaKind::Sticker {
                        p.rect_filled(rect, 10, alpha(t.rail, 80));
                    }
                    let animation = m.media.animation_id().and_then(|doc| {
                        images.animations.get(
                            ui.ctx(),
                            doc,
                            crate::telegram::StickerSource::Message(m.chat, m.id),
                        )
                    });
                    let clip = images.clips.get(p, rect, m);
                    let playing = clip.is_some();
                    if let Some(frame) = clip {
                        pictures::picture(p, rect, &frame, 10, true);
                    } else if let Some(handle) = animation {
                        pictures::picture(p, pictures::fit(rect, &handle), &handle, 0, false);
                    } else if let Some(id) = m.media.sample_sticker {
                        super::super::stickers::demo::paint(p, rect, id);
                    } else if let Some(handle) = images.get(key, prefs.auto_photos) {
                        if m.media.kind == MediaKind::Sticker {
                            pictures::picture(p, pictures::fit(rect, &handle), &handle, 2, false);
                        } else {
                            pictures::picture(p, rect, &handle, 10, true);
                        }
                    } else {
                        icon(p, Icon::Image, rect.center(), 36., dim);
                    }
                    if playing {
                        let at = rect.left_top() + vec2(25., 19.);
                        if m.media.kind == MediaKind::Animation {
                            p.rect_filled(centered(at, 36., 21.), 10, alpha(Color32::BLACK, 140));
                            text(
                                p,
                                at,
                                Align2::CENTER_CENTER,
                                "GIF",
                                bold(12.),
                                Color32::WHITE,
                            );
                        } else {
                            let c = at - vec2(5., 0.);
                            p.circle_filled(c, 12., alpha(Color32::BLACK, 143));
                            icon(p, Icon::Mute, c, 14., Color32::WHITE);
                        }
                        if response.hovered() && ui.rect_contains_pointer(rect) {
                            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                        }
                    } else if matches!(m.media.kind, MediaKind::Video | MediaKind::Animation) {
                        p.circle_filled(rect.center(), 22., alpha(Color32::BLACK, 118));
                        icon(p, Icon::Play, rect.center(), 22., Color32::WHITE);
                    }
                } else {
                    p.rect_filled(rect, 10, alpha(t.rail, 79));
                    let center = rect.left_center() + vec2(28., 0.);
                    p.circle_filled(center, 19., if t.dark { t.action } else { t.selected });
                    let glyph = match m.media.kind {
                        MediaKind::Web => Icon::Link,
                        MediaKind::Voice => Icon::Mic,
                        MediaKind::Music => Icon::Volume,
                        MediaKind::Contact => Icon::User,
                        MediaKind::File => Icon::Download,
                        _ => Icon::File,
                    };
                    icon(
                        p,
                        glyph,
                        center,
                        19.,
                        if t.dark { Color32::WHITE } else { t.action },
                    );
                    line(
                        p,
                        center + vec2(29., -8.),
                        rect.width() - 67.,
                        m.media.label(),
                        bold(13.),
                        t.text,
                    );
                    let details = if let Some(sec) = m.media.seconds {
                        format!("{} · {}:{:02}", m.media.kind.label(), sec / 60, sec % 60)
                    } else if m.media.size > 0 {
                        m.media.size_text()
                    } else {
                        m.media.kind.label().into()
                    };
                    line(
                        p,
                        center + vec2(29., 10.),
                        rect.width() - 67.,
                        details,
                        normal(12.),
                        dim,
                    );
                }
                if clicked_region(&response, rect) {
                    if m.media.kind == MediaKind::Sticker && !m.media.expiring {
                        action = Some(Action::StickerPack(m.id));
                    } else if m.media.kind == MediaKind::Photo {
                        action = Some(Action::Photo(m.id));
                    } else if matches!(m.media.kind, MediaKind::Video | MediaKind::Animation) {
                        action = Some(Action::Movie(m.id));
                    } else if m.media.is_file() {
                        action = Some(Action::Save(m.id));
                    }
                }
            }
        }
        if let Some(board) = &m.meta.buttons
            && b.keyboard > 0.
            && let Some(key) = super::super::interactive::bot_buttons(ui, p, r, board, m.id, t)
        {
            action = Some(Action::Bot(m.id, key));
        }
        if let Some((at, tag, original)) = b.language {
            let button = xy(x, r.top() + at, width, 21.);
            #[cfg(test)]
            ui.ctx()
                .data_mut(|d| d.insert_temp(Id::unique(("translation-switch", m.id)), button));
            let hot = response.hovered() && ui.rect_contains_pointer(button);
            let color = if m.outgoing && t.dark {
                rgb(0xc1e2ff)
            } else {
                t.accent
            };
            if hot {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                p.rect_filled(button.expand2(vec2(4., 0.)), 5, alpha(color, 20));
                response.clone().on_hover_text(if original {
                    "Показать перевод"
                } else {
                    "Показать оригинал"
                });
            }
            icon(
                p,
                Icon::Language,
                button.left_center() + vec2(8., 0.),
                16.,
                color,
            );
            let caption = if original {
                "Оригинал".to_string()
            } else {
                format!("Перевод · {}", tag.to_ascii_uppercase())
            };
            line(
                p,
                button.left_center() + vec2(21., 0.),
                width - 40.,
                &caption,
                bold(12.5),
                color,
            );
            icon(
                p,
                Icon::Refresh,
                button.right_center() - vec2(8., 0.),
                14.,
                color,
            );
            if clicked_region(&response, button) {
                action = Some(Action::FlipTranslation(m.id));
            }
        }
        if let Some(g) = &b.text {
            let pos = pos2(x, r.top() + b.text_y);
            let bounds = Rect::from_min_size(pos, g.size());
            #[cfg(test)]
            for (span, target) in &b.links {
                if let rich::Destination::Cue(cue) = target {
                    let mut at = egui::text::CCursor::new(span.start);
                    at.prefer_next_row = true;
                    let point = pos + g.pos_from_cursor(at).center().to_vec2() + vec2(2., 0.);
                    ui.ctx().data_mut(|d| {
                        d.insert_temp(Id::unique(("cue-point", m.id, cue.ms)), point)
                    });
                }
            }
            if !b.links.is_empty()
                && !response.dragged()
                && let Some(pt) = response
                    .hover_pos()
                    .or_else(|| response.interact_pointer_pos())
                && bounds.contains(pt)
                && let Some(at) = under_pointer(g, pt - pos)
                && let Some((_, target)) = b.links.iter().find(|(range, _)| range.contains(&at))
            {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                if let rich::Destination::Cue(cue) = target {
                    response
                        .clone()
                        .on_hover_text(format!("Воспроизвести с {}", movies::mmss(cue.ms)));
                }
                if response.clicked() {
                    action = Some(match target {
                        rich::Destination::Url(url) => Action::Link(url.clone()),
                        rich::Destination::Cue(cue) => Action::Time(*cue),
                    });
                }
            }
            if let Some(click) = response.interact_pointer_pos()
                && bounds.contains(click)
            {
                let cursor = g.cursor_from_pos(click - pos).index.0;
                if response.drag_started()
                    && m.can_export()
                    && !self.chat.protected
                    && !prefs.streamer
                {
                    let a = ui.input(|i| i.pointer.press_origin()).unwrap_or(click);
                    view.drag = Some((m.id, g.cursor_from_pos(a - pos).index.0, cursor));
                    view.selection = None;
                }
                if response.dragged()
                    && let Some((id, _, end)) = view.drag.as_mut()
                    && *id == m.id
                {
                    *end = cursor;
                }
            }
            if let Some((id, a, b)) = view.drag
                && id == m.id
            {
                let lo = a.min(b);
                let hi = a.max(b);
                if lo != hi {
                    let sel: String = g.text().chars().skip(lo).take(hi - lo).collect();
                    view.selection = Some(sel);
                    let start = g.pos_from_cursor(egui::text::CCursor::new(lo));
                    let end = g.pos_from_cursor(egui::text::CCursor::new(hi));
                    for row in &g.rows {
                        let rect = row.rect();
                        if rect.center().y < start.top() || rect.center().y > end.bottom() {
                            continue;
                        }
                        let x0 = if rect.contains(pos2(rect.center().x, start.center().y)) {
                            start.left()
                        } else {
                            rect.left()
                        };
                        let x1 = if rect.contains(pos2(rect.center().x, end.center().y)) {
                            end.left()
                        } else {
                            rect.right()
                        };
                        p.rect_filled(
                            xy(pos.x + x0, pos.y + rect.top(), x1 - x0, rect.height()),
                            1,
                            alpha(t.accent, 100),
                        );
                    }
                }
            }
            p.galley(pos, g.clone(), t.text);
            images.paint_inline(p, pos, g, &b.inline, prefs, t.text);
        }
        if !b.reactions.is_empty() {
            let mut left = x;
            let top = r.top() + b.reactions_y;
            for (label, emoji, w, chosen) in &b.reactions {
                let chip = xy(left, top, *w, 24.);
                p.rect_filled(
                    chip,
                    12,
                    if *chosen {
                        alpha(t.accent, 85)
                    } else {
                        alpha(t.rail, 105)
                    },
                );
                if let ReactionKey::Custom(doc) = emoji {
                    let at = chip.left_center() + vec2(15., 0.);
                    if !images.draw_emoji(p, centered(at, 18., 18.), *doc, t.text, prefs) {
                        text(
                            p,
                            at,
                            Align2::CENTER_CENTER,
                            images.emoji_alt(*doc).unwrap_or("✦"),
                            normal(14.),
                            t.text,
                        );
                    }
                    if let Some((_, count)) = label.text().split_once(' ') {
                        text(
                            p,
                            chip.right_center() - vec2(7., 0.),
                            Align2::RIGHT_CENTER,
                            count,
                            normal(13.),
                            t.text,
                        );
                    }
                } else {
                    p.galley(chip.center() - label.size() * 0.5, label.clone(), t.text);
                }
                if clicked_region(&response, chip) && emoji.ordinary() {
                    action = Some(Action::React(m.id, emoji.clone()));
                }
                left += w + 5.;
            }
        }
        let stamp = r.right_bottom() - vec2(13., 18.);
        if isolated {
            p.rect_filled(
                centered(
                    stamp - vec2(b.time_width * 0.5, 0.),
                    b.time_width + 14.,
                    20.,
                ),
                10,
                alpha(rgb(0x10192a), if t.dark { 150 } else { 107 }),
            );
        }
        let color = if m.failed {
            t.red
        } else if isolated {
            Color32::WHITE
        } else {
            dim
        };
        let shift = if m.outgoing { 21. } else { 0. };
        let mut start = pos2((stamp.x - b.time_width).max(x), stamp.y);
        let mut space = b.time_width.min(width) - shift + 1.;
        let mut played = false;
        if let Some(effect) = b.effect {
            let slot = centered(start + vec2(9., 0.), 19., 19.);
            if !prefs.streamer {
                images.effect_icon(p, slot, effect, color, prefs);
                let click = selection.is_empty()
                    && !ui.input(|s| s.modifiers.command)
                    && clicked_region(&response, slot.expand(2.));
                if m.meta.pending.is_none() && p.clip_rect().intersects(slot) {
                    if response
                        .hover_pos()
                        .is_some_and(|pos| slot.expand(2.).contains(pos))
                    {
                        p.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    }
                    played = click;
                    images.effects.stamp(m, effect, slot.center(), p, click);
                }
            }
            start.x += 22.;
            space -= 22.;
        }
        if let Some(info) = &b.extra {
            info.paint(p, start, color);
            start.x += info.width();
            space -= info.width();
        }
        line(p, start, space, &b.time, normal(11.), color);
        if m.outgoing {
            let g = if m.failed {
                Icon::Info
            } else if m.meta.pending.is_some() {
                Icon::Clock
            } else if self.chat.read_out >= items.last().unwrap().id
                || self.chat.kind == Kind::Saved
            {
                Icon::DoubleCheck
            } else {
                Icon::Check
            };
            icon(p, g, stamp - vec2(7., 0.), 15., color);
        }
        if response.clicked() {
            view.drag = None;
            view.selection = None;
            if m.meta.pending.is_none()
                && (!selection.is_empty() || ui.input(|i| i.modifiers.command))
            {
                action = Some(Action::Select(m.id));
            } else if !played && b.spoiler && !prefs.streamer && action.is_none() {
                action = Some(Action::Reveal(m.id));
            } else if m.failed
                && let Some(ticket) = m.meta.pending
            {
                action = Some(Action::Retry(ticket));
            }
        }
        if !played && response.double_clicked() && m.meta.pending.is_none() && action.is_none() {
            action = Some(Action::QuickReact(m.id));
        }
        response.context_menu(|ui| {
            let selection = b.language.is_none_or(|(_, _, original)| original)
                && view.drag.is_some_and(|(id, x, y)| id == m.id && x != y)
                && view.selection.is_some();
            if let Some(a) =
                interactions::context_menu(ui, m, self.chat, prefs, selected, selection, revisions)
            {
                action = Some(a);
            }
        });
        action
    }
}
pub(super) fn clicked_region(res: &Response, rect: Rect) -> bool {
    res.clicked()
        && res
            .interact_pointer_pos()
            .is_some_and(|pos| rect.contains(pos))
}

#[test]
fn timecode_hit_test_keeps_last_digit_and_rejects_trailing_whitespace() {
    let ctx = Context::default();
    let mut out = ctx.run_ui(RawInput::default(), |ui| {
        let g = ui.painter().layout_no_wrap(
            "Я 2:01\nA much longer line".into(),
            normal(16.),
            Color32::WHITE,
        );
        let row = &g.rows[0];
        let last = row.glyphs.last().unwrap().logical_rect();
        let at = vec2(row.pos.x + last.right() - 0.35, row.rect().center().y);
        assert_eq!(under_pointer(&g, at), Some(5));
        assert_eq!(under_pointer(&g, at + vec2(7., 0.)), None);
        let row = &g.rows[1];
        let at = vec2(
            row.pos.x + row.glyphs[0].logical_rect().center().x,
            row.rect().center().y,
        );
        assert_eq!(under_pointer(&g, at), Some(7));
    });
    out.textures_delta.clear();
}
