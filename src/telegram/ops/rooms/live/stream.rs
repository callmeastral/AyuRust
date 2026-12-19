//! Receive-only path negotiated by phone.joinGroupCall. The same joined
//! identity and call are used for every request. Dropping the playback
//! future also drops its queued audio, video workers and outstanding pulls.
//! https://core.telegram.org/api/group-calls#downloading-media-chunks
use super::*;
use crate::voip::room::broadcast::{Mode, Player, Segment};
use grammers_client::InvocationError;
use tokio::{task::JoinSet, time::sleep};

mod files;
use files::{Fault, Media, SinkResult};

pub(super) fn mode(raw: &str) -> Result<Option<Mode>> {
    ensure!(raw.len() <= 131072, "Слишком большой ответ видеочата");
    let value: serde_json::Value = serde_json::from_str(raw)?;
    let flags = value
        .as_object()
        .context("Неверный формат ответа видеочата")?;
    let flag = |key: &str| match flags.get(key) {
        None => Ok(false),
        Some(v) => v.as_bool().context("Некорректный режим эфира"),
    };
    Ok(match (flag("stream")?, flag("rtmp")?) {
        (false, false) => None,
        (true, false) => Some(Mode::Mixed),
        (true, true) => Some(Mode::Unified),
        _ => bail!("Неверный режим потокового эфира"),
    })
}

pub(super) fn date(answer: &te::Updates) -> Option<i32> {
    let at = match answer {
        te::Updates::Updates(u) => u.date,
        te::Updates::Combined(u) => u.date,
        te::Updates::UpdateShort(u) => u.date,
        _ => return None,
    };
    (at > 2).then_some(at)
}

fn destination(id: i64, answer: &te::Updates) -> Option<i32> {
    updates(answer).iter().find_map(|event| {
        if let te::Update::GroupCall(v) = event
            && !v.live_story
            && let te::GroupCall::Call(c) = &v.call
            && c.id == id
            && !c.conference
        {
            c.stream_dc_id.filter(|dc| *dc > 0)
        } else {
            None
        }
    })
}

struct Listener {
    id: i64,
    actor: ChatId,
    source: i32,
    established: bool,
    version: i32,
}
impl Listener {
    fn push(&mut self, event: RoomPulse, ctl: &Control) {
        if event.id != self.id {
            return;
        }
        let ended = match event.change {
            RoomChange::End => true,
            RoomChange::Info(i) => {
                ctl.observe_recording(i.version, i.recording);
                false
            }
            RoomChange::Guests {
                version, changes, ..
            } if version >= self.version => {
                self.version = version;
                changes.iter().any(|(m, left, partial)| {
                    if m.peer != self.actor {
                        return false;
                    }
                    if *left {
                        return m.source == self.source || m.source == 0;
                    }
                    if !m.mine || *partial {
                        return false;
                    }
                    if m.source == self.source {
                        self.established = true;
                        false
                    } else {
                        self.established && m.source != 0
                    }
                })
            }
            _ => false,
        };
        if ended {
            ctl.notice("Просмотр эфира завершён");
            ctl.stop()
        }
    }
}

impl Driver {
    pub(super) async fn listen(
        &mut self,
        d: &Details,
        answer: &te::Updates,
        kind: Mode,
        source: i32,
    ) -> Result<bool> {
        self.reason = "Не удалось открыть потоковый эфир";
        ensure!(
            !d.rtmp || kind == Mode::Unified,
            "Ожидался единый поток эфира"
        );
        let media = Media {
            dc: destination(self.req.id, answer)
                .or(d.stream_dc)
                .context("Недоступен сервер эфира")?,
            call: d.call.clone(),
            client: self.service.client.clone(),
            kind,
        };
        let ctl = self.ctl().clone();
        ctl.select_stream(Some(kind));
        let mut listener = Listener {
            id: self.req.id,
            actor: self.req.actor,
            source,
            established: false,
            version: d.version,
        };
        for event in updates(answer).iter().filter_map(pulse) {
            listener.push(event, &ctl);
        }
        if ctl.stopped() {
            return Ok(false);
        }
        self.ui.emit(Event::Room(Box::new(RoomPulse {
            chat: Some(self.req.chat),
            id: self.req.id,
            change: RoomChange::Refresh,
        })));
        self.ui.ctx.request_repaint();
        let play = media.run(&ctl, &self.ui.ctx, date(answer));
        tokio::pin!(play);
        let mut tick = interval(Duration::from_millis(80));
        tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
        while !ctl.stopped() {
            tokio::select! {
                biased;
                _=tick.tick()=>(),
                packet=self.rx.recv()=>{
                    let Some(p)=packet else {break};
                    listener.push(p,&ctl);
                }
                outcome=&mut play=>return match outcome{
                    Ok(()) | Err(Fault::Stopped)=>Ok(false),
                    Err(Fault::Rejoin)=>Ok(true),
                    Err(Fault::Output)=>{
                        self.reason="Не удалось запустить звуковой поток";
                        bail!("Ошибка запуска эфира")
                    },
                    Err(Fault::Codec)=> {
                        self.reason="Формат эфира не поддерживается или данные повреждены";
                        bail!("Ошибка декодирования эфира")
                    },
                    Err(_)=>bail!("Потоковый эфир недоступен")
                },
            }
        }
        Ok(false)
    }
}

