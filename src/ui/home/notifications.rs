use super::*;
mod topics;

#[derive(Default)]
pub(super) struct Alerts {
    defaults: [NotifyRule; 3],
    topics: HashMap<(ChatId, MsgId), (Ticket, NotifyRule)>,
    next: Option<i64>,
    queued: Option<(Instant, Banner)>,
    last: Option<Instant>,
}
pub(in crate::ui) struct Banner {
    pub title: String,
    pub summary: String,
    pub sound: bool,
    chat: ChatId,
    id: MsgId,
    topic: Option<MsgId>,
    expires: Option<i64>,
    wait_attention: bool,
}
impl Alerts {
    pub(super) fn clear_queued(&mut self) {
        self.queued = None;
    }
    fn rule(&self, c: &Chat) -> NotifyRule {
        c.notify
            .with_defaults(self.defaults[c.kind.reaction_slot()])
    }
    pub(super) fn evaluate(&mut self, c: &mut Chat, now: i64) {
        let rule = self.rule(c);
        c.muted = rule.muted(now);
        if let Some(v) = rule.until
            && v < i32::MAX
            && i64::from(v) > now
        {
            self.next = Some(self.next.map_or(i64::from(v), |at| at.min(i64::from(v))));
        }
    }
    pub(super) fn dismiss(&mut self, chat: ChatId, ids: &[MsgId]) {
        if self
            .queued
            .as_ref()
            .is_some_and(|(_, v)| v.chat == chat && ids.contains(&v.id))
        {
            self.queued = None;
        }
    }
    fn banner(&self, c: &Chat, m: &Message, prefs: &Prefs) -> Banner {
        let topic = c.forum.then_some(m.forum_topic());
        let rule = self.topic_rule(c, topic);
        let show = prefs.alert_text && rule.show != Some(false) && !c.protected && m.can_export();
        Banner {
            chat: c.id,
            id: m.id,
            topic,
            expires: m.expires,
            wait_attention: false,
            title: if show {
                c.title.clone()
            } else {
                "AyuRust".to_owned()
            },
            summary: if show {
                m.preview()
            } else {
                "Новое сообщение".to_owned()
            },
            sound: prefs.alert_sound && !m.silent_delivery && rule.sound != Some(false),
        }
    }
}
impl Desk {
    pub(super) fn notification_defaults(&mut self, rules: [NotifyRule; 3], ctx: &Context) {
        self.alerts.defaults = rules;
        self.alerts.queued = None;
        let now = chrono::Utc::now().timestamp();
        self.alerts.next = Some(now);
        self.mute_tick(ctx, now);
    }
    pub(super) fn set_notification_rule(
        &mut self,
        chat: Option<ChatId>,
        kind: Kind,
        rule: NotifyRule,
        ctx: &Context,
    ) {
        if let Some(chat) = chat {
            if let Some(c) = self.chats.get_mut(&chat) {
                c.notify = rule;
                self.alerts.evaluate(c, chrono::Utc::now().timestamp());
                if self
                    .alerts
                    .queued
                    .as_ref()
                    .is_some_and(|(_, v)| v.chat == chat)
                {
                    self.alerts.queued = None;
                }
                self.last_update = 0;
                self.update_dialog(chat, false);
            }
        } else {
            let mut rules = self.alerts.defaults;
            rules[kind.reaction_slot()] = rule;
            self.notification_defaults(rules, ctx);
        }
    }
    pub(super) fn mute_tick(&mut self, ctx: &Context, now: i64) {
        if self.alerts.next.is_some_and(|at| now >= at) {
            self.alerts.next = None;
            let mut ids = Vec::new();
            for c in self.chats.values_mut() {
                let muted = c.muted;
                self.alerts.evaluate(c, now);
                if muted != c.muted {
                    ids.push(c.id);
                }
            }
            for id in ids {
                self.update_dialog(id, false);
            }
        }
        if let Some(t) = self.alerts.next {
            ctx.request_repaint_after(Duration::from_secs(t.saturating_sub(now).max(1) as u64));
        }
    }
    pub(super) fn incoming_alert(&mut self, m: &Message, ctx: &Context, prefs: &Prefs) {
        if m.outgoing
            || self.obscured && !self.accounts.alerts
            || prefs.streamer
            || self.offline()
            || self.checking_out
            || !self.accounts.parked && ctx.input(|i| i.focused)
        {
            return;
        }
        let Some(c) = self.chats.get(&m.chat) else {
            return;
        };
        let now = chrono::Utc::now().timestamp();
        let topic = c.forum.then_some(m.forum_topic());
        let unknown = topic.is_some_and(|id| !self.alerts.topics.contains_key(&(m.chat, id)));
        if m.id <= c.last_id.max(c.read_in)
            || !unknown && self.alerts.topic_rule(c, topic).muted(now)
            || m.time < now - 45
            || m.expires.is_some_and(|when| when <= now)
            || !self.local.accepts(m, c.kind, prefs)
        {
            return;
        }
        if prefs.notify && !m.silent_delivery && !unknown {
            ctx.send_viewport_cmd(ViewportCommand::RequestUserAttention(
                egui::UserAttentionType::Informational,
            ));
        }
        if !(prefs.tray && prefs.tray_alerts || unknown && prefs.notify && !m.silent_delivery) {
            return;
        }
        let at = Instant::now() + Duration::from_millis(400);
        let deadline = self.alerts.queued.as_ref().map_or_else(
            || {
                self.alerts
                    .last
                    .map_or(at, |last| at.max(last + Duration::from_secs(3)))
            },
            |(old, _)| *old,
        );
        let mut banner = self.alerts.banner(c, m, prefs);
        banner.wait_attention = unknown && prefs.notify && !m.silent_delivery;
        self.alerts.queued = Some((deadline, banner));
        if let Some(top) = topic.filter(|_| unknown) {
            self.inspect_alert_topic(m.chat, top);
        }
        ctx.request_repaint_after(deadline.saturating_duration_since(Instant::now()));
    }
    pub(in crate::ui) fn take_alert(
        &mut self,
        ctx: &Context,
        prefs: &Prefs,
        locked: bool,
    ) -> Option<Banner> {
        let (at, banner) = self.alerts.queued.as_ref()?;
        if locked
            || self.obscured && !self.accounts.alerts
            || prefs.streamer
            || !(prefs.tray && prefs.tray_alerts || banner.wait_attention && prefs.notify)
            || banner
                .expires
                .is_some_and(|t| t <= chrono::Utc::now().timestamp())
            || self.checking_out
            || !self.accounts.parked && ctx.input(|i| i.focused)
            || self
                .chats
                .get(&banner.chat)
                .is_none_or(|c| c.read_in >= banner.id || c.unread == 0)
        {
            self.alerts.queued = None;
            return None;
        }
        if *at > Instant::now() {
            ctx.request_repaint_after(at.saturating_duration_since(Instant::now()));
            return None;
        }
        if let Some(id) = banner.topic
            && !self.alerts.topics.contains_key(&(banner.chat, id))
        {
            if at.elapsed() > Duration::from_secs(6) {
                self.alerts.queued = None;
            } else {
                ctx.request_repaint_after_secs(0.75);
            }
            return None;
        }
        let (at, mut banner) = self.alerts.queued.take()?;
        if at.elapsed() > Duration::from_secs(8) {
            return None;
        }
        let c = self.chats.get(&banner.chat)?;
        let rule = self.alerts.topic_rule(c, banner.topic);
        if rule.muted(chrono::Utc::now().timestamp()) {
            return None;
        }
        if banner.wait_attention && prefs.notify {
            ctx.send_viewport_cmd(ViewportCommand::RequestUserAttention(
                egui::UserAttentionType::Informational,
            ));
        }
        if !prefs.tray || !prefs.tray_alerts {
            return None;
        }
        if !prefs.alert_text || c.protected || rule.show == Some(false) {
            banner.title = "AyuRust".to_owned();
            banner.summary = "Новое сообщение".to_owned();
        }
        banner.sound &= prefs.alert_sound && rule.sound != Some(false);
        self.alerts.last = Some(Instant::now());
        Some(banner)
    }
    pub(super) fn mute_form(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
        chat: ChatId,
    ) {
        let Some(c) = self.chats.get(&chat) else {
            self.sheet = Sheet::None;
            return;
        };
        let selected = if let Sheet::TopicMute(chat, top) = self.sheet {
            let Some(title) = self.mute_target(chat, top).filter(|_| !prefs.streamer) else {
                self.sheet = Sheet::None;
                return;
            };
            Some((top, title.to_owned()))
        } else {
            None
        };
        let rule = self.alerts.topic_rule(c, selected.as_ref().map(|v| v.0));
        let p = ui.painter().clone();
        let now = chrono::Utc::now().timestamp();
        let label = if !rule.muted(now) {
            "Уведомления включены".into()
        } else if let Some(at) = rule.until.filter(|&v| v < i32::MAX) {
            format!(
                "Без звука до {}",
                chrono::DateTime::from_timestamp(i64::from(at), 0)
                    .unwrap_or_default()
                    .with_timezone(&chrono::Local)
                    .format("%d.%m, %H:%M")
            )
        } else {
            "Уведомления отключены".into()
        };
        self.images
            .avatar(&p, r.left_top() + vec2(23., 26.), 45., c, prefs, t);
        line(
            &p,
            r.left_top() + vec2(59., 15.),
            r.width() - 60.,
            selected.as_ref().map_or_else(
                || self.title(c, prefs),
                |(_, name)| format!("{} · {}", name, self.title(c, prefs)),
            ),
            bold(15.5),
            t.text,
        );
        line(
            &p,
            r.left_top() + vec2(59., 37.),
            r.width() - 60.,
            label,
            normal(13.),
            t.dim,
        );
        let opts = [
            (0, "Включить уведомления"),
            (3600, "Отключить на час"),
            (8 * 3600, "На 8 часов"),
            (86400, "На сутки"),
            (7 * 86400, "На неделю"),
            (-1, "Отключить бессрочно"),
        ];
        let top = r.top() + 66.;
        let h = ((r.height() - 66.) / opts.len() as f32).min(47.);
        for (i, (seconds, title)) in opts.into_iter().enumerate() {
            let row = xy(r.left(), top + i as f32 * h, r.width(), h - 2.);
            let res = hit(ui, ("duration", i), row);
            if res.hovered() {
                p.rect_filled(row, 9, t.hover);
            }
            icon(
                &p,
                match seconds {
                    0 => Icon::Bell,
                    -1 => Icon::Mute,
                    _ => Icon::Clock,
                },
                row.left_center() + vec2(19., 0.),
                19.,
                t.accent,
            );
            line(
                &p,
                row.left_center() + vec2(42., 0.),
                r.width() - 44.,
                title,
                normal(14.5),
                t.text,
            );
            if res.clicked() {
                let action = match seconds {
                    0 => DialogAction::Mute(false),
                    -1 => DialogAction::Mute(true),
                    _ => DialogAction::MuteUntil((now + seconds).min(i64::from(i32::MAX)) as i32),
                };
                if let Some((id, _)) = &selected {
                    let until = match action {
                        DialogAction::Mute(true) => i32::MAX,
                        DialogAction::MuteUntil(t) => t,
                        _ => 0,
                    };
                    self.set_topic_mute(chat, *id, until);
                } else {
                    self.request(Request::Dialog(chat, action));
                }
                self.sheet = Sheet::None;
                return;
            }
        }
    }
}

