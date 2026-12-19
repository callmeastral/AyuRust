use super::*;
use grammers_client::media::{Photo, PhotoSize};

/// A manual preview is valid only while its URL still occurs in the final
/// text or a visible text link. Formatting can change both before sending.
pub(super) fn attachment(
    d: &Draft,
    enabled: bool,
    body: &str,
    entities: &[te::MessageEntity],
) -> Result<Option<(te::InputMedia, bool)>> {
    let Some(choice) = d.web_choice.as_deref() else {
        return Ok(None);
    };
    ensure!(
        enabled && !d.no_preview && d.files.is_empty(),
        "Предпросмотр ссылки отключён"
    );
    let formatted = Draft {
        text: body.to_owned(),
        entities: convert::entities(body, entities),
        ..Default::default()
    };
    ensure!(
        formatted.web_links().contains(&choice.url),
        "Ссылка изменилась. Выберите адрес заново"
    );
    Ok(Some((
        tt::InputMediaWebPage {
            force_small_media: choice.size == WebSize::Small,
            force_large_media: choice.size == WebSize::Large,
            optional: false,
            url: choice.url.clone(),
        }
        .into(),
        choice.above,
    )))
}

impl Service {
    pub(super) async fn preview_url(&self, value: &str, photo: bool) -> Result<Reply> {
        let address = web_url(value).context("Нужна ссылка HTTP или HTTPS")?;
        // The explicit preview request contains only the selected address.
        let te::messages::WebPagePreview::Preview(response) = self
            .client
            .invoke(&tf::messages::GetWebPagePreview {
                message: address.into(),
                entities: None,
            })
            .await?;
        let te::MessageMedia::WebPage(raw) = &response.media else {
            bail!("У этой ссылки нет карточки")
        };
        let page = convert::web::from_message(raw);
        ensure!(page.web.is_some(), "Нет предпросмотра для этого адреса");
        let image = if photo
            && let te::WebPage::Page(p) = &raw.webpage
            && let Some(te::Photo::Photo(raw)) = &p.photo
        {
            self.preview_photo(raw).await.ok()
        } else {
            None
        };
        Ok(Reply::WebPreview(page.into(), image))
    }

    async fn preview_photo(&self, data: &tt::Photo) -> Result<eframe::egui::ColorImage> {
        let photo = Photo::from_raw(data.clone().into());
        let sizes = photo.thumbs();
        let best = sizes
            .iter()
            .filter(|s| {
                matches!(
                    s,
                    PhotoSize::Size(_) | PhotoSize::Progressive(_) | PhotoSize::Cached(_)
                )
            })
            .filter(|s| s.size() <= 2_000_000)
            .min_by_key(|s| s.size().abs_diff(85_000))
            .context("Нет миниатюры")?;
        let buf = self.collect(best, 2_000_000).await?;
        tokio::task::spawn_blocking(move || decode(&buf, 720)).await?
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explicit_preview_must_exist_in_the_formatted_text_and_respect_permissions() {
        let url = "https://example.org/map";
        let mut d = Draft {
            text: format!("[карта]({url})"),
            web_choice: Some(Box::new(PreviewChoice {
                url: url.into(),
                above: true,
                size: WebSize::Large,
            })),
            ..Default::default()
        };
        let (text, entities) = super::super::formatting::content(&d, true).unwrap();
        assert!(matches!(attachment(&d,true,&text,&entities).unwrap(),
            Some((te::InputMedia::WebPage(v),true)) if v.url==url && !v.optional && v.force_large_media && !v.force_small_media));
        assert!(attachment(&d, true, "карта", &[]).is_err());
        assert!(attachment(&d, false, &text, &entities).is_err());
        d.no_preview = true;
        assert!(attachment(&d, true, &text, &entities).is_err());
        d.web_choice = None;
        assert!(attachment(&d, false, &text, &entities).unwrap().is_none());
    }
}
