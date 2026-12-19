use super::{Event, Mailbox, convert, protocol::*};
use crate::{model::*, session::Vault};
use anyhow::{Context, Result, bail, ensure};
use grammers_client::{
    Client,
    message::Message as TgMessage,
    peer::Peer,
    tl::{enums as te, functions as tf, types as tt},
};
use grammers_session::{
    Session,
    types::{PeerId, PeerKind, PeerRef},
};
use std::{sync::Arc, time::Duration};

mod accents;
mod access;
mod activity;
mod attention;
mod calls;
mod chats;
mod files;
mod forum;
mod group;
mod membership;
mod moderation;
mod papers;
mod saving;
mod streaming;
pub(crate) use saving::bench as save_bench;
pub(crate) use streaming::sample as stream_sample;
mod themes;
pub(crate) use papers::blur_image;
mod translation;
mod web;
pub(super) use moderation::denied;
mod effects;
mod emoji_status;
mod policy;
mod polls;
mod reactions;
pub(super) mod rooms;
mod roster;
mod stickers;
mod threads;
pub(crate) use files::{decode, read_picture};
mod outbound;
mod upload;
pub(super) use upload::UploadControl;
mod directory;
mod drafts;
mod folders;
mod formatting;
mod inline;
mod interactive;
mod portraits;
mod privacy;
mod profile;
mod saved;
mod scheduled;
mod search;
mod sponsored;
mod stories;

#[derive(Clone)]
pub(super) struct Service {
    client: Client,
    pub(super) transfer: Option<UploadControl>,
    downloads: Arc<saving::Lanes>,
    pub(super) progress: Option<(Ticket, Mailbox)>,
    vault: Arc<Vault>,
    me: PeerRef,
    premium: bool,
    translation_grants:
        Arc<std::sync::Mutex<std::collections::HashMap<ChatId, std::time::Instant>>>,
    reaction_cache: Arc<reactions::Cache>,
    policy: Arc<tokio::sync::OnceCell<policy::Policy>>,
    paper_cache: Arc<tokio::sync::Mutex<papers::Catalog>>,
    theme_cache: Arc<tokio::sync::Mutex<themes::Catalog>>,
    color_cache: Arc<tokio::sync::Mutex<accents::Catalog>>,
    effects_gate: Arc<tokio::sync::Mutex<()>>,
    gif_search: Arc<tokio::sync::OnceCell<stickers::Provider>>,
    sticker_cache: Arc<std::sync::Mutex<stickers::ShelfCache>>,
    global: Arc<tokio::sync::Mutex<Option<directory::Paged>>>,
}
impl Service {
    pub fn new(client: Client, vault: Arc<Vault>, me: PeerRef, premium: bool) -> Self {
        Self {
            client,
            vault,
            me,
            progress: None,
            transfer: None,
            downloads: Default::default(),
            effects_gate: Default::default(),
            paper_cache: Default::default(),
            theme_cache: Default::default(),
            color_cache: Default::default(),
            gif_search: Default::default(),
            sticker_cache: Default::default(),
            premium,
            translation_grants: Default::default(),
            reaction_cache: Default::default(),
            policy: Default::default(),
            global: Default::default(),
        }
    }

    async fn peer(&self, n: ChatId) -> Result<PeerRef> {
        if convert::id(self.me.id) == n {
            return Ok(self.me);
        }
        let id = PeerId::from_bot_api_dialog_id(n).context("Некорректный ID чата")?;
        self.vault
            .peer_ref(id)
            .await?
            .context("Чат недоступен. Обновите список диалогов")
    }
    async fn window_page(
        &self,
        peer: PeerRef,
        offset: i32,
        newer: bool,
        n: usize,
    ) -> Result<Vec<Message>> {
        let mut iter = self
            .client
            .iter_messages(peer)
            .offset_id(offset)
            .reverse(newer)
            .limit(n);
        let mut out = Vec::with_capacity(n);
        while let Some(m) = iter.next().await? {
            if m.id() > 0
                && (offset == 0
                    || if newer {
                        m.id() > offset
                    } else {
                        m.id() < offset
                    })
            {
                out.push(convert::message(&m));
            }
        }
        if !newer {
            out.reverse();
        }
        Ok(out)
    }
    async fn fetch(&self, peer: PeerRef, ids: &[i32]) -> Result<Vec<Message>> {
        let list = self.client.get_messages_by_id(peer, ids).await?;
        Ok(convert_all(list)
            .into_iter()
            .filter(|m| m.chat == convert::id(peer.id) && ids.contains(&m.id))
            .collect())
    }
    async fn one(&self, chat: ChatId, id: MsgId) -> Result<TgMessage> {
        let p = self.peer(chat).await?;
        self.client
            .get_messages_by_id(p, &[id])
            .await?
            .into_iter()
            .flatten()
            .find(|m| m.id() == id && convert::id(m.peer_id()) == chat)
            .context("Сообщение недоступно")
    }

