//! Move the waterline, keeping the terrain, reflected light and wave crests
//! attached to it. Only the distant sky and orb move more slowly.
use super::{Layout, Scene, append_orb, build, paint, scenery_with_reflection};
use egui::{Mesh, Painter, Rect, Shape, vec2};

pub(super) fn ramp(depth: f32, start: f32, end: f32) -> f32 {
    let t = ((depth - start) / (end - start)).clamp(0., 1.);
    t * t * (3. - 2. * t)
}

pub(super) fn attenuate(mesh: &mut Mesh, first: usize, opacity: f32) {
    if opacity < 1. {
        for vertex in &mut mesh.vertices[first..] {
            vertex.color = vertex.color.gamma_multiply(opacity);
        }
    }
}

fn moving_scene(window: Rect, scene: Scene, depth: f32) -> (Layout, Mesh) {
    let scene = Scene {
        deep: depth >= 1.,
        ..scene
    };
    let mut layout = Layout::new(window, scene.deep);
    if depth <= 0. || scene.deep {
        return (layout, build(window, layout, scene));
    }
    let lift = 380. * window.height() / 740. * depth;
    layout.horizon_y -= lift;
    layout.orb = layout.orb.translate(vec2(0., -0.74 * lift));
    let mut mesh = scenery_with_reflection(
        window,
        layout,
        scene,
        window.left() + 790. * window.width() / 1040.,
        depth,
    );
    let visibility = 1. - ramp(depth, 0.22, 0.82);
    if visibility > 0. {
        let start = mesh.vertices.len();
        append_orb(&mut mesh, layout, scene);
        attenuate(&mut mesh, start, visibility);
    }
    (layout, mesh)
}

/// The settled scene, including reduced motion, takes the ordinary rendering path.
pub fn paint_depth(painter: &Painter, window: Rect, scene: Scene, depth: f32) -> Layout {
    if scene.reduced_motion || !depth.is_finite() || !window.is_finite() || !window.is_positive() {
        return paint(painter, window, scene);
    }
    let (layout, mesh) = moving_scene(window, scene, depth);
    painter.with_clip_rect(window).add(Shape::mesh(mesh));
    layout
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    #[test]
    fn camera_tracks_waterline_without_changing_either_settled_scene() {
        for size in [vec2(1040., 740.), vec2(780., 580.)] {
            let window = Rect::from_min_size(pos2(14., 28.), size);
            for night in [true, false] {
                let scene = Scene {
                    night,
                    speaking: true,
                    elapsed_secs: 3.68,
                    ..Default::default()
                };
                for i in 0..=80 {
                    let depth = i as f32 / 80.;
                    let (l, m) = moving_scene(window, scene, depth);
                    assert!(m.is_valid() && m.vertices.iter().all(|v| v.pos.is_finite()));
                    let h = window.top() + (476. - 380. * depth) * size.y / 740.;
                    assert!((l.horizon_y - h).abs() < 0.001);
                    if i == 0 || i == 80 {
                        let scene = Scene {
                            deep: i == 80,
                            ..scene
                        };
                        let expected = build(window, Layout::new(window, scene.deep), scene);
                        assert_eq!(m, expected);
                    }
                }
            }
        }
    }
}