impl<C: files::ServerApi> Media<C> {
    async fn run(
        &self,
        ctl: &Control,
        ctx: &eframe::egui::Context,
        mut time: Option<i32>,
    ) -> SinkResult<()> {
        let mut resets = 0;
        loop {
            if ctl.stopped() {
                return Ok(());
            }
            let result = self.play(ctl, ctx, time.take(), &mut resets).await;
            match result {
                Err(Fault::Resync | Fault::Codec) if resets < 3 && !ctl.stopped() => {
                    resets += 1;
                    ctl.set_phase(Phase::Reconnecting);
                    ctx.request_repaint();
                    sleep(Duration::from_millis(300 * resets as u64)).await;
                }
                _ => return result,
            }
        }
    }
    async fn play(
        &self,
        ctl: &Control,
        ctx: &eframe::egui::Context,
        date: Option<i32>,
        resets: &mut usize,
    ) -> SinkResult<()> {
        let mut stamp = self.first(date).await?;
        let mut player = None::<Player>;
        let start = Instant::now();
        let mut n = 0u64;
        while !ctl.stopped() {
            if let Some(worker) = &player {
                worker.writable().await.map_err(|_| Fault::Stopped)?;
                if ctl.stopped() {
                    return Err(Fault::Stopped);
                }
            }
            // A suspended computer should resume at the live edge.
            if start.elapsed() > Duration::from_secs(n + 3) {
                return Err(Fault::Resync);
            }
            let part = timeout(Duration::from_secs(4), self.part(stamp, ctl))
                .await
                .map_err(|_| Fault::Resync)??;
            if ctl.stopped() {
                break;
            }
            if player.is_none() {
                player = Some(Player::start(ctl.clone()).map_err(|_| Fault::Output)?);
                ctl.set_phase(Phase::Live);
                ctx.request_repaint();
            }
            let output = player.as_ref().ok_or(Fault::Stopped)?;
            output.enqueue(part).await.map_err(|_| Fault::Stopped)?;
            stamp = stamp.checked_add(1000).ok_or(Fault::Resync)?;
            n += 1;
            if n >= 3 {
                *resets = 0
            }
        }
        Ok(())
    }

    async fn part(&self, at: i64, ctl: &Control) -> SinkResult<Segment> {
        if self.kind == Mode::Unified {
            let bytes = self.get(at, Some((1, 2))).await?;
            return tokio::task::spawn_blocking(move || Segment::unified(&bytes))
                .await
                .map_err(|_| Fault::Codec)?
                .map_err(|_| Fault::Codec);
        }
        let bytes = self.get(at, None).await?;
        let (mut audio, map) = tokio::task::spawn_blocking(move || Segment::mixed(bytes))
            .await
            .map_err(|_| Fault::Codec)?
            .map_err(|_| Fault::Codec)?;
        let endpoints = ctl.stream_endpoints();
        let quality = if endpoints.len() == 1 { 2 } else { 0 };
        let mut requests = JoinSet::new();
        for name in endpoints.into_iter().take(4) {
            let Some(channel) = map.channel(&name) else {
                continue;
            };
            let stream = self.clone();
            requests.spawn(async move {
                let bytes = stream.get(at, Some((channel, quality))).await?;
                Ok::<_, Fault>((name, bytes))
            });
        }
        if requests.is_empty() {
            return Ok(audio);
        }
        let mut pictures = Vec::new();
        // Slow cameras must not hold up the room's continuous audio.
        let deadline = tokio::time::Instant::now() + Duration::from_millis(670);
        while let Ok(Some(result)) = tokio::time::timeout_at(deadline, requests.join_next()).await {
            match result {
                Ok(Ok(v)) => pictures.push(v),
                Ok(Err(e)) => return Err(e),
                Err(_) => break,
            }
        }
        drop(requests);
        if pictures.is_empty() {
            return Ok(audio);
        }
        tokio::task::spawn_blocking(move || {
            for (name, bytes) in pictures {
                let _ = audio.video(&name, &bytes);
            }
            audio
        })
        .await
        .map_err(|_| Fault::Codec)
    }
}
#[cfg(test)]
mod tests;
