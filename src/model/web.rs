//! A Telegram preview always shows the parsed destination host. The site
//! name and display_url returned in page metadata are not the destination.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum WebSize {
    #[default]
    Auto,
    Small,
    Large,
}
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct WebCard {
    pub id: i64,
    pub url: String,
    pub host: String,
    pub description: String,
    pub photo: Option<i64>,
    pub above: bool,
    pub size: WebSize,
    pub pending: bool,
    pub large_default: bool,
    pub can_resize: bool,
}

impl WebCard {
    pub fn large(&self) -> bool {
        self.photo.is_some()
            && match self.size {
                WebSize::Small => false,
                WebSize::Large => true,
                WebSize::Auto => self.large_default,
            }
    }
    pub fn set_address(&mut self, s: &str) -> bool {
        let Some(address) = web_url(s) else {
            return false;
        };
        self.host = address[url::Position::BeforeHost..url::Position::AfterPort].into();
        self.url = address.into();
        true
    }
}

pub fn web_url(s: &str) -> Option<url::Url> {
    if s.len() > 8192 || s.chars().any(char::is_control) {
        return None;
    }
    let v = url::Url::parse(s).ok()?;
    (matches!(v.scheme(), "http" | "https")
        && v.host().is_some()
        && v.username().is_empty()
        && v.password().is_none())
    .then_some(v)
}

use super::{ChatId, Draft, EntityType, Message, MessageMedia};

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PreviewChoice {
    pub url: String,
    pub size: WebSize,
    pub above: bool,
}
impl Draft {
    /// Recognize literal HTTP(S) addresses and formatted hyperlinks. Always
    /// keep their order in the draft and never choose a hidden code span.
    pub fn web_links(&self) -> Vec<String> {
        if !self.files.is_empty() || self.caption_target.is_some() || self.text.len() > 65_536 {
            return Vec::new();
        }
        let hidden = |start: usize, end: usize| {
            self.entities.iter().any(|e| {
                matches!(
                    e.kind,
                    EntityType::Spoiler | EntityType::Pre(_) | EntityType::Code
                ) && e.overlaps(&(start..end))
            })
        };
        let mut found = Vec::new();
        for e in self.entities.iter().take(512) {
            if let EntityType::Link(s) | EntityType::AutoLink(s) = &e.kind
                && e.start < e.end
                && self.text.get(e.start..e.end).is_some()
                && !hidden(e.start, e.end)
                && let Some(u) = web_url(s)
            {
                found.push((e.start, u.to_string()));
            }
        }
        let lower = self.text.to_ascii_lowercase();
        let mut end = 0;
        for (i, _) in lower.match_indices("http") {
            if i < end || !lower[i..].starts_with("https://") && !lower[i..].starts_with("http://")
            {
                continue;
            }
            if self.text[..i]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_alphanumeric() || c == '_')
            {
                continue;
            }
            let rest = &self.text[i..];
            end = i + rest
                .find(|c: char| {
                    c.is_whitespace() || matches!(c, '<' | '>' | '"' | '«' | '»' | '“' | '”' | '`')
                })
                .unwrap_or(rest.len());
            let url = trim_link(&self.text[i..end]);
            let span = i..i + url.len();
            if !hidden(span.start, span.end)
                && !self.entities.iter().any(|e| {
                    matches!(e.kind, EntityType::Link(_) | EntityType::AutoLink(_))
                        && e.overlaps(&span)
                })
                && let Some(u) = web_url(url)
            {
                found.push((i, u.to_string()));
            }
        }
        found.sort_by_key(|v| v.0);
        let mut result = Vec::new();
        for (_, url) in found {
            if !result.contains(&url) {
                result.push(url);
            }
            if result.len() == 24 {
                break;
            }
        }
        result
    }

    pub fn chosen_preview(&self) -> Option<&PreviewChoice> {
        self.web_choice.as_deref().filter(|v| {
            !self.no_preview && self.files.is_empty() && self.web_links().contains(&v.url)
        })
    }

    pub fn check_preview(&mut self) {
        if self.web_choice.is_some() && self.chosen_preview().is_none() {
            self.web_choice = None;
        }
    }
}

fn trim_link(mut s: &str) -> &str {
    let mut parentheses = s
        .matches(')')
        .count()
        .saturating_sub(s.matches('(').count());
    let mut brackets = s
        .matches(']')
        .count()
        .saturating_sub(s.matches('[').count());
    loop {
        s = s.trim_end_matches(['.', ',', ';', ':', '!', '?', '…', '*', '’', '\'']);
        if s.ends_with(')') && parentheses > 0 {
            s = &s[..s.len() - 1];
            parentheses -= 1;
        } else if s.ends_with(']') && brackets > 0 {
            s = &s[..s.len() - 1];
            brackets -= 1;
        } else {
            break;
        }
    }
    s
}

