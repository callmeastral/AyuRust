use super::*;
use std::ops::{Deref, DerefMut};
use std::sync::LazyLock;

static EMPTY: LazyLock<Media> = LazyLock::new(Media::default);

/// Plain messages store one null pointer. A thumbnail, waveform or poll is
/// shared by timeline, search and preview until one copy is edited.
#[derive(Clone, Default, Debug)]
pub struct MessageMedia(Option<Arc<Media>>);

impl From<Media> for MessageMedia {
    fn from(value: Media) -> Self {
        if value.kind == MediaKind::None && value == *EMPTY {
            Self(None)
        } else {
            Self(Some(Arc::new(value)))
        }
    }
}
impl Deref for MessageMedia {
    type Target = Media;
    fn deref(&self) -> &Media {
        match self.0.as_deref() {
            Some(media) => media,
            None => &EMPTY,
        }
    }
}
impl DerefMut for MessageMedia {
    fn deref_mut(&mut self) -> &mut Media {
        Arc::make_mut(self.0.get_or_insert_with(|| Arc::new(Media::default())))
    }
}
impl PartialEq for MessageMedia {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (None, None) => true,
            (Some(a), Some(b)) => a == b,
            _ => **self == **other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_allocation_for_empty_media_and_no_mutation_leaks_between_copies() {
        let mut m = Message::default();
        assert_eq!(
            std::mem::size_of::<MessageMedia>(),
            std::mem::size_of::<usize>()
        );
        assert!(m.media.0.is_none());
        assert!(!m.media.spoiler);
        assert!(MessageMedia::from(Media::default()).0.is_none());
        let original = m.clone();
        m.media.kind = MediaKind::Photo;
        m.media.title = "Альбом".into();
        let mut copy = m.clone();
        assert!(Arc::ptr_eq(
            m.media.0.as_ref().unwrap(),
            copy.media.0.as_ref().unwrap()
        ));
        copy.media.title.push('!');
        assert_eq!(m.media.title, "Альбом");
        assert_eq!(copy.media.title, "Альбом!");
        assert!(original.media.0.is_none());
        let mut empty = MessageMedia::default();
        empty.title.clear();
        assert_eq!(empty, original.media);
        assert!(
            MessageMedia::from(Media {
                expiring: true,
                ..Default::default()
            })
            .expiring
        );
    }
}
