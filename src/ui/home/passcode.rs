use super::*;
use zeroize::Zeroizing;

#[derive(Default)]
pub(super) struct Form {
    old: Zeroizing<String>,
    new: Zeroizing<String>,
    again: Zeroizing<String>,
    remove: bool,
    task: Option<std::thread::JoinHandle<Result<bool, String>>>,
}
impl Drop for Form {
    fn drop(&mut self) {
        if let Some(task) = self.task.take() {
            let _ = task.join();
        }
    }
}
impl Form {
    fn clear(&mut self) {
        self.old = Default::default();
        self.new = Default::default();
        self.again = Default::default();
        self.remove = false;
    }
}
impl Desk {
    pub(super) fn passcode_form(&mut self, ui: &mut Ui, r: Rect, t: Theme) {
        if self.checking_out {
            self.sheet = Sheet::None;
            self.notify("Завершается сеанс");
            return;
        }
        let Some(profile) = self.profile.clone() else {
            self.sheet = Sheet::None;
            return;
        };
        let data = &mut self.passcode;
        let p = ui.painter().clone();
        if data.task.is_some() {
            text(
                &p,
                r.center(),
                Align2::CENTER_CENTER,
                "Обновляем защиту профиля…",
                normal(14.),
                t.soft,
            );
            ui.ctx().request_repaint_after_secs(0.2);
            return;
        }
        let protected = profile.unlocked();
        let x = r.left();
        let y = r.top();
        let w = r.width();
        let notice = if protected {
            "Старый пароль нужен для смены или отключения защиты. Настройка относится только к текущему профилю."
        } else {
            "Запомните пароль. Он защищает вход и черновики на этом компьютере. Восстановить его через Telegram нельзя."
        };
        let g = p.layout(notice.to_string(), normal(14.), t.soft, w);
        p.galley(r.min, g, t.soft);
        let mut top = y + 76.;
        if protected {
            field(
                ui,
                "old-local",
                xy(x, top, w, 43.),
                &mut data.old,
                "Текущий локальный пароль",
                true,
                t,
            );
            top += 53.;
        }
        if !data.remove {
            field(
                ui,
                "new-local",
                xy(x, top, w, 43.),
                &mut data.new,
                "Новый пароль от 6 символов",
                true,
                t,
            );
            field(
                ui,
                "again-local",
                xy(x, top + 53., w, 43.),
                &mut data.again,
                "Повторите пароль",
                true,
                t,
            );
        }
        if protected {
            toggle(
                ui,
                "remove-code",
                xy(r.right() - 45., r.bottom() - 101., 45., 36.),
                &mut data.remove,
                t,
            );
            line(
                &p,
                r.left_bottom() + vec2(0., -83.),
                w - 65.,
                "Отключить локальный пароль",
                normal(14.),
                t.soft,
            );
        }
        let label = if data.remove {
            "Отключить пароль"
        } else if protected {
            "Сменить пароль"
        } else {
            "Установить пароль"
        };
        if !button(
            ui,
            "set-code",
            xy(x, r.bottom() - 43., w, 43.),
            label,
            true,
            t,
        )
        .clicked()
        {
            return;
        }
        if protected && data.old.is_empty() {
            self.notify("Укажите текущий пароль");
            return;
        }
        if !data.remove
            && (data.new.chars().count() < 6 || data.new.trim().is_empty() || data.new.len() > 1024)
        {
            self.notify("Пароль должен содержать не менее шести символов");
            return;
        }
        if !data.remove && data.new != data.again {
            self.notify("Пароли не совпадают");
            return;
        }
        let old = std::mem::take(&mut data.old);
        let new = (!data.remove).then(|| std::mem::take(&mut data.new));
        data.clear();
        let ctx = ui.ctx().clone();
        match std::thread::Builder::new()
            .name("ayu-protect-profile".into())
            .spawn(move || {
                let result = profile
                    .change_passcode(&old, new.as_ref().map(|s| s.as_str()))
                    .map(|_| new.is_some())
                    .map_err(|e| e.to_string());
                ctx.request_repaint();
                result
            }) {
            Ok(task) => data.task = Some(task),
            Err(_) => self.notify("Не удалось запустить защищённое хранилище"),
        }
    }
    pub(super) fn passcode_tick(&mut self) {
        if !matches!(self.sheet, Sheet::Passcode) {
            self.passcode.clear();
        }
        if self
            .passcode
            .task
            .as_ref()
            .is_some_and(std::thread::JoinHandle::is_finished)
            && let Some(task) = self.passcode.task.take()
        {
            match task.join() {
                Ok(Ok(enabled)) => {
                    if self.local.stay_connected {
                        self.local.stay_connected = false;
                        self.changed();
                    }
                    self.notify(if enabled {
                        "Защита включена. Ctrl+L блокирует окно"
                    } else {
                        "Локальный пароль отключён"
                    });
                    if matches!(self.sheet, Sheet::Passcode) {
                        self.sheet = Sheet::None;
                    }
                }
                Ok(Err(e)) => self.notify(e),
                Err(_) => self.notify("Не удалось изменить защиту"),
            }
        }
    }
    pub(in crate::ui) fn adjusting_passcode(&self) -> bool {
        self.passcode.task.is_some()
    }
    pub(in crate::ui) fn unlock_window(&mut self) {
        self.obscured = false;
        self.last_update = 0;
        self.last_presence = None;
        self.notice = None;
    }
    pub(in crate::ui) fn hide_for_lock(
        &mut self,
        ctx: &Context,
        bridge: Option<&Bridge>,
        prefs: &Prefs,
    ) {
        self.checkpoint(true);
        self.sheet = Sheet::None;
        self.obscured = true;
        self.stop_topic_search();
        self.forum.finder.reset();
        self.recent_text.clear();
        if self.copy_images.clear() {
            self.viewport.invalidate();
        }
        self.cancel_nearby();
        self.copy_browser.clear(ctx);
        self.downloads.clear_recent();
        self.voice_sync(ctx, prefs, bridge);
        self.sync_status_editor();
        self.sync_accents(prefs);
        self.close_calls();
        self.reset_effects();
        self.close_packs();
        self.close_shelf();
        self.stop_topic_repairs();
        self.clear_sticker_bar();
        self.clear_sticker_hints();
        self.clear_shared();
        self.forwarding = forward::Forward::default();
        self.studio.photos.discard();
        self.cropper = None;
        self.reset_find();
        if self.side == Side::Search {
            self.side = Side::None;
        }
        self.account.clean();
        self.directory.clear();
        self.threads.awaiting = None;
        self.threads.loading = None;
        self.threads.seen.clear();
        self.threads.batch = None;
        self.viewport.cancel_peek();
        self.stop_automatic();
        self.viewport.clear_translations();
        self.stop_translation();
        self.tools = Tools::default();
        self.emoji_open = false;
        self.update_read = None;
        self.notice = None;
        self.passcode.clear();
        self.clear_suggestions();
        self.clear_inline();
        self.close_activity();
        self.reset_reactions();
        self.reset_emoji();
        self.stop_alert_navigation();
        self.stop_animations();
        self.editor.reset(ctx);
        self.clear_shot();
        self.clear_gallery();
        self.drop_story();
        self.clear_story_editor();
        self.drop_access();
        self.planner.clear();
        self.queue.retain(|(_, r)| {
            !matches!(
                r,
                Request::Status(true)
                    | Request::Typing { cancel: false, .. }
                    | Request::Read { .. }
                    | Request::ReadThread { .. }
            )
        });
        self.stop_typing();
        self.sync_media();
        self.stop_audio();
        self.audio.reset_clip();
        self.last_presence = None;
        self.flush();
        if !self.offline() {
            self.request(Request::Status(false));
        }
        self.dispatch(ctx, prefs, bridge);
        egui::Popup::close_all(ctx);
        ctx.memory_mut(|m| {
            if let Some(f) = m.focused() {
                m.surrender_focus(f);
            }
        });
    }
}
