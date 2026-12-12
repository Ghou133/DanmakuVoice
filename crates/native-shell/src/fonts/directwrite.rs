//! One decoder for the Windows build script and the byte parity test.
pub(super) fn unpack(bytes: &'static [u8]) -> Result<Vec<u8>, String> {
    use std::ptr;
    use windows::Win32::Graphics::DirectWrite::{
        DWRITE_CONTAINER_TYPE_WOFF2, DWRITE_FACTORY_TYPE_SHARED, DWriteCreateFactory,
        IDWriteFactory5,
    };
    let count = u32::try_from(bytes.len()).map_err(|_| "invalid font resource")?;
    // SAFETY: read-only static input, immutable for the entire stream lifetime.
    let stream = unsafe {
        let f: IDWriteFactory5 =
            DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).map_err(|e| e.to_string())?;
        f.UnpackFontFile(DWRITE_CONTAINER_TYPE_WOFF2, bytes.as_ptr().cast(), count)
            .map_err(|e| e.to_string())?
    };
    // SAFETY: a single fragment from the validated DirectWrite stream is copied
    // before releasing it. No borrowed pointer survives or escapes the call.
    unsafe {
        let size = stream.GetFileSize().map_err(|e| e.to_string())?;
        if !(1..=64 * 1024 * 1024).contains(&size) {
            return Err("invalid font extent".into());
        }
        let mut data = ptr::null_mut();
        let mut cookie = ptr::null_mut();
        stream
            .ReadFileFragment(&mut data, 0, size, &mut cookie)
            .map_err(|e| e.to_string())?;
        let result = if data.is_null() {
            Err("empty font fragment".into())
        } else {
            Ok(std::slice::from_raw_parts(data.cast::<u8>(), size as usize).to_vec())
        };
        stream.ReleaseFileFragment(cookie);
        result
    }
}