#[cfg(test)]
impl Desk {
    pub(in crate::ui) fn mature_alert(&mut self) -> bool {
        if let Some((at, _)) = &mut self.alerts.queued {
            *at = Instant::now();
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn private_and_quiet_banners_only_reveal_explicitly_allowed_text() {
        let alerts = Alerts::default();
        let mut p = Prefs::default();
        let mut m = Message {
            text: "личное".into(),
            ..Default::default()
        };
        let mut c = Chat {
            title: "Имя".into(),
            ..Default::default()
        };
        let concealed = |b: Banner| b.title != "Имя" && !b.summary.contains("личное");
        assert!(concealed(alerts.banner(&c, &m, &p)));
        p.alert_text = true;
        p.alert_sound = true;
        assert!(!concealed(alerts.banner(&c, &m, &p)));
        m.silent_delivery = true;
        assert!(!alerts.banner(&c, &m, &p).sound);
        c.notify.show = Some(false);
        assert!(concealed(alerts.banner(&c, &m, &p)));
        c.notify.show = Some(true);
        m.protected = true;
        assert!(concealed(alerts.banner(&c, &m, &p)));
        m.protected = false;
        m.expires = Some(9999);
        assert!(concealed(alerts.banner(&c, &m, &p)));
        m.expires = None;
        m.media.spoiler = true;
        assert!(!alerts.banner(&c, &m, &p).summary.contains("личное"));
    }
}
