//! Telegram TGS is a gzip-compressed vector composition. The renderer runs
//! only on the decoder thread. Raster images, scripts and external resources
//! are deliberately outside the subset accepted by this player.
use super::{ColorImage, Packet};
use anyhow::{Context as _, Result, bail, ensure};
use flate2::read::GzDecoder;
use rasterlottie::{Animation, Layer, RenderConfig, Renderer};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    io::Read,
};

pub const MAX_PACKED: usize = 64 * 1024;
const MAX_JSON: usize = 2 * 1024 * 1024;
const MAX_TERMS: usize = 160_000;

fn inspect(v: &Value, depth: u32, left: &mut usize) -> Result<()> {
    ensure!(depth <= 44 && *left > 0, "Слишком сложный стикер");
    *left -= 1;
    match v {
        Value::Object(o) => {
            ensure!(
                o.get("ty").and_then(Value::as_str) != Some("rp"),
                "Повторы фигур не поддерживаются"
            );
            for (key, value) in o {
                ensure!(
                    !(key == "x" && value.is_string()),
                    "Выражения в стикерах отключены"
                );
                inspect(value, depth + 1, left)?;
            }
        }
        Value::Array(a) => {
            for value in a {
                inspect(value, depth + 1, left)?;
            }
        }
        Value::Number(n) => ensure!(
            n.as_f64().is_some_and(|n| n.abs() <= 1e9),
            "Недопустимое значение анимации"
        ),
        _ => {}
    }
    Ok(())
}
fn check_layers<'a>(
    layers: &'a [Layer],
    assets: &HashMap<&'a str, &'a [Layer]>,
    depth: usize,
    budget: &mut usize,
) -> Result<()> {
    ensure!(
        depth <= 8 && layers.len() <= 300,
        "Слишком много слоёв в стикере"
    );
    let mut parents = HashMap::new();
    for v in layers {
        ensure!(v.effects.is_empty(), "Видеоэффект не поддерживается");
        if let Some(i) = v.index {
            parents.insert(i, v.parent);
        }
    }
    for layer in layers {
        ensure!(*budget > 0, "Слишком сложная композиция");
        *budget -= 1;
        let mut seen = HashSet::new();
        let mut parent = layer.parent;
        while let Some(i) = parent {
            ensure!(seen.insert(i) && seen.len() <= 48, "Ошибка иерархии слоёв");
            parent = parents.get(&i).copied().flatten();
        }
        if let Some(name) = &layer.ref_id {
            let sub = assets.get(name.as_str()).context("Не найдена композиция")?;
            check_layers(sub, assets, depth + 1, budget)?;
        }
    }
    Ok(())
}
fn parse(bytes: &[u8]) -> Result<Animation> {
    ensure!(
        !bytes.is_empty() && bytes.len() <= MAX_PACKED,
        "Неверный размер TGS"
    );
    let mut json = Vec::new();
    GzDecoder::new(bytes)
        .take((MAX_JSON + 1) as u64)
        .read_to_end(&mut json)
        .context("Повреждённый файл TGS")?;
    ensure!(json.len() <= MAX_JSON, "Слишком большой стикер");
    let tree: Value = serde_json::from_slice(&json).context("Ошибка описания TGS")?;
    let mut left = MAX_TERMS;
    inspect(&tree, 0, &mut left)?;
    let a: Animation = serde_json::from_value(tree).context("Неподдерживаемый формат стикера")?;
    ensure!(
        (1..=512).contains(&a.width) && (1..=512).contains(&a.height) && a.width == a.height,
        "Неверный размер холста стикера"
    );
    ensure!(
        (1.0..=60.01).contains(&a.frame_rate)
            && a.duration_frames() >= 1.
            && a.duration_frames() <= 181.
            && a.duration_seconds() <= 3.05
            && a.in_point.abs() < 10_000.,
        "Недопустимая длительность TGS"
    );
    ensure!(
        a.assets.len() <= 128 && !a.layers.is_empty(),
        "Не удалось открыть слои анимации"
    );
    let mut assets = HashMap::new();
    let mut static_layers = 0;
    for v in &a.assets {
        ensure!(
            v.path.is_none()
                && v.base_path.as_ref().is_none_or(String::is_empty)
                && v.embedded.unwrap_or_default() == 0,
            "Внешние ресурсы стикера отключены"
        );
        ensure!(
            v.width.unwrap_or_default() <= 1024 && v.height.unwrap_or_default() <= 1024,
            "Холст композиции слишком велик"
        );
        static_layers += v.layers.len();
        ensure!(
            static_layers <= 512 && assets.insert(v.id.as_str(), v.layers.as_slice()).is_none(),
            "Ошибка вложенных слоёв"
        );
    }
    let mut budget = 600;
    check_layers(&a.layers, &assets, 0, &mut budget)?;
    let mut budget = 2400;
    for v in &a.assets {
        check_layers(&v.layers, &assets, 0, &mut budget)?;
    }
    Ok(a)
}

