use super::*;
use roster::Roster;
mod projection;
use projection::Projection;
struct Link {
    engine: Engine,
    members: Roster,
    source: i32,
    since: Option<Instant>,
    check: Instant,
    sync: Instant,
    attempted: Option<u64>,
    camera_source: Option<i32>,
    camera_attempt: Option<u64>,
    next_edit: Instant,
    projection: Option<Projection>,
}
impl Link {
    fn push(&mut self, change: RoomPulse, ctl: &Control) -> Result<()> {
        let mut sent = true;
        self.members
            .apply(change, ctl, |v| sent &= self.engine.source(v))?;
        ensure!(sent, "Пропущены изменения участников");
        Ok(())
    }
}
impl Driver {
    pub(super) async fn establish(
        &mut self,
        d: &Details,
        answer: te::Updates,
        peer: RoomOffer,
    ) -> Result<bool> {
        self.reason = "Не удалось открыть соединение видеочата";
        if let Some(mode) = stream::mode(params(&answer, false)?)? {
            let source = peer.source;
            drop(peer);
            return self.listen(d, &answer, mode, source).await;
        }
        ensure!(!d.rtmp, "Ожидался потоковый эфир");
        let server = parse_join(&answer, false)?;
        let source = peer.source;
        let mut members = Roster::new(self.req.actor, source, d.version);
        let mut sources = Vec::new();
        for m in d.members.iter().filter(|m| m.peer != self.req.actor) {
            members.accept(m.clone(), false, false, self.ctl(), |s| sources.push(s))?;
        }
        for event in updates(&answer)
            .iter()
            .filter_map(pulse)
            .filter(|e| e.id == self.req.id)
        {
            members.apply(event, self.ctl(), |s| sources.push(s))?;
        }
        if self.ctl().stopped() {
            return Ok(false);
        }
        let ctl = self.ctl().clone();
        let now = Instant::now();
        let mut link = Link {
            camera_source: peer.camera_source(),
            camera_attempt: None,
            engine: Engine::start(peer, server, ctl.clone(), sources)?,
            members,
            source,
            since: None,
            check: now,
            sync: now,
            attempted: None,
            next_edit: now,
            projection: None,
        };
        self.reason = "Видеочат отключился. Проверьте динамики и доступ к UDP";
        self.ui.emit(Event::Room(Box::new(RoomPulse {
            chat: Some(self.req.chat),
            id: self.req.id,
            change: RoomChange::Refresh,
        })));
        let result = self.drive(d, &mut link).await;
        ctl.stop_display();
        if let Some(projection) = link.projection.take() {
            drop(projection);
            self.leave_screen(d).await;
        }
        result
    }
    async fn drive(&mut self, d: &Details, link: &mut Link) -> Result<bool> {
        let ctl = self.ctl().clone();
        let mut tick = interval(Duration::from_millis(80));
        tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
        while !ctl.stopped() {
            tokio::select! {
                event=self.rx.recv()=>{
                    let Some(p)=event else{break};
                    if p.id==self.req.id {link.push(p,&ctl)?;}
                },
                event=link.engine.rx.recv()=>{
                    match event.context("Соединение с сервером недоступно")?{
                        Feedback::Ready|Feedback::Link(true)=>{
                            self.phase(Phase::Live);
                            link.since=None;
                            link.members.dirty=true;
                        }
                        Feedback::Link(false)=>{
                            self.phase(Phase::Reconnecting);
                            let now=Instant::now();
                            link.since=Some(now);
                            link.check=now+Duration::from_secs(4);
                        }
                        Feedback::Missing(id)=>link.members.lookup(id),
                        Feedback::MicProblem=>self.notice("Микрофон недоступен. Вы слушаете разговор"),
                    }
                }
                _=tick.tick()=>{
                    if ctl.stopped(){break;}
                    let now=Instant::now();
                    self.update_projection(d,link).await?;
                    if let Some(since)=link.since{
                        if now>=link.check{
                            link.check=now+Duration::from_secs(4);
                            let query=tf::phone::CheckGroupCall{call:d.call.clone(),sources:vec![link.source]};
                            let check=timeout(Duration::from_secs(3),self.service.client.invoke(&query)).await;
                            if !matches!(check,Ok(Ok(ref ids)) if ids.contains(&link.source)){
                                return Ok(true)
                            }
                        }
                        ensure!(now.duration_since(since)<Duration::from_secs(32),"Не удалось восстановить связь");
                    }else if ctl.phase()==Phase::Live{
                        if now>=link.sync && (link.members.mine.is_none()||link.members.dirty||!link.members.missing.is_empty()){
                            link.sync=now+Duration::from_secs(3);
                            self.sources(d,link).await?;
                        }
                        if !ctl.stopped() && now>=link.next_edit{
                            self.adjust(d,link).await?;
                        }
                    }
                }
            }
        }
        Ok(false)
    }
    async fn sources(&self, d: &Details, link: &mut Link) -> Result<()> {
        let mut wanted = std::mem::take(&mut link.members.missing);
        let all = link.members.dirty || link.members.mine.is_none();
        link.members.dirty = false;
        if all {
            // Recheck the current speaker and any recently active sources.
            wanted.extend(link.members.voices().take(64));
        }
        let query = tf::phone::GetGroupParticipants {
            call: d.call.clone(),
            ids: if all { vec![d.actor.clone()] } else { vec![] },
            sources: wanted,
            offset: String::new(),
            limit: 100,
        };
        let Ok(Ok(te::phone::GroupParticipants::Participants(page))) =
            timeout(Duration::from_secs(4), self.service.client.invoke(&query)).await
        else {
            if all {
                self.ctl().permission(false);
                link.members.dirty = true
            }
            link.sync = Instant::now() + Duration::from_secs(12);
            return Ok(());
        };
        let mut sent = true;
        let revision = link.members.self_revision;
        for te::GroupCallParticipant::Participant(v) in page.participants {
            if let Some(m) = member(&v) {
                link.members.accept(m, v.left, v.min, self.ctl(), |s| {
                    sent &= link.engine.source(s)
                })?;
            }
        }
        if all && revision == link.members.self_revision {
            self.ctl().permission(false);
            link.members.dirty = true;
            link.sync = Instant::now() + Duration::from_secs(8);
        }
        ensure!(sent, "Не обновились источники аудио");
        self.ui.ctx.request_repaint();
        Ok(())
    }
    async fn adjust(&self, d: &Details, link: &mut Link) -> Result<()> {
        let Some(me) = &link.members.mine else {
            return Ok(());
        };
        let ctl = self.ctl();
        let intent = ctl.intent();
        let want = intent & 1 != 0 && ctl.can_speak();
        let hand = ctl.hand();
        let muted = (!want != me.muted || want && link.attempted != Some(intent)).then_some(!want);
        let raise_hand = (hand != me.hand).then_some(hand);
        let camera_intent = ctl.camera_intent();
        let camera_on = camera_intent & 1 == 1 && ctl.can_camera() && link.camera_source.is_some();
        let video_stopped = (camera_on != me.video
            || camera_on && link.camera_attempt != Some(camera_intent))
        .then_some(!camera_on);
        if muted.is_none() && raise_hand.is_none() && video_stopped.is_none() {
            return Ok(());
        }
        let edit = tf::phone::EditGroupCallParticipant {
            call: d.call.clone(),
            participant: d.actor.clone(),
            muted,
            volume: None,
            raise_hand,
            video_stopped,
            video_paused: None,
            presentation_paused: None,
        };
        let response = timeout(Duration::from_secs(5), self.service.client.invoke(&edit)).await;
        link.next_edit = Instant::now() + Duration::from_millis(450);
        if ctl.stopped() {
            return Ok(());
        }
        if let Ok(Ok(v)) = response {
            let previous = link.members.self_revision;
            for pulse in updates(&v)
                .iter()
                .filter_map(pulse)
                .filter(|e| e.id == self.req.id)
            {
                self.ui.emit(Event::Room(Box::new(pulse.clone())));
                link.push(pulse, ctl)?;
            }
            if let Some(m) = &link.members.mine
                && previous != link.members.self_revision
                && muted.is_none_or(|value| value == m.muted)
                && raise_hand.is_none_or(|value| value == m.hand)
                && video_stopped.is_none_or(|value| value != m.video)
                && (video_stopped != Some(false)
                    || m.camera.as_ref().is_some_and(|t| {
                        t.layers
                            .iter()
                            .any(|&(id, _)| Some(id) == link.camera_source)
                    }))
            {
                if video_stopped == Some(false) {
                    ctl.confirm_camera(camera_intent);
                    link.camera_attempt = Some(camera_intent);
                }
                if muted == Some(false) && !m.muted {
                    ctl.acknowledged(intent);
                    link.attempted = Some(intent);
                }
                self.ui.ctx.request_repaint();
                return Ok(());
            }
        }
        if video_stopped.is_some() {
            ctl.request_camera(false);
        }
        if muted.is_some() {
            ctl.speak(false);
        }
        if let Some(m) = link.members.mine.as_ref() {
            ctl.raise(m.hand);
        }
        link.members.dirty = true;
        link.next_edit = Instant::now() + Duration::from_secs(6);
        self.notice("Состояние участника не подтверждено. Проверьте права на выступление");
        Ok(())
    }
}
