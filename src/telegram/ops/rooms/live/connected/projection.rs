//! Only join a presentation for the current group identity. A presentation
//! has no automatic rejoin. Changing the route requires fresh consent.
use super::*;
pub(super) struct Projection {
    job: Presentation,
    token: Display,
    source: i32,
    seen: bool,
    live: bool,
}
impl Driver {
    pub(super) async fn leave_screen(&self, d: &Details) {
        let op = tf::phone::LeaveGroupCallPresentation {
            call: d.call.clone(),
        };
        let _ = timeout(Duration::from_secs(2), self.service.client.invoke(&op)).await;
    }
    pub(super) async fn update_projection(&self, d: &Details, link: &mut Link) -> Result<()> {
        let ctl = self.ctl();
        if let Some(p) = &mut link.projection {
            let mine = link.members.mine.as_ref();
            let shown = mine.and_then(|v| v.screen.as_ref());
            let ours = shown.is_some_and(|t| t.layers.iter().any(|(id, _)| *id == p.source));
            let replaced = shown.is_some() && !ours;
            if ours {
                p.seen = true;
            }
            if p.token.active()
                && (p.job.finished() || !ctl.can_camera() || replaced || p.seen && !ours)
            {
                p.token.stop();
                self.notice("Показ экрана завершён");
            }
            if !p.token.active() {
                link.projection = None;
                if !replaced {
                    self.leave_screen(d).await;
                }
                link.members.dirty = true;
                self.ui.ctx.request_repaint();
            } else if !p.live && p.token.streaming() {
                p.live = true;
                self.ui.ctx.request_repaint();
            }
            return Ok(());
        }
        let Some(token) = ctl.display() else {
            return Ok(());
        };
        if !ctl.can_camera()
            || link
                .members
                .mine
                .as_ref()
                .is_none_or(|m| !m.mine || m.source != link.source || m.presenting)
        {
            token.stop();
            self.notice("Показ недоступен или уже идёт с другого устройства");
            return Ok(());
        }
        let prepared = tokio::task::spawn_blocking(|| Engine::prepare(true)).await;
        let Ok(Ok((offer, mut payload))) = prepared else {
            token.stop();
            self.notice("Не удалось создать подключение для экрана");
            return Ok(());
        };
        if !token.active() {
            return Ok(());
        }
        let source = offer.camera_source().context("Нет источника изображения")?;
        let op = tf::phone::JoinGroupCallPresentation {
            call: d.call.clone(),
            params: tt::DataJson {
                data: std::mem::take(&mut *payload),
            }
            .into(),
        };
        let result = timeout(Duration::from_secs(10), self.service.client.invoke(&op)).await;
        let Ok(Ok(response)) = result else {
            token.stop();
            self.notice("Telegram не подтвердил показ экрана");
            if result.is_err() {
                self.leave_screen(d).await;
            }
            return Ok(());
        };
        let mut seen = false;
        let mut valid = true;
        for event in updates(&response)
            .iter()
            .filter_map(pulse)
            .filter(|v| v.id == self.req.id)
        {
            if let RoomChange::Guests { changes, .. } = &event.change {
                for (m, left, partial) in changes {
                    if m.peer != self.req.actor {
                        continue;
                    }
                    if *left || m.source != link.source {
                        valid = false;
                        continue;
                    }
                    if !partial && let Some(feed) = &m.screen {
                        seen = feed.layers.iter().any(|(id, _)| *id == source);
                        valid &= seen;
                    }
                }
            }
            self.ui.emit(Event::Room(Box::new(event.clone())));
            link.push(event, ctl)?;
        }
        if !token.active() || !valid || !ctl.can_camera() {
            token.stop();
            if valid {
                self.leave_screen(d).await;
            }
            return Ok(());
        }
        let outcome = parse_join(&response, true)
            .and_then(|server| Presentation::start(offer, server, token.clone()));
        match outcome {
            Ok(job) => {
                link.projection = Some(Projection {
                    job,
                    token,
                    source,
                    seen,
                    live: false,
                });
                link.members.dirty = true;
                self.ui.ctx.request_repaint();
            }
            Err(_) => {
                token.stop();
                self.notice("Не удалось подключить демонстрацию");
                self.leave_screen(d).await;
            }
        }
        Ok(())
    }
}
