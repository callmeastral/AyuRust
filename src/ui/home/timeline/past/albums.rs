//! Consecutive visible copies may share a single row. Every member still has
//! its own id, caption and erase action. There is no synthetic cloud message.
use super::*;
use std::iter::Peekable;

pub(super) struct Group {
    pub(super) ids: Box<[MsgId]>,
    pub(super) lead: MsgId,
}
fn visual(v: &CopyText) -> bool {
    matches!(v.attachment, Some(CopyKind::Photo | CopyKind::Video))
}

/// Merge only unbroken links in the filtered, sorted stream. An erased or
/// filtered cell breaks a chain, as does any intervening live message.
impl Group {
    pub(super) fn read(
        cells: &BTreeMap<MsgId, Arc<CopyText>>,
        first: MsgId,
        remaining: &mut Peekable<impl Iterator<Item = MsgId>>,
        stop: Option<MsgId>,
    ) -> Option<Self> {
        let start = &cells[&first];
        if start.next_tile().is_none() || !visual(start) {
            return None;
        }
        let mut members = arrayvec::ArrayVec::<MsgId, { album::LIMIT }>::new();
        members.push(first);
        let mut lead = (!start.body.trim().is_empty()).then_some(first);
        let mut prior = start;
        while !members.is_full() {
            let Some(&id) = remaining.peek() else { break };
            if prior.next_tile() != Some(id) || stop.is_some_and(|s| id >= s) {
                break;
            }
            let item = &cells[&id];
            if !visual(item)
                || !prior
                    .tile_order
                    .as_ref()
                    .zip(item.tile_order.as_ref())
                    .is_some_and(|(a, b)| Arc::ptr_eq(a, b))
                || item.chat != start.chat
                || item.sender != start.sender
                || item.topic != start.topic
                || item.reply_to != start.reply_to
            {
                break;
            }
            if !item.body.trim().is_empty() {
                if lead.is_some() {
                    break;
                }
                lead = Some(id);
            }
            remaining.next();
            members.push(id);
            prior = item;
        }
        (members.len() >= 2).then(|| Self {
            ids: members.to_vec().into_boxed_slice(),
            lead: lead.unwrap_or(first),
        })
    }

    pub(super) fn layout(&self, cells: &BTreeMap<MsgId, Arc<CopyText>>, width: f32) -> album::Grid {
        album::Grid::from_aspects(self.ids.iter().map(|id| cells[id].image_aspect), width)
    }
}

impl Past {
    pub(in crate::ui::home::timeline) fn contains_member(&self, first: MsgId, id: MsgId) -> bool {
        self.groups.get(&first).is_some_and(|g| g.ids.contains(&id))
    }
    pub(super) fn lead(&self, first: MsgId) -> Option<&CopyText> {
        let id = self.groups.get(&first).map_or(first, |v| v.lead);
        self.cells.get(&id).map(Arc::as_ref)
    }
}

#[cfg(test)]
mod tests;
