//! The preview opened at sign-in shares the window, never the live profile,
//! its preference writer or the preferences used by background accounts.
use super::*;
use crate::ui::emoji::{self, Source};

pub(super) struct Preview {
    pub(super) original: Prefs,
    zoom: f32,
    emoji: Source,
}

impl AyuApp {
    pub(super) fn begin_preview(&mut self, ctx: &egui::Context) {
        if self.preview.is_some()
            || self.desk.is_some()
            || self.locked.is_some()
            || self.bridge.is_some()
        {
            return;
        }
        self.save();
        let emoji = emoji::source(ctx);
        let fresh = Prefs {
            dark: self.prefs.dark,
            follow_system: self.prefs.follow_system,
            system_emoji: emoji != Source::Active,
            ..Default::default()
        };
        self.preview = Some(Preview {
            original: std::mem::replace(&mut self.prefs, fresh),
            zoom: ctx.zoom_factor(),
            emoji,
        });
        self.active_profile = None;
        self.access = Access::default();
        sessions::clear_editor(ctx);
        self.panel_wheel = PanelWheel::default();
        self.launch_demo();
        ctx.request_repaint();
    }

    pub(super) fn restore_preview_settings(&mut self, ctx: Option<&egui::Context>) {
        let Some(preview) = self.preview.take() else {
            return;
        };
        self.prefs = preview.original;
        self.dirty = None;
        if let Some(ctx) = ctx {
            if ctx.zoom_factor() != preview.zoom {
                ctx.set_zoom_factor(preview.zoom);
            }
            if emoji::source(ctx) != preview.emoji {
                if preview.emoji == Source::Active {
                    emoji::reactivate(ctx);
                } else {
                    emoji::system(ctx);
                }
            }
            self.panel_wheel = PanelWheel::default();
            self.last_input = Instant::now();
        }
    }

    pub(super) fn end_preview(&mut self, ctx: &egui::Context) {
        if self.desk.as_ref().is_none_or(|d| !d.offline()) {
            return;
        }
        if self.preview.is_none() {
            // The explicit --demo mode must never promote itself into an
            // authenticated process or offer a form that cannot sign in.
            self.quitting = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        self.sessions.clear_samples();
        self.desk = None;
        sessions::clear_editor(ctx);
        self.restore_preview_settings(Some(ctx));
        self.load_profile(ctx, false);
        ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::App;
    use std::fs;

    fn app(demo: bool) -> (AyuApp, egui::Context) {
        let ctx = egui::Context::default();
        let cc = eframe::CreationContext::_new_kittest(ctx.clone());
        let app = AyuApp::new(
            &cc,
            Options {
                isolated: true,
                demo,
                ..Default::default()
            },
        );
        (app, ctx)
    }

    #[test]
    fn demo_from_login_restores_exact_preferences_and_a_fresh_editor_without_writes() {
        let (mut app, ctx) = app(false);
        let root =
            std::env::temp_dir().join(format!("ayurust-view-test-{}", rand::random::<u64>()));
        assert!(!root.exists());
        app.root = Some(root.clone());
        app.prefs.profile = 1;
        app.prefs.streamer = true;
        app.prefs.wheel_scale = 2.;
        app.prefs.dark = false;
        app.prefs.deleted_mark = "снято".into();
        app.last_save = app.prefs.clone();
        let original = app.prefs.clone();
        app.load_profile(&ctx, false);
        app.access
            .set_keys(&Keys::parse("98765", &"f".repeat(32), "").unwrap());
        app.begin_preview(&ctx);
        assert!(app.active_profile.is_none());
        assert!(app.desk.as_ref().unwrap().offline());
        assert!(app.access.api_id.is_empty() && app.access.hash.is_empty());
        assert!(!app.prefs.streamer && !app.prefs.dark && app.prefs.profile == 0);
        assert_ne!(app.prefs.deleted_mark, "снято");
        assert_eq!(app.preview.as_ref().unwrap().original, original);
        app.prefs.dark = true;
        app.prefs.smooth = !original.smooth;
        app.prefs.wheel_scale = 1.8;
        app.prefs.system_emoji = !original.system_emoji;
        app.save();
        app.home_action(Navigation::Switch(2), &ctx);
        app.save();
        assert!(app.writer.is_none() && !root.exists());
        app.home_action(Navigation::Login, &ctx);
        assert!(app.preview.is_none() && app.desk.is_none());
        assert!(app.access.api_id.is_empty() && app.access.hash.is_empty());
        assert_eq!(app.prefs, original);
        assert_eq!(app.last_save, original);
        assert_eq!(app.profile().unwrap().slot, 1);
        assert!(!app.quitting && !root.exists());
        app.on_exit();
        assert!(!root.exists());
    }

    #[test]
    fn closing_the_demo_while_the_login_prefs_are_pending_saves_only_the_login_value() {
        let (mut app, ctx) = app(false);
        let root =
            std::env::temp_dir().join(format!("ayurust-view-test-{}", rand::random::<u64>()));
        fs::create_dir(&root).unwrap();
        app.root = Some(root.clone());
        app.prefs.smooth = false;
        app.prefs.wheel_scale = 1.5;
        app.dirty = Some(Instant::now());
        let original = app.prefs.clone();
        app.begin_preview(&ctx);
        app.prefs.wheel_scale = 2.25;
        app.prefs.deleted_mark = "demo".into();
        app.save();
        app.on_exit();
        assert_eq!(Prefs::load(&root).unwrap(), original);
        fs::remove_file(root.join("preferences.json")).unwrap();
        fs::remove_dir(&root).unwrap();
    }

    #[test]
    fn standalone_exit_closes_instead_of_showing_a_disconnected_login() {
        let (mut app, ctx) = app(true);
        assert!(app.desk.as_ref().unwrap().offline());
        app.home_action(Navigation::Login, &ctx);
        assert!(app.quitting);
        assert!(app.bridge.is_none() && app.root.is_none() && app.writer.is_none());
    }
}
