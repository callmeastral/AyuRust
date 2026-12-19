//! Server-selected sponsored messages for bots and public channels.
use super::*;
use eframe::egui::ColorImage;
use grammers_client::media::{Media as Attachment, Photo, PhotoSize};
use tokio::time::timeout;

impl Service {
    pub(super) async fn sponsored(&self, chat: ChatId) -> Result<Reply> {
        let data = self
            .client
            .invoke(&tf::messages::GetSponsoredMessages {
                peer: self.peer(chat).await?.into(),
                msg_id: None,
            })
            .await?;
        let mut cards = Vec::new();
        if let te::messages::SponsoredMessages::Messages(data) = data {
            for te::SponsoredMessage::Message(s) in data.messages {
                let body = Message {
                    chat,
                    entities: convert::entities(
                        &s.message,
                        s.entities.as_deref().unwrap_or_default(),
                    )
                    .into(),
                    text: s.message,
                    ..Default::default()
                };
                let about = [s.sponsor_info, s.additional_info]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join("\n\n");
                let color = match s.color {
                    Some(te::PeerColor::Color(c)) => c.color,
                    _ => None,
                };
                let (photo, preview) = tokio::join!(
                    self.sponsored_image(
                        s.photo.map(|p| Attachment::Photo(Photo::from_raw(p))),
                        100
                    ),
                    self.sponsored_image(s.media.and_then(Attachment::from_raw), 600),
                );
                cards.push(SponsoredCard {
                    key: s.random_id,
                    recommended: s.recommended,
                    can_report: s.can_report,
                    url: s.url,
                    title: s.title,
                    body,
                    button: s.button_text,
                    about,
                    color,
                    photo,
                    preview,
                });
            }
        }
        Ok(Reply::Sponsored(cards))
    }
    async fn sponsored_image(
        &self,
        attachment: Option<Attachment>,
        edge: u32,
    ) -> Option<ColorImage> {
        let attachment = attachment?;
        let sizes = match &attachment {
            Attachment::Photo(p) => p.thumbs(),
            Attachment::Document(d) => d.thumbs(),
            _ => return None,
        };
        let size = sizes
            .iter()
            .filter(|s| {
                matches!(
                    s,
                    PhotoSize::Size(_) | PhotoSize::Progressive(_) | PhotoSize::Cached(_)
                )
            })
            .filter(|s| s.size() <= 1_500_000)
            .min_by_key(|s| s.size().abs_diff(if edge < 200 { 8_000 } else { 95_000 }))?;
        let data = timeout(Duration::from_secs(5), self.collect(size, 1_500_000))
            .await
            .ok()?
            .ok()?;
        tokio::task::spawn_blocking(move || files::decode(&data, edge))
            .await
            .ok()?
            .ok()
    }
    pub(super) async fn report_sponsored(
        &self,
        random_id: Vec<u8>,
        option: Vec<u8>,
    ) -> Result<Reply> {
        use te::channels::SponsoredMessageReportResult as Report;
        let answer = self
            .client
            .invoke(&tf::messages::ReportSponsoredMessage { random_id, option })
            .await?;
        Ok(Reply::SponsoredReported(match answer {
            Report::ChooseOption(c) => Some(Choices {
                title: c.title,
                options: c
                    .options
                    .into_iter()
                    .map(|te::SponsoredMessageReportOption::Option(o)| (o.text, o.option))
                    .collect(),
            }),
            Report::AdsHidden | Report::Reported => None,
        }))
    }
}
