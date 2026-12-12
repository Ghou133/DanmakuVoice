//! Optional Explorer tray. All windows, icons, menus and Shell calls live on
//! one dedicated message thread; the GUI receives only idempotent intents.
use std::{
    cell::{Cell, OnceCell},
    io,
    ptr::{null, null_mut},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicBool, AtomicU8, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::{Shell::*, WindowsAndMessaging::*},
};

const ICON_ID: u32 = 1;
const CALLBACK: u32 = WM_APP + 70;
const LOCALE: u32 = WM_APP + 71;
const STOP: u32 = WM_APP + 72;
const SHOW: u8 = 1;
const QUIT: u8 = 2;
const HIDE: u8 = 3;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayAction {
    Show,
    Hide,
    Quit,
}

struct Public {
    ctx: eframe::egui::Context,
    resume: crate::visibility::Resume,
    pending: AtomicU8,
    english: AtomicBool,
    registered: AtomicBool,
    recover_taskbar: AtomicBool,
}
impl Public {
    fn notify(&self, intent: u8) {
        // Keep the latest visibility intent. A pending quit takes precedence.
        let changed = self
            .pending
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |prev| {
                (prev != QUIT && prev != intent).then_some(intent)
            });
        if changed.is_ok() {
            // The tray has a separate thread. During a capture paint the
            // current viewport can be the overlay, which never drains tray
            // commands, especially with the lake minimized or occluded.
            self.ctx.request_repaint_of(eframe::egui::ViewportId::ROOT);
            if intent == SHOW {
                self.resume.notify();
            }
        }
    }

    fn registration(&self, ready: bool) {
        if self.registered.swap(ready, Ordering::AcqRel) == ready {
            return;
        }
        if !ready {
            self.recover_taskbar.store(true, Ordering::Release);
        }
        self.ctx.request_repaint_of(eframe::egui::ViewportId::ROOT);
    }

    fn set_language(&self, english: bool) -> bool {
        self.english.swap(english, Ordering::AcqRel) != english
    }
    fn labels(&self) -> (&'static str, &'static str, &'static str, &'static str) {
        labels(self.english.load(Ordering::Acquire))
    }
    fn take(&self) -> Option<TrayAction> {
        match self.pending.swap(0, Ordering::AcqRel) {
            SHOW => Some(TrayAction::Show),
            HIDE if self.registered.load(Ordering::Acquire) => Some(TrayAction::Hide),
            QUIT => Some(TrayAction::Quit),
            _ => None,
        }
    }
}

// TLS is accessed by shared reference only. Shell/menu operations can reenter
// the procedure; never hold a RefCell borrow or mutex across a Win32 call.
struct Ui {
    public: Arc<Public>,
    icon: HICON,
    explorer_created: u32,
    v4: Cell<bool>,
    menu_open: Cell<bool>,
}
thread_local! { static UI: OnceCell<Ui> = const { OnceCell::new() }; }

pub struct Tray {
    public: Arc<Public>,
    hwnd: usize,
    thread_id: u32,
    join: Option<JoinHandle<()>>,
}
impl Tray {
    pub(crate) fn resume(&self) -> crate::visibility::Resume {
        self.public.resume.clone()
    }

