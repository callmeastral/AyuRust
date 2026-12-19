//! https://core.telegram.org/api/effects
use super::*;
use crate::video::{MAX_PACKED, MAX_WEBM, valid_sticker};
use grammers_client::media::Downloadable;
use std::{collections::HashMap, time::Instant};

const CATALOG_AGE: Duration = Duration::from_secs(3600);
const MISS_DELAY: Duration = Duration::from_secs(20);

#[derive(Clone, Copy)]
enum Source {
    Document(i64),
    PremiumLayer(i64),
}

#[derive(Default)]
pub(super) struct Catalog {
    hash: i32,
    fetched: Option<Instant>,
    miss: Option<EffectId>,
    list: Arc<[Effect]>,
    animations: HashMap<EffectId, Source>,
    pub(super) docs: HashMap<i64, Arc<tt::Document>>,
}
impl Catalog {
    fn fresh(&self, missing: Option<EffectId>) -> bool {
        let Some(age) = self.fetched.map(|at| at.elapsed()) else {
            return false;
        };
        age < CATALOG_AGE
            && ((age < MISS_DELAY && self.miss.is_some())
                || missing.is_none_or(|v| self.animations.contains_key(&v) || Some(v) == self.miss))
    }
    fn read(v: tt::messages::AvailableEffects, missing: Option<EffectId>) -> Self {
        let mut docs = HashMap::new();
        for item in v.documents.into_iter().take(6144) {
            if let te::Document::Document(d) = item
                && d.id != 0
            {
                docs.insert(d.id, Arc::new(d));
            }
        }
        let mut animations = HashMap::new();
        let mut items = vec![];
        for value in v.effects.into_iter().take(2048) {
            let te::AvailableEffect::Effect(effect) = value;
            let Some(id) = EffectId::new(effect.id) else {
                continue;
            };
            if animations.contains_key(&id)
                || effect.emoticon.is_empty()
                || effect.emoticon.len() > 96
                || effect.emoticon.chars().any(char::is_control)
                || effect.effect_sticker_id == 0
            {
                continue;
            }
            let animation = effect
                .effect_animation_id
                .filter(|n| *n != 0)
                .map(Source::Document)
                .unwrap_or(Source::PremiumLayer(effect.effect_sticker_id));
            animations.insert(id, animation);
            items.push(Effect {
                id,
                emoji: effect.emoticon,
                premium: effect.premium_required,
                preview: effect.effect_sticker_id,
                icon: effect.static_icon_id.filter(|key| docs.contains_key(key)),
            });
        }
        Self {
            hash: v.hash,
            docs,
            list: items.into(),
            animations,
            fetched: Some(Instant::now()),
            miss: missing,
        }
    }
    fn asset(&self, id: EffectId) -> Result<Asset> {
        let source = self.animations.get(&id).context("Эффект недоступен")?;
        let (doc, layer) = match source {
            Source::Document(id) => (*id, false),
            Source::PremiumLayer(id) => (*id, true),
        };
        let file = self.docs.get(&doc).context("Эффект недоступен")?;
        Asset::new(file.clone(), layer)
    }
}

/// An effect in the 'f' video size uses the main sticker's reference but
/// has its own payload, independently bounded and decoded.
struct Asset {
    file: Arc<tt::Document>,
    layer: bool,
    size: usize,
}
impl Asset {
    fn new(file: Arc<tt::Document>, layer: bool) -> Result<Self> {
        let (size, limit) = if layer {
            let size = file
                .video_thumbs
                .iter()
                .flatten()
                .find_map(|v| match v {
                    te::VideoSize::Size(v) if v.r#type == "f" => Some(v.size),
                    _ => None,
                })
                .context("У стикера нет анимации эффекта")?;
            (usize::try_from(size)?, MAX_WEBM.max(MAX_PACKED))
        } else {
            let limit = match file.mime_type.as_str() {
                "application/x-tgsticker" => MAX_PACKED,
                "video/webm" => MAX_WEBM,
                _ => bail!("Формат эффекта не поддерживается"),
            };
            (usize::try_from(file.size)?, limit)
        };
        ensure!(size > 0 && size <= limit, "Неподдерживаемый размер эффекта");
        Ok(Self { file, layer, size })
    }
}
impl Downloadable for Asset {
    fn to_raw_input_location(&self) -> Option<te::InputFileLocation> {
        Some(
            tt::InputDocumentFileLocation {
                id: self.file.id,
                access_hash: self.file.access_hash,
                file_reference: self.file.file_reference.clone(),
                thumb_size: if self.layer {
                    "f".into()
                } else {
                    String::new()
                },
            }
            .into(),
        )
    }
    fn size(&self) -> Option<usize> {
        Some(self.size)
    }
    fn dc_id(&self) -> Option<i32> {
        Some(self.file.dc_id)
    }
}

