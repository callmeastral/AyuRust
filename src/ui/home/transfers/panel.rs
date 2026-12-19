use super::*;

fn size(n: u64) -> String {
    if n < 1024 {
        format!("{n} Б")
    } else if n < 1048576 {
        format!("{:.0} КБ", n as f64 / 1024.)
    } else if n < 1073741824 {
        format!("{:.1} МБ", n as f64 / 1048576.)
    } else {
        format!("{:.2} ГБ", n as f64 / 1073741824.)
    }
}
fn eta(seconds: u64) -> String {
    let s = seconds.max(1);
    if s < 60 {
        format!("{s} с")
    } else if s < 3600 {
        format!("{} мин", s.div_ceil(60))
    } else {
        format!("{} ч {} мин", s / 3600, s / 60 % 60)
    }
}
fn name(req: &Request, hide: bool) -> Option<String> {
    Some(match req {
        Request::Send { draft, .. } if !draft.files.is_empty() => {
            if hide {
                "Отправка файла".into()
            } else if draft.files.len() == 1 {
                format!("Отправка · {}", draft.files[0].label())
            } else {
                format!("Отправка · {} файлов", draft.files.len())
            }
        }
        Request::SendRound { .. } => "Отправка видеосообщения".to_owned(),
        Request::Movie { .. } => "Видеозапись".to_owned(),
        Request::Audio { .. } => "Аудиозапись".to_owned(),
        Request::Save(task) if !hide => task
            .path()
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        Request::Save(_) => "Вложение".into(),
        _ => return None,
    })
}
fn status(phase: Phase, sending: bool, done: u64, total: u64, speed: Option<u64>) -> String {
    match phase {
        Phase::Queued => "В очереди".into(),
        Phase::Paused => format!("На паузе · {} из {}", size(done), size(total)),
        Phase::Interrupted => "Нет связи · нажмите «Повторить»".into(),
        Phase::Waiting { until, server } => {
            let secs = until.saturating_duration_since(Instant::now()).as_secs() + 1;
            let label = if server {
                "Ожидание Telegram"
            } else {
                "Повтор"
            };
            format!("{label} через {}", eta(secs))
        }
        Phase::Finalizing if sending => "Подтверждаем отправку…".into(),
        Phase::Finalizing => "Завершение записи…".into(),
        Phase::Cancelled => "Отмена…".into(),
        Phase::Running if total > 0 && done >= total => "Проверка файла…".into(),
        Phase::Running if total > 0 => format!(
            "{} из {}{}",
            size(done),
            size(total),
            speed
                .filter(|s| *s > 0)
                .map(|s| format!(" · {}/с", size(s)))
                .unwrap_or_default()
        ),
        Phase::Running if sending && done > 0 => {
            format!("Передано {} · подготовка альбома", size(done))
        }
        Phase::Running if sending => "Подготовка вложений…".into(),
        Phase::Running => "Подключение…".into(),
    }
}

