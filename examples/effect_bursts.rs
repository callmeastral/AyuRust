//! Six short original compositions for the offline effects panel.
//! Run cargo run --example effect_bursts to rebuild the packaged TGS files.
#[path = "tools/vector.rs"]
mod vector;
use flate2::{Compression, write::GzEncoder};
use serde_json::{Value as V, json};
use std::{f32::consts::TAU, fs, io::Write};
use vector::*;

fn spark(color: u32) -> V {
    shape(
        &[[0, -22], [15, 0], [0, 22], [-15, 0]],
        &[[-3, 14], [-10, -3], [3, -14], [10, 3]],
        &[[3, 14], [-10, 3], [-3, -14], [10, -3]],
        color,
    )
}
fn heart(color: u32) -> V {
    shape(
        &[[0, 17], [-19, -7], [0, -13], [19, -7]],
        &[[12, -8], [0, 10], [-8, -10], [0, -11]],
        &[[-12, -8], [0, -11], [8, -10], [0, 10]],
        color,
    )
}
fn flame(color: u32) -> V {
    shape(
        &[[0, -20], [10, -4], [8, -10], [13, 8], [-13, 7]],
        &[[3, 8], [-1, -9], [2, 4], [0, -10], [0, 14]],
        &[[5, 3], [0, -2], [2, 4], [-3, 14], [-1, -14]],
        color,
    )
}
fn star(color: u32) -> V {
    let mut p = [[0; 2]; 10];
    for (i, pt) in p.iter_mut().enumerate() {
        let angle = (i as f32 / 10. - 0.25) * TAU;
        let r = if i % 2 == 0 { 21. } else { 10. };
        *pt = [(angle.cos() * r) as i32, (angle.sin() * r) as i32];
    }
    shape(&p, &[[0; 2]; 10], &[[0; 2]; 10], color)
}
fn bubble(color: u32) -> V {
    group(
        vec![
            oval([-5, -7], [6, 6], 0xffffff),
            oval([0, 0], [25, 28], color),
        ],
        base(),
    )
}

fn burst(style: usize) -> V {
    let colors = [
        [0x1487ff, 0xfe528c, 0xffb82d, 0x5adba2, 0xa578ff],
        [0xe92165, 0xfe7abb, 0xff6f77, 0xff2c61, 0xf7a854],
        [0xff5a29, 0xffab26, 0xffdd28, 0xf04551, 0xff8548],
        [0x33b5f9, 0x7e5fff, 0x65d1f5, 0x32d7ba, 0x417cff],
        [0xffb31e, 0xffdf58, 0xff8538, 0xffb851, 0xff7954],
        [0xb36afb, 0xe45593, 0xfd7a64, 0x995df0, 0x467cfe],
    ][style];
    let mut shapes = Vec::new();
    for i in 0..32 {
        let a = TAU * ((i * 19 % 32) as f32 / 32. + 0.013 * style as f32);
        let f = ((i * 71 + i * i * 7 + 13) % 23) as f32 / 22.;
        let color = colors[(i + i / 3) % colors.len()];
        let obj = if i % 5 == 2 {
            spark(color)
        } else {
            match style {
                0 => oval([0, 0], [12, 25], color),
                1 => heart(color),
                2 => flame(color),
                3 => spark(color),
                4 => star(color),
                _ => bubble(color),
            }
        };
        let d = (i * 13 % 16) as u32;
        let last = 57 + d + (i % 9) as u32;
        let a0 = 0.38 + 0.38 * f;
        let angle = if style == 0 { a * 112. } else { a.sin() * 22. };
        let x0 = a.cos();
        let y0 = a.sin();
        let dir = if y0 >= 0. { 1. } else { -1. };
        let pos = |progress: f32, sink: f32| {
            let x = 256. + x0 * progress * (142. + 65. * f);
            let y = 256. + (y0 * (120. + 47. * f) + dir * 52.) * progress + sink;
            json!([x.round(), y.round()])
        };
        let mut tr = base();
        tr["p"] = keys(&[
            (d, pos(0.3, 0.)),
            (d + 16, pos(0.84, -14.)),
            (d + 36, pos(1., -5.)),
            (last, pos(1.06, if style == 0 { 37. } else { -12. })),
        ]);
        tr["s"] = keys(&[
            (d, json!([0, 0])),
            (d + 10, json!([a0 * 151., a0 * 151.])),
            (d + 29, json!([a0 * 109., a0 * 109.])),
            (last, json!([0, 0])),
        ]);
        tr["r"] = keys(&[(d, json!([angle])), (last, json!([-angle]))]);
        shapes.push(group(vec![obj], tr));
    }
    let layer = json!({"ty":4,"ind":1,"ip":0,"op":82,"st":0,"ks":base(),"shapes":shapes});
    json!({"tgs":1,"v":"5.7.4","w":512,"h":512,"fr":60,"ip":0,"op":82,"assets":[],"layers":[layer]})
}
fn main() -> anyhow::Result<()> {
    for i in 0..6 {
        let data = burst(i);
        let mut out = GzEncoder::new(Vec::new(), Compression::best());
        out.write_all(&serde_json::to_vec(&data)?)?;
        let bytes = out.finish()?;
        anyhow::ensure!(bytes.len() <= 65536);
        fs::write(format!("assets/burst{i}.tgs"), bytes)?;
        let animation: rasterlottie::Animation = serde_json::from_value(data)?;
        let mut config = rasterlottie::RenderConfig::default();
        config.scale = 0.375;
        let img = rasterlottie::Renderer::default().render_frame(&animation, 30., config)?;
        image::save_buffer(
            format!("assets/burst{i}.png"),
            &img.pixels,
            img.width,
            img.height,
            image::ColorType::Rgba8,
        )?;
    }
    Ok(())
}
