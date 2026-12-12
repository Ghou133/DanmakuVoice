//! Rounded backdrop samples only pixels already drawn to the app's active GL
//! framebuffer. There is no desktop/screen capture or GPU-to-CPU readback.
use crate::rgb;
use egui::{Color32, PaintCallback, Painter, Rect, Stroke, StrokeKind, pos2};
use egui_glow::{
    CallbackFn,
    glow::{self, HasContext},
};
use std::sync::{Arc, Mutex};
#[derive(Clone, Copy, Debug)]
pub enum Panel {
    Settings,
    ConnectedObs,
    Viewer,
    Voice,
}
pub fn panel_rect(window: Rect, panel: Panel) -> Rect {
    let w = window.width();
    let h = window.height();
    let left = window.left();
    let top = window.top();
    let (width, y0, y1, right) = match panel {
        Panel::Settings => (380., 48., h - 12., 12.),
        Panel::ConnectedObs => (908., 48., h - 12., 12.),
        Panel::Viewer => (350., 48., h - 12., 12.),
        Panel::Voice => (
            340.,
            (h - 385.).max(48.),
            h - 72.,
            (96. * w / 1040.).min(96.),
        ),
    };
    Rect::from_min_max(
        pos2(left + (w - right - width).max(12.), top + y0),
        pos2(window.right() - right, top + y1.max(y0)),
    )
}
const VERTEX: &str =
    "void main(){vec2 q=vec2((gl_VertexID<<1)&2,gl_VertexID&2);gl_Position=vec4(q*2.-1.,0.,1.);}";