struct Row {
    id: Ticket,
    name: String,
    sending: bool,
    job: Option<Download>,
    phase: Phase,
    done: u64,
    total: u64,
    speed: Option<u64>,
}
enum Action {
    Cancel(Ticket, bool),
    Pause(Download),
    Resume(Download),
}
impl Row {
    fn paint(&self, ui: &mut Ui, t: Theme) -> Option<Action> {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 85.), Sense::hover());
        if !ui.is_rect_visible(r) {
            return None;
        }
        let p = ui.painter();
        let phase = self.phase;
        let c = r.right_center() - vec2(18., 10.);
        let paused = phase.resumable();
        let can_toggle = self.job.is_some() && (paused || phase.can_pause());
        let color = match phase {
            Phase::Interrupted => t.red,
            Phase::Paused | Phase::Waiting { .. } => t.dim,
            _ => t.accent,
        };
        let width = r.width() - if can_toggle { 84. } else { 45. };
        let heading = r.min + vec2(1., 15.);
        line(p, heading, width, self.name.as_str(), bold(14.5), t.text);
        let message = status(phase, self.sending, self.done, self.total, self.speed);
        let mut detail = message.clone();
        let mut visible = message;
        if let Some(speed) = self.speed
            && speed > 0
            && self.total > self.done
            && phase == Phase::Running
        {
            let left = eta((self.total - self.done).div_ceil(speed));
            detail.push_str(&format!("\nОсталось около {left}"));
            let long = format!("{visible} · осталось {left}");
            let short = format!("{visible} · ≈ {left}");
            for item in [long, short] {
                if p.layout_no_wrap(item.clone(), normal(12.5), t.soft)
                    .size()
                    .x
                    <= width
                {
                    visible = item;
                    break;
                }
            }
        }
        line(
            p,
            heading + vec2(0., 23.),
            width,
            visible,
            normal(12.5),
            if phase == Phase::Interrupted {
                t.red
            } else {
                t.soft
            },
        );
        ui.interact(
            xy(r.left(), r.top(), width, 52.),
            ui.scope_id().with(("transfer-detail", self.id)),
            Sense::hover(),
        )
        .on_hover_text(format!("{}\n{detail}", self.name));
        let frac = if self.total > 0 {
            (self.done as f64 / self.total as f64).clamp(0., 1.) as f32
        } else {
            0.
        };
        let pct = if phase == Phase::Finalizing {
            100
        } else {
            (frac * 100.).floor() as i32
        };
        let bar = xy(r.left() + 1., r.top() + 60., r.width() - 52., 5.);
        p.rect_filled(bar, 3, t.surface);
        if frac > 0. {
            p.rect_filled(
                xy(
                    bar.min.x,
                    bar.min.y,
                    (frac * bar.width()).max(3.),
                    bar.height(),
                ),
                3,
                color,
            );
        }
        text(
            p,
            pos2(r.right() - 1., bar.center().y),
            Align2::RIGHT_CENTER,
            if self.total > 0 {
                format!("{pct}%")
            } else {
                "…".into()
            },
            bold(12.),
            color,
        );
        if can_toggle && let Some(job) = &self.job {
            let (glyph, tip) = match phase {
                Phase::Interrupted => (Icon::Refresh, "Повторить"),
                Phase::Paused => (Icon::Play, "Продолжить"),
                _ => (Icon::Pause, "Приостановить"),
            };
            if icon_button(
                ui,
                ("toggle-transfer", self.id),
                c - vec2(40., 0.),
                glyph,
                tip,
                t,
            )
            .clicked()
            {
                return Some(if paused {
                    Action::Resume(job.clone())
                } else {
                    Action::Pause(job.clone())
                });
            }
        }
        if !matches!(phase, Phase::Finalizing | Phase::Cancelled)
            && icon_button(
                ui,
                ("cancel-transfer", self.id),
                c,
                Icon::Close,
                "Отменить передачу",
                t,
            )
            .clicked()
        {
            return Some(Action::Cancel(self.id, self.sending));
        }
        None
    }
}

impl Desk {
    fn transfer_rows(&self, hide: bool) -> Vec<Row> {
        let mut jobs: Vec<_> = self
            .pending
            .iter()
            .filter_map(|(&id, req)| {
                let name = name(req, hide)?;
                let sending = matches!(req, Request::Send { .. } | Request::SendRound { .. });
                let job = if let Request::Save(task) = req {
                    Some(task.clone())
                } else {
                    None
                };
                let (done, total) = self
                    .progress
                    .get(&id)
                    .copied()
                    .unwrap_or_else(|| (0, job.as_ref().map_or(0, |v| v.source().bytes)));
                let phase = if sending && total > 0 && done == total {
                    Phase::Finalizing
                } else {
                    job.as_ref().map_or(Phase::Running, Download::phase)
                };
                let speed = (phase == Phase::Running)
                    .then(|| self.downloads.speed(id))
                    .flatten();
                Some(Row {
                    id,
                    name,
                    sending,
                    job,
                    phase,
                    done,
                    total,
                    speed,
                })
            })
            .collect();
        jobs.sort_unstable_by_key(|j| j.id);
        jobs
    }
    fn control_saves(&mut self, action: Action) {
        match action {
            Action::Cancel(id, sending) => {
                if matches!(self.pending.get(&id), Some(Request::Audio { .. })) {
                    self.stop_audio();
                }
                if sending {
                    if !self.cancel_reads.contains(&id) {
                        self.cancel_reads.push_back(id);
                    }
                } else {
                    self.cancel_read(id);
                }
            }
            Action::Pause(task) => {
                task.pause();
            }
            Action::Resume(task) => {
                task.resume();
            }
        }
    }
}

