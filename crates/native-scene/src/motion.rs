//! Phase-locked native geometry for the CSS moon/sun light path, rain rings and shooting star.
//! Measured against the original CSS animation clock by qa/motion-reference.cjs.
use super::{CLEAR, SEG, circle, rgb, strip};
use egui::{Mesh, Pos2, Vec2, vec2};

const METEOR_PERIOD: f64 = 17.;
const METEOR_START: f64 = 0.86;
const METEOR_PEAK: f64 = 0.88;
const METEOR_END: f64 = 0.95;

#[derive(Debug)]
struct Meteor {
    displacement: Vec2,
    opacity: f32,
}

fn meteor_at(seconds: f64) -> Option<Meteor> {
    let f = seconds.rem_euclid(METEOR_PERIOD) / METEOR_PERIOD;
    if f <= METEOR_START || f >= METEOR_END {
        return None;
    }
    // '88%' sets opacity but does not interrupt transform interpolation.
    let translation = ((f - METEOR_START) / (METEOR_END - METEOR_START)) as f32;
    let opacity = (0.9
        * ((f - METEOR_START) / (METEOR_PEAK - METEOR_START))
            .min((METEOR_END - f) / (METEOR_END - METEOR_PEAK))) as f32;
    Some(Meteor {
        displacement: vec2(340., 98.) * translation,
        opacity,
    })
}

/// CSS positions the unrotated 130×1.5 element at the named anchor, then
/// rotates about its midpoint. CSS translation dimensions are fixed logical dp.
pub(super) fn shooting_star(mesh: &mut Mesh, anchor: Pos2, seconds: f64) {
    let Some(frame) = meteor_at(seconds) else {
        return;
    };
    let (sin, cos) = 16_f32.to_radians().sin_cos();
    let along = vec2(cos, sin);
    let cross = vec2(-sin, cos);
    let center = anchor + vec2(65., 0.75) + frame.displacement;
    let a = center - along * 65.;
    let b = center + along * 65.;
    let lit = rgb(0xffffff, frame.opacity);
    // Sub-dp fringe approximates the CSS rounded 1.5dp strip without another draw.
    strip(
        mesh,
        a - cross * 1.0,
        b - cross * 1.0,
        b - cross * 0.5,
        a - cross * 0.5,
        [CLEAR, CLEAR, lit, CLEAR],
    );
    strip(
        mesh,
        a - cross * 0.5,
        b - cross * 0.5,
        b + cross * 0.5,
        a + cross * 0.5,
        [CLEAR, lit, lit, CLEAR],
    );
    strip(
        mesh,
        a + cross * 0.5,
        b + cross * 0.5,
        b + cross * 1.0,
        a + cross * 1.0,
        [CLEAR, lit, CLEAR, CLEAR],
    );
}

// 'ease-out' is cubic-bezier(0,0,.58,1), not 1-(1-x)^2.
fn ease_out(x: f32) -> f32 {
    if !(0. ..1.).contains(&x) {
        return x.clamp(0., 1.);
    }
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..18 {
        let t = (lo + hi) * 0.5;
        if t * t * (1.74 - 0.74 * t) < x {
            lo = t;
        } else {
            hi = t;
        }
    }
    let t = (lo + hi) * 0.5;
    t * t * (3. - 2. * t)
}

fn ripple_at(seconds: f64, delay: f64) -> (f32, f32) {
    let interval = (seconds + delay).rem_euclid(9.) / 6.3;
    let progress = ease_out(interval as f32);
    (0.4 + 3.6 * progress, 0.7 * (1. - progress))
}

