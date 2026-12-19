use super::*;
use EntityType as E;

pub(super) fn content(d: &Draft, markdown: bool) -> Result<(String, Vec<te::MessageEntity>)> {
    if d.entities.is_empty() {
        if markdown && d.edit.is_none() {
            let (text, entities) = grammers_client::parsers::parse_markdown_message(&d.text);
            ensure!(
                !text.trim().is_empty() || !d.files.is_empty(),
                "После применения Markdown сообщение пустое"
            );
            return Ok((text, entities));
        }
        return Ok((d.text.clone(), Vec::new()));
    }
    let spans = d.visible_entities().map_err(anyhow::Error::msg)?;
    let mut utf16 = vec![0_i32; d.text.len() + 1];
    let mut n = 0;
    for (at, ch) in d.text.char_indices() {
        utf16[at] = n;
        n += ch.len_utf16() as i32;
    }
    utf16[d.text.len()] = n;
    let mut result = Vec::with_capacity(spans.len());
    for span in spans {
        let offset = utf16[span.start];
        let length = utf16[span.end] - offset;
        let value = match span.kind {
            E::Bold => tt::MessageEntityBold { offset, length }.into(),
            E::Italic => tt::MessageEntityItalic { offset, length }.into(),
            E::Strike => tt::MessageEntityStrike { offset, length }.into(),
            E::Underline => tt::MessageEntityUnderline { offset, length }.into(),
            E::Spoiler => tt::MessageEntitySpoiler { offset, length }.into(),
            E::Code => tt::MessageEntityCode { offset, length }.into(),
            E::Pre(language) => tt::MessageEntityPre {
                offset,
                length,
                language,
            }
            .into(),
            E::Quote | E::CollapsedQuote => tt::MessageEntityBlockquote {
                offset,
                length,
                collapsed: span.kind == E::CollapsedQuote,
            }
            .into(),
            E::Link(url) => tt::MessageEntityTextUrl {
                offset,
                length,
                url,
            }
            .into(),
            E::Mention(user_id) => tt::MessageEntityMentionName {
                offset,
                length,
                user_id,
            }
            .into(),
            E::CustomEmoji(document_id) => tt::MessageEntityCustomEmoji {
                offset,
                length,
                document_id,
            }
            .into(),
            E::AutoLink(_) => continue,
        };
        result.push(value);
    }
    Ok((d.text.clone(), result))
}

impl Service {
    pub(super) async fn formatted(
        &self,
        d: &Draft,
        markdown: bool,
    ) -> Result<(String, Vec<te::MessageEntity>)> {
        let (text, mut entities) = content(d, markdown)?;
        let emoji = entities
            .iter()
            .filter(|v| matches!(v, te::MessageEntity::CustomEmoji(_)))
            .count();
        if emoji > 0 {
            ensure!(
                emoji <= self.policy().await.emoji_limit,
                "Слишком много пользовательских эмодзи"
            );
        }
        for e in &mut entities {
            if let te::MessageEntity::MentionName(m) = e {
                ensure!(m.user_id > 0, "Можно упомянуть только пользователя");
                let person = self
                    .peer(m.user_id)
                    .await
                    .context("Участник недоступен. Выберите его заново")?;
                *e = tt::InputMessageEntityMentionName {
                    offset: m.offset,
                    length: m.length,
                    user_id: person.into(),
                }
                .into();
            }
        }
        Ok((text, entities))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn utf16_roundtrip_survives_emoji_edited_links_spoilers_and_languages() {
        let text = "🍏 Пример 🇰🇿 \nfn 🧪".to_owned();
        let mut d = Draft {
            text: text.clone(),
            ..Default::default()
        };
        let a = text.find('П').unwrap();
        let b = text.find(" \n").unwrap();
        d.format_range(a..b + 2, Some(E::Bold)).unwrap();
        d.format_range(
            a..a + "Пример".len(),
            Some(E::Link("https://example.com".into())),
        )
        .unwrap();
        d.format_range(a..b, Some(E::Spoiler)).unwrap();
        d.format_range(b + 2..text.len(), Some(E::Pre("rust".into())))
            .unwrap();
        let (s, entities) = content(&d, true).unwrap();
        assert_eq!(s, text);
        assert!(
            entities
                .iter()
                .any(|v| matches!(v,te::MessageEntity::Bold(v) if v.offset==3&&v.length==11))
        );
        let round = convert::entities(&s, &entities);
        assert_eq!(round, d.visible_entities().unwrap());
    }
    #[test]
    fn text_emoji_entity_keeps_its_exact_utf16_range() {
        let text = "💫 Да😊!".to_owned();
        let start = text.find('😊').unwrap();
        let d = Draft {
            text,
            entities: vec![Entity {
                start,
                end: start + '😊'.len_utf8(),
                kind: E::CustomEmoji(789),
            }],
            ..Default::default()
        };
        let (s, entities) = content(&d, false).unwrap();
        assert!(
            matches!(&entities[0],te::MessageEntity::CustomEmoji(v) if v.document_id==789&&v.offset==5&&v.length==2)
        );
        assert_eq!(convert::entities(&s, &entities), d.entities);
    }
    #[test]
    fn mention_name_utf16_roundtrip_and_edit() {
        let mut d = Draft {
            text: "🌆 Лиза ✋".into(),
            entities: vec![Entity {
                start: 5,
                end: 13,
                kind: E::Mention(123),
            }],
            ..Default::default()
        };
        let (s, entities) = content(&d, false).unwrap();
        assert!(
            matches!(&entities[0],te::MessageEntity::MentionName(m)if m.offset==3&&m.length==4&&m.user_id==123)
        );
        assert_eq!(convert::entities(&s, &entities), d.entities);
        d.edit_text(7..7, "у");
        assert!(d.entities.is_empty());
    }

    #[test]
    fn literal_markdown_survives_an_edit() {
        let d = Draft {
            text: "**дословно**".into(),
            edit: Some(5),
            ..Default::default()
        };
        let (s, entities) = content(&d, true).unwrap();
        assert_eq!(s, d.text);
        assert!(entities.is_empty());
    }
}
