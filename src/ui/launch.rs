use super::widgets::brand_icon;
use eframe::egui::*;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use eframe::egui_wgpu::{WgpuSetup, wgpu::MemoryHints};
use std::sync::Arc;

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum GpuHeap {
    Large,
    Balanced,
    #[default]
    Compact,
    Small,
}
impl GpuHeap {
    fn label(self) -> &'static str {
        match self {
            Self::Large => "large",
            Self::Balanced => "balanced",
            Self::Compact => "compact",
            Self::Small => "small",
        }
    }
    fn parse(s: &str) -> Option<Self> {
        [Self::Large, Self::Balanced, Self::Compact, Self::Small]
            .into_iter()
            .find(|v| v.label() == s)
    }
    fn hints(self) -> MemoryHints {
        const MIB: u64 = 1024 * 1024;
        match self {
            Self::Large => MemoryHints::Performance,
            Self::Balanced => MemoryHints::Manual {
                suballocated_device_memory_block_size: 16 * MIB..64 * MIB,
            },
            Self::Compact => MemoryHints::MemoryUsage,
            Self::Small => MemoryHints::Manual {
                suballocated_device_memory_block_size: 4 * MIB..16 * MIB,
            },
        }
    }
    fn configure(self, opts: &mut eframe::NativeOptions) {
        if let WgpuSetup::CreateNew(config) = &mut opts.wgpu_options.wgpu_setup {
            let device = Arc::clone(&config.device_descriptor);
            config.device_descriptor = Arc::new(move |adapter| {
                let mut description = device(adapter);
                description.memory_hints = self.hints();
                description
            });
        }
    }
}

fn allocator(frame: &eframe::Frame) -> Option<serde_json::Value> {
    let memory = frame
        .wgpu_render_state()?
        .device
        .generate_allocator_report()?;
    Some(serde_json::json!({
        "reserved_bytes":memory.total_reserved_bytes,
        "live_bytes":memory.total_allocated_bytes,
        "blocks":memory.blocks.len(),
        "allocations":memory.allocations.len()
    }))
}

#[derive(Clone, Default)]
pub struct Options {
    pub gpu_heap: GpuHeap,
    pub isolated: bool,
    pub demo_emoji: bool,
    pub demo: bool,
    pub light: bool,
    pub no_smooth: bool,
    pub free_run: bool,
    pub scene: String,
    pub capture: Option<PathBuf>,
    pub bench: Option<PathBuf>,
    pub size: Option<[f32; 2]>,
}
impl Options {
    pub fn parse(args: impl Iterator<Item = String>) -> Self {
        let mut opts = Self::default();
        let mut args = args.peekable();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--demo" => opts.demo = true,
                "--local-emoji" => opts.demo_emoji = true,
                "--isolated" => opts.isolated = true,
                "--light" => opts.light = true,
                "--instant" => opts.no_smooth = true,
                "--gpu-heap" => {
                    if let Some(mode) = args.next().as_deref().and_then(GpuHeap::parse) {
                        opts.gpu_heap = mode;
                    }
                }
                "--uncapped" => opts.free_run = true,
                "--scene" => opts.scene = args.next().unwrap_or_default(),
                "--capture" => opts.capture = args.next().map(PathBuf::from),
                "--bench" => opts.bench = args.next().map(PathBuf::from),
                "--size" => {
                    if let Some(s) = args.next()
                        && let Some((w, h)) = s.split_once('x')
                        && let (Ok(w), Ok(h)) = (w.parse::<u32>(), h.parse::<u32>())
                    {
                        opts.size = Some([w.clamp(420, 3840) as f32, h.clamp(560, 2160) as f32]);
                    }
                }
                _ => (),
            }
        }
        let login_shot = opts.capture.is_some()
            && matches!(
                opts.scene.as_str(),
                "login-qr"
                    | "login-qr-zoom"
                    | "login-qr-zoom-125"
                    | "login-qr-zoom-150"
                    | "login-qr-zoom-175"
                    | "login-qr-zoom-200"
                    | "login-qr-125"
                    | "login-qr-150"
                    | "login-qr-175"
                    | "login-qr-200"
                    | "login-phone"
                    | "login-scanned"
                    | "login-wait"
                    | "login-code"
                    | "login-resend"
                    | "login-password"
                    | "login-setup"
                    | "login-help"
                    | "login-region"
            );
        if opts.bench.is_some() || !opts.scene.is_empty() && opts.scene != "login" && !login_shot {
            opts.demo = true;
        }
        opts.isolated |= opts.demo || opts.capture.is_some();
        opts
    }

    pub fn native(&self) -> eframe::NativeOptions {
        let helper = self.capture.is_some() || self.bench.is_some();
        let viewport = ViewportBuilder::default()
            .with_title(if self.demo {
                "AyuRust · Демо"
            } else {
                "AyuRust"
            })
            .with_app_id("AyuRust.Desktop")
            .with_icon(brand_icon(96))
            .with_min_inner_size([420., 560.])
            .with_inner_size(self.size.unwrap_or([1240., 814.]))
            .with_active(!helper)
            .with_taskbar(!helper);
        let mut opts = eframe::NativeOptions {
            viewport,
            centered: true,
            persist_window: false,
            ..Default::default()
        };
        opts.wgpu_options.surface = eframe::egui_wgpu::SurfaceConfig::LOW_LATENCY;
        self.gpu_heap.configure(&mut opts);
        opts
    }
}

