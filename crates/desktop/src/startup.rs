//! Opt-in current-user Windows startup. No registry write occurs on load.

use std::ffi::OsStr;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr;

use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegCreateKeyExW,
    RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const VALUE_NAME: &str = "DanmakuVoice";
const MAX_VALUE_BYTES: u32 = 32 * 1024;
const NATIVE_VALUE: &str = "DanmakuVoice-native-internal.AccountProfile";

// Release builds keep Cargo's name until staged in the portable ZIP.
// Reading, updating and removing a setting must accept the same two names.
// Ownership still requires the full command, including the exact profile path.
fn native_preview_executable(exe: &Path) -> bool {
    exe.file_name().and_then(OsStr::to_str).is_some_and(|name| {
        name.eq_ignore_ascii_case("danmakuvoice-native.exe")
            || name.eq_ignore_ascii_case("DanmakuVoice-native-preview.exe")
    })
}

pub struct NativeStartup {
    enabled: bool,
    ticket: uuid::Uuid,
    revision: u64,
}

impl NativeStartup {
    pub fn enabled(&self) -> bool {
        self.enabled
    }
}

impl crate::OfflinePreview {
    pub fn native_startup(
        &self,
        revision: u64,
        change: Option<NativeStartup>,
    ) -> Result<NativeStartup, String> {
        if self.startup_home.is_none() {
            return Err("离线预览不能修改启动设置".into());
        }
        if crate::package::installed_root()?.is_some() {
            if !matches!(
                self._profile,
                crate::native_profile::Profile::Installed { .. }
            ) {
                return Err("仅商店应用可修改此启动项".into());
            }
            return self.update_startup(revision, change, || {
                Ok((store_startup_enabled, set_store_preference))
            });
        }
        let _guard = NativeRunGuard::acquire()?;
        self.native_startup_with(
            revision,
            change,
            || {
                let exe = std::env::current_exe().map_err(|e| e.to_string())?;
                if !native_preview_executable(&exe) {
                    return Err("仅支持本内部版本的原生可执行文件".into());
                }
                Ok(exe)
            },
            || read_run(NATIVE_VALUE),
            |line| write_run(NATIVE_VALUE, line),
        )
    }

    #[doc(hidden)]
    pub fn native_startup_with(
        &self,
        revision: u64,
        change: Option<NativeStartup>,
        target: impl FnOnce() -> Result<std::path::PathBuf, String>,
        mut read: impl FnMut() -> io::Result<Option<Vec<u16>>>,
        write: impl FnOnce(Option<Vec<u16>>) -> io::Result<()>,
    ) -> Result<NativeStartup, String> {
        let parent = self
            .startup_home
            .as_ref()
            .ok_or("离线预览不能修改启动设置")?;
        self.update_startup(revision, change, || {
            let exe = target()?;
            if !exe.is_absolute() {
                return Err("启动程序路径无效".into());
            }
            let expected = native_command(&exe, parent.as_deref()).map_err(|e| e.to_string())?;
            if expected.len() >= 260 {
                return Err("启动命令超出 Windows Run 长度限制".into());
            }
            let command = expected.clone();
            let probe = move || match read()? {
                None => Ok(false),
                Some(value) if value == expected => Ok(true),
                _ => Err(io::Error::other(
                    "已有其他原生程序或配置的启动登记，不会覆盖",
                )),
            };
            Ok((probe, move |enabled: bool| {
                write(enabled.then_some(command))
            }))
        })
    }

    fn update_startup<R, W>(
        &self,
        revision: u64,
        change: Option<NativeStartup>,
        backend: impl FnOnce() -> Result<(R, W), String>,
    ) -> Result<NativeStartup, String>
    where
        R: FnMut() -> io::Result<bool>,
        W: FnOnce(bool) -> io::Result<()>,
    {
        let mut active = self.startup_ticket.lock().map_err(|_| "启动设置暂不可用")?;
        let previous = active.take();
        if !self.app.valid_startup_revision(revision)? {
            return Err("设置已更新，请重新读取".into());
        }
        let (mut probe, write) = backend()?;
        let mut enabled = probe().map_err(|e| e.to_string())?;
        if let Some(old) = change {
            if previous != Some(old.ticket) || old.revision != revision || old.enabled != enabled {
                return Err("启动状态已变化，请重新读取".into());
            }
            let wanted = !enabled;
            let result = write(wanted);
            enabled = probe().map_err(|e| e.to_string())?;
            result.map_err(|e| e.to_string())?;
            if enabled != wanted {
                return Err("Windows 未确认启动设置".into());
            }
        }
        let ticket = uuid::Uuid::new_v4();
        *active = Some(ticket);
        Ok(NativeStartup {
            enabled,
            ticket,
            revision,
        })
    }
}