pub(super) fn ripple(
    mesh: &mut Mesh,
    anchor: Pos2,
    seconds: f64,
    delay: f64,
    rgb_hex: u32,
    theme_alpha: f32,
) {
    let (scale, opacity) = ripple_at(seconds, delay);
    if opacity * theme_alpha < (0.5 / 255.) {
        return;
    }
    // Legacy CSS 60x12 CSS px content, 1px border, -30/-6 margins.
    let center = anchor + Vec2::splat(1.);
    let inner = vec2(30., 6.) * scale;
    let outer = vec2(31., 7.) * scale;
    let color = rgb(rgb_hex, opacity * theme_alpha);
    // Light 0.3dp AA around the real unequal-aspect inner and outer ellipse.
    let fringe = Vec2::splat(0.3_f32.min(scale * 0.45));
    let base = mesh.vertices.len() as u32;
    for (j, (axes, c)) in [
        (inner - fringe, CLEAR),
        (inner + fringe, color),
        (outer - fringe, color),
        (outer + fringe, CLEAR),
    ]
    .into_iter()
    .enumerate()
    {
        for &v in circle() {
            mesh.colored_vertex(center + v * axes, c);
        }
        if j != 0 {
            let current = base + (j * SEG) as u32;
            let previous = current - SEG as u32;
            for i in 0..SEG {
                let a = i as u32;
                let b = ((i + 1) % SEG) as u32;
                mesh.indices.extend([
                    previous + a,
                    current + a,
                    current + b,
                    previous + a,
                    current + b,
                    previous + b,
                ]);
            }
        }
    }
}

/// Lookup of the normal CDF at half-sigma intervals. Values below alpha
/// quantization truncated at ±4 sigma; constant-time linear interpolation.
fn normal_cdf(x: f32) -> f32 {
    const T: [f32; 9] = [
        0.5, 0.691_462, 0.841_345, 0.933_193, 0.977_250, 0.993_790, 0.998_650, 0.999_767, 1.,
    ];
    let index = x.abs() * 2.;
    let value = if index >= 8. {
        1.
    } else {
        let i = index as usize;
        let frac = index - i as f32;
        T[i] + (T[i + 1] - T[i]) * frac
    };
    if x < 0. { 1. - value } else { value }
}

fn shimmer_offset(seconds: f64) -> f32 {
    (seconds.rem_euclid(3.) * 6.) as f32
}

fn shimmer_coverage(y: f32, height: f32, offset: f32) -> f32 {
    // The CSS pseudo-element extends from -height to +height. Its background
    // repeats at 'height', restarting the 9dp stripes at the tile seam.
    // Convolve each visible stripe with sigma=1dp, respecting the overflow clip.
    let mut alpha = 0.;
    for origin in [offset - height, offset] {
        let tile_end = (origin + height).min(height);
        if y + 4. <= origin || y - 4. >= tile_end {
            continue;
        }
        let nearest = ((y - origin) / 9.).floor() * 9.;
        for stripe in [nearest - 9., nearest, nearest + 9.] {
            if stripe < 0. {
                continue;
            }
            let start = origin + stripe;
            let stop = (start + 2.).min(tile_end);
            let start = start.max(0.);
            if stop > start {
                alpha += normal_cdf(stop - y) - normal_cdf(start - y);
            }
        }
    }
    alpha
}

