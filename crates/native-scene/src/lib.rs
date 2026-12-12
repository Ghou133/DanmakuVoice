//! An event-loop independent, deterministic lake scene. No network, files, UI polling,
//! or primary/business state. All geometry is in logical pixels, including the titlebar.
mod depth;
pub mod emotes;
mod glass;
pub use depth::paint_depth;
mod motion;
pub use glass::{GlassBackdrop, Panel, panel_rect};
mod history;
pub use history::{
    COMPACT_ROW_HEIGHT, HistoryEntry, compact_history_entry, fallback_avatar, history_entry,
    history_list_rect, lake_avatar,
};
mod typography;
pub use typography::{CaptionFormat, format_caption, layout_caption, matched_progress};
mod transition;
pub use transition::{
    LakeForeground, ORB_TRANSITION, paint_lake_transition, paint_theme_transition,
};
mod caption;
mod caption_ripple;
pub use caption::{paint_caption, paint_waiting};
use egui::{Color32, Mesh, Painter, Pos2, Rect, Shape, Vec2, pos2, vec2};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, Default)]
pub struct Scene {
    pub night: bool,
    pub deep: bool,
    pub speaking: bool,
    pub speech_off: bool,
    pub reduced_motion: bool,
    pub wrapped: bool,
    pub elapsed_secs: f64,
}
#[derive(Clone, Copy, Debug)]
pub struct Layout {
    pub horizon_y: f32,
    pub orb: Rect,
    pub caption_left: f32,
    pub caption_width: f32,
}
impl Layout {
    pub fn new(r: Rect, deep: bool) -> Self {
        let sx = r.width() / 1040.;
        let sy = r.height() / 740.;
        let d = if r.width() <= 780. { 140. * sx } else { 140. };
        Self {
            horizon_y: r.top() + sy * if deep { 96. } else { 476. },
            orb: Rect::from_min_size(r.min + vec2(720. * sx, 136. * sy), Vec2::splat(d)),
            caption_left: r.left() + 94. * sx,
            caption_width: 620. * sx,
        }
    }
}

fn rgb(v: u32, alpha: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(
        (v >> 16) as u8,
        (v >> 8) as u8,
        v as u8,
        (255. * alpha.clamp(0., 1.)).round() as u8,
    )
}
const CLEAR: Color32 = Color32::TRANSPARENT;
fn strip(m: &mut Mesh, a: Pos2, b: Pos2, c: Pos2, d: Pos2, colors: [Color32; 4]) {
    let k = m.vertices.len() as u32;
    for (p, col) in [a, b, c, d].into_iter().zip(colors) {
        m.colored_vertex(p, col);
    }
    m.indices.extend([k, k + 1, k + 2, k, k + 2, k + 3]);
}
fn band(m: &mut Mesh, l: f32, r: f32, top: f32, bottom: f32, a: Color32, b: Color32) {
    strip(
        m,
        pos2(l, top),
        pos2(r, top),
        pos2(r, bottom),
        pos2(l, bottom),
        [a, a, b, b],
    );
}
fn stops(m: &mut Mesh, r: Rect, colors: &[(f32, u32)]) {
    for pair in colors.windows(2) {
        let (t1, c1) = pair[0];
        let (t2, c2) = pair[1];
        band(
            m,
            r.left(),
            r.right(),
            r.top() + r.height() * t1,
            r.top() + r.height() * t2,
            rgb(c1, 1.),
            rgb(c2, 1.),
        );
    }
}
const SEG: usize = 48;
fn circle() -> &'static [Vec2; SEG] {
    static C: OnceLock<[Vec2; SEG]> = OnceLock::new();
    C.get_or_init(|| {
        std::array::from_fn(|i| {
            let (s, c) = (std::f32::consts::TAU * i as f32 / SEG as f32).sin_cos();
            vec2(c, s)
        })
    })
}
// Adjacent rings have 48 samples each. At radius zero all samples share
// one vertex, and the second triangle of each strip has zero area.
fn join_rings(m: &mut Mesh, prev: u32, next: u32) {
    if next == prev + 1 {
        for i in 0..SEG {
            m.indices
                .extend([prev, next + i as u32, next + ((i + 1) % SEG) as u32]);
        }
    } else {
        for i in 0..SEG {
            let a = i as u32;
            let b = ((i + 1) % SEG) as u32;
            m.indices
                .extend([prev + a, next + a, next + b, prev + a, next + b, prev + b]);
        }
    }
}

