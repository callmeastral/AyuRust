use super::*;
use std::ops::{Deref, DerefMut};

/// Fields usually absent on incoming messages. Keep expiry and forwards in
/// the main record since they can be present on every item in a chat.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MessageFields {
    pub wallpaper: Option<Arc<ChatPaper>>,
    pub reply_extra: Option<Arc<ReplyExtra>>,
    pub album: Option<i64>,
    pub effect: Option<EffectId>,
    pub buttons: Option<Arc<BotBoard>>,
    pub via_bot: Option<ChatId>,
    pub schedule: Option<Arc<ScheduleInfo>>,
    pub pending: Option<Ticket>,
}
static EMPTY: MessageFields = MessageFields {
    wallpaper: None,
    reply_extra: None,
    album: None,
    effect: None,
    buttons: None,
    via_bot: None,
    schedule: None,
    pending: None,
};

/// A missing block occupies one pointer and is read as the empty value.
/// Edits to a search result or a preview never affect its timeline copy.
#[derive(Clone, Default, Debug)]
pub struct MessageMetadata(Option<Arc<MessageFields>>);
impl From<MessageFields> for MessageMetadata {
    fn from(v: MessageFields) -> Self {
        if v == EMPTY {
            Self::default()
        } else {
            Self(Some(Arc::new(v)))
        }
    }
}
impl Deref for MessageMetadata {
    type Target = MessageFields;
    #[inline]
    fn deref(&self) -> &MessageFields {
        match self.0.as_deref() {
            Some(meta) => meta,
            None => &EMPTY,
        }
    }
}
impl DerefMut for MessageMetadata {
    fn deref_mut(&mut self) -> &mut MessageFields {
        Arc::make_mut(
            self.0
                .get_or_insert_with(|| Arc::new(MessageFields::default())),
        )
    }
}
impl PartialEq for MessageMetadata {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (None, None) => true,
            (Some(a), Some(b)) => a == b,
            _ => **self == **other,
        }
    }
}

impl MessageMetadata {
    #[cfg(test)]
    pub(crate) fn has_storage(&self) -> bool {
        self.0.is_some()
    }
    pub(crate) fn compact(&mut self) {
        if self.0.as_deref().is_some_and(|v| v == &EMPTY) {
            self.0 = None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_metadata_has_no_heap_block_even_after_clearing_a_ticket() {
        assert_eq!(
            std::mem::size_of::<MessageMetadata>(),
            std::mem::size_of::<usize>()
        );
        assert_eq!(EMPTY, MessageFields::default());
        let mut meta = MessageMetadata::from(MessageFields::default());
        assert!(meta.0.is_none());
        assert_eq!(meta.pending, None);
        assert!(meta.0.is_none());
        meta.pending = Some(42);
        meta.compact();
        assert!(meta.0.is_some());
        meta.pending = None;
        assert_eq!(meta, MessageMetadata::default());
        meta.compact();
        assert!(meta.0.is_none());
    }
    #[test]
    fn independent_revisions_preserve_other_fields_and_only_copy_on_write() {
        let mut m = Message {
            expires: Some(123),
            forward: "Автор".into(),
            meta: MessageFields {
                album: Some(-99),
                via_bot: Some(56),
                effect: EffectId::new(78),
                pending: Some(7),
                schedule: Some(Arc::new(ScheduleInfo::default())),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        };
        let other = m.clone();
        let same = |a: &Message, b: &Message| {
            Arc::ptr_eq(a.meta.0.as_ref().unwrap(), b.meta.0.as_ref().unwrap())
        };
        assert!(same(&other, &m));
        m.meta.pending = None;
        m.meta.compact();
        assert!(!same(&other, &m));
        assert_eq!(other.meta.pending, Some(7));
        assert_eq!(m.meta.album, Some(-99));
        assert_eq!(m.meta.via_bot, Some(56));
        assert_eq!(m.meta.effect, EffectId::new(78));
        assert!(m.meta.schedule.is_some());
        assert_eq!(m.expires, Some(123));
        assert_eq!(&*m.forward, "Автор");
    }

    #[test]
    fn history_reclaims_empty_metadata_in_pages_and_upserts() {
        let mut h = crate::history::History::default();
        let make = |id| {
            let mut m = Message {
                id,
                ..Default::default()
            };
            m.meta.album = Some(12);
            m.meta.album = None;
            assert!(m.meta.0.is_some());
            m
        };
        h.upsert(make(3));
        h.page(vec![make(2), make(1)], true, 0);
        assert_eq!(h.len(), 3);
        assert!(h.iter().all(|m| m.meta.0.is_none()));
    }
}
