use super::*;

pub const WHEN_ONLINE: i64 = 0x7fff_fffe;
pub const INTERVALS: &[(i32, &str)] = &[
    (0, "Без повтора"),
    (86400, "Каждый день"),
    (604800, "Каждую неделю"),
    (1209600, "Каждые 2 недели"),
    (2592000, "Каждый месяц"),
    (7862400, "Каждые 3 месяца"),
    (15724800, "Каждые полгода"),
    (31536000, "Каждый год"),
];
pub fn interval_name(period: Option<i32>) -> &'static str {
    INTERVALS.iter().find(|v| Some(v.0) == period).map_or(
        if period.is_some() {
            "С повтором"
        } else {
            "Без повтора"
        },
        |v| v.1,
    )
}
pub fn validate_time(when: i64, now: i64) -> Result<(), &'static str> {
    if when == WHEN_ONLINE {
        return Ok(());
    }
    if when <= now + 10 || when > now + 365 * 86400 || when >= i64::from(i32::MAX) {
        return Err("Выберите время от 10 секунд до года вперёд");
    }
    Ok(())
}
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ScheduleInfo {
    pub period: Option<i32>,
    pub locked: bool,
    pub plain: bool,
    pub media_above: bool,
    pub edited: Option<i32>,
    pub no_preview: bool,
}
#[derive(Debug, Clone)]
pub struct Replan {
    pub chat: ChatId,
    pub id: MsgId,
    pub before: i64,
    pub original: String,
    pub previous: Vec<Entity>,
    pub options: ScheduleInfo,
    pub date: i64,
    pub text: Option<(String, Vec<Entity>)>,
}
impl Replan {
    pub fn check(&self, m: &Message, now: i64) -> Result<(), &'static str> {
        if self.chat != m.chat
            || self.id != m.id
            || self.before != m.time
            || self.original != m.text
            || self.previous.as_slice() != m.entities.as_ref()
            || m.meta.schedule.as_deref() != Some(&self.options)
        {
            return Err("Сообщение изменилось на другом устройстве. Откройте его заново");
        }
        if self.options.locked {
            return Err("Изменение этой записи недоступно");
        }
        validate_time(self.date, now)?;
        if self.date == WHEN_ONLINE && self.options.period.is_some() {
            return Err("Для повтора нужна дата");
        }
        if let Some((text, spans)) = &self.text {
            if !self.options.plain {
                return Err("У этого сообщения можно изменить только время");
            }
            Draft {
                text: text.clone(),
                entities: spans.clone(),
                ..Default::default()
            }
            .validate(now)?;
        } else if self.date == self.before {
            return Err("Время не изменилось");
        }
        Ok(())
    }
}