pub(super) fn decode(
    bytes: &[u8],
    offset: u32,
    edge: u32,
    post: &mut impl FnMut(Packet) -> Result<bool>,
) -> Result<()> {
    let a = parse(bytes)?;
    let n = a.duration_frames().ceil() as u32;
    let time = |index: u32| (1000. * index as f64 / a.frame_rate as f64).round() as u32;
    let duration = time(n);
    if !post(Packet::Info {
        duration,
        audio: false,
    })? {
        return Ok(());
    }
    let prepared = Renderer::default()
        .prepare(&a)
        .context("В стикере есть неподдерживаемые эффекты")?;
    let mut config = RenderConfig::default();
    config.scale = (edge.clamp(48, 512) as f32 / a.width as f32).min(1.);
    let mut surface = prepared.new_scratch_pixmap_for_config(config)?;
    let size = [surface.width() as usize, surface.height() as usize];
    let start = ((offset as f64 * a.frame_rate as f64 / 1000.) as u32).min(n - 1);
    for i in start..n {
        let t = std::time::Instant::now();
        prepared
            .render_frame_into_pixmap(a.in_point + i as f32, config, &mut surface)
            .context("Не удалось нарисовать векторный кадр")?;
        if t.elapsed().as_secs_f32() > 1.5 {
            bail!("Слишком сложная анимация");
        }
        let image = ColorImage::from_rgba_premultiplied(size, surface.data());
        if !post(Packet::Frame {
            timestamp: time(i),
            image,
        })? {
            return Ok(());
        }
    }
    post(Packet::End { duration })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    const SAMPLE: &[u8] = include_bytes!("../../assets/orbit.tgs");
    #[test]
    fn tgs_orbit_timing_alpha_and_seek() {
        let mut a = Vec::new();
        for (ms, expect) in [(0, 0), (1000, 1000), (1999, 1983)] {
            let mut duration = 0;
            let mut got = 0;
            decode(SAMPLE, ms, 160, &mut |p| {
                match p {
                    Packet::Info {
                        duration: d,
                        audio: false,
                    } => duration = d,
                    Packet::Frame { timestamp, image } => {
                        got += 1;
                        assert_eq!(timestamp, expect);
                        assert_eq!(image.resolution(), [160, 160]);
                        assert_eq!(image[(0, 0)].a(), 0);
                        assert!(image[(80, 80)].a() > 240);
                        a.push(image);
                        return Ok(false);
                    }
                    _ => panic!("unexpected packet"),
                }
                Ok(true)
            })
            .unwrap();
            assert_eq!(duration, 2000);
            assert_eq!(got, 1);
        }
        assert!(a[0].pixels() != a[1].pixels());
    }
    #[test]
    fn all_message_effects_have_transparency_and_visible_particles_at_half_a_second() {
        for data in [
            include_bytes!("../../assets/burst0.tgs").as_slice(),
            include_bytes!("../../assets/burst1.tgs").as_slice(),
            include_bytes!("../../assets/burst2.tgs").as_slice(),
            include_bytes!("../../assets/burst3.tgs").as_slice(),
            include_bytes!("../../assets/burst4.tgs").as_slice(),
            include_bytes!("../../assets/burst5.tgs").as_slice(),
        ] {
            let mut drawn = false;
            decode(data, 500, 160, &mut |p| {
                if let Packet::Frame { timestamp, image } = p {
                    assert_eq!(timestamp, 500);
                    assert_eq!(image[(80, 80)].a(), 0);
                    assert!(image.pixels().iter().filter(|p| p.a() > 180).count() > 40);
                    drawn = true;
                    return Ok(false);
                }
                Ok(true)
            })
            .unwrap();
            assert!(drawn);
        }
    }
    fn gz(data: &[u8]) -> Vec<u8> {
        let mut writer = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        writer.write_all(data).unwrap();
        writer.finish().unwrap()
    }
    #[test]
    fn tgs_rejects_unsupported_media_and_limits_decoded_size() {
        let mut json = Vec::new();
        GzDecoder::new(SAMPLE).read_to_end(&mut json).unwrap();
        let base: Value = serde_json::from_slice(&json).unwrap();
        let reject =
            |value: &Value| assert!(parse(&gz(&serde_json::to_vec(value).unwrap())).is_err());
        let mut v = base.clone();
        v["w"] = 999999.into();
        reject(&v);
        let mut v = base.clone();
        v["fr"] = 0.into();
        reject(&v);
        let mut v = base.clone();
        v["op"] = 600.into();
        reject(&v);
        let mut v = base.clone();
        v["layers"][0]["parent"] = 1.into();
        reject(&v);
        let mut v = base.clone();
        v["layers"][0]["ks"]["p"]["x"] = Value::String("expression".into());
        reject(&v);
        let mut v = base;
        v["assets"] = serde_json::json!([{"id":"1","p":"https://example.org/art"}]);
        reject(&v);
        let bad = gz(&vec![b' '; MAX_JSON + 4]);
        assert!(bad.len() < MAX_PACKED);
        assert!(parse(&bad).is_err());
        assert!(parse(&SAMPLE[..SAMPLE.len() / 2]).is_err());
    }
}
