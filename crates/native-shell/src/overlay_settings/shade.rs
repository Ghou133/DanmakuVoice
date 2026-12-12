//! Geometry for the shadow behind the overlay, shared by preview and capture.
use eframe::egui::{self, Color32, Rect};

pub(super) fn mesh(shade: Rect, vignette: f32) -> egui::Mesh {
    let mut mesh = egui::Mesh::default();
    let boost = ((vignette - 0.6) / 0.4).clamp(0., 1.);
    for (ring, (r, opacity)) in [
        (0., 0.86 * vignette),
        (0.5, 0.44 * vignette + 0.2 * boost),
        (0.78, 0.12 * vignette + 0.22 * boost),
        (1., 0.),
    ]
    .into_iter()
    .enumerate()
    {
        for i in 0..=48 {
            let dir = egui::Vec2::angled(std::f32::consts::TAU * i as f32 / 48.);
            mesh.colored_vertex(
                shade.center() + shade.size() * dir * (r * 0.5),
                Color32::from_rgba_unmultiplied(8, 7, 13, (255. * opacity).round() as u8),
            );
            if ring > 0 && i > 0 {
                let n = (ring * 49 + i) as u32;
                mesh.add_triangle(n - 50, n - 49, n);
                mesh.add_triangle(n - 50, n, n - 1);
            }
        }
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2};

    #[test]
    fn shade_geometry_probe() {
        let rect = Rect::from_min_size(pos2(-168., -132.), vec2(820., 697.5));
        let mesh = mesh(rect, 0.6);
        assert!(mesh.is_valid());
        let drawn = mesh
            .triangles()
            .filter(|tri| {
                let [a, b, c] = tri.map(|i| mesh.vertices[i as usize].pos);
                a != b && b != c && c != a
            })
            .count();
        assert_eq!(drawn, 240);
        println!(
            "shade vertices={} indices={} drawn={drawn}",
            mesh.vertices.len(),
            mesh.indices.len()
        );
    }

    #[test]
    #[ignore = "manual MSVC release CPU probe, no window or GPU"]
    fn shade_cpu_probe() {
        use std::{hint::black_box, time::Instant};
        let draw = |i: usize| {
            let rect = Rect::from_min_size(pos2(-168., -132.), vec2(820., 696. + (i % 32) as f32));
            black_box(mesh(black_box(rect), black_box((i % 101) as f32 / 100.)));
        };
        for i in 0..5000 {
            draw(i);
        }
        for round in 0..5 {
            let start = Instant::now();
            for i in 0..20000 {
                draw(i);
            }
            println!(
                "shade round={round} ns/mesh={:.1}",
                start.elapsed().as_nanos() as f64 / 20000.
            );
        }
    }
}