#[derive(Clone, Debug)]
pub struct WebRefresh {
    pub channel: Option<ChatId>,
    pub id: i64,
    pub media: MessageMedia,
}

impl WebRefresh {
    pub fn includes(&self, chat: ChatId) -> bool {
        self.channel
            .map_or(chat > -1_000_000_000_000, |c| c == chat)
    }
    pub fn apply(&self, m: &mut Message) -> bool {
        let Some(old) = m.media.web.as_ref().filter(|v| v.id == self.id) else {
            return false;
        };
        if !self.includes(m.chat) || m.media.expiring {
            return false;
        }
        let mut new = self.media.clone();
        if let Some(page) = new.web.as_ref() {
            if page.id != old.id || !old.pending && page.pending {
                return false;
            }
            if (old.above, old.size) != (page.above, page.size)
                && let Some(card) = new.web.as_mut()
            {
                card.above = old.above;
                card.size = old.size;
            }
        }
        if m.media == new {
            return false;
        }
        // A server withdrawal removes the whole card. It must not restore a
        // deleted or edited message, change message text, or change its date.
        m.media = new;
        true
    }
}

impl Message {
    pub fn web_id(&self) -> Option<i64> {
        self.media
            .web
            .as_deref()
            .map(|p| p.id)
            .filter(|id| *id != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn card_uses_an_actual_host_including_non_default_port() {
        let mut page = WebCard::default();
        assert!(page.set_address("https://EXAMPLE.org:8443/a?next=https://second.invalid"));
        assert_eq!(page.host, "example.org:8443");
        assert_eq!(
            page.url,
            "https://example.org:8443/a?next=https://second.invalid"
        );
        assert!(page.set_address("https://пример.рф/docs"));
        assert!(page.host.starts_with("xn--"));
        for invalid in [
            "file:///x",
            "https://example.org@second.invalid",
            "javascript:void(0)",
            "https://ex\nample.org",
            "tg://resolve?domain=example",
        ] {
            assert!(web_url(invalid).is_none());
        }
    }
}

#[cfg(test)]
mod draft_tests {
    use super::*;
    use crate::model::Entity;

    #[test]
    fn ignores_hidden_links_and_keeps_balanced_parentheses_and_order() {
        let mut d=Draft{
            text:"Схема · HTTPS://EXAMPLE.org/a_(b). (https://a.example/). https://example.org/a_(b) https://hidden.invalid https://code.invalid".into(),
            ..Default::default()
        };
        let pos = d.text.find("https://hidden").unwrap();
        let code = d.text.find("https://code").unwrap();
        d.entities = vec![
            Entity {
                start: 0,
                end: "Схема".len(),
                kind: EntityType::Link("https://example.org/map".into()),
            },
            Entity {
                start: pos,
                end: code,
                kind: EntityType::Spoiler,
            },
            Entity {
                start: code,
                end: d.text.len(),
                kind: EntityType::Code,
            },
        ];
        assert_eq!(
            d.web_links(),
            [
                "https://example.org/map",
                "https://example.org/a_(b)",
                "https://a.example/"
            ]
        );
    }

    #[test]
    fn preview_change_requires_new_ids_and_survives_unconfirmed_text_recovery() {
        let mut d = Draft {
            text: "Адрес https://example.org/".into(),
            web_choice: Some(Box::new(PreviewChoice {
                url: "https://example.org/".into(),
                size: WebSize::Small,
                above: false,
            })),
            ..Default::default()
        };
        d.prepare_delivery(101, false, true);
        let first = d.delivery.clone().unwrap();
        let bytes = serde_json::to_vec(&first).unwrap();
        let saved: std::sync::Arc<crate::model::Delivery> = serde_json::from_slice(&bytes).unwrap();
        let mut other = saved.restore().unwrap();
        assert_eq!(other.web_choice, d.web_choice);
        other.prepare_delivery(101, false, true);
        assert_eq!(first.ids, other.delivery.as_ref().unwrap().ids);
        other.web_choice.as_mut().unwrap().above = true;
        other.prepare_delivery(101, false, true);
        assert_ne!(first.ids, other.delivery.as_ref().unwrap().ids);
        other.text.push_str("different");
        other.check_preview();
        assert!(other.web_choice.is_none());
    }
}
