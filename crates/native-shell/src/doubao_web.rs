//! This optional window has a separate dependency graph. Load only the
//! fixed sibling of the native executable after an explicit user action.
use danmakuvoice::app::native_doubao::WebLogin;

#[cfg(windows)]
mod windows {
    use super::*;
    use libloading::os::windows::Library;
    use std::{ffi::c_void, sync::Mutex};
    use windows_sys::Win32::System::LibraryLoader::{
        LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32,
    };

    type Entry = extern "system" fn(
        *mut c_void,
        bool,
        extern "system" fn(*mut c_void) -> bool,
        extern "system" fn(*mut c_void, *const u8, usize) -> bool,
    ) -> i32;
    static LIBRARY: Mutex<Option<Library>> = Mutex::new(None);
    struct Context<'a> {
        login: &'a WebLogin<'a>,
        result: Option<Result<bool, String>>,
    }
    extern "system" fn cancelled(ptr: *mut c_void) -> bool {
        // SAFETY: the modal entry calls back synchronously on this thread.
        unsafe { &*ptr.cast::<Context<'_>>() }.login.cancelled()
    }
    extern "system" fn confirmed(ptr: *mut c_void, bytes: *const u8, length: usize) -> bool {
        // SAFETY: the fixed versioned entry supplies a borrowed, validated
        // session header for this call only. No pointer or header is retained.
        let context = unsafe { &mut *ptr.cast::<Context<'_>>() };
        if context.result.is_some()
            || bytes.is_null()
            || length == 0
            || length > 64 * 1024
            || context.login.cancelled()
        {
            return false;
        }
        let result = context
            .login
            .confirm(unsafe { std::slice::from_raw_parts(bytes, length) });
        let accepted = matches!(result, Ok(true));
        context.result = Some(result);
        accepted
    }

    pub(super) fn run(login: &WebLogin<'_>) -> Result<bool, String> {
        let missing = "官方授权窗组件不可用 / Official sign-in window unavailable";
        let entry = {
            let mut guard = LIBRARY.lock().map_err(|_| missing)?;
            if guard.is_none() {
                let path = std::env::current_exe()
                    .map_err(|_| missing)?
                    .with_file_name("danmakuvoice_doubao_auth_window.dll");
                // SAFETY: load only the application component next to this EXE;
                // dependency resolution excludes the current directory and PATH.
                *guard = Some(
                    unsafe {
                        Library::load_with_flags(
                            path,
                            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
                        )
                    }
                    .map_err(|_| missing)?,
                );
            }
            let lib = guard.as_ref().ok_or(missing)?;
            // SAFETY: v1 is the fixed C ABI exported by the sibling crate.
            // The library stays mapped for the process lifetime.
            unsafe {
                *lib.get::<Entry>(b"dv_doubao_window_v1\0")
                    .map_err(|_| missing)?
            }
        };
        let mut context = Context {
            login,
            result: None,
        };
        let status = entry(
            (&raw mut context).cast(),
            login.english,
            cancelled,
            confirmed,
        );
        match context.result {
            Some(Ok(true)) if status == 0 => Ok(true),
            Some(Err(error)) => Err(error),
            _ if status == 1 => Ok(false),
            _ => Err("无法完成官方授权 / Official sign-in failed".into()),
        }
    }
}

pub(crate) fn run(login: &WebLogin<'_>) -> Result<bool, String> {
    #[cfg(windows)]
    return windows::run(login);
    #[cfg(not(windows))]
    {
        let _ = login;
        Err("Official sign-in window requires Windows".into())
    }
}
