//! The single-octave, seed-4 fractalNoise used by lake-caption-ripple.
//! SVG filter coordinates are local CSS pixels, before the mirror transform.
use egui::{Vec2, vec2};
use std::sync::LazyLock;

struct Lattice {
    index: [usize; 256],
    gradients: [[Vec2; 256]; 2],
}

static NOISE: LazyLock<Lattice> = LazyLock::new(|| {
    let mut seed = 4_i64;
    let mut random = || {
        seed = (seed * 16807) % 2147483647;
        seed as usize
    };
    let mut gradients = [[Vec2::ZERO; 256]; 2];
    // SVG initializes R,G,B,A in that order before shuffling the lattice.
    for channel in 0..4 {
        for i in 0..256 {
            let mut component = || (random() % 512) as f32 - 256.;
            let v = vec2(component(), component());
            if let Some(g) = gradients.get_mut(channel) {
                g[i] = v.normalized();
            }
        }
    }
    let mut index = std::array::from_fn(|i| i);
    for i in (1..256).rev() {
        index.swap(i, random() % 256);
    }
    Lattice { index, gradients }
});

fn displacement(p: Vec2) -> Vec2 {
    let grid = p.floor();
    let f = p - grid;
    let smooth = |t: f32| t * t * (3. - 2. * t);
    let corner = |dx: i32, dy: i32| {
        let i = NOISE.index[((grid.x as i32 + dx) & 255) as usize];
        let j = NOISE.index[((i as i32 + grid.y as i32 + dy) & 255) as usize];
        let d = f - vec2(dx as f32, dy as f32);
        vec2(NOISE.gradients[0][j].dot(d), NOISE.gradients[1][j].dot(d))
    };
    let mix = |a: Vec2, b: Vec2, t| a + (b - a) * t;
    mix(
        mix(corner(0, 0), corner(1, 0), smooth(f.x)),
        mix(corner(0, 1), corner(1, 1), smooth(f.x)),
        smooth(f.y),
    )
}

pub(super) fn frequency(seconds: f64) -> Vec2 {
    let phase = if seconds.is_finite() {
        seconds.rem_euclid(10.) as f32 / 5.
    } else {
        0.
    };
    vec2(0.006, 0.1) + vec2(0.002, 0.03) * (1. - (phase - 1.).abs())
}

/// First-order inverse of the 8px destination-to-source displacement.
pub(super) fn offset(p: Vec2, frequency: Vec2) -> Vec2 {
    -4. * displacement(p * frequency)
}
