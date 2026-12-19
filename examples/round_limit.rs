//! Offline endurance test for the full-length video note. Does not open
//! any recording or playback device and does not save the encoded message.
use anyhow::{Result, bail, ensure};
use ayurust::video::{
    Decoder, Packet,
    round::{FPS, FRAMES, SAMPLES, SIDE, encode},
};
use eframe::egui::{Color32, ColorImage, Context};
use std::time::{Duration, Instant};

fn main() -> Result<()> {
    let material = image::load_from_memory(include_bytes!("../assets/flight.png"))?.into_rgb8();
    let rgb = image::imageops::resize(
        &material,
        SIDE as u32,
        SIDE as u32,
        image::imageops::FilterType::Triangle,
    );
    let still = ColorImage::from_rgb([SIDE, SIDE], &rgb);
    let at = Instant::now();
    let mut last = at;
    let mut samples = vec![];
    let note = encode(
        (0..FRAMES).map(|f| {
            let mut image = still.clone();
            let t = std::f32::consts::TAU * f as f32 / (FPS * 3) as f32;
            let dx = (32. * t.cos()) as i32;
            let dy = (24. * (2. * t).sin()) as i32;
            let mid = SIDE as i32 / 2;
            for y in -24i32..=24 {
                for x in -24i32..=24 {
                    if x * x + y * y < 576 {
                        image[((mid + dx + x) as usize, (mid + dy + y) as usize)] = Color32::WHITE;
                    }
                }
            }
            let pcm = (0..SAMPLES)
                .map(|i| {
                    let phase = (f * SAMPLES + i) % 480;
                    (1500. * (std::f32::consts::TAU * phase as f32 / 480.).sin()) as i16
                })
                .collect();
            let now = Instant::now();
            samples.push((now - last).as_secs_f64() * 1000.);
            last = now;
            (image, pcm)
        }),
        true,
    )?;
    let elapsed = at.elapsed();
    samples.sort_by(f64::total_cmp);
    println!(
        "frames={} bytes={} duration={} streaming={} elapsed={:.3} s fps={:.2} p95={:.3} p99={:.3} max={:.3} ms",
        FRAMES,
        note.data.as_ref().len(),
        note.duration,
        note.streaming,
        elapsed.as_secs_f64(),
        FRAMES as f64 / elapsed.as_secs_f64(),
        samples[FRAMES * 95 / 100],
        samples[FRAMES * 99 / 100],
        samples[FRAMES - 1]
    );
    ensure!(note.valid() && note.streaming && note.sound);
    for origin in [0, 58000] {
        let start = Instant::now();
        let decoder = Decoder::start(&Context::default(), note.data.clone(), origin)?;
        let mut count = 0;
        let mut prev = 0;
        let mut info = false;
        loop {
            ensure!(
                start.elapsed() < Duration::from_secs(120),
                "decoder timeout"
            );
            match decoder.poll() {
                Some(Packet::Info { duration, audio }) => {
                    println!("origin={origin} container={duration} ms audio={audio}");
                    ensure!(audio && (59900..=60000).contains(&duration));
                    info = true;
                }
                Some(Packet::Frame { timestamp, image }) => {
                    ensure!(
                        timestamp >= prev
                            && timestamp <= 60000
                            && image.resolution() == [SIDE, SIDE]
                    );
                    if count == 0 {
                        ensure!(timestamp.abs_diff(origin) <= 40);
                    }
                    count += 1;
                    prev = timestamp;
                }
                Some(Packet::End { duration }) => {
                    println!("decoded={count} last={prev} end={duration} ms");
                    ensure!(info && prev >= 59800 && (59900..=60000).contains(&duration));
                    if origin == 0 {
                        ensure!(count == FRAMES);
                    }
                    break;
                }
                Some(Packet::Error(e)) => bail!(e),
                None => std::thread::park_timeout(Duration::from_micros(300)),
            }
        }
    }
    Ok(())
}
