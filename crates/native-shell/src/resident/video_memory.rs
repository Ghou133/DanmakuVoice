//! Independent, process-local video memory checkpoints for the resident
//! harness. Sample between loads only. A missing adapter or failed query
//! is not evidence of zero usage.
use serde_json::{Value, json};
use windows::{Win32::Graphics::Dxgi::*, core::Interface};

pub(super) fn read() -> Value {
    match adapters() {
        Ok(rows) if !rows.is_empty() => json!({"adapters": rows}),
        Ok(_) => json!({"error": "no hardware adapters"}),
        Err(error) => json!({"error": format!("{:08X}", error.code().0)}),
    }
}

fn adapters() -> windows::core::Result<Vec<Value>> {
    let mut rows = Vec::new();
    // SAFETY: the factory and its interfaces stay on this thread. DXGI
    // writes to caller-owned stack records. No graphics device is created.
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
        for index in 0.. {
            let adapter = match factory.EnumAdapters1(index) {
                Err(e) if e.code() == DXGI_ERROR_NOT_FOUND => break,
                result => result?,
            };
            let desc = adapter.GetDesc1()?;
            if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
                continue;
            }
            let adapter: IDXGIAdapter3 = adapter.cast()?;
            let mut local = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
            let mut nonlocal = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
            adapter.QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut local)?;
            adapter.QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL, &mut nonlocal)?;
            rows.push(json!({
                "adapter": index,
                "node": 0,
                "luid": [desc.AdapterLuid.HighPart, desc.AdapterLuid.LowPart],
                "local": local.CurrentUsage,
                "nonlocal": nonlocal.CurrentUsage,
            }));
        }
    }
    Ok(rows)
}
