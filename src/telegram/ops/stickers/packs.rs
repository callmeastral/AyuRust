//! https://core.telegram.org/api/stickers#stickersets
use super::*;
use te::messages as m;
use tf::messages as f;

fn covered(covered: te::StickerSetCovered) -> Pack {
    use te::StickerSetCovered as C;
    pack(match covered {
        C::Covered(v) => v.set,
        C::StickerSetMultiCovered(v) => v.set,
        C::StickerSetFullCovered(v) => v.set,
        C::StickerSetNoCovered(v) => v.set,
    })
}
const PAGE: i32 = 50;

impl Service {
    pub(super) async fn installed_packs(&self, emojis: bool) -> Result<Vec<Pack>> {
        let result = if emojis {
            self.client.invoke(&f::GetEmojiStickers { hash: 0 }).await?
        } else {
            self.client.invoke(&f::GetAllStickers { hash: 0 }).await?
        };
        let m::AllStickers::Stickers(all) = result else {
            bail!("Обновите список наборов");
        };
        let mut out = Vec::with_capacity(all.sets.len());
        let mut seen = std::collections::HashSet::new();
        for raw in all.sets {
            let te::StickerSet::Set(v) = &raw;
            ensure!(
                !v.archived && !v.masks && v.emojis == emojis && v.id != 0 && seen.insert(v.id),
                "Список наборов изменился. Обновите данные"
            );
            let mut p = pack(raw);
            p.installed = true;
            out.push(p);
        }
        Ok(out)
    }
    async fn pack_page(&self, q: PackQuery) -> Result<PackPage> {
        let mut page = PackPage::default();
        let mut seen = std::collections::HashSet::new();
        match q.tab {
            PackTab::Installed => page.packs = self.installed_packs(q.emojis).await?,
            PackTab::Archive => {
                let m::ArchivedStickers::Stickers(v) = self
                    .client
                    .invoke(&f::GetArchivedStickers {
                        emojis: q.emojis,
                        masks: false,
                        offset_id: q.cursor,
                        limit: PAGE,
                    })
                    .await?;
                let more = v.sets.len() >= PAGE as usize;
                for row in v.sets {
                    let mut p = covered(row);
                    if p.emojis != q.emojis || p.id == 0 || p.id == q.cursor || !seen.insert(p.id) {
                        continue;
                    }
                    p.archived = true;
                    p.installed = false;
                    page.packs.push(p);
                }
                if more {
                    page.next = page.packs.last().map(|v| v.id);
                }
            }
            PackTab::Featured => {
                let list = if q.emojis {
                    self.client
                        .invoke(&f::GetFeaturedEmojiStickers { hash: 0 })
                        .await?
                } else {
                    self.client
                        .invoke(&f::GetFeaturedStickers { hash: 0 })
                        .await?
                };
                if let m::FeaturedStickers::Stickers(sets) = list {
                    page.packs = sets
                        .sets
                        .into_iter()
                        .map(covered)
                        .filter(|p| p.id != 0 && p.emojis == q.emojis && seen.insert(p.id))
                        .collect();
                }
            }
        }
        Ok(page)
    }
    pub(in crate::telegram::ops) async fn pack_action(
        &self,
        expected: Pack,
        operation: PackAction,
    ) -> Result<usize> {
        ensure!(operation.valid(&expected), "Проверьте выбранный набор");
        let m::StickerSet::Set(raw) = self
            .client
            .invoke(&f::GetStickerSet {
                stickerset: by_name(expected.slug.clone())?,
                hash: 0,
            })
            .await?
        else {
            bail!("Обновите список наборов");
        };
        let te::StickerSet::Set(set) = raw.set;
        ensure!(
            !set.masks
                && set.id == expected.id
                && set.emojis == expected.emojis
                && set.title == expected.title
                && set.short_name.eq_ignore_ascii_case(&expected.slug)
                && set.archived == expected.archived
                && (set.installed_date.is_some() && !set.archived) == expected.installed,
            "Набор уже изменился. Обновите данные"
        );
        let stickerset: te::InputStickerSet = tt::InputStickerSetId {
            id: set.id,
            access_hash: set.access_hash,
        }
        .into();
        match operation {
            PackAction::Install | PackAction::Restore => {
                let v = self
                    .client
                    .invoke(&f::InstallStickerSet {
                        stickerset,
                        archived: false,
                    })
                    .await?;
                if let m::StickerSetInstallResult::Archive(a) = v {
                    return Ok(a.sets.len());
                }
            }
            PackAction::Archive => {
                ensure!(
                    self.client
                        .invoke(&f::ToggleStickerSets {
                            uninstall: false,
                            archive: true,
                            unarchive: false,
                            stickersets: vec![stickerset]
                        })
                        .await?,
                    "Не удалось архивировать набор"
                );
            }
            PackAction::Remove => ensure!(
                self.client
                    .invoke(&f::UninstallStickerSet { stickerset })
                    .await?,
                "Не удалось удалить набор"
            ),
        }
        Ok(0)
    }
    pub(in crate::telegram::ops) async fn manage_packs(&self, cmd: PackCmd) -> Result<Reply> {
        let displaced = match cmd {
            PackCmd::List(q) => return Ok(Reply::PackPage(self.pack_page(q).await?)),
            PackCmd::Order {
                emojis,
                base,
                order,
            } => {
                ensure!(valid_order(&base, &order), "Проверьте порядок наборов");
                let current = self
                    .installed_packs(emojis)
                    .await?
                    .into_iter()
                    .map(|p| p.id)
                    .collect::<Vec<_>>();
                if current == order {
                    return Ok(Reply::PacksUpdated(0));
                }
                ensure!(
                    current == base,
                    "Список изменился на другом устройстве. Обновите данные"
                );
                ensure!(
                    self.client
                        .invoke(&f::ReorderStickerSets {
                            masks: false,
                            emojis,
                            order
                        })
                        .await?,
                    "Не удалось изменить порядок"
                );
                0
            }
            PackCmd::Change(pack, operation) => self.pack_action(pack, operation).await?,
        };
        Ok(Reply::PacksUpdated(displaced))
    }
}

impl grammers_client::media::Downloadable for PackThumb {
    fn to_raw_input_location(&self) -> Option<te::InputFileLocation> {
        Some(
            tt::InputStickerSetThumb {
                stickerset: tt::InputStickerSetId {
                    id: self.id,
                    access_hash: self.hash,
                }
                .into(),
                thumb_version: self.version,
            }
            .into(),
        )
    }
    fn dc_id(&self) -> Option<i32> {
        Some(self.dc)
    }
}
impl Service {
    pub(in crate::telegram::ops) async fn pack_cover(&self, thumb: PackThumb) -> Result<Reply> {
        let data = self.collect(&thumb, 512 * 1024).await?;
        let cover = tokio::task::spawn_blocking(move || {
            if crate::video::valid_sticker(&data) {
                crate::video::sticker_cover(&data)
            } else {
                super::super::decode(&data, 112)
            }
        })
        .await??;
        Ok(Reply::Picture(ImageKey::Pack(thumb), cover))
    }
}
