use super::*;
use unicode_segmentation::UnicodeSegmentation;

// The changed section is bounded by the common grapheme prefix and suffix.
// Never split a skin-tone modifier, ZWJ sequence, flag or accent in a label.
fn span(old: &str, new: &str) -> std::ops::Range<usize> {
    let start = old
        .graphemes(true)
        .zip(new.graphemes(true))
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len())
        .sum::<usize>();
    let tail = old[start..]
        .graphemes(true)
        .rev()
        .zip(new[start..].graphemes(true).rev())
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len())
        .sum::<usize>();
    start..old.len() - tail
}

/// Split around unchanged words inside the modified range. Bound the
/// alignment table: huge pasted texts still use the linear outer span.
fn differences(body: &str, other: &str) -> Vec<std::ops::Range<usize>> {
    let left = span(body, other);
    if left.is_empty() {
        return Vec::new();
    }
    let right = span(other, body);
    let tokens = |s: &str| {
        let mut out = Vec::<std::ops::Range<usize>>::new();
        let mut word = false;
        for (start, g) in s.grapheme_indices(true) {
            let next = g.chars().next().is_some_and(char::is_alphanumeric);
            let end = start + g.len();
            if word && next {
                out.last_mut().unwrap().end = end
            } else {
                out.push(start..end);
            }
            if out.len() > 144 {
                break;
            }
            word = next;
        }
        out
    };
    let (a, b) = (&body[left.clone()], &other[right]);
    let (xs, ys) = (tokens(a), tokens(b));
    if xs.len() > 144 || ys.len() > 144 || xs.len() < 2 || ys.is_empty() {
        return std::iter::once(left).collect();
    }
    let width = ys.len() + 1;
    let mut table = vec![0u16; (xs.len() + 1) * width];
    for (x, src) in xs.iter().enumerate().rev() {
        for (y, dst) in ys.iter().enumerate().rev() {
            let i = x * width + y;
            table[i] = if a[src.clone()] == b[dst.clone()] {
                1 + table[i + width + 1]
            } else {
                table[i + 1].max(table[i + width])
            };
        }
    }
    let mut result = Vec::new();
    let (mut x, mut y, mut from, mut there) = (0, 0, 0, 0);
    let mut emit = |l: std::ops::Range<usize>, r: std::ops::Range<usize>| {
        if !l.is_empty() {
            let offset = l.start + left.start;
            let h = span(&a[l], &b[r]);
            if !h.is_empty() {
                result.push(offset + h.start..offset + h.end);
            }
        }
    };
    while x < xs.len() && y < ys.len() {
        let i = x * width + y;
        if a[xs[x].clone()] == b[ys[y].clone()] {
            emit(from..xs[x].start, there..ys[y].start);
            from = xs[x].end;
            there = ys[y].end;
            x += 1;
            y += 1;
        } else if table[i + width] >= table[i + 1] {
            x += 1
        } else {
            y += 1
        }
    }
    emit(from..a.len(), there..b.len());
    result
}

