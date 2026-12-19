//! Wallpaper metadata belongs to this login only. Nothing here is serialized.
use super::*;
use zeroize::Zeroizing;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct PaperFile {
    pub id: i64,
    pub hash: i64,
    pub document: i64,
    pub pattern: bool,
}
impl std::fmt::Debug for PaperFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PaperFile")
            .field("pattern", &self.pattern)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum PaperSource {
    #[default]
    Fill,
    File(PaperFile),
    Channel(String),
    Upload,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ChatPaper {
    pub source: PaperSource,
    pub colors: Vec<u32>,
    pub rotation: i32,
    pub intensity: Option<i32>,
    pub blur: bool,
    pub motion: bool,
}
impl ChatPaper {
    pub fn fill(colors: &[u32], rotation: i32) -> Self {
        Self {
            colors: colors.to_vec(),
            rotation,
            ..Default::default()
        }
    }
    pub fn file(&self) -> Option<PaperFile> {
        if let PaperSource::File(v) = self.source {
            Some(v)
        } else {
            None
        }
    }
    pub fn matches_offer(&self, other: &ChatPaper) -> bool {
        self == other || self.file().is_some() && self.file() == other.file()
    }
    pub fn pattern(&self) -> bool {
        self.file().is_some_and(|v| v.pattern)
    }
    pub fn photo(&self) -> bool {
        matches!(
            self.source,
            PaperSource::Upload | PaperSource::File(PaperFile { pattern: false, .. })
        )
    }
    pub fn label(&self) -> &str {
        match &self.source {
            PaperSource::File(f) if f.pattern => "Узор",
            PaperSource::File(_) => "Фото",
            PaperSource::Channel(e) => e,
            PaperSource::Upload => "Своё фото",
            PaperSource::Fill if self.colors.len() < 2 => "Цвет",
            _ => "Градиент",
        }
    }
    pub fn valid(&self) -> bool {
        if self.colors.len() > 4
            || self.colors.iter().any(|&v| v > 0xffffff)
            || self.intensity.is_some_and(|v| !(-100..=100).contains(&v))
            || !(0..360).contains(&self.rotation)
            || self.rotation % 45 != 0
        {
            return false;
        }
        match &self.source {
            PaperSource::Channel(s) => {
                !s.trim().is_empty() && s.len() <= 96 && !s.chars().any(char::is_control)
            }
            PaperSource::Fill => !self.colors.is_empty(),
            PaperSource::File(f) => {
                f.id != 0 && f.document != 0 && (!f.pattern || !self.colors.is_empty())
            }
            PaperSource::Upload => self.colors.is_empty(),
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PaperRole {
    #[default]
    View,
    User {
        premium: bool,
    },
    Channel,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoomPaper {
    pub current: Option<ChatPaper>,
    pub overridden: bool,
    pub role: PaperRole,
}
pub type PaperUpload = Arc<Zeroizing<Vec<u8>>>;
#[derive(Clone)]
pub struct PaperChange {
    pub chat: ChatId,
    pub before: RoomPaper,
    pub next: Option<ChatPaper>,
    pub both: bool,
    pub revert: bool,
    pub message: Option<MsgId>,
    pub jpeg: Option<PaperUpload>,
}
impl PaperChange {
    pub fn valid(&self, page: &ThemePage) -> bool {
        let current = &page.wall;
        if self.chat != page.chat
            || current != &self.before
            || !page.allowed
            || current.role == PaperRole::View
        {
            return false;
        }
        if self.revert {
            return current.overridden
                && matches!(current.role, PaperRole::User { .. })
                && !self.both
                && self.next.is_none()
                && self.message.is_none()
                && self.jpeg.is_none();
        }
        let Some(next) = &self.next else {
            return current.current.is_some()
                && !self.both
                && self.message.is_none()
                && self.jpeg.is_none();
        };
        if !next.valid()
            || self.both && current.role != (PaperRole::User { premium: true })
            || !self.both && current.current.as_ref() == Some(next)
            || self.message.is_some_and(|id| {
                id <= 0
                    || self.both
                    || self.jpeg.is_some()
                    || !matches!(current.role, PaperRole::User { .. })
            })
        {
            return false;
        }
        match &next.source {
            PaperSource::Channel(s) => {
                current.role == PaperRole::Channel
                    && self.jpeg.is_none()
                    && page.get(&SharedKey::Emoji(s.clone())).is_some()
            }
            PaperSource::Upload => self
                .jpeg
                .as_ref()
                .is_some_and(|j| j.len() <= 8 * 1024 * 1024 && j.starts_with(&[255, 216, 255])),
            _ => self.jpeg.is_none(),
        }
    }
}

impl std::fmt::Debug for PaperChange {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PaperChange")
            .field("both", &self.both)
            .field("revert", &self.revert)
            .field("upload", &self.jpeg.is_some())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_cross_chat_overrides_or_stale_writes() {
        let mut page = ThemePage {
            chat: 28,
            allowed: true,
            wall: RoomPaper {
                role: PaperRole::User { premium: false },
                ..Default::default()
            },
            ..Default::default()
        };
        let mut change = PaperChange {
            chat: 28,
            before: page.wall.clone(),
            next: Some(ChatPaper::fill(&[0xaa99dd, 0, 0x9944aa], 0)),
            both: false,
            revert: false,
            message: None,
            jpeg: None,
        };
        assert!(change.valid(&page));
        page.chat = 29;
        assert!(!change.valid(&page));
        page.chat = 28;
        change.both = true;
        assert!(!change.valid(&page));
        page.wall.role = PaperRole::User { premium: true };
        assert!(!change.valid(&page));
        change.before = page.wall.clone();
        assert!(change.valid(&page));
        change.message = Some(2);
        assert!(!change.valid(&page));
        change.both = false;
        assert!(change.valid(&page));
        page.wall.role = PaperRole::Channel;
        change.before = page.wall.clone();
        assert!(!change.valid(&page));
        change.message = None;
        change.both = true;
        assert!(!change.valid(&page));
        change.both = false;
        assert!(change.valid(&page));
        page.wall.current = change.next.clone();
        assert!(!change.valid(&page));
        page.allowed = false;
        change.before = page.wall.clone();
        change.next = None;
        assert!(!change.valid(&page));
    }
    #[test]
    fn validate_wallpaper_sources_angles_and_intensities() {
        assert!(!ChatPaper::default().valid());
        assert!(!ChatPaper::fill(&[0x01000000], 0).valid());
        let mut paper = ChatPaper::fill(&[0, 0xffffff], 91);
        assert!(!paper.valid());
        paper.rotation = 315;
        assert!(paper.valid());
        paper.intensity = Some(-101);
        assert!(!paper.valid());
        paper.intensity = Some(-100);
        paper.source = PaperSource::File(PaperFile {
            id: 3,
            hash: 5,
            document: 7,
            pattern: true,
        });
        assert!(paper.pattern() && paper.valid());
        paper.colors.clear();
        assert!(!paper.valid());
    }
}
