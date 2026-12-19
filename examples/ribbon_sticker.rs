//! Generate the original transparent WebM used by --scene ribbon.
//! Two independently encoded VP9 streams carry color and coverage.
use anyhow::{Result, ensure};
use rusty_vp9::{EncodedPacket, Vp9Encoder, Vp9EncoderConfig};
use std::{f32::consts::TAU, fs};

const SIZE: usize = 512;
const N: usize = 28;
const MS: usize = 48;
const PX: usize = SIZE * SIZE;
struct Frame {
    rgba: Vec<u8>,
    z: Vec<f32>,
}
impl Frame {
    fn bead(&mut self, center: [f32; 3], r: f32, color: [f32; 3]) {
        let [x, y, z] = center;
        let end_x = ((x + r + 2.) as usize).min(SIZE);
        for j in (y - r - 1.) as usize..((y + r + 2.) as usize).min(SIZE) {
            let v = (j as f32 + 0.5 - y) / r;
            for i in (x - r - 1.) as usize..end_x {
                let u = (i as f32 + 0.5 - x) / r;
                let d = 1. - u * u - v * v;
                if d < -1. / r {
                    continue;
                }
                let w = d.max(0.).sqrt();
                let at = j * SIZE + i;
                let depth = z + r * w;
                if self.z[at] >= depth {
                    continue;
                }
                self.z[at] = depth;
                let lit = (-0.39 * u - 0.67 * v + 0.62 * w).max(0.);
                let glint = (-0.25 * u - 0.4 * v + 0.881 * w).max(0.).powi(22);
                let rim = (1. - w).powi(3);
                for (c, base) in color.iter().enumerate() {
                    self.rgba[4 * at + c] =
                        (base * (0.57 + lit * 0.52) + glint * 94. + rim * 60.) as u8;
                }
                self.rgba[4 * at + 3] = ((0.5 + d * r / 2.).clamp(0., 1.) * 255.) as u8;
            }
        }
    }
    fn draw(angle: f32) -> Self {
        let mut f = Self {
            rgba: vec![0; PX * 4],
            z: vec![f32::NEG_INFINITY; PX],
        };
        let (sin, cos) = (0.32 * angle.sin()).sin_cos();
        let (st, ct) = (0.37 * angle.cos()).sin_cos();
        for k in 0..2480 {
            let a = TAU * k as f32 / 2480.;
            let rho = 127. + 59. * (3. * a).cos();
            let (sy, sx) = (2. * a + 0.27 * angle.sin() - 1.57).sin_cos();
            let (x, y, z) = (rho * sx, rho * sy, 68. * (3. * a).sin());
            let (x, z) = (cos * x + sin * z, -sin * x + cos * z);
            let (y, z) = (ct * y - st * z, st * y + ct * z);
            let t = a - angle;
            f.bead(
                [256. + x, 248. + y, z],
                33. + 2. * (a * 3. - angle).sin(),
                [
                    133. + 104. * (t + 0.49).cos(),
                    141. + 82. * (t + 2.69).cos(),
                    226. + 23. * (t - 1.7).cos(),
                ],
            );
        }
        for i in 0..3 {
            let a = angle + TAU * i as f32 / 3.;
            let (s, c) = a.sin_cos();
            f.bead(
                [256. + 218. * c, 248. + 194. * s, 126. * (a + 0.4).cos()],
                10. + 3. * c,
                [255., 207., 87.],
            );
        }
        f
    }
    fn encode(&self, color: &mut Vp9Encoder, alpha: &mut Vp9Encoder) -> Result<()> {
        let mut y = vec![0; PX];
        let mut mask = vec![0; PX];
        let mut u = vec![128; PX / 4];
        let mut v = vec![128; PX / 4];
        for row in (0..SIZE).step_by(2) {
            for col in (0..SIZE).step_by(2) {
                let mut sum = [0_i32; 3];
                let i = row * SIZE + col;
                for j in [i, i + 1, i + SIZE, i + SIZE + 1] {
                    let px = &self.rgba[4 * j..4 * j + 4];
                    let (r, g, b) = (i32::from(px[0]), i32::from(px[1]), i32::from(px[2]));
                    y[j] = (16 + ((66 * r + 129 * g + 25 * b + 128) >> 8)) as u8;
                    mask[j] = px[3];
                    sum[0] += r;
                    sum[1] += g;
                    sum[2] += b;
                }
                let [r, g, b] = sum;
                let at = row / 2 * (SIZE / 2) + col / 2;
                u[at] = (128 + ((-38 * r - 74 * g + 112 * b + 512) >> 10)) as u8;
                v[at] = (128 + ((112 * r - 94 * g - 18 * b + 512) >> 10)) as u8;
            }
        }
        let stride = [SIZE, SIZE / 2, SIZE / 2];
        color.push_frame([&y, &u, &v], stride, SIZE as u32, SIZE as u32)?;
        u.fill(128);
        alpha.push_frame([&mask, &u, &u], stride, SIZE as u32, SIZE as u32)?;
        Ok(())
    }
}

