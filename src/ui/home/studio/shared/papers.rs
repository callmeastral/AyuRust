use super::*;
use crate::ui::home::studio::wallpaper::Photo;
use std::sync::Arc;
mod demo;
mod paint;
mod panel;
use paint::{Canvas, Mode, Textures, View};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Tab {
    #[default]
    Colors,
    Library,
    Custom,
}
type Selection = (MsgId, ChatPaper);
type ImageJob = mpsc::Receiver<Result<Option<Photo>, String>>;
struct Editor {
    chat: ChatId,
    collection: Arc<Vec<ChatPaper>>,
    select: Option<ChatPaper>,
    proposed: Option<Selection>,
    tab: Tab,
    scroll: Scroll,
    confirming: bool,
    both: bool,
    revert: bool,
    issue: Option<String>,
    picked: Option<(Textures, PaperUpload)>,
    picking: Option<ImageJob>,
    slot: usize,
    dark: bool,
}
impl Editor {
    fn new(chat: ChatId, proposed: Option<Selection>, dark: bool) -> Self {
        Self {
            chat,
            collection: Default::default(),
            select: None,
            proposed,
            tab: Tab::default(),
            scroll: Default::default(),
            confirming: false,
            both: false,
            revert: false,
            issue: None,
            picked: None,
            picking: None,
            slot: 0,
            dark,
        }
    }
    fn choose(&mut self, next: Option<ChatPaper>) {
        self.select = next;
        self.both = false;
        self.revert = false;
        self.confirming = false;
        self.slot = 0;
    }
    fn load(&mut self, page: &ThemePage, list: Arc<Vec<ChatPaper>>) {
        self.collection = list;
        let choice = self
            .proposed
            .as_ref()
            .map(|(_, v)| v.clone())
            .or_else(|| page.wall.current.clone());
        self.choose(choice);
        if self.select.as_ref().is_some_and(|v| v.file().is_some()) {
            self.tab = Tab::Library
        }
    }
    fn change(&self, page: &ThemePage) -> Option<PaperChange> {
        if self.picking.is_some() || self.issue.is_some() {
            return None;
        }
        let message = self
            .proposed
            .as_ref()
            .filter(|(_, v)| self.select.as_ref().is_some_and(|p| p.matches_offer(v)))
            .map(|(id, _)| *id);
        let upload = matches!(
            self.select.as_ref().map(|p| &p.source),
            Some(PaperSource::Upload)
        );
        let c = PaperChange {
            chat: self.chat,
            before: page.wall.clone(),
            next: self.select.clone(),
            both: self.both,
            revert: self.revert,
            message,
            jpeg: if upload {
                Some(self.picked.as_ref()?.1.clone())
            } else {
                None
            },
        };
        c.valid(page).then_some(c)
    }
    fn pick_file(&mut self, ctx: &Context) {
        if self.picking.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        let worker = std::thread::Builder::new()
            .name("paper-preview".into())
            .spawn(move || {
                let result = account::portrait::pick().and_then(|im| {
                    im.map(|v| Photo::encode(v).map_err(|e| e.to_string()))
                        .transpose()
                });
                let _ = tx.send(result);
                ctx.request_repaint();
            });
        if worker.is_ok() {
            self.picking = Some(rx)
        } else {
            self.issue = Some("Выбор изображения недоступен".into())
        }
    }
    fn receive(&mut self, ctx: &Context) -> Option<String> {
        let result = match self.picking.as_ref()?.try_recv() {
            Ok(v) => v,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(_) => Err("Не удалось прочитать изображение".into()),
        };
        self.picking = None;
        if self.issue.is_some() {
            return None;
        }
        match result {
            Ok(Some(photo)) => {
                let ([normal, blur], jpeg) = photo.upload(ctx);
                if jpeg.len() > 8 * 1024 * 1024 {
                    return Some("Выберите изображение поменьше".into());
                }
                self.picked = Some((
                    Textures {
                        normal,
                        alt: Some(blur),
                    },
                    Arc::new(jpeg),
                ));
                self.choose(Some(ChatPaper {
                    source: PaperSource::Upload,
                    ..Default::default()
                }));
                self.tab = Tab::Custom;
            }
            Ok(None) => (),
            Err(e) => return Some(e),
        }
        None
    }
}
#[derive(Default)]
pub(super) struct Library {
    canvas: Canvas,
    editor: Option<Editor>,
    pending: Option<(Ticket, ChatId)>,
    pub(super) writing: Option<(Ticket, ChatId)>,
    downloads: Vec<(Ticket, PaperFile, bool)>,
    visible: Vec<PaperFile>,
}
impl Library {
    pub(super) fn notice(&mut self, chat: ChatId) {
        if let Some(e) = self.editor.as_mut().filter(|e| e.chat == chat) {
            e.issue = Some("Оформление изменилось. Загрузите актуальный фон.".into());
            e.confirming = false;
        }
    }
    pub(super) fn reset(&mut self) -> Vec<Ticket> {
        let mut cancel = self
            .downloads
            .iter()
            .map(|(t, _, _)| *t)
            .collect::<Vec<_>>();
        if let Some((t, _)) = self.pending.take() {
            cancel.push(t);
        }
        *self = Self {
            writing: self.writing.take(),
            ..Default::default()
        };
        cancel
    }
    pub(super) fn backdrop(
        &mut self,
        p: &Painter,
        r: Rect,
        paper: &ChatPaper,
        page: &ThemePage,
        t: Theme,
    ) {
        self.canvas.draw(
            p,
            r,
            View {
                paper,
                page,
                t,
                mode: Mode::Room,
            },
        );
    }
}
impl Desk {
    pub(in crate::ui::home) fn open_papers(
        &mut self,
        chat: ChatId,
        id: Option<MsgId>,
        prefs: &Prefs,
    ) {
        if !self.shared_available(chat, prefs) || self.active != Some(chat) {
            return;
        }
        let proposed = if let Some(id) = id {
            let Some(m) = self.histories.get(&chat).and_then(|h| h.get(id)) else {
                return;
            };
            if m.outgoing || !m.service || id <= 0 || chat <= 0 {
                return;
            }
            let Some(w) = &m.meta.wallpaper else { return };
            Some((id, w.as_ref().clone()))
        } else {
            None
        };
        let state = &mut self.studio.shared;
        if state.writing.is_some() || state.papers.writing.is_some() {
            self.notify("Дождитесь сохранения оформления");
            return;
        }
        let old = state.pending.take();
        let load = state.papers.pending.take();
        state.papers.editor = Some(Editor::new(chat, proposed, prefs.dark));
        state.papers.visible.clear();
        state.papers.canvas.failed.clear();
        if let Some((t, _, _)) = old {
            self.cancel_read(t);
        }
        if let Some((t, _)) = load {
            self.cancel_read(t);
        }
        self.sheet = Sheet::Papers(chat);
        let ticket = self.request(Request::Papers(chat));
        self.studio.shared.papers.pending = Some((ticket, chat));
    }
    pub(in crate::ui::home) fn papers_ready(
        &mut self,
        chat: ChatId,
        ticket: Ticket,
        result: Result<Reply, String>,
        prefs: &Prefs,
    ) {
        let open = matches!(self.sheet,Sheet::Papers(c) if c==chat)
            && self.active == Some(chat)
            && self.shared_available(chat, prefs);
        let state = &mut self.studio.shared;
        if state.papers.pending != Some((ticket, chat)) {
            return;
        }
        state.papers.pending = None;
        let Some(e) = state
            .papers
            .editor
            .as_mut()
            .filter(|v| v.chat == chat && open && v.issue.is_none())
        else {
            return;
        };
        match result {
            Ok(Reply::Papers(page, list)) if page.chat == chat => {
                e.load(&page, list);
                state.put(page);
            }
            other => {
                e.issue = Some(
                    other
                        .err()
                        .unwrap_or_else(|| "Не удалось открыть фоны".into()),
                )
            }
        }
    }
    fn save_paper(&mut self, chat: ChatId, prefs: &Prefs) {
        if !self.shared_available(chat, prefs)
            || self.active != Some(chat)
            || !matches!(self.sheet,Sheet::Papers(c)if c==chat)
        {
            return;
        }
        let state = &self.studio.shared;
        if state.writing.is_some()
            || state.papers.pending.is_some()
            || state.papers.writing.is_some()
        {
            return;
        }
        let Some(page) = state.cache.get(&chat) else {
            return;
        };
        let Some(edit) = state
            .papers
            .editor
            .as_ref()
            .filter(|v| v.chat == chat && v.confirming)
        else {
            return;
        };
        let Some(change) = edit.change(&page.page) else {
            return;
        };
        if change
            .next
            .as_ref()
            .and_then(ChatPaper::file)
            .is_some_and(|id| !state.papers.canvas.has(id, false))
        {
            return;
        }
        let ticket = self.request(Request::ApplyPaper(Box::new(change)));
        self.studio.shared.papers.writing = Some((ticket, chat));
    }
    pub(in crate::ui::home) fn paper_saved(
        &mut self,
        chat: ChatId,
        ticket: Ticket,
        result: Result<Reply, String>,
        prefs: &Prefs,
    ) {
        let state = &mut self.studio.shared;
        if state.papers.writing != Some((ticket, chat)) {
            return;
        }
        state.papers.writing = None;
        if self.obscured || prefs.streamer {
            state.cache.remove(&chat);
            state.skin = None;
            return;
        }
        let open = matches!(self.sheet,Sheet::Papers(c)if c==chat) && self.active == Some(chat);
        match result {
            Ok(Reply::ThemePage(page)) if page.chat == chat => {
                if open {
                    if let Some(e) = state.papers.editor.as_mut()
                        && matches!(
                            e.select.as_ref().map(|v| &v.source),
                            Some(PaperSource::Upload)
                        )
                        && let Some(file) = page
                            .wall
                            .current
                            .as_ref()
                            .and_then(ChatPaper::file)
                            .filter(|v| !v.pattern)
                        && let Some((textures, _)) = e.picked.take()
                    {
                        state.papers.canvas.insert(file, false, textures);
                    }
                    self.sheet = Sheet::None;
                    state.papers.editor = None;
                }
                state.put(page);
                self.notify(
                    if !prefs.shared_themes || self.local.styles.contains_key(&chat) {
                        "Фон изменён. Здесь действует локальное оформление"
                    } else {
                        "Фон чата обновлён"
                    },
                );
            }
            other => {
                let msg = other
                    .err()
                    .unwrap_or_else(|| "Не удалось подтвердить изменение фона".into());
                self.theme_notice(chat);
                if open && let Some(e) = &mut self.studio.shared.papers.editor {
                    e.issue = Some(msg)
                } else {
                    self.notify(msg)
                }
            }
        }
    }
}