impl Desk {
    pub(in crate::ui::home) fn transfers(&mut self, ui: &mut Ui, r: Rect, t: Theme, prefs: &Prefs) {
        let list = self.transfer_rows(prefs.streamer);
        let demo = self.offline();
        let recent = !prefs.streamer && !self.downloads.recent.is_empty();
        let p = ui.painter();
        if list.is_empty() && !recent {
            icon(p, Icon::Download, r.center() - vec2(0., 44.), 37., t.accent);
            text(
                p,
                r.center() + vec2(0., 3.),
                Align2::CENTER_CENTER,
                "Нет активных передач",
                bold(16.),
                t.text,
            );
            if demo
                && button(
                    ui,
                    "try-downloads",
                    xy(r.left(), r.bottom() - 43., r.width(), 43.),
                    "Демо загрузок без записи на диск",
                    true,
                    t,
                )
                .clicked()
            {
                self.demo_downloads()
            }
            return;
        }
        let mut y = r.top();
        if !list.is_empty() {
            let top = xy(r.left(), y, r.width(), 39.);
            let headline = if demo {
                "Демо · без записи".into()
            } else {
                format!("В очереди · {}", list.len())
            };
            let pause = list.iter().any(|v| v.job.is_some() && v.phase.can_pause());
            let all = list
                .iter()
                .filter(|v| v.job.is_some() && (v.phase.can_pause() || v.phase.resumable()))
                .count()
                >= 2;
            line(
                p,
                top.left_center(),
                r.width() - if all { 167. } else { 6. },
                headline,
                bold(15.),
                t.text,
            );
            if all {
                let rect = xy(top.right() - 157., top.top(), 157., 37.);
                if button(
                    ui,
                    "all-downloads",
                    rect,
                    if pause {
                        "Пауза для всех"
                    } else {
                        "Продолжить все"
                    },
                    false,
                    t,
                )
                .clicked()
                {
                    for task in self.save_tasks() {
                        if pause {
                            task.pause();
                        } else {
                            task.resume();
                        }
                    }
                }
            }
            y += 52.;
            if list
                .iter()
                .any(|row| matches!(row.phase, Phase::Running | Phase::Waiting { .. }))
            {
                ui.ctx().request_repaint_after_secs(0.5)
            }
        }
        let bottom = r.bottom() - if recent { 48. } else { 0. };
        let mut scroll = child(ui, "transfer-list", xy(r.left(), y, r.width(), bottom - y));
        let mut action = None;
        let mut reveal = None;
        let mut go = None;
        ScrollArea::vertical()
            .id_salt("transfers-list")
            .show(&mut scroll, |ui| {
                ui.spacing_mut().item_spacing.y = 2.;
                for row in &list {
                    if let Some(next) = row.paint(ui, t) {
                        action = Some(next)
                    }
                }
                if recent {
                    let (title, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 41.), Sense::hover());
                    line(
                        ui.painter(),
                        title.left_center(),
                        title.width(),
                        if demo {
                            "Завершено в демо"
                        } else {
                            "Сохранено за этот сеанс"
                        },
                        bold(14.),
                        t.accent,
                    );
                    for entry in &self.downloads.recent {
                        let (item, _) =
                            ui.allocate_exact_size(vec2(ui.available_width(), 57.), Sense::hover());
                        let p = ui.painter();
                        let c = item.right_center() - vec2(18., 0.);
                        let label = entry.path.file_name().unwrap_or_default().to_string_lossy();
                        let w = item.width() - if entry.simulated { 40. } else { 88. };
                        line(
                            p,
                            item.min + vec2(1., 13.),
                            w,
                            label.as_ref(),
                            bold(14.),
                            t.text,
                        );
                        line(
                            p,
                            item.min + vec2(1., 36.),
                            w,
                            size(entry.source.bytes),
                            normal(12.5),
                            t.dim,
                        );
                        if entry.simulated {
                            icon(p, Icon::Check, c, 18., t.accent);
                            continue;
                        }
                        if icon_button(
                            ui,
                            ("open-source", entry.ticket),
                            c - vec2(40., 0.),
                            Icon::Reply,
                            "К сообщению",
                            t,
                        )
                        .clicked()
                        {
                            go = Some((entry.source.chat, entry.source.id));
                        }
                        if icon_button(
                            ui,
                            ("saved-folder", entry.ticket),
                            c,
                            Icon::Folder,
                            "Показать в папке",
                            t,
                        )
                        .clicked()
                        {
                            reveal = Some(entry.path.clone());
                        }
                    }
                }
            });
        if recent
            && button(
                ui,
                "clear-recent",
                xy(r.left(), r.bottom() - 40., r.width(), 40.),
                "Очистить список завершённых",
                false,
                t,
            )
            .on_hover_text("Сами файлы останутся на диске")
            .clicked()
        {
            self.downloads.clear_recent()
        }
        if let Some(next) = action {
            self.control_saves(next)
        }
        if let Some(path) = reveal {
            let tx = self.io_tx.clone();
            let ctx = ui.ctx().clone();
            std::thread::spawn(move || {
                if !select_file(&path) {
                    let _ = tx.send(LocalEvent::Notice(
                        "Файл переместили или папка недоступна".into(),
                    ));
                    ctx.request_repaint();
                }
            });
        }
        if let Some((chat, id)) = go {
            self.sheet = Sheet::None;
            self.jump(chat, id)
        }
    }
}

