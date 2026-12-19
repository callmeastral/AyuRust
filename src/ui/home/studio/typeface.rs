use super::*;
use crate::settings::{FamilyNames, Lettering};
use fonts::{Choice, Loaded};
use std::sync::Arc;
mod panel;
type Catalog = Arc<Vec<Choice>>;
#[derive(Default)]
pub(super) struct Library {
    editor: Option<Editor>,
    catalog: Option<Catalog>,
    listing: Option<mpsc::Receiver<Catalog>>,
    saved: Loaded,
    preview: Loaded,
    waiting: Option<mpsc::Receiver<Loaded>>,
    requested: Option<FamilyNames>,
    refresh: bool,
    next_frame: bool,
}
struct Editor {
    design: Lettering,
    size: f32,
    list: Option<bool>,
    filter: String,
    visible: Vec<usize>,
    indexed: bool,
    scroll: Scroll,
    controls: Scroll,
}
impl Editor {
    fn new(prefs: &Prefs) -> Self {
        Self {
            design: prefs.lettering.clone(),
            size: prefs.font_size,
            list: None,
            filter: String::new(),
            visible: Vec::new(),
            indexed: false,
            scroll: Default::default(),
            controls: Default::default(),
        }
    }
    fn picker(&mut self, code: Option<bool>) {
        self.list = code;
        self.filter.clear();
        self.visible.clear();
        self.indexed = false;
        self.scroll.jump(0.);
    }
    fn use_family(&mut self, code: bool, family: String) {
        if code {
            self.design.families.code = family
        } else {
            self.design.families.body = family
        }
        self.picker(None);
    }
}
fn run<T: Send + 'static>(
    ctx: &Context,
    name: &str,
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<mpsc::Receiver<T>> {
    let (tx, rx) = mpsc::channel();
    let ctx = ctx.clone();
    std::thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            let _ = tx.send(work());
            ctx.request_repaint();
        })
        .ok()?;
    Some(rx)
}
impl Library {
    fn tick(&mut self, ctx: &Context, prefs: &Prefs) -> bool {
        if let Some(rx) = &self.listing {
            match rx.try_recv() {
                Ok(names) => {
                    self.listing = None;
                    self.catalog = Some(names);
                }
                Err(mpsc::TryRecvError::Empty) => (),
                Err(_) => {
                    self.listing = None;
                    self.catalog = Some(Default::default());
                }
            }
        }
        if self.editor.as_ref().is_some_and(|e| e.list.is_some())
            && self.catalog.is_none()
            && self.listing.is_none()
        {
            self.listing = run(ctx, "font-catalog", fonts::catalog);
            if self.listing.is_none() {
                self.catalog = Some(Default::default());
            }
        }
        if let Some(rx) = &self.waiting {
            let result = match rx.try_recv() {
                Ok(v) => Some(v),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(_) => self.requested.clone().map(Loaded::fallback),
            };
            if let Some(v) = result {
                self.waiting = None;
                self.requested = None;
                if v.names == prefs.lettering.families {
                    self.saved = v;
                    self.refresh = true;
                } else if self
                    .editor
                    .as_ref()
                    .is_some_and(|e| e.design.families == v.names)
                {
                    self.preview = v;
                    self.refresh = true;
                }
            }
        }
        let desired = &prefs.lettering.families;
        let mut load = None;
        if desired != &self.saved.names {
            if desired == &self.preview.names || desired.standard() {
                self.saved = if desired.standard() {
                    Loaded::default()
                } else {
                    self.preview.clone()
                };
                self.refresh = true;
            } else {
                load = Some(desired)
            }
        }
        if let Some(e) = &self.editor {
            let chosen = &e.design.families;
            if chosen != &self.preview.names {
                if chosen == &self.saved.names || chosen.standard() {
                    self.preview = if chosen.standard() {
                        Loaded::default()
                    } else {
                        self.saved.clone()
                    };
                    self.refresh = true;
                } else if load.is_none() {
                    load = Some(chosen)
                }
            }
        } else if !self.preview.names.standard() {
            self.preview = Loaded::default();
            self.refresh = true;
        }
        if self.waiting.is_none()
            && let Some(key) = load
        {
            let names = key.clone();
            self.requested = Some(names.clone());
            self.waiting = run(ctx, "reader-font", move || fonts::resolve(names));
            if self.waiting.is_none() {
                let failed = Loaded::fallback(key.clone());
                if desired == key {
                    self.saved = failed;
                } else {
                    self.preview = failed;
                }
                self.requested = None;
                self.refresh = true;
            }
        }
        let invalidate = self.next_frame || self.refresh;
        self.next_frame = self.refresh;
        if self.refresh {
            fonts::apply(ctx, &self.saved, &self.preview);
            self.refresh = false;
        }
        invalidate
    }
}
impl Desk {
    pub(in crate::ui::home) fn open_lettering(&mut self, prefs: &Prefs) {
        self.studio.typeface.editor = Some(Editor::new(prefs));
        self.sheet = Sheet::Lettering;
    }
    pub(in crate::ui::home) fn typeface_back(&mut self) {
        if let Some(e) = self.studio.typeface.editor.as_mut()
            && e.list.is_some()
        {
            e.picker(None);
        } else {
            self.settings_page = SettingsPage::Appearance;
            self.sheet = Sheet::Settings;
        }
    }
    pub(in crate::ui::home) fn font_tick(&mut self, ctx: &Context, prefs: &Prefs) {
        let state = &mut self.studio.typeface;
        if !matches!(self.sheet, Sheet::Lettering) {
            state.editor = None;
        }
        if state.tick(ctx, prefs) {
            // The glyph atlas may switch this pass or on the following one.
            self.viewport.clear_layouts();
        }
    }
    pub(in crate::ui::home) fn demo_type(&mut self, scene: &str, prefs: &mut Prefs) {
        let library = &mut self.studio.typeface;
        let mut style = Lettering {
            leading: 146,
            spacing: 2,
            ..Default::default()
        };
        style.families.body = "Georgia".into();
        style.families.code = "Consolas".into();
        let large = scene.ends_with("-max");
        let size = if large { 24. } else { 17. };
        if large {
            style.leading = 180;
            style.spacing = 15;
            style.heavier = true;
        }
        let loaded = fonts::resolve(style.families.clone());
        if matches!(scene, "font-bench" | "type-chat" | "type-chat-max") {
            prefs.lettering = style;
            prefs.font_size = size;
            if large {
                self.draft.text =
                    "Загляни на минуту, когда освободишься. Встречаемся в 15:30.".into();
                self.focus_composer = true;
            }
            library.saved = loaded;
        } else {
            let mut editor = Editor::new(prefs);
            editor.design = style;
            editor.size = size;
            if matches!(scene, "font-picker" | "code-font") {
                editor.picker(Some(scene == "code-font"));
                library.catalog = Some(fonts::catalog());
            }
            library.editor = Some(editor);
            library.preview = loaded;
            self.sheet = Sheet::Lettering;
        }
        library.refresh = true;
    }
}
