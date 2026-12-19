//! Telegram effect ids are opaque signed longs. Use the zero niche so
//! storing the optional reference in a history row only costs one word.
use super::*;
pub type EffectId = std::num::NonZeroI64;
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Effect {
    pub id: EffectId,
    pub emoji: String,
    pub premium: bool,
    pub preview: i64,
    pub icon: Option<i64>,
}
impl Effect {
    pub fn matches(&self, query: &str) -> bool {
        query.trim().is_empty()
            || self
                .emoji
                .contains(query.trim().trim_end_matches('\u{fe0f}'))
    }
}
impl Chat {
    pub fn allows_effects(&self, me: ChatId) -> bool {
        self.id != me && self.id > 0 && self.kind == Kind::User && !self.locked
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn effects_survive_disk_recovery_and_changing_them_requires_new_random_ids() {
        let mut d = Draft {
            text: "🔥".into(),
            effect: EffectId::new(-22),
            ..Default::default()
        };
        d.prepare_delivery(8, false, true);
        let plan = d.delivery.as_ref().unwrap().clone();
        let bytes = serde_json::to_vec(&plan).unwrap();
        let restored: std::sync::Arc<Delivery> = serde_json::from_slice(&bytes).unwrap();
        let mut copy = restored.restore().unwrap();
        assert_eq!(copy.effect, EffectId::new(-22));
        copy.prepare_delivery(8, false, true);
        assert_eq!(copy.delivery.as_ref().unwrap().ids, plan.ids);
        copy.effect = EffectId::new(88);
        copy.prepare_delivery(8, false, true);
        assert_ne!(copy.delivery.as_ref().unwrap().ids, plan.ids);
        copy.edit = Some(8);
        assert!(copy.validate(0).is_err());
        copy.edit = None;
        copy.thread = Some(12);
        assert!(copy.validate(0).is_err());
        let mut legacy = serde_json::to_value(&plan).unwrap();
        legacy.as_object_mut().unwrap().remove("effect");
        let old: std::sync::Arc<Delivery> = serde_json::from_value(legacy).unwrap();
        assert_eq!(old.restore().unwrap().effect, None);
    }
}