fn radial(m: &mut Mesh, center: Pos2, size: Vec2, rings: &[(f32, Color32)]) {
    let mut prev = None;
    for &(rad, c) in rings {
        let next = m.vertices.len() as u32;
        if rad == 0. {
            m.colored_vertex(center, c);
        } else {
            for &p in circle() {
                m.colored_vertex(center + vec2(p.x * size.x, p.y * size.y) * rad, c);
            }
            if let Some(start) = prev {
                join_rings(m, start, next);
            }
        }
        prev = Some(next);
    }
}
const FAR: &[(f32, f32)] = &[
    (0., 0.72),
    (0.07, 0.5),
    (0.15, 0.62),
    (0.24, 0.34),
    (0.33, 0.56),
    (0.42, 0.44),
    (0.52, 0.66),
    (0.61, 0.4),
    (0.70, 0.58),
    (0.79, 0.3),
    (0.88, 0.52),
    (0.95, 0.44),
    (1., 0.58),
];
const NEAR: &[(f32, f32)] = &[
    (0., 0.5),
    (0.10, 0.70),
    (0.19, 0.44),
    (0.30, 0.66),
    (0.40, 0.52),
    (0.50, 0.74),
    (0.62, 0.48),
    (0.73, 0.70),
    (0.84, 0.46),
    (0.93, 0.66),
    (1., 0.52),
];
fn ridge(m: &mut Mesh, r: Rect, h: f32, y: f32, points: &[(f32, f32)], color: Color32) {
    for w in points.windows(2) {
        let x = |p: f32| r.left() + r.width() * p;
        let p = |v: (f32, f32)| pos2(x(v.0), y - h * (1. - v.1));
        strip(
            m,
            p(w[0]),
            p(w[1]),
            pos2(x(w[1].0), y),
            pos2(x(w[0].0), y),
            [color; 4],
        );
    }
}
// CSS ease-in-out cubic-bezier(.42,0,.58,1). x(t)=x, y(t)=3t²-2t³.
fn ease(x: f32) -> f32 {
    let mut t = x.clamp(0., 1.);
    for _ in 0..3 {
        let a = 1. - t;
        let xx = 1.26 * a * a * t + 1.74 * a * t * t + t * t * t;
        t = (t - (xx - x) / (1.26 * (a * a + t * t) + 0.96 * a * t)).clamp(0., 1.);
    }
    t * t * (3. - 2. * t)
}
fn phase(time: f64, period: f64) -> f32 {
    (time.rem_euclid(period) / period) as f32
}
fn ping(t: f32) -> f32 {
    ease(1. - (2. * t - 1.).abs())
}
fn waves() -> &'static [(f32, f64); 148] {
    static W: OnceLock<[(f32, f64); 148]> = OnceLock::new();
    W.get_or_init(|| {
        std::array::from_fn(|i| {
            let i = i as f64;
            let curve =
                ((i * 0.29).sin() * (i * 0.083).cos()).abs() * 0.75 + (i * 1.3).sin().abs() * 0.25;
            (
                (8. + 50. * curve).round() as f32,
                (100. * ((i * 0.137) % 1.2)).round() / 100.,
            )
        })
    })
}
const SKY_D: &[(f32, u32)] = &[
    (0., 0x8fa6d6),
    (0.34, 0xa9b4e0),
    (0.66, 0xc9bde0),
    (0.9, 0xe8c3cf),
    (1., 0xefc9c6),
];
const SKY_N: &[(f32, u32)] = &[
    (0., 0x080a1a),
    (0.52, 0x121634),
    (0.86, 0x2a2147),
    (1., 0x4a2a4e),
];
const WATER_D: &[(f32, u32)] = &[(0., 0x8d97c8), (0.4, 0x7482ba), (1., 0x5f6ca4)];
// Daylight falls off underwater. Both endpoints share the surface mesh:
// the sky, titlebar, horizon, reflections and all surface colors stay intact.
const BELOW_DAY: [u32; 3] = [0x516194, 0x435485, 0x394975];

