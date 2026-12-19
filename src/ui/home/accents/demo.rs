use super::*;
fn sample_book() -> Arc<AccentBook> {
    let mut book = AccentBook::default();
    for i in 0..7 {
        book.names.push(Pigment {
            id: i,
            day: PaintStops::base(i, false).unwrap(),
            night: PaintStops::base(i, true).unwrap(),
            hidden: false,
            channel: 0,
            group: 0,
        })
    }
    let swatches = [
        [0x6d6dda, 0x83e0e2, 0xfad462],
        [0x318bf0, 0x65dbbe, 0x318bf0],
        [0xc15aa3, 0xf597b9, 0x9055da],
        [0x198c88, 0xa4df62, 0xf1ed74],
        [0xdf574e, 0xfad768, 0xdf574e],
        [0x6768db, 0xc095f4, 0xffbcf2],
        [0xb56232, 0xf49e65, 0x88d7dd],
        [0x356592, 0x86b9dc, 0x41addd],
        [0x337be4, 0x7961cc, 0x96e2dd],
        [0x8e4070, 0xd3749e, 0xeb9f72],
        [0x246a82, 0x43b4c6, 0x45cbac],
        [0x715ec2, 0xb784ca, 0xcc99ff],
        [0x3e674b, 0x3e9e7e, 0xa8da7f],
        [0xcf4f65, 0xde8757, 0xeada90],
        [0x39609a, 0x283555, 0xaabfdb],
    ];
    for (i, colors) in swatches.into_iter().enumerate() {
        let [a, b, c] = colors;
        let stops = PaintStops {
            sample: colors,
            bg: [b, a],
            ring: [b, c],
        };
        let profile = Pigment {
            id: i as i32 + 10,
            day: stops,
            night: stops,
            hidden: false,
            channel: 2,
            group: 3,
        };
        if i < 8 {
            book.names.push(profile.clone())
        }
        book.profiles.push(profile);
    }
    book.patterns = (5001..=5015).collect();
    Arc::new(book)
}
fn ink(id: i32, doc: i64) -> PeerInk {
    PeerInk {
        id: Some(id),
        pattern: Some(doc),
        ..Default::default()
    }
}
impl Desk {
    pub(in crate::ui::home) fn demo_accents(
        &self,
        chat: Option<ChatId>,
        change: Option<&AccentChange>,
    ) -> Result<Reply, String> {
        let book = sample_book();
        let Some(id) = chat else {
            return Ok(Reply::Accents(book, None));
        };
        let peer = self.chats.get(&id).ok_or("Чат недоступен")?;
        if id != self.me && (!peer.can_manage || peer.left || !peer.staff.modern) {
            return Err("Нет прав на изменение оформления".into());
        }
        let owner = AccentAccess {
            chat: id,
            kind: peer.kind,
            premium: true,
            level: 9,
            profile_min: 5,
            message_icon_min: 4,
            current: peer.paint.as_deref().cloned().unwrap_or_default(),
            collectible: peer
                .emoji_status
                .as_ref()
                .is_some_and(|v| v.gift.is_some() && v.visible(chrono::Utc::now().timestamp())),
        };
        if let Some(change) = change {
            change.valid(&owner, &book)?;
            return Ok(Reply::AccentSaved);
        }
        Ok(Reply::Accents(book, Some(Box::new(owner))))
    }
    pub(in crate::ui::home) fn sample_accent(&mut self, prefs: &mut Prefs, scene: &str) {
        if !self.offline() {
            return;
        }
        self.accents.book = sample_book();
        self.sample_replies(prefs, "replies");
        for (id, index, pattern) in [
            (self.me, 10, 5002),
            (101, 12, 5003),
            (103, 11, 5006),
            (204, 13, 5004),
            (-201, 14, 5001),
        ] {
            if let Some(c) = self.chats.get_mut(&id) {
                c.paint = PeerPaint {
                    name: ink(index, pattern),
                    profile: ink(index + 8, pattern),
                }
                .shared()
            }
        }
        if scene == "colored" {
            self.open_side(Side::Info);
            return;
        }
        let chat = if scene == "color-group" {
            -201
        } else {
            self.me
        };
        let Ok(Reply::Accents(_, Some(owner))) = self.demo_accents(Some(chat), None) else {
            return;
        };
        let profile = matches!(scene, "profile-color" | "color-group" | "color-confirm");
        self.accents.editor = Some(Box::new(Edit {
            other: owner.current.get(!profile).clone(),
            owner: Some(owner),
            profile,
            night: prefs.dark,
            chosen: if profile {
                ink(10, 5005)
            } else {
                ink(15, 5002)
            },
            confirming: scene == "color-confirm",
        }));
        self.sheet = Sheet::Accents(chat);
    }
}
