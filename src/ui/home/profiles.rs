//! Only sessions already opened in this process can contribute a name
//! or count. Remembered accounts on disk are represented by slot number.
use super::*;
use crate::storage::MAX_PROFILES;
use std::sync::Arc;

mod panel;
pub(in crate::ui) const COUNT: usize = MAX_PROFILES as usize;

#[derive(Clone)]
pub(in crate::ui) struct Card {
    pub name: Arc<str>,
    pub unread: u32,
    pub connected: bool,
}

#[derive(Default)]
pub(in crate::ui) struct Book {
    pub slot: u8,
    pub cards: [Option<Card>; COUNT],
    pub parked: bool,
    pub alerts: bool,
    cursor: u8,
    reveal: bool,
}

const SAMPLES: [(&str, u32); 6] = [
    ("Артём Левин", 12),
    ("Мария Белова", 4),
    ("Проект «Север»", 0),
    ("Кирилл Юдин", 17),
    ("Вера Никитина", 2),
    ("Дизайн-студия", 148),
];
impl Book {
    pub(super) fn new(profile: Option<&Profile>) -> Self {
        let mut book = Self::default();
        if let Some(p) = profile {
            book.slot = p.slot
        } else {
            book.fill(3)
        }
        book
    }
    fn fill(&mut self, n: usize) {
        for (i, (name, unread)) in SAMPLES.into_iter().take(n).enumerate() {
            self.cards[i] = Some(Card {
                name: Arc::from(name),
                unread,
                connected: i != 4,
            })
        }
    }
    pub(super) fn example_all(&mut self) {
        self.fill(COUNT)
    }
    pub(in crate::ui) fn other_unread(&self) -> u32 {
        self.cards
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != self.slot as usize)
            .filter_map(|(_, c)| c.as_ref())
            .fold(0, |n, c| n.saturating_add(c.unread))
    }
}

impl Desk {
    pub(in crate::ui) fn alert_accounts(&mut self, slot: u8) {
        if matches!(self.sheet, Sheet::None)
            && self.known_slot(slot)
            && slot != self.accounts.slot
            && !self.in_call()
        {
            self.open_profiles();
            self.accounts.cursor = slot;
        }
    }
    pub(in crate::ui) fn account_card(&self) -> Card {
        Card {
            name: Arc::from(self.name.as_str()),
            unread: self.badge,
            connected: self.connected,
        }
    }
    pub(in crate::ui) fn refresh_account_card(&self, card: &mut Card) {
        if card.name.as_ref() != self.name {
            card.name = Arc::from(self.name.as_str());
        }
        card.unread = self.badge;
        card.connected = self.connected;
    }
    pub(in crate::ui) fn update_accounts(
        &mut self,
        slots: [bool; COUNT],
        cards: [Option<Card>; COUNT],
    ) {
        self.slots = slots;
        self.accounts.cards = cards;
    }
    pub(in crate::ui) fn sample_benchmark(slot: u8, options: &Options) -> Self {
        let mut d = Self::demo(options);
        d.accounts.slot = slot;
        d.name = SAMPLES[slot as usize].0.into();
        d.accounts.example_all();
        d
    }
    pub(in crate::ui) fn sample_account(slot: u8) -> Self {
        let mut d = Self::demo(&Options::default());
        d.accounts.slot = slot;
        d.name = SAMPLES[slot as usize].0.into();
        d.initialized = true;
        d.select([101, -201, 103, 104, 105, 106][slot as usize]);
        d
    }
    pub(in crate::ui) fn can_switch(&mut self) -> bool {
        if self.in_call() {
            self.notify("Завершите звонок перед сменой аккаунта");
            return false;
        }
        !self.checking_out && !self.adjusting_passcode()
    }
    pub(in crate::ui) fn allow_background_alerts(&mut self, allowed: bool) {
        self.accounts.alerts = allowed;
        if !allowed {
            self.alerts.clear_queued();
        }
    }
    pub(in crate::ui) fn keep_open(&self) -> bool {
        self.local.stay_connected
            && !self.obscured
            && !self.checking_out
            && !self.adjusting_passcode()
            && self
                .profile
                .as_ref()
                .is_some_and(|p| !p.unlocked() && !p.protected())
    }
    pub(in crate::ui) fn park(&mut self, ctx: &Context, bridge: Option<&Bridge>, prefs: &Prefs) {
        self.accounts.parked = true;
        self.accounts.alerts = false;
        self.accounts.cards = Default::default();
        self.hide_for_lock(ctx, bridge, prefs);
        self.last_presence = Some((false, Instant::now()));
        self.alerts.clear_queued();
        self.images.trim_idle();
        self.selected.clear();
        self.focus_search = false;
        self.focus_find = false;
    }
    pub(in crate::ui) fn resume_account(&mut self) {
        self.accounts.parked = false;
        self.accounts.alerts = false;
        self.alerts.clear_queued();
        self.sheet = Sheet::None;
        self.navigation = Navigation::Stay;
        self.unlock_window();
        self.focus_composer = self.active.is_some();
        self.list_dirty = true;
    }
    fn known_slot(&self, i: u8) -> bool {
        (i as usize) < COUNT
            && (i == self.accounts.slot
                || self.slots[i as usize]
                || self.accounts.cards[i as usize].is_some())
    }
    pub(super) fn has_others(&self) -> bool {
        (0..MAX_PROFILES).any(|i| i != self.accounts.slot && self.known_slot(i))
    }
    pub(super) fn open_profiles(&mut self) {
        self.accounts.cursor = self.accounts.slot;
        self.accounts.reveal = true;
        self.sheet = Sheet::Profiles;
        self.emoji_open = false;
    }
    fn go_to_account(&mut self, slot: u8) {
        if slot == self.accounts.slot {
            self.sheet = Sheet::None;
        } else if self.can_switch() {
            self.navigation = Navigation::Switch(slot);
        }
    }
    pub(super) fn account_keys(&mut self, ctx: &Context) -> bool {
        let keys = Modifiers::COMMAND | Modifiers::SHIFT;
        if !ctx.input(|i| i.events.iter().any(|e|matches!(e,egui::Event::Key{modifiers,pressed:true,..} if (modifiers.command||modifiers.ctrl)&&modifiers.shift&&!modifiers.alt))) {
            return false
        }
        for (slot, key) in [
            Key::Num1,
            Key::Num2,
            Key::Num3,
            Key::Num4,
            Key::Num5,
            Key::Num6,
        ]
        .into_iter()
        .enumerate()
        {
            if crate::settings::shortcuts::fixed(ctx, keys, key) {
                if self.known_slot(slot as u8) {
                    self.go_to_account(slot as u8)
                } else if !self.offline() {
                    self.open_profiles()
                } else {
                    self.notify("Этот профиль в демо не подключён")
                }
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
impl Desk {
    pub(in crate::ui) fn example_draft(&mut self, chat: ChatId, note: &str) {
        self.active = Some(chat);
        self.draft.text = note.into();
    }
    pub(in crate::ui) fn observed_account(&self, chat: ChatId) -> (u32, MsgId, &str) {
        let c = &self.chats[&chat];
        (c.unread, c.read_in, self.draft.text.as_str())
    }
    pub(in crate::ui) fn picking_account(&self) -> Option<u8> {
        matches!(self.sheet, Sheet::Profiles).then_some(self.accounts.cursor)
    }
}
