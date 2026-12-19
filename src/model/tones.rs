//! Persist a Unicode choice for a particular base instead of an index into
//! one release's atlas. This also covers handshakes with two different tones.
use super::Local;
use crate::emoji::{entries, find};

impl Local {
    pub(crate) fn preferred_tone(&self, base: usize) -> Option<usize> {
        let all = entries();
        let entry = all.get(base)?;
        if entry.variants == 0 || self.emoji_tones.is_empty() {
            return None;
        }
        let id = find(self.emoji_tones.get(entry.value)?)?;
        (id != base && all[id].base == base).then_some(id)
    }
    pub(crate) fn choose_tone(&mut self, id: usize) {
        let all = entries();
        let Some(entry) = all.get(id) else { return };
        let base = entry.base;
        let parent = all[base];
        if parent.variants == 0 {
            return;
        }
        if id == base {
            self.emoji_tones.remove(parent.value);
        } else {
            self.emoji_tones
                .insert(parent.value.into(), entry.value.into());
        }
        self.recent_emoji
            .retain(|v| !find(v).is_some_and(|i| all[i].base == base));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_single_and_dual_tone_has_one_parent_and_the_neutral_resets_just_that_family() {
        let mut local = Local::default();
        let all = entries();
        let mut pairs = 0;
        let mut singles = 0;
        for (i, v) in all.iter().enumerate() {
            assert_eq!(v.base == i, v.category != u8::MAX);
            if v.variants == 0 {
                continue;
            }
            match v.variants {
                5 => singles += 1,
                25 => pairs += 1,
                _ => panic!(),
            }
            for (id, child) in all
                .iter()
                .enumerate()
                .skip(i + 1)
                .take(usize::from(v.variants))
            {
                assert_eq!(child.base, i);
                local.choose_tone(id);
                assert_eq!(local.preferred_tone(i), Some(id));
                assert_eq!(local.preferred_tone(id), None);
                assert_eq!(Local::default().preferred_tone(i), None);
            }
        }
        assert!(singles > 100 && pairs > 0);
        let persisted = serde_json::to_vec(&local).unwrap();
        let mut restored: Local = serde_json::from_slice(&persisted).unwrap();
        let thumb = find("👍").unwrap();
        let pair = find("🤝").unwrap();
        assert_eq!(restored.preferred_tone(pair), Some(pair + 25));
        restored.remember_emoji("👍🏼");
        restored.remember_emoji("👋");
        restored.choose_tone(thumb);
        assert_eq!(restored.preferred_tone(thumb), None);
        assert_eq!(restored.recent_emoji, ["👋"]);
        assert_eq!(restored.preferred_tone(pair), Some(pair + 25));
        assert_eq!(local.preferred_tone(thumb), Some(thumb + 5));
    }

    #[test]
    fn old_or_stale_preferences_cannot_replace_an_emoji_with_an_unrelated_one() {
        let mut local: Local = serde_json::from_str("{}").unwrap();
        let thumb = find("👍").unwrap();
        assert!(local.emoji_tones.is_empty());
        for s in ["👋🏾", "😄", "👍", "👍👍", "", "other"] {
            local.emoji_tones.insert("👍".into(), s.into());
            assert_eq!(local.preferred_tone(thumb), None);
        }
        local.choose_tone(usize::MAX);
        assert_eq!(local.preferred_tone(usize::MAX), None);
        local.choose_tone(find("🫱🏽‍🫲🏻").unwrap());
        let same = local.preferred_tone(find("🤝").unwrap()).unwrap();
        assert_eq!(entries()[same].value, "🫱🏽‍🫲🏻");
        for id in 0..20 {
            local.remember_emoji(&format!("test{id}"))
        }
        assert_eq!(local.preferred_tone(find("🤝").unwrap()), Some(same));
    }
}
