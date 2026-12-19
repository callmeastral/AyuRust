//! Windows notification icon tied to the lifetime of our own winit window.
//! All Win32 calls are made on the thread that created that window.
use eframe::egui::Context;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    ptr,
    rc::{Rc, Weak},
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
    UI::{Shell::*, WindowsAndMessaging::*},
};

const MESSAGE: u32 = WM_APP + 0x351;
const ICON_ID: u32 = 17;
const SUBCLASS: usize = 0x41797552;
const KEY_SELECT: u32 = NIN_SELECT | 1;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    Open,
    OpenAlert,
    Dark,
    Streamer,
    Lock,
    Exit,
    Lost,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct State {
    pub dark: bool,
    pub streamer: bool,
    pub show_streamer: bool,
    pub can_lock: bool,
    pub locked: bool,
    pub badge: u32,
}
struct Host {
    window: HWND,
    ctx: Context,
    restart: u32,
    full_state: Cell<State>,
    action: Cell<Option<Action>>,
    attached: Cell<bool>,
    present: Cell<bool>,
}

thread_local! {
    // No raw Rust pointers cross the WndProc boundary. A reentrant menu
    // may dispatch another message or even close the window.
    static HOSTS:RefCell<HashMap<usize,Weak<Host>>>=RefCell::new(HashMap::new());
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
// A displayed sender or caption is remote input. Avoid control characters,
// direction overrides, and incomplete UTF-16 surrogate pairs in the shell.
fn fill_line(dest: &mut [u16], src: &str) {
    dest.fill(0);
    let mut len = 0;
    for mut c in src.chars() {
        if matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}') {
            continue;
        }
        if c.is_control() || c.is_whitespace() {
            c = ' ';
        }
        if len + c.len_utf16() >= dest.len() {
            break;
        }
        len += c.encode_utf16(&mut dest[len..]).len();
    }
}
fn data(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: ICON_ID,
        ..Default::default()
    }
}
fn tip(state: State) -> String {
    if state.locked {
        "AyuRust · Заблокирован".into()
    } else if state.streamer || state.badge == 0 {
        "AyuRust".into()
    } else {
        format!("AyuRust · Непрочитанных сообщений — {}", state.badge)
    }
}

