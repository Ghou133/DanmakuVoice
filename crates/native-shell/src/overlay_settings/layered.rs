//! Publish the GL back buffer before swap. Some Windows drivers present
//! an empty white redirection bitmap to WGC for a transparent GL window.
//! A bottom-up 32-bit DIB has the same row order and premultiplied BGRA as
//! the back buffer. Keep it for the lifetime of this HWND and canvas size.
use super::{
    NativeOverlaySource,
    dirty::{Ink, Region},
};
use eframe::{
    egui, egui_glow,
    glow::{self, HasContext},
};
use std::{
    cell::RefCell,
    ptr::{null, null_mut},
    sync::Arc,
};
use windows_sys::Win32::{
    Foundation::*, Graphics::Gdi::*, System::Threading::GetCurrentThreadId,
    UI::WindowsAndMessaging::*,
};

thread_local! {
    static FRAME: RefCell<Option<Frame>> = const { RefCell::new(None) };
}

pub(super) fn release(hwnd: HWND) {
    let _ = FRAME.try_with(|slot| {
        if let Ok(mut slot) = slot.try_borrow_mut()
            && slot.as_ref().is_some_and(|f| f.hwnd == hwnd)
        {
            *slot = None;
        }
    });
}

/// WGC sees UpdateLayeredWindowIndirect, not the subsequent WGL swap.
/// Once the compositor clock is driving the artwork, waiting for another
/// vblank on this back buffer can busy-wait the entire shared UI thread.
/// WGL_EXT_swap_control applies to the window of the *current* DC.
/// Never change the main viewport or assume an EGL surface supports WGL.
#[derive(Default)]
struct SwapTiming {
    clocked: bool,
    original: Option<i32>,
}

impl SwapTiming {
    fn update(&mut self, hwnd: HWND, clocked: bool) {
        use windows_sys::Win32::Graphics::OpenGL::{wglGetCurrentDC, wglGetProcAddress};
        if self.clocked == clocked {
            return;
        }
        self.clocked = clocked;
        // SAFETY: this runs in the GL paint callback on the verified UI
        // thread. Reject other contexts, unavailable extensions, and driver
        // sentinel values. No context-specific function pointer is cached.
        unsafe {
            let dc = wglGetCurrentDC();
            if dc.is_null() || WindowFromDC(dc) != hwnd {
                return;
            }
            let Some(set) = wglGetProcAddress(c"wglSwapIntervalEXT".as_ptr().cast())
                .filter(|f| (4096..usize::MAX).contains(&(*f as usize)))
            else {
                return;
            };
            let set: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(set);
            if clocked {
                let Some(get) = wglGetProcAddress(c"wglGetSwapIntervalEXT".as_ptr().cast())
                    .filter(|f| (4096..usize::MAX).contains(&(*f as usize)))
                else {
                    return;
                };
                let get: unsafe extern "system" fn() -> i32 = std::mem::transmute(get);
                let previous = get();
                if previous > 0 && set(0) != 0 {
                    self.original = Some(previous);
                }
            } else if let Some(previous) = self.original.take() {
                set(previous);
            }
        }
    }
}

struct Frame {
    timing: SwapTiming,
    hwnd: HWND,
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    len: usize,
    size: SIZE,
    ink: Option<Ink>,
}

