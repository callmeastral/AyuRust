//! Shared, server-side chat themes. A local palette never sends a request.
use super::*;
use std::time::Instant;

#[derive(Default)]
pub(super) struct Catalog {
    hash: i64,
    refreshed: Option<Instant>,
    items: Arc<Vec<SharedTheme>>,
}
fn rgb(v: i32) -> u32 {
    (v as u32) & 0xff_ffff
}
fn palette(v: tt::ThemeSettings) -> SharedColors {
    let wallpaper = match v.wallpaper {
        Some(te::WallPaper::Paper(p)) => p.settings,
        Some(te::WallPaper::NoFile(p)) => p.settings,
        None => None,
    };
    let mut out = SharedColors {
        accent: rgb(v.accent_color),
        outgoing: v
            .message_colors
            .unwrap_or_default()
            .into_iter()
            .map(rgb)
            .take(4)
            .collect(),
        ..Default::default()
    };
    if out.outgoing.is_empty()
        && let Some(c) = v.outbox_accent_color
    {
        out.outgoing.push(rgb(c));
    }
    if let Some(te::WallPaperSettings::Settings(s)) = wallpaper {
        out.rotation = s.rotation.unwrap_or(0).rem_euclid(360);
        out.intensity = s.intensity.unwrap_or(0).clamp(-100, 100);
        out.paper = [
            s.background_color,
            s.second_background_color,
            s.third_background_color,
            s.fourth_background_color,
        ]
        .into_iter()
        .flatten()
        .map(rgb)
        .collect();
    }
    out
}
fn design(key: SharedKey, title: String, settings: Vec<te::ThemeSettings>) -> SharedTheme {
    let mut v = SharedTheme {
        key,
        title: title.chars().take(72).collect(),
        ..Default::default()
    };
    for te::ThemeSettings::Settings(s) in settings {
        let target = match s.base_theme {
            te::BaseTheme::Night | te::BaseTheme::Tinted => &mut v.night,
            _ => &mut v.day,
        };
        target.get_or_insert_with(|| palette(s));
    }
    v
}
fn emoji(v: Option<String>) -> SharedKey {
    v.filter(|s| !s.trim().is_empty())
        .map_or(SharedKey::Plain, SharedKey::Emoji)
}
fn collect(themes: Vec<te::Theme>) -> Vec<SharedTheme> {
    let mut seen = std::collections::HashSet::new();
    themes
        .into_iter()
        .filter_map(|te::Theme::Theme(t)| {
            let name = t.emoticon?;
            if name.trim().is_empty()
                || name.len() > 96
                || name.chars().any(char::is_control)
                || !seen.insert(name.clone())
            {
                return None;
            }
            let v = design(SharedKey::Emoji(name), t.title, t.settings?);
            v.colors(false)?;
            Some(v)
        })
        .take(128)
        .collect()
}
fn current(page: &mut ThemePage, theme: Option<te::ChatTheme>) {
    page.current = match theme {
        None => SharedKey::Plain,
        Some(te::ChatTheme::Theme(t)) => emoji(Some(t.emoticon)),
        Some(te::ChatTheme::UniqueGift(g)) => {
            let te::StarGift::Unique(gift) = g.gift else {
                page.allowed = false;
                return;
            };
            let key = SharedKey::Gift(gift.slug);
            page.gift = Some(Box::new(design(key.clone(), gift.title, g.theme_settings)));
            key
        }
    }
}
fn input(choice: &SharedKey) -> Result<te::InputChatTheme> {
    match choice {
        SharedKey::Plain => Ok(te::InputChatTheme::Empty),
        SharedKey::Emoji(s) if !s.trim().is_empty() && s.len() <= 96 => Ok(tt::InputChatTheme {
            emoticon: s.clone(),
        }
        .into()),
        _ => bail!("Выберите обычную тему из списка Telegram"),
    }
}
impl Service {
    async fn theme_catalog(&self, refresh: bool) -> Result<Arc<Vec<SharedTheme>>> {
        let mut saved = self.theme_cache.lock().await;
        if !refresh
            && saved
                .refreshed
                .is_some_and(|t| t.elapsed() < Duration::from_secs(1800))
        {
            return Ok(saved.items.clone());
        }
        let raw = self
            .client
            .invoke(&tf::account::GetChatThemes { hash: saved.hash })
            .await?;
        if let te::account::Themes::Themes(v) = raw {
            saved.items = Arc::new(collect(v.themes));
            saved.hash = v.hash;
        }
        saved.refreshed = Some(Instant::now());
        Ok(saved.items.clone())
    }
    pub(super) async fn chat_themes(&self, chat: ChatId, browse: bool) -> Result<ThemePage> {
        let p = self.peer(chat).await?;
        ensure!(
            p.id != self.me.id,
            "В Избранном можно менять локальное оформление"
        );
        let mut page = ThemePage {
            chat,
            ..Default::default()
        };
        match p.id.kind() {
            PeerKind::User => {
                let te::users::UserFull::Full(v) = self
                    .client
                    .invoke(&tf::users::GetFullUser { id: p.into() })
                    .await?;
                let te::UserFull::Full(u) = v.full_user;
                ensure!(u.id == chat, "Собеседник изменился");
                page.allowed=v.users.iter().any(|v|matches!(v,te::User::User(v) if v.id==chat && !v.deleted && !v.bot && !v.is_self));
                page.wall = RoomPaper {
                    current: u.wallpaper.as_ref().and_then(convert::wallpaper),
                    overridden: u.wallpaper_overridden,
                    role: if page.allowed {
                        PaperRole::User {
                            premium: self.premium,
                        }
                    } else {
                        PaperRole::View
                    },
                };
                current(&mut page, u.theme);
            }
            _ => {
                let te::messages::ChatFull::Full(v) = if p.id.kind() == PeerKind::Channel {
                    self.client
                        .invoke(&tf::channels::GetFullChannel { channel: p.into() })
                        .await?
                } else {
                    self.client
                        .invoke(&tf::messages::GetFullChat {
                            chat_id: p.id.bare_id().context("Нет ID группы")?,
                        })
                        .await?
                };
                page.allowed = v
                    .chats
                    .into_iter()
                    .map(|ch| convert::peer(&Peer::from_raw(&self.client, ch)))
                    .any(|ch| ch.id == chat && ch.can_manage && !ch.left);
                let (id, theme) = match v.full_chat {
                    te::ChatFull::Full(g) => (g.id, g.theme_emoticon),
                    te::ChatFull::ChannelFull(g) => {
                        page.wall.current = g.wallpaper.as_ref().and_then(convert::wallpaper);
                        if page.allowed {
                            page.wall.role = PaperRole::Channel;
                        }
                        (g.id, g.theme_emoticon)
                    }
                    _ => bail!("Тема этого чата недоступна"),
                };
                ensure!(Some(id) == p.id.bare_id(), "Чат изменился");
                page.current = emoji(theme);
            }
        }
        if browse
            || matches!(page.current, SharedKey::Emoji(_))
            || matches!(
                page.wall.current.as_ref().map(|v| &v.source),
                Some(PaperSource::Channel(_))
            )
        {
            page.themes = self.theme_catalog(browse).await?;
        }
        Ok(page)
    }
    pub(super) async fn apply_theme(&self, change: ThemeChange) -> Result<Reply> {
        let mut page = self.chat_themes(change.chat, true).await?;
        ensure!(page.allowed, "Нет права на изменение темы чата");
        if page.current == change.next {
            return Ok(Reply::ThemePage(Box::new(page)));
        }
        ensure!(
            change.valid(&page),
            "Тема или список уже изменились. Обновите данные"
        );
        let theme = input(&change.next)?;
        self.client
            .invoke(&tf::messages::SetChatTheme {
                peer: self.peer(change.chat).await?.into(),
                theme,
            })
            .await?;
        page.current = change.next;
        page.gift = None;
        Ok(Reply::ThemePage(Box::new(page)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn settings(base_theme: te::BaseTheme, accent: i32) -> te::ThemeSettings {
        tt::ThemeSettings {
            message_colors_animated: false,
            base_theme,
            accent_color: accent,
            outbox_accent_color: None,
            message_colors: Some(vec![-1, 0xffaa11]),
            wallpaper: Some(
                tt::WallPaperNoFile {
                    id: 1,
                    default: false,
                    dark: false,
                    settings: Some(
                        tt::WallPaperSettings {
                            blur: false,
                            motion: false,
                            background_color: Some(0),
                            second_background_color: Some(-1),
                            third_background_color: None,
                            fourth_background_color: None,
                            intensity: Some(-144),
                            rotation: Some(-45),
                            emoticon: None,
                        }
                        .into(),
                    ),
                }
                .into(),
            ),
        }
        .into()
    }
    #[test]
    fn signed_rgb_converts_and_day_and_night_are_independent() {
        let v = design(
            SharedKey::Emoji("🌿".into()),
            "Лес".into(),
            vec![
                settings(te::BaseTheme::Classic, 13),
                settings(te::BaseTheme::Tinted, -1),
            ],
        );
        let dark = v.colors(true).unwrap();
        assert_eq!(v.colors(false).unwrap().accent, 13);
        assert_eq!(dark.accent, 0xffffff);
        assert_eq!(dark.outgoing, vec![0xffffff, 0xffaa11]);
        assert_eq!(dark.paper, vec![0, 0xffffff]);
        assert_eq!(dark.rotation, 315);
        assert_eq!(dark.intensity, -100);
    }
    #[test]
    fn apply_requires_matching_peer_rights_base_and_server_option() {
        let key = SharedKey::Emoji("🌿".into());
        let mut page = ThemePage {
            chat: 401,
            allowed: true,
            themes: Arc::new(vec![design(
                key.clone(),
                "Лес".into(),
                vec![settings(te::BaseTheme::Day, 3)],
            )]),
            ..Default::default()
        };
        assert!(page.change(SharedKey::Plain).is_none());
        assert!(page.change(SharedKey::Gift("plume".into())).is_none());
        assert!(page.change(SharedKey::Emoji("💥".into())).is_none());
        let change = page.change(key.clone()).unwrap();
        assert!(change.valid(&page));
        page.chat += 1;
        assert!(!change.valid(&page));
        page.chat -= 1;
        page.allowed = false;
        assert!(!change.valid(&page));
        page.allowed = true;
        page.current = key.clone();
        assert!(!change.valid(&page));
        assert!(matches!(input(&key), Ok(te::InputChatTheme::Theme(_))));
        assert!(matches!(
            input(&SharedKey::Plain),
            Ok(te::InputChatTheme::Empty)
        ));
        assert!(input(&SharedKey::Gift("owned".into())).is_err());
    }
}