impl Host {
    fn send(&self, event: Action) {
        if self.action.get() != Some(Action::Exit) {
            self.action.set(Some(event));
        }
        self.ctx.request_repaint();
    }
    fn register(&self) -> bool {
        let mut d = data(self.window);
        d.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP;
        d.uCallbackMessage = MESSAGE;
        #[cfg(test)]
        {
            d.uFlags |= NIF_STATE;
            d.dwState = NIS_HIDDEN;
            d.dwStateMask = NIS_HIDDEN;
        }
        let words = wide(&tip(self.full_state.get()));
        d.szTip[..words.len()].copy_from_slice(&words);
        // Resource 1 is the shared executable icon. LoadIconW keeps ownership.
        unsafe {
            let instance = GetWindowLongPtrW(self.window, GWLP_HINSTANCE) as *mut _;
            d.hIcon = LoadIconW(instance, ptr::without_provenance(1));
            if d.hIcon.is_null() {
                d.hIcon = LoadIconW(ptr::null_mut(), IDI_APPLICATION);
            }
            if Shell_NotifyIconW(NIM_ADD, &d) == 0 {
                return false;
            }
            self.present.set(true);
            d.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            if Shell_NotifyIconW(NIM_SETVERSION, &d) == 0 {
                self.delete();
                return false;
            }
        }
        true
    }
    fn delete(&self) {
        if self.present.replace(false) {
            // The icon is identified by the app's own HWND and id.
            unsafe {
                Shell_NotifyIconW(NIM_DELETE, &data(self.window));
            }
        }
    }
    fn detach(&self) {
        if !self.attached.replace(false) {
            return;
        }
        self.delete();
        let _ = HOSTS.try_with(|map| {
            map.borrow_mut().remove(&(self.window as usize));
        });
        // Same-thread removal, using the same identity as installation.
        unsafe {
            RemoveWindowSubclass(self.window, Some(callback), SUBCLASS);
        }
    }
    fn menu(&self, wparam: WPARAM) {
        let state = self.full_state.get();
        // TrackPopupMenu runs its own message loop. Nothing here holds a
        // RefCell borrow or mutably borrows an app component during that call.
        let selected = unsafe {
            let menu = CreatePopupMenu();
            if menu.is_null() {
                return;
            }
            let add = |id: usize, label: &str, checked: bool| {
                let flags = if checked {
                    MF_STRING | MF_CHECKED
                } else {
                    MF_STRING
                };
                AppendMenuW(menu, flags, id, wide(label).as_ptr());
            };
            add(1, "Открыть AyuRust", false);
            AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
            if !state.locked {
                add(2, "Тёмная тема", state.dark);
                if state.show_streamer {
                    add(3, "Режим стримера", state.streamer);
                }
                if state.can_lock {
                    add(4, "Заблокировать", false);
                }
                AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null());
            }
            add(5, "Выйти из приложения", false);
            let mut pos = POINT {
                x: wparam as i16 as i32,
                y: (wparam >> 16) as i16 as i32,
            };
            if pos.x == -1 && pos.y == -1 {
                GetCursorPos(&mut pos);
            }
            SetForegroundWindow(self.window);
            let choice = TrackPopupMenu(
                menu,
                TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
                pos.x,
                pos.y,
                0,
                self.window,
                ptr::null(),
            );
            DestroyMenu(menu);
            if self.attached.get() {
                PostMessageW(self.window, WM_NULL, 0, 0);
            }
            choice
        };
        if !self.attached.get() {
            return;
        }
        let now = self.full_state.get();
        match selected {
            1 => self.send(Action::Open),
            2 if !now.locked => self.send(Action::Dark),
            3 if !now.locked => self.send(Action::Streamer),
            4 if now.can_lock && !now.locked => self.send(Action::Lock),
            5 => self.send(Action::Exit),
            _ => (),
        }
    }
}
unsafe extern "system" fn callback(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _id: usize,
    _ref: usize,
) -> LRESULT {
    let active = HOSTS
        .try_with(|map| {
            map.try_borrow()
                .ok()
                .and_then(|m| m.get(&(hwnd as usize)).and_then(Weak::upgrade))
        })
        .ok()
        .flatten();
    if let Some(host) = active {
        if msg == MESSAGE && (l as u32 >> 16) == ICON_ID {
            match l as u32 & 0xffff {
                NIN_SELECT | KEY_SELECT => host.send(Action::Open),
                NIN_BALLOONUSERCLICK => host.send(Action::OpenAlert),
                WM_CONTEXTMENU => host.menu(w),
                _ => (),
            }
            return 0;
        }
        if msg == host.restart && msg != 0 {
            host.present.set(false);
            if !host.register() {
                host.send(Action::Lost);
            }
        }
        if msg == WM_NCDESTROY {
            host.detach();
        }
    }
    // Let winit handle all messages that are not for this icon.
    unsafe { DefSubclassProc(hwnd, msg, w, l) }
}