pub struct Perf {
    frames: u64,
    repeat_passes: u64,
    short_causes: std::collections::BTreeMap<String, u32>,
    start: Instant,
    last: Instant,
    pub fps: f32,
    samples: Vec<f64>,
    cpu: Vec<f64>,
    switch_cpu: Vec<f64>,
    pub(super) switched: bool,
    pub capture_target: std::cell::Cell<Option<ViewportId>>,
    sent: bool,
    pub opts: Options,
    pub renderer: String,
    pub arrivals: std::cell::Cell<u32>,
    pub retained: std::cell::Cell<usize>,
    pub copy_scan: std::cell::Cell<[u64; 5]>,
    pub removed: std::cell::Cell<[u64; 2]>,
    last_removal: u64,
    removal_cpu: Vec<f64>,
    pub download: std::cell::Cell<[u64; 4]>,
    pub translations: std::cell::Cell<[u64; 3]>,
    pub stickers: std::cell::Cell<[u64; 4]>,
    pub clips: std::cell::Cell<[u64; 5]>,
    pub mini: std::cell::Cell<[u64; 5]>,
    pub avatars: std::cell::Cell<[u64; 5]>,
    target: Option<Instant>,
    rate: f32,
}
impl Perf {
    pub fn new(opts: Options, ctx: &eframe::CreationContext<'_>) -> Self {
        let renderer = ctx
            .wgpu_render_state
            .as_ref()
            .map(|s| {
                let info = s.adapter.get_info();
                format!("{} · {:?}", info.name, info.backend)
            })
            .unwrap_or_else(|| "wgpu".into());
        Self {
            frames: 0,
            repeat_passes: 0,
            short_causes: Default::default(),
            start: Instant::now(),
            last: Instant::now(),
            fps: 0.,
            samples: Vec::new(),
            cpu: Vec::new(),
            switch_cpu: Vec::new(),
            switched: false,
            sent: false,
            capture_target: Default::default(),
            opts,
            renderer,
            arrivals: std::cell::Cell::new(0),
            removed: Default::default(),
            retained: Default::default(),
            copy_scan: Default::default(),
            last_removal: 0,
            removal_cpu: Vec::new(),
            translations: Default::default(),
            download: Default::default(),
            stickers: std::cell::Cell::new([0; 4]),
            clips: std::cell::Cell::new([0; 5]),
            mini: Default::default(),
            avatars: Default::default(),
            target: None,
            rate: 0.,
        }
    }
    pub(super) fn fixture_ready(&mut self) {
        self.start = Instant::now();
        self.last = self.start;
    }
    pub fn active(&self) -> bool {
        self.opts.bench.is_some()
    }
    pub fn elapsed(&self) -> f64 {
        self.start.elapsed().as_secs_f64()
    }
    pub fn begin(&mut self, ctx: &Context) -> Instant {
        // A discarded pass can be followed by a second layout in the same
        // frame. Both consume time, but only the final layout is presented.
        if ctx.current_pass_index() != 0 {
            self.repeat_passes += 1;
            return self.last;
        }
        self.switched = false;
        let now = Instant::now();
        let hz = ctx
            .input(|i| i.viewport().monitor_refresh_rate)
            .filter(|v| v.is_finite() && *v >= 24.)
            .unwrap_or(120.)
            .min(600.);
        let step = Duration::from_secs_f64(1. / hz as f64);
        let next = match self.target {
            Some(old) if (hz - self.rate).abs() < 0.1 && now <= old + step => {
                if now + step / 5 < old {
                    old
                } else {
                    old + step
                }
            }
            _ => now + step,
        };
        self.rate = hz;
        self.target = Some(next);
        let due = if self.active() && self.opts.free_run {
            now
        } else {
            next
        };
        ctx.data_mut(|data| data.insert_temp(Id::unique("animation-deadline"), due));
        let dt = (now - self.last).as_secs_f64();
        self.last = now;
        if dt > 0.0002 && dt < 0.1 {
            self.fps = if self.fps == 0. {
                (1. / dt) as f32
            } else {
                1. / (0.93 / self.fps + 0.07 * dt as f32)
            };
        }
        if self.active() && self.elapsed() > 1.0 {
            self.samples.push(dt * 1000.);
            if !self.opts.free_run && dt < 0.5 / (hz as f64) && self.short_causes.len() < 128 {
                let causes = ctx.repaint_causes();
                if causes.is_empty() {
                    *self.short_causes.entry("window".into()).or_default() += 1;
                } else {
                    for c in causes.iter().take(12) {
                        let file = c.file.rsplit(['/', '\\']).next().unwrap_or_default();
                        *self
                            .short_causes
                            .entry(format!("{file}:{}", c.line))
                            .or_default() += 1;
                    }
                }
            }
        }
        now
    }
    pub fn finish(&mut self, ctx: &Context, now: Instant, frame: &eframe::Frame) {
        if ctx.will_discard() {
            return;
        }
        self.frames += 1;
        if self.active() && self.elapsed() > 1.0 {
            let cpu = now.elapsed().as_secs_f64() * 1000.;
            self.cpu.push(cpu);
            if self.removed.get()[0] != self.last_removal {
                self.removal_cpu.push(cpu);
            }
            if self.switched {
                self.switch_cpu.push(cpu);
            }
        }
        self.last_removal = self.removed.get()[0];
        if self.sent {
            return;
        }
        if let Some(path) = self.opts.capture.clone() {
            if self.frames >= 5
                && self.elapsed()
                    > if self.opts.scene == "snapshot" {
                        1.95
                    } else if matches!(
                        self.opts.scene.as_str(),
                        "stream"
                            | "mini-player"
                            | "stream-speed"
                            | "resume"
                            | "long-video"
                            | "chapters"
                            | "mini-chapters"
                            | "video-link"
                    ) {
                        1.25
                    } else if self.opts.scene == "video" {
                        0.65
                    } else {
                        0.4
                    }
            {
                self.sent = true;
                let repaint = ctx.clone();
                let target = self.capture_target.get().unwrap_or(ViewportId::ROOT);
                ctx.send_viewport_cmd_to(
                    target,
                    ViewportCommand::Screenshot(ScreenshotCallback::new(move |im| {
                        let raw: Vec<u8> = im
                            .pixels()
                            .iter()
                            .flat_map(|p| p.to_srgba_unmultiplied())
                            .collect();
                        if let Err(e) = image::save_buffer(
                            &path,
                            &raw,
                            im.width() as u32,
                            im.height() as u32,
                            image::ColorType::Rgba8,
                        ) {
                            eprintln!("Capture failed {e}");
                        }
                        repaint.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close);
                        repaint.request_repaint_of(ViewportId::ROOT);
                    })),
                );
            }
            ctx.request_repaint_after_secs(0.01);
        } else if let Some(path) = &self.opts.bench {
            if self.elapsed() >= 9.0 {
                self.sent = true;
                let mut data = serde_json::json!({
                    "gpu":self.renderer,
                    "allocator":allocator(frame),
                    "gpu_heap":self.opts.gpu_heap.label(),
                    "repeat_passes":self.repeat_passes,
                    "short_interval_requests":self.short_causes,
                    "under_half_period":self.samples.iter().filter(|&&s|s<500./self.rate.max(1.) as f64).count(),
                    "display_hz":self.rate,
                    "uncapped":self.opts.free_run,
                    "initial_history":100_000,
                    "profiles": if self.opts.scene=="profiles-switch"{crate::storage::MAX_PROFILES}else{1},
                    "switched_frames":self.switch_cpu.len(),
                    "switch_ui_cpu_ms":stats(&mut self.switch_cpu),
                    "scene":self.opts.scene,
                    "clip_downloads":self.clips.get()[0],
                    "clip_texture_updates":self.clips.get()[1],
                    "clip_cache_hits":self.clips.get()[2],
                    "max_clip_cache_bytes":self.clips.get()[3],
                    "max_active_clips":self.clips.get()[4],
                    "sticker_documents":self.stickers.get()[0],
                    "sticker_texture_updates":self.stickers.get()[1],
                    "sticker_cache_hits":self.stickers.get()[2],
                    "max_sticker_frame_bytes":self.stickers.get()[3],
                    "incoming_messages":self.arrivals.get()*(1+u32::from(matches!(self.opts.scene.as_str(),"deluge"|"typeahead"|"avatars-bench"))),
                    "extra_dialogs":if matches!(self.opts.scene.as_str(),"deluge"|"typeahead"|"avatars-bench"){25_000}else{0},
                    "edits_to_first_message":self.arrivals.get(),
                    "older_messages":if self.opts.scene=="paging"{self.arrivals.get()/5*80}else{0},
                    "resize_sidebar":matches!(self.opts.scene.as_str(),"stress"|"deluge"|"paging"|"reflow"|"typeahead"|"translation-bench"|"transfer-bench"|"mini-bench"|"avatars-bench"|"prune"|"scatter"|"deleted-stress"|"deleted-flood"),
                    "translation_benchmark":if self.opts.scene=="translation-bench"{Some(serde_json::json!({
                      "prepared":192, "installed":self.translations.get()[0],"maximum_active":self.translations.get()[1],"frames_with_cache":self.translations.get()[2]
                    }))}else{None},
                    "mini_player":if self.opts.scene=="mini-bench"{Some(serde_json::json!({
                        "child_frames":self.mini.get()[0], "texture_updates":self.mini.get()[1], "video_received":self.mini.get()[2],
                        "loops":self.mini.get()[3], "last_position_ms":self.mini.get()[4]
                    }))}else{None},
                    "file_benchmark":if self.opts.scene=="transfer-bench"{Some(serde_json::json!({
                        "sha256_checked_bytes":self.download.get()[0],"progress_events":self.download.get()[1],"completed":self.download.get()[2]>0,"time_ms":self.download.get()[3],"synthetic":true
                    }))}else{None},
                    "avatar_sidebar":if self.opts.scene=="avatars-bench"{Some(serde_json::json!({
                        "collapsed_frames":self.avatars.get()[0], "full_frames":self.avatars.get()[1],
                        "transitions":self.avatars.get()[2],"max_visible_index":self.avatars.get()[3]
                    }))}else{None},
                    "resize_bubbles":self.opts.scene=="reflow",
                    "query_hz":if self.opts.scene=="typeahead"{30}else{0},
                    "kind":"main viewport UI frames, excludes 1s warm-up and repeated layout passes",
                    "smooth":!self.opts.no_smooth,
                    "measured_frames":self.samples.len(),
                    "fps":1000.*self.samples.len() as f64/self.samples.iter().sum::<f64>().max(1.),
                    "interval_ms":stats(&mut self.samples),
                    "ui_cpu_ms":stats(&mut self.cpu),
                    "viewport":[ctx.content_rect().width(),ctx.content_rect().height()],
                    "scale":ctx.pixels_per_point()
                });
                data["retained"] = serde_json::json!(self.retained.get());
                if self.opts.scene == "deleted-search" {
                    let [started, finished, slowest_us, since, bytes] = self.copy_scan.get();
                    data["copy_search"] = serde_json::json!({"started":started,"finished":finished,"active":since>0,"max_elapsed_ms":slowest_us as f64/1000.,"body_bytes":bytes});
                }
                if matches!(
                    self.opts.scene.as_str(),
                    "prune" | "scatter" | "deleted-flood"
                ) {
                    data["removal"] = serde_json::json!({
                        "batches":self.removed.get()[0],"messages":self.removed.get()[1],"measured_frames":self.removal_cpu.len(),"ui_cpu_ms":stats(&mut self.removal_cpu)
                    });
                }
                if let Ok(raw) = serde_json::to_vec_pretty(&data) {
                    let _ = std::fs::write(path, raw);
                }
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            request_animation(ctx);
        } else {
            ctx.request_repaint_after(Duration::from_secs(30));
        }
    }
}
/// Schedule just the next animation step. Input and network events always
/// repaint immediately. The active monitor is queried once per frame.
pub fn request_animation(ctx: &Context) {
    request_after(ctx, Duration::ZERO);
}
/// A decoded frame can wait for the next display interval. User input and
/// network replies still trigger a repaint as soon as they arrive.
pub fn request_after(ctx: &Context, minimum: Duration) {
    let due = ctx.data(|data| data.get_temp::<Instant>(Id::unique("animation-deadline")));
    let delay = due
        .map_or(Duration::ZERO, |deadline| {
            deadline.saturating_duration_since(Instant::now())
        })
        .max(minimum);
    if delay.is_zero() {
        ctx.request_repaint();
    } else {
        ctx.request_repaint_after(delay);
    }
}

