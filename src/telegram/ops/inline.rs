use super::*;
use grammers_client::media::{Document, Photo, PhotoSize};

fn preview(sizes: Vec<PhotoSize>) -> Option<Arc<PhotoSize>> {
    sizes
        .into_iter()
        .filter(|v| {
            matches!(
                v,
                PhotoSize::Size(_) | PhotoSize::Cached(_) | PhotoSize::Progressive(_)
            )
        })
        .filter(|v| (1..=580_000).contains(&v.size()))
        .min_by_key(|v| v.size().abs_diff(35_000))
        .map(Arc::new)
}
fn thumb(file: Option<te::Document>, photo: Option<te::Photo>) -> Option<Arc<PhotoSize>> {
    if let Some(photo @ te::Photo::Photo(_)) = photo
        && let Some(image) = preview(Photo::from_raw(photo).thumbs())
    {
        return Some(image);
    }
    let Some(file @ te::Document::Document(_)) = file else {
        return None;
    };
    let doc = Document::from_raw_media(tt::MessageMediaDocument {
        nopremium: false,
        spoiler: false,
        video: false,
        round: false,
        voice: false,
        document: Some(file),
        alt_documents: None,
        video_cover: None,
        video_timestamp: None,
        ttl_seconds: None,
    });
    preview(doc.thumbs())
}

fn result(query_id: i64, raw: te::BotInlineResult) -> InlineResult {
    let (result_id, kind, title, description, url, message, mut thumb) = match raw {
        te::BotInlineResult::BotInlineMediaResult(v) => (
            v.id,
            v.r#type,
            v.title,
            v.description,
            None,
            v.send_message,
            thumb(v.document, v.photo),
        ),
        // WebDocument URLs can point to arbitrary hosts. Do not prefetch
        // third-party assets or forward the user's IP address to the bot.
        te::BotInlineResult::Result(v) => (
            v.id,
            v.r#type,
            v.title,
            v.description,
            v.url,
            v.send_message,
            None,
        ),
    };
    use te::BotInlineMessage as M;
    let mut url = url.unwrap_or_default();
    let mut unavailable = None;
    let (mut body, entities, markup) = match message {
        M::MediaAuto(v) => (v.message, v.entities, v.reply_markup),
        M::Text(v) => (v.message, v.entities, v.reply_markup),
        M::MediaWebPage(v) => {
            url = v.url;
            (v.message, v.entities, v.reply_markup)
        }
        M::MediaVenue(v) => (format!("{}\n{}", v.title, v.address), None, v.reply_markup),
        M::MediaContact(v) => (
            format!("{} {}\n{}", v.first_name, v.last_name, v.phone_number),
            None,
            v.reply_markup,
        ),
        M::MediaGeo(_) | M::MediaInvoice(_) | M::RichMessage(_) | M::Widget(_) => {
            unavailable = Some("Для этого формата пока нет полного предпросмотра");
            (String::new(), None, None)
        }
    };
    let mut buttons = Vec::new();
    if let Some(te::ReplyMarkup::ReplyInlineMarkup(m)) = markup {
        for te::KeyboardInlineButtonRow::Row(row) in m.rows {
            for te::KeyboardInlineButton::Button(key) in row.buttons {
                if buttons.len() >= 64 {
                    break;
                }
                buttons.push(key.text);
            }
        }
    }
    let mut title = title.unwrap_or_default();
    let mut description = description.unwrap_or_default();
    let spans = entities.unwrap_or_default();
    if spans
        .iter()
        .any(|v| matches!(v, te::MessageEntity::Spoiler(_)))
    {
        body = "Скрытый текст".into();
        title = "Сообщение со спойлером".into();
        description.clear();
        url.clear();
        thumb = None;
        buttons.clear();
        unavailable = Some("Скрытое содержимое нельзя проверить перед отправкой");
    } else {
        for e in spans {
            if let te::MessageEntity::TextUrl(v) = e
                && !url.contains(&v.url)
            {
                if !url.is_empty() {
                    url.push('\n');
                }
                url.push_str(&v.url);
            }
        }
    }
    if result_id.is_empty() {
        unavailable = Some("У результата нет идентификатора");
    }
    InlineResult {
        query_id,
        result_id,
        kind,
        title,
        description,
        message: body,
        url,
        buttons,
        unavailable,
        thumb,
    }
}

