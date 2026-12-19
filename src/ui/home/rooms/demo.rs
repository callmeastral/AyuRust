use super::*;
impl Desk {
    fn sample_room(&self, chat: ChatId) -> Option<RoomPage> {
        let c = self.chats.get(&chat)?;
        let broadcast = c.kind == Kind::Channel;
        let active = matches!(chat, -201 | -202 | -1000000000401);
        let info = active.then(|| RoomInfo {
            id: 9170,
            version: 3,
            title: if broadcast {
                "Открытие выставки"
            } else {
                "Обсуждаем съёмку"
            }
            .into(),
            listeners_hidden: broadcast,
            messages: true,
            messages_free: true,
            change_messages: c.can_manage,
            count: if broadcast { 381 } else { 7 },
            cameras: 2,
            can_start_video: !broadcast,
            join_muted: true,
            ..Default::default()
        });
        let mut guests = vec![];
        if active {
            for (i, id) in [101, 102, 104, 103, 105, 106, 107].into_iter().enumerate() {
                if i >= 2 && broadcast {
                    break;
                }
                if let Some(person) = self.chats.get(&id) {
                    guests.push(Guest {
                        person: person.clone(),
                        state: RoomMember {
                            peer: id,
                            source: i as i32 + 21,
                            muted: i >= 2,
                            hand: i == 2,
                            video: i < 2,
                            presenting: i == 1,
                            camera: (i < 2).then(|| crate::voip::room::Track {
                                endpoint: format!("demo-camera-{i}"),
                                layers: vec![(12300 + i as i32, None)],
                            }),
                            screen: (i == 1).then(|| crate::voip::room::Track {
                                endpoint: "demo-screen".into(),
                                layers: vec![(9400, None)],
                            }),
                            can_unmute: i != 2,
                            ..Default::default()
                        },
                    });
                }
            }
        }
        Some(RoomPage {
            chat,
            broadcast,
            manage: c.can_manage,
            public: !c.username.is_empty(),
            info,
            guests,
            next: String::new(),
        })
    }
    pub(in crate::ui::home) fn demo_room_command(
        &mut self,
        cmd: &RoomCmd,
    ) -> Result<Reply, String> {
        let mut p = self
            .rooms
            .demo
            .get(&cmd.chat)
            .cloned()
            .or_else(|| self.sample_room(cmd.chat))
            .ok_or("Чат недоступен")?;
        let c = self
            .chats
            .get(&cmd.chat)
            .filter(|c| !c.left)
            .ok_or("Чат недоступен")?;
        p.manage = c.can_manage;
        if !cmd.valid(&p, chrono::Utc::now().timestamp()) {
            return Err("Данные видеочата изменились".into());
        }
        use RoomAction::*;
        match &cmd.action {
            Inspect => return Ok(Reply::Room(Box::new(p))),
            Identities => {
                let mut actors = vec![self.chats[&self.me].clone()];
                if p.manage {
                    actors.push(c.clone());
                }
                return Ok(Reply::RoomActors(actors, None));
            }
            Invite => return Err("В деморежиме ссылка недоступна".into()),
            More { .. } => return Err("Обновите список".into()),
            Create { title, at } => {
                p.info = Some(RoomInfo {
                    id: 10101 + self.next_ticket as i64,
                    title: title.clone(),
                    version: 1,
                    scheduled: *at,
                    ..Default::default()
                });
            }
            End { .. } => {
                p.info = None;
                p.guests.clear();
                p.next.clear();
            }
            _ => {
                let info = p.info.as_mut().ok_or("Встреча завершена")?;
                info.version += 1;
                match &cmd.action {
                    Subscribe { enabled, .. } => info.subscribed = *enabled,
                    Start { .. } => {
                        info.scheduled = None;
                        info.subscribed = false;
                    }
                    Comments { enabled } => info.messages = *enabled,
                    Rename { to, .. } => info.title = to.clone(),
                    _ => return Err("Изменение недоступно".into()),
                }
            }
        }
        self.rooms.demo.insert(cmd.chat, p);
        Ok(Reply::RoomApplied)
    }
    pub(in crate::ui::home) fn demo_room(&mut self, scene: &str) {
        let chat = match scene {
            "broadcast" | "broadcast-join" | "broadcast-overlay" | "broadcast-chat"
            | "broadcast-bar" | "broadcast-info" | "room-stream" | "room-listening" => {
                -1000000000401
            }
            "room-reminder" => -202,
            _ => -201,
        };
        self.select(chat);
        let Some(mut page) = self.sample_room(chat) else {
            return;
        };
        if matches!(
            scene,
            "room-new" | "room-create" | "room-preview" | "room-later"
        ) {
            page.info = None;
            page.guests.clear();
        }
        if matches!(scene, "room-scheduled" | "room-reminder") {
            let i = page.info.as_mut().unwrap();
            i.count = 0;
            i.cameras = 0;
            i.scheduled = Some(chrono::Utc::now().timestamp() as i32 + 4900);
            page.guests.clear();
        }
        if scene.starts_with("broadcast") {
            let i = page.info.as_mut().unwrap();
            i.rtmp = true;
            i.title = "Рассвет над горами".into();
            i.cameras = 0;
            if matches!(scene, "broadcast-chat" | "broadcast-overlay") {
                for g in &mut page.guests {
                    g.state.video = false;
                    g.state.presenting = false;
                    g.state.camera = None;
                    g.state.screen = None;
                }
            } else {
                page.guests.clear();
            }
        }
        let mut v = View {
            chat,
            page: Some(page.clone()),
            ..Default::default()
        };
        if matches!(scene, "room-create" | "room-preview" | "room-later") {
            v.setup(scene != "room-create");
            v.name = "Как прошла съёмка в горах".into();
            if scene == "room-preview" {
                let _ = v.review_text();
            }
        }
        if scene == "room-rename" {
            v.mode = Mode::Rename;
            v.name = "Новые идеи".into();
        }
        if scene == "room-end" {
            v.mode = Mode::Confirm(RoomAction::End { scheduled: None });
        }
        if matches!(
            scene,
            "room-record"
                | "broadcast-join"
                | "room-choose"
                | "room-live"
                | "room-bar"
                | "room-listening"
                | "broadcast"
                | "broadcast-bar"
                | "broadcast-chat"
                | "broadcast-overlay"
                | "room-chat"
                | "room-grid"
                | "room-focus"
                | "room-camera"
                | "room-camera-confirm"
                | "room-camera-bar"
                | "room-camera-grid"
                | "room-share"
                | "room-share-bar"
                | "room-share-confirm"
        ) {
            let mut me = self.chats[&self.me].clone();
            me.title = self.name.clone();
            me.kind = Kind::User;
            v.choose_identity(vec![me, self.chats[&chat].clone()], None, self.me);
            if scene == "room-record" {
                v.page.as_mut().unwrap().info.as_mut().unwrap().recording = true;
            }
        }
        self.update_room_mark(chat, page.id());
        self.rooms.demo.insert(chat, page);
        self.rooms.view = Some(v);
        self.sheet = Sheet::Room(chat);
        if matches!(
            scene,
            "room-live"
                | "room-bar"
                | "room-listening"
                | "broadcast"
                | "broadcast-bar"
                | "broadcast-chat"
                | "broadcast-overlay"
                | "room-chat"
                | "room-grid"
                | "room-focus"
                | "room-camera"
                | "room-camera-confirm"
                | "room-camera-bar"
                | "room-camera-grid"
                | "room-share"
                | "room-share-bar"
                | "room-share-confirm"
        ) {
            self.connect_room(&Prefs::default());
            if scene.starts_with("room-camera")
                && scene != "room-camera-confirm"
                && let Some(s) = &self.rooms.live
            {
                s.join.control.request_camera(true);
            }
            if matches!(scene, "room-share" | "room-share-bar")
                && let Some(s) = &self.rooms.live
            {
                s.join.control.share(None, false);
            }
            if matches!(scene, "broadcast-chat" | "broadcast-overlay" | "room-chat")
                && let Some(s) = &self.rooms.live
                && let Some(v) = &mut self.rooms.view
            {
                let now = chrono::Utc::now().timestamp() as i32;
                for (id, author, text) in [
                    (1, 101, "Звук отличный!"),
                    (2, 102, "🔥"),
                    (3, self.me, "Где снято это видео?"),
                    (4, 101, "Это озеро в горах, сразу после рассвета."),
                ] {
                    s.join
                        .control
                        .panel()
                        .receive(crate::voip::room::comments::Update {
                            id,
                            author,
                            admin: author == 101,
                            date: now,
                            text,
                            custom: false,
                        });
                }
                v.comments.open = scene != "broadcast-overlay";
            }
            if let Some(v) = &mut self.rooms.view {
                if scene == "room-share-confirm" {
                    v.sharing = sharing::Select::demo(false);
                }
                if scene == "room-camera-confirm" {
                    v.device.prompt = Some(false);
                }
                if matches!(scene, "room-grid" | "room-camera-grid") {
                    v.stage = Some(stage::Stage::grid());
                }
                if scene == "room-focus" {
                    v.stage = Some(stage::Stage::focus(102, true));
                }
            }
            if matches!(
                scene,
                "broadcast-bar" | "room-bar" | "room-camera-bar" | "room-share-bar"
            ) {
                self.sheet = Sheet::None;
            }
        }
    }
}
