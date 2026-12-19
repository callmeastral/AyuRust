use super::*;

/// An immutable outgoing request. Reuse its random ids on a manual retry,
/// including when the first RPC completed but the reply never arrived.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Delivery {
    pub ids: Vec<i64>,
    pub chat: ChatId,
    pub created: i64,
    pub text: String,
    pub entities: Vec<Entity>,
    pub reply: Option<MsgId>,
    #[serde(skip)]
    quote: Option<Arc<Quotation>>,
    pub thread: Option<MsgId>,
    forum: bool,
    files: Vec<u64>,
    as_files: bool,
    #[serde(skip)]
    caption_above: bool,
    spoiler: bool,
    silent: bool,
    pub scheduled: Option<i64>,
    repeat: Option<i32>,
    pub markdown: bool,
    pub preview: bool,
    #[serde(default)]
    pub effect: Option<EffectId>,
    #[serde(default)]
    pub web_choice: Option<Box<PreviewChoice>>,
}

impl Draft {
    pub fn prepare_delivery(&mut self, chat: ChatId, markdown: bool, preview: bool) {
        if self.edit.is_some() {
            self.delivery = None;
            return;
        }
        if self
            .delivery
            .as_ref()
            .is_some_and(|v| v.matches(chat, self, markdown, preview))
        {
            return;
        }
        let mut ids = Vec::with_capacity(self.files.len().max(1));
        while ids.len() < self.files.len().max(1) {
            let next = rand::random::<i64>();
            if next != 0 && !ids.contains(&next) {
                ids.push(next);
            }
        }
        self.delivery = Some(Arc::new(Delivery {
            ids,
            chat,
            created: chrono::Utc::now().timestamp(),
            text: self.text.clone(),
            entities: self.entities.clone(),
            reply: self.reply,
            quote: self.quote.clone(),
            thread: self.thread,
            forum: self.forum,
            files: self.files.iter().map(|f| f.id).collect(),
            as_files: self.as_files,
            caption_above: self.caption_first(),
            spoiler: self.spoiler,
            silent: self.silent,
            scheduled: self.scheduled,
            repeat: self.repeat,
            markdown,
            preview,
            effect: self.effect,
            web_choice: self.web_choice.clone(),
        }));
    }
}

impl Delivery {
    pub fn matches(&self, chat: ChatId, d: &Draft, markdown: bool, preview: bool) -> bool {
        self.chat == chat
            && d.edit.is_none()
            && self.markdown == markdown
            && self.preview == preview
            && self.effect == d.effect
            && self.web_choice == d.web_choice
            && self.silent == d.silent
            && self.scheduled == d.scheduled
            && self.repeat == d.repeat
            && self.reply == d.reply
            && self.quote == d.quote
            && self.thread == d.thread
            && self.forum == d.forum
            && self.text == d.text
            && self.entities == d.entities
            && self.as_files == d.as_files
            && self.caption_above == d.caption_first()
            && self.spoiler == d.spoiler
            && self.files.iter().copied().eq(d.files.iter().map(|f| f.id))
            && self.ids.len() == d.files.len().max(1)
            && self
                .ids
                .iter()
                .enumerate()
                .all(|(i, &id)| id != 0 && !self.ids[..i].contains(&id))
    }
    pub fn recoverable(&self) -> bool {
        self.files.is_empty()
            && self.quote.is_none()
            && self.scheduled.is_none()
            && self.repeat.is_none()
            && self.ids.len() == 1
            && self.ids[0] != 0
            && self.chat != 0
            && !self.text.trim().is_empty()
            && self.text.len() <= 16384
    }
    pub fn restore(self: &Arc<Self>) -> Option<Draft> {
        if !self.recoverable() {
            return None;
        }
        let d = Draft {
            text: self.text.clone(),
            entities: self.entities.clone(),
            reply: self.reply,
            thread: self.thread,
            forum: self.forum,
            as_files: self.as_files,
            spoiler: self.spoiler,
            silent: self.silent,
            no_preview: !self.preview,
            effect: self.effect,
            web_choice: self.web_choice.clone(),
            delivery: Some(self.clone()),
            ..Default::default()
        };
        d.validate(chrono::Utc::now().timestamp()).ok()?;
        Some(d)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ids(d: &Draft) -> Vec<i64> {
        d.delivery.as_ref().unwrap().ids.clone()
    }
    #[test]
    fn retries_are_scoped_to_the_original_payload_and_target() {
        let mut d = Draft {
            text: "Сообщение".into(),
            ..Default::default()
        };
        d.prepare_delivery(101, false, true);
        let a = ids(&d);
        d.prepare_delivery(101, false, true);
        assert_eq!(ids(&d), a);
        let mut next = d.clone();
        next.delivery = None;
        next.prepare_delivery(101, false, true);
        assert_ne!(a, ids(&next));
        for edit in 0..8 {
            let mut v = d.clone();
            match edit {
                0 => v.text.push('!'),
                1 => v.silent = true,
                2 => v.reply = Some(2),
                3 => v.thread = Some(7),
                4 => v.scheduled = Some(2_000_000_000),
                _ => (),
            }
            v.prepare_delivery(if edit == 5 { -201 } else { 101 }, edit == 6, edit != 7);
            assert_ne!(ids(&v), a);
        }
        d.edit = Some(4);
        d.prepare_delivery(101, false, true);
        assert!(d.delivery.is_none());
    }
    #[test]
    fn album_reuses_every_random_id_and_reordering_breaks_identity() {
        let mut d = Draft {
            files: (1..=10)
                .map(|i| Upload::disk(format!("{i}.png").into()))
                .collect(),
            ..Default::default()
        };
        d.prepare_delivery(-123, true, true);
        let a = ids(&d);
        assert_eq!(a.iter().collect::<HashSet<_>>().len(), 10);
        assert!(!a.contains(&0));
        d.prepare_delivery(-123, true, true);
        assert_eq!(a, ids(&d));
        d.files.swap(0, 9);
        d.prepare_delivery(-123, true, true);
        assert!(ids(&d).iter().all(|id| !a.contains(id)));
        assert_eq!(ids(&d).len(), 10);
        assert!(d.delivery.as_ref().unwrap().restore().is_none());
    }
    #[test]
    fn interrupted_text_retry_roundtrip_preserves_wire_identity() {
        let mut d = Draft {
            text: "🌆 Встречаемся?".into(),
            reply: Some(77),
            thread: Some(10),
            forum: true,
            ..Default::default()
        };
        d.prepare_delivery(-900, false, false);
        let a = ids(&d);
        let b = serde_json::to_vec(&d.delivery).unwrap();
        let delivery: Arc<Delivery> = serde_json::from_slice(&b).unwrap();
        let mut restored = delivery.restore().unwrap();
        assert_eq!(d.target(), restored.target());
        restored.prepare_delivery(-900, false, false);
        assert_eq!(a, ids(&restored));
        d.quote = Some(Arc::new(Quotation {
            text: "Парк".into(),
            offset: 0,
        }));
        d.prepare_delivery(-900, false, false);
        assert!(!d.delivery.as_ref().unwrap().recoverable());
    }
}
