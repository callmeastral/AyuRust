//! Offline CPU cost of shaping and rasterizing a new 9x8 emoji grid in egui.
//! Install the local AyuGram set once, then run cargo run --release --locked --example emoji.
use ayurust::{storage, ui::emoji};
use eframe::egui::{Align2, Color32, Context, FontId, RawInput, pos2};
use serde_json::{Value, json};
use std::{hint::black_box, time::Instant};

fn draw(ctx: &Context, grid: &[&str], size: f32) -> f64 {
    let t = Instant::now();
    let mut output = ctx.run_ui(RawInput::default(), |ui| {
        let font = FontId::proportional(size);
        for (idx, face) in grid.iter().enumerate() {
            let at = pos2(26. + 48. * (idx % 9) as f32, 26. + 48. * (idx / 9) as f32);
            ui.painter().text(
                at,
                Align2::CENTER_CENTER,
                face,
                font.clone(),
                Color32::WHITE,
            );
        }
    });
    output.textures_delta.clear();
    black_box(output);
    t.elapsed().as_secs_f64() * 1000.
}

fn grid_times(faces: &[&str], size: f32) -> anyhow::Result<Value> {
    let root = storage::user_root()?;
    let ctx = Context::default();
    anyhow::ensure!(
        emoji::attach(&ctx, &root),
        "Сначала установите набор эмодзи AyuGram"
    );
    draw(&ctx, &["Hello"], size);
    let mut cold = vec![];
    let mut cached = vec![];
    for page in faces.as_chunks::<72>().0 {
        cold.push(draw(&ctx, page, size));
        cached.push(draw(&ctx, page, size));
    }
    let first = cold[0];
    cold.sort_unstable_by(f64::total_cmp);
    cached.sort_unstable_by(f64::total_cmp);
    Ok(
        json!({"font_px":size,"faces":72,"pages":cold.len(),"first_ms":first,"new_grid_p50_ms":cold[cold.len()/2],"new_grid_p90_ms":cold[cold.len()*9/10],"repeat_p50_ms":cached[cached.len()/2]}),
    )
}
fn main() -> anyhow::Result<()> {
    let faces: Vec<_> = emoji::entries()
        .iter()
        .filter(|x| x.category != u8::MAX)
        .map(|x| x.value)
        .collect();
    let mut output = vec![];
    for size in [24., 16., 36., 48., 24.806667, 31.008333, 37.21, 15.] {
        output.push(grid_times(&faces, size)?);
    }
    println!("{}", json!(output));
    Ok(())
}