    pub fn start(ctx: eframe::egui::Context, english: bool) -> Result<Self, String> {
        let public = Arc::new(Public {
            ctx,
            resume: Default::default(),
            pending: AtomicU8::new(0),
            english: AtomicBool::new(english),
            registered: AtomicBool::new(false),
            recover_taskbar: AtomicBool::new(false),
        });
        let shared = public.clone();
        let (tx, rx) = mpsc::sync_channel(1);
        let join = thread::Builder::new()
            .name("native-tray".into())
            .spawn(move || run(shared, tx))
            .map_err(|e| e.to_string())?;
        match rx.recv() {
            Ok(Ok((hwnd, thread_id))) => Ok(Self {
                public,
                hwnd,
                thread_id,
                join: Some(join),
            }),
            result => {
                let _ = join.join();
                Err(result
                    .ok()
                    .and_then(Result::err)
                    .unwrap_or_else(|| "Tray thread failed before initialization".into()))
            }
        }
    }
    pub fn registered(&self) -> bool {
        self.public.registered.load(Ordering::Acquire)
    }
    pub fn try_recv(&self) -> Option<TrayAction> {
        let action = self.public.take();
        if self.public.recover_taskbar.swap(false, Ordering::AcqRel)
            && action.is_none()
            && !self.registered()
        {
            self.public.resume.recover_taskbar();
        }
        action
    }
    pub fn set_english(&self, english: bool) {
        if self.public.set_language(english) {
            unsafe {
                PostMessageW(self.hwnd as HWND, LOCALE, 0, 0);
            }
        }
    }
}
impl Drop for Tray {
    fn drop(&mut self) {
        if let Some(thread) = self.join.take() {
            if !thread.is_finished() {
                unsafe {
                    // Also dismiss a modal context menu before ending its thread.
                    PostMessageW(self.hwnd as HWND, WM_CANCELMODE, 0, 0);
                    if PostMessageW(self.hwnd as HWND, STOP, 0, 0) == 0 {
                        PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0);
                    }
                }
            }
            let _ = thread.join();
        }
    }
}

