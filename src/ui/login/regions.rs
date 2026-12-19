use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
struct Region {
    iso: String,
    name: String,
    dial: String,
    lower: String,
}
impl Region {
    fn new(iso: String, name: String, dial: String) -> Option<Self> {
        if iso.len() != 2 || !iso.bytes().all(|v| v.is_ascii_alphabetic()) || name.is_empty() {
            return None;
        }
        let dial = dial.trim().trim_start_matches('+').replace([' ', '-'], "");
        if dial.len() > 5
            || dial.is_empty()
            || dial.starts_with('0')
            || !dial.bytes().all(|v| v.is_ascii_digit())
        {
            return None;
        }
        Some(Self {
            iso,
            dial,
            lower: name.to_lowercase(),
            name,
        })
    }
    fn rank(&self, query: &str) -> u8 {
        if self.lower == query
            || self.iso.eq_ignore_ascii_case(query)
            || self.dial == query.trim_start_matches('+')
        {
            0
        } else if self.lower.starts_with(query)
            || self.dial.starts_with(query.trim_start_matches('+'))
        {
            1
        } else if self.lower.split_whitespace().any(|v| v.starts_with(query)) {
            2
        } else {
            3
        }
    }
    fn matches(&self, query: &str) -> bool {
        query.is_empty()
            || self.lower.contains(query)
            || self.iso.eq_ignore_ascii_case(query)
            || self
                .dial
                .starts_with(query.strip_prefix('+').unwrap_or(query))
    }
}

#[cfg(windows)]
fn load() -> Vec<Region> {
    use windows_sys::Win32::Globalization::*;
    // The callback is invoked synchronously by EnumSystemGeoNames. The
    // location string only lives for this invocation. Copy it before return.
    unsafe extern "system" fn collect(location: *const u16, data: isize) -> i32 {
        if location.is_null() || data == 0 {
            return 1;
        }
        let read = |kind| {
            let mut buffer = [0u16; 256];
            let size =
                unsafe { GetGeoInfoEx(location, kind, buffer.as_mut_ptr(), buffer.len() as i32) };
            if size <= 0 {
                return String::new();
            }
            let n = buffer.iter().position(|&v| v == 0).unwrap_or(buffer.len());
            String::from_utf16_lossy(&buffer[..n])
        };
        let iso = read(GEO_ISO2);
        if let Some(r) = Region::new(iso, read(GEO_FRIENDLYNAME), read(GEO_DIALINGCODE)) {
            let target = unsafe { &mut *(data as *mut Vec<Region>) };
            target.push(r);
        }
        1
    }
    let mut rows: Vec<Region> = Vec::new();
    let _ = unsafe {
        EnumSystemGeoNames(
            GEOCLASS_NATION as u32,
            Some(collect),
            (&mut rows as *mut Vec<Region>) as isize,
        )
    };
    rows
}
#[cfg(not(windows))]
fn load() -> Vec<Region> {
    Vec::new()
}

fn regions() -> &'static [Region] {
    static ALL: std::sync::OnceLock<Vec<Region>> = std::sync::OnceLock::new();
    ALL.get_or_init(|| {
        let mut rows = load();
        rows.sort_by(|a, b| a.lower.cmp(&b.lower));
        rows.dedup_by(|a, b| a.iso == b.iso);
        rows
    })
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    #[test]
    fn windows_region_catalog_matches_phone_prefixes() {
        let rows = regions();
        assert!(
            rows.len() > 150,
            "{} entries, {:?}",
            rows.len(),
            rows.first()
        );
        for (iso, dial) in [
            ("KZ", "7"),
            ("RU", "7"),
            ("DE", "49"),
            ("US", "1"),
            ("UA", "380"),
        ] {
            let v = rows.iter().find(|r| r.iso == iso).unwrap();
            assert_eq!(v.dial, dial, "{}", v.name);
            assert!(v.matches(iso) && v.matches(&format!("+{dial}")) && v.matches(&v.lower));
        }
    }
}

pub(super) fn prefix(digits: &str) -> Option<&'static str> {
    regions()
        .iter()
        .filter(|v| digits.starts_with(&v.dial))
        .max_by_key(|v| v.dial.len())
        .map(|v| v.dial.as_str())
}

fn change_prefix(input: &str, region: &Region) -> String {
    let digits = Zeroizing::new(
        input
            .chars()
            .filter(char::is_ascii_digit)
            .collect::<String>(),
    );
    let rest = if input.trim().starts_with('+') {
        prefix(&digits)
            .and_then(|code| digits.strip_prefix(code))
            .unwrap_or(&digits)
    } else if digits.len() >= 7 {
        digits.strip_prefix(&region.dial).unwrap_or(&digits)
    } else {
        &digits
    };
    format!("+{} {rest}", region.dial)
}

