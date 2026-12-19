use super::*;

#[derive(Default)]
pub(in crate::ui::home) struct Picker {
    chat: Option<ChatId>,
    topic: Option<MsgId>,
    choices: Vec<String>,
    at: usize,
    size: WebSize,
    above: bool,
    waiting: Option<Ticket>,
    error: String,
    media: MessageMedia,
    texture: Option<TextureHandle>,
}
impl Picker {
    fn url(&self) -> Option<&str> {
        self.choices.get(self.at).map(String::as_str)
    }
    pub(super) fn update(&mut self, event: &WebRefresh) {
        if event.channel.is_some()
            || !self
                .media
                .web
                .as_ref()
                .is_some_and(|p| p.pending && p.id == event.id)
        {
            return;
        }
        self.media = event.media.clone();
        self.texture = None;
        if self.media.web.is_none() {
            self.error = "У этой ссылки нет карточки".into();
        }
    }
}

impl Desk {
    pub(in crate::ui::home) fn can_preview(&self, prefs: &Prefs) -> bool {
        prefs.link_preview
            && !prefs.streamer
            && self.draft.files.is_empty()
            && self.active.is_some_and(|chat| {
                !self.chats.get(&chat).is_none_or(|c| c.denies(Limit::Links))
                    && self.draft.edit.is_none_or(|id| {
                        self.histories
                            .get(&chat)
                            .and_then(|h| h.get(id))
                            .is_some_and(|m| {
                                matches!(m.media.kind, MediaKind::None | MediaKind::Web)
                            })
                    })
            })
    }
    pub(in crate::ui::home) fn open_link_options(&mut self, prefs: &Prefs) {
        if !self.can_preview(prefs) {
            self.notify("Предпросмотр ссылок сейчас недоступен");
            return;
        }
        let choices = self.draft.web_links();
        if choices.is_empty() {
            self.notify("Добавьте ссылку с http:// или https:// в текст сообщения");
            return;
        }
        self.drop_link_options();
        let mut form = Picker {
            chat: self.active,
            topic: self.threads.current.as_ref().map(|t| t.top),
            choices,
            ..Default::default()
        };
        if let Some(c) = self.draft.chosen_preview()
            && let Some(index) = form.choices.iter().position(|url| url == &c.url)
        {
            form.at = index;
            form.above = c.above;
            form.size = c.size;
        }
        self.link_options = form;
        self.sheet = Sheet::WebChoice;
    }
    pub(in crate::ui::home) fn drop_link_options(&mut self) {
        if self.link_options.chat.is_none() {
            return;
        }
        if let Some(ticket) = self.link_options.waiting.take() {
            self.cancel_read(ticket);
        }
        self.link_options = Picker::default();
    }
    pub(in crate::ui::home) fn move_link(&mut self, delta: isize) {
        let n = self.link_options.choices.len();
        if n < 2 {
            return;
        }
        if let Some(ticket) = self.link_options.waiting.take() {
            self.cancel_read(ticket);
        }
        let form = &mut self.link_options;
        form.at = (form.at as isize + delta).rem_euclid(n as isize) as usize;
        form.texture = None;
        form.media = Default::default();
        form.error.clear();
        form.size = WebSize::Auto;
    }
    fn same_web_draft(&self, prefs: &Prefs) -> bool {
        matches!(self.sheet, Sheet::WebChoice)
            && self.link_options.chat == self.active
            && self.link_options.topic == self.threads.current.as_ref().map(|t| t.top)
            && self.can_preview(prefs)
    }
    pub(in crate::ui::home) fn fetch_link(&mut self, prefs: &Prefs) {
        if !self.same_web_draft(prefs) || self.link_options.waiting.is_some() {
            return;
        }
        let Some(url) = self.link_options.url().map(str::to_owned) else {
            return;
        };
        if !self.draft.web_links().contains(&url) {
            self.link_options.error = "Адрес изменился".into();
            return;
        }
        self.link_options.error.clear();
        self.link_options.waiting = Some(self.request(Request::WebPreview {
            url,
            photo: prefs.auto_photos,
        }));
    }
    pub(in crate::ui::home) fn link_preview_ready(
        &mut self,
        ctx: &Context,
        prefs: &Prefs,
        ticket: Ticket,
        url: &str,
        result: Result<Reply, String>,
    ) {
        if !self.same_web_draft(prefs)
            || self.link_options.waiting != Some(ticket)
            || self.link_options.url() != Some(url)
        {
            return;
        }
        let form = &mut self.link_options;
        form.waiting = None;
        match result {
            Ok(Reply::WebPreview(media, picture)) if media.web.is_some() => {
                form.media = media;
                form.texture = picture
                    .filter(|_| prefs.auto_photos)
                    .map(|img| ctx.load_texture("link-preview", img, TextureOptions::LINEAR));
                if !form
                    .media
                    .web
                    .as_ref()
                    .is_some_and(|c| c.can_resize || c.pending)
                {
                    form.size = WebSize::Auto;
                }
            }
            Err(reason) => form.error = reason,
            _ => form.error = "Нет предпросмотра для этого адреса".into(),
        }
    }
    pub(in crate::ui::home) fn apply_link(
        &mut self,
        ctx: &Context,
        prefs: &Prefs,
        custom: bool,
        hide: bool,
    ) {
        if !self.same_web_draft(prefs) {
            return;
        }
        let form = &self.link_options;
        let next = if custom && !hide {
            let Some(url) = form.url() else {
                return;
            };
            if !self.draft.web_links().iter().any(|s| s == url) {
                self.link_options.error = "Черновик изменился. Откройте предпросмотр заново".into();
                return;
            }
            Some(Box::new(PreviewChoice {
                url: url.into(),
                above: form.above,
                size: form.size,
            }))
        } else {
            None
        };
        self.draft.no_preview = hide;
        self.draft.web_choice = next;
        self.sheet = Sheet::None;
        self.drop_link_options();
        self.focus_composer = true;
        self.changed();
        self.draft_input(ctx, prefs);
    }
    pub(in crate::ui::home) fn web_panel(
        &mut self,
        ui: &mut Ui,
        area: Rect,
        t: Theme,
        prefs: &Prefs,
    ) {
        if !self.same_web_draft(prefs) {
            self.sheet = Sheet::None;
            return;
        }
        let p = ui.painter().clone();
        let x = area.left();
        let y = area.top();
        let w = area.width();
        let count = self.link_options.choices.len();
        let label = if count > 1 {
            format!("Ссылка {} из {}", self.link_options.at + 1, count)
        } else {
            "Адрес ссылки".into()
        };
        text(
            &p,
            pos2(x, y + 14.),
            Align2::LEFT_CENTER,
            label,
            bold(14.),
            t.text,
        );
        if count > 1 {
            let prev = icon_button(
                ui,
                "prev-url",
                pos2(area.right() - 59., y + 14.),
                Icon::Back,
                "Предыдущая ссылка",
                t,
            );
            let next = icon_button(
                ui,
                "next-url",
                pos2(area.right() - 16., y + 14.),
                Icon::Next,
                "Следующая ссылка",
                t,
            );
            if prev.clicked() || ui.input(|i| i.key_pressed(Key::ArrowLeft)) {
                self.move_link(-1);
            }
            if next.clicked() || ui.input(|i| i.key_pressed(Key::ArrowRight)) {
                self.move_link(1);
            }
        }
        let address = xy(x, y + 35., w, 39.);
        let url = self.link_options.url().unwrap_or_default();
        p.rect_filled(address, 9, t.surface);
        icon(
            &p,
            Icon::Link,
            address.left_center() + vec2(19., 0.),
            17.,
            t.accent,
        );
        line(
            &p,
            address.left_center() + vec2(36., 0.),
            w - 45.,
            url,
            normal(13.5),
            t.text,
        );
        hit(ui, "preview-url", address).on_hover_text(url);
        let main = xy(x, y + 82., w, area.height() - 137.);
        let mut body = child(ui, "preview-options", main);
        let mut fetch = false;
        ScrollArea::vertical().id_salt(("link-settings",self.link_options.at)).show(&mut body,|ui|{
            let f=&mut self.link_options;
            let (controls,_)=ui.allocate_exact_size(vec2(ui.available_width(),87.),Sense::hover());
            let x=controls.left(); let y=controls.top(); let w=controls.width();
            for (i,label) in ["Под текстом","Над текстом"].into_iter().enumerate(){
                let width=(w-7.)/2.;
                if button(ui,("order",i),xy(x+(width+7.)*i as f32,y,width,35.),label,f.above==(i==1),t).clicked(){f.above=i==1;}
            }
            let resize=f.media.web.as_ref().is_none_or(|c|c.can_resize || c.pending);
            if resize {
                for (i,(value,label)) in [(WebSize::Auto,"Авто"),(WebSize::Small,"Мини"),(WebSize::Large,"Крупно")].into_iter().enumerate(){
                    let width=(w-14.)/3.;
                    if button(ui,("size",i),xy(x+(width+7.)*i as f32,y+42.,width,35.),label,f.size==value,t).clicked(){f.size=value;}
                }
            } else {
                line(ui.painter(),pos2(x,y+59.),w,"Для этой страницы размер задаёт Telegram",normal(13.),t.dim);
            }
            if let Some(page)=f.media.web.as_deref() {
                let mut view=page.clone();
                view.size=f.size;
                let width=w.min(388.);
                let card=Card::layout(ui.painter(),t,&f.media,&view,width,prefs.font_size);
                let (space,_)=ui.allocate_exact_size(vec2(w,card.height+27.),Sense::hover());
                let at=pos2(space.center().x-width/2.,space.top());
                let caption=self.draft.text.lines().find(|v|!v.trim().is_empty()).unwrap_or_default();
                line(ui.painter(),at+vec2(0.,if f.above{card.height+15.}else{11.}),width,caption,normal(14.),t.text);
                let rect=Rect::from_min_size(at+vec2(0.,if f.above{0.}else{27.}),vec2(width,card.height));
                card.paint(ui.painter(),rect,t,false,f.texture.as_ref(),accents::Brush::solid(t.accent));
                if page.pending {
                    ui.label(RichText::new("Ожидаем карточку от Telegram…").color(t.soft));
                }
            } else {
                let (space,_)=ui.allocate_exact_size(vec2(w,148.),Sense::hover());
                let p=ui.painter();
                p.rect_filled(space,13,alpha(t.accent,13));
                icon(p,Icon::Link,space.center_top()+vec2(0.,35.),26.,t.accent);
                let desc=p.layout("Чтобы увидеть карточку, запросите её у Telegram. Для этого будет передан только выбранный адрес.".into(),normal(13.5),t.soft,w-43.);
                p.galley(pos2(space.center().x-desc.size().x*0.5,space.top()+61.),desc,t.soft);
                let (row,_)=ui.allocate_exact_size(vec2(w,45.),Sense::hover());
                let label=if f.waiting.is_some(){"Загрузка…"}else{"Загрузить карточку"};
                fetch=button(ui,"load-card",centered(row.center(),208.,38.),label,false,t).clicked();
            }
            if !f.error.is_empty(){ui.label(RichText::new(&f.error).color(t.red));}
        });
        if fetch {
            self.fetch_link(prefs);
        }
        let width = (w - 16.) / 3.;
        for (i, label) in ["Сбросить", "Без превью", "Готово"].into_iter().enumerate()
        {
            if button(
                ui,
                ("accept", i),
                xy(x + (width + 8.) * i as f32, area.bottom() - 41., width, 41.),
                label,
                i == 2,
                t,
            )
            .clicked()
            {
                self.apply_link(ui.ctx(), prefs, i == 2, i == 1);
                return;
            }
        }
        if ui.input(|i| i.key_pressed(Key::Enter)) {
            self.apply_link(ui.ctx(), prefs, true, false);
        }
    }
}

