use super::*;
mod monitor;
mod panel;
use crate::telegram::download::{Download, Phase};
pub(super) use monitor::Panel;
impl Desk {
    pub(super) fn cancel_read(&mut self, ticket: Ticket) {
        if let Some(Request::Save(task)) = self.pending.get(&ticket) {
            task.cancel();
            return;
        }
        self.downloads.end(ticket);
        self.queue
            .retain(|(id, req)| *id != ticket || !req.cancellable());
        if self.pending.get(&ticket).is_some_and(Request::cancellable) {
            self.pending.remove(&ticket);
            self.progress.remove(&ticket);
            self.in_flight.cancel(ticket);
            self.cancel_reads.push_back(ticket);
        }
    }

    pub(super) fn has_saves(&self) -> bool {
        self.save_tasks().next().is_some()
    }
    fn save_tasks(&self) -> impl Iterator<Item = &Download> {
        self.pending
            .values()
            .chain(self.queue.iter().map(|(_, r)| r))
            .filter_map(|r| {
                if let Request::Save(task) = r {
                    Some(task)
                } else {
                    None
                }
            })
    }
    pub(super) fn queue_save(&mut self, task: Download, prefs: &Prefs) {
        let key = task.source();
        if self.offline() || self.obscured || prefs.streamer {
            self.notify("Сохранение сейчас недоступно");
            return;
        }
        if self.chats.get(&key.chat).is_none_or(|c| c.protected)
            || self
                .histories
                .get(&key.chat)
                .and_then(|h| h.get(key.id))
                .is_none_or(|m| key.validate(m, false).is_err())
        {
            self.notify("Вложение изменилось или недоступно");
            return;
        }
        if self.save_tasks().count() >= 12 {
            self.notify(
                "В очереди 12 сохранений. Дождитесь завершения или отмените часть загрузок",
            );
            return;
        }
        if self
            .save_tasks()
            .any(|job| job.path() == task.path() || job.source() == key)
        {
            self.sheet = Sheet::Transfers;
            self.notify("Файл уже в очереди");
            return;
        }
        self.request(Request::Save(task));
        self.notify(
            prefs
                .hotkeys
                .tip(Hotkey::Transfers, "Загрузка началась · Ctrl+Shift+D"),
        );
    }
    pub(super) fn removed_downloads(&mut self, chat: ChatId, ids: &[MsgId]) {
        self.downloads
            .recent
            .retain(|v| v.source.chat != chat || !ids.contains(&v.source.id));
        for task in self.save_tasks() {
            let source = task.source();
            if source.chat == chat && ids.contains(&source.id) {
                task.cancel();
            }
        }
    }
    pub(super) fn edited_downloads(&mut self, m: &Message) {
        self.downloads.recent.retain(|v| {
            v.source.chat != m.chat || v.source.id != m.id || v.source.validate(m, false).is_ok()
        });
        for task in self.save_tasks() {
            let source = task.source();
            if source.chat == m.chat && source.id == m.id && source.validate(m, false).is_err() {
                task.cancel();
            }
        }
    }
    pub(super) fn save_result(
        &mut self,
        ticket: Ticket,
        job: Download,
        result: Result<Reply, String>,
        prefs: &Prefs,
    ) {
        if self.obscured {
            return;
        }
        match result {
            Ok(Reply::Saved(_)) => {
                if !prefs.streamer {
                    self.downloads.complete(ticket, &job)
                }
                if job.simulated() {
                    self.notify("Демо завершено. Файл не записывался");
                    return;
                }
                if prefs.streamer {
                    self.notify("Файл сохранён")
                } else {
                    self.notify(format!(
                        "Сохранено · {}",
                        job.path().file_name().unwrap_or_default().to_string_lossy()
                    ))
                }
            }
            _ if job.phase() == Phase::Cancelled => self.notify("Загрузка отменена"),
            Err(e) => self.notify(if prefs.streamer {
                "Не удалось сохранить файл".into()
            } else {
                e
            }),
            _ => (),
        }
    }
}
