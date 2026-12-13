//! WGL persists draw/read targets across context switches. Binding a program,
//! a VAO and a viewport (as egui_glow does) does not select the window to draw
//! into. Establish the lake's destination explicitly on every visible pass.
use eframe::glow::{self, HasContext};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::Arc;
use windows_sys::Win32::Graphics::{
    Gdi::WindowFromDC,
    OpenGL::{wglGetCurrentContext, wglGetCurrentDC},
};

#[derive(Default)]
pub(crate) struct LakeSurface(Option<Root>);

struct Root {
    window: isize,
    context: isize,
    gl: Arc<glow::Context>,
    buffer: u32,
    clear: Option<ClearTarget>,
}

impl Root {
    fn current(&self) -> bool {
        // A deferred OBS viewport can use the same HGLRC with a different DC.
        // SAFETY: query this thread only. No context or HWND is acquired.
        unsafe {
            if wglGetCurrentContext() as isize != self.context {
                return false;
            }
            let dc = wglGetCurrentDC();
            !dc.is_null() && WindowFromDC(dc) as isize == self.window
        }
    }
}

impl LakeSurface {
    pub(crate) fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let (Ok(handle), Some(gl)) = (cc.window_handle(), cc.gl.as_ref()) else {
            return Self::default();
        };
        let RawWindowHandle::Win32(window) = handle.as_raw() else {
            return Self::default();
        };
        // SAFETY: called on eframe's UI thread with its initial context.
        let context = unsafe { wglGetCurrentContext() } as isize;
        // Only desktop GL 3+ provides all the framebuffer and draw-buffer
        // operations below. Leave other backends on their own clear path.
        if context == 0 || gl.version().is_embedded || gl.version().major < 3 {
            return Self::default();
        }
        let mut root = Root {
            window: window.hwnd.get(),
            context,
            gl: gl.clone(),
            buffer: glow::BACK,
            clear: None,
        };
        if !root.current() {
            return Self::default();
        }
        // SAFETY: query the actual window, not a previously bound FBO
        // (offscreen attachments would always report single buffering).
        unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            if !gl.get_parameter_bool(glow::DOUBLEBUFFER) {
                root.buffer = glow::FRONT;
            }
            root.clear = ClearTarget::new(gl);
        }
        Self(Some(root))
    }

    pub(crate) fn before_clear(&self) {
        if let Some(root) = &self.0
            && let Some(clear) = &root.clear
            && root.current()
        {
            // SAFETY: eframe 0.36 clears before App::ui in single-window
            // mode. Keep the last complete lake intact until its replacement.
            // Do not disable color writes across the driver's context switch.
            unsafe {
                root.gl
                    .bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(clear.fbo));
            }
        }
    }

    pub(crate) fn begin_frame(&self) {
        let Some(root) = &self.0 else { return };
        if !root.current() {
            return;
        }
        // SAFETY: this DC belongs to the root. In particular, don't restore
        // an arbitrary inherited FBO from a previous glass or viewport pass.
        // The lake and the glass source must address the same back buffer.
        unsafe {
            let gl = &root.gl;
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            gl.draw_buffer(root.buffer);
            gl.read_buffer(root.buffer);
            gl.color_mask(true, true, true, true);
            gl.disable(glow::RASTERIZER_DISCARD);
            gl.disable(glow::STENCIL_TEST);
        }
    }

    pub(crate) fn release(&mut self) {
        if let Some(root) = self.0.take()
            && let Some(clear) = root.clear
            // SAFETY: the framebuffer belongs to this context, not this DC.
            && unsafe { wglGetCurrentContext() } as isize == root.context
        {
            unsafe {
                root.gl.delete_framebuffer(clear.fbo);
                root.gl.delete_renderbuffer(clear.color);
            }
        }
    }
}

// Glow's early clear can appear as a black flash during a page change. A
// 1x1 attachment absorbs only that clear. All UI is drawn at full resolution
// directly into the normal window, without reading pixels or copying frames.
struct ClearTarget {
    fbo: glow::Framebuffer,
    color: glow::Renderbuffer,
}

impl ClearTarget {
    unsafe fn new(gl: &glow::Context) -> Option<Self> {
        // SAFETY: caller has verified the WGL context. Leave no bindings
        // behind if the driver cannot allocate a complete color target.
        unsafe {
            let fbo = gl.create_framebuffer().ok()?;
            let Ok(color) = gl.create_renderbuffer() else {
                gl.delete_framebuffer(fbo);
                return None;
            };
            gl.bind_renderbuffer(glow::RENDERBUFFER, Some(color));
            gl.renderbuffer_storage(glow::RENDERBUFFER, glow::RGBA8, 1, 1);
            gl.bind_renderbuffer(glow::RENDERBUFFER, None);
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, Some(fbo));
            gl.framebuffer_renderbuffer(
                glow::DRAW_FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::RENDERBUFFER,
                Some(color),
            );
            let ready =
                gl.check_framebuffer_status(glow::DRAW_FRAMEBUFFER) == glow::FRAMEBUFFER_COMPLETE;
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, None);
            if ready {
                Some(Self { fbo, color })
            } else {
                gl.delete_framebuffer(fbo);
                gl.delete_renderbuffer(color);
                None
            }
        }
    }
}
