use super::*;
use std::sync::Arc;
fn catalog() -> Vec<SharedTheme> {
    [
        (
            "🌸",
            "Сакура",
            0xcb5088,
            0xfac5dd,
            0xd7caff,
            0x512748,
            0x3d205a,
        ),
        (
            "🌊",
            "Лагуна",
            0x008fc1,
            0x9ddded,
            0x8af3ca,
            0x064159,
            0x064a45,
        ),
        (
            "🌌",
            "Млечный путь",
            0x7059ca,
            0xc8c1f8,
            0x9fd2ec,
            0x2c2149,
            0x163750,
        ),
        (
            "🍂",
            "Клёны",
            0xe97323,
            0xffdb96,
            0xf4a091,
            0x5f3024,
            0x522037,
        ),
        (
            "🌿", "Лес", 0x30a46a, 0xa2eebd, 0xd4e7ac, 0x195038, 0x193c46,
        ),
        (
            "🦋",
            "Синий морфо",
            0x317ad4,
            0x98ccff,
            0xd0a4ef,
            0x142e63,
            0x491a55,
        ),
        (
            "💎", "Лёд", 0x518acc, 0xb0ecff, 0xbabcf3, 0x17506b, 0x1b2a66,
        ),
        (
            "🍇",
            "Виноград",
            0x964bbe,
            0xdeb4fa,
            0xebaab1,
            0x4c205c,
            0x702543,
        ),
        (
            "🏜", "Дюны", 0xc27831, 0xfce2a3, 0xdfc3ac, 0x553614, 0x4d2f35,
        ),
        (
            "🎧", "Ритм", 0x6364da, 0xb6c6eb, 0xf3d8fc, 0x21385c, 0x573568,
        ),
        (
            "🍒",
            "Вишня",
            0xde495f,
            0xffccbb,
            0xf199bd,
            0x671d37,
            0x592141,
        ),
    ]
    .into_iter()
    .map(|(emoji, title, accent, a, b, c, d)| SharedTheme {
        key: SharedKey::Emoji(emoji.into()),
        title: title.into(),
        day: Some(SharedColors {
            accent,
            outgoing: vec![a, b],
            paper: vec![a, 0xfdf4ed, b, 0xf6ffff],
            rotation: 20,
            intensity: 62,
        }),
        night: Some(SharedColors {
            accent,
            outgoing: vec![accent, d],
            paper: vec![c, 0x111623, d, 0x0e162a],
            rotation: 20,
            intensity: 28,
        }),
    })
    .collect()
}
impl Desk {
    pub(in crate::ui::home) fn demo_themes(
        &self,
        chat: ChatId,
        apply: Option<&ThemeChange>,
    ) -> Result<Reply, String> {
        let mut page = self
            .studio
            .shared
            .cache
            .get(&chat)
            .map(|v| v.page.clone())
            .unwrap_or_else(|| {
                Box::new(ThemePage {
                    chat,
                    allowed: self
                        .chats
                        .get(&chat)
                        .is_some_and(|c| c.kind == Kind::User || c.can_manage),
                    themes: Arc::new(catalog()),
                    ..Default::default()
                })
            });
        if let Some(change) = apply {
            if !change.valid(&page) {
                return Err("Тема изменилась".into());
            }
            page.current = change.next.clone();
        }
        Ok(Reply::ThemePage(page))
    }
    pub(in crate::ui::home) fn preview_theme(&mut self, scene: &str, prefs: &Prefs) {
        let Some(chat) = self.active else {
            return;
        };
        let Ok(Reply::ThemePage(mut page)) = self.demo_themes(chat, None) else {
            return;
        };
        page.current = page.themes[2].key.clone();
        if matches!(scene, "themes" | "themes-confirm") {
            let mut edit = Picker::new(chat, prefs.dark);
            edit.selected = page.themes[0].key.clone();
            edit.confirming = scene == "themes-confirm";
            self.studio.shared.picker = Some(edit);
            self.sheet = Sheet::SharedTheme(chat);
        }
        self.studio.shared.put(page);
    }
}
