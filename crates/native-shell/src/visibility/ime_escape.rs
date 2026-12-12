//! Only handle an Escape that actually reaches the focused root. Windows
//! normally consumes it first. When an input service leaves a live preedit,
//! request cancellation from that HWND's own IME before egui sees Escape.
//! No keyboard layout, conversion setting, or candidate text is read or set.
use std::{cell::Cell, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    UI::{
        Input::{
            Ime::*,
            KeyboardAndMouse::{GetFocus, VK_ESCAPE},
        },
        WindowsAndMessaging::*,
    },
};

thread_local! {
    static ESCAPING: Cell<HWND> = const { Cell::new(null_mut()) };
}

pub(super) fn consumed(hwnd: HWND, msg: u32, key: WPARAM, bits: LPARAM) -> bool {
    if matches!(msg, WM_KILLFOCUS | WM_NCDESTROY) {
        ESCAPING.set(null_mut());
        return false;
    }
    if !matches!(msg, WM_KEYDOWN | WM_KEYUP) || key != usize::from(VK_ESCAPE) {
        return false;
    }
    let ours = ESCAPING.get() == hwnd;
    if msg == WM_KEYUP {
        ESCAPING.set(null_mut());
        return ours;
    }
    // If we took the down event, keep repeats from dismissing the editor
    // after the preedit clears. A new physical press always starts afresh.
    if ours && bits & (1 << 30) != 0 {
        return true;
    }
    ESCAPING.set(null_mut());
    // SAFETY: called only by the root window subclass on its own UI thread.
    // Query the length, never the content. Do not carry any application
    // borrow into ImmNotifyIME: cancellation may deliver nested messages.
    unsafe {
        if GetFocus() != hwnd {
            return false;
        }
        let context = ImmGetContext(hwnd);
        if context.is_null() {
            return false;
        }
        let pending = ImmGetCompositionStringW(context, GCS_COMPSTR, null_mut(), 0) > 0;
        let consumed = pending && ImmNotifyIME(context, NI_COMPOSITIONSTR, CPS_CANCEL, 0) != 0;
        ImmReleaseContext(hwnd, context);
        if consumed && GetFocus() == hwnd {
            ESCAPING.set(hwnd);
        }
        consumed
    }
}