fn water(m: &mut Mesh, area: Rect, night: bool, depth: f32) {
    if night || depth <= 0. {
        stops(m, area, if night { WATER_N } else { WATER_D });
        return;
    }
    let first = m.vertices.len();
    stops(m, area, WATER_D);
    let t = depth::ramp(depth, 0.12, 0.92);
    for (band, vertices) in m.vertices[first..]
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .enumerate()
    {
        for (index, vertex) in vertices.iter_mut().enumerate() {
            let target = rgb(BELOW_DAY[band + usize::from(index >= 2)], 1.);
            vertex.color = vertex.color.lerp_to_gamma(target, t);
        }
    }
}
const WATER_N: &[(f32, u32)] = &[(0., 0x1a1430), (0.42, 0x0d0d1c), (1., 0x07080f)];
/// One untextured indexed draw for the entire decorative scene. Atlas, fonts and DPI
/// remain owned by the host. Invisible windows should not call this function.
pub fn paint(painter: &Painter, full_window: Rect, scene: Scene) -> Layout {
    let layout = Layout::new(full_window, scene.deep);
    if full_window.is_finite() && full_window.is_positive() {
        let mesh = build(full_window, layout, scene);
        painter.with_clip_rect(full_window).add(Shape::mesh(mesh));
    }
    layout
}
/// First-run layout moves only the orb and its reflection. The horizon,
/// mountains, clouds and ripples stay in window coordinates during setup.
pub fn paint_setup(painter: &Painter, window: Rect, scene: Scene, drawer: f32) -> Layout {
    let mut layout = Layout::new(window, false);
    let sy = window.height() / 740.;
    let size = (120. * sy).clamp(92., 120.);
    let center = window.left() + (window.width() - 404.) * 0.5;
    let target = Rect::from_min_size(
        pos2(center - size * 0.5, window.top() + 96. * sy),
        Vec2::splat(size),
    );
    layout.orb = Rect::from_min_max(
        layout.orb.min.lerp(target.min, drawer),
        layout.orb.max.lerp(target.max, drawer),
    );
    let scene = Scene {
        deep: false,
        ..scene
    };
    if window.is_finite() && window.is_positive() {
        let mut mesh = scenery_with_reflection(window, layout, scene, layout.orb.center().x, 0.);
        append_orb(&mut mesh, layout, scene);
        painter.with_clip_rect(window).add(Shape::mesh(mesh));
    }
    layout
}

fn build(r: Rect, l: Layout, s: Scene) -> Mesh {
    let mut mesh = build_scenery(r, l, s);
    if !s.deep {
        append_orb(&mut mesh, l, s);
    }
    mesh
}

fn build_scenery(r: Rect, l: Layout, s: Scene) -> Mesh {
    scenery_with_reflection(
        r,
        l,
        s,
        r.left() + 790. * r.width() / 1040.,
        if s.deep { 1. } else { 0. },
    )
}

