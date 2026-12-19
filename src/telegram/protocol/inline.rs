use super::*;
use grammers_client::media::PhotoSize;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct InlineSearch {
    pub chat: ChatId,
    pub bot: Option<ChatId>,
    pub username: String,
    pub query: String,
    pub offset: String,
}
impl InlineSearch {
    pub fn valid(&self) -> bool {
        self.chat != 0
            && self.query.chars().count() <= 256
            && self.offset.len() <= 1024
            && self.bot.is_none_or(|id| id > 0)
            && ((self.bot.is_some() && self.username.is_empty()) || valid_bot_name(&self.username))
    }
}

pub fn valid_bot_name(value: &str) -> bool {
    let name = value.strip_prefix('@').unwrap_or(value);
    (1..=32).contains(&name.len()) && name.bytes().all(|b| b == b'_' || b.is_ascii_alphanumeric())
}

#[derive(Clone, Debug)]
pub struct InlineSend {
    pub chat: ChatId,
    pub reply: ReplyTarget,
    pub silent: bool,
    pub nonce: i64,
    pub query_id: i64,
    pub result_id: String,
}

#[derive(Clone, Debug)]
pub struct InlineResult {
    pub query_id: i64,
    pub result_id: String,
    pub kind: String,
    pub title: String,
    pub description: String,
    pub message: String,
    pub url: String,
    pub buttons: Vec<String>,
    pub unavailable: Option<&'static str>,
    pub thumb: Option<Arc<PhotoSize>>,
}

#[derive(Debug)]
pub struct InlinePage {
    pub bot: Chat,
    pub rows: Vec<InlineResult>,
    pub next: Option<String>,
    pub gallery: bool,
    pub switch_pm: Option<(String, String)>,
}
