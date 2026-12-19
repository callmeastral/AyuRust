//! The system catalog and loading of selected fonts stay off the frame loop.
//! A preference is a family name. It is never a path or a URL.
use super::*;
use crate::settings::{FamilyNames, Lettering};
use fontique::{Collection, CollectionOptions, FontInfo, FontWeight};
use skrifa::{FontRef, MetadataProvider as _, raw::TableProvider as _};
use std::sync::{Mutex, OnceLock};

const MAX_FACE: usize = 14 * 1024 * 1024;

/// Map the Windows font in place. No bundled font bytes or network access.
/// Reject missing or invalid fonts and let egui use its normal fallback chain.
pub(super) fn windows_emoji(folder: &Path) -> Option<FontData> {
    use fontique::{SourceCache, SourceCacheOptions, SourceId, SourceInfo, SourceKind};
    let path = folder.join("seguiemj.ttf");
    let source = SourceInfo::new(SourceId::new(), SourceKind::Path(path.into()));
    let bytes = SourceCache::new(SourceCacheOptions::default()).get(&source)?;
    let font = FontRef::from_index(bytes.as_ref(), 0).ok()?;
    font.colr().ok()?;
    font.cpal().ok()?;
    font.charmap().map('❤')?;
    Some(FontData::from_blob(bytes.into_raw_parts().0, 0))
}
const LABELS: [&str; 6] = [
    "Reader",
    "Reader Bold",
    "Reader Code",
    "Sample",
    "Sample Bold",
    "Sample Code",
];
fn named(i: usize) -> FontFamily {
    static FAMILIES: OnceLock<[FontFamily; 6]> = OnceLock::new();
    FAMILIES.get_or_init(|| LABELS.map(|name| FontFamily::Name(name.into())))[i].clone()
}
#[derive(Clone, Copy)]
pub(crate) struct Letters<'a> {
    style: &'a Lettering,
    pub(crate) size: f32,
    sample: bool,
}
impl<'a> Letters<'a> {
    pub(crate) fn new(style: &'a Lettering, size: f32) -> Self {
        Self {
            style,
            size,
            sample: false,
        }
    }
    pub(crate) fn message(prefs: &'a Prefs) -> Self {
        Self::new(&prefs.lettering, prefs.font_size)
    }
    pub(crate) fn sample(mut self) -> Self {
        self.sample = true;
        self
    }
    fn face(self, weight: usize) -> FontId {
        if weight == 2 && self.style.families.code.is_empty() {
            return FontId::monospace(self.size);
        }
        if weight != 2 && self.style.families.body.is_empty() {
            return if weight == 1 {
                bold(self.size)
            } else {
                normal(self.size)
            };
        }
        FontId::new(self.size, named(weight + if self.sample { 3 } else { 0 }))
    }
    pub(crate) fn regular(self) -> FontId {
        self.face(usize::from(self.style.heavier))
    }
    pub(crate) fn strong(self) -> FontId {
        self.face(1)
    }
    pub(crate) fn code(self) -> FontId {
        self.face(2)
    }
    pub(crate) fn format(self, color: Color32) -> eframe::egui::text::TextFormat {
        eframe::egui::text::TextFormat {
            font_id: self.regular(),
            color,
            line_height: Some(self.style.height(self.size)),
            extra_letter_spacing: self.style.tracking(),
            ..Default::default()
        }
    }
}

#[derive(Default, Clone)]
pub(crate) struct Loaded {
    pub(crate) names: FamilyNames,
    files: [Option<Arc<FontData>>; 3],
    pub(crate) missing: bool,
}
impl Loaded {
    pub(crate) fn fallback(names: FamilyNames) -> Self {
        Self {
            names,
            missing: true,
            ..Default::default()
        }
    }
    fn bind(&self, f: &mut FontDefinitions, sample: bool) {
        for (i, data) in self.files.iter().enumerate() {
            let index = i + if sample { 3 } else { 0 };
            let family = if i == 0 {
                FontFamily::Proportional
            } else if i == 1 {
                bold(12.).family
            } else {
                FontFamily::Monospace
            };
            let mut fallback = f.families.get(&family).cloned().unwrap_or_default();
            if let Some(data) = data {
                let key = LABELS[index].to_string();
                f.font_data.insert(key.clone(), data.clone());
                fallback.insert(0, key);
            }
            f.families.insert(named(index), fallback);
        }
    }
}
pub(crate) fn base() -> FontDefinitions {
    static BASE: OnceLock<FontDefinitions> = OnceLock::new();
    BASE.get_or_init(|| {
        let mut f = base_fonts();
        let empty = Loaded::default();
        empty.bind(&mut f, false);
        empty.bind(&mut f, true);
        f
    })
    .clone()
}
pub(crate) fn apply(ctx: &Context, saved: &Loaded, sample: &Loaded) {
    let mut f = base();
    saved.bind(&mut f, false);
    sample.bind(&mut f, true);
    ctx.set_fonts(f);
    ctx.request_repaint();
}

