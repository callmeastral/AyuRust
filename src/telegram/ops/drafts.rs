use super::*;
impl Service {
    pub(super) async fn load_draft(&self, id: ChatId) -> Result<CloudText> {
        let peer = tt::InputDialogPeer {
            peer: self.peer(id).await?.into(),
        };
        let te::messages::PeerDialogs::Dialogs(data) = self
            .client
            .invoke(&tf::messages::GetPeerDialogs {
                peers: vec![peer.into()],
            })
            .await?;
        for row in data.dialogs {
            if let te::Dialog::Dialog(d) = row
                && convert::id(d.peer.into()) == id
            {
                return Ok(d.draft.map(convert::cloud_text).unwrap_or_default());
            }
        }
        Ok(CloudText::default())
    }
    pub(super) async fn store_draft(
        &self,
        chat: ChatId,
        expected: CloudText,
        value: CloudText,
    ) -> Result<Reply> {
        ensure!(
            !expected.advanced && !value.advanced && value.text.chars().count() <= 4096,
            "Этот черновик доступен только на устройстве"
        );
        // Read once more right before the write to reduce races between devices.
        // Telegram has no conditional write or caller-supplied revision here.
        let now = self.load_draft(chat).await?;
        if now != expected || now == value {
            return Ok(Reply::CloudText(now));
        }
        let accepted = self
            .client
            .invoke(&tf::messages::SaveDraft {
                peer: self.peer(chat).await?.into(),
                message: value.text.clone(),
                no_webpage: value.no_preview,
                invert_media: false,
                reply_to: None,
                entities: None,
                media: None,
                effect: value.effect.map(EffectId::get),
                suggested_post: None,
                rich_message: None,
            })
            .await?;
        ensure!(accepted, "Telegram не сохранил черновик");
        Ok(Reply::CloudText(value))
    }
}