struct OpenKey(HKEY);

fn native_command(exe: &Path, parent: Option<&Path>) -> io::Result<Vec<u16>> {
    let mut expected = quoted(exe.as_os_str())?;
    expected.extend(" --account-profile".encode_utf16());
    if let Some(parent) = parent {
        expected.push(32);
        expected.extend(quoted(parent.as_os_str())?);
    }
    Ok(expected)
}

pub(crate) fn clear_native_run(parent: Option<&Path>) -> Result<(), String> {
    use windows_sys::Win32::{
        Foundation::INVALID_HANDLE_VALUE,
        Storage::FileSystem::{CommitTransaction, CreateTransaction},
        System::Registry::RegOpenKeyTransactedW,
    };
    if crate::package::installed_root()?.is_some() {
        if crate::package::original_store()?
            && store_startup_enabled().map_err(|e| e.to_string())?
        {
            set_store_preference(false).map_err(|e| e.to_string())?;
        }
        return Ok(());
    }
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    if !native_preview_executable(&exe) {
        return Ok(());
    }
    let expected = native_command(&exe, parent).map_err(|error| error.to_string())?;
    let _guard = NativeRunGuard::acquire()?;
    let transaction =
        unsafe { CreateTransaction(ptr::null_mut(), ptr::null_mut(), 0, 0, 0, 0, ptr::null()) };
    if transaction == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error().to_string());
    }
    let transaction = NativeRunGuard(transaction);
    let mut key = ptr::null_mut();
    let status = unsafe {
        RegOpenKeyTransactedW(
            HKEY_CURRENT_USER,
            wide_nul(RUN_KEY).as_ptr(),
            0,
            KEY_QUERY_VALUE | KEY_SET_VALUE,
            &mut key,
            transaction.0,
            ptr::null(),
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    if status != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(status as i32).to_string());
    }
    let key = OpenKey(key);
    let value = read_key(&key, NATIVE_VALUE, true).map_err(|error| error.to_string())?;
    remove_exact(&expected, value, || {
        let status = unsafe { RegDeleteValueW(key.0, wide_nul(NATIVE_VALUE).as_ptr()) };
        if status != ERROR_SUCCESS {
            return Err(io::Error::from_raw_os_error(status as i32).to_string());
        }
        drop(key);
        if unsafe { CommitTransaction(transaction.0) } == 0 {
            return Err(io::Error::last_os_error().to_string());
        }
        Ok(())
    })
}

fn remove_exact(
    expected: &[u16],
    value: Option<Vec<u16>>,
    commit: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    if value.as_deref() == Some(expected) {
        commit()
    } else {
        Ok(())
    }
}

struct NativeRunGuard(windows_sys::Win32::Foundation::HANDLE);

impl NativeRunGuard {
    fn acquire() -> Result<Self, String> {
        use windows_sys::Win32::{
            Foundation::{ERROR_ALREADY_EXISTS, GetLastError},
            System::Threading::CreateMutexW,
        };
        let name = wide_nul("Global\\DanmakuVoice-native-internal.AccountProfile.Run");
        let handle = unsafe { CreateMutexW(ptr::null(), 0, name.as_ptr()) };
        if handle.is_null() {
            return Err(io::Error::last_os_error().to_string());
        }
        let existing = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        let guard = Self(handle);
        if existing {
            return Err("启动登记正在由其他窗口读取或修改".into());
        }
        Ok(guard)
    }
}
impl Drop for NativeRunGuard {
    fn drop(&mut self) {
        unsafe { windows_sys::Win32::Foundation::CloseHandle(self.0) };
    }
}