#[derive(Clone, Debug)]
pub(crate) struct Choice {
    pub(crate) family: String,
    pub(crate) key: String,
    pub(crate) mono: bool,
    pub(crate) russian: bool,
}
static CATALOG: OnceLock<Arc<Vec<Choice>>> = OnceLock::new();
fn collection() -> std::sync::MutexGuard<'static, Collection> {
    static SOURCE: OnceLock<Mutex<Collection>> = OnceLock::new();
    SOURCE
        .get_or_init(|| {
            Mutex::new(Collection::new(CollectionOptions {
                shared: false,
                system_fonts: true,
            }))
        })
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}
fn classify(info: &FontInfo) -> Option<(bool, bool)> {
    let bytes = info.load(None)?;
    if bytes.len() > MAX_FACE {
        return None;
    }
    let font = FontRef::from_index(bytes.as_ref(), info.index()).ok()?;
    let map = font.charmap();
    let covers = |s: &str| {
        s.chars()
            .all(|c| map.map(c).is_some_and(|id| id != skrifa::GlyphId::NOTDEF))
    };
    if !covers("Agmno0123!?") {
        return None;
    }
    let fixed = font.post().is_ok_and(|p| p.is_fixed_pitch() != 0);
    Some((fixed, covers("ЯжБёюмЙр")))
}
pub(crate) fn catalog() -> Arc<Vec<Choice>> {
    CATALOG
        .get_or_init(|| {
            let mut db = collection();
            let names = db
                .family_names()
                .filter(|s| !s.is_empty() && !s.starts_with('@') && FamilyNames::valid(s))
                .map(str::to_owned)
                .collect::<Vec<_>>();
            let mut choices = Vec::new();
            for family in names {
                if let Some(info) = db.family_by_name(&family)
                    && let Some(face) = info.default_font()
                    && let Some((mono, russian)) = classify(face)
                {
                    choices.push(Choice {
                        key: family.to_lowercase(),
                        family,
                        mono,
                        russian,
                    });
                }
            }
            choices.sort_by(|a, b| b.russian.cmp(&a.russian).then(a.key.cmp(&b.key)));
            choices.dedup_by(|a, b| a.key == b.key);
            Arc::new(choices)
        })
        .clone()
}

fn read(info: &FontInfo) -> Option<Arc<FontData>> {
    let bytes = info.load(None)?;
    if bytes.len() > MAX_FACE {
        return None;
    }
    let parsed = FontRef::from_index(bytes.as_ref(), info.index()).ok()?;
    let map = parsed.charmap();
    if !['0', 'A', 'n']
        .iter()
        .all(|&c| map.map(c).is_some_and(|id| id != skrifa::GlyphId::NOTDEF))
    {
        return None;
    }
    let mut data = FontData::from_owned(bytes.as_ref().to_vec());
    data.index = info.index();
    Some(Arc::new(data))
}
pub(crate) fn resolve(names: FamilyNames) -> Loaded {
    if names.standard() {
        return Loaded::default();
    }
    let mut files: [Option<Arc<FontData>>; 3] = Default::default();
    let mut db = collection();
    let body = if !names.body.is_empty() && FamilyNames::valid(&names.body) {
        db.family_by_name(&names.body)
    } else {
        None
    };
    let code = if !names.code.is_empty() && FamilyNames::valid(&names.code) {
        db.family_by_name(&names.code)
    } else {
        None
    };

    if let Some(family) = body
        && let Some(face) = family.default_font()
    {
        files[0] = read(face);
        if let Some(b) = family.match_font(
            Default::default(),
            Default::default(),
            FontWeight::new(650.),
            false,
        ) && b.weight() > face.weight()
        {
            files[1] = read(b)
        }
    }
    if let Some(family) = code
        && let Some(face) = family.default_font()
        && matches!(classify(face), Some((true, _)))
    {
        files[2] = read(face)
    }
    let missing = (!names.body.is_empty() && files[0].is_none())
        || (!names.code.is_empty() && files[2].is_none());
    Loaded {
        names,
        files,
        missing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_unavailable_family_falls_back_to_a_usable_font_in_both_contexts() {
        let bad = FamilyNames {
            body: "Family that never existed 12345".into(),
            code: "../invalid".into(),
        };
        let v = resolve(bad.clone());
        assert!(v.missing);
        assert_eq!(v.names, bad);
        assert!(v.files.iter().all(Option::is_none));
        let mut defs = base();
        v.bind(&mut defs, false);
        v.bind(&mut defs, true);
        for i in 0..6 {
            let list = &defs.families[&named(i)];
            assert!(!list.is_empty());
            assert!(list.iter().all(|key| defs.font_data.contains_key(key)));
        }
    }
    #[test]
    fn system_catalog_is_cached_and_known_proportional_fonts_cannot_be_used_for_code() {
        let data = catalog();
        assert!(Arc::ptr_eq(&data, &catalog()));
        assert!(data.windows(2).all(|w| (w[0].russian && !w[1].russian)
            || (w[0].russian == w[1].russian && w[0].key < w[1].key)));
        if let Some(item) = data.iter().find(|item| item.family == "Georgia") {
            assert!(item.russian && !item.mono);
            let loaded = resolve(FamilyNames {
                body: item.family.clone(),
                code: item.family.clone(),
            });
            assert!(loaded.files[0].is_some() && loaded.files[2].is_none() && loaded.missing);
        }
        if let Some(item) = data.iter().find(|item| item.family == "Consolas") {
            assert!(item.mono);
            let loaded = resolve(FamilyNames {
                body: String::new(),
                code: item.family.clone(),
            });
            assert!(loaded.files[2].is_some() && !loaded.missing);
        }
    }
}
