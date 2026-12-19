use super::*;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Posting {
    pub defaults: Restrictions,
    pub personal: Restrictions,
    pub until: i32,
    pub slow: bool,
}
impl Posting {
    pub fn denied(self, now: i64) -> Restrictions {
        if self.until <= 0 || self.until == i32::MAX || i64::from(self.until) > now {
            self.defaults.union(self.personal)
        } else {
            self.defaults
        }
    }
    pub fn temporary(self) -> bool {
        self.until > 0 && self.until < i32::MAX && !self.personal.empty()
    }
    pub fn permanently_locked(self) -> bool {
        let rules = if self.temporary() {
            self.defaults
        } else {
            self.denied(0)
        };
        rules.has(Limit::View) || rules.muted()
    }
}

impl Chat {
    pub fn denies(&self, kind: Limit) -> bool {
        if self.kind != Kind::Group || self.staff.admin {
            return false;
        }
        let bans = self.posting.denied(chrono::Utc::now().timestamp());
        bans.has(kind) || bans.has(Limit::View)
    }
    pub fn slowed(&self) -> bool {
        self.kind == Kind::Group && !self.staff.admin && self.posting.slow
    }
}
impl Limit {
    pub fn message(self) -> &'static str {
        match self {
            Self::Plain => "Отправка текста в этой группе запрещена",
            Self::Photos => "В эту группу нельзя отправлять фотографии",
            Self::Videos => "В эту группу нельзя отправлять видео",
            Self::Documents => "В эту группу нельзя отправлять файлы",
            Self::Voice => "В этой группе запрещены голосовые сообщения",
            Self::Stickers | Self::Gif => "В этой группе запрещены стикеры или GIF",
            Self::Polls => "Участники этой группы не могут создавать опросы",
            Self::Inline => "Встроенные боты недоступны в этой группе",
            Self::Reactions => "Реакции в этой группе недоступны",
            _ => "Действие запрещено в этой группе",
        }
    }
    pub fn for_draft(d: &Draft) -> impl Iterator<Item = Self> + use<> {
        let checks = if let Some(target) = &d.caption_target {
            [Some(Self::for_media(&target.kind)), None]
        } else if d.files.is_empty() {
            [Some(Self::Plain), None]
        } else if d.send_media() {
            [
                d.files.iter().any(Upload::is_photo).then_some(Self::Photos),
                d.files.iter().any(Upload::is_movie).then_some(Self::Videos),
            ]
        } else {
            [Some(Self::Documents), None]
        };
        checks.into_iter().flatten()
    }
    pub fn for_media(kind: &MediaKind) -> Self {
        match kind {
            MediaKind::Photo => Self::Photos,
            MediaKind::Video => Self::Videos,
            MediaKind::Round => Self::Round,
            MediaKind::Animation => Self::Gif,
            MediaKind::Voice => Self::Voice,
            MediaKind::Music => Self::Audio,
            MediaKind::Sticker => Self::Stickers,
            MediaKind::File => Self::Documents,
            MediaKind::Poll => Self::Polls,
            _ => Self::Plain,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn audio_may_be_sent_when_plain_messages_are_disabled_and_bans_expire() {
        let p = Posting {
            defaults: Restrictions::default().with(&[Limit::Plain]),
            personal: Restrictions::default().mute(),
            until: 500,
            ..Default::default()
        };
        assert!(p.denied(499).has(Limit::Voice));
        assert!(!p.permanently_locked());
        assert!(p.denied(500).has(Limit::Plain));
        assert!(!p.denied(500).has(Limit::Voice));
        assert!(Posting { until: 0, ..p }.permanently_locked());
    }
}
