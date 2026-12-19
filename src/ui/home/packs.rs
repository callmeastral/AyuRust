//! Reorder locally until the explicit Save. Archiving and removing have
//! separate confirmation screens. A concurrent update invalidates a draft.
use super::*;
use crate::telegram::{
    Pack, PackAction, PackArt, PackCmd, PackPage, PackQuery, PackTab, Shelf, valid_order,
};
mod demo;
mod group;
mod panel;

#[derive(Default)]
pub(super) struct Manager {
    view: Option<View>,
    writing: Option<Ticket>,
    sample: Vec<Pack>,
    group: group::State,
}
#[derive(Default)]
struct View {
    query: PackQuery,
    rows: Vec<Pack>,
    base: Vec<i64>,
    next: Option<i64>,
    loading: Option<Ticket>,
    confirm: Option<(Pack, PackAction)>,
    filter: String,
    error: Option<String>,
    changed: bool,
    stale: bool,
    dragging: Option<i64>,
    scroll: Scroll,
    visible: Vec<usize>,
    indexed: bool,
    details: Option<Detail>,
    demo_move: bool,
}
impl View {
    fn ids(&self) -> Vec<i64> {
        self.rows.iter().map(|p| p.id).collect()
    }
    fn move_to(&mut self, source: usize, target: usize) {
        if self.query.tab != PackTab::Installed
            || !self.filter.trim().is_empty()
            || self.stale
            || self.loading.is_some()
            || self.confirm.is_some()
            || source == target
            || source >= self.rows.len()
            || target >= self.rows.len()
        {
            return;
        }
        let item = self.rows.remove(source);
        self.rows.insert(target, item);
        self.changed = self.rows.iter().map(|p| p.id).ne(self.base.iter().copied());
        self.error = None;
    }
    fn reset_order(&mut self) {
        let ranks = self
            .base
            .iter()
            .enumerate()
            .map(|(i, &id)| (id, i))
            .collect::<HashMap<_, _>>();
        self.rows
            .sort_by_key(|p| ranks.get(&p.id).copied().unwrap_or(usize::MAX));
        self.changed = false;
        self.indexed = false;
        self.dragging = None;
        self.error = None;
    }
    fn append(&mut self, page: PackPage) {
        self.indexed = false;
        let mut seen: HashSet<_> = self.rows.iter().map(|v| v.id).collect();
        let n = self.rows.len();
        self.rows.extend(
            page.packs
                .into_iter()
                .filter(|v| v.emojis == self.query.emojis && v.id != 0 && seen.insert(v.id)),
        );
        self.next = page.next.filter(|&next| {
            self.query.tab == PackTab::Archive && self.rows.len() > n && next != self.query.cursor
        });
        if self.query.tab == PackTab::Installed {
            self.base = self.ids();
            if self.demo_move {
                self.demo_move = false;
                self.move_to(0, 2);
            }
        }
    }
}

