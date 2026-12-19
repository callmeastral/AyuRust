use super::*;

pub(super) struct Policy {
    pub(super) comments: crate::voip::room::comments::Limits,
    pub(super) country: Option<String>,
    pub(super) max_answers: usize,
    pub(super) max_period: i32,
    pub(super) remove_period: i64,
    pub(super) max_reactions: [usize; 2],
    pub(super) unique: usize,
    pub(super) choices_max: usize,
    pub(super) emoji_limit: usize,
    pub(super) channel_pattern: i32,
    pub(super) group_emoji_level: i32,
    pub(super) profile_levels: [i32; 2],
    group_age: i64,
    private_age: i64,
    group_size: i32,
}
impl Default for Policy {
    fn default() -> Self {
        Self {
            country: None,
            comments: Default::default(),
            max_answers: 12,
            max_period: 2_628_000,
            remove_period: 300,
            max_reactions: [1, 3],
            unique: 11,
            choices_max: 100,
            emoji_limit: 100,
            channel_pattern: 4,
            group_emoji_level: 4,
            profile_levels: [7, 5],
            group_age: 604800,
            private_age: 604800,
            group_size: 100,
        }
    }
}
impl Policy {
    fn apply(&mut self, key: &str, n: f64) {
        if !n.is_finite() || n < 0.0 {
            return;
        }
        match key {
            "group_call_message_length_limit" => self.comments.chars = (n as usize).min(1024),
            "group_call_message_ttl" => self.comments.ttl = (n as u32).min(120),
            "group_emoji_stickers_level_min" => self.group_emoji_level = n as i32,
            "channel_bg_icon_level_min" => self.channel_pattern = n as i32,
            "channel_profile_bg_icon_level_min" => self.profile_levels[0] = n as i32,
            "group_profile_bg_icon_level_min" => self.profile_levels[1] = n as i32,
            "message_animated_emoji_max" => self.emoji_limit = (n as usize).min(100),
            "poll_answers_max" => self.max_answers = (n as usize).clamp(2, 100),
            "poll_close_period_max" => self.max_period = n as i32,
            "poll_answer_delete_period" => self.remove_period = n as i64,
            "reactions_in_chat_max" => self.choices_max = (n as usize).min(1000),
            "reactions_uniq_max" => self.unique = (n as usize).min(1000),
            "reactions_user_max_default" => self.max_reactions[0] = (n as usize).min(100),
            "reactions_user_max_premium" => self.max_reactions[1] = (n as usize).min(100),
            "chat_read_mark_expire_period" => self.group_age = n as i64,
            "pm_read_date_expire_period" => self.private_age = n as i64,
            "chat_read_mark_size_threshold" => self.group_size = n as i32,
            _ => {}
        }
    }
    pub(super) fn check(&self, room: &Peer, age: i64) -> Result<()> {
        let limit = match room {
            Peer::User(_) => self.private_age,
            Peer::Group(g) => {
                let n = match &g.raw {
                    te::Chat::Chat(v) => Some(v.participants_count),
                    te::Chat::Channel(v) => v.participants_count,
                    _ => None,
                };
                ensure!(
                    self.group_size > 0 && n.is_none_or(|v| v <= self.group_size),
                    "В этой группе слишком много участников для отметок прочтения"
                );
                self.group_age
            }
            _ => bail!("Отметки прочтения здесь недоступны"),
        };
        ensure!(
            limit > 0 && age < limit,
            "Срок хранения отметок прочтения истёк"
        );
        Ok(())
    }
}

impl Service {
    pub(super) async fn policy(&self) -> &Policy {
        self.policy
            .get_or_init(|| async {
                let mut limits = Policy::default();
                if let Ok(te::help::AppConfig::Config(config)) = self
                    .client
                    .invoke(&tf::help::GetAppConfig { hash: 0 })
                    .await
                    && let te::Jsonvalue::JsonObject(obj) = config.config
                {
                    for te::JsonobjectValue::JsonObjectValue(v) in obj.value {
                        match v.value {
                            te::Jsonvalue::JsonNumber(n) => limits.apply(&v.key, n.value),
                            te::Jsonvalue::JsonString(s)
                                if v.key == "phone_country_iso2"
                                    && s.value.len() == 2
                                    && s.value.bytes().all(|b| b.is_ascii_alphabetic()) =>
                            {
                                limits.country = Some(s.value.to_ascii_uppercase())
                            }
                            _ => {}
                        }
                    }
                }
                limits
            })
            .await
    }
}
