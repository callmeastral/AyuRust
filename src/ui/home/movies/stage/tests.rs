use super::*;

struct Fixture {
    d: Desk,
    ctx: Context,
    pref: Prefs,
    perf: Perf,
    _feed: crate::stream::Feeder,
    cursor: crate::stream::Cursor,
    id: ViewportId,
    frame_id: TextureId,
}

impl Fixture {
    fn prepare(mode: Mode) -> Self {
        let ctx = Context::default();
        crate::ui::theme::install_fonts(&ctx);
        let pref = Prefs::default();
        Theme::new(&pref).apply(&ctx);
        ctx.set_embed_viewports(false);
        let opts = Options::parse(["--demo".to_owned()].into_iter());
        let perf = Perf::new(
            opts.clone(),
            &eframe::CreationContext::_new_kittest(ctx.clone()),
        );
        let mut d = Desk::demo(&opts);
        d.demo_history(104, 90);
        let object = d.histories[&104].get(89).unwrap().media.object_id;
        let mut player = Movie::open((104, 89), 0, 95_000, false);
        player.document = object;
        player.ticket = None;
        player.position = 45_679.;
        player.has_sound = true;
        player.mute = true;
        player.paused = true;
        player.set_rate(150);
        let frame = ctx.load_texture(
            "detached-probe",
            ColorImage::new([2, 1], vec![Color32::WHITE, Color32::BLACK]),
            TextureOptions::NEAREST,
        );
        let frame_id = frame.id();
        player.texture = Some(frame);
        let (session, _feed) = crate::stream::Stream::pair(object, 81234).unwrap();
        let cursor = session.cursor();
        player.stream = Some(session);
        d.movie = Some(player);
        d.undock(&ctx, mode, false);
        let id = d.cinema.as_ref().unwrap().id;
        Self {
            d,
            ctx,
            pref,
            perf,
            _feed,
            cursor,
            id,
            frame_id,
        }
    }
    fn parent(&mut self) -> FullOutput {
        let input = RawInput {
            screen_rect: Some(xy(0., 0., 1200., 880.)),
            ..Default::default()
        };
        let mut out = self.ctx.run_ui(input, |ui| {
            self.d.cinema_tick(ui.ctx(), &self.pref, &self.perf)
        });
        out.textures_delta.clear();
        out
    }
    fn child(&mut self, key: Option<Key>, close: bool) -> FullOutput {
        let callback = self.parent().viewport_output[&self.id]
            .viewport_ui_cb
            .as_ref()
            .unwrap()
            .clone();
        let mut input = RawInput {
            viewport_id: self.id,
            focused: true,
            screen_rect: Some(xy(0., 0., 420., 270.)),
            ..Default::default()
        };
        let view = input.viewports.entry(self.id).or_default();
        view.focused = Some(true);
        view.parent = Some(ViewportId::ROOT);
        if close {
            view.events.push(ViewportEvent::Close);
        }
        if let Some(key) = key {
            for pressed in [true, false] {
                input.events.push(egui::Event::Key {
                    key,
                    physical_key: Some(key),
                    modifiers: Modifiers::NONE,
                    pressed,
                    repeat: false,
                });
            }
        }
        let mut out = self.ctx.run_ui(input, |ui| callback(ui));
        out.textures_delta.clear();
        out
    }
}

#[test]
fn detached_stream_returns_same_texture_position_audio_and_buffer_after_mode_changes() {
    use std::io::Seek;
    let mut w = Fixture::prepare(Mode::Mini);
    let parent = w.parent();
    let child = &parent.viewport_output[&w.id];
    assert!(child.class == ViewportClass::Deferred);
    assert_eq!(child.builder.window_level, Some(WindowLevel::AlwaysOnTop));
    assert_eq!(child.builder.decorations, Some(false));
    assert_eq!(child.builder.fullscreen, Some(false));
    assert!(w.d.movie.is_none() && !w.d.sheet.open());
    w.child(None, false);
    w.child(Some(Key::Minus), false);
    w.child(Some(Key::ArrowUp), false);
    w.child(Some(Key::F), false);
    assert_eq!(
        w.parent().viewport_output[&w.id].builder.fullscreen,
        Some(true)
    );
    w.child(Some(Key::Escape), false);
    assert_eq!(
        w.parent().viewport_output[&w.id].builder.fullscreen,
        Some(false)
    );
    w.child(Some(Key::P), false);
    w.parent();
    assert!(w.d.cinema.is_none());
    assert!(matches!(w.d.sheet, Sheet::Movie(104, 89)));
    let movie = w.d.movie.as_ref().unwrap();
    assert!(movie.paused && !movie.mute && movie.stream.is_some() && movie.ticket.is_none());
    assert_eq!((movie.volume, movie.rate, movie.position), (5, 125, 45679.));
    assert_eq!(movie.texture.as_ref().unwrap().id(), w.frame_id);
    assert!(w.cursor.rewind().is_ok());
    assert!(w.d.queue.is_empty());
}