fn scenery_with_reflection(r: Rect, l: Layout, s: Scene, reflection_x: f32, depth: f32) -> Mesh {
    let mut m = Mesh::default();
    m.vertices.reserve(if s.deep { 512 } else { 8192 });
    m.indices.reserve(if s.deep { 768 } else { 30_000 });
    let w = r.width();
    let sx = w / 1040.;
    let sy = r.height() / 740.;
    let lift = 380. * sy * depth;
    let p = |x, y| r.min + vec2(x * sx, y * sy - lift);
    let sky = |x, y| r.min + vec2(x * sx, y * sy - lift * 0.74);
    let surface = 1. - depth::ramp(depth, 0.04, 0.86);
    let h = l.horizon_y;
    let night = s.night;
    let deep = s.deep;
    let t = if s.reduced_motion || !s.elapsed_secs.is_finite() {
        0.
    } else {
        s.elapsed_secs.max(0.)
    };
    let path = if night { 0xffecf0 } else { 0xffeedc };
    stops(
        &mut m,
        Rect::from_min_max(r.min, pos2(r.right(), h)),
        if night { SKY_N } else { SKY_D },
    );
    let sky_start = m.vertices.len();
    if !deep && night {
        let twinkle = 1. - 0.4 * ping(phase(t, 6.));
        for (x, y, a, z) in [
            (0.08, 0.22, 0.8, 1.5),
            (0.23, 0.12, 0.6, 1.3),
            (0.37, 0.34, 0.45, 1.3),
            (0.54, 0.16, 0.6, 1.5),
            (0.63, 0.41, 0.35, 1.3),
            (0.91, 0.38, 0.5, 1.3),
            (0.96, 0.1, 0.7, 1.5),
            (0.46, 0.52, 0.3, 1.3),
        ] {
            radial(
                &mut m,
                sky(1040. * x, 430. * y),
                Vec2::splat(z),
                &[
                    (0., rgb(0xffffff, a * twinkle)),
                    (0.6, rgb(0xffffff, a * twinkle)),
                    (1., CLEAR),
                ],
            );
        }
        motion::shooting_star(&mut m, sky(180., 70.), t);
    }
    if !deep && !night {
        for (x, y, ww, hh, dt, a) in [
            (90., 210., 260., 46., 0., 0.62),
            (470., 96., 200., 34., 60., 0.62),
            (820., 300., 240., 40., 30., 0.496),
        ] {
            let dx = if s.reduced_motion {
                0.
            } else {
                -80. + 240. * phase(t + dt, 140.)
            };
            let center = sky(x + ww / 2., y) + vec2(dx, hh / 2.);
            radial(
                &mut m,
                center,
                vec2(ww * sx / 2., hh / 2.),
                &[(0., rgb(0xfffafc, a)), (1., CLEAR)],
            );
        }
    }
    // With animation disabled all three CSS birds sit left of the client.
    if !deep && !night && !s.reduced_motion {
        for (x, y, ww, hh, dt, dur, flap_delay) in [
            (-30., 112., 16., 7., 0., 80., 0.),
            (-60., 126., 12., 5., 3., 80., 0.3),
            (-50., 196., 11., 5., 38., 95., 0.15),
        ] {
            // The inline SVG's bottom sits on the 15dp line baseline.
            let center = sky(0., y) + vec2(x + 1180. * phase(t + dt, dur) + ww / 2., 15. - hh / 2.);
            let flap = 1. - 0.65 * ping(phase(t + flap_delay, 1.3));
            // SVG viewBox 0 0 18 8, xMidYMid meet, scaleY about the SVG center.
            let scale = f32::min(ww / 18., hh / 8.);
            let point = |x, y| center + vec2(x - 9., (y - 4.) * flap) * scale;
            let color = rgb(0x2a2340, 0.52);
            for start in [1., 9.] {
                for j in 0..4 {
                    let curve = |t: f32| {
                        let x = start + 8. * t;
                        let y = 6. - 10. * t * (1. - t);
                        // Offset normal in SVG space before the anisotropic flap.
                        let normal = vec2(10. - 20. * t, 8.).normalized() * 0.65;
                        [
                            point(x - normal.x, y - normal.y),
                            point(x + normal.x, y + normal.y),
                        ]
                    };
                    let [a, b] = curve(j as f32 / 4.);
                    let [c, d] = curve((j + 1) as f32 / 4.);
                    strip(&mut m, a, c, d, b, [color; 4]);
                }
            }
        }
    }
    let mist = |m: &mut Mesh, x: f32, y: f32, ww: f32, dt: f64| {
        if !deep {
            let dx = if s.reduced_motion {
                0.
            } else {
                -60. + 140. * ping(phase(t + dt, 92.))
            };
            let c = p(x + ww / 2., y) + vec2(dx, 35.);
            radial(
                m,
                c,
                vec2(ww * sx / 2. + 6., 41.),
                &[
                    (
                        0.,
                        rgb(
                            if night { 0xc8b6f0 } else { 0xffe8f0 },
                            if night { 0.1 } else { 0.28 },
                        ),
                    ),
                    (1., CLEAR),
                ],
            );
        }
    };
    mist(&mut m, -60., 430., 520., 0.);
    depth::attenuate(&mut m, sky_start, surface);
    ridge(
        &mut m,
        r,
        58. * sy,
        h,
        FAR,
        if night {
            rgb(0x16172e, 1.)
        } else {
            rgb(0x767cb2, 0.62)
        },
    );
    ridge(
        &mut m,
        r,
        36. * sy,
        h,
        NEAR,
        if night {
            rgb(0x1e1a36, 1.)
        } else {
            rgb(0x686ca2, 0.70)
        },
    );
    let mist_start = m.vertices.len();
    if !night && !deep {
        let top = p(0., 420.).y;
        band(
            &mut m,
            r.left(),
            r.right(),
            top,
            top + 57.2,
            CLEAR,
            rgb(0xffe2e8, 0.3),
        );
        band(
            &mut m,
            r.left(),
            r.right(),
            top + 57.2,
            top + 110.,
            rgb(0xffe2e8, 0.3),
            CLEAR,
        );
    }
    mist(&mut m, 520., 444., 600., 20.);
    depth::attenuate(&mut m, mist_start, surface);
    let water_y = if deep { h } else { p(0., 477.).y - sy * depth };
    band(
        &mut m,
        r.left(),
        r.right(),
        h,
        water_y,
        rgb(if night { 0x4a2a4e } else { 0xefc9c6 }, 1.),
        rgb(if night { 0x1a1430 } else { 0x8d97c8 }, 1.),
    );
    water(
        &mut m,
        Rect::from_min_max(pos2(r.left(), water_y), r.max),
        night,
        depth,
    );
    let center = r.left() + 0.72 * w;
    let horizon_col = rgb(path, if night { 0.55 } else { 0.75 });
    strip(
        &mut m,
        pos2(r.left(), h),
        pos2(center, h),
        pos2(center, h + 1.),
        pos2(r.left(), h + 1.),
        [CLEAR, horizon_col, horizon_col, CLEAR],
    );
    strip(
        &mut m,
        pos2(center, h),
        pos2(r.right(), h),
        pos2(r.right(), h + 1.),
        pos2(center, h + 1.),
        [horizon_col, CLEAR, CLEAR, horizon_col],
    );
    if depth > 0. {
        let light = depth::ramp(depth, 0.20, 0.93);
        for (x, end, width, a) in [
            (0.73, 0.65, 70., 0.10),
            (0.79, 0.66, 120., 0.07),
            (0.67, 0.63, 46., 0.06),
        ] {
            let top = pos2(r.left() + w * x, h);
            let bot = pos2(r.left() + end * w, h + 560.);
            let hw = vec2(width / 2., 0.);
            strip(
                &mut m,
                top - hw,
                top,
                bot,
                bot - hw,
                [CLEAR, rgb(path, a * light), CLEAR, CLEAR],
            );
            strip(
                &mut m,
                top,
                top + hw,
                bot + hw,
                bot,
                [rgb(path, a * light), CLEAR, CLEAR, CLEAR],
            );
        }
    }
    if deep || surface <= 0. {
        return m;
    }
    let reflection_start = m.vertices.len();
    let wrapped = if night && s.wrapped { 0.6 } else { 1. };
    let path_alpha = if night { 0.55 } else { 0.75 };
    motion::reflection_shimmer(
        &mut m,
        pos2(reflection_x, p(0., 478.).y),
        vec2(68. * sx, 262. * sy),
        t,
        path,
        wrapped * path_alpha,
    );
    // In the original reduced-motion stylesheet animations are absent, not
    // paused at phase zero: .lake-ripple retains its base opacity of zero.
    if !s.reduced_motion {
        for (x, y, delay) in [(470., 560., 0.), (860., 560., 4.), (560., 690., 6.5)] {
            motion::ripple(&mut m, p(x, y), t, delay, path, path_alpha);
        }
    }
    let bars_y = p(0., 446.).y + 30.;
    for (i, &(height, delay)) in waves().iter().enumerate() {
        let x = r.center().x + (i as f32 - 73.5) * 7.;
        if x + 1. < r.left() || x - 1. > r.right() {
            continue;
        }
        let ratio = (x - r.left()) / w;
        let fade = (ratio / 0.25).min((1. - ratio) / 0.15).clamp(0., 1.);
        let scale = if s.speech_off {
            0.04
        } else if s.reduced_motion {
            // No animation => no transform. Only speech-off has an authored
            // static .04 scale; idle and speaking use the natural bar height.
            1.
        } else if s.speaking {
            0.15 + 0.85 * ping(phase(t + delay, 1.1))
        } else {
            0.04 + 0.08 * ping(phase(t + delay, 6.))
        };
        let hh = height * scale / 2.;
        let color = rgb(
            if night { 0xffe6f0 } else { 0xfff6fa },
            fade * 0.36 * if night { 0.95 } else { 0.85 },
        );
        // Reuse the top half's two center-line vertices in the lower half.
        let k = m.vertices.len() as u32;
        band(&mut m, x - 1., x + 1., bars_y - hh, bars_y, CLEAR, color);
        m.colored_vertex(pos2(x + 1., bars_y + hh), CLEAR);
        m.colored_vertex(pos2(x - 1., bars_y + hh), CLEAR);
        m.indices.extend([k + 3, k + 2, k + 4, k + 3, k + 4, k + 5]);
    }
    depth::attenuate(&mut m, reflection_start, surface);
    m
}