impl Desk {
    pub(in crate::ui::home) fn paper_tick(&mut self, ctx: &Context, prefs: &Prefs) {
        let active = self.active.filter(|&id| self.shared_available(id, prefs));
        let open = matches!(self.sheet,Sheet::Papers(chat) if active==Some(chat));
        if !open && matches!(self.sheet, Sheet::Papers(_)) {
            self.sheet = Sheet::None;
        }
        let shown =
            active.filter(|&id| prefs.shared_themes && !self.local.styles.contains_key(&id));
        let mut cancel = Vec::new();
        let state = &mut self.studio.shared;
        let lib = &mut state.papers;
        if !open {
            lib.editor = None;
            lib.visible.clear();
            if let Some((t, _)) = lib.pending.take() {
                cancel.push(t);
            }
        }
        let note = lib.editor.as_mut().and_then(|e| e.receive(ctx));
        let current = shown
            .and_then(|id| state.cache.get(&id))
            .and_then(|v| v.page.wall.current.as_ref())
            .and_then(ChatPaper::file);
        let preview = lib
            .editor
            .as_ref()
            .filter(|e| e.issue.is_none())
            .and_then(|e| e.select.as_ref())
            .and_then(ChatPaper::file);
        let required = [preview, current];
        // When two full files fit, keep the open chat across changes in the picker.
        if preview != current
            && preview.is_some_and(|k| !lib.canvas.has(k, false))
            && lib.canvas.full.len() == 2
            && Some(lib.canvas.full[0].key) == current
        {
            lib.canvas.full.rotate_left(1);
        }
        lib.downloads.retain(|&(ticket, file, thumb)| {
            let wanted = if thumb {
                open && lib.visible.contains(&file) && !required.contains(&Some(file))
            } else {
                required.contains(&Some(file))
            };
            if !wanted {
                cancel.push(ticket)
            }
            wanted
        });
        if (self.obscured || prefs.streamer || (!prefs.shared_themes && !open))
            && (!lib.canvas.full.is_empty() || !lib.canvas.small.is_empty())
        {
            lib.canvas = Canvas::default()
        }
        let mut next = Vec::new();
        if lib.downloads.len() < 3 {
            for (file, thumb) in required
                .into_iter()
                .flatten()
                .map(|v| (v, false))
                .chain(lib.visible.iter().map(|&v| (v, true)))
            {
                if lib.canvas.wants(file, thumb)
                    && !lib.downloads.iter().any(|&(_, k, _)| k == file)
                    && !next.iter().any(|&(k, _)| k == file)
                    && (!thumb || !required.contains(&Some(file)))
                {
                    next.push((file, thumb));
                    if next.len() + lib.downloads.len() >= 3 {
                        break;
                    }
                }
            }
        }
        lib.visible.clear();
        if let Some(e) = note {
            self.notify(e)
        }
        for t in cancel {
            self.cancel_read(t)
        }
        for (file, thumb) in next {
            let ticket = self.request(Request::PaperPixels(file, thumb));
            self.studio
                .shared
                .papers
                .downloads
                .push((ticket, file, thumb));
        }
    }
    pub(in crate::ui::home) fn paper_loaded(
        &mut self,
        file: PaperFile,
        thumb: bool,
        ticket: Ticket,
        result: Result<Reply, String>,
        ctx: &Context,
        prefs: &Prefs,
    ) {
        let lib = &mut self.studio.shared.papers;
        let Some(i) = lib
            .downloads
            .iter()
            .position(|&key| key == (ticket, file, thumb))
        else {
            return;
        };
        lib.downloads.swap_remove(i);
        if self.obscured || prefs.streamer {
            return;
        }
        if let Ok(Reply::PaperPixels(source, alt)) = result {
            lib.canvas
                .insert(file, thumb, Textures::upload(ctx, *source, alt.map(|v| *v)));
        } else {
            if lib.canvas.failed.len() >= 640 {
                lib.canvas.failed.clear()
            }
            lib.canvas.failed.insert((file, thumb));
        }
        ctx.request_repaint();
    }
}
