//! Geometry for the shadow behind the overlay, shared by preview and capture.
use eframe::egui::{self, Color32, Rect};

pub(super) fn mesh(shade: Rect, vignette: f32) -> egui::Mesh {
    const STEPS: usize = 48;
    const STRIDE: usize = STEPS + 1;
    // Keep the original TAU endpoint. Its sine is not exactly zero.
    static DIRECTIONS: std::sync::OnceLock<[egui::Vec2; STRIDE]> = std::sync::OnceLock::new();
    let directions = DIRECTIONS.get_or_init(|| {
        std::array::from_fn(|i| egui::Vec2::angled(std::f32::consts::TAU * i as f32 / STEPS as f32))
    });
    let mut mesh = egui::Mesh::default();
    mesh.vertices.reserve_exact(1 + 3 * STRIDE);
    mesh.indices.reserve_exact(5 * STEPS * 3);
    let boost = ((vignette - 0.6) / 0.4).clamp(0., 1.);
    let tone =
        |opacity: f32| Color32::from_rgba_unmultiplied(8, 7, 13, (255. * opacity).round() as u8);
    let center = shade.center();
    let size = shade.size();
    mesh.colored_vertex(center, tone(0.86 * vignette));
    for (ring, (radius, opacity)) in [
        (0.5, 0.44 * vignette + 0.2 * boost),
        (0.78, 0.12 * vignette + 0.22 * boost),
        (1., 0.),
    ]
    .into_iter()
    .enumerate()
    {
        let color = tone(opacity);
        for (i, dir) in directions.iter().copied().enumerate() {
            mesh.colored_vertex(center + size * dir * (radius * 0.5), color);
            if i == 0 {
                continue;
            }
            let n = (1 + ring * STRIDE + i) as u32;
            if ring == 0 {
                // The other triangle connected two identical center vertices.
                mesh.add_triangle(0, n, n - 1);
            } else {
                let prev = n - STRIDE as u32;
                mesh.add_triangle(prev - 1, prev, n);
                mesh.add_triangle(prev - 1, n, n - 1);
            }
        }
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2};

    fn original(shade: Rect, vignette: f32) -> egui::Mesh {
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

    #[test]
    fn shadow_draws_the_same_ordered_triangles_down_to_each_vertex() {
        fn pixels(mesh: &egui::Mesh) -> Vec<[[u32; 5]; 3]> {
            mesh.triangles()
                .filter_map(|indices| {
                    let points = indices.map(|i| {
                        let v = mesh.vertices[i as usize];
                        [
                            v.pos.x.to_bits(),
                            v.pos.y.to_bits(),
                            v.uv.x.to_bits(),
                            v.uv.y.to_bits(),
                            u32::from_le_bytes(v.color.to_array()),
                        ]
                    });
                    // Only the repeated center has two identical vertices.
                    (points[0] != points[1]).then_some(points)
                })
                .collect()
        }
        for rect in [
            Rect::from_min_size(pos2(-168., -132.), vec2(820., 697.5)),
            Rect::from_min_max(pos2(1136.75, 330.), pos2(2055., 1140.25)),
            Rect::from_min_size(pos2(-13.5, -10.), vec2(154.125, 94.125)),
        ] {
            for amount in [0., 0.01, 0.35, 0.6, 0.61, 0.83, 1.] {
                let expected = pixels(&original(rect, amount));
                let optimized = mesh(rect, amount);
                assert_eq!(optimized.vertices.len(), 148);
                assert_eq!(optimized.indices.len(), 720);
                assert_eq!(expected.len(), 240);
                assert_eq!(pixels(&optimized), expected);
            }
        }
    }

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
