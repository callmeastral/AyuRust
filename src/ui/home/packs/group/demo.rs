use super::*;
impl Manager {
    fn demo_group_page(&mut self, chat: ChatId) -> GroupSets {
        self.seed();
        let item = |id| self.sample.iter().find(|v| v.id == id).cloned();
        self.group
            .demo
            .entry(chat)
            .or_insert_with(|| GroupSets {
                chat,
                can_manage: true,
                set_stickers: true,
                level: 7,
                needed: 4,
                stickers: item(1600),
                emoji: item(1700),
                ..Default::default()
            })
            .clone()
    }
}
impl Desk {
    pub(in crate::ui::home) fn demo_attached(&mut self, key: AttachedSet) -> Result<Reply, String> {
        if !self.can_view_sets(key.chat) {
            return Err("Набор группы недоступен".into());
        }
        let page = self.packs.demo_group_page(key.chat);
        let p = page
            .get(key.emojis)
            .filter(|v| v.id == key.id)
            .ok_or("Набор больше не назначен")?;
        let mut data = self
            .packs
            .collection(&Shelf::Pack(p.slug.clone()), &self.stickers.demo_favorites);
        data.attached = Some(key);
        Ok(Reply::Stickers(data))
    }
    pub(in crate::ui::home) fn demo_group_command(
        &mut self,
        cmd: &GroupSetCmd,
    ) -> Result<Reply, String> {
        if !self.can_view_sets(cmd.chat) {
            return Err("Группа недоступна".into());
        }
        let mut page = self.packs.demo_group_page(cmd.chat);
        page.can_manage = self.chats[&cmd.chat].can_manage;
        match &cmd.action {
            GroupSetAction::Load => {
                if page.editable(cmd.emojis, false) {
                    page.choices = self.packs.list(PackQuery {
                        emojis: cmd.emojis,
                        ..Default::default()
                    });
                }
            }
            GroupSetAction::Inspect { slug, .. } => {
                let name = self
                    .packs
                    .sample
                    .iter()
                    .find(|p| p.slug.eq_ignore_ascii_case(slug) && p.emojis == cmd.emojis)
                    .ok_or("Проверьте имя и тип набора")?
                    .slug
                    .clone();
                return Ok(Reply::Stickers(
                    self.packs
                        .collection(&Shelf::Pack(name), &self.stickers.demo_favorites),
                ));
            }
            GroupSetAction::Apply { next, .. } => {
                if !cmd.valid(&page) {
                    return Err("Данные группы изменились".into());
                }
                if cmd.emojis {
                    page.emoji = next.clone()
                } else {
                    page.stickers = next.clone()
                }
                self.packs.group.demo.insert(cmd.chat, page.clone());
            }
        }
        Ok(Reply::GroupSets(Box::new(page)))
    }
    pub(in crate::ui::home) fn demo_group_editor(&mut self, scene: &str, prefs: &Prefs) {
        self.select(-201);
        let chat = -201;
        let emojis = matches!(scene, "group-emoji" | "group-set-level" | "group-set-use");
        if scene == "group-set-level" {
            let mut sample = self.packs.demo_group_page(chat);
            sample.level = 2;
            sample.emoji = None;
            self.packs.group.demo.insert(chat, sample);
        }
        if scene == "group-set-use" {
            if let Some(key) = self.packs.demo_group_page(chat).selected(true) {
                self.open_shelf(Shelf::Attached(key));
            }
            return;
        }
        let mut edit = Editor::new(chat, emojis);
        if let Ok(Reply::GroupSets(page)) =
            self.demo_group_command(&edit.command(GroupSetAction::Load))
        {
            edit.page = Some(page);
        }
        self.sheet = Sheet::GroupSets(chat);
        self.packs.group.editor = Some(edit);
        match scene {
            "group-set-apply" => {
                self.group_action(chat, Action::Inspect("paper1".into(), None), prefs)
            }
            "group-set-remove" => self.group_action(chat, Action::Remove, prefs),
            _ => (),
        }
    }
}