pub(super) fn reflection_shimmer(
    mesh: &mut Mesh,
    top_center: Pos2,
    extents: Vec2,
    seconds: f64,
    rgb_hex: u32,
    alpha: f32,
) {
    let Vec2 {
        x: width,
        y: height,
    } = extents;
    let rows = height.ceil().clamp(1., 512.) as u32;
    let offset = shimmer_offset(seconds);
    const COLS: u32 = 7;
    let base = mesh.vertices.len() as u32;
    let mut previous_lit = false;
    for j in 0..=rows {
        let v = j as f32 / rows as f32;
        let y = v * height;
        let curve = (1. - v * v).sqrt();
        let light = alpha * shimmer_coverage(y, height, offset);
        let current_lit = light > 0.5 / 255.;
        for i in 0..COLS {
            let x = (2. * i as f32 / (COLS - 1) as f32 - 1.) * curve;
            // CSS radial-gradient(50% 100% at 50% 0%, #000, transparent).
            let mask = (1. - (x * x + v * v).sqrt()).max(0.);
            mesh.colored_vertex(top_center + vec2(x * width, y), rgb(rgb_hex, light * mask));
            if j > 0 && i > 0 && (current_lit || previous_lit) {
                let k = base + j * COLS + i;
                mesh.indices
                    .extend([k - COLS - 1, k - COLS, k, k - COLS - 1, k, k - 1]);
            }
        }
        previous_lit = current_lit;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    // Cross-renderer observations from production lake.css in Edge 158 (200%
    // DPI), independent of the candidate mesh and tied to its CSS clock.
    #[test]
    fn meteor_is_rotated_about_css_center_and_follows_original_keyframes() {
        for t in [0., 14.61, 16.15, 17.0] {
            assert!(meteor_at(t).is_none());
        }
        for (t, opacity, min_x, min_y) in [
            (14.960, 0.9, 257.866_82, 73.890_4),
            (15.640, 0.385_714, 408.977_94, 117.445_96),
        ] {
            let frame = meteor_at(t).unwrap();
            assert!((frame.opacity - opacity).abs() < 0.000_01);
            let mut m = Mesh::default();
            shooting_star(&mut m, pos2(180., 70.), t);
            let bounds = m.calc_bounds();
            assert!((bounds.min.x - min_x).abs() < 0.3);
            assert!((bounds.min.y - min_y).abs() < 0.3);
            assert!(m.is_valid());
        }
    }

    #[test]
    fn ripple_uses_css_easing_delays_and_true_border_shape() {
        for (t, delay, scale, opacity) in [
            (0., 0., 0.4, 0.7),
            (0., 4., 3.340_37, 0.128_261),
            (1.8, 0., 1.934_71, 0.401_583),
            (14.96, 6.5, 3.049_08, 0.184_901),
            (15.64, 0., 4., 0.),
        ] {
            let (s, a) = ripple_at(t, delay);
            assert!((s - scale).abs() < 0.000_02);
            assert!((a - opacity).abs() < 0.000_02);
        }
        let mut m = Mesh::default();
        ripple(&mut m, pos2(470., 560.), 1.8, 0., 0xffecf0, 0.55);
        assert!(m.is_valid());
        let r = m.calc_bounds();
        assert_eq!(r.center(), pos2(471., 561.));
        assert!((r.width() - (62. * 1.934_71 + 0.6)).abs() < 0.001);
        assert!((r.height() - (14. * 1.934_71 + 0.6)).abs() < 0.001);
    }

    #[test]
    fn shimmer_is_bounded_even_at_extreme_heights() {
        let mut m = Mesh::default();
        reflection_shimmer(
            &mut m,
            pos2(790., 478.),
            vec2(68., 4.0e10),
            1.8,
            0xffecf0,
            0.55,
        );
        assert_eq!(m.vertices.len(), 513 * 7);
        assert!(m.is_valid());
        assert!(m.vertices.iter().all(|v| v.pos.is_finite()));
    }

    #[test]
    fn shimmer_preserves_css_tile_seam_and_half_step_support() {
        let h = 262.;
        let at_zero = shimmer_coverage(1., h, shimmer_offset(0.));
        assert!((at_zero - 0.682_69).abs() < 0.000_02);
        assert!(shimmer_coverage(5., h, 0.) < 0.002);
        let offset = shimmer_offset(1.8);
        assert!((offset - 10.8).abs() < 0.000_01);
        // End of the previous tile contributes 1dp to the next tile's first
        // stripe. Bypassing the seam by just taking offset modulo 9 fails this.
        let seam = shimmer_coverage(offset + 0.5, h, offset);
        assert!(seam > 0.85 && seam < 0.88);
        assert!(seam > at_zero);
        assert!((shimmer_offset(14.96) - 17.76).abs() < 0.000_01);
    }
}
