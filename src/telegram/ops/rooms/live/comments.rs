//! One comment channel per accepted join. It is cancelled with the
//! connection, including before a rejoin under the same identity.
//! https://core.telegram.org/api/group-calls#in-call-messages
use super::*;
use crate::voip::room::comments::{Limits, Operation, Outgoing, Setup, Update};

fn message_call(event: &te::Update) -> Option<i64> {
    let call = match event {
        te::Update::GroupCallMessage(v) => &v.call,
        te::Update::DeleteGroupCallMessages(v) => &v.call,
        _ => return None,
    };
    match call {
        te::InputGroupCall::Call(c) if c.id != 0 => Some(c.id),
        _ => None,
    }
}
fn apply(ctl: &Control, id: i64, raw: &te::Update) -> bool {
    if ctl.stopped() || message_call(raw) != Some(id) {
        return false;
    }
    match raw {
        te::Update::GroupCallMessage(v) => {
            let te::GroupCallMessage::Message(m) = &v.message;
            let Some(author) = participant_id(&m.from_id) else {
                return false;
            };
            let te::TextWithEntities::Entities(body) = &m.message;
            if m.paid_message_stars.unwrap_or(0) != 0
                || body.text.len() > 4096
                || body.entities.len() > 64
                || body
                    .entities
                    .iter()
                    .any(|e| matches!(e, te::MessageEntity::Spoiler(_)))
            {
                return false;
            }
            let custom = matches!(&body.entities[..],[te::MessageEntity::CustomEmoji(e)] if e.offset==0 &&e.document_id>0&&e.length==body.text.encode_utf16().count() as i32);
            ctl.panel().receive(Update {
                id: m.id,
                author,
                admin: m.from_admin,
                date: m.date,
                text: &body.text,
                custom,
            })
        }
        te::Update::DeleteGroupCallMessages(v) => {
            ctl.panel().erase(&v.messages);
            true
        }
        _ => false,
    }
}
impl GroupAudio {
    pub(in crate::telegram) fn comment(&self, raw: &te::Update) -> bool {
        let Some(id) = message_call(raw) else {
            return false;
        };
        let guard = self.active.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .as_ref()
            .is_some_and(|o| o.id == id && apply(&o.ctl, id, raw))
    }
}

fn send(call: te::InputGroupCall, body: &str, token: u64) -> tf::phone::SendGroupCallMessage {
    tf::phone::SendGroupCallMessage {
        call,
        random_id: token as i64,
        message: tt::TextWithEntities {
            text: body.to_owned(),
            entities: Vec::new(),
        }
        .into(),
        // Telegram uses the joined identity. Never approve a Stars charge.
        send_as: None,
        allow_paid_stars: None,
    }
}
fn delete(call: te::InputGroupCall, id: i32) -> tf::phone::DeleteGroupCallMessages {
    tf::phone::DeleteGroupCallMessages {
        call,
        report_spam: false,
        messages: vec![id],
    }
}
type Options = (Limits, Vec<String>);
impl Driver {
    pub(super) async fn comment_options(&self) -> Options {
        let budget = Duration::from_millis(1400);
        let (policy, choices) = tokio::join!(
            timeout(budget, self.service.policy()),
            timeout(budget, self.service.catalog())
        );
        let limits = policy.map(|p| p.comments).unwrap_or_default();
        let emoji = match choices {
            Ok(Ok(items)) => items
                .iter()
                .filter(|v| !v.premium || self.service.premium)
                .filter_map(|v| match &v.key {
                    ReactionKey::Emoji(s) => Some(s.clone()),
                    _ => None,
                })
                .take(256)
                .collect(),
            _ => ["👍", "❤", "🔥", "👏", "😁", "🎉"]
                .into_iter()
                .map(String::from)
                .collect(),
        };
        (limits, emoji)
    }
    pub(super) async fn connected_with_comments(
        &mut self,
        d: &Details,
        answer: te::Updates,
        peer: RoomOffer,
        (limits, reactions): Options,
    ) -> Result<bool> {
        let ctl = self.ctl().clone();
        let id = self.req.id;
        let (tx, rx) = mpsc::channel(1);
        ctl.panel().attach(
            Setup {
                actor: self.req.actor,
                moderator: d.moderator,
                permissions: d.comments,
                limits,
                reactions,
                clock: stream::date(&answer)
                    .unwrap_or_else(|| chrono::Utc::now().timestamp() as i32),
            },
            Some(tx),
        );
        for raw in updates(&answer) {
            if let Some(e) = pulse(raw)
                && e.id == id
                && let RoomChange::Info(ref info) = e.change
            {
                ctl.panel().observe(info.access());
            }
            apply(&ctl, id, raw);
        }
        let client = self.service.client.clone();
        let ui = self.ui.clone();
        let result = tokio::select! {
            result=self.establish(d,answer,peer)=>result,
            _=async{tokio::join!(serve(&client,&ctl,&ui,id,&d.call,rx),ctl.panel().expire());}=>Ok(false),
        };
        ctl.panel().clear();
        result
    }
}

async fn serve(
    client: &Client,
    ctl: &Control,
    ui: &Mailbox,
    id: i64,
    call: &te::InputGroupCall,
    mut rx: mpsc::Receiver<Outgoing>,
) {
    while let Some(item) = rx.recv().await {
        if ctl.stopped() {
            break;
        }
        if ctl.phase() != Phase::Live || !ctl.panel().pending(&item) {
            ctl.panel().finish(&item, false);
            ui.ctx.request_repaint();
            continue;
        }
        let result = timeout(Duration::from_secs(9), async {
            match &item.action {
                Operation::Send(s) => client.invoke(&send(call.clone(), s, item.token)).await,
                Operation::Delete(n) => client.invoke(&delete(call.clone(), *n)).await,
            }
        })
        .await;
        if ctl.stopped() {
            break;
        }
        let ok = if let Ok(Ok(reply)) = result {
            for raw in updates(&reply) {
                apply(ctl, id, raw);
            }
            true
        } else {
            ctl.notice(match item.action {
                Operation::Send(_) => "Отправка в эфир не подтверждена",
                Operation::Delete(_) => "Удаление не подтверждено",
            });
            false
        };
        ctl.panel().finish(&item, ok);
        ui.ctx.request_repaint();
    }
}
#[cfg(test)]
mod tests;