fn append_orb(m: &mut Mesh, l: Layout, s: Scene) {
    orb_mesh(m, l, s, false);
}

fn orb_mesh(m: &mut Mesh, l: Layout, s: Scene, snapshot: bool) {
    let night = s.night;
    let wrapped = if night && s.wrapped { 0.6 } else { 1. };
    let t = if s.reduced_motion || !s.elapsed_secs.is_finite() {
        0.
    } else {
        s.elapsed_secs.max(0.)
    };
    let c = l.orb.center();
    let radius = l.orb.width() / 2.;
    let pulse = if s.speaking && !s.speech_off {
        ping(phase(t, 3.))
    } else {
        0.
    };
    let strength = wrapped * if s.speech_off { 0.72 } else { 1. };
    let orb_color = |v: u32, alpha: f32| {
        let mut rr = (v >> 16) & 255;
        let mut gg = (v >> 8) & 255;
        let mut bb = v & 255;
        if s.speech_off {
            let lumin = rr as f32 * 0.2126 + gg as f32 * 0.7152 + bb as f32 * 0.0722;
            let grey = |a: u32| ((0.4 * a as f32 + 0.6 * lumin) * 0.85).round() as u32;
            rr = grey(rr);
            gg = grey(gg);
            bb = grey(bb);
        }
        rgb((rr << 16) | (gg << 8) | bb, alpha * wrapped)
    };
    // A blurred disk does not fade linearly out to the last shadow pixel.
    // Penumbra offsets are logical pixels outside its rim; sampled and checked
    // against the production CSS control at matched 200% DPI.
    let profile: &[(f32, f32)] = if night {
        &[
            (-70., 0.55),
            (-20., 0.43),
            (0., 0.224),
            (10., 0.174),
            (20., 0.130),
            (30., 0.092),
            (40., 0.063),
            (50., 0.042),
            (65., 0.025),
            (80., 0.014),
            (100., 0.008),
            (120., 0.004),
            (154., 0.),
        ]
    } else {
        &[
            (-70., 0.64),
            (-20., 0.47),
            (0., 0.30),
            (10., 0.237),
            (20., 0.182),
            (30., 0.128),
            (40., 0.100),
            (50., 0.065),
            (65., 0.042),
            (80., 0.025),
            (100., 0.013),
            (130., 0.005),
            (160., 0.),
        ]
    };
    let shade = if night { 0xffe5eb } else { 0xffcbb2 };
    let mut stops = [(0., CLEAR); 13];
    for (dst, &(offset, alpha)) in stops.iter_mut().zip(profile) {
        *dst = (
            (radius + offset * (1. + 0.4 * pulse)).max(0.),
            rgb(shade, (alpha * (1. + 0.3 * pulse) * strength).min(1.)),
        );
    }
    // CSS outer shadows stop at the border edge of the named snapshot.
    radial(
        m,
        c,
        Vec2::splat(1.),
        if snapshot { &stops[2..] } else { &stops },
    );
    // CSS radial gradients use 'farthest-corner'; an off-centre radial painted
    // inside a separately clipped disk is not a centred sphere gradient.
    let gradient_center = if night {
        vec2(-0.2, -0.2)
    } else {
        vec2(-0.08, -0.12)
    };
    let stops: &[(f32, u32, f32)] = if night {
        &[(0., 0xfffaf2, 1.), (0.70, 0xf6e5ec, 1.), (1., 0xe8d0dc, 1.)]
    } else {
        &[
            (0., 0xfff8ec, 1.),
            (0.46, 0xffe9cf, 1.),
            (0.66, 0xffd6bd, 1.),
            (0.72, 0xffceba, 0.),
        ]
    };
    let max_len = (vec2(1., 1.) - gradient_center).length();
    let mut prev = None;
    const CRATERS: [(f32, f32, f32, f32); 3] = [
        (0.3, 0.34, 0.09, 0.55),
        (0.62, 0.6, 0.12, 0.45),
        (0.7, 0.28, 0.06, 0.35),
    ];
    let rings = [0., 0.22, 0.42, 0.62, 0.75, 0.84, 0.90, 0.94, 0.98, 1.];
    let fine_rings = std::array::from_fn::<_, 36, _>(|i| i as f32 / 35.);
    let flatten_craters = night && snapshot;
    let rings = if flatten_craters {
        &fine_rings[..]
    } else {
        &rings[..]
    };
    for &rad in rings {
        let next = m.vertices.len() as u32;
        let samples = if rad == 0. { 1 } else { SEG };
        for q in &circle()[..samples] {
            let local = *q * rad;
            let k = (local - gradient_center).length() / max_len;
            let (col, alpha) = stops.windows(2).find(|s| k <= s[1].0).map_or(
                (stops.last().unwrap().1, stops.last().unwrap().2),
                |s| {
                    let f = ((k - s[0].0) / (s[1].0 - s[0].0)).clamp(0., 1.);
                    let mix = |shift: u32| {
                        let a = ((s[0].1 >> shift) & 255) as f32;
                        let b = ((s[1].1 >> shift) & 255) as f32;
                        (a + (b - a) * f).round() as u32
                    };
                    (
                        (mix(16) << 16) | (mix(8) << 8) | mix(0),
                        s[0].2 + (s[1].2 - s[0].2) * f,
                    )
                },
            );
            let mut color = orb_color(col, alpha);
            if flatten_craters {
                // Composite these gradient layers before the snapshot's opacity.
                for (x, y, size, opacity) in CRATERS {
                    let center = vec2(2. * x - 1., 2. * y - 1.);
                    let d = (local - center).length() / (size * 1.7);
                    if d < 1. {
                        color =
                            color.blend(orb_color(0xd6c4ce, opacity * ((1. - d) / 0.12).min(1.)));
                    }
                }
            }
            m.colored_vertex(c + local * radius, color);
        }
        if let Some(start) = prev {
            join_rings(m, start, next);
        }
        prev = Some(next);
    }
    if night && !snapshot {
        for (x, y, size, a) in CRATERS {
            let v = l.orb.min + vec2(l.orb.width() * x, l.orb.height() * y);
            radial(
                m,
                v,
                Vec2::splat(radius * size * 1.7),
                &[
                    (0., orb_color(0xd6c4ce, a)),
                    (0.88, orb_color(0xd6c4ce, a)),
                    (1., CLEAR),
                ],
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn radial_keeps_every_sector_and_uses_a_single_center() {
        let c = pos2(4., 8.);
        let mut m = Mesh::default();
        m.colored_vertex(Pos2::ZERO, CLEAR);
        radial(
            &mut m,
            c,
            vec2(30., 20.),
            &[(0., Color32::WHITE), (0.5, Color32::GRAY), (1., CLEAR)],
        );
        assert_eq!(m.vertices.len(), 2 + 2 * SEG);
        assert_eq!(m.indices.len(), 9 * SEG);
        assert_eq!(m.vertices[1].pos, c);
        for i in 0..SEG {
            let a = 2 + i as u32;
            let b = 2 + ((i + 1) % SEG) as u32;
            assert_eq!(&m.indices[i * 3..][..3], &[1, a, b]);
            let edge = SEG * 3 + i * 6;
            let (x, y) = (a + SEG as u32, b + SEG as u32);
            assert_eq!(&m.indices[edge..][..6], &[a, x, y, a, y, b]);
        }
        let mut hollow = Mesh::default();
        radial(
            &mut hollow,
            c,
            Vec2::splat(40.),
            &[(0.25, Color32::WHITE), (1., CLEAR)],
        );
        assert_eq!(hollow.vertices.len(), 2 * SEG);
        assert_eq!(hollow.indices.len(), 6 * SEG);
        assert!(hollow.vertices.iter().all(|v| v.pos != c));
        assert!(m.is_valid() && hollow.is_valid());
    }

    #[test]
    fn geometry_in_client_points() {
        let r = Rect::from_min_size(pos2(17., 23.), vec2(1040., 740.));
        let l = Layout::new(r, false);
        assert_eq!(l.horizon_y, 499.);
        assert_eq!(l.orb.min, pos2(737., 159.));
        assert_eq!(Layout::new(r, true).horizon_y, 119.);
        let small = Rect::from_min_size(Pos2::ZERO, vec2(780., 580.));
        assert_eq!(Layout::new(small, false).orb.width(), 105.);
    }
    #[test]
    fn valid_bounded_mesh_all_states() {
        for night in [false, true] {
            for deep in [false, true] {
                for w in [780., 1040., 2560.] {
                    let r = Rect::from_min_size(Pos2::ZERO, vec2(w, 740.));
                    let layout = Layout::new(r, deep);
                    for t in [0., 0.35, 14.9, 36000., f64::NAN] {
                        let s = Scene {
                            night,
                            deep,
                            elapsed_secs: t,
                            speaking: true,
                            ..Default::default()
                        };
                        let m = build(r, layout, s);
                        assert!(m.is_valid());
                        assert!(m.vertices.iter().all(|v| v.pos.is_finite()));
                        assert!(m.indices.len() < 48000);
                        assert!(m.vertices.len() < 12000);
                    }
                }
            }
        }
    }
    #[test]
    fn reduced_motion_uses_css_base_styles_instead_of_negative_delay_samples() {
        let r = Rect::from_min_size(Pos2::ZERO, vec2(1040., 740.));
        let layout = Layout::new(r, false);
        // Authoritative styles.css: animation:none!important (not a paused clock).
        // Coordinates and bar height from qa/reduced-reference.cjs at 1040x740.
        for speaking in [false, true] {
            for speech_off in [false, true] {
                let s = Scene {
                    reduced_motion: true,
                    speaking,
                    speech_off,
                    elapsed_secs: 14.96,
                    ..Default::default()
                };
                let mesh = build(r, layout, s);
                for (x, y, col) in [
                    (220., 233., rgb(0xfffafc, 0.62)),
                    (570., 113., rgb(0xfffafc, 0.62)),
                    (940., 320., rgb(0xfffafc, 0.496)),
                    (200., 465., rgb(0xffe8f0, 0.28)),
                    (820., 479., rgb(0xffe8f0, 0.28)),
                ] {
                    assert!(
                        mesh.vertices
                            .iter()
                            .any(|v| v.pos == pos2(x, y) && v.color == col),
                        "missing untransformed CSS center at {x},{y}"
                    );
                }
                assert!(
                    !mesh
                        .vertices
                        .iter()
                        .any(|v| r.contains(v.pos) && v.color == rgb(0x2a2340, 0.52)),
                    "birds must remain outside the window without their fly animation"
                );
                let half_height = 21. * if speech_off { 0.04 } else { 1. };
                for y in [476. - half_height, 476. + half_height] {
                    assert!(
                        mesh.vertices
                            .iter()
                            .any(|v| v.pos.distance(pos2(515.5, y)) < 0.001 && v.color == CLEAR),
                        "bar 73 has the wrong extent under reduced motion at {y}"
                    );
                }
            }
        }
    }

    #[test]
    fn reduced_motion_is_frozen() {
        let r = Rect::from_min_size(Pos2::ZERO, vec2(1040., 740.));
        let l = Layout::new(r, false);
        let s = Scene {
            reduced_motion: true,
            ..Default::default()
        };
        assert_eq!(
            build(r, l, s),
            build(
                r,
                l,
                Scene {
                    elapsed_secs: 5000.,
                    ..s
                }
            )
        );
    }
    #[test]
    fn reduced_motion_hides_ripples_but_ordinary_frozen_frame_keeps_them() {
        let r = Rect::from_min_size(Pos2::ZERO, vec2(1040., 740.));
        let l = Layout::new(r, false);
        // First ring is visible at the normal origin; no other decorative
        // mesh puts a nontransparent vertex in this isolated patch of water.
        let first_ripple = Rect::from_min_max(pos2(450., 550.), pos2(490., 572.));
        let has_lit_vertex = |s| {
            build(r, l, s)
                .vertices
                .iter()
                .any(|v| v.color.a() > 0 && first_ripple.contains(v.pos))
        };
        for night in [false, true] {
            let idle = Scene {
                night,
                elapsed_secs: 0.,
                ..Default::default()
            };
            assert!(has_lit_vertex(idle));
            for elapsed_secs in [0., 1.8, 14.96] {
                assert!(!has_lit_vertex(Scene {
                    reduced_motion: true,
                    elapsed_secs,
                    ..idle
                }));
            }
        }
    }

    #[test]
    fn wave_period_and_css_envelope() {
        assert_eq!(waves().len(), 148);
        assert_eq!(waves()[0], (8., 0.));
        assert_eq!(waves()[1].1, 0.14);
        assert!((ping(0.5) - 1.).abs() < 1e-6);
        assert!(ping(0.) < 1e-6);
    }
}
