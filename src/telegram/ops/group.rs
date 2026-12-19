use super::moderation::{denied, grants, restrictions};
use super::*;

fn rights(owner: bool, admin: &Option<te::ChatAdminRights>) -> bool {
    owner || admin.as_ref().is_some_and(|r| grants(r).has(Power::Ban))
}

impl Service {
    async fn group_settings(&self, chat: ChatId, p: PeerRef) -> Result<GroupPolicy> {
        let id = p.id.bare_id().context("Нет ID группы")?;
        let te::messages::ChatFull::Full(group) = match p.id.kind() {
            PeerKind::Chat => {
                self.client
                    .invoke(&tf::messages::GetFullChat { chat_id: id })
                    .await?
            }
            PeerKind::Channel => {
                self.client
                    .invoke(&tf::channels::GetFullChannel { channel: p.into() })
                    .await?
            }
            _ => bail!("Выберите группу"),
        };
        let mut v = GroupPolicy {
            chat,
            ..Default::default()
        };
        for raw in group.chats {
            match raw {
                te::Chat::Channel(c)
                    if p.id.kind() == PeerKind::Channel
                        && c.id == id
                        && c.megagroup
                        && !c.broadcast
                        && !c.left
                        && !c.min
                        && !c.monoforum =>
                {
                    ensure!(
                        rights(c.creator, &c.admin_rights),
                        "Нужно право ограничивать участников"
                    );
                    let te::ChatFull::ChannelFull(ref data) = group.full_chat else {
                        bail!("Обновите данные группы")
                    };
                    v.modern = true;
                    v.forum = c.forum;
                    v.public = c.username.is_some()
                        || c.usernames.is_some_and(|names| {
                            names.iter().any(|te::Username::Username(name)| name.active)
                        });
                    v.defaults = c
                        .default_banned_rights
                        .as_ref()
                        .map(denied)
                        .unwrap_or_default();
                    v.slow = data.slowmode_seconds.unwrap_or_default();
                    return Ok(v);
                }
                te::Chat::Chat(c)
                    if p.id.kind() == PeerKind::Chat
                        && c.id == id
                        && !c.deactivated
                        && !c.left
                        && c.migrated_to.is_none() =>
                {
                    ensure!(
                        rights(c.creator, &c.admin_rights),
                        "Нужно право ограничивать участников"
                    );
                    v.defaults = c
                        .default_banned_rights
                        .as_ref()
                        .map(denied)
                        .unwrap_or_default();
                    return Ok(v);
                }
                _ => {}
            }
        }
        bail!("Настройки этой группы недоступны")
    }

    pub(super) async fn group_policy(&self, op: PolicyOp) -> Result<Reply> {
        let chat = match op {
            PolicyOp::Load(chat) => chat,
            PolicyOp::Apply(s, _) => s.chat,
        };
        let peer = self.peer(chat).await?;
        let initial = self.group_settings(chat, peer).await?;
        let PolicyOp::Apply(expected, change) = op else {
            return Ok(Reply::GroupPolicy(initial));
        };
        ensure!(
            initial == expected,
            "Другой администратор изменил настройки. Обновите их перед сохранением"
        );
        let after = initial.changed(change).map_err(anyhow::Error::msg)?;
        // Each confirmation commits exactly one RPC. Changing the interval
        // can never silently commit pending permission edits or vice versa.
        match change {
            GroupChange::Defaults(d) => {
                self.client
                    .invoke(&tf::messages::EditChatDefaultBannedRights {
                        peer: peer.into(),
                        banned_rights: restrictions(d, 0),
                    })
                    .await?;
            }
            GroupChange::Slow(seconds) => {
                self.client
                    .invoke(&tf::channels::ToggleSlowMode {
                        channel: peer.into(),
                        seconds,
                    })
                    .await?;
            }
        }
        Ok(Reply::GroupPolicy(after))
    }
}
