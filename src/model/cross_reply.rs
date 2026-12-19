use super::*;

/// Cross-chat replies have their own composer. They never replace either
/// conversation's normal draft or enter the ordinary outgoing retry queue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CrossReply {
    pub source: ChatId,
    pub id: MsgId,
    pub quote: Option<Arc<Quotation>>,
    pub to: ChatId,
    pub topic: Option<MsgId>,
    pub message: String,
    pub silent: bool,
    pub nonce: i64,
    sender: ChatId,
    media_id: i64,
    original: String,
    kind: MediaKind,
    label: String,
    edit: Option<i64>,
}
impl CrossReply {
    pub fn allowed(m: &Message) -> bool {
        m.id > 0
            && m.can_export()
            && !m.service
            && !m.media.spoiler
            && !m.entities.iter().any(|e| e.kind == EntityType::Spoiler)
    }
    pub fn new(m: &Message, quote: Option<Arc<Quotation>>, silent: bool) -> Self {
        Self {
            source: m.chat,
            id: m.id,
            quote,
            to: 0,
            topic: None,
            message: String::new(),
            silent,
            nonce: rand::random(),
            media_id: m.media.object_id,
            sender: m.sender,
            original: m.text.clone(),
            kind: m.media.kind.clone(),
            label: m.media.label().into(),
            edit: m.edit_time,
        }
    }
    pub fn still_current(&self, m: &Message) -> bool {
        Self::allowed(m)
            && m.chat == self.source
            && m.id == self.id
            && m.sender == self.sender
            && m.text == self.original
            && m.edit_time == self.edit
            && m.media.object_id == self.media_id
            && m.media.kind == self.kind
            && m.media.label() == self.label
            && self.quote.as_ref().is_none_or(|q| {
                !q.text.trim().is_empty() && q.text.chars().count() <= 1024 && q.matches(&m.text)
            })
    }
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.to == 0 || self.source == 0 || self.id <= 0 || self.to == self.source {
            return Err("Выберите другой чат");
        }
        if self.topic.is_some_and(|id| id < 1) {
            return Err("Выберите тему");
        }
        if self.message.trim().is_empty() {
            return Err("Напишите ответ");
        }
        if self.message.chars().count() > 4096 {
            return Err("В ответе больше 4096 символов");
        }
        Ok(())
    }
}