#[test]
fn detached_close_and_stale_callbacks_never_keep_a_stream_alive() {
    use std::io::Seek;
    for action in 0..6 {
        let mut w = Fixture::prepare(Mode::Mini);
        let child = w.parent().viewport_output[&w.id]
            .viewport_ui_cb
            .as_ref()
            .unwrap()
            .clone();
        match action {
            0 => {
                w.child(None, true);
            }
            1 => w.pref.streamer = true,
            2 => {
                w.d.histories.get_mut(&104).unwrap().remove(&[89]);
            }
            3 => {
                w.d.histories
                    .get_mut(&104)
                    .unwrap()
                    .update(89, |m| m.media.object_id += 1);
            }
            4 => w.d.hide_for_lock(&w.ctx, None, &w.pref),
            _ => w.d.stop_audio(),
        }
        w.parent();
        assert!(w.d.movie.is_none() && w.d.cinema.is_none(), "{action}");
        assert!(w.cursor.rewind().is_err(), "{action}");
        drop(child);
    }
}

#[test]
fn direct_fullscreen_returns_to_dialog_and_never_replaces_an_open_form() {
    let mut w = Fixture::prepare(Mode::Full);
    w.d.sheet = Sheet::Settings;
    w.child(Some(Key::Escape), false);
    w.parent();
    assert!(matches!(w.d.sheet, Sheet::Settings) && w.d.cinema.is_some());
    w.d.sheet = Sheet::None;
    w.child(Some(Key::Escape), false);
    w.parent();
    assert!(matches!(w.d.sheet, Sheet::Movie(104, 89)) && w.d.cinema.is_none());
}

#[test]
fn mini_player_initial_geometry_tracks_aspect_ratio_with_readable_controls() {
    for dim in [
        vec2(1., 1.),
        vec2(480., 1920.),
        vec2(1920., 300.),
        vec2(1280., 720.),
    ] {
        let extent = size(dim);
        assert!((312.0..=530.0).contains(&extent.x));
        assert!((212.0..=514.0).contains(&extent.y));
        if dim.x == 1280. {
            assert!((extent.x / extent.y - 16. / 9.).abs() < 0.01);
        }
    }
}

#[test]
fn clicking_same_message_in_chat_reattaches_instead_of_downloading_again() {
    let mut w = Fixture::prepare(Mode::Mini);
    w.parent();
    w.d.watch(104, 89);
    assert!(w.d.cinema.is_none());
    let m = w.d.movie.as_ref().unwrap();
    assert_eq!(m.texture.as_ref().unwrap().id(), w.frame_id);
    assert_eq!(m.position, 45679.);
    assert!(w.d.queue.is_empty());
}

#[test]
fn playback_close_from_detached_window_keeps_last_viewed_position_for_opted_in_profile() {
    let mut w = Fixture::prepare(Mode::Mini);
    w.d.playback_enabled(true);
    w.d.histories
        .get_mut(&104)
        .unwrap()
        .update(89, |m| m.media.seconds = Some(95));
    w.d.cinema
        .as_ref()
        .unwrap()
        .lock()
        .player
        .as_mut()
        .unwrap()
        .clock = Some(Instant::now());
    w.child(None, true);
    w.parent();
    assert!(w.d.cinema.is_none());
    assert_eq!(w.d.resume_at(w.d.histories[&104].get(89).unwrap()), 45_679);
    w.d.playback_enabled(false);
    assert_eq!(w.d.local.playback.count(), 0);
}