    pub async fn execute(&self, req: Request, ui: &Mailbox) -> Result<Reply> {
        let c = &self.client;
        match req {
            Request::Activity(q) => self.activity(q).await,
            Request::InlineSearch(q) => self.inline_search(q).await,
            Request::InlineThumb(t) => self.inline_thumb(t).await,
            Request::InlineSend(s) => self.inline_send(s).await,
            Request::Story(op) => self.story(op).await,
            Request::Portraits { chat, offset } => self.portraits(chat, offset).await,
            Request::Portrait(item) => self.portrait(item).await,
            Request::Card {
                chat,
                ids,
                photos,
                reveal,
            } => self.card_content(chat, ids, photos, reveal).await,
            Request::Calls(q) => self.calls(q).await,
            Request::Accents(chat) => self.accents(chat).await,
            Request::ApplyAccent(change) => self.apply_accent(*change).await,
            Request::ChatThemes { chat, browse } => self
                .chat_themes(chat, browse)
                .await
                .map(|v| Reply::ThemePage(Box::new(v))),
            Request::ApplyTheme(change) => self.apply_theme(*change).await,
            Request::Papers(chat) => self.papers(chat).await,
            Request::ApplyPaper(change) => self.apply_paper(*change).await,
            Request::PaperPixels(key, thumb) => self.paper_image(key, thumb).await,
            Request::Stickers(filter) => self.stickers(filter).await,
            Request::Effects(missing) => self.effects_list(missing).await.map(Reply::Effects),
            Request::EffectAnimation(id) => self.effect_animation(id).await,
            Request::StatusChoices(group) => self.status_choices(group).await,
            Request::SetStatusEmoji { before, next } => self.change_status(before, next).await,
            Request::CustomEmoji(ids) => self.custom_emoji(ids).await,
            Request::TopicIcons => self.topic_icons().await,
            Request::AnimatedSticker { source, doc } => self.animated_sticker(source, doc).await,
            Request::PreviewGif(key) => self.preview_gif(key).await,
            Request::SendSticker {
                chat,
                doc,
                reply,
                silent,
                web_nonce,
            } => {
                if let Some(nonce) = web_nonce {
                    self.send_web_gif(chat, doc, reply, silent, nonce).await
                } else {
                    self.send_sticker(chat, doc, reply, silent).await
                }
            }
            Request::FavoriteSticker { source, save } => self.favorite_sticker(source, save).await,
            Request::Packs(op) => self.manage_packs(*op).await,
            Request::GroupSets(op) => self.group_sets(*op).await,
            Request::Room(op) => self.room(*op).await,
            Request::InstallPack(p) => {
                let op = p.toggle();
                self.pack_action(*p, op).await.map(Reply::PackChanged)
            }
            Request::Movie { chat, id } => self.movie(chat, id, None).await,
            Request::PreviewClip { chat, id, doc } => self.movie(chat, id, Some(doc)).await,
            Request::Audio { chat, id, document } => self.audio(chat, id, document).await,
            Request::SendRound {
                chat,
                note,
                reply,
                silent,
                nonce,
            } => self.send_round(chat, note, reply, silent, nonce).await,
            Request::SendVoice {
                chat,
                note,
                reply,
                silent,
            } => self.send_voice(chat, note, reply, silent).await,
            Request::ReadContents { chat, ids } => self.read_contents(chat, ids).await,
            Request::UnreadAlerts { target, before } => self.unread_alerts(target, before).await,
            Request::ClearAlerts(target) => self.clear_alerts(target).await,
            Request::Vote { chat, id, options } => self.vote(chat, id, options).await,
            Request::PollEdit {
                chat,
                id,
                poll,
                change,
            } => self.edit_poll(chat, id, poll, change).await,
            Request::RefreshPoll { chat, id } => self.read_poll(chat, id).await,
            Request::PostPoll {
                chat,
                poll,
                silent,
                reply,
            } => self.post_poll(chat, poll, silent, reply).await,
            Request::UserChat(id) => {
                let p = c.resolve_peer(self.peer(id).await?).await?;
                Ok(Reply::Peer(convert::peer(&p)))
            }
            Request::Callback { chat, id, data } => {
                let te::messages::BotCallbackAnswer::Answer(answer) = c
                    .invoke(&tf::messages::GetBotCallbackAnswer {
                        game: false,
                        peer: self.peer(chat).await?.into(),
                        msg_id: id,
                        data: Some(data),
                        password: None,
                    })
                    .await?;
                Ok(Reply::Callback {
                    text: answer.message.unwrap_or_default(),
                    url: answer.url,
                    alert: answer.alert,
                })
            }
            Request::Privacy(key) => self.privacy(key, None).await,
            Request::SetPrivacy { key, base, next } => {
                self.privacy(key, Some((*base, *next))).await
            }
            Request::Blocked(offset) => self.blocked(offset).await,
            Request::Folders => self.folders().await,
            Request::SetFolder { base, next } => {
                self.set_folder(base.as_deref(), next.as_deref()).await
            }
            Request::Directory {
                query,
                people,
                more,
            } => self.directory(&query, people, more).await,
            Request::Sponsored(chat) => self.sponsored(chat).await,
            Request::SponsoredSeen(random_id) => {
                c.invoke(&tf::messages::ViewSponsoredMessage { random_id })
                    .await?;
                Ok(Reply::Done)
            }
            Request::SponsoredOpen {
                key: random_id,
                media,
                fullscreen,
            } => {
                c.invoke(&tf::messages::ClickSponsoredMessage {
                    random_id,
                    media,
                    fullscreen,
                })
                .await?;
                Ok(Reply::Done)
            }
            Request::SponsoredReport { key, option } => self.report_sponsored(key, option).await,
            Request::NotificationDefaults => {
                use te::InputNotifyPeer::*;
                let get = |peer| async move {
                    let rule = c.invoke(&tf::account::GetNotifySettings { peer }).await?;
                    Ok::<_, anyhow::Error>(convert::notification_rule(rule))
                };
                let (groups, channels, users) = tokio::try_join!(
                    get(InputNotifyChats),
                    get(InputNotifyBroadcasts),
                    get(InputNotifyUsers)
                )?;
                Ok(Reply::NotificationDefaults([groups, channels, users]))
            }
            Request::RefreshPeers(ids) => self.refresh_peers(ids).await,
            Request::Dialogs => {
                let mut dialogs = c.iter_dialogs();
                let mut pin_slot = 0;
                let mut page = Vec::with_capacity(96);
                while let Some(d) = dialogs.next().await? {
                    let mut row = convert::dialog(&d);
                    if row.pinned {
                        pin_slot += 1;
                        row.pin_slot = pin_slot;
                    }
                    if row.id == 0 {
                        continue;
                    }
                    page.push(row);
                    if page.len() == 96 {
                        ui.emit(Event::Dialogs(std::mem::replace(
                            &mut page,
                            Vec::with_capacity(96),
                        )));
                    }
                }
                Ok(Reply::Dialogs(page))
            }
            Request::Locate(chat, origin) => self.locate(chat, origin).await,
            Request::DeliveryDetails(chat, ids) => {
                let peer = self.peer(chat).await?;
                Ok(Reply::Messages(self.fetch(peer, &ids).await?))
            }
            Request::History { chat, before } => {
                let messages = self
                    .window_page(self.peer(chat).await?, before, false, 80)
                    .await?;
                Ok(Reply::History {
                    end: messages.len() < 80,
                    messages,
                })
            }
            Request::CatchUp { chat, after } => {
                let messages = self
                    .window_page(self.peer(chat).await?, after, true, 80)
                    .await?;
                Ok(Reply::History {
                    end: messages.len() < 80,
                    messages,
                })
            }
            Request::InWindow {
                chat,
                offset,
                newer,
                ..
            } => {
                let messages = self
                    .window_page(self.peer(chat).await?, offset, newer, 64)
                    .await?;
                Ok(Reply::History {
                    end: messages.len() < 64,
                    messages,
                })
            }
            Request::SavedTags(peer) => self.saved_tags(peer).await,
            Request::RenameTag { key, title } => self.rename_tag(key, title).await,
            Request::SavedDialogs(offset) => self.saved_dialogs(offset).await,
            Request::SavedPin(id, on) => self.saved_pin(id, on).await,
            Request::Find(spec) => self.search(spec).await,
            Request::Resolve(name) | Request::OpenPost { username: name, .. } => {
                let name = name
                    .trim()
                    .trim_start_matches("https://t.me/")
                    .trim_start_matches('@');
                ensure!(
                    !name.is_empty() && name.len() <= 64,
                    "Проверьте имя пользователя"
                );
                let p = c
                    .resolve_username(name)
                    .await?
                    .context("Пользователь или канал не найден")?;
                Ok(Reply::Peer(convert::peer(&p)))
            }
            Request::Send {
                chat,
                draft,
                markdown,
                preview,
            } => self.send(chat, draft, markdown, preview).await,
            Request::Delete { chat, ids } => {
                ensure!(
                    !ids.is_empty() && ids.len() <= 100,
                    "Неверное число сообщений"
                );
                c.delete_messages(self.peer(chat).await?, &ids).await?;
                Ok(Reply::Done)
            }
            Request::CrossReply(answer) => self.cross_reply(*answer).await,
            Request::Forward {
                chat,
                ids,
                to,
                options,
            } => self.forward(chat, ids, to, options).await,
            Request::ReactionChoices(group) => self.reaction_choices(group).await,
            Request::ReactionMenu(chat) => Ok(Reply::ReactionMenu(self.reaction_menu(chat).await?)),
            Request::ReactionCheck { chat, ids } => {
                Ok(Reply::ReactionList(self.reaction_counts(chat, ids).await?))
            }
            Request::Reaction { chat, id, change } => self.react(chat, id, change).await,
            Request::Pin { chat, id, pin } => {
                let p = self.peer(chat).await?;
                if pin {
                    c.pin_message(p, id).await?;
                } else {
                    c.unpin_message(p, id).await?;
                }
                Ok(Reply::Done)
            }
            Request::Read { chat, through } => {
                let p = self.peer(chat).await?;
                ensure!(through > 0, "Некорректная граница прочтения");
                if p.id.kind() == PeerKind::Channel {
                    c.invoke(&tf::channels::ReadHistory {
                        channel: p.into(),
                        max_id: through,
                    })
                    .await?;
                } else {
                    c.invoke(&tf::messages::ReadHistory {
                        peer: p.into(),
                        max_id: through,
                    })
                    .await?;
                }
                Ok(Reply::Done)
            }
            Request::Typing { chat, top, cancel } => {
                let action = if cancel {
                    te::SendMessageAction::SendMessageCancelAction
                } else {
                    te::SendMessageAction::SendMessageTypingAction
                };
                c.invoke(&tf::messages::SetTyping {
                    peer: self.peer(chat).await?.into(),
                    top_msg_id: top,
                    action,
                })
                .await?;
                Ok(Reply::Done)
            }
            Request::Dialog(chat, a) => self.dialog_action(chat, a).await,
            Request::Image(key) => self.image(key).await,
            Request::WebPreview { url, photo } => self.preview_url(&url, photo).await,
            Request::Save(task) => self.save(task).await,
            Request::Around { chat, id } => {
                let peer = self.peer(chat).await?;
                let ids = [id];
                let (mut messages, center, later) = tokio::try_join!(
                    self.window_page(peer, id, false, 36),
                    self.fetch(peer, &ids),
                    self.window_page(peer, id, true, 36),
                )?;
                let (older_end, newer_end) = (messages.len() < 36, later.len() < 36);
                messages.extend(center.into_iter().filter(|m| m.chat == chat && m.id == id));
                messages.extend(later);
                Ok(Reply::Around {
                    messages,
                    older_end,
                    newer_end,
                })
            }
            Request::Pinned(chat) => {
                let m = c.get_pinned_message(self.peer(chat).await?).await?;
                Ok(Reply::Messages(m.iter().map(convert::message).collect()))
            }
            Request::Profile(chat) => self.profile(chat).await,
            Request::Translate {
                chat,
                ids,
                lang,
                automatic,
            } => self.translate(chat, ids, lang, automatic).await,
            Request::TranslationHints { chat, disabled } => {
                self.set_translation_hints(chat, disabled).await
            }
            Request::Discussion { origin, post } => self.discussion(origin, post).await,
            Request::ThreadWindow {
                chat,
                top,
                id,
                newer,
            } => self.thread_window(chat, top, id, newer).await,
            Request::ThreadPage { chat, top, before } => self.thread_page(chat, top, before).await,
            Request::ForumLink { chat, id, top } => {
                let p = self.peer(chat).await?;
                let top = if let Some(top) = top {
                    top
                } else if id == 1 {
                    1
                } else {
                    let messages = self.fetch(p, &[id]).await?;
                    let m = messages
                        .iter()
                        .find(|m| m.chat == chat && m.id == id)
                        .context("Сообщение в группе недоступно")?;
                    m.forum_topic()
                };
                Ok(Reply::TopicInfo(self.current_topic(p, top).await?))
            }
            Request::TopicSummaries(chat, ids) => self.topic_summaries(chat, ids).await,
            Request::TopicInfo(chat, id) => Ok(Reply::TopicInfo(
                self.current_topic(self.peer(chat).await?, id).await?,
            )),
            Request::SetTopicMute { chat, top, until } => {
                self.set_topic_mute(chat, top, until).await
            }
            Request::ChangeTopic(change) => self.change_topic(change).await,
            Request::Forum {
                chat,
                offset,
                query,
            } => self.forum(chat, offset, query).await,
            Request::ReadThread { chat, top, through } => {
                c.invoke(&tf::messages::ReadDiscussion {
                    peer: self.peer(chat).await?.into(),
                    msg_id: top,
                    read_max_id: through,
                })
                .await?;
                Ok(Reply::Done)
            }
            Request::Views { chat, ids } => self.views(chat, ids).await,
            Request::LookupPhone(phone) => self.lookup_phone(phone).await,
            Request::SetContact { chat, name } => self.set_contact(chat, name).await,
            Request::CreateRoom {
                channel,
                title,
                about,
            } => self.create_room(channel, title, about).await,
            Request::CheckInvite(hash) => self.check_invite(hash).await,
            Request::AcceptInvite(hash) => self.accept_invite(hash).await,
            Request::InviteMember { chat, user } => self.invite_member(chat, user).await,
            Request::MakeLink {
                chat,
                approval,
                hours,
                title,
                limit,
            } => self.make_link(chat, approval, hours, title, limit).await,
            Request::Access(chat, op) => self.access(chat, op).await,
            Request::Contacts => self.contacts().await,
            Request::Mentions { chat, top, query } => self.mentions(chat, top, query).await,
            Request::Roster(q) => self.member_page(q).await,
            Request::Moderation(op) => self.moderation(op).await,
            Request::ReactionRules(chat) => self.edit_reactions(chat, None).await,
            Request::SetReactionRules(save) => self.edit_reactions(save.chat, Some(*save)).await,
            Request::Policy(op) => self.group_policy(op).await,
            Request::Members(chat) => {
                let mut iter = c.iter_participants(self.peer(chat).await?);
                let mut list = Vec::new();
                while list.len() < 200
                    && let Some(p) = iter.next().await?
                {
                    list.push(convert::peer(&Peer::User(p.user)));
                }
                Ok(Reply::People(list))
            }
            Request::Reschedule(change) => self.move_scheduled(*change).await,
            Request::Scheduled(chat) => {
                let p = self.peer(chat).await?;
                let result = c
                    .invoke(&tf::messages::GetScheduledHistory {
                        peer: p.into(),
                        hash: 0,
                    })
                    .await?;
                Ok(Reply::Scheduled(scheduled::rows(chat, result)))
            }
            Request::DeleteScheduled(chat, ids) => {
                c.invoke(&tf::messages::DeleteScheduledMessages {
                    peer: self.peer(chat).await?.into(),
                    id: ids,
                })
                .await?;
                Ok(Reply::Done)
            }
            Request::SendScheduled(chat, ids) => {
                c.invoke(&tf::messages::SendScheduledMessages {
                    peer: self.peer(chat).await?.into(),
                    id: ids,
                })
                .await?;
                Ok(Reply::Done)
            }
            Request::FetchDraft(chat) => self.load_draft(chat).await.map(Reply::CloudText),
            Request::SyncDraft {
                chat,
                expected,
                value,
            } => self.store_draft(chat, expected, value).await,
            Request::Identity => self.identity().await.map(Reply::Identity),
            Request::UpdateProfile { base, next } => self.edit_identity(*base, *next).await,
            Request::Username { old, next } => self.username(old, next).await,
            Request::SetPhoto { chat, source, crop } => self.set_photo(chat, source, crop).await,
            Request::ChangeChat { chat, change } => self.change_chat(chat, change).await,
            Request::Status(online) => {
                c.invoke(&tf::account::UpdateStatus { offline: !online })
                    .await?;
                Ok(Reply::Done)
            }
        }
    }