impl Drop for OpenKey {
    fn drop(&mut self) {
        // SAFETY: This handle was returned by RegOpenKeyExW in this module.
        unsafe { RegCloseKey(self.0) };
    }
}

fn wide_nul(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

fn open_run_key(access: u32) -> io::Result<Option<OpenKey>> {
    let mut handle = ptr::null_mut();
    let path = wide_nul(RUN_KEY);
    // SAFETY: path has a trailing NUL and handle points to writable storage.
    let status = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, access, &mut handle) };
    match status {
        ERROR_SUCCESS => Ok(Some(OpenKey(handle))),
        ERROR_FILE_NOT_FOUND => Ok(None),
        other => Err(io::Error::from_raw_os_error(other as i32)),
    }
}

fn create_run_key() -> io::Result<OpenKey> {
    let mut handle = ptr::null_mut();
    let mut disposition = 0;
    let path = wide_nul(RUN_KEY);
    // SAFETY: path is NUL terminated; the two output pointers are writable.
    // The key belongs to the current user and needs no administrator rights.
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            path.as_ptr(),
            0,
            ptr::null(),
            0,
            KEY_SET_VALUE,
            ptr::null(),
            &mut handle,
            &mut disposition,
        )
    };
    if status == ERROR_SUCCESS {
        Ok(OpenKey(handle))
    } else {
        Err(io::Error::from_raw_os_error(status as i32))
    }
}

fn quoted(value: &OsStr) -> io::Result<Vec<u16>> {
    let units: Vec<u16> = value.encode_wide().collect();
    if units.contains(&0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "路径包含 NUL 字符",
        ));
    }
    let mut result = vec![b'"' as u16];
    let mut backslashes = 0;
    for unit in units {
        if unit == b'\\' as u16 {
            backslashes += 1;
        } else if unit == b'"' as u16 {
            result.extend(std::iter::repeat_n(b'\\' as u16, backslashes * 2 + 1));
            result.push(unit);
            backslashes = 0;
        } else {
            result.extend(std::iter::repeat_n(b'\\' as u16, backslashes));
            result.push(unit);
            backslashes = 0;
        }
    }
    result.extend(std::iter::repeat_n(b'\\' as u16, backslashes * 2));
    result.push(b'"' as u16);
    Ok(result)
}

fn command_line(exe: &Path, data_dir: &Path) -> io::Result<Vec<u16>> {
    if !exe.is_absolute() || !data_dir.is_absolute() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "开机启动需要绝对路径",
        ));
    }
    let mut line = quoted(exe.as_os_str())?;
    line.extend(" --data-dir ".encode_utf16());
    line.extend(quoted(data_dir.as_os_str())?);
    Ok(line)
}

pub fn is_enabled(exe: &Path, data_dir: &Path) -> io::Result<bool> {
    #[cfg(test)]
    if crate::isolated_unit_host() {
        return Ok(false);
    }
    if crate::package::installed_root()
        .map_err(io::Error::other)?
        .is_some()
    {
        return store_startup_enabled();
    }
    let expected = command_line(exe, data_dir)?;
    Ok(read_run(VALUE_NAME)?.is_some_and(|value| value == expected))
}

fn read_run(name: &str) -> io::Result<Option<Vec<u16>>> {
    let Some(key) = open_run_key(KEY_QUERY_VALUE)? else {
        return Ok(None);
    };
    read_key(&key, name, false)
}