#[derive(Default)]
pub(super) struct Picker {
    pub open: bool,
    pub query: String,
    selected: Option<&'static Region>,
    focus: bool,
    at: usize,
}
impl Picker {
    pub fn start(&mut self) {
        self.open = true;
        self.query.clear();
        self.focus = true;
        self.at = 0;
    }
    pub fn button(&mut self, ui: &Ui, r: Rect, input: &str, t: Theme) {
        let resp = hit(ui, "dial", r).on_hover_text("Код страны");
        let p = ui.painter();
        soft_rect(
            p,
            r,
            11,
            if resp.hovered() { t.hover } else { t.surface },
            t.border,
        );
        let value = self
            .selected
            .filter(|c| input.trim_start_matches('+').starts_with(&c.dial));
        let label = value.map_or("Страна", |c| c.iso.as_str());
        text(
            p,
            r.center() - vec2(8., 0.),
            Align2::CENTER_CENTER,
            label,
            bold(13.),
            if value.is_some() { t.accent } else { t.soft },
        );
        icon(p, Icon::Down, r.right_center() - vec2(13., 0.), 13., t.dim);
        if resp.clicked() {
            self.start();
        }
    }
    pub fn present(&mut self, ctx: &Context, input: &mut String, t: Theme) -> bool {
        let mut selected = None;
        let mut close = false;
        let size = vec2(420., 574.).min(ctx.content_rect().size() - vec2(26., 26.));
        let modal = Modal::new(Id::unique("dialing-regions"))
            .frame(Frame::NONE)
            .backdrop_color(alpha(Color32::BLACK, if t.dark { 145 } else { 78 }))
            .show(ctx, |ui| {
                let (r, _) = ui.allocate_exact_size(size, Sense::hover());
                let mut u = child(ui, "country-codes", r);
                let p = u.painter().clone();
                soft_rect(&p, r, 19, t.panel, t.border);
                text(
                    &p,
                    r.min + vec2(22., 31.),
                    Align2::LEFT_CENTER,
                    "Страна или регион",
                    bold(19.),
                    t.text,
                );
                if icon_button(
                    &u,
                    "close",
                    r.right_top() + vec2(-28., 31.),
                    Icon::Close,
                    "Закрыть",
                    t,
                )
                .clicked()
                {
                    close = true;
                }
                let down = u.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown));
                let up = u.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp));
                let moved = down || up;
                let search = xy(r.left() + 18., r.top() + 61., r.width() - 36., 39.);
                let f = field(
                    &mut u,
                    "region-search",
                    search,
                    &mut self.query,
                    "Страна, сокращение или код",
                    false,
                    t,
                );
                if std::mem::take(&mut self.focus) {
                    f.request_focus();
                }
                if f.changed() {
                    self.at = 0;
                }
                let query = self.query.trim().to_lowercase();
                let mut rows = regions()
                    .iter()
                    .filter(|r| r.matches(&query))
                    .collect::<Vec<_>>();
                if !query.is_empty() {
                    rows.sort_by_key(|v| v.rank(&query));
                }
                if up {
                    self.at = self.at.saturating_sub(1);
                }
                if down {
                    self.at = self.at.saturating_add(1);
                }
                self.at = self.at.min(rows.len().saturating_sub(1));
                if f.lost_focus() && u.input(|i| i.key_pressed(Key::Enter)) {
                    selected = rows.get(self.at).copied();
                    self.focus = true;
                }
                let list = xy(
                    r.left() + 11.,
                    search.bottom() + 10.,
                    r.width() - 22.,
                    r.bottom() - search.bottom() - 24.,
                );
                if rows.is_empty() {
                    text(
                        &p,
                        list.center(),
                        Align2::CENTER_CENTER,
                        "Страна не найдена",
                        normal(14.),
                        t.soft,
                    );
                    return;
                }
                let mut body = child(&mut u, "countries", list);
                let mut scroll = ScrollArea::vertical()
                    .id_salt("region-scroll")
                    .auto_shrink(false);
                if moved || f.changed() || f.gained_focus() {
                    let offset = (self.at as f32 * 44. - list.height() * 0.45).max(0.);
                    scroll = scroll.vertical_scroll_offset(offset);
                }
                scroll.show_viewport(&mut body, |ui, viewport| {
                    let w = ui.available_width() - 6.;
                    let top = ui.cursor().min;
                    ui.set_min_height(rows.len() as f32 * 44.);
                    let first = (viewport.top() / 44.).floor().max(0.) as usize;
                    let end = rows
                        .len()
                        .min((viewport.bottom() / 44.).ceil() as usize + 1);
                    for (i, c) in rows.iter().enumerate().take(end).skip(first) {
                        let row = xy(top.x, top.y + i as f32 * 44., w, 42.);
                        let response = hit(ui, ("country", &c.iso), row);
                        let p = ui.painter();
                        if response.hovered() || i == self.at {
                            p.rect_filled(row, 10, if i == self.at { t.selected } else { t.hover });
                        }
                        let at = row.left_center() + vec2(26., 0.);
                        text(p, at, Align2::CENTER_CENTER, &c.iso, bold(12.), t.dim);
                        line(
                            p,
                            at + vec2(25., 0.),
                            w - 125.,
                            &c.name,
                            normal(14.),
                            t.text,
                        );
                        text(
                            p,
                            row.right_center() - vec2(13., 0.),
                            Align2::RIGHT_CENTER,
                            format!("+{}", c.dial),
                            bold(13.5),
                            t.accent,
                        );
                        if response.clicked() {
                            selected = Some(*c);
                        }
                    }
                });
            });
        if let Some(region) = selected {
            *input = change_prefix(input, region);
            self.selected = Some(region);
            close = true;
        }
        if close || modal.should_close() {
            self.open = false;
            self.query.clear();
            return true;
        }
        false
    }
}
