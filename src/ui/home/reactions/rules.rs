//! The outgoing selection is always reviewed against a fresh chat snapshot.
//! Paid reactions have their own settings and are never changed here.
use super::*;

#[derive(Default)]
pub(super) struct Editor {
    chat: ChatId,
    ticket: Option<Ticket>,
    writing: bool,
    config: Option<Box<ReactionConfig>>,
    mode: usize,
    checked: Vec<ReactionKey>,
    unique: usize,
    custom: bool,
    search: String,
    reviewing: bool,
    changed_demo: bool,
    error: Option<String>,
}
impl Editor {
    fn init(&mut self, base: Box<ReactionConfig>) {
        self.mode = match &base.current.allowed {
            Allowed::All { .. } => 0,
            Allowed::List(_) => 1,
            Allowed::Off => 2,
        };
        self.checked = base.current.allowed.keys().to_vec();
        self.custom = matches!(base.current.allowed, Allowed::All { custom: true });
        self.unique = base.current.unique;
        self.config = Some(base);
    }
    fn value(&self) -> Option<ReactionRules> {
        let config = self.config.as_ref()?;
        let allowed = match self.mode {
            0 => Allowed::All {
                custom: self.custom,
            },
            1 => Allowed::List(self.checked.clone()),
            _ => Allowed::Off,
        };
        let unique = if self.mode == 2 {
            config.current.unique
        } else {
            self.unique
        };
        Some(ReactionRules { allowed, unique })
    }
    fn changed(&self) -> bool {
        self.value()
            .zip(self.config.as_ref())
            .is_some_and(|(v, c)| v != c.current)
    }
    fn prepare(&mut self) -> Option<ReactionSave> {
        let base = self.config.as_ref()?;
        let next = self.value()?;
        if base.current == next {
            return None;
        }
        self.error = None;
        if let Err(e) = base.validate(&next) {
            self.error = Some(e.into());
            return None;
        }
        if !self.reviewing {
            self.reviewing = true;
            return None;
        }
        Some(base.save(next))
    }
}
impl Desk {
    fn reaction_admin(&self, chat: ChatId) -> bool {
        self.chats.get(&chat).is_some_and(|v| {
            matches!(v.kind, Kind::Group | Kind::Channel) && !v.left && v.can_manage
        })
    }
    pub(in crate::ui::home) fn close_reaction_rules(&mut self) {
        if let Some(page) = self.reactions.rules.take()
            && !page.writing
            && let Some(t) = page.ticket
        {
            self.cancel_read(t);
        }
    }
    pub(in crate::ui::home) fn open_reaction_rules(&mut self, chat: ChatId, prefs: &Prefs) {
        if self.obscured
            || prefs.streamer
            || self.active != Some(chat)
            || !self.reaction_admin(chat)
        {
            return;
        }
        if self
            .pending
            .values()
            .chain(self.queue.iter().map(|(_, r)| r))
            .any(|r| matches!(r,Request::SetReactionRules(v)if v.chat==chat))
        {
            self.notify("Сохраняем настройки реакций");
            return;
        }
        self.close_reaction_rules();
        let ticket = self.request(Request::ReactionRules(chat));
        self.reactions.rules = Some(Editor {
            chat,
            ticket: Some(ticket),
            ..Default::default()
        });
        self.sheet = Sheet::ReactionRules;
    }
    pub(in crate::ui::home) fn reaction_rules_ready(
        &mut self,
        ticket: Ticket,
        result: Result<Reply, String>,
        write: bool,
        prefs: &Prefs,
    ) {
        let current = self
            .reactions
            .rules
            .as_mut()
            .filter(|v| v.ticket == Some(ticket) && v.writing == write);
        let Some(page) = current else {
            if write && !prefs.streamer && !self.obscured {
                self.notify(if result.is_ok() {
                    "Настройки реакций обновлены"
                } else {
                    "Не удалось изменить реакции"
                });
            }
            return;
        };
        page.ticket = None;
        page.writing = false;
        match result {
            Ok(Reply::ReactionConfig(v)) if v.chat == page.chat => {
                if write {
                    if matches!(self.sheet, Sheet::ReactionRules) {
                        self.sheet = Sheet::None;
                        if !self.obscured && !prefs.streamer {
                            self.notify("Настройки реакций обновлены");
                        }
                    }
                    self.reactions.rules = None;
                } else {
                    page.init(v);
                    if page.changed_demo {
                        page.mode = 1;
                        page.checked = page
                            .config
                            .as_ref()
                            .unwrap()
                            .options
                            .iter()
                            .take(8)
                            .map(|v| v.key.clone())
                            .collect();
                        page.unique = 5;
                        page.reviewing = true;
                    }
                }
            }
            other => {
                page.error = Some(
                    other
                        .err()
                        .unwrap_or_else(|| "Не удалось обновить список реакций".into()),
                );
                page.reviewing = false;
            }
        }
    }
    pub(super) fn demo_config(&self, chat: ChatId) -> ReactionConfig {
        let options = self.base_reaction_menu(chat).entries;
        let current = self
            .reactions
            .demo_rules
            .get(&chat)
            .cloned()
            .unwrap_or(ReactionRules {
                unique: 11,
                allowed: Allowed::All { custom: true },
            });
        ReactionConfig {
            chat,
            title: self
                .chats
                .get(&chat)
                .map(|c| c.title.clone())
                .unwrap_or_default(),
            current,
            options,
            unique_max: 11,
            choices_max: 100,
            channel: self
                .chats
                .get(&chat)
                .is_some_and(|c| c.kind == Kind::Channel),
        }
    }
    pub(in crate::ui::home) fn demo_rules(
        &mut self,
        chat: ChatId,
        save: Option<&ReactionSave>,
    ) -> Result<Reply, String> {
        if !self.reaction_admin(chat) {
            return Err("Нет доступа".into());
        }
        let mut v = self.demo_config(chat);
        if let Some(change) = save {
            v.check(change)?;
            v.current = change.next.clone();
            self.reactions.demo_rules.insert(chat, v.current.clone());
        }
        Ok(Reply::ReactionConfig(Box::new(v)))
    }
    pub(in crate::ui::home) fn preview_reaction_rules(&mut self, prefs: &Prefs, review: bool) {
        self.open_reaction_rules(-201, prefs);
        if let Some(page) = &mut self.reactions.rules {
            page.changed_demo = review;
            if !review {
                let checked = self
                    .base_reaction_menu(-201)
                    .entries
                    .into_iter()
                    .take(10)
                    .map(|v| v.key)
                    .collect();
                self.reactions.demo_rules.insert(
                    -201,
                    ReactionRules {
                        unique: 8,
                        allowed: Allowed::List(checked),
                    },
                );
            }
        }
    }
}

