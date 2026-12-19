use super::*;
/// Return base glyphs in AyuGram order. A literal query can also select a
/// specific skin tone, without silently replacing it with the base form.
pub fn search(needle: &str, category: Option<u8>) -> Vec<usize> {
    let normalized = needle
        .trim_matches(|c: char| c.is_whitespace() || c == ':')
        .chars()
        .take(80)
        .collect::<String>()
        .to_lowercase()
        .replace('ё', "е");
    if let Some(id) = find(&normalized) {
        return vec![id];
    }
    let terms: Vec<_> = normalized.split_whitespace().take(8).collect();
    // Common conversational uses should come before anatomy, flags and
    // secondary keyword matches (for example "сердце" and "heart").
    let common = match normalized.as_str() {
        "сердце" | "сердечко" | "любовь" | "heart" | "love" => Some("❤️"),
        "смех" | "смешно" | "ахах" | "лол" | "lol" | "laugh" => Some("😂"),
        "огонь" | "fire" => Some("🔥"),
        "кот" | "котик" | "cat" => Some("🐱"),
        "лайк" | "like" | "thumbsup" => Some("👍"),
        "спасибо" | "thank you" => Some("🙏"),
        _ => None,
    }
    .and_then(find);
    let mut ranks: [Vec<usize>; 3] = Default::default();
    for (i, e) in entries().iter().enumerate() {
        if e.category > 7 {
            continue;
        }
        let class = if terms.is_empty() {
            if category.is_some_and(|cat| cat != e.category) {
                continue;
            }
            0
        } else if e.words.starts_with(&normalized) {
            0
        } else if e.words.split_whitespace().any(|w| w == normalized) {
            1
        } else if terms.iter().all(|w| e.words.contains(w)) {
            2
        } else {
            continue;
        };
        ranks[class].push(i);
    }
    common
        .into_iter()
        .chain(ranks.into_iter().flatten().filter(|i| Some(*i) != common))
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_keyword_search_accepts_russian_english_and_literal_variants() {
        for (q, s) in [
            ("красное сердце", "❤️"),
            ("КОТИК", "🐱"),
            ("слёзы", "😂"),
            (":rocket:", "🚀"),
            ("собачка", "🐶"),
            ("🇰🇿", "🇰🇿"),
            ("👍🏼", "👍🏼"),
            ("🫱🏽‍🫲🏻", "🫱🏽‍🫲🏻"),
        ] {
            let found = search(q, None);
            assert!(found.contains(&find(s).unwrap()), "{q}");
        }
        assert_eq!(search("👍🏼", None).len(), 1);
        assert_eq!(search("сердце", None).first().copied(), find("❤️"));
        assert_eq!(
            search(":heart:", None)
                .iter()
                .filter(|&&v| Some(v) == find("❤️"))
                .count(),
            1
        );
        assert_eq!(search("", None).len(), 1896);
        assert!(search("кот", Some(4)).contains(&find("🐱").unwrap()));
        assert!(
            search("", Some(7))
                .iter()
                .all(|&i| entries()[i].category == 7)
        );
    }
}
