//! Resolve the OS package identity, never infer it from a filename or a marker.
use std::path::PathBuf;

/// The ordinary packaged launch has a single, fixed data boundary. A renamed
/// executable, environment variable or repack by another publisher cannot opt in.
#[cfg(windows)]
pub(crate) fn original_store() -> Result<bool, String> {
    use windows_sys::Win32::{
        Foundation::{APPMODEL_ERROR_NO_PACKAGE, ERROR_SUCCESS},
        Storage::Packaging::Appx::GetCurrentPackageFamilyName,
    };
    let mut family = [0u16; 256];
    let mut size = family.len() as u32;
    // SAFETY: size is in UTF-16 units. Windows includes the terminating NUL.
    match unsafe { GetCurrentPackageFamilyName(&mut size, family.as_mut_ptr()) } {
        APPMODEL_ERROR_NO_PACKAGE => Ok(false),
        ERROR_SUCCESS if (2..=family.len() as u32).contains(&size) => {
            let current = &family[..size as usize - 1];
            Ok(current
                .iter()
                .copied()
                .eq(crate::native_profile::migration::FAMILY.encode_utf16()))
        }
        _ => Err("无法核对应用安装信息 [DV-X15]".into()),
    }
}

#[cfg(not(windows))]
pub(crate) fn original_store() -> Result<bool, String> {
    Ok(false)
}

#[cfg(windows)]
pub fn installed_root() -> Result<Option<PathBuf>, String> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::{
        Foundation::{APPMODEL_ERROR_NO_PACKAGE, ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS},
        Storage::Packaging::Appx::GetCurrentPackagePath,
    };
    let mut length = 0;
    // SAFETY: The first call obtains the required UTF-16 buffer size.
    let result = unsafe { GetCurrentPackagePath(&mut length, std::ptr::null_mut()) };
    if result == APPMODEL_ERROR_NO_PACKAGE {
        return Ok(None);
    }
    if result != ERROR_INSUFFICIENT_BUFFER || length == 0 || length > 32768 {
        return Err(format!("无法读取应用安装信息（系统代码 {result}）[DV-X15]"));
    }
    let mut buffer = vec![0u16; length as usize];
    // SAFETY: The buffer has the size returned by Windows and lives through the call.
    let result = unsafe { GetCurrentPackagePath(&mut length, buffer.as_mut_ptr()) };
    if result != ERROR_SUCCESS || length == 0 || length as usize > buffer.len() {
        return Err(format!("无法读取应用安装目录（系统代码 {result}）[DV-X15]"));
    }
    buffer.truncate(length as usize - 1);
    Ok(Some(PathBuf::from(std::ffi::OsString::from_wide(&buffer))))
}

#[cfg(not(windows))]
pub fn installed_root() -> Result<Option<PathBuf>, String> {
    Ok(None)
}
