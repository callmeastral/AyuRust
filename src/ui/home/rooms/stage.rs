//! A grid fetches only its current page. A focused tile switches the
//! subscription to a single, higher resolution stream.
use super::super::voice::video::{frame, upload};
use super::*;
use crate::voip::room::{Track, Watching};
use std::sync::Arc;

#[derive(PartialEq, Eq, Clone, Copy)]
struct FeedId(ChatId, bool);
#[derive(Clone, Copy)]
struct Entry<'a> {
    key: FeedId,
    name: &'a str,
    track: &'a Track,
}
fn sources(p: &RoomPage, unified: bool) -> impl Iterator<Item = Entry<'_>> {
    static LIVE: std::sync::LazyLock<Track> = std::sync::LazyLock::new(|| Track {
        endpoint: crate::voip::room::broadcast::UNIFIED.into(),
        layers: vec![(1, None)],
    });
    let stream = unified.then(|| Entry {
        key: FeedId(0, false),
        name: p
            .info
            .as_ref()
            .map(|v| v.title.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("Прямой эфир"),
        track: &LIVE,
    });
    stream.into_iter().chain(
        p.guests
            .iter()
            .take(if unified { 0 } else { p.guests.len() })
            .filter(|g| !g.state.mine)
            .flat_map(|g| {
                let s = &g.state;
                [(true, s.screen.as_ref()), (false, s.camera.as_ref())]
                    .into_iter()
                    .filter_map(move |(share, track)| {
                        Some(Entry {
                            key: FeedId(s.peer, share),
                            name: &g.person.title,
                            track: track?,
                        })
                    })
            }),
    )
}
struct Tile {
    key: FeedId,
    track: Track,
    texture: Option<TextureHandle>,
}
#[derive(Default)]
pub(super) struct Stage {
    focus: Option<FeedId>,
    page: usize,
    lease: Option<Watching>,
    tiles: Vec<Tile>,
    since: Option<Instant>,
}
impl Stage {
    pub(super) fn unfocus(&mut self) -> bool {
        self.focus.take().is_some()
    }
    pub fn grid() -> Self {
        Self::default()
    }
    pub fn focus(peer: ChatId, screen: bool) -> Self {
        Self {
            focus: Some(FeedId(peer, screen)),
            ..Default::default()
        }
    }
    fn follow(&mut self, rows: &[Entry<'_>], ctl: &crate::voip::room::Control) -> bool {
        if self.tiles.len() == rows.len()
            && self
                .tiles
                .iter()
                .zip(rows)
                .all(|(a, b)| a.key == b.key && &a.track == b.track)
            && self
                .lease
                .as_ref()
                .is_some_and(|w| w.views.iter().all(|v| !v.stopped()))
        {
            return true;
        }
        let tracks: Vec<_> = rows.iter().map(|r| r.track.clone()).collect();
        let Some(w) = ctl.watch(&tracks) else {
            return false;
        };
        self.lease = Some(w);
        self.since = Some(Instant::now());
        self.tiles = rows
            .iter()
            .map(|r| Tile {
                key: r.key,
                track: r.track.clone(),
                texture: None,
            })
            .collect();
        true
    }
    fn paint(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        rows: &[Entry<'_>],
        demo: bool,
        t: Theme,
        device: &camera::Device,
    ) {
        let Some(watching) = self.lease.as_ref() else {
            return;
        };
        let p = ui.painter();
        let focused = self.focus.is_some();
        let show_self = device.active() && !device.compact;
        let slots = rows.len() + usize::from(show_self);
        let delayed = self.since.is_some_and(|t| t.elapsed().as_secs() >= 8);
        for (i, ((tile, view), entry)) in self
            .tiles
            .iter_mut()
            .zip(&watching.views)
            .zip(rows)
            .enumerate()
        {
            let r = position(area, slots, i);
            p.rect_filled(r, 14, rgb(0x0b111b));
            if demo && !view.showing() {
                view.peer_camera(true, 0);
            }
            if view.showing() {
                let pic = view.take_remote().or_else(|| {
                    (demo && tile.texture.is_none()).then(|| {
                        let key = if entry.key.1 {
                            4
                        } else if entry.key.0 == 101 {
                            1
                        } else {
                            5
                        };
                        Arc::new(pictures::landscape_at(key, 800, 480))
                    })
                });
                upload(ui.ctx(), &mut tile.texture, pic, "room-video");
            } else {
                tile.texture = None;
            }
            let captioned = r.height() >= 112.;
            let img = if captioned {
                Rect::from_min_max(r.min, r.max - vec2(0., 36.))
            } else {
                r
            };
            if let Some(texture) = &tile.texture {
                frame(ui, texture, img, view.rotation(), false);
            } else {
                center_text(
                    p,
                    img.center(),
                    img.width() - 12.,
                    if delayed {
                        "Видео недоступно"
                    } else {
                        "Ждём видео…"
                    },
                    normal(13.),
                    rgb(0xb2bed1),
                );
            }
            if captioned {
                let caption = pos2(r.left() + 19., r.bottom() - 18.);
                icon(
                    p,
                    if entry.key.1 {
                        Icon::ScreenShare
                    } else {
                        Icon::VideoCall
                    },
                    caption,
                    16.,
                    rgb(0x62dfbe),
                );
                line(
                    p,
                    caption + vec2(16., 0.),
                    r.width() - 47.,
                    entry.name,
                    bold(13.),
                    Color32::WHITE,
                );
            }
            if !focused && slots > 1 {
                let select = hit(ui, ("room-tile", entry.key.0, entry.key.1), r);
                if select.hovered() {
                    p.rect_stroke(r, 14, Stroke::new(2., t.accent), StrokeKind::Inside);
                }
                if select.clicked() {
                    self.focus = Some(entry.key);
                }
                select.on_hover_text(if entry.key.1 {
                    "Развернуть демонстрацию"
                } else {
                    "Развернуть видео"
                });
            }
        }
        if show_self {
            let r = position(area, slots, rows.len());
            p.rect_filled(r, 14, rgb(0x0b111b));
            if r.height() < 112. {
                device.draw(ui, r);
            } else {
                device.draw(ui, Rect::from_min_max(r.min, r.max - vec2(0., 36.)));
                let at = pos2(r.left() + 19., r.bottom() - 18.);
                icon(p, Icon::VideoCall, at, 16., rgb(0x62dfbe));
                line(
                    p,
                    at + vec2(16., 0.),
                    r.width() - 47.,
                    "Вы",
                    bold(13.),
                    Color32::WHITE,
                );
            }
        }
        if !demo {
            ui.ctx().request_repaint_after_secs(1. / 30.);
        }
    }
}
fn position(r: Rect, n: usize, i: usize) -> Rect {
    if n <= 1 {
        return r;
    }
    let cols = if n == 2 && r.aspect_ratio() < 1.25 {
        1
    } else {
        2
    };
    let rows = n.div_ceil(cols);
    let gap = 9.;
    let w = (r.width() - (cols - 1) as f32 * gap) / cols as f32;
    let h = (r.height() - (rows - 1) as f32 * gap) / rows as f32;
    let x = if n % cols == 1 && i + 1 == n {
        (r.width() - w) / 2.
    } else {
        (i % cols) as f32 * (w + gap)
    };
    xy(r.left() + x, r.top() + (i / cols) as f32 * (h + gap), w, h)
}
impl Desk {
    pub(in crate::ui::home) fn pause_room_video(&mut self) {
        if let Some(active) = &self.rooms.live {
            active.join.control.stop_display();
            active.join.control.request_camera(false);
        }
        if let Some(v) = &mut self.rooms.view {
            v.device = Default::default();
            v.sharing.cancel();
        }
        if let Some(v) = &mut self.rooms.view {
            v.stage = None;
        }
    }
    #[cfg(test)]
    pub(in crate::ui::home) fn room_feeds(&self) -> Vec<crate::voip::VoiceControl> {
        self.rooms
            .view
            .as_ref()
            .and_then(|v| v.stage.as_ref()?.lease.as_ref())
            .map_or_else(Vec::new, |lease| lease.views.clone())
    }
    pub(in crate::ui::home) fn watching_room(&self, chat: ChatId) -> bool {
        self.rooms
            .view
            .as_ref()
            .is_some_and(|v| v.chat == chat && v.stage.is_some())
    }
}
impl View {
    pub(super) fn video_surface(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        gate: &sound::Gate,
        demo: bool,
    ) -> bool {
        let (Some(stage), Some(page), sound::Gate::Live(ctl)) = (&mut self.stage, &self.page, gate)
        else {
            return false;
        };
        let Some(info) = page.info.as_ref() else {
            return false;
        };
        if self.stale || self.mode != Mode::List || ctl.stopped() {
            return false;
        }
        let unified = ctl.unified();
        if !ctl.supports_video() {
            if !unified {
                return false;
            }
            if let Some(first) = sources(page, true).next() {
                stage.follow(&[first], ctl);
                stage.since = Some(Instant::now());
            }
            let bar = xy(
                r.left(),
                r.bottom() - gate.height(),
                r.width(),
                gate.height(),
            );
            let area = Rect::from_min_max(r.min, bar.right_top() - vec2(0., 9.));
            ui.painter().rect_filled(area, 14, rgb(0x0b111b));
            ui.place(
                centered(area.center() - vec2(0., 17.), 32., 32.),
                Spinner::new().color(rgb(0x62dfbe)),
            );
            center_text(
                ui.painter(),
                area.center() + vec2(0., 23.),
                area.width() - 16.,
                if ctl.phase() == crate::voip::room::Phase::Reconnecting {
                    "Восстановление связи…"
                } else {
                    "Ожидаем сигнал…"
                },
                normal(14.),
                Color32::WHITE,
            );
            gate.bar(ui, bar, t, info, &mut self.device, &mut self.comments);
            return true;
        }
        let participants = page;
        let total = sources(participants, unified).count();
        if total == 0 {
            return false;
        }
        let selected = stage
            .focus
            .and_then(|k| sources(participants, unified).position(|v| v.key == k));
        if stage.focus.is_some() && selected.is_none() {
            return false;
        }
        let count = if selected.is_some() {
            total
        } else {
            total.div_ceil(4)
        };
        let page = selected.unwrap_or_else(|| stage.page.min(count - 1));
        let (start, end) = if selected.is_some() {
            (page, page + 1)
        } else {
            (page * 4, (page * 4 + 4).min(total))
        };
        let mut items = sources(participants, unified).skip(start);
        let Some(first) = items.next() else {
            return false;
        };
        let mut visible = [first; 4];
        for (slot, item) in visible[1..end - start].iter_mut().zip(items) {
            *slot = item;
        }
        let rows = &visible[..end - start];
        if selected.is_some() {
            stage.page = page / 4;
        }
        if !stage.follow(rows, ctl) {
            return false;
        }
        let y = r.top() + 19.;
        if icon_button(
            ui,
            "video-back",
            pos2(r.left() + 18., y),
            Icon::Back,
            if selected.is_some() {
                "Ко всем видео"
            } else {
                "К участникам"
            },
            t,
        )
        .clicked()
        {
            if selected.is_some() {
                stage.focus = None;
                stage.page = page / 4;
                ui.ctx().request_repaint();
                return true;
            }
            return false;
        }
        let caption = if ctl.recording() {
            "Идёт запись"
        } else if unified && self.comments.open && !info.title.is_empty() {
            &info.title
        } else if unified {
            "Прямой эфир"
        } else if selected.is_none() {
            "Все видео"
        } else if rows[0].key.1 {
            "Демонстрация экрана"
        } else {
            "Камера участника"
        };
        let p = ui.painter();
        line(
            p,
            pos2(r.left() + 45., y),
            r.width() - if count > 1 { 179. } else { 48. },
            caption,
            bold(15.),
            if ctl.recording() { t.red } else { t.text },
        );
        if count > 1 {
            let at = pos2(r.right() - 62., y);
            center_text(
                p,
                at,
                61.,
                format!("{} / {count}", page + 1),
                normal(13.),
                t.soft,
            );
            let prev =
                icon_button(ui, "video-prev", at - vec2(45., 0.), Icon::Back, "Назад", t).clicked();
            let next =
                icon_button(ui, "video-next", at + vec2(45., 0.), Icon::Next, "Далее", t).clicked();
            let prev = prev
                || !self.comments.open
                    && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowLeft));
            let next = next
                || !self.comments.open
                    && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowRight));
            if prev || next {
                let dest = if next {
                    (page + 1) % count
                } else {
                    (page + count - 1) % count
                };
                if selected.is_some() {
                    stage.focus = sources(participants, unified)
                        .nth(dest)
                        .map(|entry| entry.key);
                } else {
                    stage.page = dest;
                }
            }
        }
        let bar = xy(
            r.left(),
            r.bottom() - gate.height(),
            r.width(),
            gate.height(),
        );
        self.device.compact = selected.is_some() || rows.len() >= 4;
        let canvas = Rect::from_min_max(r.min + vec2(0., 48.), bar.right_top() - vec2(0., 10.));
        let picture = self.comments.split(ui, canvas, t, participants, ctl);
        if picture.height() >= 62. {
            stage.paint(ui, picture, rows, demo, t, &self.device);
            self.comments.bubbles(ui, picture, participants, ctl);
        }
        gate.bar(ui, bar, t, info, &mut self.device, &mut self.comments);
        true
    }
}
