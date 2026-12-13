//! Win32 notifies the root even when eframe no longer runs a UI pass.
//! The output viewport has an independent lifetime and is never observed here.
use crate::bridge::RoomDisplay;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::{
    Arc,
    atomic::{AtomicIsize, Ordering},
};
use tokio::sync::watch::Sender;
use windows_sys::Win32::{
    Foundation::*,
    UI::{Shell::*, WindowsAndMessaging::*},
};

mod frame_gate;
mod ime_escape;

const RESUME_FROM_TRAY: u32 = WM_APP + 204;
const RESTORE_KEYBOARD: u32 = WM_APP + 205;

// Windows can reactivate a restored top-level window with no keyboard
// target. winit then reports focus=false, so even the first unambiguous
// click can go to the following hover. Run once after activation has
// unwound. Never call SetForegroundWindow or take focus from another HWND.
fn restore_keyboard(hwnd: HWND) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetActiveWindow, GetFocus, IsWindowEnabled, SetFocus,
    };
    // SAFETY: dispatched on this live root HWND's GUI thread. Recheck
    // ownership now, since focus may have moved since the posted message.
    unsafe {
        if IsWindowVisible(hwnd) != 0
            && IsIconic(hwnd) == 0
            && IsWindowEnabled(hwnd) != 0
            && GetActiveWindow() == hwnd
            && GetFocus().is_null()
            && GetForegroundWindow() == hwnd
        {
            SetFocus(hwnd);
        }
    }
}

/// eframe throttles repaint requests from hidden windows to 100 ms. Give
/// an explicit user restore one normal turn on the window's own thread.
/// The intent still goes through the same logic mailbox, never a second
/// visibility control path. No timers are running while the tray is idle.
#[derive(Clone, Default)]
pub(crate) struct Resume(Arc<AtomicIsize>);

impl Resume {
    /// Only used on the GUI thread if a previously registered tray icon
    /// vanished. Keep the game in front and restore a taskbar entry.
    pub(crate) fn recover_taskbar(&self) {
        let hwnd = self.0.load(Ordering::Acquire) as HWND;
        if !hwnd.is_null() {
            unsafe {
                let mut pid = 0;
                if GetWindowThreadProcessId(hwnd, &mut pid) != 0
                    && pid == std::process::id()
                    && IsWindowVisible(hwnd) == 0
                {
                    ShowWindow(hwnd, SW_SHOWMINNOACTIVE);
                }
            }
        }
    }

    pub(crate) fn notify(&self) {
        let hwnd = self.0.load(Ordering::Acquire) as HWND;
        if hwnd.is_null() {
            return;
        }
        unsafe {
            let mut pid = 0;
            if GetWindowThreadProcessId(hwnd, &mut pid) != 0
                && pid == std::process::id()
                && IsWindowVisible(hwnd) == 0
            {
                PostMessageW(hwnd, RESUME_FROM_TRAY, 0, 0);
            }
        }
    }
}

/// Glow clears the swap chain *before* building the UI in single-viewport
/// mode. Some WGL compositors can briefly present just this clear. The root
/// already draws an opaque, full-client scene. Suppress that redundant write
/// on its own context only. egui_glow 0.36.2 Painter::prepare_painting
/// explicitly restores the RGBA write mask before the first mesh.
#[derive(Default)]
pub(crate) struct LakeSurface {
    window: isize,
    context: isize,
}

impl LakeSurface {
    pub(crate) fn new(cc: &eframe::CreationContext<'_>) -> Self {
        use windows_sys::Win32::Graphics::OpenGL::wglGetCurrentContext;
        let Ok(handle) = cc.window_handle() else {
            return Self::default();
        };
        let RawWindowHandle::Win32(window) = handle.as_raw() else {
            return Self::default();
        };
        // SAFETY: borrow the root context identity on its GUI thread.
        Self {
            window: window.hwnd.get(),
            context: unsafe { wglGetCurrentContext() } as isize,
        }
    }

    pub(crate) fn before_clear(&self) {
        use windows_sys::Win32::Graphics::{Gdi::WindowFromDC, OpenGL::*};
        // SAFETY: never switch contexts. EGL, a lost context or another
        // window use the unmodified renderer path.
        unsafe {
            if self.context != 0 && wglGetCurrentContext() as isize == self.context {
                let dc = wglGetCurrentDC();
                if !dc.is_null() && WindowFromDC(dc) as isize == self.window {
                    glColorMask(0, 0, 0, 0);
                }
            }
        }
    }
}

