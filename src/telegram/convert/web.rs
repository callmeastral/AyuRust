use super::*;
use grammers_client::tl::types as tt;

pub(in crate::telegram) fn from_message(raw: &tt::MessageMediaWebPage) -> Media {
    let mut media = page(&raw.webpage);
    if let Some(c) = media.web.as_mut() {
        c.size = if raw.force_small_media {
            WebSize::Small
        } else if raw.force_large_media {
            WebSize::Large
        } else {
            WebSize::Auto
        };
    }
    media
}

pub(in crate::telegram) fn refresh(
    channel: Option<ChatId>,
    raw: &te::WebPage,
) -> Option<WebRefresh> {
    let id = match raw {
        te::WebPage::Empty(p) => p.id,
        te::WebPage::Page(p) => p.id,
        _ => return None,
    };
    (id != 0).then(|| WebRefresh {
        channel,
        id,
        media: page(raw).into(),
    })
}

fn clean(s: &str, limit: usize) -> String {
    let mut out = String::new();
    let mut gap = false;
    for c in s.chars().take(limit) {
        if c.is_whitespace() {
            gap = true;
            continue;
        }
        if c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}') {
            continue;
        }
        if gap && !out.is_empty() {
            out.push(' ');
        }
        gap = false;
        out.push(c);
    }
    out
}

pub(in crate::telegram) fn page(raw: &te::WebPage) -> Media {
    let mut card = WebCard::default();
    let mut media = Media::default();
    match raw {
        te::WebPage::Page(p) => {
            if !card.set_address(&p.url) {
                return media;
            }
            card.id = p.id;
            media.title = [
                p.title.as_deref(),
                p.author.as_deref(),
                p.site_name.as_deref(),
            ]
            .into_iter()
            .flatten()
            .map(|v| clean(v, 256))
            .find(|v| !v.is_empty())
            .unwrap_or_default();
            card.description = clean(p.description.as_deref().unwrap_or_default(), 1024);
            if card.description == media.title {
                card.description.clear();
            }
            if let Some(te::Photo::Photo(photo)) = &p.photo
                && photo.id != 0
            {
                media.resolution = photo_size(photo);
                card.photo = Some(photo.id);
                card.can_resize = p.has_large_media;
                card.large_default = match p.r#type.as_deref() {
                    Some("profile" | "app" | "article") => false,
                    Some("photo" | "video" | "gif" | "album") => true,
                    _ => p.has_large_media,
                };
            }
            if media.title.is_empty() && card.description.is_empty() && card.photo.is_none() {
                media.title = card.url.clone();
            }
        }
        te::WebPage::Pending(p) => {
            card.id = p.id;
            card.pending = true;
            if let Some(url) = &p.url {
                card.set_address(url);
            }
            media.title = "Предпросмотр готовится…".into();
        }
        _ => return media,
    }
    media.kind = MediaKind::Web;
    media.web = Some(Box::new(card));
    media
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ignores_untrusted_display_address_and_obeys_the_selected_size() {
        let raw = tt::WebPage {
            has_large_media: true,
            video_cover_photo: false,
            id: 16,
            url: "https://EXAMPLE.org/hello".into(),
            display_url: "other.invalid".into(),
            hash: 1,
            r#type: Some("article".into()),
            site_name: None,
            title: Some("  Статья\nпро \u{202e}озеро ".into()),
            description: Some("я".repeat(2048)),
            photo: Some(
                tt::Photo {
                    has_stickers: false,
                    id: 10,
                    access_hash: 0,
                    file_reference: vec![],
                    date: 0,
                    sizes: vec![
                        tt::PhotoSize {
                            r#type: "s".into(),
                            w: 160,
                            h: 90,
                            size: 5030,
                        }
                        .into(),
                    ],
                    video_sizes: None,
                    dc_id: 2,
                }
                .into(),
            ),
            embed_url: None,
            embed_type: None,
            embed_width: None,
            embed_height: None,
            duration: None,
            author: None,
            document: None,
            cached_page: None,
            attributes: None,
        };
        let mut input = tt::MessageMediaWebPage {
            force_large_media: false,
            force_small_media: false,
            manual: true,
            safe: false,
            webpage: raw.into(),
        };
        let m = from_message(&input);
        assert_eq!(m.kind, MediaKind::Web);
        assert_eq!(m.resolution, [160, 90]);
        assert_eq!(m.title, "Статья про озеро");
        let c = m.web.unwrap();
        assert_eq!(c.host, "example.org");
        assert_eq!(c.description.chars().count(), 1024);
        assert_eq!(c.photo, Some(10));
        assert!(!c.large());
        input.force_large_media = true;
        assert!(from_message(&input).web.unwrap().large());
        input.force_small_media = true;
        assert!(!from_message(&input).web.unwrap().large());
        if let te::WebPage::Page(p) = &mut input.webpage {
            p.url = "file:///local".into();
        }
        assert_eq!(from_message(&input), Media::default());
    }
}