fn paragraph(p: &Painter, area: Rect, body: &str, color: Color32) {
    let g = p.layout(body.to_string(), normal(14.), color, area.width());
    p.with_clip_rect(area).galley(area.left_top(), g, color);
}
impl Editor {
    fn display(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        images: &mut pictures::Pictures,
        prefs: &Prefs,
    ) {
        let Some(config) = &self.config else {
            return;
        };
        let p = ui.painter().clone();
        let full = !config.channel || matches!(config.current.allowed, Allowed::All { .. });
        let width = if full {
            (r.width() - 14.) / 3.
        } else {
            (r.width() - 7.) * 0.5
        };
        let mut x = r.left();
        let y = r.top();
        for (i, mode) in ["Все", "Выбрать", "Отключить"].into_iter().enumerate()
        {
            if i == 0 && !full {
                continue;
            }
            if button(
                ui,
                ("reaction-mode", i),
                xy(x, y, width, 37.),
                mode,
                self.mode == i,
                t,
            )
            .clicked()
                && self.mode != i
            {
                self.mode = i;
                self.error = None;
            }
            x += width + 7.;
        }
        if self.mode == 2 {
            icon(&p, Icon::Emoji, pos2(r.center().x, y + 94.), 42., t.dim);
            paragraph(
                &p,
                xy(r.left(), y + 140., r.width(), 112.),
                "Участники больше не смогут добавлять обычные реакции. Параметры платных реакций сохранятся.",
                t.soft,
            );
            return;
        }
        let top = y + 68.;
        line(
            &p,
            pos2(r.left(), top),
            r.width() - 113.,
            "Разных реакций под сообщением",
            normal(if r.width() < 380. { 13. } else { 14. }),
            t.text,
        );
        let x = r.right() - 106.;
        let max = config.unique_max.max(1);
        for (i, symbol) in ["−", "+"].into_iter().enumerate() {
            let enabled = if i == 0 {
                self.unique > 1
            } else {
                self.unique < max
            };
            let box_r = xy(x + 71. * i as f32, top - 16., 35., 33.);
            if enabled {
                if button(ui, ("reaction-limit", i), box_r, symbol, false, t).clicked() {
                    self.unique = if i == 0 {
                        self.unique.saturating_sub(1).min(max)
                    } else {
                        self.unique + 1
                    };
                    self.error = None;
                }
            } else {
                text(
                    &p,
                    box_r.center(),
                    Align2::CENTER_CENTER,
                    symbol,
                    bold(16.),
                    t.dim,
                );
            }
        }
        text(
            &p,
            pos2(x + 53., top),
            Align2::CENTER_CENTER,
            self.unique,
            bold(15.),
            t.text,
        );
        p.hline(r.x_range(), top + 27., Stroke::new(1., t.border));
        if self.mode == 0 {
            line(
                &p,
                pos2(r.left(), top + 58.),
                r.width() - 64.,
                "Эмодзи из наборов",
                bold(15.),
                t.text,
            );
            if toggle(
                ui,
                "allow-custom",
                xy(r.right() - 48., top + 40., 48., 36.),
                &mut self.custom,
                t,
            ) {
                self.error = None;
            }
            paragraph(
                &p,
                xy(r.left(), top + 85., r.width(), 110.),
                if self.custom {
                    "Разрешены стандартные реакции и пользовательские эмодзи. Доступность наборов зависит от подписки участника."
                } else {
                    "Разрешены только стандартные реакции Telegram."
                },
                t.soft,
            );
            return;
        }
        let query = field(
            ui,
            "find-reaction",
            xy(r.left(), top + 41., r.width() - 95., 36.),
            &mut self.search,
            "Найти реакцию",
            false,
            t,
        );
        if self.search.chars().count() > 96 {
            self.search = self.search.chars().take(96).collect();
        }
        let all = self.checked.len() == config.options.len();
        let label = if all || config.options.len() > config.choices_max {
            "Очистить"
        } else {
            "Все"
        };
        if button(
            ui,
            "all-options",
            xy(r.right() - 87., top + 41., 87., 36.),
            label,
            false,
            t,
        )
        .clicked()
        {
            if all || config.options.len() > config.choices_max {
                self.checked.clear();
            } else {
                self.checked = config.options.iter().map(|v| v.key.clone()).collect();
            }
            self.error = None;
        }
        let query_text = self.search.trim().to_lowercase();
        let filtered=config.options.iter().filter(|item|query_text.is_empty()||item.key.label().contains(&query_text)||item.title.to_lowercase().contains(&query_text)||
            matches!(item.key,ReactionKey::Custom(doc)if images.emoji_alt(doc).is_some_and(|s|s.contains(&query_text)))).collect::<Vec<_>>();
        line(
            &p,
            pos2(r.left(), top + 98.),
            r.width(),
            format!(
                "Выбрано {}   ·   Доступно {}",
                self.checked.len(),
                config.options.len()
            ),
            normal(13.),
            t.soft,
        );
        let grid = Rect::from_min_max(pos2(r.left(), top + 118.), r.max);
        if filtered.is_empty() {
            text(
                &p,
                grid.center(),
                Align2::CENTER_CENTER,
                "Ничего не найдено",
                normal(14.),
                t.soft,
            );
            return;
        }
        let mut inner = child(ui, "permitted-emoji", grid);
        let columns = ((grid.width() - 12.) / 52.).floor().max(4.) as usize;
        let width = (grid.width() - 12.) / columns as f32;
        let mut scroll = ScrollArea::vertical().id_salt(("admin-reaction-scroll", self.chat));
        if query.changed() {
            scroll = scroll.vertical_scroll_offset(0.);
        }
        scroll.show_rows(&mut inner,49.,filtered.len().div_ceil(columns),|ui,rows|{
            for row in rows{
                let (bar,_)=ui.allocate_exact_size(vec2(ui.available_width(),49.),Sense::hover());
                for i in 0..columns{
                    let Some(item)=filtered.get(row*columns+i)else{break;};
                    let cell=xy(bar.left()+width*i as f32,bar.top(),width-3.,48.);
                    let a=hit(ui,("allow",&item.key),cell);
                    let selected=self.checked.iter().position(|k|k==&item.key);
                    let p=ui.painter();
                    p.rect_filled(cell,12,if selected.is_some(){t.selected}else if a.hovered(){t.hover}else{t.surface});
                    if !matches!(item.key,ReactionKey::Custom(id)if images.draw_emoji(p,centered(cell.center(),32.,32.),id,t.text,prefs)){
                        text(p,cell.center(),Align2::CENTER_CENTER,item.key.label(),emoji_font(23.),t.text);
                    }
                    if selected.is_some(){
                        let at=cell.right_bottom()-vec2(8.,8.);
                        p.circle_filled(at,7.5,t.action);
                        icon(p,Icon::Check,at,11.,Color32::WHITE);
                    }
                    if a.clicked(){
                        self.error=None;
                        if let Some(i)=selected{self.checked.remove(i);}
                        else if self.checked.len()<config.choices_max{self.checked.push(item.key.clone());}
                        else{self.error=Some(format!("Можно выбрать до {} реакций",config.choices_max));}
                    }
                    a.on_hover_text(&item.title);
                }
            }
        });
    }
}

