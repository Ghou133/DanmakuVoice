extern crate self as eframe;
pub use egui;
#[allow(dead_code)]
#[path = "../../../../native-shell/src/fonts.rs"]
mod fonts;
use danmaku_native_scene::*;
use egui_glow::{
    Painter,
    glow::{self, HasContext},
};
use std::{
    ffi::{CString, c_void},
    io::BufWriter,
    path::PathBuf,
    sync::Arc,
};
// The ANGLE libraries and their live EGL context outlive every GL call.
// Only an offscreen pbuffer is made current. No window or display capture is used.
fn main() {
    unsafe { run() }
}
#[allow(unsafe_op_in_unsafe_fn)]
unsafe fn run() {
    let dll = PathBuf::from(std::env::var_os("ANGLE_DIR").unwrap());
    let out = PathBuf::from(std::env::args_os().nth(1).unwrap());
    std::fs::create_dir_all(&out).unwrap();
    let gles = libloading::Library::new(dll.join("libGLESv2.dll")).unwrap();
    let egl = libloading::Library::new(dll.join("libEGL.dll")).unwrap();
    type P = *mut c_void;
    let nil = std::ptr::null_mut();
    let proc = *egl
        .get::<unsafe extern "system" fn(*const i8) -> *const c_void>(b"eglGetProcAddress")
        .unwrap();
    macro_rules! egl {
        ($key:literal, ($($ty:ty),*) -> $ret:ty) => {
            *egl.get::<unsafe extern "system" fn($($ty),*) -> $ret>($key.as_bytes()).unwrap()
        }
    }
    let d = egl!("eglGetDisplay",(P)->P)(nil);
    assert!(!d.is_null());
    assert_ne!(
        egl!("eglInitialize",(P,*mut i32,*mut i32)->u32)(d, nil.cast(), nil.cast()),
        0
    );
    // EGL_PBUFFER_BIT, EGL_OPENGL_ES3_BIT and an RGBA8 color buffer.
    let mut cfg = nil;
    let mut count = 0;
    assert_ne!(
        egl!("eglChooseConfig",(P,*const i32,*mut P,i32,*mut i32)->u32)(
            d,
            [
                0x3033, 1, 0x3040, 0x40, 0x3024, 8, 0x3023, 8, 0x3022, 8, 0x3021, 8, 0x3038
            ]
            .as_ptr(),
            &mut cfg,
            1,
            &mut count
        ),
        0
    );
    assert_eq!(count, 1);
    // EGL_WIDTH, EGL_HEIGHT. Both are physical framebuffer dimensions.
    let surface = egl!("eglCreatePbufferSurface",(P,P,*const i32)->P)(
        d,
        cfg,
        [0x3057, 2080, 0x3056, 1480, 0x3038].as_ptr(),
    );
    assert!(!surface.is_null());
    let context =
        egl!("eglCreateContext",(P,P,P,*const i32)->P)(d, cfg, nil, [0x3098, 3, 0x3038].as_ptr());
    assert!(!context.is_null());
    assert_ne!(
        egl!("eglMakeCurrent",(P,P,P,P)->u32)(d, surface, surface, context),
        0
    );

    let gl = Arc::new(glow::Context::from_loader_function(|s| {
        let s = CString::new(s).unwrap();
        let v = proc(s.as_ptr());
        if v.is_null() {
            gles.get::<*const c_void>(s.as_bytes_with_nul())
                .map_or(v, |p| *p)
        } else {
            v
        }
    }));
    println!("{}", gl.get_parameter_string(glow::RENDERER));
    let mut painter = Painter::new(gl.clone(), "", None, false).unwrap();
    let ctx = egui::Context::default();
    fonts::install(&ctx, true).unwrap();
    let r = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1040., 740.));
    for (state, ms) in [
        ("caption", 100),
        ("caption", 320),
        ("caption", 550),
        ("caption", 2400),
        ("reduced", 100),
        ("reduced", 2400),
        ("bird", 10000),
        ("bird", 10325),
        ("transition", 100),
        ("transition", 300),
        ("transition", 475),
        ("transition", 800),
    ] {
        let mut input = egui::RawInput {
            screen_rect: Some(r),
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(2.);
        let sec = ms as f32 / 1000.;
        let mut frame = ctx.run_ui(input, |ui| {
            let scene = Scene {
                night: state != "bird",
                speaking: state == "caption" || state == "reduced",
                reduced_motion: state == "reduced",
                elapsed_secs: sec as f64,
                ..Default::default()
            };
            let p = ui.painter();
            let l = if state == "transition" {
                paint_theme_transition(
                    p,
                    r,
                    scene,
                    Scene {
                        night: false,
                        ..scene
                    },
                    Layout::new(r, false).orb.center(),
                    sec,
                )
            } else {
                paint(p, r, scene)
            };
            if matches!(state, "caption" | "reduced") {
                let g = layout_caption(
                    p,
                    "湖面映着一轮月亮。",
                    1040.,
                    l.caption_width,
                    egui::FontFamily::Name(fonts::BOLD.into()),
                );
                paint_caption(p, &l, scene, &g, Some(0.55), Some(sec));
            }
        });
        let ppp = frame.pixels_per_point;
        assert_eq!(ppp, 2.);
        let mesh = ctx.tessellate(frame.shapes, ppp);
        painter.clear([2080, 1480], [0.; 4]);
        painter.paint_and_update_textures([2080, 1480], ppp, &mesh, &mut frame.textures_delta);
        let mut pixels = vec![0; 2080 * 1480 * 4];
        gl.read_pixels(
            0,
            0,
            2080,
            1480,
            glow::RGBA,
            glow::UNSIGNED_BYTE,
            glow::PixelPackData::Slice(Some(&mut pixels)),
        );
        let top_down: Vec<u8> = pixels
            .as_chunks::<{ 2080 * 4 }>()
            .0
            .iter()
            .rev()
            .flatten()
            .copied()
            .collect();
        let mut enc = png::Encoder::new(
            BufWriter::new(std::fs::File::create(out.join(format!("{state}-{ms}.png"))).unwrap()),
            2080,
            1480,
        );
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header()
            .unwrap()
            .write_image_data(&top_down)
            .unwrap();
    }
    painter.destroy();
    drop(painter);
    drop(gl);
    egl!("eglMakeCurrent",(P,P,P,P)->u32)(d, nil, nil, nil);
    egl!("eglDestroySurface",(P,P)->u32)(d, surface);
    egl!("eglDestroyContext",(P,P)->u32)(d, context);
    egl!("eglTerminate",(P)->u32)(d);
}
