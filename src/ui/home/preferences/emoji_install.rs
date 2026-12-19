use super::*;
use crate::ui::emoji::{self, Source, download};

#[derive(Default)]
pub(in crate::ui::home) struct EmojiInstall {
    running: Option<download::Task>,
    error: Option<String>,
    clear_next_pass: bool,
}

impl Desk {
    pub(in crate::ui::home) fn emoji_install_tick(&mut self, ctx: &Context, prefs: &mut Prefs) {
        // egui may only replace its glyph atlas on the next pass if the current
        // frame has already measured text. Drop any galleys laid out in between.
        if std::mem::take(&mut self.emoji_install.clear_next_pass) {
            self.viewport.clear_layouts();
        }
        let Some(task) = &self.emoji_install.running else {
            return;
        };
        let Some(result) = task.poll() else { return };
        let cancelled = task.step() == download::CANCELLED;
        self.emoji_install.running = None;
        if cancelled {
            self.notify("Загрузка эмодзи отменена");
            return;
        }
        match result {
            Ok(root) if emoji::attach(ctx, &root) => {
                prefs.system_emoji = false;
                self.emoji_install.clear_next_pass = true;
                self.viewport.clear_layouts();
                self.notify("Установлены эмодзи Mac из AyuGram");
            }
            Ok(_) => self.emoji_install.error = Some("Не удалось открыть загруженный набор".into()),
            Err(reason) => self.emoji_install.error = Some(reason),
        }
        if self.emoji_install.error.is_some() {
            self.notify(
                "Не удалось установить эмодзи. Откройте настройки сообщений, чтобы повторить",
            );
        }
        ctx.request_repaint();
    }

    fn switch_emoji(&mut self, ctx: &Context, prefs: &mut Prefs, mac: bool) {
        let source = emoji::source(ctx);
        let changed = match (source, mac) {
            (Source::Active, false) => {
                emoji::system(ctx);
                true
            }
            (Source::Installed, true) => {
                let opened = emoji::reactivate(ctx);
                if !opened {
                    self.emoji_install.error = Some("Локальный набор недоступен".into());
                }
                opened
            }
            _ => false,
        };
        if changed {
            self.emoji_install.error = None;
            prefs.system_emoji = !mac;
            self.emoji_install.clear_next_pass = true;
            self.viewport.clear_layouts();
            ctx.request_repaint();
        }
    }

    pub(super) fn emoji_picker_style(&mut self, f: &mut Form, prefs: &mut Prefs) {
        let ctx = f.ui.ctx().clone();
        let source = emoji::source(&ctx);
        let active = source == Source::Active;
        let style = "Стиль эмодзи";
        if source != Source::Missing {
            if let Some(i) = f.choice(style, &["Windows", "Mac · AyuGram"], usize::from(active)) {
                self.switch_emoji(&ctx, prefs, i == 1);
            }
        } else {
            f.header(style);
        }
        let r = f.row(50.);
        let p = f.ui.painter();
        let t = f.t;
        p.rect_filled(r, 11, t.surface);
        for (i, glyph) in ["😀", "😍", "🥹", "🔥", "🥳", "😎", "❤️", "👍🏽"]
            .into_iter()
            .enumerate()
        {
            let w = r.width() / 8.;
            text(
                p,
                r.left_center() + vec2(w * (i as f32 + 0.5), 0.),
                Align2::CENTER_CENTER,
                glyph,
                emoji_font((w * 0.64).clamp(16., 26.)),
                t.text,
            );
        }
        if let Some(job) = &self.emoji_install.running {
            let n = job.step();
            let title = match n {
                0 => "Соединение с GitHub…".into(),
                download::CANCELLED => "Отменяем загрузку…".into(),
                download::SAVING => "Сохраняем набор…".into(),
                _ => format!("Загрузка эмодзи · {n} из {}", download::SAVING - 1),
            };
            f.note(&title);
            let progress = f.row(5.);
            let paint = f.ui.painter();
            paint.rect_filled(progress, 3, t.surface);
            if n != download::CANCELLED {
                let fraction = f32::from(n) / f32::from(download::SAVING);
                paint.rect_filled(
                    Rect::from_min_size(
                        progress.min,
                        vec2(progress.width() * fraction, progress.height()),
                    ),
                    3,
                    t.accent,
                );
            }
            if n < download::SAVING && f.action(Icon::Close, "Отменить загрузку", false)
            {
                job.cancel();
            }
        } else if source == Source::Missing {
            if let Some(message) = self.emoji_install.error.as_deref() {
                f.note(message);
            }
            if self.offline() {
                f.note("В демо загрузка отключена. После входа здесь можно установить набор Mac из AyuGram.");
            } else {
                f.note("Файлы из AyuGram Desktop на GitHub. Загрузка через подключение Windows, без прокси Telegram. На диске около 96 МБ.");
                if f.action(Icon::Download, "Установить эмодзи Mac · 9,1 МБ", false)
                {
                    match crate::storage::user_root()
                        .and_then(|dir| download::Task::start(dir, &ctx))
                    {
                        Ok(task) => {
                            self.emoji_install.error = None;
                            self.emoji_install.running = Some(task);
                            ctx.request_repaint();
                        }
                        Err(_) => {
                            self.emoji_install.error = Some("Не удалось запустить установку".into())
                        }
                    }
                }
            }
        }
        f.divider();
    }
}