impl Desk {
    pub(super) fn close_packs(&mut self) {
        if let Some(view) = self.packs.view.take() {
            for t in [view.loading, view.details.and_then(|d| d.ticket)]
                .into_iter()
                .flatten()
            {
                self.cancel_read(t);
            }
        }
    }
    pub(super) fn open_packs(&mut self, emojis: bool, prefs: &Prefs) {
        if prefs.streamer || self.obscured {
            return;
        }
        if self.packs.writing.is_some()
            || self
                .pending
                .values()
                .chain(self.queue.iter().map(|(_, r)| r))
                .any(|r| matches!(r, Request::InstallPack(_)))
        {
            self.notify("Изменения ещё сохраняются");
            return;
        }
        if let Some(t) = self.stickers.pending.take() {
            self.cancel_read(t);
        }
        self.sheet = Sheet::ManagePacks;
        self.load_packs(PackQuery {
            emojis,
            ..Default::default()
        });
    }
    fn load_packs(&mut self, query: PackQuery) {
        if self.obscured
            || !matches!(self.sheet, Sheet::ManagePacks)
            || self.packs.writing.is_some()
        {
            return;
        }
        if query.cursor == 0 {
            self.close_packs();
            self.packs.view = Some(View {
                query,
                ..Default::default()
            });
        } else {
            let Some(view) = self.packs.view.as_mut() else {
                return;
            };
            if query.tab != PackTab::Archive
                || view.query.tab != query.tab
                || view.query.emojis != query.emojis
                || view.next != Some(query.cursor)
                || view.loading.is_some()
            {
                return;
            }
            view.query = query;
            view.error = None;
        }
        let ticket = self.request(Request::Packs(Box::new(PackCmd::List(query))));
        self.packs.view.as_mut().unwrap().loading = Some(ticket);
    }
    pub(super) fn packs_changed(&mut self, emojis: bool, prefs: &Prefs) {
        if !emojis {
            self.clear_sticker_bar();
        }
        if self.obscured || prefs.streamer {
            return;
        }
        if matches!(self.sheet, Sheet::Stickers) || (self.emoji_open && self.picker.shows_gallery())
        {
            self.refresh_shelf(emojis);
            return;
        }
        if !matches!(self.sheet, Sheet::ManagePacks) || self.packs.writing.is_some() {
            return;
        }
        let Some(v) = self
            .packs
            .view
            .as_mut()
            .filter(|v| v.query.emojis == emojis)
        else {
            return;
        };
        if v.changed || v.confirm.is_some() || v.dragging.is_some() || v.details.is_some() {
            v.stale = true;
            v.confirm = None;
            v.dragging = None;
            return;
        }
        let query = PackQuery {
            cursor: 0,
            ..v.query
        };
        let filter = std::mem::take(&mut v.filter);
        self.load_packs(query);
        if let Some(v) = &mut self.packs.view {
            v.filter = filter;
        }
    }
    fn write_packs(&mut self, op: PackCmd) {
        if self.obscured
            || self.packs.writing.is_some()
            || !matches!(self.sheet, Sheet::ManagePacks)
        {
            return;
        }
        let Some(view) = &self.packs.view else {
            return;
        };
        if view.loading.is_some() || view.stale || op.emojis() != view.query.emojis {
            return;
        }
        match &op {
            PackCmd::List(_) => return,
            PackCmd::Order { base, order, .. } => {
                if !view.changed
                    || *base != view.base
                    || *order != view.ids()
                    || !valid_order(base, order)
                {
                    return;
                }
            }
            PackCmd::Change(pack, action) => {
                if view.changed
                    || !action.valid(pack)
                    || !view
                        .confirm
                        .as_ref()
                        .is_some_and(|(v, k)| v.id == pack.id && k == action)
                {
                    return;
                }
            }
        }
        self.packs.writing = Some(self.request(Request::Packs(Box::new(op))));
    }
    pub(super) fn pack_result(
        &mut self,
        ticket: Ticket,
        cmd: PackCmd,
        result: Result<Reply, String>,
        prefs: &Prefs,
    ) {
        let open = matches!(self.sheet, Sheet::ManagePacks) && !self.obscured && !prefs.streamer;
        if let PackCmd::List(q) = cmd {
            if !open {
                return;
            }
            let Some(v) = self
                .packs
                .view
                .as_mut()
                .filter(|v| v.query == q && v.loading == Some(ticket))
            else {
                return;
            };
            v.loading = None;
            match result {
                Ok(Reply::PackPage(data)) => v.append(data),
                other => {
                    v.error = Some(
                        other
                            .err()
                            .unwrap_or_else(|| "Не удалось загрузить наборы".to_owned()),
                    )
                }
            }
            return;
        }
        if self.packs.writing != Some(ticket) {
            return;
        }
        self.packs.writing = None;
        let msg = match result {
            Ok(Reply::PacksUpdated(displaced)) => {
                if !cmd.emojis() {
                    self.clear_sticker_bar();
                }
                if open && let Some(v) = &self.packs.view {
                    self.load_packs(PackQuery {
                        cursor: 0,
                        ..v.query
                    });
                } else if matches!(self.sheet, Sheet::Stickers) && !self.obscured && !prefs.streamer
                {
                    self.refresh_shelf(cmd.emojis());
                }
                if displaced > 0 {
                    format!("Добавлено. Telegram переместил в архив ещё {displaced}")
                } else {
                    match cmd {
                        PackCmd::Order { .. } => "Порядок наборов сохранён",
                        PackCmd::Change(_, PackAction::Archive) => "Набор в архиве",
                        PackCmd::Change(_, PackAction::Remove) => "Набор удалён",
                        PackCmd::Change(_, PackAction::Restore) => "Набор восстановлен",
                        _ => "Набор добавлен",
                    }
                    .into()
                }
            }
            other => {
                let msg = other
                    .err()
                    .unwrap_or_else(|| "Не удалось изменить наборы".to_string());
                if open && let Some(v) = &mut self.packs.view {
                    v.confirm = None;
                    v.error = Some(msg);
                    return;
                }
                msg
            }
        };
        if !self.obscured && !prefs.streamer {
            self.notify(msg);
        }
    }
}

struct Detail {
    pack: Pack,
    ticket: Option<Ticket>,
    items: Vec<crate::telegram::StickerItem>,
    error: Option<String>,
}
impl Desk {
    pub(super) fn reading_pack(&self, ticket: Ticket) -> bool {
        self.packs
            .view
            .as_ref()
            .and_then(|v| v.details.as_ref()?.ticket)
            == Some(ticket)
    }
    pub(super) fn pack_details_ready(
        &mut self,
        ticket: Ticket,
        result: Result<Reply, String>,
        prefs: &Prefs,
    ) {
        if prefs.streamer
            || self.obscured
            || !self.reading_pack(ticket)
            || !matches!(self.sheet, Sheet::ManagePacks)
        {
            return;
        }
        let Some(d) = self.packs.view.as_mut().and_then(|v| v.details.as_mut()) else {
            return;
        };
        d.ticket = None;
        match result {
            Ok(Reply::Stickers(data))
                if data
                    .info
                    .as_ref()
                    .is_some_and(|p| p.id == d.pack.id && p.emojis == d.pack.emojis) =>
            {
                for item in &data.items {
                    if let Some(meta) = item.custom.as_ref() {
                        self.images.remember_icon(meta.clone());
                    }
                }
                d.items = data.items;
            }
            other => {
                d.error = Some(
                    other
                        .err()
                        .unwrap_or_else(|| "Набор изменился. Обновите список".into()),
                )
            }
        }
    }
}