impl Drop for Frame {
    fn drop(&mut self) {
        // SAFETY: created on the UI thread for this frame only. Do not drop a
        // bitmap while selected; first restore the original GDI object.
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

impl Frame {
    fn new(hwnd: HWND, w: i32, h: i32) -> Option<Self> {
        let len = (w as usize).checked_mul(h as usize)?.checked_mul(4)?;
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: h,
                biBitCount: 32,
                biPlanes: 1,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: GDI owns the pixels until DeleteObject. The checked size
        // is exact for 32bpp (no additional row padding). No other thread
        // has this memory DC or pointer.
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return None;
            }
            let mut pixels = null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut pixels, null_mut(), 0);
            if bitmap.is_null() || pixels.is_null() {
                if !bitmap.is_null() {
                    DeleteObject(bitmap);
                }
                DeleteDC(dc);
                return None;
            }
            let old = SelectObject(dc, bitmap);
            if old.is_null() || old as isize == -1 {
                DeleteObject(bitmap);
                DeleteDC(dc);
                return None;
            }
            let bits = pixels.cast::<u8>();
            bits.write_bytes(0, len);
            Some(Self {
                timing: SwapTiming::default(),
                hwnd,
                dc,
                bitmap,
                old,
                bits,
                len,
                size: SIZE { cx: w, cy: h },
                ink: None,
            })
        }
    }

    fn publish(&mut self, gl: &glow::Context, ink: &Option<Ink>) -> bool {
        let (w, h) = (self.size.cx, self.size.cy);
        let Some(region) = Region::between(self.ink.as_ref(), ink.as_ref(), w, h) else {
            self.ink = ink.clone();
            return true;
        };
        let dirty = RECT {
            left: region.left,
            top: region.top,
            right: region.right,
            bottom: region.bottom,
        };
        let offset = region.offset(w, h);
        // The pitch stays the width of the entire bitmap. For a non-empty
        // clipped rectangle, the last GL row must end inside that bitmap.
        let end = offset
            + (((region.bottom - region.top - 1) * w + region.right - region.left) as usize) * 4;
        if end > self.len {
            return false;
        }
        let src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        // SAFETY: invoked as the final callback for this current GL surface.
        // No scaling or CPU pixel conversion. GL completes a client-memory
        // read before the DIB is used as a source for the layered window.
        // All generated regions are clipped to this same <=8192² bitmap.
        unsafe {
            // Do not let a preceding callback redirect a client pointer into
            // a pack buffer or change the stride/offset of the DIB write.
            gl.bind_buffer(glow::PIXEL_PACK_BUFFER, None);
            gl.pixel_store_i32(glow::PACK_ROW_LENGTH, w);
            gl.pixel_store_i32(glow::PACK_SKIP_PIXELS, 0);
            gl.pixel_store_i32(glow::PACK_SKIP_ROWS, 0);
            gl.pixel_store_i32(glow::PACK_ALIGNMENT, 4);
            gl.read_pixels(
                region.left,
                h - region.bottom,
                region.right - region.left,
                region.bottom - region.top,
                glow::BGRA,
                glow::UNSIGNED_BYTE,
                glow::PixelPackData::Slice(Some(std::slice::from_raw_parts_mut(
                    self.bits.add(offset),
                    end - offset,
                ))),
            );
            gl.pixel_store_i32(glow::PACK_ROW_LENGTH, 0);
            if gl.get_error() != glow::NO_ERROR {
                return false;
            }
            let update = UPDATELAYEREDWINDOWINFO {
                cbSize: std::mem::size_of::<UPDATELAYEREDWINDOWINFO>() as u32,
                psize: &self.size,
                hdcSrc: self.dc,
                pptSrc: &src,
                pblend: &blend,
                dwFlags: ULW_ALPHA,
                prcDirty: if self.ink.is_none() { null() } else { &dirty },
                ..Default::default()
            };
            if UpdateLayeredWindowIndirect(self.hwnd, &update) == 0 {
                return false;
            }
            self.ink = ink.clone();
            true
        }
    }
}

fn submit(
    hwnd: HWND,
    gl: &glow::Context,
    size: [u32; 2],
    ink: &Option<Ink>,
    source: &NativeOverlaySource,
    clocked: bool,
) -> bool {
    let [w, h] = size;
    // SAFETY: verify this is still the producing UI thread before using the
    // HWND. A viewport can be retired while its last frame is in flight.
    if w == 0
        || h == 0
        || w.max(h) > 8192
        || unsafe { GetWindowThreadProcessId(hwnd, null_mut()) != GetCurrentThreadId() }
    {
        return false;
    }
    let (w, h) = (w as i32, h as i32);
    let frame = FRAME.with(|s| s.take()).filter(|f| f.hwnd == hwnd);
    let (mut frame, first) = match frame {
        Some(frame) if frame.size.cx == w && frame.size.cy == h => (frame, false),
        prior => {
            // A resized DIB is new, but the WGL swap interval still belongs
            // to the same HWND. Keep the original value across resizes.
            let timing = prior
                .map(|mut f| std::mem::take(&mut f.timing))
                .unwrap_or_default();
            let Some(mut frame) = Frame::new(hwnd, w, h) else {
                return false;
            };
            frame.timing = timing;
            (frame, true)
        }
    };
    frame.timing.update(hwnd, clocked);
    if !frame.publish(gl, ink) {
        return false;
    }
    if first {
        // SAFETY: query only this verified HWND. Announce it to the waiting
        // placement operation only once it has real pixels of its own.
        let mut buf = [0u16; 256];
        unsafe {
            let n = GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
            if n > 0
                && IsWindowVisible(hwnd) != 0
                && IsIconic(hwnd) == 0
                && let Ok(class) = String::from_utf16(&buf[..n as usize])
            {
                source.window_ready(&class);
            } else {
                return false;
            }
        }
    }
    FRAME.with(|s| s.replace(Some(frame)));
    true
}

pub(super) fn finish(ui: &egui::Ui, hwnd: isize, source: NativeOverlaySource, clocked: bool) {
    let ctx = ui.ctx().clone();
    let ink = Ink::record(ui);
    ui.painter().add(egui::PaintCallback {
        rect: ctx.content_rect(),
        callback: Arc::new(egui_glow::CallbackFn::new(move |info, p| {
            if source.is_open()
                && !submit(
                    hwnd as HWND,
                    p.gl(),
                    info.screen_size_px,
                    &ink,
                    &source,
                    clocked,
                )
            {
                ctx.data_mut(|d| d.insert_temp(egui::Id::new("native-output-error"), true));
                source.set_open(false);
                ctx.request_repaint_of(egui::ViewportId::ROOT);
            }
        })),
    });
}
