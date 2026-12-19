use super::*;
use crate::emoji::{entries, find};

fn tile(w: &Window, palette: Option<usize>, i: usize) -> (&'static str, Pos2) {
    let (idx, rect) = w
        .ctx
        .data(|d| d.get_temp::<(usize, Rect)>(Id::unique(("quick-face-slot", palette, i))))
        .expect("tile drawn");
    (entries()[idx].value, rect.center())
}
fn press(w: &mut Window, at: Pos2, button: PointerButton, pressed: bool) {
    w.frame(vec![E::PointerMoved(at)]);
    w.frame(vec![E::PointerButton {
        pos: at,
        pressed,
        button,
        modifiers: Mods::NONE,
    }]);
    w.frame(vec![]);
}
fn search(s: &str) -> Window {
    let mut w = picker_window();
    w.click(pos2(80., 163.));
    w.frame(vec![E::Text(s.into())]);
    w.frame(vec![]);
    w
}
#[test]
fn holding_a_face_opens_choices_without_a_send_and_remembers_it_for_clicks() {
    let mut w = search("лайк");
    let before = w.d.histories[&101].len();
    let base = find("👍").unwrap();
    let (icon, pos) = tile(&w, None, 0);
    assert_eq!(icon, "👍");
    press(&mut w, pos, PointerButton::Primary, true);
    w.time += 0.43;
    w.frame(vec![]);
    w.frame(vec![]);
    let (chosen, slot) = tile(&w, Some(base), 3);
    assert_eq!(chosen, "👍🏽");
    press(&mut w, slot, PointerButton::Primary, false);
    assert!(w.d.draft.text.is_empty() && w.d.local.emoji_tones.is_empty());
    w.click(slot);
    assert_eq!(w.d.draft.text, "👍🏽");
    assert_eq!(w.d.local.preferred_tone(base), Some(base + 3));
    assert_eq!(tile(&w, None, 0).0, "👍🏽");
    w.click(pos);
    assert_eq!(w.d.draft.text, "👍🏽👍🏽");
    press(&mut w, pos, PointerButton::Secondary, true);
    press(&mut w, pos, PointerButton::Secondary, false);
    let reset = tile(&w, Some(base), 0).1;
    w.click(reset);
    assert_eq!(w.d.draft.text, "👍🏽👍🏽👍");
    assert_eq!(tile(&w, None, 0).0, "👍");
    assert_eq!(w.d.local.preferred_tone(base), None);
    assert_eq!(w.d.histories[&101].len(), before);
}
#[test]
fn tone_picker_escape_does_not_close_search_and_keyboard_selects_the_exact_variant() {
    let mut w = search("лайк");
    let base = find("👍").unwrap();
    let before = w.d.histories[&101].len();
    w.key(Key::Enter, Mods::SHIFT);
    w.frame(vec![]);
    assert_eq!(tile(&w, Some(base), 2).0, "👍🏼");
    w.key(Key::Escape, Mods::NONE);
    assert!(w.d.emoji_open && w.d.draft.text.is_empty());
    assert_eq!(tile(&w, None, 0).0, "👍");
    w.key(Key::Enter, Mods::SHIFT);
    w.key(Key::ArrowDown, Mods::NONE);
    w.key(Key::ArrowRight, Mods::NONE);
    w.key(Key::ArrowRight, Mods::NONE);
    w.key(Key::Enter, Mods::NONE);
    assert_eq!(w.d.draft.text, "👍🏼");
    assert_eq!(w.d.local.preferred_tone(base), Some(base + 2));
    assert_eq!(w.d.histories[&101].len(), before);
    assert!(!w.d.emoji_open);
}
#[test]
fn literal_search_preserves_the_requested_variant_even_with_a_different_preference() {
    for icon in ["👍", "👍🏿", "🤝", "🫱🏽‍🫲🏻"] {
        let mut w = picker_window();
        w.d.local.choose_tone(find("👍🏼").unwrap());
        w.d.local.choose_tone(find("🤝🏾").unwrap());
        w.click(pos2(80., 163.));
        w.frame(vec![E::Text(icon.into())]);
        w.frame(vec![]);
        assert_eq!(tile(&w, None, 0).0, icon);
        w.key(Key::Enter, Mods::NONE);
        assert_eq!(w.d.draft.text, icon);
        assert_eq!(w.d.local.preferred_tone(find("👍").unwrap()), find("👍🏼"));
        assert_eq!(w.d.local.preferred_tone(find("🤝").unwrap()), find("🤝🏾"));
    }
}

#[test]
fn two_person_palette_has_a_neutral_row_and_preserves_both_modifiers() {
    let mut w = search("🤝");
    let n = w.d.histories[&101].len();
    let id = find("🤝").unwrap();
    w.key(Key::Enter, Mods::SHIFT);
    w.frame(vec![]);
    let (neutral, reset) = tile(&w, Some(id), 0);
    assert_eq!(neutral, "🤝");
    let (first, a) = tile(&w, Some(id), 1);
    let (last, b) = tile(&w, Some(id), 25);
    assert_eq!((first, last), ("🤝🏻", "🤝🏿"));
    assert!(a.y > reset.y && a.x < b.x && a.y < b.y);
    w.key(Key::ArrowDown, Mods::NONE);
    w.key(Key::ArrowDown, Mods::NONE);
    assert_eq!(w.d.picker.highlighted(), Some(1));
    w.key(Key::ArrowRight, Mods::NONE);
    w.key(Key::ArrowRight, Mods::NONE);
    w.key(Key::Enter, Mods::NONE);
    assert_eq!(w.d.draft.text, "🫱🏻‍🫲🏽");
    assert_eq!(w.d.local.preferred_tone(id), Some(id + 3));
    assert_eq!(w.d.histories[&101].len(), n);
}

#[test]
fn click_beside_the_palette_only_dismisses_it_and_the_grid_keeps_its_scroll_position() {
    let mut w = picker_window();
    let n = w.d.histories[&101].len();
    w.p.smooth = false;
    w.click(pos2(75., 526.));
    let origin = pos2(195., 326.);
    w.frame(vec![
        E::PointerMoved(origin),
        E::MouseWheel {
            delta: vec2(0., -13.),
            unit: MouseWheelUnit::Line,
            source: MouseWheelSource::Wheel,
            phase: TouchPhase::Move,
            modifiers: Mods::NONE,
        },
    ]);
    w.frame(vec![]);
    let y = w.d.picker.scrolled();
    assert!(y > 180.);
    let first = (y / (366. / 9.)).floor() as usize * 9;
    let (id, pos) = (first..first + 63)
        .filter_map(|i| {
            w.ctx.data(|d| {
                d.get_temp::<(usize, Rect)>(Id::unique(("quick-face-slot", None::<usize>, i)))
            })
        })
        .find_map(|(id, r)| {
            (entries()[id].variants == 5 && (240.0..428.0).contains(&r.center().y))
                .then_some((id, r.center()))
        })
        .expect("an emoji with multiple tones");
    press(&mut w, pos, PointerButton::Secondary, true);
    press(&mut w, pos, PointerButton::Secondary, false);
    let (_, p) = tile(&w, Some(id), 2);
    assert_eq!(w.d.picker.scrolled(), 0.);
    w.click(pos2(200., if p.y > 335. { 240. } else { 425. }));
    assert!(w.d.emoji_open && w.d.draft.text.is_empty() && w.d.local.emoji_tones.is_empty());
    assert_eq!(w.d.picker.scrolled(), y);
    assert_eq!(w.d.histories[&101].len(), n);
}