pub(super) struct Tray(Rc<Host>);
impl Tray {
    pub fn create(frame: &eframe::Frame, ctx: &Context) -> Option<Self> {
        let RawWindowHandle::Win32(h) = frame.window_handle().ok()?.as_raw() else {
            return None;
        };
        Self::install(h.hwnd.get() as HWND, ctx)
    }
    pub(super) fn install(window: HWND, ctx: &Context) -> Option<Self> {
        let restart = unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) };
        if restart == 0 {
            return None;
        }
        let h = Rc::new(Host {
            window,
            ctx: ctx.clone(),
            restart,
            full_state: Cell::default(),
            action: Cell::default(),
            present: Cell::new(false),
            attached: Cell::new(false),
        });
        if HOSTS.with(|map| map.borrow().contains_key(&(window as usize))) {
            return None;
        }
        if unsafe { SetWindowSubclass(window, Some(callback), SUBCLASS, 0) } == 0 {
            return None;
        }
        h.attached.set(true);
        HOSTS.with(|map| {
            map.borrow_mut().insert(window as usize, Rc::downgrade(&h));
        });
        let tray = Self(h);
        if tray.0.register() { Some(tray) } else { None }
    }
    #[cfg(test)]
    pub fn trigger(&self, action: Action) {
        self.0.send(action);
    }
    pub fn take(&self) -> Option<Action> {
        self.0.action.take()
    }
    pub fn ready(&self) -> bool {
        self.0.present.get() && self.0.attached.get()
    }
    pub fn show_banner(&self, title: &str, summary: &str, sound: bool) {
        if !self.ready() {
            return;
        }
        let state = self.0.full_state.get();
        if state.locked || state.streamer {
            return;
        }
        let mut d = data(self.0.window);
        d.uFlags = NIF_INFO | NIF_REALTIME;
        d.dwInfoFlags = NIIF_INFO | NIIF_RESPECT_QUIET_TIME | if sound { 0 } else { NIIF_NOSOUND };
        fill_line(&mut d.szInfoTitle, title);
        fill_line(&mut d.szInfo, summary);
        unsafe {
            Shell_NotifyIconW(NIM_MODIFY, &d);
        }
    }
    pub fn update(&self, state: State) {
        let old = self.0.full_state.replace(state);
        if !self.ready() || old == state {
            return;
        }
        if state.locked && !old.locked || state.streamer && !old.streamer {
            let mut d = data(self.0.window);
            d.uFlags = NIF_INFO;
            unsafe {
                Shell_NotifyIconW(NIM_MODIFY, &d);
            }
        }
        if tip(old) == tip(state) {
            return;
        }
        let mut d = data(self.0.window);
        d.uFlags = NIF_TIP | NIF_SHOWTIP;
        let words = wide(&tip(state));
        d.szTip[..words.len()].copy_from_slice(&words);
        if unsafe { Shell_NotifyIconW(NIM_MODIFY, &d) } == 0 {
            self.0.send(Action::Lost);
        }
    }
}
impl Drop for Tray {
    fn drop(&mut self) {
        self.0.detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn notification_buffers_do_not_split_unicode_or_allow_control_sequences() {
        let mut a = [0_u16; 5];
        fill_line(&mut a, "я😀тx");
        assert_eq!(String::from_utf16(&a[..4]).unwrap(), "я😀т");
        assert_eq!(a[4], 0);
        fill_line(&mut a, "abc😀");
        assert_eq!(a, [97, 98, 99, 0, 0]);
        fill_line(&mut a, "q\u{202e}\0\nz");
        assert_eq!(String::from_utf16(&a[..4]).unwrap(), "q  z");
    }
    #[test]
    fn tooltip_hides_unread_count_while_locked_or_streaming() {
        let mut s = State {
            badge: 149,
            ..Default::default()
        };
        assert!(tip(s).contains("149"));
        s.streamer = true;
        assert!(!tip(s).contains("149"));
        s.streamer = false;
        s.locked = true;
        assert!(!tip(s).contains("149"));
        s.badge = u32::MAX;
        assert!(wide(&tip(s)).len() <= 128);
    }
    #[test]
    fn own_hidden_window_adds_removes_and_dispatches_a_notification_icon() {
        struct Window(HWND);
        impl Drop for Window {
            fn drop(&mut self) {
                unsafe {
                    if IsWindow(self.0) != 0 {
                        DestroyWindow(self.0);
                    }
                }
            }
        }
        // This is a separate, invisible test-only window on this test's thread.
        let win = Window(unsafe {
            CreateWindowExW(
                0,
                wide("STATIC").as_ptr(),
                wide("AyuRust-test").as_ptr(),
                WS_POPUP,
                0,
                0,
                16,
                16,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null(),
            )
        });
        assert!(!win.0.is_null());
        let ctx = Context::default();
        let tray = Tray::install(win.0, &ctx).expect("interactive Windows shell");
        assert!(tray.ready());
        assert!(Tray::install(win.0, &ctx).is_none());
        tray.update(State {
            badge: 100,
            ..Default::default()
        });
        let notify = |id: u32, action: u32| unsafe {
            SendMessageW(win.0, MESSAGE, 0, ((id << 16) | action) as isize)
        };
        notify(ICON_ID + 1, NIN_SELECT);
        assert_eq!(tray.take(), None);
        notify(ICON_ID, NIN_SELECT);
        assert_eq!(tray.take(), Some(Action::Open));
        notify(ICON_ID, KEY_SELECT);
        assert_eq!(tray.take(), Some(Action::Open));
        assert_eq!(unsafe { IsWindowVisible(win.0) }, 0);
        drop(tray);
        assert!(HOSTS.with(|v| v.borrow().is_empty()));
        let tray = Tray::install(win.0, &ctx).unwrap();
        unsafe {
            DestroyWindow(win.0);
        }
        assert!(!tray.ready());
        assert!(HOSTS.with(|v| v.borrow().is_empty()));
    }
}