struct Listener {
    visible: Sender<RoomDisplay>,
    resume: Resume,
    context: eframe::egui::Context,
    watching: std::cell::Cell<bool>,
    gate: frame_gate::Gate,
}

// Looking away from the lake is normal during a stream. Only put it to
// sleep when the foreground rectangle actually hides the whole client.
// Unknown geometry / shaped or translucent windows err on the visible side.
// No external titles, pixels, process identities or window lists are needed.
fn contains(front: RECT, lake: RECT) -> bool {
    lake.right > lake.left
        && lake.bottom > lake.top
        && front.left <= lake.left
        && front.top <= lake.top
        && front.right >= lake.right
        && front.bottom >= lake.bottom
}

fn covers(front: HWND, lake: HWND) -> bool {
    use windows_sys::Win32::Graphics::{
        Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
        Gdi::GetWindowRgnBox,
    };
    if front.is_null() || front == lake {
        return false;
    }
    // SAFETY: all three outputs are stack owned. Handles are borrowed for
    // a single geometry check and are never stored or messaged.
    unsafe {
        let mut panel = RECT::default();
        let mut bounds = RECT::default();
        let mut region = RECT::default();
        let style = GetWindowLongW(front, GWL_EXSTYLE) as u32;
        if style & (WS_EX_LAYERED | WS_EX_TRANSPARENT) != 0
            || GetWindowLongW(lake, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0
            || IsWindowVisible(front) == 0
            || IsIconic(front) != 0
            || GetWindowRect(lake, &mut panel) == 0
            || GetWindowRect(front, &mut bounds) == 0
            || !contains(bounds, panel)
            || GetWindowRgnBox(front, &mut region) != 0
        {
            return false;
        }
        // Exclude invisible resize margins. The native shell runs per-monitor DPI aware.
        let ok = DwmGetWindowAttribute(
            front,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            (&raw mut bounds).cast(),
            size_of::<RECT>() as u32,
        );
        ok >= 0 && contains(bounds, panel) && GetForegroundWindow() == front
    }
}

impl Listener {
    // A covered window won't receive a paint when the covering window
    // merely moves. Check just its bounds while unfocused. This Win32 timer
    // never paints, wakes the renderer only on reveal, and is disarmed for
    // minimized, hidden and focused windows.
    fn refresh(&self, hwnd: HWND, id: usize, shown: bool, losing_focus: bool) {
        // SAFETY: the subclass and its timer belong to this HWND's GUI thread.
        unsafe {
            let shown = shown && IsIconic(hwnd) == 0;
            let front = GetForegroundWindow();
            let check = shown && (losing_focus || hwnd != front);
            if check && !self.watching.get() {
                self.watching.set(SetTimer(hwnd, id, 150, None) != 0);
            } else if !check && self.watching.replace(false) {
                KillTimer(hwnd, id);
            }
            let exposed = shown && !(self.watching.get() && covers(front, hwnd));
            if publish(&self.visible, exposed, false) && exposed {
                self.context
                    .request_repaint_of(eframe::egui::ViewportId::ROOT);
            }
        }
    }
}

fn publish(root: &Sender<RoomDisplay>, shown: bool, iconic: bool) -> bool {
    let visible = shown && !iconic;
    root.send_if_modified(|current| std::mem::replace(&mut current.visible, visible) != visible)
}

unsafe extern "system" fn changed(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    data: usize,
) -> LRESULT {
    // The subclass owns this sender until WM_NCDESTROY. Do not carry a
    // reference across DefSubclassProc, which may re-enter this callback.
    unsafe {
        let listener = data as *mut Listener;
        #[cfg(feature = "qa-resident")]
        if msg == WM_APP + 347 {
            return crate::resident::ime::probe(hwnd, w);
        }
        if ime_escape::consumed(hwnd, msg, w, l) {
            return 0;
        }
        match msg {
            frame_gate::DUE => {
                (*listener).gate.wake(hwnd, w);
                return 0;
            }
            WM_PAINT if (*listener).gate.defer(hwnd) => {
                return 0;
            }
            RESUME_FROM_TRAY => {
                if IsWindowVisible(hwnd) == 0 {
                    return DefSubclassProc(hwnd, WM_PAINT, 0, 0);
                }
                return 0;
            }
            RESTORE_KEYBOARD => {
                restore_keyboard(hwnd);
                return 0;
            }
            WM_ACTIVATE if w as u16 != WA_INACTIVE as u16 => {
                PostMessageW(hwnd, RESTORE_KEYBOARD, 0, 0);
            }
            WM_SHOWWINDOW => {
                if w != 0 {
                    PostMessageW(hwnd, RESTORE_KEYBOARD, 0, 0);
                }
                (*listener).gate.resume();
                (*listener).refresh(hwnd, id, w != 0, false);
            }
            WM_TIMER if w == id => {
                (*listener).refresh(hwnd, id, IsWindowVisible(hwnd) != 0, false);
                return 0;
            }
            WM_SIZE | WM_WINDOWPOSCHANGED | WM_SETFOCUS | WM_KILLFOCUS => {
                if msg != WM_WINDOWPOSCHANGED {
                    (*listener).gate.resume();
                }
                (*listener).refresh(hwnd, id, IsWindowVisible(hwnd) != 0, msg == WM_KILLFOCUS);
            }
            WM_NCDESTROY => {
                RemoveWindowSubclass(hwnd, Some(changed), id);
                let listener = Box::from_raw(listener);
                if listener.watching.get() {
                    KillTimer(hwnd, id);
                }
                listener.resume.0.store(0, Ordering::Release);
            }
            _ => {}
        }
        DefSubclassProc(hwnd, msg, w, l)
    }
}

pub(crate) fn attach(
    cc: &eframe::CreationContext<'_>,
    visible: Sender<RoomDisplay>,
    resume: Resume,
) {
    let Ok(handle) = cc.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(window) = handle.as_raw() else {
        return;
    };
    let sender = Box::into_raw(Box::new(Listener {
        visible,
        resume: resume.clone(),
        context: cc.egui_ctx.clone(),
        watching: Default::default(),
        gate: frame_gate::Gate::new(window.hwnd.get() as _),
    }));
    unsafe {
        if SetWindowSubclass(
            window.hwnd.get() as _,
            Some(changed),
            sender as _,
            sender as _,
        ) == 0
        {
            // Continue delivering every update if visibility cannot be observed.
            drop(Box::from_raw(sender));
        } else {
            resume.0.store(window.hwnd.get(), Ordering::Release);
        }
    }
}

#[test]
fn cover_requires_a_nonempty_lake_and_every_edge() {
    let lake = RECT {
        left: -1000,
        top: 8,
        right: -220,
        bottom: 588,
    };
    assert!(contains(lake, lake));
    assert!(contains(
        RECT {
            left: -1020,
            top: 0,
            right: 0,
            bottom: 600
        },
        lake
    ));
    for gap in [
        RECT { left: -999, ..lake },
        RECT {
            right: -221,
            ..lake
        },
        RECT { top: 9, ..lake },
        RECT {
            bottom: 587,
            ..lake
        },
    ] {
        assert!(!contains(gap, lake));
    }
    assert!(!contains(
        lake,
        RECT {
            right: -1000,
            ..lake
        }
    ));
}

#[test]
fn keep_painting_on_blur_and_publish_only_edges_across_tray_and_minimize() {
    let (tx, mut rx) = tokio::sync::watch::channel(RoomDisplay {
        visible: true,
        picker: true,
    });
    publish(&tx, true, false);
    assert!(!rx.has_changed().unwrap());
    publish(&tx, true, true);
    assert!(rx.has_changed().unwrap() && !rx.borrow_and_update().visible);
    publish(&tx, false, true);
    publish(&tx, false, false);
    assert!(!rx.has_changed().unwrap());
    publish(&tx, true, false);
    assert!(rx.has_changed().unwrap() && rx.borrow_and_update().visible);
    publish(&tx, false, false);
    publish(&tx, true, false);
    assert!(rx.has_changed().unwrap() && rx.borrow_and_update().visible);
    assert!(rx.borrow().picker);
}
