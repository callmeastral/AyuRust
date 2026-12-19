//! Use peer + message ids exclusively. Never send the locally rendered
//! body or draft text to a translation provider.
use super::*;

fn request(
    peer: te::InputPeer,
    ids: Vec<MsgId>,
    lang: String,
) -> Result<tf::messages::TranslateText> {
    ensure!(
        lang.len() == 2 && lang.bytes().all(|b| b.is_ascii_lowercase()),
        "Проверьте язык перевода"
    );
    ensure!(
        (1..=16).contains(&ids.len())
            && ids
                .iter()
                .enumerate()
                .all(|(i, id)| *id > 0 && !ids[..i].contains(id)),
        "Неверный список сообщений для перевода"
    );
    Ok(tf::messages::TranslateText {
        peer: Some(peer),
        id: Some(ids),
        text: None,
        to_lang: lang,
        tone: None,
    })
}

fn unpack(data: Vec<te::TextWithEntities>, n: usize) -> Result<Reply> {
    ensure!(data.len() == n, "Telegram вернул неполный перевод");
    let mut out = Vec::with_capacity(n);
    for te::TextWithEntities::Entities(v) in data {
        ensure!(
            v.text.len() <= 64 * 1024 && v.entities.len() <= 512,
            "Слишком длинный перевод"
        );
        ensure!(n > 1 || !v.text.trim().is_empty(), "Перевод недоступен");
        let entities = convert::entities(&v.text, &v.entities);
        out.push(Translation {
            text: v.text,
            entities,
        });
    }
    Ok(Reply::Translated(out))
}

impl Service {
    // A channel can provide automatic translation to subscribers without
    // Premium. Check the flag on the matching peer, never trust a UI flag.
    async fn translation_for_channel(&self, peer: PeerRef) -> Result<bool> {
        if peer.id.kind() != PeerKind::Channel {
            return Ok(false);
        }
        let chat = convert::id(peer.id);
        if self.translation_grants.lock().is_ok_and(|cache| {
            cache
                .get(&chat)
                .is_some_and(|t| t.elapsed() < Duration::from_secs(120))
        }) {
            return Ok(true);
        }
        let response = self
            .client
            .invoke(&tf::channels::GetChannels {
                id: vec![peer.into()],
            })
            .await?;
        let items = match response {
            te::messages::Chats::Chats(v) => v.chats,
            te::messages::Chats::Slice(v) => v.chats,
        };
        let allowed=items.iter().any(|row|matches!(row,te::Chat::Channel(c) if Some(c.id)==peer.id.bare_id()&&c.autotranslation&&!c.noforwards&&!c.left));
        if let Ok(mut cache) = self.translation_grants.lock() {
            cache.retain(|_, t| t.elapsed() < Duration::from_secs(120));
            if allowed && cache.len() < 64 {
                cache.insert(chat, std::time::Instant::now());
            }
        }
        Ok(allowed)
    }
    pub(super) async fn set_translation_hints(
        &self,
        chat: ChatId,
        disabled: bool,
    ) -> Result<Reply> {
        let peer = self.peer(chat).await?;
        ensure!(
            self.premium,
            "Для подсказок перевода чата нужен Telegram Premium"
        );
        ensure!(
            self.client
                .invoke(&tf::messages::TogglePeerTranslations {
                    peer: peer.into(),
                    disabled
                })
                .await?,
            "Telegram не изменил подсказки перевода"
        );
        Ok(Reply::Done)
    }
    pub(super) async fn translate(
        &self,
        chat: ChatId,
        ids: Vec<MsgId>,
        lang: String,
        automatic: bool,
    ) -> Result<Reply> {
        let n = ids.len();
        let peer = self.peer(chat).await?;
        let req = request(peer.into(), ids, lang)?;
        if automatic || n > 1 {
            ensure!(
                self.premium || self.translation_for_channel(peer).await?,
                "Для перевода этого чата требуется Telegram Premium"
            );
        }
        let te::messages::TranslatedText::TranslateResult(result) =
            self.client.invoke(&req).await?;
        unpack(result.result, n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn manual_translation_only_uses_an_existing_remote_message() {
        let build = |items, code: &str| request(te::InputPeer::PeerSelf, items, code.into());
        let r = build(vec![12], "kk").unwrap();
        assert_eq!(r.id, Some(vec![12]));
        assert!(r.text.is_none() && r.tone.is_none() && r.peer.is_some());
        for (ids, tag) in [
            (vec![0], "es"),
            (vec![2, 2], "ru"),
            (vec![], "en"),
            (vec![3], "en-US"),
            (vec![4], "а"),
        ] {
            assert!(build(ids, tag).is_err())
        }
    }
    #[test]
    fn translated_style_uses_utf16_offsets_and_rejects_misaligned_batches() -> Result<()> {
        let v = tt::TextWithEntities {
            text: "🙂 Привет".into(),
            entities: vec![
                tt::MessageEntityBold {
                    offset: 3,
                    length: 6,
                }
                .into(),
            ],
        };
        assert!(unpack(vec![v.clone().into()], 2).is_err());
        let Reply::Translated(words) = unpack(vec![v.into()], 1)? else {
            unreachable!()
        };
        let style = &words[0].entities[0];
        assert_eq!(style.kind, EntityType::Bold);
        assert_eq!(&words[0].text[style.start..style.end], "Привет");
        Ok(())
    }
}
