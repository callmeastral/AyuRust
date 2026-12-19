use super::*;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ActivityKind {
    Read,
    Reactions(Option<ReactionKey>),
    Votes(Option<Vec<u8>>),
}
impl ActivityKind {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Read => "Прочитали",
            Self::Reactions(_) => "Реакции",
            Self::Votes(_) => "Голоса",
        }
    }
    pub fn permits(&self, c: &Chat, m: &Message, now: i64) -> bool {
        if c.left
            || c.id != m.chat
            || m.id <= 0
            || m.meta.pending.is_some()
            || m.service
            || m.media.expiring
            || m.expires.is_some_and(|t| t <= now)
            || matches!(c.kind, Kind::Channel | Kind::Saved)
        {
            return false;
        }
        match self {
            Self::Read => {
                m.outgoing && (c.kind == Kind::Group || c.kind == Kind::User && c.read_out >= m.id)
            }
            Self::Reactions(emoji) => {
                m.list_reactions
                    && m.reactions.iter().any(|v| {
                        v.count > 0
                            && v.key.ordinary()
                            && emoji.as_ref().is_none_or(|s| s == &v.key)
                    })
            }
            Self::Votes(key) => m.media.survey.as_ref().is_some_and(|p| {
                p.public
                    && p.results_visible()
                    && p.total > 0
                    && key
                        .as_ref()
                        .is_none_or(|k| p.choices.iter().any(|o| &o.key == k))
            }),
        }
    }
}
#[derive(Clone, Debug)]
pub struct ActivityRequest {
    pub chat: ChatId,
    pub id: MsgId,
    pub kind: ActivityKind,
    pub offset: Option<String>,
    pub poll: Option<i64>,
}
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Participation {
    Read,
    Reaction(ReactionKey),
    Vote(Vec<Vec<u8>>),
}
#[derive(Clone, Debug)]
pub struct Participant {
    pub id: ChatId,
    pub peer: Option<Chat>,
    pub date: i32,
    pub action: Participation,
}
#[derive(Debug)]
pub struct ActivityPage {
    pub rows: Vec<Participant>,
    pub next: Option<String>,
    pub total: usize,
}
