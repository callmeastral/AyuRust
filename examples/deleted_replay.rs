//! Record the deletion example from egui's own render target. No desktop,
//! session, clipboard, input, camera or Telegram connection is used.
//! cargo run --locked --release --example deleted_replay -- preview.gif
use ayurust::ui::{AyuApp, launch::Options};
use color_quant::NeuQuant;
use eframe::{App, Frame, egui::*};
use gif::{DisposalMethod, Encoder, Repeat};
use std::{
    collections::{BTreeMap, HashMap},
    io::BufWriter,
    path::PathBuf,
    sync::{Arc, Mutex},
};

type Frames = Arc<Mutex<BTreeMap<u64, Arc<ColorImage>>>>;

struct Recorder {
    app: AyuApp,
    frames: Frames,
    started: Option<f64>,
    next: u64,
    count: u32,
}

impl App for Recorder {
    fn raw_input_hook(&mut self, _: &Context, raw: &mut RawInput) {
        raw.events.clear();
        raw.hovered_files.clear();
        raw.dropped_files.clear();
    }
    fn ui(&mut self, ui: &mut Ui, frame: &mut Frame) {
        self.app.ui(ui, frame);
        let ctx = ui.ctx();
        if ctx.will_discard() {
            return;
        }
        let now = ctx.input(|i| i.time);
        let ms = ((now - *self.started.get_or_insert(now)) * 1000.).round() as u64;
        if ms >= 2280 {
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }
        if ms >= self.next && self.count < 24 {
            let frames = self.frames.clone();
            let timestamp = if self.count == 0 { 0 } else { ms };
            self.count += 1;
            self.next = if self.count == 1 { 1210 } else { ms + 34 };
            ctx.send_viewport_cmd(ViewportCommand::Screenshot(ScreenshotCallback::new(
                move |im| {
                    if im.width() * im.height() <= 2_500_000 {
                        frames.lock().unwrap().insert(timestamp, im);
                    }
                },
            )));
        }
        ctx.request_repaint_after_secs(0.008);
    }
    fn on_exit(&mut self) {
        self.app.on_exit();
    }
    fn clear_color(&self, visuals: &Visuals) -> [f32; 4] {
        self.app.clear_color(visuals)
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = PathBuf::from(std::env::args_os().nth(1).ok_or("Choose a new .gif path")?);
    if path.extension().is_none_or(|ext| ext != "gif") || path.exists() {
        return Err("Choose a new .gif path".into());
    }
    let opts = Options::parse(
        [
            "--isolated",
            "--demo",
            "--scene",
            "deleted-live",
            "--size",
            "502x658",
        ]
        .into_iter()
        .map(String::from),
    );
    let mut native = opts.native();
    native.viewport = native
        .viewport
        .with_active(false)
        .with_taskbar(false)
        .with_resizable(false);
    let frames = Frames::default();
    let data = frames.clone();
    eframe::run_native(
        "AyuRust offline preview",
        native,
        Box::new(move |cc| {
            Ok(Box::new(Recorder {
                app: AyuApp::new(cc, opts),
                frames: data,
                started: None,
                next: 490,
                count: 0,
            }))
        }),
    )?;
    let mut samples = Vec::new();
    let mut prev: Option<Arc<ColorImage>> = None;
    for (t, image) in frames.lock().unwrap().iter() {
        if let Some(last) = &prev {
            if last.resolution() != image.resolution() {
                return Err("Preview window changed size".into());
            }
            if last.pixels() == image.pixels() {
                continue;
            }
        }
        samples.push((*t, image.clone()));
        prev = Some(image.clone());
    }
    if samples.len() < 3 {
        return Err("No visible transition in the preview".into());
    }
    let palette_samples = samples
        .iter()
        .flat_map(|(_, image)| image.pixels().iter().step_by(43))
        .flat_map(|pixel| pixel.to_srgba_unmultiplied())
        .collect::<Vec<_>>();
    let palette = NeuQuant::new(1, 256, &palette_samples);
    let w = samples[0].1.width();
    let h = samples[0].1.height();
    let file = std::fs::File::create_new(path)?;
    let mut dest = BufWriter::new(file);
    // One palette for the entire clip. Only refresh the rows that changed,
    // so static text and icons can't flicker between quantization passes.
    let mut gif = Encoder::new(
        &mut dest,
        w.try_into()?,
        h.try_into()?,
        &palette.color_map_rgb(),
    )?;
    gif.set_repeat(Repeat::Infinite)?;
    let mut previous: Vec<u8> = vec![];
    let mut colors = HashMap::new();
    for (i, (start, image)) in samples.iter().enumerate() {
        let until = samples.get(i + 1).map_or(3850, |(t, _)| *t);
        let indexed = image
            .pixels()
            .iter()
            .map(|pixel| {
                *colors
                    .entry(*pixel)
                    .or_insert_with(|| palette.index_of(&pixel.to_srgba_unmultiplied()) as u8)
            })
            .collect::<Vec<_>>();
        let (top, bottom) = if previous.is_empty() {
            (0, h)
        } else {
            let changed = indexed.chunks_exact(w).zip(previous.chunks_exact(w));
            let top = changed.clone().position(|(a, b)| a != b).unwrap_or(0);
            let last = changed.clone().rposition(|(a, b)| a != b).unwrap_or(top);
            (top, last + 1)
        };
        gif.write_frame(&gif::Frame {
            width: w.try_into()?,
            height: (bottom - top).try_into()?,
            top: top.try_into()?,
            buffer: (&indexed[top * w..bottom * w]).into(),
            dispose: DisposalMethod::Keep,
            delay: ((until + 5) / 10 - (start + 5) / 10).max(2).try_into()?,
            ..Default::default()
        })?;
        previous = indexed;
    }
    std::io::Write::flush(gif.into_inner()?)?;
    println!(
        "Recorded {} frames from the offline example.",
        samples.len()
    );
    Ok(())
}
