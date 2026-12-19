use super::*;
use crate::telegram::Collection;
impl Manager {
    pub(super) fn seed(&mut self) {
        if !self.sample.is_empty() {
            return;
        }
        for tab in [Shelf::Packs, Shelf::Emoji] {
            self.sample
                .extend(stickers::demo::collection(&tab, &HashSet::new()).packs);
        }
        for (n, title) in [
            "Звёздный причал",
            "Северное сияние",
            "Мятный день",
            "Планеты",
            "Золотой час",
            "Ночная смена",
        ]
        .into_iter()
        .enumerate()
        {
            self.sample.push(Pack {
                id: 1800 + n as i64,
                slug: format!("aurora{n}"),
                emojis: n >= 4,
                title: title.into(),
                count: 8,
                art: Some(PackArt::Sample([4001, 4009, 2, 14, 15, 9][n])),
                installed: false,
                archived: matches!(n, 0 | 1 | 4),
            });
        }
    }
    pub(super) fn list(&self, query: PackQuery) -> Vec<Pack> {
        self.sample
            .iter()
            .filter(|p| {
                p.emojis == query.emojis
                    && match query.tab {
                        PackTab::Installed => p.installed,
                        PackTab::Archive => p.archived,
                        PackTab::Featured => !p.installed && !p.archived,
                    }
            })
            .cloned()
            .collect()
    }
    pub(in crate::ui::home) fn collection(
        &mut self,
        tab: &Shelf,
        stars: &HashSet<i64>,
    ) -> Collection {
        self.seed();
        let data = match tab {
            Shelf::Packs | Shelf::Emoji | Shelf::InstalledEmoji => {
                let emojis = *tab != Shelf::Packs;
                let mut packs = self.list(PackQuery {
                    emojis,
                    ..Default::default()
                });
                if *tab == Shelf::Emoji {
                    packs.extend(self.list(PackQuery {
                        emojis,
                        tab: PackTab::Featured,
                        cursor: 0,
                    }));
                }
                return Collection {
                    packs,
                    ..Default::default()
                };
            }
            Shelf::EmojiSources(ids) => {
                let mut groups: Vec<(String, Vec<crate::telegram::EmojiDoc>)> = vec![];
                for id in ids.iter().take(128) {
                    let slug = match *id {
                        6001..=6008 => "aurora4",
                        6101..=6108 => "aurora5",
                        _ => "paperemoji",
                    };
                    let source = self.collection(&Shelf::Pack(slug.into()), stars);
                    if let Some(icon) = source
                        .items
                        .into_iter()
                        .find(|d| d.id == *id)
                        .and_then(|d| d.custom)
                    {
                        if let Some((_, list)) = groups.iter_mut().find(|(name, _)| name == slug) {
                            list.push(icon);
                        } else {
                            groups.push((slug.to_owned(), vec![icon]));
                        }
                    }
                }
                if groups.len() == 1 {
                    return self.collection(&Shelf::Pack(groups.remove(0).0), stars);
                }
                return Collection {
                    sources: groups.into_iter().map(|(_, list)| list).collect(),
                    ..Default::default()
                };
            }
            Shelf::Pack(slug) if slug.starts_with("aurora") => {
                let Some(info) = self.sample.iter().find(|v| &v.slug == slug) else {
                    return Collection::default();
                };
                let source = if info.emojis {
                    Shelf::Pack("paperemoji".into())
                } else {
                    Shelf::Recent
                };
                let mut result = stickers::demo::collection(&source, stars);
                let len = result.items.len().max(1);
                result
                    .items
                    .rotate_left(((info.id - 1800) as usize * 3) % len);
                result.items.truncate(8);
                if info.emojis {
                    for (i, v) in result.items.iter_mut().enumerate() {
                        v.id = 6001 + (info.id - 1804) * 100 + i as i64;
                        if let Some(meta) = v.custom.as_mut() {
                            meta.id = v.id;
                            meta.sample = Some(1 + i as i64 + (info.id - 1803) * 8);
                            meta.inline_animation = false;
                        }
                    }
                }
                result.info = Some(info.clone());
                return result;
            }
            _ => stickers::demo::collection(tab, stars),
        };
        let mut data = data;
        if let Some(p) = &mut data.info
            && let Some(v) = self.sample.iter().find(|v| v.id == p.id)
        {
            *p = v.clone();
        }
        data
    }

    pub(in crate::ui::home) fn demo(&mut self, cmd: &PackCmd) -> Result<Reply, String> {
        self.seed();
        match cmd {
            PackCmd::List(q) => {
                return Ok(Reply::PackPage(PackPage {
                    packs: self.list(*q),
                    next: None,
                }));
            }
            PackCmd::Change(pack, action) => {
                let p = self
                    .sample
                    .iter_mut()
                    .find(|v| {
                        v.id == pack.id
                            && v.emojis == pack.emojis
                            && v.slug == pack.slug
                            && v.title == pack.title
                            && action.valid(v)
                    })
                    .ok_or("Набор изменился")?;
                p.archived = *action == PackAction::Archive;
                p.installed = matches!(action, PackAction::Install | PackAction::Restore);
            }
            PackCmd::Order {
                emojis,
                base,
                order,
            } => {
                let current = self.list(PackQuery {
                    emojis: *emojis,
                    ..Default::default()
                });
                if !valid_order(base, order)
                    || current.iter().map(|p| p.id).ne(base.iter().copied())
                {
                    return Err("Список наборов изменился".into());
                }
                let sorted: Vec<_> = order
                    .iter()
                    .map(|id| current.iter().find(|p| p.id == *id).unwrap().clone())
                    .collect();
                for (p, v) in self
                    .sample
                    .iter_mut()
                    .filter(|p| p.emojis == *emojis && p.installed)
                    .zip(sorted)
                {
                    *p = v;
                }
            }
        }
        Ok(Reply::PacksUpdated(0))
    }
}
impl Desk {
    pub(in crate::ui::home) fn preview_packs(&mut self, scene: &str, prefs: &Prefs) {
        self.open_packs(false, prefs);
        match scene {
            "archived-packs" => self.load_packs(PackQuery {
                tab: PackTab::Archive,
                ..Default::default()
            }),
            "popular-packs" => self.load_packs(PackQuery {
                tab: PackTab::Featured,
                ..Default::default()
            }),
            "order-packs" => {
                if let Some(view) = &mut self.packs.view {
                    view.demo_move = true;
                }
            }
            _ => (),
        }
    }
}