const FRAGMENT: &str = r#"
out vec4 out_color;
uniform sampler2D previous;
uniform vec4 source_px;  // absolute bottom-left, sampled size
uniform vec4 panel_px;   // absolute bottom-left, size
uniform vec4 radius_sigma_weight; // radius, blur sigma, blur weight, brightness
uniform vec4 shadow_rgba;
// Normal CDF, using the logistic approximation to erf. The CSS negative
// spread exceeds the corner radius, so the shadow caster is a plain box.
vec2 normal_cdf(vec2 x){
  return 1./(1.+exp(clamp(-1.5976*x-.07056*x*x*x,vec2(-80.),vec2(80.))));
}
void main(){
  vec2 xy=gl_FragCoord.xy;
  float r=min(radius_sigma_weight.x, min(panel_px.z,panel_px.w)*.5);
  vec2 p=abs(xy-panel_px.xy-panel_px.zw*.5) - (panel_px.zw*.5-r);
  float dist=length(max(p,vec2(0.))) + min(max(p.x,p.y),0.) - r;
  float coverage=1.-smoothstep(-.5,.5,dist);
  vec4 shadow=vec4(0.);
  if (coverage < 1. && shadow_rgba.a > 0.) {
    float dpi=radius_sigma_weight.x/22.;
    vec2 lo=panel_px.xy+vec2(30.,0.)*dpi;
    vec2 hi=panel_px.xy+panel_px.zw-vec2(30.,60.)*dpi;
    vec2 integral=normal_cdf((xy-lo)/(40.*dpi))-normal_cdf((xy-hi)/(40.*dpi));
    float a=shadow_rgba.a*integral.x*integral.y*(1.-coverage);
    shadow=vec4(shadow_rgba.rgb*a,a);
  }
  if (coverage==0.) {out_color=shadow;return;}
  const float weights[5]=float[5](1.,4.,6.,4.,1.);
  vec3 c=vec3(0.);
  float sigma=radius_sigma_weight.y;
  // 25 taps from a prefiltered mip level, independent of DPI or blur radius.
  for(int y=-2;y<=2;y++) for(int x=-2;x<=2;x++){
    vec2 uv=(xy+vec2(x,y)*sigma-source_px.xy)/source_px.zw;
    c+=weights[x+2]*weights[y+2]*textureLod(previous,uv,clamp(log2(sigma*.5),0.,5.)).rgb;
  }
  float a=coverage*radius_sigma_weight.z;
  out_color=shadow+vec4(a*min(c*radius_sigma_weight.w/256.,vec3(1.)),a);
}"#;
fn copy_allowed(w: i32, h: i32, max_tex: i32) -> bool {
    w > 0 && h > 0 && w.max(h) <= max_tex.min(8192) && i64::from(w) * i64::from(h) <= 8_388_608
}
struct Resources {
    max_texture: i32,
    last_blurred: bool,
    prog: glow::Program,
    vao: glow::VertexArray,
    tex: glow::Texture,
    size: [i32; 2],
    source: Option<glow::UniformLocation>,
    panel: Option<glow::UniformLocation>,
    radius: Option<glow::UniformLocation>,
    sampler: Option<glow::UniformLocation>,
    shadow: Option<glow::UniformLocation>,
}
impl Resources {
    unsafe fn destroy(self, gl: &glow::Context) {
        unsafe {
            gl.delete_texture(self.tex);
            gl.delete_vertex_array(self.vao);
            gl.delete_program(self.prog);
        }
    }
    unsafe fn new(gl: &glow::Context) -> Result<Self, String> {
        unsafe {
            let version = if gl.version().is_embedded {
                "#version 300 es\nprecision highp float;\n"
            } else {
                "#version 150\n"
            };
            let shader = |ty, body: &str| -> Result<glow::Shader, String> {
                let s = gl.create_shader(ty)?;
                gl.shader_source(s, &format!("{version}{body}"));
                gl.compile_shader(s);
                if !gl.get_shader_compile_status(s) {
                    let msg = gl.get_shader_info_log(s);
                    gl.delete_shader(s);
                    Err(msg)
                } else {
                    Ok(s)
                }
            };
            let vs = shader(glow::VERTEX_SHADER, VERTEX)?;
            let fs = match shader(glow::FRAGMENT_SHADER, FRAGMENT) {
                Ok(s) => s,
                Err(e) => {
                    gl.delete_shader(vs);
                    return Err(e);
                }
            };
            let prog = match gl.create_program() {
                Ok(p) => p,
                Err(e) => {
                    gl.delete_shader(vs);
                    gl.delete_shader(fs);
                    return Err(e);
                }
            };
            gl.attach_shader(prog, vs);
            gl.attach_shader(prog, fs);
            gl.link_program(prog);
            gl.detach_shader(prog, vs);
            gl.detach_shader(prog, fs);
            gl.delete_shader(vs);
            gl.delete_shader(fs);
            if !gl.get_program_link_status(prog) {
                let e = gl.get_program_info_log(prog);
                gl.delete_program(prog);
                return Err(e);
            }
            let vao = match gl.create_vertex_array() {
                Ok(v) => v,
                Err(e) => {
                    gl.delete_program(prog);
                    return Err(e);
                }
            };
            let tex = match gl.create_texture() {
                Ok(v) => v,
                Err(e) => {
                    gl.delete_vertex_array(vao);
                    gl.delete_program(prog);
                    return Err(e);
                }
            };
            Ok(Self {
                prog,
                vao,
                tex,
                size: [0, 0],
                max_texture: gl.get_parameter_i32(glow::MAX_TEXTURE_SIZE),
                last_blurred: false,
                source: gl.get_uniform_location(prog, "source_px"),
                panel: gl.get_uniform_location(prog, "panel_px"),
                radius: gl.get_uniform_location(prog, "radius_sigma_weight"),
                sampler: gl.get_uniform_location(prog, "previous"),
                shadow: gl.get_uniform_location(prog, "shadow_rgba"),
            })
        }
    }
}
#[derive(Default)]
enum State {
    #[default]
    Empty,
    Ready(Resources),
    Unavailable,
}
/// Own one per native GL context. Call release from App::on_exit while the context is current.
/// On unsupported drivers continue to render the tint/rim and report blur_available=false.
#[derive(Clone, Default)]
pub struct GlassBackdrop(Arc<Mutex<State>>);
impl GlassBackdrop {
    pub fn blur_available(&self) -> Option<bool> {
        self.0.lock().ok().and_then(|r| match &*r {
            State::Empty => None,
            State::Ready(cache) => Some(cache.last_blurred),
            State::Unavailable => Some(false),
        })
    }
    pub fn release(&self, gl: &glow::Context) {
        if let Ok(mut data) = self.0.lock()
            && let State::Ready(cache) = std::mem::take(&mut *data)
        {
            unsafe {
                cache.destroy(gl);
            }
        }
    }
    /// Paint the scrim downwards from the client titlebar, then the sheet.
    /// Draw widgets after this on the same or a higher layer. Use another hit
    /// target for modality; the painter never intercepts window control input.
    pub fn paint(&self, painter: &Painter, window: Rect, panel: Rect, night: bool) {
        if !window.is_positive() || !panel.is_positive() {
            return;
        }
        let panel = window.intersect(panel);
        if !panel.is_positive() {
            return;
        }
        let p = painter.with_clip_rect(window);
        p.rect_filled(
            Rect::from_min_max(
                pos2(window.left(), (window.top() + 40.).min(window.bottom())),
                window.max,
            ),
            0,
            rgb(
                if night { 0x04040a } else { 0x28285a },
                if night { 0.35 } else { 0.14 },
            ),
        );
        self.paint_sheet(&p, panel, night);
    }
    /// Sheet only (e.g. a non-modal voice popover, no scrim).
    pub fn paint_sheet(&self, p: &Painter, panel: Rect, night: bool) {
        self.paint_rounded_sheet(p, panel, night, 22);
    }
    pub fn paint_rounded_sheet(&self, p: &Painter, panel: Rect, night: bool, radius: u8) {
        self.paint_material(p, panel, night, radius, false);
    }

