use std::path::PathBuf;

const BACKUP_FILTER: &str = "JSON (*.json)\0*.json\0\0";

pub fn choose_reference(frame: &eframe::Frame) -> Result<Option<PathBuf>, String> {
    choose_path(
        frame,
        "Audio (*.wav;*.mp3;*.flac;*.ogg;*.m4a)\0*.wav;*.mp3;*.flac;*.ogg;*.m4a\0\0",
    )
}

pub fn choose(frame: &eframe::Frame) -> Result<Option<PathBuf>, String> {
    #[cfg(all(windows, feature = "qa-resident"))]
    if let Some(path) = resident_audio_path()? {
        return Ok(Some(path));
    }
    choose_path(
        frame,
        "Audio (*.wav;*.mp3;*.flac;*.ogg;*.aac;*.m4a)\0*.wav;*.mp3;*.flac;*.ogg;*.aac;*.m4a\0\0",
    )
}

pub fn choose_backup(frame: &eframe::Frame) -> Result<Option<PathBuf>, String> {
    choose_path(frame, BACKUP_FILTER)
}

fn choose_path(frame: &eframe::Frame, filter: &str) -> Result<Option<PathBuf>, String> {
    file_dialog(frame, filter, false)
}

pub fn save_backup(frame: &eframe::Frame) -> Result<Option<PathBuf>, String> {
    file_dialog(frame, BACKUP_FILTER, true)
}

/// Simulate only the picker result for a fresh --qa-resident process. The
/// caller cannot choose a filename or redirect it away from that process's
/// isolated, newly seeded profile. Any invalid opt-in fails without a dialog.
#[cfg(all(windows, feature = "qa-resident"))]
pub(crate) fn resident_audio_path() -> Result<Option<PathBuf>, String> {
    resident_picker_path(
        "DV_QA_AUDIO_RESIDENT_ROOT_V1",
        "Silver moon over the lake · 漂浮在星河里的小水滴.wav",
    )
}

#[cfg(all(windows, feature = "qa-resident"))]
fn resident_picker_path(gate: &str, file_name: &str) -> Result<Option<PathBuf>, String> {
    use std::os::windows::fs::MetadataExt;
    use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;

    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(std::ffi::OsStr::new("--qa-resident")) {
        return Ok(None);
    }
    let Some(opt_in) = std::env::var_os(gate) else {
        return Ok(None);
    };
    let invalid = "无效的隔离测试文件路径";
    let root = PathBuf::from(args.next().ok_or(invalid)?);
    if args.next().is_some() || !root.is_absolute() || root.as_os_str() != opt_in.as_os_str() {
        return Err(invalid.into());
    }
    let dir = root.symlink_metadata().map_err(|_| invalid)?;
    if !dir.is_dir() || dir.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(invalid.into());
    }
    let file = root.join(file_name);
    match file.symlink_metadata() {
        Ok(meta)
            if meta.is_file() && meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0 => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        _ => return Err(invalid.into()),
    }
    Ok(Some(file))
}

fn file_dialog(frame: &eframe::Frame, filter: &str, save: bool) -> Result<Option<PathBuf>, String> {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        use windows_sys::Win32::UI::Controls::Dialogs::{
            CommDlgExtendedError, GetOpenFileNameW, GetSaveFileNameW, OFN_DONTADDTORECENT,
            OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST,
            OPENFILENAMEW,
        };

        let backup = filter == BACKUP_FILTER;
        #[cfg(feature = "qa-resident")]
        if backup
            && let Some(path) =
                resident_picker_path("DV_QA_BACKUP_RESIDENT_ROOT_V1", "qa-backup-roundtrip.json")?
        {
            return Ok(Some(path));
        }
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
                    | if backup { OFN_DONTADDTORECENT } else { 0 }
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
