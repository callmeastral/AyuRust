use super::*;

pub(super) fn describe(value: &te::WallPaper) -> Option<ChatPaper> {
    let (source, settings) = match value {
        te::WallPaper::Paper(v) => {
            let te::Document::Document(doc) = &v.document else {
                return None;
            };
            (
                PaperSource::File(PaperFile {
                    id: v.id,
                    hash: v.access_hash,
                    document: doc.id,
                    pattern: v.pattern,
                }),
                &v.settings,
            )
        }
        te::WallPaper::NoFile(v) => (PaperSource::Fill, &v.settings),
    };
    let mut result = ChatPaper {
        source,
        ..Default::default()
    };
    if let Some(te::WallPaperSettings::Settings(s)) = settings {
        if let Some(em) = s.emoticon.as_ref().filter(|s| !s.is_empty())
            && result.source == PaperSource::Fill
        {
            result.source = PaperSource::Channel(em.clone());
        }
        result.colors = [
            s.background_color,
            s.second_background_color,
            s.third_background_color,
            s.fourth_background_color,
        ]
        .into_iter()
        .map_while(|v| v)
        .map(|v| (v as u32) & 0xffffff)
        .collect();
        if result.colors.len() == 2 {
            result.rotation = s.rotation.unwrap_or_default().rem_euclid(360) / 45 * 45;
        }
        result.intensity = s.intensity.map(|v| v.clamp(-100, 100));
        result.blur = s.blur;
        result.motion = s.motion;
    }
    if result.pattern() && result.colors.is_empty() {
        result
            .colors
            .push(if matches!(value,te::WallPaper::Paper(p) if p.dark) {
                0x1f3144
            } else {
                0xc9dfd3
            });
    }
    result.valid().then_some(result)
}
