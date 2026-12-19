use super::*;
use std::sync::Arc;

fn raw(p: &Peer, profile: bool) -> Option<&te::PeerColor> {
    let (name, page) = match p {
        Peer::Community(_) => return None,
        Peer::User(u) => match &u.raw {
            te::User::User(v) => (&v.color, &v.profile_color),
            _ => return None,
        },
        Peer::Channel(c) => (&c.raw.color, &c.raw.profile_color),
        Peer::Group(g) => match &g.raw {
            te::Chat::Channel(c) => (&c.color, &c.profile_color),
            _ => return None,
        },
    };
    if profile {
        page.as_ref()
    } else {
        name.as_ref()
    }
}
fn gift(accent: i32, colors: &[i32]) -> PaintStops {
    let tint = accent as u32 & 0xffffff;
    let mut stops = PaintStops::plain(tint);
    for (dst, src) in stops.sample[1..].iter_mut().zip(colors) {
        *dst = *src as u32 & 0xffffff;
    }
    stops
}
fn ink(v: &te::PeerColor) -> PeerInk {
    match v {
        te::PeerColor::Color(c) => PeerInk {
            id: c.color.filter(|&id| id >= 0),
            pattern: c.background_emoji_id.filter(|&id| id != 0),
            gift: None,
        },
        te::PeerColor::Collectible(c) if c.collectible_id != 0 => {
            let day = gift(c.accent_color, &c.colors);
            let night = gift(
                c.dark_accent_color.unwrap_or(c.accent_color),
                c.dark_colors.as_deref().unwrap_or(&c.colors),
            );
            PeerInk {
                id: None,
                pattern: (c.background_emoji_id != 0).then_some(c.background_emoji_id),
                gift: Some(Arc::new(GiftColors {
                    id: c.collectible_id,
                    day,
                    night,
                })),
            }
        }
        _ => PeerInk::default(),
    }
}
pub(super) fn paint(p: &Peer) -> Option<Arc<PeerPaint>> {
    PeerPaint {
        name: raw(p, false).map(ink).unwrap_or_default(),
        profile: raw(p, true).map(ink).unwrap_or_default(),
    }
    .shared()
}
pub(super) fn name(p: &Peer) -> Option<Arc<PeerInk>> {
    let v = ink(raw(p, false)?);
    (!v.empty()).then(|| Arc::new(v))
}

#[cfg(test)]
mod tests {
    use super::*;
    use grammers_client::tl::types as tt;
    #[test]
    fn telegram_colors_keep_zero_palette_and_collectibles_separate() {
        let c = ink(&tt::PeerColor {
            color: Some(0),
            background_emoji_id: Some(0),
        }
        .into());
        assert_eq!(c.id, Some(0));
        assert!(c.pattern.is_none());
        let v = ink(&tt::PeerColorCollectible {
            collectible_id: 1,
            gift_emoji_id: 81,
            background_emoji_id: 82,
            accent_color: 0x123456,
            colors: vec![0xff2200],
            dark_accent_color: Some(0xaabbcc),
            dark_colors: Some(vec![0x334455, 0x112233]),
        }
        .into());
        assert_eq!(v.pattern, Some(82));
        let gift = v.gift.unwrap();
        assert_eq!(gift.day.sample, [0x123456, 0xff2200, 0x123456]);
        assert_eq!(gift.night.sample, [0xaabbcc, 0x334455, 0x112233]);
    }
}