impl Service {
    pub(super) async fn effects_list(&self, missing: Option<EffectId>) -> Result<Arc<[Effect]>> {
        let _guard = self.effects_gate.lock().await;
        let hash = {
            let guard = self.sticker_cache.lock().unwrap_or_else(|e| e.into_inner());
            if guard.effects.fresh(missing) {
                return Ok(guard.effects.list.clone());
            }
            guard.effects.hash
        };
        let response = self
            .client
            .invoke(&tf::messages::GetAvailableEffects { hash })
            .await?;
        let mut guard = self.sticker_cache.lock().unwrap_or_else(|e| e.into_inner());
        match response {
            te::messages::AvailableEffects::Effects(v) => guard.effects = Catalog::read(v, missing),
            te::messages::AvailableEffects::NotModified => {
                guard.effects.fetched = Some(Instant::now());
                guard.effects.miss = missing;
            }
        }
        Ok(guard.effects.list.clone())
    }
    pub(super) async fn check_effect(&self, id: EffectId) -> Result<()> {
        let list = self.effects_list(Some(id)).await?;
        let effect = list
            .iter()
            .find(|e| e.id == id)
            .context("Эффект недоступен. Выберите другой")?;
        ensure!(
            !effect.premium || self.premium,
            "Для этого эффекта нужен Telegram Premium"
        );
        Ok(())
    }
    pub(super) async fn effect_animation(&self, id: EffectId) -> Result<Reply> {
        self.effects_list(Some(id)).await?;
        let file = self
            .sticker_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .effects
            .asset(id)?;
        let bytes = self.collect_with_size(&file, file.size, file.size).await?;
        ensure!(valid_sticker(&bytes), "Формат эффекта не поддерживается");
        Ok(Reply::Movie(crate::sound::AudioData::new(bytes)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use grammers_client::tl::{Deserializable, Serializable};
    fn doc(id: i64) -> tt::Document {
        tt::Document {
            id,
            access_hash: 147,
            file_reference: vec![8, 4],
            date: 0,
            mime_type: "application/x-tgsticker".into(),
            size: 350,
            thumbs: None,
            video_thumbs: Some(vec![
                tt::VideoSize {
                    r#type: "f".into(),
                    w: 512,
                    h: 512,
                    size: 70,
                    video_start_ts: None,
                }
                .into(),
            ]),
            dc_id: 2,
            attributes: vec![],
        }
    }
    #[test]
    fn telegram_effect_catalog_resolves_an_independent_animation_or_f_layer() -> Result<()> {
        let effect = |id, anim| {
            tt::AvailableEffect {
                premium_required: id == 31,
                id,
                emoticon: "🔥".into(),
                effect_sticker_id: 77,
                static_icon_id: Some(98),
                effect_animation_id: anim,
            }
            .into()
        };
        let raw: te::messages::AvailableEffects = tt::messages::AvailableEffects {
            hash: 3124,
            effects: vec![
                effect(30, Some(78)),
                effect(31, None),
                effect(31, None),
                effect(0, None),
            ],
            documents: vec![doc(77).into(), doc(78).into(), doc(98).into()],
        }
        .into();
        let te::messages::AvailableEffects::Effects(read) =
            te::messages::AvailableEffects::from_bytes(&raw.to_bytes()).unwrap()
        else {
            panic!()
        };
        let mut c = Catalog::read(read, None);
        assert_eq!(c.list.len(), 2);
        assert!(!c.list[0].premium && c.list[1].premium);
        assert_eq!(c.list[1].icon, Some(98));
        assert!(c.list[0].matches("🔥") && !c.list[0].matches("🥂"));
        for &(index, doc, thumb, len) in &[(0, 78, "", 350), (1, 77, "f", 70)] {
            let file = c.asset(c.list[index].id)?;
            assert_eq!((file.size(), file.dc_id()), (Some(len), Some(2)));
            let te::InputFileLocation::InputDocumentFileLocation(location) =
                file.to_raw_input_location().unwrap()
            else {
                panic!()
            };
            assert_eq!(
                (
                    location.id,
                    location.thumb_size.as_str(),
                    location.file_reference
                ),
                (doc, thumb, vec![8, 4])
            );
        }
        c.fetched = Some(Instant::now() - Duration::from_secs(300));
        assert!(c.fresh(None) && c.fresh(EffectId::new(31)) && !c.fresh(EffectId::new(32)));
        c.fetched = Some(Instant::now() - CATALOG_AGE);
        assert!(!c.fresh(None));
        Ok(())
    }
    #[test]
    fn empty_or_unrelated_video_sizes_are_not_effects() {
        let mut raw = doc(7);
        raw.video_thumbs = None;
        assert!(Asset::new(Arc::new(raw.clone()), true).is_err());
        raw.size = i64::MAX;
        assert!(Asset::new(Arc::new(raw), false).is_err());
    }
}
