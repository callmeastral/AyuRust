//! Keep a partially typed query away from network searches by default.
//! Even after opting in, paste, preedit events, focus changes and navigation
//! must never trigger a delayed request.
use super::*;

const QUIET: f64 = 0.5;

#[derive(Default)]
pub(super) struct Delay(Option<(Id, Id, f64)>);

impl Delay {
    pub(super) fn clear(&mut self) {
        self.0 = None;
    }

    pub(super) fn waiting(&self) -> bool {
        self.0.is_some()
    }

    /// Only an edit from this focused field can start the timer. A request
    /// cannot survive a tab change or be carried to a different input.
    pub(super) fn submit(&mut self, input: &Response, value: &str, allow: bool) -> bool {
        if !allow || !input.has_focus() || !input.enabled() {
            self.clear();
            return false;
        }
        let ctx = &input.ctx;
        let (time, active, typed, interrupted) = ctx.input(|i| {
            let mut typed = false;
            let mut interrupted = false;
            for event in &i.raw.events {
                match event {
                    Event::Ime(ImeEvent::Preedit { .. }) => interrupted = true,
                    Event::Ime(ImeEvent::Commit(s)) if !s.is_empty() => {
                        interrupted = false;
                        typed = true;
                    }
                    Event::Text(s) if !s.is_empty() => typed = true,
                    Event::Key {
                        key: Key::Backspace | Key::Delete,
                        pressed: true,
                        ..
                    } => typed = true,
                    Event::Paste(_) | Event::Cut => return (i.time, false, false, true),
                    _ => {}
                }
            }
            (
                i.time,
                i.focused && !i.pointer.any_down(),
                typed,
                interrupted,
            )
        });
        if !active || interrupted {
            self.clear();
            return false;
        }
        let trimmed = value.trim();
        if input.changed() {
            self.clear();
            if !typed || trimmed.is_empty() {
                return false;
            }
            if trimmed.chars().nth(1).is_none() && crate::ui::emoji::find(trimmed).is_none() {
                return false;
            }
            self.0 = Some((input.id, Id::unique(trimmed), time + QUIET));
        }
        let Some((id, fingerprint, due)) = self.0 else {
            return false;
        };
        if id != input.id || fingerprint != Id::unique(trimmed) || due > time + QUIET + 0.01 {
            self.clear();
            return false;
        }
        if due <= time {
            self.clear();
            return time - due <= 1.5;
        }
        ctx.request_repaint_after_secs((due - time) as f32);
        false
    }
}

pub(super) fn limit(text: &mut String) {
    if let Some((n, _)) = text.char_indices().nth(100) {
        text.truncate(n);
    }
}

pub(super) fn destination(query: &str, gifs: bool, emojis: bool) -> Shelf {
    let query = query.trim();
    match (query.is_empty(), gifs, emojis) {
        (true, true, _) => Shelf::SavedGifs,
        (true, _, true) => Shelf::Emoji,
        (true, _, _) => Shelf::Recent,
        (false, true, _) => Shelf::FindGifs(GifQuery {
            query: query.into(),
            ..Default::default()
        }),
        _ => Shelf::Search {
            query: query.into(),
            offset: 0,
            emojis,
        },
    }
}

pub(super) fn prompt(ui: &Ui, area: Rect, t: Theme, waiting: bool) {
    let roomy = area.height() > 72.;
    if roomy {
        icon(
            ui.painter(),
            Icon::Search,
            area.center() - vec2(0., 18.),
            26.,
            t.dim,
        );
    }
    if area.height() > 22. {
        center_text(
            ui.painter(),
            area.center() + vec2(0., if roomy { 14. } else { 0. }),
            area.width() - 8.,
            if waiting {
                "Поиск после паузы…"
            } else {
                "Нажмите Enter для поиска"
            },
            normal(13.),
            t.soft,
        );
    }
}