fn stats(v: &mut [f64]) -> serde_json::Value {
    v.sort_by(f64::total_cmp);
    let p = |percent: usize| {
        v.get(v.len().saturating_sub(1) * percent / 100)
            .copied()
            .unwrap_or_default()
    };
    serde_json::json!({"min":p(0),"p50":p(50),"p95":p(95),"p99":p(99),"max":p(100),"over_16_7ms":v.iter().filter(|&&x|x>16.7).count()})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repeated_layout_counts_once_keeps_original_animation_deadline_and_combines_cpu_time() {
        let ctx = Context::default();
        let info = eframe::CreationContext::_new_kittest(ctx.clone());
        let frame = eframe::Frame::_new_kittest();
        let mut perf = Perf::new(
            Options::parse(["--bench".into(), "unused.json".into()].into_iter()),
            &info,
        );
        perf.start = Instant::now() - Duration::from_secs(2);
        let mut stamp = None;
        let mut pass = 0;
        let mut out = ctx.run_ui(RawInput::default(), |ui| {
            let now = perf.begin(ui.ctx());
            if pass == 0 {
                stamp = Some((now, perf.target));
                perf.switched = true;
                ui.ctx().request_discard("test second layout");
            } else {
                assert_eq!(stamp, Some((now, perf.target)));
            }
            pass += 1;
            perf.finish(ui.ctx(), now, &frame);
        });
        out.textures_delta.clear();
        assert_eq!(pass, 2);
        assert_eq!(perf.frames, 1);
        assert_eq!(perf.repeat_passes, 1);
        assert_eq!(perf.samples.len(), 1);
        assert_eq!(perf.cpu.len(), 1);
        assert_eq!(perf.switch_cpu.len(), 1);
        assert!(allocator(&frame).is_none());
    }
    #[test]
    fn gpu_heap_options_are_explicit_and_do_not_change_the_scene() {
        for mode in [
            GpuHeap::Compact,
            GpuHeap::Large,
            GpuHeap::Small,
            GpuHeap::Balanced,
        ] {
            let opts = Options::parse(["--gpu-heap".into(), mode.label().to_owned()].into_iter());
            assert_eq!(opts.gpu_heap, mode);
            assert!(!opts.demo && !opts.isolated);
            assert!(matches!(
                opts.native().wgpu_options.wgpu_setup,
                WgpuSetup::CreateNew(_)
            ));
        }
    }
}
