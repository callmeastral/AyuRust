//! Generate the original "Орбита" sticker for the offline demo.
use flate2::{Compression, write::GzEncoder};
use serde_json::{Value as V, json};
use std::{fs, io::Write};

#[path = "tools/vector.rs"]
mod vector;
use vector::*;
fn breathe(a: V, b: V) -> V {
    keys(&[(0, a.clone()), (60, b), (120, a)])
}
fn glint(x: i32, y: i32, s: i32, delay: u32) -> V {
    let mut tr = base();
    tr["p"]["k"] = json!([x, y]);
    tr["s"] = keys(&[
        (0, json!([58, 58])),
        (delay, json!([115, 115])),
        (delay + 35, json!([40, 40])),
        (100, json!([85, 85])),
        (120, json!([58, 58])),
    ]);
    tr["r"] = breathe(json!([-15]), json!([15]));
    let star = |r: i32, col: u32| {
        let q = r / 2;
        shape(
            &[[0, -r], [r, 0], [0, r], [-r, 0]],
            &[[-4, q], [-q, -4], [4, -q], [q, 4]],
            &[[4, q], [-q, 4], [-4, -q], [q, -4]],
            col,
        )
    };
    group(vec![star(s - 6, 0xffd870), star(s, 0xffffff)], tr)
}
const INK: u32 = 0x102049;
fn eyes(x: i32) -> V {
    let mut tr = base();
    tr["p"]["k"] = json!([x, -10]);
    tr["s"] = keys(&[
        (0, json!([100, 100])),
        (66, json!([100, 100])),
        (70, json!([110, 10])),
        (74, json!([100, 100])),
        (120, json!([100, 100])),
    ]);
    group(
        vec![
            oval([-5, -8], [9, 11], 0xffffff),
            oval([0, 0], [27, 46], INK),
        ],
        tr,
    )
}
fn main() -> anyhow::Result<()> {
    let mut body = base();
    body["p"] = breathe(json!([247, 281]), json!([265, 233]));
    body["r"] = breathe(json!([-10]), json!([5]));
    let mut rotate = base();
    rotate["r"]["k"] = json!(-13);
    rotate["p"]["k"] = json!([0, 28]);
    let arc = |width: i32, high: i32, inner: i32, col: u32| {
        shape(
            &[
                [-width, 0],
                [0, high],
                [width, 0],
                [132, -33],
                [132, -18],
                [width - 30, 0],
                [0, inner],
                [30 - width, 0],
                [-132, -18],
                [-132, -33],
            ],
            &[
                [0, -14],
                [-114, 0],
                [0, 42],
                [54, 3],
                [0, 0],
                [0, -7],
                [87, 0],
                [0, 19],
                [-40, 0],
                [0, 0],
            ],
            &[
                [0, 42],
                [114, 0],
                [0, -14],
                [0, 0],
                [40, 0],
                [0, 19],
                [-87, 0],
                [0, -7],
                [0, 0],
                [-54, 3],
            ],
            col,
        )
    };
    let rings = group(
        vec![
            arc(212, 65, 49, 0xfff3ba),
            arc(219, 74, 44, 0xffb856),
            arc(226, 82, 36, INK),
            arc(232, 88, 30, 0xffffff),
        ],
        rotate,
    );
    let mut face = base();
    face["p"] = breathe(json!([-16, 2]), json!([10, -7]));
    let cheek = |x| {
        group(
            vec![
                oval([x, 14], [33, 18], 0xff99aa),
                oval([x, 17], [35, 17], 0xfc7798),
            ],
            base(),
        )
    };
    let face = group(
        vec![
            eyes(-53),
            eyes(53),
            cheek(-84),
            cheek(84),
            shape(
                &[[-20, 2], [20, 2], [0, 22]],
                &[[0, 9], [-11, 8], [17, 0]],
                &[[11, 8], [0, 9], [-17, 0]],
                INK,
            ),
        ],
        face,
    );
    let mut shine = base();
    shine["r"]["k"] = json!(-36);
    shine["p"]["k"] = json!([-78, -96]);
    let planet = group(
        vec![
            rings,
            face,
            group(vec![oval([0, 0], [60, 17], 0xf2fcff)], shine),
            oval([-35, -119], [14, 14], 0xe1feff),
            oval([-15, -27], [253, 237], 0x8ce3ff),
            oval([-5, -12], [292, 282], 0x4eb6fa),
            oval([0, 0], [300, 300], 0x3476de),
            oval([0, 0], [318, 318], INK),
            oval([0, 0], [333, 333], 0xffffff),
        ],
        body,
    );
    let mut elements = vec![
        glint(397, 103, 34, 42),
        glint(92, 112, 28, 21),
        glint(408, 384, 28, 60),
        glint(152, 448, 19, 53),
    ];
    elements.push(planet);
    let layer = json!({"ty":4,"ind":1,"ip":0,"op":120,"st":0,"ks":base(),"shapes":elements});
    let data = json!({"tgs":1,"v":"5.7.4","w":512,"h":512,"fr":60,"ip":0,"op":120,"assets":[],"layers":[layer]});
    let mut writer = GzEncoder::new(Vec::new(), Compression::best());
    writer.write_all(&serde_json::to_vec(&data)?)?;
    fs::write("assets/orbit.tgs", writer.finish()?)?;
    let animation: rasterlottie::Animation = serde_json::from_value(data)?;
    let mut config = rasterlottie::RenderConfig::default();
    config.scale = 0.5;
    let frame = rasterlottie::Renderer::default().render_frame(&animation, 0., config)?;
    image::save_buffer(
        "assets/orbit.png",
        &frame.pixels,
        frame.width,
        frame.height,
        image::ColorType::Rgba8,
    )?;
    Ok(())
}
