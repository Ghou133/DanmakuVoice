use std::path::PathBuf;

pub fn choose_reference(frame: &eframe::Frame) -> Result<Option<PathBuf>, String> {
    choose_path(
        frame,
        "Audio (*.wav;*.mp3;*.flac;*.ogg;*.m4a)\0*.wav;*.mp3;*.flac;*.ogg;*.m4a\0\0",
    )
}

pub fn choose(frame: &eframe::Frame) -> Result<Option<PathBuf>, String> {
    choose_path(
        frame,
        "Audio (*.wav;*.mp3;*.flac;*.ogg;*.aac;*.m4a)\0*.wav;*.mp3;*.flac;*.ogg;*.aac;*.m4a\0\0",
    )
}

pub fn choose_backup(frame: &eframe::Frame) -> Result<Option<PathBuf>, String> {
    choose_path(frame, "JSON (*.json)\0*.json\0\0")
}

fn choose_path(frame: &eframe::Frame, filter: &str) -> Result<Option<PathBuf>, String> {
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
        let filter: Vec<u16> = filter.encode_utf16().collect();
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
                Err(format!("无法打开文件选择器（{error:#x}）"))
            };
        }
        let end = path.iter().position(|&ch| ch == 0).ok_or("文件路径过长")?;
        Ok(Some(PathBuf::from(OsString::from_wide(&path[..end]))))
    }
    #[cfg(not(windows))]
    {
        let _ = (frame, filter);
        Err("文件选择器只支持 Windows".into())
    }
}

#[cfg(windows)]
pub fn choose_directory(frame: &eframe::Frame) -> Result<Option<PathBuf>, String> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::{ffi::OsString, os::windows::ffi::OsStringExt};
    use windows::{
        Win32::{
            Foundation::{ERROR_CANCELLED, HWND},
            System::Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
                CoTaskMemFree, CoUninitialize,
            },
            UI::Shell::{
                FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS,
                FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH,
            },
        },
        core::HRESULT,
    };

    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { CoUninitialize() };
        }
    }

    fn select(owner: HWND) -> windows::core::Result<Option<PathBuf>> {
        // The synchronous dialog runs on its owner's UI thread. Release COM objects
        // before balancing the successful apartment initialization (including S_FALSE).
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
            let _apartment = Apartment;
            let dialog: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            dialog.SetOptions(
                dialog.GetOptions()?
                    | FOS_NOCHANGEDIR
                    | FOS_PICKFOLDERS
                    | FOS_FORCEFILESYSTEM
                    | FOS_PATHMUSTEXIST,
            )?;
            match dialog.Show(Some(owner)) {
                Ok(()) => {}
                Err(error) if error.code() == HRESULT::from_win32(ERROR_CANCELLED.0) => {
                    return Ok(None);
                }
                Err(error) => return Err(error),
            }
            let item = dialog.GetResult()?;
            let display_name = item.GetDisplayName(SIGDN_FILESYSPATH)?;
            let directory = OsString::from_wide(display_name.as_wide());
            CoTaskMemFree(Some(display_name.0.cast()));
            Ok(Some(PathBuf::from(directory)))
        }
    }

    let handle = frame.window_handle().map_err(|error| error.to_string())?;
    let RawWindowHandle::Win32(owner) = handle.as_raw() else {
        return Err("无法获取 Windows 窗口句柄".into());
    };
    select(HWND(owner.hwnd.get() as *mut _)).map_err(|error| error.to_string())
}

#[cfg(not(windows))]
pub fn choose_directory(_: &eframe::Frame) -> Result<Option<PathBuf>, String> {
    Err("目录选择器只支持 Windows".into())
}