fn read_key(key: &OpenKey, name: &str, strict: bool) -> io::Result<Option<Vec<u16>>> {
    let name = wide_nul(name);
    let mut kind = 0;
    let mut byte_count = 0;
    // SAFETY: name is NUL terminated; output pointers are valid for writes.
    let status = unsafe {
        RegQueryValueExW(
            key.0,
            name.as_ptr(),
            ptr::null(),
            &mut kind,
            ptr::null_mut(),
            &mut byte_count,
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if status != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(status as i32));
    }
    if kind != REG_SZ || byte_count == 0 || byte_count > MAX_VALUE_BYTES || byte_count % 2 != 0 {
        return Ok(Some(Vec::new()));
    }
    let mut value = vec![0_u16; byte_count as usize / 2];
    // SAFETY: value provides byte_count writable bytes; name remains valid.
    let status = unsafe {
        RegQueryValueExW(
            key.0,
            name.as_ptr(),
            ptr::null(),
            &mut kind,
            value.as_mut_ptr().cast::<u8>(),
            &mut byte_count,
        )
    };
    if status != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(status as i32));
    }
    if kind != REG_SZ || byte_count % 2 != 0 {
        return Ok(Some(Vec::new()));
    }
    value.truncate(byte_count as usize / 2);
    if value.last() == Some(&0) {
        value.pop();
    } else if strict {
        return Ok(Some(Vec::new()));
    }
    Ok(Some(value))
}

/// Called only from the user's explicit startup setting. It touches this
/// application's HKCU Run value and never requests administrator access.
pub fn set_enabled(exe: &Path, data_dir: &Path, enabled: bool) -> io::Result<()> {
    #[cfg(test)]
    assert!(
        !crate::isolated_unit_host(),
        "unexpected startup write in an isolated test"
    );
    route_preference(
        crate::package::installed_root()
            .map_err(io::Error::other)?
            .is_some(),
        enabled,
        set_store_preference,
        |enabled| set_portable_preference(exe, data_dir, enabled),
    )
}

fn route_preference(
    packaged: bool,
    enabled: bool,
    store: impl FnOnce(bool) -> io::Result<()>,
    portable: impl FnOnce(bool) -> io::Result<()>,
) -> io::Result<()> {
    if packaged {
        store(enabled)
    } else {
        portable(enabled)
    }
}

fn store_startup_enabled() -> io::Result<bool> {
    Ok(store_enabled(
        store_task()?.State().map_err(io::Error::other)?,
    ))
}

fn set_store_preference(enabled: bool) -> io::Result<()> {
    let task = store_task()?;
    if enabled {
        let state = task
            .RequestEnableAsync()
            .map_err(io::Error::other)?
            .join()
            .map_err(io::Error::other)?;
        if !store_enabled(state) {
            return Err(io::Error::other(
                "Windows 已禁用开机启动，请在系统设置的「应用 → 启动」中允许 [DV-X16]",
            ));
        }
    } else {
        task.Disable().map_err(io::Error::other)?;
    }
    Ok(())
}

fn set_portable_preference(exe: &Path, data_dir: &Path, enabled: bool) -> io::Result<()> {
    // Portable copies and isolated --data-dir sessions share the HKCU Run key
    // name. Turning startup off in one copy must not remove another copy's
    // opt-in entry.
    if !enabled && !is_enabled(exe, data_dir)? {
        return Ok(());
    }
    let line = if enabled {
        Some(command_line(exe, data_dir)?)
    } else {
        None
    };
    write_run(VALUE_NAME, line)
}

fn write_run(name: &str, line: Option<Vec<u16>>) -> io::Result<()> {
    let enabled = line.is_some();
    let key = match open_run_key(KEY_SET_VALUE)? {
        Some(key) => key,
        None if enabled => create_run_key()?,
        None => return Ok(()),
    };
    let name = wide_nul(name);
    let status = if let Some(mut line) = line {
        line.push(0);
        // SAFETY: key is open for writes, name and line are NUL terminated.
        unsafe {
            RegSetValueExW(
                key.0,
                name.as_ptr(),
                0,
                REG_SZ,
                line.as_ptr().cast::<u8>(),
                (line.len() * 2) as u32,
            )
        }
    } else {
        // SAFETY: key is open for writes and name is NUL terminated.
        unsafe { RegDeleteValueW(key.0, name.as_ptr()) }
    };
    if status == ERROR_SUCCESS || (!enabled && status == ERROR_FILE_NOT_FOUND) {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(status as i32))
    }
}

fn store_task() -> io::Result<windows::ApplicationModel::StartupTask> {
    windows::ApplicationModel::StartupTask::GetAsync(&windows_core::HSTRING::from(
        "DanmakuVoiceStartup",
    ))
    .map_err(io::Error::other)?
    .join()
    .map_err(io::Error::other)
}

