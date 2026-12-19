//! One-time registration for local builds that have no developer identity.
use super::*;

const PORTAL: &str = "https://my.telegram.org/apps";

impl Access {
    pub(in crate::ui) fn first_run(&mut self) {
        self.step = Step::Registration;
        self.focus_next = true;
        self.expanded = false;
    }

    fn finish_registration(&mut self, phone: bool) -> UserAction {
        if self.wait.active() {
            return UserAction::None;
        }
        match Keys::parse(&self.api_id, &self.hash, &self.proxy) {
            Err(msg) => {
                self.error = msg.into();
                UserAction::None
            }
            Ok(keys) => {
                self.by_phone = phone;
                self.set_keys(&keys);
                self.reset(String::new());
                if phone {
                    UserAction::None
                } else {
                    UserAction::Connect(keys, Login::Qr)
                }
            }
        }
    }

    fn portal(&mut self, ui: &Ui, area: Rect, t: Theme) {
        if button(ui, "portal", area, "Открыть my.telegram.org/apps", false, t).clicked()
            && webbrowser::open(PORTAL).is_err()
        {
            self.error = "Перейдите на my.telegram.org/apps в браузере".into();
        }
    }

    pub(super) fn registration_help(&mut self, ui: &Ui, area: Rect, t: Theme) -> f32 {
        let p = ui.painter();
        let x = area.left();
        let w = area.width();
        let h = area.height();
        let mut y = area.top();
        for (i, (title, detail)) in [
            ("Войдите на сайте Telegram", "На my.telegram.org укажите номер. Введите код на сайте и откройте API development tools."),
            ("Создайте приложение", "App title — например, My Desktop.\nShort name — MyDesktop21.\nPlatform — Desktop. URL можно пропустить. После проверки условий нажмите Create application."),
            ("Вернитесь в AyuRust", "Перенесите API ID и API hash в два поля. Никому не отправляйте API hash или код входа."),
        ].into_iter().enumerate() {
            let at = pos2(x + 13., y + 12.);
            p.circle_filled(at, 12., t.selected);
            text(p,at,Align2::CENTER_CENTER,i+1,bold(13.),t.accent);
            let start = x + 35.;
            text(p,pos2(start,y+11.),Align2::LEFT_CENTER,title,bold(14.),t.text);
            y += 25.;
            let body = p.layout(detail.into(), normal(13.5), t.soft, w-35.);
            let height = body.size().y;
            p.galley(pos2(start,y),body,t.soft);
            y += height + 15.;
        }
        y = error_label(p, x, y, w, &self.error, t);
        self.portal(ui, xy(x, y, w, h), t);
        y += h + 10.;
        if button(
            ui,
            "back-to-setup",
            xy(x, y, w, h),
            "К настройке AyuRust",
            true,
            t,
        )
        .clicked()
            || ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
        {
            self.error.clear();
            self.first_run();
        }
        y + h + 8.
    }

    pub(super) fn registration(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        wait: Option<&str>,
        t: Theme,
    ) -> (f32, UserAction) {
        let p = ui.painter().clone();
        let mut y = area.top();
        let x = area.left();
        let w = area.width();
        let h = area.height();
        let row = h + 11.;
        self.portal(ui, area, t);
        y += h + 3.;
        let help = xy(x, y, w, 33.);
        let hint = hit(ui, "app-help", help).on_hover_text("Как заполнить форму Telegram · F1");
        if hint.hovered() {
            p.rect_filled(help, 9, t.hover);
        }
        text(
            &p,
            help.center(),
            Align2::CENTER_CENTER,
            "Как получить API ID и API hash?",
            normal(13.5),
            t.accent,
        );
        if hint.clicked() || ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F1)) {
            self.error.clear();
            self.step = Step::RegistrationHelp;
            return (help.bottom(), UserAction::None);
        }
        y += help.height() + 9.;
        let id = field(
            ui,
            "app-id",
            xy(x, y, w, h),
            &mut self.api_id,
            "API ID",
            false,
            t,
        );
        if std::mem::take(&mut self.focus_next) {
            id.request_focus()
        }
        y += row;
        let hash = field(
            ui,
            "app-hash",
            xy(x, y, w, h),
            &mut self.hash,
            "API hash",
            true,
            t,
        );
        let enter = retry::enter(ui);
        if id.lost_focus() && enter {
            hash.request_focus();
        }
        y += row;
        if self.show_proxy {
            field(
                ui,
                "app-proxy",
                xy(x, y, w, h),
                &mut self.proxy,
                "socks5://адрес:порт",
                true,
                t,
            );
            y += row;
        }
        let note = xy(x, y, w, 24.);
        icon(
            &p,
            Icon::Lock,
            note.left_center() + vec2(8., 0.),
            15.,
            t.dim,
        );
        text(
            &p,
            note.left_center() + vec2(21., 0.),
            Align2::LEFT_CENTER,
            "Хранится на этом компьютере",
            normal(12.5),
            t.soft,
        );
        let proxy = xy(note.right() - 85., y, 85., 24.);
        if hit(ui, "app-toggle-proxy", proxy).clicked() {
            self.show_proxy = !self.show_proxy;
            if !self.show_proxy {
                self.proxy.zeroize()
            }
        }
        text(
            &p,
            proxy.right_center(),
            Align2::RIGHT_CENTER,
            if self.show_proxy {
                "Без прокси"
            } else {
                "Прокси"
            },
            normal(13.),
            t.accent,
        );
        y += 38.;
        y = error_label(&p, x, y, w, &self.error, t);
        let qr = retry::control(
            ui,
            "app-qr",
            xy(x, y, w, h + 2.),
            "Показать QR-код",
            wait,
            t,
        ) || enter && hash.lost_focus();
        y += row + 2.;
        let phone = button(
            ui,
            "app-phone",
            xy(x, y, w, h),
            "Войти по номеру телефона",
            false,
            t,
        )
        .clicked();
        y += row;
        let demo = xy(x, y, w, 31.);
        let open = hit(ui, "demo", demo);
        text(
            &p,
            demo.center(),
            Align2::CENTER_CENTER,
            "Открыть демо без входа",
            normal(13.),
            if open.hovered() { t.accent } else { t.soft },
        );
        y += 39.;
        let action = if open.clicked() {
            UserAction::Demo
        } else if phone || qr {
            self.finish_registration(phone)
        } else {
            UserAction::None
        };
        (y, action)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn registration_is_separate_from_both_login_methods() {
        for phone in [true, false] {
            let mut a = Access::default();
            a.first_run();
            assert!(matches!(a.finish_registration(phone), UserAction::None));
            assert!(matches!(a.step, Step::Registration));
            assert!(!a.error.is_empty());
            a.api_id = " 10000 ".into();
            a.hash = "e".repeat(32);
            let action = a.finish_registration(phone);
            assert_eq!(a.api_id, "10000");
            assert!(a.error.is_empty() && matches!(a.step, Step::Setup));
            if phone {
                assert!(matches!(action, UserAction::None));
                a.phone = "+1 202 555 0101".into();
                assert!(
                    matches!(a.action(),UserAction::Connect(k,Login::Phone(p)) if k.id==10000&&p.as_str()=="+12025550101")
                );
            } else {
                assert!(matches!(action,UserAction::Connect(k,Login::Qr) if k.id==10000));
            }
        }
    }
}
