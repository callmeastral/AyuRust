//! Pure Unicode catalog shared by the renderer, composer and sticker search.
//! No bitmap data or user state is needed to identify a grapheme.
use std::{collections::HashMap, sync::OnceLock};
pub(crate) const COUNT: usize = 3736;
pub(crate) const DEFAULTS: &[&str] = &[
    "😀", "😁", "😂", "😊", "😍", "😎", "😅", "🥰", "🙂", "😉", "🤔", "🙃", "😌", "🥳", "😢", "😭",
    "😮", "🤗", "😴", "😇", "🤩", "🙈", "😬", "😏", "💙", "❤", "💕", "💔", "💜", "🖤", "💛", "💚",
    "👍", "👎", "👏", "👋", "🙏", "💪", "👌", "✌", "🔥", "🎉", "✨", "⭐", "💡", "💯", "☀", "🌙",
    "🌿", "🌸", "🌊", "🌈", "🐱", "🐶", "🍀", "🐾", "☕", "🍕", "🍰", "🍎", "⚡", "🎵", "📷", "🚀",
];
const DATA: &str = include_str!("../assets/ayu-emoji.txt");

#[derive(Clone, Copy)]
pub struct Entry {
    pub value: &'static str,
    pub category: u8,
    pub name: &'static str,
    pub words: &'static str,
    pub variants: u8,
    pub(crate) base: usize,
}
struct Catalog {
    entries: Vec<Entry>,
    index: HashMap<String, usize>,
}
fn catalog() -> &'static Catalog {
    static ALL: OnceLock<Catalog> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut entries: Vec<Entry> = Vec::with_capacity(COUNT);
        let mut index = HashMap::with_capacity(COUNT + 512);
        let mut base = 0;
        for line in DATA.lines() {
            let mut cols = line.split('\t');
            let value = cols.next().unwrap();
            let id = entries.len();
            index.insert(value.to_owned(), id);
            if value.contains('\u{fe0f}') {
                index.insert(value.replace('\u{fe0f}', ""), id);
            }
            let entry = if let Some(category) = cols.next() {
                base = id;
                Entry {
                    value,
                    category: category.parse().unwrap(),
                    name: cols.next().unwrap(),
                    words: cols.next().unwrap(),
                    variants: 0,
                    base,
                }
            } else {
                entries[base].variants += 1;
                Entry {
                    value,
                    variants: 0,
                    category: u8::MAX,
                    ..entries[base]
                }
            };
            entries.push(entry);
        }
        assert_eq!(entries.len(), COUNT);
        // Unicode accepts a long ZWJ spelling for identical hand tones too.
        for (single, left, right) in [
            ('🤝', '🫱', '🫲'),
            ('👫', '👩', '👨'),
            ('👭', '👩', '👩'),
            ('👬', '👨', '👨'),
        ] {
            for tone in '🏻'..='🏿' {
                let mid = if single == '🤝' {
                    "\u{200d}"
                } else {
                    "\u{200d}🤝\u{200d}"
                };
                if let Some(&id) = index.get(&format!("{single}{tone}")) {
                    index.insert(format!("{left}{tone}{mid}{right}{tone}"), id);
                }
            }
        }
        for (single, mid) in [
            ('💑', "\u{200d}❤\u{200d}"),
            ('💏', "\u{200d}❤\u{200d}💋\u{200d}"),
        ] {
            for tone in '🏻'..='🏿' {
                if let Some(&id) = index.get(&format!("{single}{tone}")) {
                    index.insert(format!("🧑{tone}{mid}🧑{tone}"), id);
                }
            }
        }
        Catalog { entries, index }
    })
}
pub fn entries() -> &'static [Entry] {
    &catalog().entries
}
pub fn find(s: &str) -> Option<usize> {
    // Ordinary ASCII and Cyrillic text must not cause hash lookups.
    if s.len() < 3 || s.is_ascii() || s.len() > 64 || s.contains('\u{fe0e}') {
        return None;
    }
    let index = &catalog().index;
    index.get(s).copied().or_else(|| {
        s.contains('\u{fe0f}')
            .then(|| index.get(s.replace('\u{fe0f}', "").as_str()).copied())
            .flatten()
    })
}
pub(crate) fn graphical(s: &str) -> Option<usize> {
    // Leave text punctuation, arrows and UI symbols in their original typeface.
    if s.len() <= 3
        && matches!(
            s,
            "©" | "®"
                | "™"
                | "ℹ"
                | "‼"
                | "⁉"
                | "✔"
                | "✖"
                | "⚙"
                | "⚠"
                | "✉"
                | "✏"
                | "↔"
                | "↕"
                | "↗"
                | "↖"
                | "↘"
                | "↙"
                | "↩"
                | "↪"
                | "◀"
                | "▶"
                | "▪"
                | "▫"
                | "◼"
                | "◻"
                | "✳"
                | "✴"
                | "☑"
                | "➕"
                | "➖"
                | "♾"
        )
    {
        return None;
    }
    find(s)
}
