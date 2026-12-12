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
    clock: super::super::cadence::Cadence,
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

fn refresh_period() -> Option<Duration> {
    use windows_sys::Win32::Graphics::Dwm::{DWM_TIMING_INFO, DwmGetCompositionTimingInfo};
    let mut timing = DWM_TIMING_INFO {
        cbSize: std::mem::size_of::<DWM_TIMING_INFO>() as u32,
        ..Default::default()
    };
    // SAFETY: DWM writes only to the supplied buffer. Since Windows 8.1
    // timing queries use a null HWND for the desktop compositor.
    if unsafe { DwmGetCompositionTimingInfo(null_mut(), &mut timing) } >= 0 {
        let hz = timing.rateRefresh;
        if let Some(period) =
            super::super::cadence::refresh_period(hz.uiNumerator, hz.uiDenominator)
        {
            return Some(period);
        }
    }
    // When the compositor has no timing yet, query the active display mode.
    // This call reads only the current primary mode. It never changes it.
    use windows_sys::Win32::Graphics::Gdi::{
        DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW,
    };
    let mut mode = DEVMODEW {
        dmSize: std::mem::size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };
    // SAFETY: fixed-size buffer with dmDriverExtra = 0, no driver extension.
    if unsafe { EnumDisplaySettingsW(null(), ENUM_CURRENT_SETTINGS, &mut mode) } == 0 {
        return None;
    }
    super::super::cadence::refresh_period(mode.dmDisplayFrequency, 1)
}

pub(super) fn painted(ctx: &Context, next: Duration, animation: bool) -> bool {
    let now = Instant::now();
    let due = ctx.data_mut(|d| {
        let mut surface = d.get_temp::<Surface>(key())?;
        let deadline = surface.clock.until(now, next, animation, refresh_period);
        // An incoming message can race the paint callback.
        let due = surface.by.map_or(deadline, |earlier| earlier.min(deadline));
        surface.by = Some(due);
        let clocked = surface.clock.clocked();
        d.insert_temp(key(), surface);
        Some((due, clocked))
    });
    if let Some((due, clocked)) = due {
        let delay = due.saturating_duration_since(Instant::now());
        if delay.is_zero() {
            crate::pacing::data_ready(ctx, super::output_id());
        } else {
            crate::pacing::deadline(ctx, delay);
        }
        return clocked;
    }
    false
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
                super::super::layered::release(hwnd);
                RemoveWindowSubclass(hwnd, Some(keep_outside), id);
                // Let the capture HWND finish destruction before its owner.
                PostMessageW(data as HWND, WM_CLOSE, 0, 0);
            }
            _ => {}
        }
        DefSubclassProc(hwnd, msg, word, long)
    }
}

pub(super) fn present(ctx: &Context) -> Option<isize> {
    if let Some(hwnd) = ctx.data_mut(|d| {
        if let Some(mut surface) = d.get_temp::<Surface>(key()) {
            surface.by = None;
            let hwnd = surface.hwnd;
            d.insert_temp(key(), surface);
            Some(hwnd)
        } else {
            None
        }
    }) {
        return Some(hwnd);
    }
    let mut hwnd: HWND = null_mut();
    // Both windows and the subclass live on this one UI thread. No foreign
    // pointers are retained. If setup fails the hidden viewport stays hidden.
    unsafe {
        EnumThreadWindows(GetCurrentThreadId(), Some(find), (&raw mut hwnd) as isize);
        if hwnd.is_null() {
            return None;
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
            return None;
        }
        if SetWindowSubclass(hwnd, Some(keep_outside), 1, owner as usize) == 0 {
            DestroyWindow(owner);
            return None;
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
        {
            return None;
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
            return None;
        }
    }
    ctx.data_mut(|d| {
        d.insert_temp(
            key(),
            Surface {
                hwnd: hwnd as isize,
                by: None,
                clock: Default::default(),
            },
        )
    });
    Some(hwnd as isize)
}
