//! A capturable top-level surface that never occupies the streamer's desktop.
//!
//! Window Capture skips minimized, hidden, cloaked and WS_EX_TOOLWINDOW
//! surfaces. Keep the real surface visible outside the virtual screen. Only
//! its hidden, independent owner is a tool window. Owning it from the main
//! window instead would minimize the capture when the streamer minimizes us.
use eframe::egui::{Context, Id};
use std::{
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        System::Threading::GetCurrentThreadId,
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::w,
};

fn key() -> Id {
    Id::new("capture-only-window")
}

const SHOW_DUE_FRAME: u32 = WM_APP + 203;

#[derive(Clone)]
struct Surface {
    hwnd: isize,
    by: Option<Instant>,
    animation: Option<Instant>,
}

pub(super) fn forget(ctx: &Context) {
    ctx.data_mut(|d| d.remove::<Surface>(key()));
}

pub(super) fn dirty(ctx: &Context) {
    ctx.data_mut(|d| {
        if let Some(mut s) = d.get_temp::<Surface>(key()) {
            s.by = Some(Instant::now());
            d.insert_temp(key(), s);
        }
    });
}

pub(super) fn painted(ctx: &Context, next: Duration) {
    ctx.data_mut(|d| {
        if let Some(mut s) = d.get_temp::<Surface>(key())
            && let Some(due) = Instant::now().checked_add(next)
        {
            // Keep an earlier data wake that raced this paint callback.
            s.by = Some(s.by.map_or(due, |previous| previous.min(due)));
            s.animation = (next <= Duration::from_millis(16)).then(Instant::now);
            d.insert_temp(key(), s);
        }
    });
}

#[link(name = "dwmapi")]
unsafe extern "system" {
    fn DwmFlush() -> i32;
}

/// A continuous offscreen swap chain can spin the UI thread in the driver
/// waiting for the previous present. Yield to the compositor only during
/// consecutive animation frames. First content, standalone updates and
/// restoration after a pause never wait for a previous animation.
pub(super) fn pace(ctx: &Context) {
    let last = ctx.data(|d| d.get_temp::<Surface>(key()).and_then(|s| s.animation));
    if last.is_some_and(|t| t.elapsed() < Duration::from_millis(50)) {
        // No hub or egui lock spans this call. Keep GL vsync enabled and
        // normal repaint requests intact even when DWM is unavailable.
        unsafe {
            DwmFlush();
        }
    }
}

/// Windows defers low priority WM_PAINT on a WS_EX_TRANSPARENT sibling
/// behind the continuously animating root. If a frame is due, give the
/// viewport one turn on the normal message queue *after* this paint.
/// Coalesce until it actually painted. Never run a nested egui pass.
pub(super) fn wake_due(ctx: &Context) {
    let target = ctx.data_mut(|d| {
        let mut s = d.get_temp::<Surface>(key())?;
        if s.by? > Instant::now() {
            return None;
        }
        s.by = None;
        let hwnd = s.hwnd;
        d.insert_temp(key(), s);
        Some(hwnd as HWND)
    });
    if let Some(hwnd) = target {
        unsafe {
            if GetWindowThreadProcessId(hwnd, null_mut()) == GetCurrentThreadId() {
                PostMessageW(hwnd, SHOW_DUE_FRAME, 0, 0);
            }
        }
    }
}

fn outside() -> (i32, i32) {
    // Physical desktop coordinates include monitors left of and above primary.
    unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN)
                .saturating_add(GetSystemMetrics(SM_CXVIRTUALSCREEN))
                .saturating_add(64),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
        )
    }
}

pub(super) fn origin() -> [f32; 2] {
    let (x, y) = outside();
    [x as f32, y as f32]
}

fn capture_style(style: u32) -> u32 {
    (style | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED)
        & !(WS_EX_APPWINDOW | WS_EX_TOOLWINDOW | WS_EX_WINDOWEDGE | WS_EX_ACCEPTFILES)
}

fn popup_style(style: u32) -> u32 {
    (style | WS_POPUP)
        & !(WS_CAPTION | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX)
}

// The egui deferred viewport callback has no raw handle. Limit lookup to the
// painting thread and require the full, exact capture title. Never match a
// window of a second process, even another instance with the same title.
unsafe extern "system" fn find(hwnd: HWND, output: LPARAM) -> i32 {
    let mut title = [0u16; 80];
    let n = unsafe { GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32) };
    if n > 0
        && title[..n as usize]
            .iter()
            .copied()
            .eq(super::TITLE.encode_utf16())
    {
        unsafe { *(output as *mut HWND) = hwnd };
        0
    } else {
        1
    }
}