impl TrayAction {
    pub fn apply(self, ctx: &eframe::egui::Context) {
        use eframe::egui::ViewportCommand as V;
        match self {
            Self::Show => {
                ctx.send_viewport_cmd(V::Visible(true));
                ctx.send_viewport_cmd(V::Minimized(false));
                ctx.send_viewport_cmd(V::Focus);
            }
            Self::Hide => ctx.send_viewport_cmd(V::Visible(false)),
            Self::Quit => ctx.send_viewport_cmd(V::Close),
        }
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn labels(english: bool) -> (&'static str, &'static str, &'static str, &'static str) {
    if english {
        ("DanmakuVoice", "Show window", "Exit", "Hide window")
    } else {
        ("超绝可爱弹幕姬", "显示窗口", "退出", "隐藏窗口")
    }
}

// Build the DIB image resource that CreateIconFromResourceEx expects. Keep the
// approved 32×32 tray artwork, with bottom-up BGRA pixels and a 1-bit AND mask.
fn icon_resource() -> Vec<u8> {
    const RGBA: &[u8; 32 * 32 * 4] = include_bytes!("../../desktop/icons/tray.rgba");
    const COLOR_LEN: usize = 32 * 32 * 4;
    let mut out = vec![0; 40 + COLOR_LEN + 32 * 4];
    out[0..4].copy_from_slice(&40u32.to_le_bytes());
    out[4..8].copy_from_slice(&32i32.to_le_bytes());
    out[8..12].copy_from_slice(&64i32.to_le_bytes()); // XOR + AND bitmap height
    out[12..14].copy_from_slice(&1u16.to_le_bytes());
    out[14..16].copy_from_slice(&32u16.to_le_bytes());
    for y in 0..32 {
        for x in 0..32 {
            let src = 4 * ((31 - y) * 32 + x);
            let pos = 40 + 4 * (y * 32 + x);
            let [r, g, b, a] = RGBA[src..src + 4] else {
                unreachable!()
            };
            out[pos..pos + 4].copy_from_slice(&[b, g, r, a]);
            if a == 0 {
                out[40 + COLOR_LEN + y * 4 + x / 8] |= 0x80 >> (x % 8);
            }
        }
    }
    out
}

fn data(hwnd: HWND, ui: &Ui) -> NOTIFYICONDATAW {
    let mut d = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: ICON_ID,
        hIcon: ui.icon,
        uCallbackMessage: CALLBACK,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP,
        ..Default::default()
    };
    let tip = ui.public.labels().0;
    for (dst, ch) in d.szTip.iter_mut().zip(tip.encode_utf16()) {
        *dst = ch;
    }
    d
}
fn install(hwnd: HWND, ui: &Ui) {
    let mut d = data(hwnd, ui);
    unsafe {
        // A duplicate TaskbarCreated may arrive while the icon still exists.
        let ready = Shell_NotifyIconW(NIM_ADD, &d) != 0 || Shell_NotifyIconW(NIM_MODIFY, &d) != 0;
        d.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        ui.v4
            .set(ready && Shell_NotifyIconW(NIM_SETVERSION, &d) != 0);
        ui.public.registration(ready);
    }
}
fn popup(hwnd: HWND, ui: &Ui, pos: Option<POINT>) {
    let (_, show, exit, hide) = ui.public.labels();
    if ui.menu_open.replace(true) {
        return;
    }
    unsafe {
        let menu = CreatePopupMenu();
        if !menu.is_null() {
            if AppendMenuW(menu, MF_STRING, SHOW as usize, wide(show).as_ptr()) != 0
                && AppendMenuW(menu, MF_STRING, HIDE as usize, wide(hide).as_ptr()) != 0
                && AppendMenuW(menu, MF_STRING, QUIT as usize, wide(exit).as_ptr()) != 0
            {
                let point = pos.unwrap_or_else(|| {
                    let mut p = POINT::default();
                    GetCursorPos(&mut p);
                    p
                });
                SetForegroundWindow(hwnd);
                TrackPopupMenuEx(menu, TPM_RIGHTBUTTON, point.x, point.y, hwnd, null());
                PostMessageW(hwnd, WM_NULL, 0, 0);
            }
            DestroyMenu(menu);
        }
    }
    ui.menu_open.set(false);
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // Dispatch nested menu messages on this same thread. No raw state pointer
    // is stored in the window or survives the thread that owns the handles.
    let handled = UI.with(|state| {
        let Some(ui) = state.get() else {
            return false;
        };
        match msg {
            CALLBACK => {
                let (kind, id, pos) = if ui.v4.get() {
                    let xy = POINT {
                        x: (w as i16) as i32,
                        y: ((w >> 16) as i16) as i32,
                    };
                    (
                        l as u32 & 0xffff,
                        l as u32 >> 16,
                        (xy.x != -1 || xy.y != -1).then_some(xy),
                    )
                } else {
                    (l as u32, w as u32, None)
                };
                if id == ICON_ID {
                    if matches!(kind, WM_LBUTTONUP | WM_LBUTTONDBLCLK | NIN_SELECT)
                        || kind == NIN_SELECT | NINF_KEY
                    {
                        ui.public.notify(SHOW);
                    } else if (ui.v4.get() && kind == WM_CONTEXTMENU)
                        || (!ui.v4.get() && kind == WM_RBUTTONUP)
                    {
                        popup(hwnd, ui, pos);
                    }
                }
            }
            WM_COMMAND if l == 0 => match w & 0xffff {
                id if id == usize::from(SHOW) => ui.public.notify(SHOW),
                id if id == usize::from(HIDE) => ui.public.notify(HIDE),
                id if id == usize::from(QUIT) => ui.public.notify(QUIT),
                _ => {}
            },
            LOCALE => unsafe {
                if ui.menu_open.get() {
                    EndMenu();
                }
                if Shell_NotifyIconW(NIM_MODIFY, &data(hwnd, ui)) == 0 {
                    install(hwnd, ui);
                }
            },
            STOP => unsafe {
                if ui.menu_open.get() {
                    EndMenu();
                }
                PostQuitMessage(0);
            },
            m if m == ui.explorer_created && m != 0 => {
                install(hwnd, ui);
            }
            _ => return false,
        }
        true
    });
    if handled {
        0
    } else {
        unsafe { DefWindowProcW(hwnd, msg, w, l) }
    }
}

fn run(public: Arc<Public>, ready: mpsc::SyncSender<Result<(usize, u32), String>>) {
    let class = wide("DanmakuVoice.Native.Tray.1");
    static CLASS: OnceLock<Result<u16, String>> = OnceLock::new();
    unsafe {
        let instance = GetModuleHandleW(null());
        let class_atom = CLASS.get_or_init(|| {
            let class = WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: instance,
                lpszClassName: class.as_ptr(),
                ..Default::default()
            };
            let atom = RegisterClassW(&class);
            if atom == 0 {
                Err(format!(
                    "Register tray class: {}",
                    io::Error::last_os_error()
                ))
            } else {
                Ok(atom)
            }
        });
        if let Err(e) = class_atom {
            let _ = ready.send(Err(e.clone()));
            return;
        }
        let res = icon_resource();
        let icon =
            CreateIconFromResourceEx(res.as_ptr(), res.len() as u32, 1, 0x00030000, 32, 32, 0);
        if icon.is_null() {
            let _ = ready.send(Err(format!(
                "Create tray icon: {}",
                io::Error::last_os_error()
            )));
            return;
        }
        // A hidden top-level window (not HWND_MESSAGE) receives TaskbarCreated
        // after Explorer restarts. Never touches AppUserModelID or system startup.
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class.as_ptr(),
            null(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            let error = io::Error::last_os_error();
            DestroyIcon(icon);
            let _ = ready.send(Err(format!("Create tray window: {error}")));
            return;
        }
        UI.with(|slot| {
            let ui = slot.get_or_init(|| Ui {
                public,
                icon,
                explorer_created: RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
                v4: Cell::new(false),
                menu_open: Cell::new(false),
            });
            // The shell can still be starting at sign-in. Keep this receiver
            // alive for TaskbarCreated without polling or blocking the lake.
            install(hwnd, ui);
            if ready
                .send(Ok((
                    hwnd as usize,
                    GetWindowThreadProcessId(hwnd, null_mut()),
                )))
                .is_ok()
            {
                let mut message = MSG::default();
                while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
            if ui.public.registered.load(Ordering::Acquire) {
                Shell_NotifyIconW(NIM_DELETE, &data(hwnd, ui));
            }
            DestroyWindow(hwnd);
            DestroyIcon(icon);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn artwork_and_localized_menu_follow_legacy() {
        let resource = icon_resource();
        assert_eq!(resource.len(), 40 + 4096 + 128);
        assert_eq!(&resource[4..8], &32u32.to_le_bytes());
        assert_eq!(&resource[8..12], &64u32.to_le_bytes());
        assert_eq!(labels(false).1, "显示窗口");
        assert_eq!(labels(true).2, "Exit");
    }
    #[test]
    fn repeated_menu_intents_restore_visibility_and_focus_once() {
        use eframe::egui::{ViewportCommand as V, ViewportId};
        let public = Public {
            ctx: Default::default(),
            resume: Default::default(),
            pending: AtomicU8::new(0),
            english: AtomicBool::new(false),
            registered: AtomicBool::new(true),
            recover_taskbar: AtomicBool::new(false),
        };
        public
            .ctx
            .run_ui(Default::default(), |_| {})
            .textures_delta
            .clear();
        for (intents, commands) in [
            (vec![SHOW, HIDE, HIDE], vec![V::Visible(false)]),
            (
                vec![HIDE, SHOW, SHOW],
                vec![V::Visible(true), V::Minimized(false), V::Focus],
            ),
            (vec![SHOW, QUIT, HIDE, QUIT], vec![V::Close]),
        ] {
            let mut out = public.ctx.run_ui(Default::default(), |_| {
                for &intent in &intents {
                    public.notify(intent);
                }
                public.take().unwrap().apply(&public.ctx);
                assert!(public.take().is_none());
            });
            out.textures_delta.clear();
            assert_eq!(out.viewport_output[&ViewportId::ROOT].commands, commands);
        }
        for (en, expected) in [
            (true, ("DanmakuVoice", "Show window", "Exit", "Hide window")),
            (false, ("超绝可爱弹幕姬", "显示窗口", "退出", "隐藏窗口")),
        ] {
            assert!(public.set_language(en));
            assert_eq!(public.labels(), expected);
            assert!(!public.set_language(en));
        }
    }
    #[test]
    fn an_unavailable_tray_cannot_strand_the_window_or_discard_a_pending_quit() {
        let public = Public {
            ctx: Default::default(),
            resume: Default::default(),
            pending: AtomicU8::new(0),
            english: AtomicBool::new(false),
            registered: AtomicBool::new(false),
            recover_taskbar: AtomicBool::new(false),
        };
        public.registration(false);
        public.notify(HIDE);
        assert_eq!(public.take(), None);
        assert!(!public.recover_taskbar.load(Ordering::Relaxed));
        public.registration(true);
        public.notify(HIDE);
        assert_eq!(public.take(), Some(TrayAction::Hide));
        public.notify(HIDE);
        public.registration(false);
        assert!(public.recover_taskbar.load(Ordering::Relaxed));
        assert_eq!(public.take(), None);
        public.notify(QUIT);
        public.registration(true);
        public.notify(HIDE);
        assert_eq!(public.take(), Some(TrayAction::Quit));
    }
    #[test]
    #[ignore = "creates a temporary Explorer tray icon; requires an interactive Windows test desktop"]
    fn interactive_registration_commands_and_teardown() {
        for english in [false, true] {
            let tray = Tray::start(Default::default(), english).unwrap();
            assert!(tray.registered());
            tray.set_english(!english);
            // 0x102's low BYTE is QUIT, but its full command ID is unknown.
            // Posted FIFO before SHOW: a spurious QUIT would win the mailbox.
            assert_ne!(
                unsafe { PostMessageW(tray.hwnd as HWND, WM_COMMAND, 0x102, 0) },
                0
            );
            for (id, expected) in [(SHOW, SHOW), (HIDE, HIDE), (QUIT, QUIT)] {
                assert_ne!(
                    unsafe { PostMessageW(tray.hwnd as HWND, WM_COMMAND, id as usize, 0) },
                    0
                );
                let end = std::time::Instant::now() + std::time::Duration::from_secs(3);
                loop {
                    match tray.try_recv() {
                        Some(TrayAction::Show) => {
                            assert_eq!(expected, SHOW);
                            break;
                        }
                        Some(TrayAction::Hide) => {
                            assert_eq!(expected, HIDE);
                            break;
                        }
                        Some(TrayAction::Quit) => {
                            assert_eq!(expected, QUIT);
                            break;
                        }
                        None if std::time::Instant::now() < end => {
                            thread::sleep(std::time::Duration::from_millis(2))
                        }
                        None => panic!("notification window did not dispatch tray command"),
                    }
                }
            }
            let hwnd = tray.hwnd as HWND;
            // Win32 runs a nested message loop while a real tray popup is open.
            // A normal application exit must tear that down without a click.
            let context = ((ICON_ID << 16) | WM_CONTEXTMENU) as isize;
            assert_ne!(
                unsafe { PostMessageW(hwnd, CALLBACK, 320 | (320 << 16), context) },
                0
            );
            let end = std::time::Instant::now() + std::time::Duration::from_secs(3);
            loop {
                let mut info = GUITHREADINFO {
                    cbSize: size_of::<GUITHREADINFO>() as u32,
                    ..Default::default()
                };
                if unsafe { GetGUIThreadInfo(tray.thread_id, &mut info) } != 0
                    && info.hwndMenuOwner == hwnd
                {
                    break;
                }
                assert!(
                    std::time::Instant::now() < end,
                    "native context menu did not open"
                );
                thread::sleep(std::time::Duration::from_millis(2));
            }
            drop(tray);
            assert_eq!(unsafe { IsWindow(hwnd) }, 0);
        }
    }
}