fn store_enabled(state: windows::ApplicationModel::StartupTaskState) -> bool {
    use windows::ApplicationModel::StartupTaskState;
    state == StartupTaskState::Enabled || state == StartupTaskState::EnabledByPolicy
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_preview_recognizes_the_shipped_name_but_does_not_claim_another_copy() {
        let package = Path::new(r"C:\试用 A\DanmakuVoice-native-preview.exe");
        let build = Path::new(r"C:\试用 A\danmakuvoice-native.exe");
        let home = package.parent();
        for exe in [
            package,
            build,
            Path::new(r"C:\test\DANMAKUVOICE-NATIVE-PREVIEW.EXE"),
        ] {
            assert!(native_preview_executable(exe));
        }
        for name in [
            "DanmakuVoice.exe",
            "DanmakuVoice-native-preview.exe.bak",
            "DanmakuVoice-native-preview-2.exe",
            "old-DanmakuVoice-native.exe",
            "custom.exe",
        ] {
            assert!(!native_preview_executable(Path::new(name)));
        }
        let command = native_command(package, home).unwrap();
        assert_eq!(
            String::from_utf16(&command).unwrap(),
            r#""C:\试用 A\DanmakuVoice-native-preview.exe" --account-profile "C:\试用 A""#
        );
        for other in [
            native_command(build, home),
            native_command(package, Some(Path::new(r"C:\试用 B"))),
            native_command(package, None),
        ] {
            remove_exact(&command, Some(other.unwrap()), || panic!("foreign command")).unwrap();
        }
    }

    #[test]
    fn c22_fake_registry_preserves_every_unowned_value() {
        use std::collections::HashMap;
        let exe = Path::new(r"C:\fixture\danmakuvoice-native.exe");
        let parent = Path::new(r"C:\profile A");
        let expected = native_command(exe, Some(parent)).unwrap();
        for entry in [
            None,
            Some(vec![]),
            Some(native_command(exe, None).unwrap()),
            Some(native_command(exe, Some(Path::new(r"C:\profile B"))).unwrap()),
            Some(native_command(Path::new(r"D:\danmakuvoice-native.exe"), Some(parent)).unwrap()),
            Some(expected.clone()),
        ] {
            let mut registry = HashMap::from([(VALUE_NAME, expected.clone())]);
            if let Some(value) = &entry {
                registry.insert(NATIVE_VALUE, value.clone());
            }
            remove_exact(&expected, registry.get(NATIVE_VALUE).cloned(), || {
                registry.remove(NATIVE_VALUE);
                Ok(())
            })
            .unwrap();
            assert_eq!(registry.get(VALUE_NAME), Some(&expected));
            assert_eq!(
                registry.get(NATIVE_VALUE),
                entry.as_ref().filter(|value| **value != expected)
            );
        }
    }

    #[test]
    fn installed_startup_requires_a_fresh_read_and_checks_windows_after_write() {
        let temp = tempfile::tempdir().unwrap();
        let current = crate::OfflinePreview::open_account_profile(Some(temp.path())).unwrap();
        let revision = current.snapshot_since(None).unwrap()["config_revision"]
            .as_u64()
            .unwrap();
        let enabled = std::cell::Cell::new(true);
        let writes = std::cell::Cell::new(0);
        let backend = || {
            Ok((
                || Ok(enabled.get()),
                |wanted| {
                    writes.set(writes.get() + 1);
                    enabled.set(wanted);
                    Ok(())
                },
            ))
        };
        let first = current.update_startup(revision, None, backend).unwrap();
        assert!(first.enabled());
        assert_eq!(writes.get(), 0);
        enabled.set(false);
        assert!(
            current
                .update_startup(revision, Some(first), backend)
                .is_err()
        );
        assert_eq!(writes.get(), 0);
        let ticket = current.update_startup(revision, None, backend).unwrap();
        let applied = current
            .update_startup(revision, Some(ticket), backend)
            .unwrap();
        assert!(applied.enabled());
        assert_eq!(writes.get(), 1);
        let refused =
            current.update_startup(revision, Some(applied), || Ok((|| Ok(true), |_| Ok(()))));
        assert!(matches!(refused, Err(e) if e.contains("未确认")));
    }

    #[test]
    fn native_startup_refuses_stale_foreign_unsupported_and_failed_writes() {
        use crate::OfflinePreview;
        let base = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let account = OfflinePreview::open_account_profile(Some(base.path())).unwrap();
        let revision = account.snapshot_since(None).unwrap()["config_revision"]
            .as_u64()
            .unwrap();
        let exe = || Ok(std::path::PathBuf::from(r"C:\native trial\native.exe"));
        let unused = |_| -> io::Result<()> { panic!("unexpected write") };
        let empty = || Ok(None);
        for offline in [
            OfflinePreview::open().unwrap(),
            OfflinePreview::open_saved(Some(other.path())).unwrap(),
        ] {
            assert!(
                offline
                    .native_startup_with(revision, None, || panic!(), || panic!(), unused)
                    .is_err()
            );
        }
        assert!(
            account
                .native_startup_with(
                    revision,
                    None,
                    || Err("unsupported".into()),
                    || panic!(),
                    unused
                )
                .is_err()
        );
        let read = || {
            account
                .native_startup_with(revision, None, exe, empty, unused)
                .unwrap()
        };
        let obsolete = read();
        let _newer = read();
        assert!(
            account
                .native_startup_with(revision, Some(obsolete), exe, empty, unused)
                .is_err()
        );
        let expected: Vec<u16> = format!(
            r#""C:\native trial\native.exe" --account-profile "{}""#,
            base.path().display()
        )
        .encode_utf16()
        .collect();
        assert!(
            account
                .native_startup_with(
                    revision,
                    Some(read()),
                    exe,
                    || Ok(Some(expected.clone())),
                    unused
                )
                .is_err()
        );
        assert!(
            account
                .native_startup_with(revision + 1, Some(read()), exe, || panic!(), unused)
                .is_err()
        );
        assert!(
            account
                .native_startup_with(revision, Some(read()), exe, || Ok(Some(vec![123])), unused)
                .is_err()
        );
        let other = OfflinePreview::open_account_profile(Some(other.path())).unwrap();
        let next = other.snapshot_since(None).unwrap()["config_revision"]
            .as_u64()
            .unwrap();
        assert!(
            other
                .native_startup_with(next, Some(read()), exe, empty, unused)
                .is_err()
        );
        for denied in [false, true] {
            let mut reads = 0;
            assert!(
                account
                    .native_startup_with(
                        revision,
                        Some(read()),
                        exe,
                        || {
                            reads += 1;
                            Ok(None)
                        },
                        |line| {
                            assert_eq!(line.as_ref(), Some(&expected));
                            if denied {
                                Err(io::Error::other("denied"))
                            } else {
                                Ok(())
                            }
                        }
                    )
                    .is_err()
            );
            assert_eq!(reads, 2);
        }
        assert_ne!(NATIVE_VALUE, VALUE_NAME);
    }

    #[test]
    fn synthetic_startup_routes_do_not_fall_back_or_touch_windows() {
        for enabled in [false, true] {
            route_preference(
                false,
                enabled,
                |_| panic!("Store called"),
                |value| {
                    assert_eq!(value, enabled);
                    Ok(())
                },
            )
            .unwrap();
            let denied = route_preference(
                true,
                enabled,
                |value| {
                    assert_eq!(value, enabled);
                    Err(io::Error::new(io::ErrorKind::PermissionDenied, "synthetic"))
                },
                |_| panic!("Registry fallback"),
            );
            assert_eq!(denied.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        }
    }

    #[test]
    fn startup_line_quotes_spaces_and_trailing_backslash() {
        let line = command_line(
            Path::new(r"C:\Program Files\DanmakuVoice\danmakuvoice.exe"),
            Path::new("C:\\Data Folder\\"),
        )
        .unwrap();
        assert_eq!(
            String::from_utf16(&line).unwrap(),
            r#""C:\Program Files\DanmakuVoice\danmakuvoice.exe" --data-dir "C:\Data Folder\\""#
        );
    }
}
