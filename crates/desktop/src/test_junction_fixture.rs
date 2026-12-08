// Test-only NTFS fixture. No account directories, elevated token or Developer Mode.
// Use fixed PowerShell code; the two private tempfile paths are data, not commands.
#[cfg(windows)]
fn create_test_junction(link: &std::path::Path, target: &std::path::Path) {
    use std::os::windows::{fs::MetadataExt, process::CommandExt};
    use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

    let result = std::process::Command::new("powershell.exe")
        .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command"])
        .arg(concat!(
            "$ErrorActionPreference='Stop'; ",
            "$j=New-Item -ItemType Junction -Path $env:DV_TEST_LINK -Target $env:DV_TEST_TARGET; ",
            "if ($j.LinkType -ne 'Junction') { throw 'Expected an NTFS junction' }"
        ))
        .env("DV_TEST_LINK", link)
        .env("DV_TEST_TARGET", target)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .expect("start isolated Windows junction fixture");
    assert!(
        result.status.success(),
        "could not create isolated NTFS junction"
    );
    let metadata = std::fs::symlink_metadata(link).unwrap();
    assert_ne!(metadata.file_attributes() & 0x400, 0);
    assert_eq!(
        std::fs::canonicalize(link).unwrap(),
        std::fs::canonicalize(target).unwrap()
    );
}