impl Service {
    pub(super) async fn inline_search(&self, q: InlineSearch) -> Result<Reply> {
        ensure!(q.valid(), "Проверьте имя бота и длину запроса");
        let target = self.peer(q.chat).await?;
        let peer = if let Some(id) = q.bot {
            let input = self.peer(id).await?;
            let mut users = self
                .client
                .invoke(&tf::users::GetUsers {
                    id: vec![input.into()],
                })
                .await?;
            Peer::User(grammers_client::peer::User::from_raw(
                &self.client,
                users.pop().context("Бот недоступен")?,
            ))
        } else {
            self.client
                .resolve_username(q.username.trim_start_matches('@'))
                .await?
                .context("Бот не найден")?
        };
        let bot = convert::peer(&peer);
        ensure!(
            bot.kind == Kind::Bot && bot.inline_hint.is_some(),
            "У этого бота нет встроенного поиска"
        );
        ensure!(q.bot.is_none_or(|id| id == bot.id), "Выберите бота ещё раз");
        self.vault
            .cache_peer(grammers_session::types::PeerInfo::from(&peer))
            .await?;
        let input = self.peer(bot.id).await?;
        let te::messages::BotResults::Results(page) = self
            .client
            .invoke(&tf::messages::GetInlineBotResults {
                bot: input.into(),
                peer: target.into(),
                geo_point: None,
                query: q.query,
                offset: q.offset.clone(),
            })
            .await?;
        let next = page
            .next_offset
            .filter(|s| !s.is_empty() && *s != q.offset && s.len() <= 1024);
        let switch_pm = page
            .switch_pm
            .map(|te::InlineBotSwitchPm::Pm(value)| (value.text, value.start_param));
        let rows = page
            .results
            .into_iter()
            .take(100)
            .map(|r| result(page.query_id, r))
            .collect();
        Ok(Reply::Inline(Box::new(InlinePage {
            bot,
            rows,
            next,
            gallery: page.gallery,
            switch_pm,
        })))
    }

    pub(super) async fn inline_thumb(&self, t: Arc<PhotoSize>) -> Result<Reply> {
        let bytes = self.collect(t.as_ref(), 580_000).await?;
        let image = tokio::task::spawn_blocking(move || super::decode(&bytes, 288)).await??;
        Ok(Reply::InlineThumb(image))
    }

    pub(super) async fn inline_send(&self, s: InlineSend) -> Result<Reply> {
        ensure!(
            s.nonce != 0 && !s.result_id.is_empty(),
            "Выберите результат ещё раз"
        );
        let peer = self.peer(s.chat).await?;
        let updates = self
            .client
            .invoke(&tf::messages::SendInlineBotResult {
                silent: s.silent,
                background: false,
                clear_draft: false,
                hide_via: false,
                peer: peer.into(),
                reply_to: super::outbound::reply_to(s.reply),
                random_id: s.nonce,
                query_id: s.query_id,
                id: s.result_id,
                schedule_date: None,
                send_as: None,
                quick_reply_shortcut: None,
                allow_paid_stars: None,
            })
            .await?;
        Ok(self.after_send(s.chat, updates, &[s.nonce], None))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inline_spoiler_hides_metadata_and_external_urls() {
        let payload = tt::BotInlineMessageText {
            no_webpage: false,
            invert_media: false,
            message: "скрыто".into(),
            entities: Some(vec![
                tt::MessageEntitySpoiler {
                    offset: 0,
                    length: 6,
                }
                .into(),
            ]),
            reply_markup: None,
        };
        let raw = tt::BotInlineResult {
            id: "1".into(),
            r#type: "article".into(),
            title: Some("секрет".into()),
            description: Some("секрет".into()),
            url: Some("https://example.org/".into()),
            thumb: None,
            content: None,
            send_message: payload.into(),
        };
        let r = result(5, raw.into());
        assert!(r.unavailable.is_some());
        assert!(r.url.is_empty());
        assert!(!r.title.contains("секрет"));
        assert!(r.description.is_empty() && r.thumb.is_none());
    }
}