fn entry(
    ui: &mut Ui,
    t: Theme,
    prefs: &Prefs,
    heading: &str,
    when: i64,
    body: &str,
    (compare, latest): (&str, bool),
) {
    let tone = if latest { t.accent } else { t.dim };
    let fill = if latest {
        mix(t.surface, t.accent, 0.09)
    } else {
        t.surface
    };
    let body = if prefs.filter_zalgo {
        clean_text(body)
    } else {
        body.to_owned()
    };
    let marked = if prefs.filter_zalgo {
        differences(&body, &clean_text(compare))
    } else {
        differences(&body, compare)
    };
    let mut job = egui::text::LayoutJob::default();
    let fmt = fonts::Letters::message(prefs).format(t.text);
    let mut start = 0;
    for mark in marked {
        if mark.start > start {
            job.append(&body[start..mark.start], 0., fmt.clone());
        }
        let mut changed = fmt.clone();
        changed.background = mix(fill, if latest { t.green } else { t.red }, 0.22);
        start = mark.end;
        job.append(&body[mark], 0., changed);
    }
    if start < body.len() {
        job.append(&body[start..], 0., fmt);
    }
    egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1., t.border))
        .corner_radius(13)
        .inner_margin(13)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.), Sense::hover());
            line(
                ui.painter(),
                r.left_center(),
                r.width() - 132.,
                heading,
                bold(13.),
                tone,
            );
            text(
                ui.painter(),
                r.right_center(),
                Align2::RIGHT_CENTER,
                local_time(when).format("%d.%m.%Y   %H:%M:%S"),
                normal(11.5),
                t.dim,
            );
            ui.add_space(4.);
            ui.add(Label::new(job).wrap().selectable(false));
        });
    ui.add_space(6.);
}
impl Desk {
    pub(super) fn remember_revision(&mut self, new: &Message, prefs: &Prefs) {
        if !self.local.revisions.enabled && self.local.revisions.is_empty() {
            return;
        }
        let chat = new.chat;
        let Some(c) = self.chats.get(&chat) else {
            return;
        };
        if !Revisions::eligible(new, c) || self.timer_running(chat) {
            if self.local.revisions.forget(Some(chat), &[new.id]) {
                self.changed()
            }
            return;
        }
        if !self.local.revisions.enabled
            || self.obscured
            || prefs.streamer
            || self.storage_error
            || new.sender == self.me
            || self
                .chats
                .get(&new.sender)
                .is_some_and(|author| author.kind == Kind::Bot)
            || !self.local.accepts(new, c.kind, prefs)
        {
            return;
        }
        if let Some(old) = self.histories.get(&chat).and_then(|h| h.get(new.id))
            && self.local.accepts(old, c.kind, prefs)
            && self.local.revisions.record(old, new, c)
        {
            self.changed();
        }
    }
    pub(super) fn revision_sheet(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
        chat: ChatId,
        id: MsgId,
    ) {
        let current = self.histories.get(&chat).and_then(|h| h.get(id));
        let context = current.zip(self.chats.get(&chat)).filter(|(m, c)| {
            !prefs.streamer
                && !self.obscured
                && self.active == Some(chat)
                && m.edit_time.is_some()
                && Revisions::eligible(m, c)
                && self.local.accepts(m, c.kind, prefs)
                && !self.timer_running(chat)
        });
        let Some((m, c)) = context else {
            line(
                ui.painter(),
                r.left_center(),
                r.width(),
                "История изменений недоступна",
                normal(14.),
                t.dim,
            );
            return;
        };
        let items = self
            .local
            .revisions
            .for_message(chat, id)
            .filter(|e| {
                e.sender == m.sender
                    && e.changed <= m.edit_time.unwrap_or(0)
                    && self
                        .local
                        .accepts_text(chat, id, e.sender, &e.body, c.kind, prefs)
            })
            .collect::<Vec<_>>();
        if items.is_empty() {
            line(
                ui.painter(),
                r.left_center(),
                r.width(),
                "Нет доступных версий",
                normal(14.),
                t.dim,
            );
            return;
        }
        let header = xy(r.left(), r.top(), r.width(), 34.);
        line(
            ui.painter(),
            header.left_center(),
            header.width() - 113.,
            format!("Предыдущих версий  ·  {}", items.len()),
            normal(13.5),
            t.soft,
        );
        if button(
            ui,
            "forget-revisions",
            xy(header.right() - 105., r.top(), 105., 34.),
            "Очистить",
            false,
            t,
        )
        .clicked()
        {
            self.sheet = Sheet::Confirm(Confirm::ClearRevisions(Some((chat, id))));
        }
        let mut panel = child(
            ui,
            ("versions", chat, id),
            xy(r.left(), r.top() + 48., r.width(), r.height() - 48.),
        );
        ScrollArea::vertical().show(&mut panel, |ui| {
            entry(
                ui,
                t,
                prefs,
                "Сейчас",
                m.edit_time.unwrap_or(m.time),
                &m.text,
                (&items[0].body, true),
            );
            let mut newer = m.text.as_str();
            for v in items {
                entry(
                    ui,
                    t,
                    prefs,
                    if v.edited {
                        "До правки"
                    } else {
                        "Исходный текст"
                    },
                    v.time,
                    &v.body,
                    (newer, false),
                );
                newer = &v.body;
            }
            ui.add(
                Label::new(
                    RichText::new("Здесь видны только версии, полученные на этом компьютере.")
                        .size(12.5)
                        .color(t.dim),
                )
                .wrap()
                .selectable(false),
            );
        });
    }
}
#[cfg(test)]
mod tests {
    use super::{differences, span};
    #[test]
    fn disjoint_changes_skip_unchanged_words_and_keep_full_clusters() {
        let left = "Пойдём в кафе после уроков в 16:30? 🙌🏻";
        let right = "Пойдём в парк после уроков в 16:45? 🙌🏽";
        let parts = differences(left, right);
        assert_eq!(
            parts.iter().map(|v| &left[v.clone()]).collect::<Vec<_>>(),
            ["кафе", "30", "🙌🏻"]
        );
        assert!(differences("привет", "привет!").is_empty());
        let long = "👋🏻 ".repeat(810);
        let rest = "🎁 ".repeat(800);
        assert_eq!(differences(&long, &rest).len(), 1);
    }
    #[test]
    fn revision_diff_always_preserves_complete_graphemes() {
        for (old, new, changed) in [
            ("👋🏻 привет", "👋🏿 привет", "👋🏻"),
            ("с 🇰🇿!", "с 🇰🇬!", "🇰🇿"),
            ("завтра к 13:40", "завтра к 15:40", "3"),
            ("ааа", "аа", "а"),
            ("вода", "водопад", "а"),
            ("ёжик", "ёжик!", ""),
            ("План", "Без плана", "План"),
        ] {
            assert_eq!(&old[span(old, new)], changed)
        }
    }
}
