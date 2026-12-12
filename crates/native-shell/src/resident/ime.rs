//! Synthetic preedit for the opt-in native-window test. This module and
//! the private message are absent from ordinary executables.
use windows_sys::Win32::{
    Foundation::HWND,
    UI::{
        Input::{Ime::*, KeyboardAndMouse::GetFocus},
        WindowsAndMessaging::GetForegroundWindow,
    },
};

pub(crate) fn probe(hwnd: HWND, request: usize) -> isize {
    if std::env::var_os("DANMAKUVOICE_TEST_PREEDIT").as_deref() != Some(std::ffi::OsStr::new("1")) {
        return -1;
    }
    // SAFETY: own UI thread and focused, isolated test window only. Pass a
    // fixed five-letter UTF-16 reading; never obtain any candidate strings.
    unsafe {
        if GetFocus() != hwnd || GetForegroundWindow() != hwnd {
            return -2;
        }
        let context = ImmGetContext(hwnd);
        if context.is_null() {
            return -3;
        }
        let bytes = ImmGetCompositionStringW(context, GCS_COMPSTR, std::ptr::null_mut(), 0);
        let result = match request {
            0 if bytes <= 0 => {
                let word: [u16; 5] = [110, 105, 104, 97, 111];
                ImmSetCompositionStringW(
                    context,
                    SCS_SETSTR,
                    word.as_ptr().cast(),
                    std::mem::size_of_val(&word) as u32,
                    std::ptr::null(),
                    0,
                ) as isize
            }
            1 if bytes > 0 => ImmNotifyIME(context, NI_OPENCANDIDATE, 0, 0) as isize,
            2 => {
                let mut n = 0;
                ImmGetCandidateListCountW(context, &mut n);
                n as isize
            }
            _ => -4,
        };
        ImmReleaseContext(hwnd, context);
        result
    }
}
