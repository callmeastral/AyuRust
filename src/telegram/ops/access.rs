use super::*;
use tf::messages as api;
const PAGE: i32 = 40;

fn to_link(v: tt::ChatInviteExported) -> AccessLink {
    AccessLink {
        link: v.link,
        title: v.title.unwrap_or_default(),
        created: v.date,
        until: v.expire_date,
        used: v.usage.unwrap_or_default(),
        pending: v.requested.unwrap_or_default(),
        approval: v.request_needed,
        limit: v.usage_limit,
        main: v.permanent,
        paid: v.subscription_pricing.is_some(),
        revoked: v.revoked,
    }
}
fn validate_revocation(
    target: &AccessLink,
    current: &tt::ChatInviteExported,
    me: ChatId,
) -> Result<()> {
    ensure!(me == current.admin_id, "Можно отозвать только свои ссылки");
    ensure!(!current.revoked && !target.revoked, "Ссылка уже отозвана");
    ensure!(
        current.subscription_pricing.is_none() && !target.paid,
        "Платные ссылки доступны только для просмотра"
    );
    ensure!(
        target.link == current.link
            && target.created == current.date
            && target.main == current.permanent
            && target.approval == current.request_needed
            && target.until == current.expire_date
            && target.limit == current.usage_limit
            && target.title == current.title.as_deref().unwrap_or_default(),
        "Ссылка изменилась. Обновите список и проверьте её параметры"
    );
    Ok(())
}
impl Service {
    pub(super) async fn access(&self, chat: ChatId, op: AccessOp) -> Result<Reply> {
        let p = self.peer(chat).await?;
        ensure!(p.id.kind() != PeerKind::User, "Выберите группу или канал");
        let me = convert::id(self.me.id);
        match op {
            AccessOp::Applicants {
                pending,
                link,
                query,
                offset,
            } => {
                let q = query.trim();
                ensure!(
                    q.is_empty() || pending && link.is_none(),
                    "Поиск доступен в общем списке заявок"
                );
                ensure!(pending || link.is_some(), "Выберите ссылку");
                let (offset_user, offset_date) = if let Some(cursor) = offset {
                    (self.peer(cursor.user).await?.into(), cursor.date)
                } else {
                    (te::InputUser::Empty, 0)
                };
                let te::messages::ChatInviteImporters::Importers(page) = self
                    .client
                    .invoke(&api::GetChatInviteImporters {
                        peer: p.into(),
                        requested: pending,
                        link,
                        q: (!q.is_empty()).then(|| q.into()),
                        subscription_expired: false,
                        offset_user,
                        offset_date,
                        limit: PAGE,
                    })
                    .await?;
                let peers = self.peers_from(page.users, vec![]).await?;
                let len = page.importers.len();
                let mut next = None;
                let mut items = Vec::with_capacity(len);
                for te::ChatInviteImporter::Importer(v) in page.importers {
                    next = Some(PersonOffset {
                        user: v.user_id,
                        date: v.date,
                    });
                    if v.requested != pending || v.user_id <= 0 {
                        continue;
                    }
                    let user = peers.get(&v.user_id).cloned().unwrap_or_else(|| Chat {
                        id: v.user_id,
                        title: format!("ID {}", v.user_id),
                        ..Default::default()
                    });
                    let approved_by = v
                        .approved_by
                        .and_then(|id| peers.get(&id))
                        .map(|c| c.title.clone());
                    items.push(Applicant {
                        user,
                        date: v.date,
                        about: v.about.unwrap_or_default(),
                        requested: v.requested,
                        approved_by,
                    });
                }
                if next == offset || len < PAGE as usize || page.count <= len as i32 {
                    next = None;
                }
                Ok(Reply::Access(AccessPage::People {
                    items,
                    count: page.count.max(0),
                    next,
                }))
            }
            AccessOp::Links { revoked, offset } => {
                let te::messages::ExportedChatInvites::Invites(page) = self
                    .client
                    .invoke(&api::GetExportedChatInvites {
                        peer: p.into(),
                        revoked,
                        admin_id: te::InputUser::UserSelf,
                        offset_date: offset.as_ref().map(|v| v.date),
                        offset_link: offset.as_ref().map(|v| v.link.clone()),
                        limit: PAGE,
                    })
                    .await?;
                let len = page.invites.len();
                let mut items = Vec::with_capacity(len);
                let mut next = None;
                for invite in page.invites {
                    if let te::ExportedChatInvite::ChatInviteExported(v) = invite {
                        next = Some(InviteOffset {
                            link: v.link.clone(),
                            date: v.date,
                        });
                        if v.admin_id == me && v.revoked == revoked {
                            items.push(to_link(v));
                        }
                    }
                }
                if next == offset || len < PAGE as usize || page.count <= len as i32 {
                    next = None;
                }
                Ok(Reply::Access(AccessPage::Links {
                    items,
                    count: page.count.max(0),
                    next,
                }))
            }
            AccessOp::Decide { user, approved } => {
                let who = self.peer(user).await?;
                ensure!(
                    who.id.kind() == PeerKind::User && who.id != self.me.id,
                    "Некорректный автор заявки"
                );
                self.client
                    .invoke(&api::HideChatJoinRequest {
                        peer: p.into(),
                        user_id: who.into(),
                        approved,
                    })
                    .await?;
                Ok(Reply::Done)
            }
            AccessOp::Revoke(target) => {
                let current = self
                    .client
                    .invoke(&api::GetExportedChatInvite {
                        peer: p.into(),
                        link: target.link.clone(),
                    })
                    .await?;
                let te::messages::ExportedChatInvite::Invite(v) = current else {
                    bail!("Ссылка заменена. Обновите список");
                };
                let te::ExportedChatInvite::ChatInviteExported(current) = v.invite else {
                    bail!("Ссылка не найдена");
                };
                validate_revocation(&target, &current, me)?;
                let result = self
                    .client
                    .invoke(&api::EditExportedChatInvite {
                        revoked: true,
                        peer: p.into(),
                        link: target.link.clone(),
                        expire_date: None,
                        usage_limit: None,
                        request_needed: None,
                        title: None,
                    })
                    .await?;
                let old = match result {
                    te::messages::ExportedChatInvite::Invite(v) => v.invite,
                    te::messages::ExportedChatInvite::Replaced(v) => v.invite,
                };
                ensure!(
                    matches!(old,te::ExportedChatInvite::ChatInviteExported(v) if v.link==target.link&&v.revoked),
                    "Telegram не подтвердил отзыв ссылки"
                );
                Ok(Reply::Done)
            }
        }
    }
}

#[test]
fn invite_revocation_requires_the_same_link_and_owner() {
    let mut current = tt::ChatInviteExported {
        link: "https://example.invalid/test".into(),
        title: None,
        admin_id: 7,
        date: 3,
        revoked: false,
        permanent: false,
        request_needed: false,
        start_date: None,
        expire_date: Some(100),
        usage_limit: Some(2),
        usage: None,
        requested: None,
        subscription_expired: None,
        subscription_pricing: None,
    };
    let target = to_link(current.clone());
    assert!(validate_revocation(&target, &current, 7).is_ok());
    assert!(target.active(99) && !target.active(100));
    assert!(validate_revocation(&target, &current, 42).is_err());
    current.usage = Some(1);
    assert!(validate_revocation(&target, &current, 7).is_ok());
    current.permanent = true;
    assert!(validate_revocation(&target, &current, 7).is_err());
    current.permanent = false;
    current.revoked = true;
    assert!(validate_revocation(&target, &current, 7).is_err());
}
