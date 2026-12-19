use super::*;
use crate::settings::ReplyStyle;

pub(super) fn colored_author(id: ChatId, base: Color32) -> Color32 {
    let raw = peer_accent(id, base);
    peer_accent(id, mix(base, raw, 0.09))
}

pub(super) struct Preview {
    pub title: String,
    pub body: String,
    pub target: Option<(ChatId, MsgId)>,
    pub(super) key: ChatId,
    pub(super) ink: Option<std::sync::Arc<PeerInk>>,
    external: bool,
}
impl Preview {
    /// Only used by the read-only timeline. It cannot be followed as a network
    /// target and never uses the quote embedded in someone else's reply.
    pub(super) fn retained(v: &CopyText, prefs: &Prefs) -> Self {
        let body = v.preview();
        Self {
            title: if v.author.is_empty() {
                "Удалено".into()
            } else {
                format!("{} · Удалено", v.author)
            },
            body: if prefs.filter_zalgo {
                clean_text(&body)
            } else {
                body
            },
            target: None,
            key: 0,
            ink: None,
            external: false,
        }
    }
    /// Read the current plain-text body, without network targets, embeds or
    /// the quote that might still be present on a Telegram reply header.
    pub(super) fn live_text(m: &Message, chat: &Chat, prefs: &Prefs) -> Self {
        let mut body: String = m
            .text
            .trim()
            .chars()
            .take(220)
            .map(|ch| if ch.is_control() { ' ' } else { ch })
            .collect();
        if prefs.filter_zalgo {
            body = clean_text(&body);
        }
        Self {
            title: if m.outgoing {
                "Вы".into()
            } else if m.author.is_empty() {
                chat.title.clone()
            } else {
                m.author.to_string()
            },
            body,
            target: None,
            key: 0,
            ink: None,
            external: false,
        }
    }
    pub(super) fn hidden(label: &str) -> Self {
        Self {
            title: "Ответ".into(),
            body: label.into(),
            target: None,
            key: 0,
            ink: None,
            external: false,
        }
    }
    pub fn height(&self, prefs: &Prefs) -> f32 {
        Self::row_height(prefs)
    }
    pub(super) fn row_height(prefs: &Prefs) -> f32 {
        if prefs.reply_style == ReplyStyle::Simple {
            27.
        } else {
            42.
        }
    }
    pub fn width(&self, p: &Painter, prefs: &Prefs, t: Theme) -> f32 {
        let simple = prefs.reply_style == ReplyStyle::Simple;
        let label = if simple {
            format!("{}  ·  {}", self.title, self.body)
        } else {
            self.body.clone()
        };
        let w = p.layout_no_wrap(label, normal(13.), t.soft).size().x;
        w.clamp(140., if simple { 352. } else { 300. }) + 20.
    }
    pub fn paint(
        &self,
        p: &Painter,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
        brush: accents::Brush,
        images: &mut Pictures,
    ) {
        self.draw(p, r, t, prefs, brush, Some(images));
    }
    pub(super) fn local_card(&self, p: &Painter, r: Rect, t: Theme, prefs: &Prefs) {
        self.draw(p, r, t, prefs, accents::Brush::solid(t.accent), None);
    }
    fn draw(
        &self,
        p: &Painter,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
        brush: accents::Brush,
        images: Option<&mut Pictures>,
    ) {
        let simple = prefs.reply_style == ReplyStyle::Simple;
        let accent = brush.main;
        let width = r.width() - 20.;
        if !simple {
            p.rect_filled(r, 8, alpha(accent, 23));
            if let Some(images) = images {
                brush.decor(p, r, images, prefs.auto_photos);
            }
        }
        brush.stripe(p, r);
        let x = r.left() + 11.;
        if simple {
            let name = p
                .layout_no_wrap(self.title.clone(), bold(12.), accent)
                .size()
                .x
                .min(width * 0.36);
            line(
                p,
                pos2(x, r.center().y),
                name + 1.,
                &self.title,
                bold(12.),
                accent,
            );
            line(
                p,
                pos2(x + name + 8., r.center().y),
                width - name - 8.,
                &self.body,
                normal(12.5),
                t.soft,
            );
        } else {
            let space = if self.external { 20. } else { 0. };
            line(
                p,
                pos2(x, r.top() + 11.),
                width - space,
                &self.title,
                bold(12.),
                accent,
            );
            line(
                p,
                pos2(x, r.top() + 28.5),
                width,
                &self.body,
                normal(12.5),
                t.soft,
            );
            if self.external {
                icon(
                    p,
                    Icon::Forward,
                    r.right_top() + vec2(-13., 12.),
                    13.,
                    accent,
                );
            }
        }
    }
}
pub(super) struct Resolver<'a> {
    pub histories: &'a HashMap<ChatId, History>,
    pub chats: &'a HashMap<ChatId, Chat>,
    pub chat: &'a Chat,
    pub local: &'a Local,
    pub prefs: &'a Prefs,
    pub now: i64,
}
impl Resolver<'_> {
    pub fn get(&self, m: &Message) -> Option<Preview> {
        let extra = m.meta.reply_extra.as_deref();
        let quote = extra.and_then(|x| x.quote.as_deref());
        match extra.map(|v| &v.origin).unwrap_or(&ReplyOrigin::Here) {
            ReplyOrigin::Here => {
                let id = m.reply?;
                if m.topic_parent(self.chat) {
                    return None;
                }
                Some(self.here(id, quote))
            }
            ReplyOrigin::Unavailable => Some(Preview::hidden("Сообщение недоступно")),
            ReplyOrigin::Other {
                chat,
                id,
                author,
                name,
            } => {
                let room = self.chats.get(chat);
                let h = self.histories.get(chat);
                let src = id.and_then(|id| h.and_then(|h| h.get(id)));
                if self.prefs.streamer
                    || id.is_some_and(|id| h.is_some_and(|h| h.deleted.contains(&id)))
                    || room.is_some_and(|c| c.protected)
                    || src.is_some_and(|m| {
                        m.media.expiring
                            || m.media.spoiler
                            || m.protected
                            || m.expires.is_some_and(|at| at <= self.now)
                            || m.entities.iter().any(|e| e.kind == EntityType::Spoiler)
                            || !self.local.accepts(
                                m,
                                room.map_or(self.chat.kind, |c| c.kind),
                                self.prefs,
                            )
                    })
                    || self.local.ignored.contains(author)
                    || self.local.ignored.contains(chat)
                    || id.is_some_and(|v| self.local.hidden.contains(&(*chat, v)))
                {
                    return Some(Preview::hidden("Скрытое сообщение"));
                }
                let target = id.filter(|_| *chat != 0).map(|id| (*chat, id));
                Some(Preview {
                    title: if name.is_empty() {
                        "Ответ из другого чата".into()
                    } else {
                        name.clone()
                    },
                    body: quote.map(Quotation::preview).unwrap_or_else(|| {
                        if target.is_some() {
                            "Открыть исходное сообщение".into()
                        } else {
                            "Цитата из другого чата".into()
                        }
                    }),
                    ink: None,
                    key: if *author != 0 { *author } else { *chat },
                    target,
                    external: true,
                })
            }
        }
    }
    pub fn here(&self, id: MsgId, quote: Option<&Quotation>) -> Preview {
        let chat = self.chat;
        let target = Some((chat.id, id));
        if self.prefs.streamer || self.local.hidden.contains(&(chat.id, id)) {
            return Preview::hidden("Скрытое сообщение");
        }
        let history = self.histories.get(&chat.id);
        if history.is_some_and(|h| h.deleted.contains(&id)) {
            return Preview::hidden("Сообщение недоступно");
        }
        if let Some(other) = history.and_then(|h| h.get(id)) {
            if other.expires.is_some_and(|at| at <= self.now) || other.media.expiring {
                return Preview::hidden("Сообщение недоступно");
            }
            if !self.local.accepts(other, chat.kind, self.prefs) {
                return Preview::hidden("Скрытое сообщение");
            }
            let title = if other.outgoing {
                "Вы".into()
            } else if other.author.is_empty() {
                chat.title.clone()
            } else {
                other.author.to_string()
            };
            let spoiler =
                other.media.spoiler || other.entities.iter().any(|e| e.kind == EntityType::Spoiler);
            let body = if spoiler {
                "Скрытое содержимое".into()
            } else {
                quote
                    .map(Quotation::preview)
                    .unwrap_or_else(|| other.body_preview())
            };
            Preview {
                title,
                body,
                target,
                key: other.sender,
                ink: other.ink.clone(),
                external: false,
            }
        } else {
            Preview {
                title: "Ответ на сообщение".into(),
                body: quote
                    .map(Quotation::preview)
                    .unwrap_or_else(|| format!("Перейти к сообщению {id}")),
                key: 0,
                ink: None,
                target,
                external: false,
            }
        }
    }
}
impl Desk {
    pub(super) fn sample_replies(&mut self, prefs: &mut Prefs, scene: &str) {
        use ReplyStyle::*;
        if !self.offline() {
            return;
        }
        let chat = -201;
        self.select(chat);
        prefs.reply_style = match scene {
            "replies-compact" => Simple,
            "replies-classic" => Classic,
            _ => Colorful,
        };
        prefs.info_icons = true;
        let now = chrono::Utc::now().timestamp();
        let h = self.histories.entry(chat).or_default();
        let base = h.last_remote().map_or(0, |m| m.id);
        let names = ["Алиса Соколова", "Михаил Волков", "Ирина Орлова"];
        for (idx, (author, text, parent)) in [
            (0, "Какую обложку оставим для выставки?", 0),
            (1, "У меня два варианта. Пришлю оба до обеда.", 1),
            (2, "Давайте попробуем синий фон.", 1),
            (3, "Отлично. Покажем команде в три?", 2),
            (0, "Да, и добавим дату под заголовком.", 3),
            (1, "Встречу поставил в календарь", 4),
        ]
        .into_iter()
        .enumerate()
        {
            let outgoing = author == 3;
            let sender = if outgoing {
                self.me
            } else {
                [101, 103, 204][author]
            };
            let name = if outgoing {
                self.name.as_str()
            } else {
                names[author]
            };
            let time = now - 60 * (6 - idx as i64);
            h.upsert(Message {
                chat,
                id: base + 1 + idx as i32,
                reply: (parent > 0).then_some(base + parent),
                sender,
                author: name.into(),
                outgoing,
                time,
                text: text.into(),
                edit_time: (idx == 4 || idx == 3).then_some(time + 15),
                pinned: idx == 0,
                meta: crate::model::MessageFields {
                    reply_extra: if idx == 3 {
                        ReplyExtra::quoted(&Some(
                            Quotation {
                                text: "Пришлю оба до обеда.".into(),
                                offset: 21,
                            }
                            .into(),
                        ))
                    } else {
                        None
                    },
                    ..Default::default()
                }
                .into(),
                ..Default::default()
            });
        }
        self.viewport.to_end = true;
        self.viewport.start_unread = false;
        self.viewport.marker = None;
        if scene == "replies-settings" {
            self.jump_setting(SettingsPage::Appearance, "Ответы и цитаты");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn source() -> Message {
        Message {
            chat: 101,
            id: 17,
            sender: 130,
            author: "Автор".into(),
            text: "локальный текст".to_string(),
            ..Default::default()
        }
    }
    fn reply() -> Message {
        Message {
            chat: 101,
            id: 21,
            reply: Some(17),
            meta: crate::model::MessageFields {
                reply_extra: ReplyExtra::quoted(&Some(
                    Quotation {
                        text: "фрагмент".into(),
                        offset: 0,
                    }
                    .into(),
                )),
                ..Default::default()
            }
            .into(),
            ..Default::default()
        }
    }
    fn preview(m: &Message, h: History, local: &Local, prefs: &Prefs) -> Preview {
        let chat = Chat {
            id: 101,
            kind: Kind::Group,
            ..Default::default()
        };
        let histories = HashMap::from([(101, h)]);
        let chats = HashMap::from([(101, chat.clone())]);
        Resolver {
            chat: &chat,
            local,
            prefs,
            now: 100,
            histories: &histories,
            chats: &chats,
        }
        .get(m)
        .unwrap()
    }
    fn page(m: Message) -> History {
        let mut h = History::default();
        h.upsert(m);
        h
    }
    #[test]
    fn forum_root_routes_messages_without_repeating_a_card_but_manual_quotes_stay() {
        let room = Chat {
            id: 101,
            kind: Kind::Group,
            forum: true,
            ..Default::default()
        };
        let local = Local::default();
        let prefs = Prefs::default();
        let histories = HashMap::from([(101, page(source()))]);
        let chats = HashMap::from([(101, room.clone())]);
        let resolve = Resolver {
            chat: &room,
            local: &local,
            prefs: &prefs,
            now: 100,
            histories: &histories,
            chats: &chats,
        };
        let mut m = reply();
        m.thread = Some(17);
        assert_eq!(resolve.get(&m).unwrap().body, "«фрагмент»");
        m.meta.reply_extra = None;
        assert!(resolve.get(&m).is_none());
        assert_eq!(m.forum_topic(), 17);
        assert_eq!(m.reply, Some(17));
        m.thread = Some(16);
        assert_eq!(resolve.get(&m).unwrap().target, Some((101, 17)));
        m.thread = Some(17);
        m.non_topic_reply = true;
        assert_eq!(m.forum_topic(), 1);
        assert!(resolve.get(&m).is_some());
        m.non_topic_reply = false;
        assert_eq!(
            preview(&m, page(source()), &local, &prefs).body,
            "локальный текст"
        );
    }

    #[test]
    fn hidden_filtered_expired_and_deleted_sources_never_reveal_quotes() {
        let mut prefs = Prefs::default();
        let mut local = Local::default();
        let r = reply();
        let visible = preview(&r, page(source()), &local, &prefs);
        assert_eq!(visible.target, Some((101, 17)));
        assert_eq!(visible.body, "«фрагмент»");
        let check = |card: Preview| {
            assert_eq!(card.target, None);
            assert!(!card.body.contains("фрагмент"));
            assert!(!card.body.contains("локальный"));
            assert_eq!(card.key, 0);
            assert!(!card.title.contains("Автор"));
        };
        local.ignored.insert(130);
        check(preview(&r, page(source()), &local, &prefs));
        local.ignored.clear();
        local.hidden.insert((101, 17));
        check(preview(&r, History::default(), &local, &prefs));
        local.hidden.clear();
        prefs.streamer = true;
        check(preview(&r, page(source()), &local, &prefs));
        prefs.streamer = false;
        let mut h = page(source());
        h.remove(&[17]);
        check(preview(&r, h, &local, &prefs));
        let mut expired = source();
        expired.expires = Some(100);
        check(preview(&r, page(expired), &local, &prefs));
        let mut spoiler = source();
        spoiler.media.spoiler = true;
        assert_eq!(
            preview(&r, page(spoiler), &local, &prefs).body,
            "Скрытое содержимое"
        );
        prefs.filters_enabled = true;
        local.add_keyword("локальный");
        check(preview(&r, page(source()), &local, &prefs));
    }
    #[test]
    fn references_are_scoped_to_the_source_dialog() {
        let mut r = reply();
        r.reply = None;
        r.meta.reply_extra = Some(
            ReplyExtra {
                origin: ReplyOrigin::Other {
                    chat: -204,
                    id: Some(17),
                    author: 77,
                    name: "Лиза".into(),
                },
                quote: None,
            }
            .into(),
        );
        let mut local = Local::default();
        let prefs = Prefs::default();
        let other = preview(&r, page(source()), &local, &prefs);
        assert_eq!(other.target, Some((-204, 17)));
        assert_eq!(other.title, "Лиза");
        assert!(!other.body.contains("локальный"));
        local.hidden.insert((-204, 17));
        assert_eq!(preview(&r, page(source()), &local, &prefs).target, None);
    }
}