#[cfg(windows)]
fn select_file(path: &std::path::Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows::{
        Win32::{
            System::Com::{
                COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize,
            },
            UI::Shell::{ILCreateFromPathW, SHOpenFolderAndSelectItems},
        },
        core::PCWSTR,
    };
    if !path.is_absolute() || !path.is_file() {
        return false;
    }
    let text: Vec<_> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: this worker owns its COM apartment. The PIDL is freed after the
    // synchronous selection call. No application is launched for the file.
    unsafe {
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
            return false;
        }
        let pidl = ILCreateFromPathW(PCWSTR(text.as_ptr()));
        let ok = !pidl.is_null() && SHOpenFolderAndSelectItems(pidl, None, 0).is_ok();
        CoTaskMemFree(Some(pidl.cast()));
        CoUninitialize();
        ok
    }
}
#[cfg(not(windows))]
fn select_file(_: &std::path::Path) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telegram::download::Source;
    #[test]
    fn streamer_never_sees_attachment_names_and_sizes_do_not_round_down_to_zero() {
        let task = Download::demo(
            "confidential.mp4",
            Source {
                chat: 5,
                id: 10,
                object: 8,
                kind: MediaKind::Video,
                bytes: 2048,
            },
        );
        let req = Request::Save(task);
        assert_eq!(name(&req, true).unwrap(), "Вложение");
        assert_eq!(name(&req, false).unwrap(), "confidential.mp4");
        assert_eq!(size(5), "5 Б");
        assert_eq!(size(32768), "32 КБ");
        assert_eq!(eta(359), "6 мин");
        assert_eq!(eta(3650), "1 ч 0 мин");
        assert_eq!(
            status(Phase::Finalizing, true, 32, 32, None),
            "Подтверждаем отправку…"
        );
        assert_ne!(
            status(
                Phase::Waiting {
                    until: Instant::now(),
                    server: true
                },
                false,
                0,
                96,
                None
            ),
            status(Phase::Paused, false, 0, 96, None)
        );
    }
}
