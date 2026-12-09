use std::path::PathBuf;

pub fn choose(frame: &eframe::Frame) -> Result<Option<PathBuf>, String> {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use std::{ffi::OsString, os::windows::ffi::OsStringExt};
        use windows_sys::Win32::UI::Controls::Dialogs::{
            CommDlgExtendedError, GetOpenFileNameW, OFN_EXPLORER, OFN_FILEMUSTEXIST,
            OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
        };

        let handle = frame
            .window_handle()
            .map_err(|_| "找不到文件选择器的父窗口")?;
        let RawWindowHandle::Win32(owner) = handle.as_raw() else {
            return Err("找不到文件选择器的父窗口".into());
        };
        let filter: Vec<u16> =
            "Audio (*.wav;*.mp3;*.flac;*.ogg;*.aac;*.m4a)\0*.wav;*.mp3;*.flac;*.ogg;*.aac;*.m4a\0\0"
                .encode_utf16()
                .collect();
        let mut path = vec![0u16; 32_768];
        let mut dialog = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: owner.hwnd.get() as _,
            lpstrFilter: filter.as_ptr(),
            nFilterIndex: 1,
            lpstrFile: path.as_mut_ptr(),
            nMaxFile: path.len() as u32,
            Flags: OFN_EXPLORER
                | OFN_FILEMUSTEXIST
                | OFN_PATHMUSTEXIST
                | OFN_NOCHANGEDIR
                | OFN_HIDEREADONLY,
            ..Default::default()
        };
        // The frame, filter and output buffer outlive the synchronous dialog.
        // The owner is the winit window on the current UI thread.
        if unsafe { GetOpenFileNameW(&mut dialog) } == 0 {
            let error = unsafe { CommDlgExtendedError() };
            return if error == 0 {
                Ok(None)
            } else {
                Err(format!("无法打开音效文件选择器（{error:#x}）"))
            };
        }
        let end = path
            .iter()
            .position(|&ch| ch == 0)
            .ok_or("音效文件路径过长")?;
        Ok(Some(PathBuf::from(OsString::from_wide(&path[..end]))))
    }
    #[cfg(not(windows))]
    {
        let _ = frame;
        Err("音效文件选择器只支持 Windows".into())
    }
}