fn elem(id: u32, bytes: &[u8]) -> Vec<u8> {
    let mut out = id.to_be_bytes()[id.leading_zeros() as usize / 8..].to_vec();
    let n = (1..=7)
        .find(|n| bytes.len() < (1usize << (7 * n)) - 1)
        .unwrap();
    let value = (bytes.len() as u64) | (1u64 << (7 * n));
    out.extend_from_slice(&value.to_be_bytes()[8 - n..]);
    out.extend_from_slice(bytes);
    out
}
fn num(id: u32, v: usize) -> Vec<u8> {
    let value = (v as u64).to_be_bytes();
    elem(
        id,
        &value[value.iter().position(|&b| b != 0).unwrap_or(7)..],
    )
}
fn mux(color: Vec<EncodedPacket>, alpha: Vec<EncodedPacket>) -> Result<Vec<u8>> {
    ensure!(color.len() == N && alpha.len() == N, "wrong frame count");
    let mut file = elem(
        0x1a45dfa3,
        &[
            num(0x4286, 1),
            num(0x42f7, 1),
            num(0x42f2, 4),
            num(0x42f3, 8),
            elem(0x4282, b"webm"),
            num(0x4287, 4),
            num(0x4285, 2),
        ]
        .concat(),
    );
    let info = elem(
        0x1549a966,
        &[
            num(0x2ad7b1, 1000000),
            elem(0x4489, &((MS * N) as f64).to_be_bytes()),
            elem(0x4d80, b"AyuRust"),
            elem(0x5741, b"AyuRust"),
        ]
        .concat(),
    );
    let track = elem(
        0xae,
        &[
            num(0xd7, 1),
            num(0x73c5, 4801),
            num(0x83, 1),
            num(0x9c, 0),
            elem(0x86, b"V_VP9"),
            num(0x23e383, MS * 1000000),
            elem(
                0xe0,
                &[num(0xb0, SIZE), num(0xba, SIZE), num(0x53c0, 1)].concat(),
            ),
        ]
        .concat(),
    );
    let mut cluster = num(0xe7, 0);
    for (i, (c, a)) in color.into_iter().zip(alpha).enumerate() {
        let mut block = vec![0x81];
        block.extend_from_slice(&((i * MS) as i16).to_be_bytes());
        block.push(0);
        block.extend(c.data);
        let mut g = elem(0xa1, &block);
        if !c.keyframe || !a.keyframe {
            g.extend(elem(0xfb, &[-(MS as i8) as u8]));
        }
        let more = elem(0xa6, &[num(0xee, 1), elem(0xa5, &a.data)].concat());
        g.extend(elem(0x75a1, &more));
        cluster.extend(elem(0xa0, &g));
    }
    file.extend(elem(
        0x18538067,
        &[info, elem(0x1654ae6b, &track), elem(0x1f43b675, &cluster)].concat(),
    ));
    Ok(file)
}
fn main() -> Result<()> {
    let mut encoders = [Vp9Encoder::default(), Vp9Encoder::default()];
    let [ref mut color, ref mut alpha] = encoders;
    for (encoder, crf) in [(&mut *color, 42), (&mut *alpha, 41)] {
        encoder.configure(&Vp9EncoderConfig {
            crf: Some(crf),
            speed: Some(3),
            keyframe_interval: Some(N as u32),
            ..Default::default()
        })?;
    }
    let mut colors = Vec::new();
    let mut masks = Vec::new();
    for i in 0..N {
        let f = Frame::draw(TAU * i as f32 / N as f32);
        if i == 0 {
            image::save_buffer(
                "assets/ribbon.png",
                &f.rgba,
                SIZE as u32,
                SIZE as u32,
                image::ColorType::Rgba8,
            )?;
        }
        f.encode(color, alpha)?;
        while let Ok(p) = color.next_packet() {
            colors.push(p);
        }
        while let Ok(p) = alpha.next_packet() {
            masks.push(p);
        }
    }
    color.flush();
    alpha.flush();
    while let Ok(p) = color.next_packet() {
        colors.push(p);
    }
    while let Ok(p) = alpha.next_packet() {
        masks.push(p);
    }
    println!(
        "color {} bytes, alpha {} bytes",
        colors.iter().map(|p| p.data.len()).sum::<usize>(),
        masks.iter().map(|p| p.data.len()).sum::<usize>()
    );
    let file = mux(colors, masks)?;
    println!("{} bytes", file.len());
    ensure!(file.len() <= 256 * 1024, "over sticker budget");
    fs::write("assets/ribbon.webm", file)?;
    Ok(())
}