unsafe extern "system" fn keep_outside(
    hwnd: HWND,
    msg: u32,
    word: WPARAM,
    long: LPARAM,
    id: usize,
    data: usize,
) -> LRESULT {
    unsafe {
        match msg {
            SHOW_DUE_FRAME => {
                return DefSubclassProc(hwnd, WM_PAINT, 0, 0);
            }
            // winit offsets undecorated clients down one pixel to leave space
            // for a shadow. WGC then gets a stray line and loses the last row.
            WM_NCCALCSIZE if word != 0 => return 0,
            WM_MOUSEACTIVATE => return MA_NOACTIVATE as isize,
            WM_NCHITTEST => return HTTRANSPARENT as isize,
            WM_WINDOWPOSCHANGING if long != 0 => {
                let pos = &mut *(long as *mut WINDOWPOS);
                if pos.flags & SWP_NOMOVE == 0 {
                    (pos.x, pos.y) = outside();
                }
                pos.flags |= SWP_NOACTIVATE;
            }
            WM_STYLECHANGING if word as i32 == GWL_EXSTYLE && long != 0 => {
                let style = &mut *(long as *mut STYLESTRUCT);
                style.styleNew = capture_style(style.styleNew);
            }
            WM_STYLECHANGING if word as i32 == GWL_STYLE && long != 0 => {
                let style = &mut *(long as *mut STYLESTRUCT);
                style.styleNew = popup_style(style.styleNew);
            }
            WM_DISPLAYCHANGE => {
                let (x, y) = outside();
                SetWindowPos(
                    hwnd,
                    null_mut(),
                    x,
                    y,
                    0,
                    0,
                    SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER,
                );
            }
            WM_NCDESTROY => {
                RemoveWindowSubclass(hwnd, Some(keep_outside), id);
                // Let the capture HWND finish destruction before its owner.
                PostMessageW(data as HWND, WM_CLOSE, 0, 0);
            }
            _ => {}
        }
        DefSubclassProc(hwnd, msg, word, long)
    }
}

pub(super) fn present(ctx: &Context, source: &super::NativeOverlaySource) -> bool {
    if ctx.data_mut(|d| {
        if let Some(mut surface) = d.get_temp::<Surface>(key()) {
            surface.by = None;
            d.insert_temp(key(), surface);
            true
        } else {
            false
        }
    }) {
        return true;
    }
    let mut hwnd: HWND = null_mut();
    // Both windows and the subclass live on this one UI thread. No foreign
    // pointers are retained. If setup fails the hidden viewport stays hidden.
    unsafe {
        EnumThreadWindows(GetCurrentThreadId(), Some(find), (&raw mut hwnd) as isize);
        if hwnd.is_null() {
            return false;
        }
        let owner = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("STATIC"),
            null(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            null_mut(),
            null(),
        );
        if owner.is_null() {
            return false;
        }
        if SetWindowSubclass(hwnd, Some(keep_outside), 1, owner as usize) == 0 {
            DestroyWindow(owner);
            return false;
        }
        // GW_OWNER alone on winit's default overlapped style still makes
        // GetAncestor(GA_ROOTOWNER) return the surface itself. A real owned
        // popup follows the hidden owner in shell window selection.
        let popup = popup_style(GetWindowLongW(hwnd, GWL_STYLE) as u32);
        SetWindowLongW(hwnd, GWL_STYLE, popup as i32);
        SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, owner as isize);
        let style = capture_style(GetWindowLongW(hwnd, GWL_EXSTYLE) as u32);
        SetWindowLongW(hwnd, GWL_EXSTYLE, style as i32);
        if GetWindow(hwnd, GW_OWNER) != owner
            || GetAncestor(hwnd, GA_ROOTOWNER) != owner
            || GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 != style
            // Explicitly enable DWM redirection before the first show.
            // Without this an off-desktop GL client can be blank in WGC
            // until some other utility calls PrintWindow. Full opacity
            // retains the surface's own per-pixel alpha.
            || SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA) == 0
        {
            return false;
        }
        let (x, y) = outside();
        if SetWindowPos(
            hwnd,
            null_mut(),
            x,
            y,
            0,
            0,
            SWP_NOZORDER | SWP_NOSIZE | SWP_FRAMECHANGED | SWP_NOACTIVATE | SWP_SHOWWINDOW,
        ) == 0
        {
            return false;
        }
        // The selector belongs to this exact, visible top-level HWND. No
        // window search in other processes and no class-name guess in OBS.
        let mut buf = [0u16; 256];
        let n = GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        if n > 0
            && IsWindowVisible(hwnd) != 0
            && IsIconic(hwnd) == 0
            && let Ok(class) = String::from_utf16(&buf[..n as usize])
        {
            source.window_ready(&class);
        }
    }
    ctx.data_mut(|d| {
        d.insert_temp(
            key(),
            Surface {
                hwnd: hwnd as isize,
                by: None,
                animation: None,
            },
        )
    });
    true
}