impl Desk {
    pub(in crate::ui::home) fn chosen_link_row(
        &mut self,
        ui: &Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
    ) {
        let Some(choice) = self.draft.web_choice.as_deref() else {
            return;
        };
        let hitbox = Rect::from_min_max(r.min, r.max - vec2(40., 0.));
        let action = hit(ui, "link-choice", hitbox).on_hover_text(&choice.url);
        let p = ui.painter();
        p.rect_filled(
            r,
            10,
            alpha(t.accent, if action.hovered() { 29 } else { 17 }),
        );
        icon(
            p,
            Icon::Link,
            r.left_center() + vec2(17., 0.),
            17.,
            t.accent,
        );
        let side = if choice.above {
            "сверху"
        } else {
            "снизу"
        };
        let url = choice.url.strip_prefix("https://").unwrap_or(&choice.url);
        line(
            p,
            r.left_center() + vec2(33., 0.),
            r.width() - 77.,
            format!("Превью {side} · {url}"),
            normal(13.),
            t.accent,
        );
        if action.clicked() {
            self.open_link_options(prefs);
        }
        if icon_button(
            ui,
            "clear-link",
            r.right_center() - vec2(18., 0.),
            Icon::Close,
            "Отправить без превью",
            t,
        )
        .clicked()
        {
            self.draft.web_choice = None;
            self.draft.no_preview = true;
            self.focus_composer = true;
            self.changed();
            self.draft_input(ui.ctx(), prefs);
        }
    }
}