    pub fn paint_settings_sheet(&self, p: &Painter, panel: Rect, night: bool) {
        self.paint_material(p, panel, night, 22, true);
    }

    fn paint_material(&self, p: &Painter, panel: Rect, night: bool, radius: u8, settings: bool) {
        if !panel.is_positive() {
            return;
        }
        // The tint is composited after the callback. After that tint, the
        // blurred background should contribute opacity * (1 - tint_alpha).
        let opacity = p.opacity();
        let tint_alpha = if night { 0.82 } else { 0.86 };
        let blur_weight = opacity * (1. - tint_alpha) / (1. - opacity * tint_alpha);
        let state = self.0.clone();
        p.add(PaintCallback {
            rect: if settings { panel.expand(120.) } else { panel },
            callback: Arc::new(CallbackFn::new(move |info, paint| {
                let Ok(mut guard) = state.lock() else { return };
                let gl = paint.gl().as_ref();
                // These GL names live in the callback's current renderer context.
                // egui_glow restores its program/viewport/VAO/blend state afterwards.
                unsafe {
                    if matches!(*guard, State::Empty) {
                        *guard = if gl.get_parameter_i32(glow::SAMPLES) > 1 {
                            State::Unavailable
                        } else {
                            match Resources::new(gl) {
                                Ok(x) => State::Ready(x),
                                Err(e) => {
                                    eprintln!("Native glass blur disabled: {e}");
                                    State::Unavailable
                                }
                            }
                        }
                    }
                    let State::Ready(cache) = &mut *guard else {
                        return;
                    };
                    cache.last_blurred = false;
                    let scale = info.pixels_per_point;
                    let sw = info.screen_size_px[0] as i32;
                    let sh = info.screen_size_px[1] as i32;
                    let sigma = (24. * info.pixels_per_point).clamp(2., 96.);
                    let pad = (2.5 * sigma).ceil() as i32;
                    // The callback viewport can be clipped at the window edge.
                    // Keep the filter and border anchored to the original CSS box.
                    let left = (panel.left() * scale).round() as i32;
                    let bottom = sh - (panel.bottom() * scale).round() as i32;
                    let right = (panel.right() * scale).round() as i32;
                    let top = sh - (panel.top() * scale).round() as i32;
                    let x = (left - pad).max(0);
                    let y = (bottom - pad).max(0);
                    let w = (right + pad).min(sw) - x;
                    let h = (top + pad).min(sh) - y;
                    if !copy_allowed(w, h, cache.max_texture) {
                        return;
                    }
                    gl.active_texture(glow::TEXTURE0);
                    gl.bind_texture(glow::TEXTURE_2D, Some(cache.tex));
                    if cache.size != [w, h] {
                        gl.tex_image_2d(
                            glow::TEXTURE_2D,
                            0,
                            glow::RGBA8 as i32,
                            w,
                            h,
                            0,
                            glow::RGBA,
                            glow::UNSIGNED_BYTE,
                            glow::PixelUnpackData::Slice(None),
                        );
                        gl.tex_parameter_i32(
                            glow::TEXTURE_2D,
                            glow::TEXTURE_MIN_FILTER,
                            glow::LINEAR_MIPMAP_LINEAR as i32,
                        );
                        gl.tex_parameter_i32(
                            glow::TEXTURE_2D,
                            glow::TEXTURE_MAG_FILTER,
                            glow::LINEAR as i32,
                        );
                        // The fragment shader clamps every tap to LOD 5. Do not
                        // generate the unobservable smaller images after every
                        // framebuffer copy. Keep all 25 trilinear samples.
                        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAX_LEVEL, 5);
                        for param in [glow::TEXTURE_WRAP_S, glow::TEXTURE_WRAP_T] {
                            gl.tex_parameter_i32(
                                glow::TEXTURE_2D,
                                param,
                                glow::CLAMP_TO_EDGE as i32,
                            );
                        }
                        if gl.get_error() != glow::NO_ERROR {
                            cache.size = [0, 0];
                            gl.bind_texture(glow::TEXTURE_2D, None);
                            return;
                        }
                        cache.size = [w, h];
                    }
                    // Only the composited application viewport. No desktop DC, files, or readPixels.
                    gl.copy_tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, 0, x, y, w, h);
                    gl.generate_mipmap(glow::TEXTURE_2D);
                    if gl.get_error() != glow::NO_ERROR {
                        gl.bind_texture(glow::TEXTURE_2D, None);
                        return;
                    }
                    gl.use_program(Some(cache.prog));
                    gl.bind_vertex_array(Some(cache.vao));
                    gl.uniform_1_i32(cache.sampler.as_ref(), 0);
                    gl.uniform_4_f32(
                        cache.source.as_ref(),
                        x as f32,
                        y as f32,
                        w as f32,
                        h as f32,
                    );
                    gl.uniform_4_f32(
                        cache.panel.as_ref(),
                        left as f32,
                        bottom as f32,
                        (right - left) as f32,
                        (top - bottom) as f32,
                    );
                    let (brightness, shadow) = match (settings, night) {
                        (true, true) => (0.7, [0., 0., 0., 0.9]),
                        (true, false) => (1.04, [38. / 255., 24. / 255., 61. / 255., 0.35]),
                        (false, _) => (1., [0.; 4]),
                    };
                    gl.uniform_4_f32(
                        cache.shadow.as_ref(),
                        shadow[0],
                        shadow[1],
                        shadow[2],
                        shadow[3] * opacity,
                    );
                    gl.uniform_4_f32(
                        cache.radius.as_ref(),
                        f32::from(radius) * info.pixels_per_point,
                        sigma,
                        blur_weight,
                        brightness,
                    );
                    gl.draw_arrays(glow::TRIANGLES, 0, 3);
                    cache.last_blurred = gl.get_error() == glow::NO_ERROR;
                    gl.bind_texture(glow::TEXTURE_2D, None);
                }
            })),
        });
        p.rect_filled(
            panel,
            radius,
            rgb(if night { 0x141322 } else { 0xf0ecf8 }, tint_alpha),
        );
        p.rect_stroke(
            panel,
            radius,
            Stroke::new(
                1.,
                if night {
                    Color32::from_white_alpha(31)
                } else if settings {
                    Color32::from_white_alpha(140)
                } else {
                    rgb(0x2a2340, 0.1)
                },
            ),
            StrokeKind::Inside,
        );
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn driver_limit_and_budget_skip_only_this_size() {
        assert!(!copy_allowed(4097, 500, 4096));
        assert!(!copy_allowed(4096, 4096, 16384));
        assert!(!copy_allowed(0, 240, 4096));
        assert!(copy_allowed(1024, 500, 4096));
    }
    #[test]
    fn drawer_layout_matches_both_windows() {
        let r = Rect::from_min_max(pos2(0., 0.), pos2(1040., 740.));
        let p = panel_rect(r, Panel::Settings);
        assert_eq!(p.min, pos2(648., 48.));
        assert_eq!(p.max, pos2(1028., 728.));
        assert_eq!(panel_rect(r, Panel::Viewer).width(), 350.);
        let small = Rect::from_min_max(pos2(9., 20.), pos2(789., 600.));
        let wide = panel_rect(small, Panel::ConnectedObs);
        assert_eq!(wide.width(), 756.);
        assert_eq!(wide.left(), 21.);
    }
}
