//! Borrow DirectWrite's local file view for the process lifetime. epaint
//! clones owned FontData when constructing its blob, including an entire
//! multi-face collection for a single face. Borrowed data keeps one view.
use eframe::egui::FontData;
use std::{ffi::c_void, path::Path, ptr, sync::OnceLock};
use windows::{
    Win32::Graphics::DirectWrite::{
        DWRITE_FACTORY_TYPE_SHARED, DWriteCreateFactory, IDWriteFactory, IDWriteFontFileStream,
    },
    core::HSTRING,
};

struct Fragment {
    file: IDWriteFontFileStream,
    data: *const u8,
    len: usize,
    cookie: *mut c_void,
}

// SAFETY: the DirectWrite file stream is Send + Sync. Its read-only fragment
// remains valid across threads until ReleaseFileFragment. The cookie only
// ever goes back to the originating stream on exclusive drop.
unsafe impl Send for Fragment {}
unsafe impl Sync for Fragment {}

impl Drop for Fragment {
    fn drop(&mut self) {
        unsafe { self.file.ReleaseFileFragment(self.cookie) }
    }
}

impl Fragment {
    fn open(path: &Path) -> Option<Self> {
        let path = HSTRING::from(path.as_os_str());
        // SAFETY: the key is borrowed only while the file reference is alive.
        // No file or glyph index is taken from text received in a room.
        unsafe {
            let factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
            let reference = factory.CreateFontFileReference(&path, None).ok()?;
            let mut key = ptr::null_mut();
            let mut size = 0;
            reference.GetReferenceKey(&mut key, &mut size).ok()?;
            let file = reference
                .GetLoader()
                .ok()?
                .CreateStreamFromKey(key, size)
                .ok()?;
            let len = file.GetFileSize().ok()?;
            if !(1..=128 * 1024 * 1024).contains(&len) {
                return None;
            }
            let mut bytes = ptr::null_mut();
            let mut cookie = ptr::null_mut();
            file.ReadFileFragment(&mut bytes, 0, len, &mut cookie)
                .ok()?;
            let view = Self {
                file,
                data: bytes.cast(),
                len: len as usize,
                cookie,
            };
            (!view.data.is_null()).then_some(view)
        }
    }

    fn bytes(&self) -> &[u8] {
        // SAFETY: successful ReadFileFragment covered this exact range.
        // Borrowing the view keeps both stream and fragment alive.
        unsafe { std::slice::from_raw_parts(self.data, self.len) }
    }
}

pub(super) fn font(dir: &Path, name: &str) -> Option<FontData> {
    // Limit retained streams to the two body faces and three optional CJK
    // fallbacks. Only open a fallback after a real missing glyph.
    static FACES: [OnceLock<Option<Fragment>>; 5] = [const { OnceLock::new() }; 5];
    let index = [
        "msyh.ttc",
        "segoeui.ttf",
        "simsun.ttc",
        "simsunb.ttf",
        "SimsunExtG.ttf",
    ]
    .iter()
    .position(|&f| f == name)?;
    let path = dir.join(name);
    if let Some(mapped) = FACES[index].get_or_init(|| Fragment::open(&path)) {
        return Some(FontData::from_static(mapped.bytes()));
    }
    // Preserve the existing system face even where the local file loader is unavailable.
    std::fs::read(path).ok().map(FontData::from_owned)
}

#[test]
fn directwrite_and_owned_bytes_are_identical_and_views_reused() {
    use std::borrow::Cow;
    let dir = std::path::PathBuf::from(std::env::var_os("WINDIR").unwrap()).join("Fonts");
    for name in [
        "segoeui.ttf",
        "msyh.ttc",
        "simsun.ttc",
        "simsunb.ttf",
        "SimsunExtG.ttf",
    ] {
        let Ok(file) = std::fs::read(dir.join(name)) else {
            continue;
        };
        let a = font(&dir, name).unwrap();
        assert!(matches!(a.font, Cow::Borrowed(_)), "{name}");
        assert_eq!(a.font.len(), file.len());
        assert!(a.font.as_ref() == file.as_slice(), "{name}");
        assert!(std::ptr::eq(
            a.font.as_ptr(),
            font(&dir, name).unwrap().font.as_ptr()
        ));
    }
    assert!(font(&dir, "unknown.ttf").is_none());
}
