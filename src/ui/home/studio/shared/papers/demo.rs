use super::*;
fn library() -> Arc<Vec<ChatPaper>> {
    let mut items = Vec::new();
    for i in 1..=16 {
        let file = PaperFile {
            id: i,
            hash: 0,
            document: i,
            pattern: i > 4,
        };
        let mut paper = if file.pattern {
            panel::grid::colors()[(i - 5) as usize].clone()
        } else {
            ChatPaper::default()
        };
        paper.source = PaperSource::File(file);
        paper.intensity = if file.pattern {
            Some(if i == 6 { -68 } else { 23 })
        } else {
            None
        };
        items.push(paper);
    }
    Arc::new(items)
}
fn mask(file: PaperFile, small: bool) -> Reply {
    let w = if small { 178usize } else { 920 };
    let h = w * 3 / 4;
    let mut buffer = Vec::with_capacity(w * h);
    let repeats = (8 + file.id.rem_euclid(4)) as f32;
    for y in 0..h {
        for x in 0..w {
            let a = x as f32 * repeats / w as f32;
            let b = y as f32 * repeats / w as f32;
            let v = b.fract() - 0.5;
            let u = (a + (b.floor() % 2.) * 0.5).fract() - 0.5;
            let d = match file.id.rem_euclid(4) {
                0 => ((u.hypot(v) - 0.23).abs() - 0.022).min(((u - 0.33).hypot(v - 0.31)) - 0.042),
                1 => ((u.abs() + v.abs() - 0.295).abs() - 0.027).min(u.hypot(v) - 0.054),
                2 => (u.abs().sqrt() + v.abs().sqrt()) - 0.65,
                _ => ((v - (u * std::f32::consts::TAU).cos() * 0.18).abs() - 0.037)
                    .min((v - 0.38).abs() - 0.032),
            };
            buffer.push(Color32::from_black_alpha(
                ((0.5 - d * w as f32 / repeats).clamp(0., 1.) * 255.) as u8,
            ));
        }
    }
    let source = ColorImage::new([w, h], buffer);
    let mut inv = source.clone();
    for c in inv.pixels_mut() {
        *c = Color32::from_black_alpha(255 - c.a());
    }
    Reply::PaperPixels(Box::new(source), Some(Box::new(inv)))
}
impl Desk {
    pub(in crate::ui::home) fn demo_paper_pixels(
        &self,
        file: PaperFile,
        thumb: bool,
    ) -> Result<Reply, String> {
        if file.id < 1 || file.id > 16 {
            return Err("Нет такого фона".into());
        }
        if file.pattern {
            return Ok(mask(file, thumb));
        }
        let w = if thumb { 168 } else { 820 };
        let image = pictures::landscape_at(file.id - 1, w, w * 3 / 4);
        let blur = (!thumb).then(|| Box::new(crate::telegram::blur_image(&image)));
        Ok(Reply::PaperPixels(Box::new(image), blur))
    }
    pub(in crate::ui::home) fn demo_papers(
        &self,
        chat: ChatId,
        save: Option<&PaperChange>,
    ) -> Result<Reply, String> {
        let Reply::ThemePage(mut page) = self.demo_themes(chat, None)? else {
            return Err("Нет чата".into());
        };
        page.wall.role = if !page.allowed {
            PaperRole::View
        } else if chat > 0 {
            PaperRole::User { premium: true }
        } else {
            PaperRole::Channel
        };
        if let Some(change) = save {
            if !change.valid(&page) {
                return Err("Фон уже изменился".into());
            }
            page.wall.current = change.next.clone();
            if let Some(p) = &mut page.wall.current
                && p.source == PaperSource::Upload
            {
                p.source = PaperSource::File(PaperFile {
                    id: 88,
                    document: 88,
                    hash: 0,
                    pattern: false,
                });
            }
            page.wall.overridden = false;
            return Ok(Reply::ThemePage(page));
        }
        Ok(Reply::Papers(page, library()))
    }
    pub(in crate::ui::home) fn preview_paper(&mut self, scene: &str, prefs: &Prefs) {
        let Some(chat) = self.active else { return };
        let Ok(Reply::Papers(mut page, list)) = self.demo_papers(chat, None) else {
            return;
        };
        let colors = panel::grid::colors();
        let sample = colors[if prefs.dark { 0 } else { 3 }].clone();
        if scene == "papers-service" {
            if let Some(h) = self.histories.get_mut(&chat)
                && let Some(id) = h.latest().map(|v| v.id)
            {
                h.update(id, |m| {
                    *m = Message {
                        chat,
                        id,
                        time: m.time,
                        sender: chat,
                        author: m.author.clone(),
                        service: true,
                        text: "Изменён фон чата · Посмотреть".into(),
                        meta: crate::model::MessageFields {
                            wallpaper: Some(Arc::new(sample)),
                            ..Default::default()
                        }
                        .into(),
                        ..Default::default()
                    }
                });
            }
            return;
        }
        if matches!(scene, "papered" | "papers-bench") {
            page.wall.current = Some(if scene == "papered" {
                list[4].clone()
            } else {
                sample
            });
        } else {
            let mut edit = Editor::new(chat, None, prefs.dark);
            edit.load(&page, list.clone());
            edit.choose(Some(match scene {
                "papers-pattern" => list[4].clone(),
                "papers-photo" => list[1].clone(),
                _ => sample,
            }));
            edit.tab = match scene {
                "papers-pattern" | "papers-color" => Tab::Custom,
                "papers-photo" => Tab::Library,
                _ => Tab::Colors,
            };
            edit.confirming = scene == "papers-confirm";
            self.studio.shared.papers.editor = Some(edit);
            self.sheet = Sheet::Papers(chat);
        }
        self.studio.shared.put(page);
    }
}
