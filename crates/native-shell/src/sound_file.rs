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
    file_dialog(frame, filter, false)
}

pub fn save_backup(frame: &eframe::Frame) -> Result<Option<PathBuf>, String> {
    file_dialog(frame, "JSON (*.json)\0*.json\0\0", true)
}

fn file_dialog(frame: &eframe::Frame, filter: &str, save: bool) -> Result<Option<PathBuf>, String> {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use windows_sys::Win32::UI::Controls::Dialogs::{
            CommDlgExtendedError, GetOpenFileNameW, GetSaveFileNameW, OFN_EXPLORER,
            OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST, OPENFILENAMEW,
        };

        let handle = frame
            .window_handle()
            .map_err(|_| "找不到文件选择器的父窗口")?;
        let RawWindowHandle::Win32(owner) = handle.as_raw() else {
            return Err("找不到文件选择器的父窗口".into());
        };
        let filter: Vec<u16> = filter.encode_utf16().collect();
        selected_file(|path| {
            let extension: Vec<u16> = "json\0".encode_utf16().collect();
            if save {
                for (dst, ch) in path
                    .iter_mut()
                    .zip("danmakuvoice-backup.json".encode_utf16())
                {
                    *dst = ch;
                }
            }
            let mut dialog = OPENFILENAMEW {
                lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
                hwndOwner: owner.hwnd.get() as _,
                lpstrFilter: filter.as_ptr(),
                nFilterIndex: 1,
                lpstrFile: path.as_mut_ptr(),
                nMaxFile: path.len() as u32,
                lpstrDefExt: if save {
                    extension.as_ptr()
                } else {
                    std::ptr::null()
                },
                Flags: OFN_EXPLORER
                    | if save { 0 } else { OFN_FILEMUSTEXIST }
                    | OFN_PATHMUSTEXIST
                    | OFN_NOCHANGEDIR
                    | OFN_HIDEREADONLY,
                ..Default::default()
            };
            // The frame, filter and output buffer outlive the synchronous dialog.
            // The owner is the winit window on the current UI thread.
            let accepted = unsafe {
                if save {
                    GetSaveFileNameW(&mut dialog)
                } else {
                    GetOpenFileNameW(&mut dialog)
                }
            };
            if accepted != 0 {
                Ok(true)
            } else {
                match unsafe { CommDlgExtendedError() } {
                    0 => Ok(false),
                    code => Err(code),
                }
            }
        })
    }
    #[cfg(not(windows))]
    {
        let _ = (frame, filter, save);
        Err("文件选择器只支持 Windows".into())
    }
}

#[cfg(windows)]
fn selected_file(
    select: impl FnOnce(&mut [u16]) -> Result<bool, u32>,
) -> Result<Option<PathBuf>, String> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt};
    let mut path = vec![0u16; 32_768];
    if !select(&mut path).map_err(|code| format!("无法打开文件选择器（{code:#x}）"))? {
        return Ok(None);
    }
    let end = path.iter().position(|&ch| ch == 0).ok_or("文件路径过长")?;
    Ok(Some(PathBuf::from(OsString::from_wide(&path[..end]))))
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    #[test]
    fn injected_dialog_preserves_unicode_and_ignores_output_on_cancel_or_failure() {
        let selected = r"C:\临时档案\参考 音频🎵.wav";
        let pick = |path: &mut [u16]| {
            for (dst, src) in path.iter_mut().zip(selected.encode_utf16()) {
                *dst = src;
            }
        };
        assert_eq!(
            selected_file(|path| {
                pick(path);
                Ok(true)
            })
            .unwrap(),
            Some(PathBuf::from(selected))
        );
        assert_eq!(
            selected_file(|path| {
                pick(path);
                Ok(false)
            })
            .unwrap(),
            None
        );
        assert!(
            selected_file(|path| {
                pick(path);
                Err(0x3003)
            })
            .unwrap_err()
            .contains("0x3003")
        );
        assert!(
            selected_file(|path| {
                path.fill(65);
                Ok(true)
            })
            .is_err()
        );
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