    async fn send(&self, chat: ChatId, d: Draft, markdown: bool, preview: bool) -> Result<Reply> {
        d.validate(chrono::Utc::now().timestamp())
            .map_err(anyhow::Error::msg)?;
        let c = &self.client;
        let p = self.peer(chat).await?;
        if d.effect.is_some() || d.scheduled == Some(WHEN_ONLINE) {
            ensure!(
                p.id.kind() == PeerKind::User && p.id != self.me.id,
                "Выберите личный чат"
            );
        }
        if let Some(effect) = d.effect {
            self.check_effect(effect).await?;
        }
        let Some(id) = d.edit else {
            return self.send_explicit(chat, p, d, markdown, preview).await;
        };
        let (body, entities) = self.formatted(&d, markdown).await?;
        let page = web::attachment(&d, preview, &body, &entities)?;
        let (media, above) = if let Some(target) = &d.caption_target {
            let existing = convert::message(&self.one(chat, id).await?);
            ensure!(
                target.chat == chat && target.matches(&existing),
                "Сообщение изменилось. Проверьте подпись ещё раз"
            );
            (None, d.caption_first())
        } else if let Some((media, above)) = page {
            let existing = self.one(chat, id).await?;
            ensure!(
                matches!(&existing.raw,te::Message::Message(v) if matches!(&v.media,None|Some(te::MessageMedia::WebPage(_)))),
                "Нельзя заменить вложение предпросмотром ссылки"
            );
            (Some(media), above)
        } else {
            (None, false)
        };
        c.invoke(&tf::messages::EditMessage {
            no_webpage: !preview,
            invert_media: above,
            peer: p.into(),
            id,
            message: Some(body),
            media,
            reply_markup: None,
            entities: Some(entities),
            schedule_date: None,
            schedule_repeat_period: None,
            quick_reply_shortcut_id: None,
            rich_message: None,
        })
        .await?;
        Ok(Reply::Messages(
            self.fetch(p, &[id]).await.unwrap_or_default(),
        ))
    }
}

fn convert_all(messages: Vec<Option<TgMessage>>) -> Vec<Message> {
    messages
        .into_iter()
        .flatten()
        .map(|m| convert::message(&m))
        .collect()
}
