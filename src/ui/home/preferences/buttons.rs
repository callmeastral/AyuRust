use super::*;
use crate::settings::Buttons;

impl Desk {
    pub(super) fn button_form(&mut self, f: &mut Form, p: &mut Prefs) {
        if f.action(Icon::Hash, "Горячие клавиши", false) {
            self.sheet = Sheet::Shortcuts;
        }
        f.divider();
        let b = &mut p.buttons;
        f.header("Боковая панель");
        f.switch(
            "Показывать панель",
            "В широком окне слева от списка чатов",
            &mut b.rail,
        );
        f.note("Перетащите строку за значок слева или нажмите стрелки. В узком окне выбранные кнопки появятся в главном меню.");
        shortcut_list(f, b);
        f.divider();
        f.switch(
            "Быстрая смена темы",
            &p.hotkeys
                .tip(Hotkey::Theme, "Тёмная и светлая темы · Ctrl+Shift+L"),
            &mut b.theme,
        );
        f.switch(
            "Кнопка режима стримера",
            &p.hotkeys
                .tip(Hotkey::Streamer, "Скрывать переписку · Ctrl+Shift+S"),
            &mut b.streamer,
        );
        #[cfg(windows)]
        f.switch(
            "Режим стримера в трее",
            "В меню значка AyuRust",
            &mut b.tray_streamer,
        );
        if f.action(Icon::Refresh, "Вернуть исходную панель", false) {
            let defaults = Buttons::default();
            b.shortcuts = defaults.shortcuts;
            b.rail = true;
            b.theme = true;
            b.streamer = true;
            b.tray_streamer = true;
        }
        f.divider();
        f.header("Поле ввода");
        f.switch("Кнопка вложений", "", &mut p.show_attach);
        f.switch(
            "Меню скрепки",
            "При отключении откроется выбор файлов",
            &mut b.attach_popup,
        );
        f.switch("Кнопка эмодзи", "", &mut p.show_emojis);
        f.switch(
            "Кнопка микрофона",
            "При пустом поле ввода",
            &mut b.microphone,
        );
        f.switch(
            "Команды бота",
            "Если включены подсказки при вводе",
            &mut b.commands,
        );
        f.switch(
            "Поиск через бота",
            &p.hotkeys
                .tip(Hotkey::Inline, "Кнопка рядом с запросом · Ctrl+Пробел"),
            &mut b.inline,
        );
        f.divider();
        f.header("Контекстное меню");
        f.note("Выберите «С Shift», чтобы показывать пункт только при нажатой клавише Shift.");
        f.show_when("Панель реакций", &mut b.reaction_menu);
        f.show_when("Активность сообщения", &mut b.activity);
        f.show_when("Сообщения автора", &mut b.author);
        f.show_when("Права участника", &mut b.moderator);
        f.show_when("В «Избранное»", &mut b.save);
        f.show_when("Перевод сообщения", &mut b.translate);
        f.show_when("Снимок сообщения", &mut b.shot);
        f.show_when("Данные сообщения", &mut p.show_details);
        f.show_when("Повторить в черновике", &mut p.show_repeat);
        f.show_when("Скрыть сообщение", &mut p.show_hide);
        f.show_when("Добавить фильтр", &mut p.show_filter);
    }
}

fn shortcut_list(f: &mut Form, b: &mut Buttons) {
    let top = f.y;
    let t = f.t;
    let mut movement = None;
    let count = b.shortcuts.len();
    for (i, (key, enabled)) in b.shortcuts.iter_mut().enumerate() {
        let key = *key;
        let r = f.row(42.);
        f.mark(key.label(), r);
        let grip = centered(r.left_center() + vec2(9., 0.), 28., 40.);
        let id = f.ui.scope_id().with(("move-pin", key));
        let drag =
            f.ui.interact(grip, id, Sense::drag())
                .on_hover_cursor(CursorIcon::Grab)
                .on_hover_text("Перетащите строку");
        let p = f.ui.painter();
        let pressed = drag.dragged();
        if pressed || f.ui.rect_contains_pointer(r) {
            p.rect_filled(
                r.expand2(vec2(8., 0.)),
                10,
                if pressed { t.selected } else { t.hover },
            );
        }
        if pressed {
            f.ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
            if let Some(pos) = drag.interact_pointer_pos() {
                let to = (((pos.y - top) / 47.).floor() as usize).min(count - 1);
                if i != to {
                    movement = Some((i, to));
                }
            }
        }
        for x in [-2.6, 2.6] {
            for y in [-5., 0., 5.] {
                p.circle_filled(grip.center() + vec2(x, y), 1.3, t.dim);
            }
        }
        let start = r.left_center() + vec2(40., 0.);
        icon(
            p,
            key.glyph(),
            start,
            18.,
            if *enabled { t.accent } else { t.dim },
        );
        let body = xy(r.left() + 23., r.top(), r.width() - 159., r.height());
        line(
            p,
            start + vec2(20., 0.),
            body.width() - 40.,
            key.label(),
            normal(14.2),
            if *enabled { t.text } else { t.dim },
        );
        if hit(f.ui, ("toggle-pin", key), body)
            .on_hover_text(key.label())
            .clicked()
        {
            *enabled = !*enabled;
        }
        let end = r.right_center();
        if i > 0
            && icon_button(
                f.ui,
                ("raise-pin", key),
                end - vec2(111., 0.),
                Icon::Up,
                "Переместить выше",
                t,
            )
            .clicked()
        {
            movement = Some((i, i - 1));
        }
        if i + 1 < count
            && icon_button(
                f.ui,
                ("lower-pin", key),
                end - vec2(73., 0.),
                Icon::Down,
                "Переместить ниже",
                t,
            )
            .clicked()
        {
            movement = Some((i, i + 1));
        }
        toggle(
            f.ui,
            ("pin-shown", key),
            centered(end - vec2(24., 0.), 48., 38.),
            enabled,
            t,
        );
    }
    if let Some((from, to)) = movement {
        b.move_to(from, to);
        f.ui.ctx().request_repaint();
    }
}
