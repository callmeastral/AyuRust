//! A small streaming substring search. Normalize Unicode one scalar at a
//! time. Keep a prefix table for the query only, never a second copy of a
//! retained message. Query storage is cleared on replacement or drop.
use zeroize::Zeroizing;

#[derive(Default)]
pub(super) struct Needle {
    pattern: Zeroizing<Vec<u32>>,
    back: Zeroizing<Vec<usize>>,
}
fn folded(value: &str) -> impl Iterator<Item = u32> + '_ {
    value.chars().flat_map(char::to_lowercase).map(|c| match c {
        'ё' => 'е' as u32,
        c if c.is_whitespace() => ' ' as u32,
        _ => c as u32,
    })
}
impl Needle {
    pub(super) fn is_empty(&self) -> bool {
        self.pattern.is_empty()
    }

    /// Returns whether the new query extends the previous one. A negative
    /// body match is still negative after an extension, even if a chat name
    /// or an attachment type can still make the row match.
    pub(super) fn replace(&mut self, value: &str) -> Option<bool> {
        if folded(value).eq(self.pattern.iter().copied()) {
            return None;
        }
        let pattern = Zeroizing::new(folded(value).collect::<Vec<_>>());
        let extends = !self.is_empty() && pattern.starts_with(&self.pattern);
        let mut back = Zeroizing::new(vec![0; pattern.len()]);
        let mut n = 0;
        for i in 1..pattern.len() {
            while n > 0 && pattern[n] != pattern[i] {
                n = back[n - 1];
            }
            if pattern[n] == pattern[i] {
                n += 1;
            }
            back[i] = n;
        }
        self.pattern = pattern;
        self.back = back;
        Some(extends)
    }

    #[inline]
    fn advance(&self, mut n: usize, val: u32) -> usize {
        while n != 0 && self.pattern[n] != val {
            n = self.back[n - 1];
        }
        n + usize::from(self.pattern[n] == val)
    }

    pub(super) fn find(&self, value: &str) -> Option<usize> {
        self.matched(value).map(|span| span.start)
    }

    // Character offsets into the original (not lowercased) string.
    pub(super) fn matched(&self, value: &str) -> Option<std::ops::Range<usize>> {
        let size = self.pattern.len();
        if size == 0 {
            return Some(0..0);
        }
        let mut matched = 0;
        let mut expanded = 0;
        for (i, c) in value.chars().enumerate() {
            let code = match c {
                'а'..='я' => c as u32,
                'А'..='Я' => c as u32 + 32,
                'Ё' | 'ё' => 'е' as u32,
                '\t'..='\r' => ' ' as u32,
                c if c.is_ascii() => c.to_ascii_lowercase() as u32,
                c if c.is_whitespace() => ' ' as u32,
                _ => {
                    for (j, lower) in c.to_lowercase().enumerate() {
                        expanded += usize::from(j > 0);
                        matched = self.advance(matched, lower as u32);
                        if matched == size {
                            return Some(start(value, i + expanded + 1 - size, expanded)..i + 1);
                        }
                    }
                    continue;
                }
            };
            matched = self.advance(matched, code);
            if matched == size {
                return Some(start(value, i + expanded + 1 - size, expanded)..i + 1);
            }
        }
        None
    }
}
/// A lowercase expansion (for example capital dotted I) need not align to
/// a source character. Resolve the start in the original message before
/// building a preview. Most text takes the constant-time path.
fn start(value: &str, offset: usize, extra: usize) -> usize {
    if extra == 0 {
        return offset;
    }
    let mut seen = 0;
    for (at, c) in value.chars().enumerate() {
        seen += c.to_lowercase().count();
        if seen > offset {
            return at;
        }
    }
    offset
}

#[cfg(test)]
mod tests {
    use super::*;

    fn expected(value: &str, query: &str) -> Option<usize> {
        let clean = |s: &str| {
            s.chars()
                .flat_map(char::to_lowercase)
                .map(|c| match c {
                    'ё' => 'е',
                    c if c.is_whitespace() => ' ',
                    other => other,
                })
                .collect::<String>()
        };
        let text = clean(value);
        let lower = clean(query);
        let pos = text.find(&lower)?;
        let folded_index = text[..pos].chars().count();
        value
            .chars()
            .enumerate()
            .flat_map(|(i, c)| c.to_lowercase().map(move |_| i))
            .nth(folded_index)
            .or(Some(0))
    }

    #[test]
    fn normalized_search_tracks_the_original_start_including_expanding_unicode() {
        let mut n = Needle::default();
        for (s, q) in [
            ("İİİİСъёмка", "съемка"),
            ("Зал\u{a0}ожидания", "зал ожидания"),
            ("İstanbul", "\u{307}sta"),
            ("İstanbul", "istanbul"),
            ("Ёж и ёлка", "ЕЖ"),
            ("Новый\tгод", "ый г"),
            ("WXYZxyzxyz", "yZxYz"),
            ("✍🏾 🤝🏻 привет!", "🤝🏻"),
            ("ВВВВВАВВВА", "ввва"),
            ("Ώρα ΣΣ", "Σ"),
            ("𝓦𝓞𝓦KELVIN", "kelvin"),
            ("", ""),
            ("a", "aaaa"),
            ("🇰🇿\x0bСтудия", "🇰🇿 Студия"),
        ] {
            n.replace(q);
            assert_eq!(n.find(s), expected(s, q), "{s:?}, {q:?}");
        }
    }
    #[test]
    fn repeated_prefixes_and_random_multilingual_queries_match_a_normalized_substring() {
        let chars = "AaBbССсъеЁёжЯяАРУüÉČĄÇГІ亀åßΩαβΣДıİ\u{307}🌃🌥️🇲🇪 \r\n\u{200d}\u{2007}\u{200b}"
            .chars()
            .collect::<Vec<_>>();
        let mut seed = 7913u32;
        let mut pick = |n| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed as usize >> 9) % n
        };
        let mut needle = Needle::default();
        for i in 0..4096 {
            let value = (0..(i % 64))
                .map(|_| chars[pick(chars.len())])
                .collect::<String>();
            let pat = if i % 3 == 0 {
                (0..(i % 8))
                    .map(|_| chars[pick(chars.len())])
                    .collect::<String>()
            } else {
                value
                    .chars()
                    .skip(pick(i % 64 + 1))
                    .take(1 + pick(10usize))
                    .collect::<String>()
            };
            needle.replace(&pat);
            assert_eq!(
                needle.find(&value),
                expected(&value, &pat),
                "{value:?} / {pat:?}"
            );
        }
        let body = "а".repeat(16_000) + "б";
        let pat = "А".repeat(127) + "Б";
        needle.replace(&pat);
        assert_eq!(needle.find(&body), Some(16_000 - 127));
    }
}
