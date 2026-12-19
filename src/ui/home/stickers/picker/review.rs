//! Suspend the original picker during preview. Returning to it should not
//! trigger a second search, select a different tile or change the destination.
use super::*;

impl Desk {
    pub(in crate::ui::home::stickers) fn is_quick_review(&self) -> bool {
        self.picker.review.is_some()
    }

    fn can_restore_picker(&self, prefs: &Prefs) -> bool {
        prefs.show_emojis
            && !prefs.streamer
            && self.draft.edit.is_none()
            && self.picker_target_current()
            && self.stickers.live
            && self.stickers.target == self.picker.target
            && self.stickers.chosen.as_ref().map(StickerItem::key) == self.picker.review
    }

    pub(in crate::ui::home) fn finish_picker_frame(&mut self, prefs: &Prefs) {
        if self.is_quick_review() && matches!(self.sheet, Sheet::StickerReview) {
            if self.can_restore_picker(prefs) {
                return;
            }
            self.sheet = Sheet::None;
            self.emoji_open = false;
        }
        if !self.emoji_open {
            self.picker.dismiss();
        }
    }

    pub(in crate::ui::home) fn restore_quick_review(&mut self, prefs: &Prefs, sent: bool) -> bool {
        if !self.is_quick_review() || !matches!(self.sheet, Sheet::StickerReview) {
            return false;
        }
        self.emoji_open = (!sent || self.picker.dock) && self.can_restore_picker(prefs);
        self.picker.review = None;
        self.stickers.choose(None);
        self.sheet = Sheet::None;
        if !self.emoji_open {
            self.picker.dismiss();
        }
        true
    }
}