impl Editor {
    fn review(
        &self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        images: &mut pictures::Pictures,
        prefs: &Prefs,
    ) {
        let Some(base) = &self.config else {
            return;
        };
        let Some(next) = self.value() else {
            return;
        };
        let p = ui.painter();
        let title = if base.channel {
            "Изменения для канала"
        } else {
            "Изменения для всей группы"
        };
        line(
            p,
            r.min + vec2(0., 12.),
            r.width(),
            title,
            bold(17.),
            t.text,
        );
        let rows = [
            (
                "Реакции",
                base.current.allowed.description(),
                next.allowed.description(),
            ),
            (
                "На сообщение",
                base.current.unique.to_string(),
                next.unique.to_string(),
            ),
        ];
        for (i, (label, from, to)) in rows.into_iter().enumerate() {
            let rr = xy(r.left(), r.top() + 36. + i as f32 * 66., r.width(), 61.);
            p.rect_filled(rr, 12, t.surface);
            line(
                p,
                rr.min + vec2(12., 16.),
                rr.width() - 24.,
                label,
                normal(12.5),
                t.soft,
            );
            let summary = if from == to {
                format!("{to} · без изменений")
            } else {
                format!("{from}  →  {to}")
            };
            line(
                p,
                rr.min + vec2(12., 40.),
                rr.width() - 24.,
                summary,
                bold(14.),
                t.text,
            );
        }
        let note = "Параметры платных реакций останутся прежними.";
        paragraph(
            p,
            xy(r.left(), r.bottom() - 42., r.width(), 42.),
            note,
            t.soft,
        );
        if let Allowed::List(keys) = next.allowed {
            let area = Rect::from_min_max(
                r.left_top() + vec2(0., 176.),
                r.right_bottom() - vec2(0., 52.),
            );
            let mut inner = child(ui, "allowed-review", area);
            ScrollArea::vertical().id_salt("allowed-scroll").show(&mut inner,|ui|{
                let n=((ui.available_width()-8.)/43.).floor().max(4.)as usize;
                for chunk in keys.chunks(n){
                    let (row,_)=ui.allocate_exact_size(vec2(ui.available_width(),40.),Sense::hover());
                    if !ui.is_rect_visible(row){continue;}
                    for (i,k) in chunk.iter().enumerate(){
                        let pos=row.left_center()+vec2(20.+43.*i as f32,0.);
                        if !matches!(k,ReactionKey::Custom(id) if images.draw_emoji(ui.painter(),centered(pos,31.,31.),*id,t.text,prefs)){
                            text(ui.painter(),pos,Align2::CENTER_CENTER,k.label(),emoji_font(23.),t.text);
                        }
                    }
                }
            });
        }
    }
}
impl Desk {
    pub(in crate::ui::home) fn reaction_rules_form(
        &mut self,
        ui: &mut Ui,
        r: Rect,
        t: Theme,
        prefs: &Prefs,
    ) {
        let Some(chat) = self.reactions.rules.as_ref().map(|v| v.chat) else {
            self.sheet = Sheet::None;
            return;
        };
        if self.active != Some(chat)
            || prefs.streamer
            || self.obscured
            || !self.reaction_admin(chat)
        {
            self.sheet = Sheet::None;
            return;
        }
        let page = self.reactions.rules.as_mut().unwrap();
        if page.ticket.is_some() {
            text(
                ui.painter(),
                r.center(),
                Align2::CENTER_CENTER,
                if page.writing {
                    "Сохраняем…"
                } else {
                    "Загрузка…"
                },
                normal(15.),
                t.soft,
            );
            return;
        }
        let Some(base) = &page.config else {
            paragraph(
                ui.painter(),
                r,
                page.error.as_deref().unwrap_or("Нет данных"),
                t.red,
            );
            if button(
                ui,
                "retry",
                xy(r.left(), r.bottom() - 42., r.width(), 42.),
                "Обновить",
                true,
                t,
            )
            .clicked()
            {
                self.open_reaction_rules(chat, prefs);
            }
            return;
        };
        let p = ui.painter().clone();
        line(
            &p,
            r.left_top() + vec2(0., 11.),
            r.width() - 54.,
            &base.title,
            bold(15.),
            t.accent,
        );
        if icon_button(
            ui,
            "reload-reaction-settings",
            r.right_top() + vec2(-15., 11.),
            Icon::Refresh,
            "Обновить и сбросить несохранённый выбор",
            t,
        )
        .clicked()
        {
            self.open_reaction_rules(chat, prefs);
            return;
        }
        let area = Rect::from_min_max(
            r.min + vec2(0., 38.),
            r.max - vec2(0., if page.error.is_some() { 85. } else { 57. }),
        );
        if page.reviewing {
            page.review(ui, area, t, &mut self.images, prefs);
        } else {
            page.display(ui, area, t, &mut self.images, prefs);
        }
        if let Some(e) = &page.error {
            let slot = xy(r.left(), r.bottom() - 82., r.width(), 29.);
            line(&p, slot.left_center(), slot.width(), e, normal(13.), t.red);
            ui.interact(
                slot,
                ui.scope_id().with("reaction-admin-error"),
                Sense::hover(),
            )
            .on_hover_text(e);
        }
        let w = (r.width() - 10.) * 0.5;
        let y = r.bottom() - 43.;
        if button(
            ui,
            "cancel-rules",
            xy(r.left(), y, w, 43.),
            if page.reviewing {
                "Назад"
            } else {
                "Отмена"
            },
            false,
            t,
        )
        .clicked()
        {
            if page.reviewing {
                page.reviewing = false;
            } else {
                self.sheet = Sheet::None;
            }
            return;
        }
        let right = xy(r.right() - w, y, w, 43.);
        if page.changed() {
            if button(
                ui,
                "save-rules",
                right,
                if page.reviewing {
                    "Подтвердить"
                } else {
                    "Далее"
                },
                true,
                t,
            )
            .clicked()
                && let Some(save) = page.prepare()
            {
                let ticket = self.request(Request::SetReactionRules(Box::new(save)));
                let page = self.reactions.rules.as_mut().unwrap();
                page.ticket = Some(ticket);
                page.writing = true;
            }
        } else {
            p.rect_filled(right, 11, t.surface);
            text(
                &p,
                right.center(),
                Align2::CENTER_CENTER,
                "Далее",
                bold(14.),
                t.dim,
            );
        }
    }
}
