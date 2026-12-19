//! Resolve only emoji metadata for a multi-pack message. Fetch the full set
//! after the user picks one group. This avoids one request per distinct set.
use super::*;
#[derive(PartialEq, Eq, Hash)]
enum Identity {
    Id(i64),
    Slug(String),
}
fn source(doc: &tt::Document) -> Option<(Identity, te::InputStickerSet)> {
    let set = doc.attributes.iter().find_map(|attr| match attr {
        te::DocumentAttribute::CustomEmoji(value) => Some(&value.stickerset),
        _ => None,
    })?;
    let key = match set {
        te::InputStickerSet::Id(v) if v.id != 0 => Identity::Id(v.id),
        te::InputStickerSet::ShortName(v) if by_name(v.short_name.clone()).is_ok() => {
            Identity::Slug(v.short_name.to_ascii_lowercase())
        }
        _ => return None,
    };
    Some((key, set.clone()))
}
pub(super) enum Sources {
    One(te::InputStickerSet),
    Several(Vec<Vec<EmojiDoc>>),
}
#[derive(Default)]
struct Groups {
    keys: HashMap<Identity, usize>,
    groups: Vec<Vec<EmojiDoc>>,
    first: Option<te::InputStickerSet>,
}
impl Groups {
    fn add(&mut self, d: &tt::Document) {
        let Some((key, raw)) = source(d) else { return };
        let Some(meta) = emoji_info(d) else { return };
        let id = *self.keys.entry(key).or_insert_with(|| {
            self.first.get_or_insert(raw);
            self.groups.push(vec![]);
            self.groups.len() - 1
        });
        self.groups[id].push(meta);
    }
    fn finish(self) -> Result<Sources> {
        if self.groups.len() > 1 {
            Ok(Sources::Several(self.groups))
        } else {
            Ok(Sources::One(self.first.context("Набор эмодзи недоступен")?))
        }
    }
}
impl Service {
    pub(super) async fn emoji_sources(&self, ids: &[i64]) -> Result<Sources> {
        ensure!(
            !ids.is_empty() && ids.len() <= 128 && !ids.contains(&0),
            "Некорректный список эмодзи"
        );
        let mut seen = std::collections::HashSet::new();
        let mut sources = Groups::default();
        for batch in ids.chunks(64) {
            self.custom_emoji(batch.to_vec()).await?;
            for id in batch {
                if seen.insert(*id)
                    && let Ok(doc) = self.cached_document(*id)
                {
                    sources.add(&doc);
                }
            }
        }
        sources.finish()
    }
}
pub(super) fn matches(set: &te::InputStickerSet, raw: &tt::StickerSet) -> bool {
    raw.emojis
        && !raw.masks
        && match set {
            te::InputStickerSet::Id(v) => raw.id == v.id,
            te::InputStickerSet::ShortName(v) => v.short_name.eq_ignore_ascii_case(&raw.short_name),
            _ => false,
        }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn doc(id: i64, set: i64) -> tt::Document {
        tt::Document {
            id,
            access_hash: 3,
            file_reference: vec![],
            date: 0,
            mime_type: "image/webp".into(),
            size: 900,
            thumbs: None,
            video_thumbs: None,
            dc_id: 1,
            attributes: vec![
                tt::DocumentAttributeCustomEmoji {
                    free: true,
                    text_color: false,
                    alt: "💗".into(),
                    stickerset: tt::InputStickerSetId {
                        id: set,
                        access_hash: id,
                    }
                    .into(),
                }
                .into(),
            ],
        }
    }
    #[test]
    fn groups_follow_the_order_of_first_occurrence_and_ignore_unavailable_sets() {
        let mut groups = Groups::default();
        for (id, set) in [(7, 500), (8, 0), (9, 400), (3, 500)] {
            groups.add(&doc(id, set));
        }
        let Sources::Several(v) = groups.finish().unwrap() else {
            panic!()
        };
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].iter().map(|v| v.id).collect::<Vec<_>>(), vec![7, 3]);
        assert_eq!(v[1][0].id, 9);
        let mut groups = Groups::default();
        groups.add(&doc(3, 500));
        groups.add(&doc(4, 500));
        assert!(
            matches!(groups.finish().unwrap(),Sources::One(te::InputStickerSet::Id(v)) if v.id==500)
        );
        assert!(Groups::default().finish().is_err());
    }
}
