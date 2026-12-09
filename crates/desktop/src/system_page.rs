//! Windows protocol-handler dispatch for destinations validated by the caller.
#[cfg(windows)]
pub(crate) fn open_official_page(url: &str) -> Result<(), String> {
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    let operation: Vec<u16> = "open\0".encode_utf16().collect();
    let target: Vec<u16> = format!("{url}\0").encode_utf16().collect();
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            operation.as_ptr(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if result as isize <= 32 {
        Err("无法打开页面，请检查默认浏览器或 Microsoft Store 是否可用 [DV-X11]".into())
    } else {
        Ok(())
    }
}

#[cfg(not(windows))]
pub(crate) fn open_official_page(_url: &str) -> Result<(), String> {
    Err("此功能需要 Windows".into())
}
