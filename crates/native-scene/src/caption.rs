//! Mirror the same glyph atlas quads as the surface. No second shaping pass,
//! no mirrored string, no raster upload and no message-fed textures or markup.
use crate::{Layout, Scene, rgb};
use egui::epaint::Vertex;
use egui::{Color32, Galley, Mesh, Painter, Pos2, Rect, pos2};
use std::sync::Arc;
use unicode_segmentation::UnicodeSegmentation;

fn clusters(text: &str) -> Vec<usize> {
    let mut indices = Vec::new();
    for (idx, cluster) in text.graphemes(true).enumerate() {
        indices.extend(std::iter::repeat_n(idx, cluster.chars().count()));
    }
    indices
}
fn append_paragraph(map: &mut Vec<usize>, offset: &mut usize, text: &str) {
    let sub = clusters(text);
    let count = sub.last().map_or(0, |n| n + 1);
    map.extend(sub.into_iter().map(|i| *offset + i));
    *offset += count;
}
fn reveal(index: usize, age: Option<f32>) -> f32 {
    let Some(age) = age.filter(|v| v.is_finite()) else {
        return 1.;
    };
    let t = ((age - index as f32 * 0.16) / 0.9).clamp(0., 1.);
    // cubic-bezier(.2,.8,.2,1), solve x(t) with four Newton steps.
    let mut u = t;
    for _ in 0..4 {
        let a = 1. - u;
        let x = 0.6 * a * a * u + 0.6 * a * u * u + u * u * u;
        u = (u - (x - t) / (0.6 * a * a + 2.4 * u * u)).clamp(0., 1.);
    }
    let a = 1. - u;
    2.4 * a * a * u + 3. * a * u * u + u * u * u
}
fn point_between(a: Pos2, b: Pos2, t: f32) -> Pos2 {
    a + (b - a) * t
}
// Equal-weight samples of a Gaussian glyph shadow in logical pixels.
// CSS maps the 30px shadow blur radius to a 15px standard deviation.
fn glow_offsets() -> &'static [egui::Vec2; 48] {
    static OFFSETS: std::sync::OnceLock<[egui::Vec2; 48]> = std::sync::OnceLock::new();
    OFFSETS.get_or_init(|| {
        std::array::from_fn(|i| {
            let radius = 15. * (-2. * ((i as f32 + 0.5) / 48.).ln()).sqrt();
            let (y, x) = (i as f32 * 2.399_963_1).sin_cos();
            egui::vec2(x, y) * radius
        })
    })
}
fn horizontal(v: Vertex, w: Vertex, t: f32) -> Vertex {
    Vertex {
        pos: point_between(v.pos, w.pos, t),
        uv: point_between(v.uv, w.uv, t),
        color: v.color,
    }
}
fn glyph_quad(m: &mut Mesh, quad: [Vertex; 4]) {
    let k = m.vertices.len() as u32;
    m.vertices.extend(quad);
    m.indices.extend([k, k + 1, k + 2, k + 2, k + 1, k + 3]);
}
/// The host owns layout and the semantic identity of a phrase. Reuse its galley while
/// font, DPI, width and text are unchanged. max_rows=3 belongs on the layout job.
/// None = no verified playback clock / no entrance animation, respectively.
/// Pass the window-session presentation age only for a genuinely new, visible phrase.
pub fn paint_caption(
    painter: &Painter,
    layout: &Layout,
    scene: Scene,
    galley: &Arc<Galley>,
    matched_progress: Option<f32>,
    entrance_age: Option<f32>,
) {
    paint_lines(
        painter,
        layout,
        scene,
        galley,
        matched_progress,
        entrance_age,
        false,
    );
}

pub fn paint_waiting(painter: &Painter, layout: &Layout, scene: Scene, galley: &Arc<Galley>) {
    paint_lines(painter, layout, scene, galley, None, None, true);
}

fn paint_lines(
    painter: &Painter,
    layout: &Layout,
    scene: Scene,
    galley: &Arc<Galley>,
    matched_progress: Option<f32>,
    entrance_age: Option<f32>,
    waiting: bool,
) {
    if scene.deep || galley.is_empty() {
        return;
    }
    let used = galley.rows.len().min(3);
    if used == 0 {
        return;
    }
    // Use the visible shaped sequence. Whitespace/combining marks remain part of a
    // grapheme, not a separate letter to light on each edge of the horizon.
    let mut map = Vec::new();
    let mut paragraph = String::new();
    let mut offset = 0usize;
    for (i, row) in galley.rows.iter().take(used).enumerate() {
        paragraph.extend(row.glyphs.iter().map(|g| g.chr));
        if row.ends_with_newline || i + 1 == used {
            append_paragraph(&mut map, &mut offset, &paragraph);
            paragraph.clear();
        }
    }
    let count = map.last().map_or(0, |v| v + 1);
    let lit = matched_progress
        .filter(|r| r.is_finite())
        .map_or(count, |r| (r.clamp(0., 1.) * count as f32).ceil() as usize);
    let height = galley.rows[used - 1].rect().bottom();
    let frequency = crate::caption_ripple::frequency(scene.elapsed_secs);
    for (glow, mirror) in [(true, false), (false, false), (false, true)] {
        // CSS gives the current article a 68px minimum height. Its independent
        // reflection has only the actual line height and bottom padding.
        let block = if waiting && !mirror {
            height.max(68.)
        } else {
            height
        };
        // Account for the vertical baseline difference in the bundled text atlas.
        let padding = if mirror { 18. } else { 19. };
        let top_pos = pos2(layout.caption_left, layout.horizon_y - padding - block);
        let field_h = (layout.horizon_y - top_pos.y).max(1.);
        // Leave UVs in texels: egui resolves them at end-of-frame, after any
        // other window widgets grew the shared font atlas.
        let mut shaped = (**galley).clone();
        shaped.rows.truncate(used);
        shaped.num_vertices = 0;
        shaped.num_indices = 0;
        shaped.mesh_bounds = Rect::NOTHING;
        let mut n = 0usize;
        for (row_index, (row, source)) in shaped.rows.iter_mut().zip(&galley.rows).enumerate() {
            let mut mesh = Mesh::with_texture(source.visuals.mesh.texture_id);
            // The CSS line box retains fractional baselines. Account for the
            // atlas pixel center and subpixel line advance on multi-line text.
            let mut shift = source.pos.to_vec2();
            if !mirror && !waiting {
                shift.y += (0.5 + row_index as f32 * 0.5) / painter.pixels_per_point();
            }
            for glyph in &source.glyphs {
                let cluster = map[n];
                n += 1;
                if glyph.uv_rect.is_nothing() {
                    continue;
                }
                let first = glyph.first_vertex as usize;
                let Some(v) = source.visuals.mesh.vertices.get(first..first + 4) else {
                    continue;
                };
                let entrance = if scene.reduced_motion {
                    1.
                } else {
                    reveal(cluster, entrance_age)
                };
                if entrance <= 0. {
                    continue;
                }
                let read = cluster < lit;
                let ink = if mirror {
                    if !read {
                        0xffe6f0
                    } else if scene.night {
                        0xf5f2f8
                    } else {
                        0xf8f4fc
                    }
                } else if scene.night {
                    0xf5f2f8
                } else {
                    0x2a2340
                };
                let color_alpha = entrance
                    * if waiting {
                        if scene.night {
                            0.66
                        } else if mirror {
                            0.8
                        } else {
                            0.72
                        }
                    } else {
                        1.
                    }
                    * if read {
                        1.
                    } else if mirror {
                        0.28
                    } else if scene.night {
                        0.42
                    } else {
                        0.52
                    };
                let transform = |mut vert: Vertex, band: f32| {
                    vert.pos += shift;
                    if mirror {
                        let depth = field_h - vert.pos.y;
                        let fade = (1. - depth / (0.92 * field_h)).clamp(0., 1.) * 0.62;
                        let offset = if scene.reduced_motion {
                            egui::Vec2::ZERO
                        } else {
                            crate::caption_ripple::offset(vert.pos.to_vec2(), frequency)
                        };
                        vert.pos = pos2(vert.pos.x + offset.x, field_h + (depth - offset.y) * 0.78);
                        let alpha = color_alpha * fade * band;
                        vert.color = rgb(
                            ink,
                            if scene.reduced_motion {
                                alpha
                            } else {
                                1. - (1. - alpha).sqrt().sqrt()
                            },
                        );
                    } else {
                        vert.pos.y += 10. * (1. - entrance);
                        vert.color = rgb(ink, color_alpha);
                    }
                    vert
                };
                if mirror {
                    let height = v[2].pos.y - v[0].pos.y;
                    if height <= 0. {
                        continue;
                    }
                    // Split on the CSS 3px/2px stripe boundaries; each pair
                    // interpolates both atlas UVs and any italic x shear.
                    let mut y = v[0].pos.y;
                    let bottom = v[2].pos.y;
                    while y < bottom {
                        let phase = (field_h - shift.y - y).rem_euclid(5.);
                        let (step, alpha) = if phase < 0.0001 {
                            (2., 0.4)
                        } else if phase <= 3. {
                            (phase, 1.)
                        } else {
                            (phase - 3., 0.4)
                        };
                        let next = (y + step.max(0.001)).min(bottom);
                        let f = (y - v[0].pos.y) / height;
                        let g = (next - v[0].pos.y) / height;
                        let quad = [
                            transform(horizontal(v[0], v[2], f), alpha),
                            transform(horizontal(v[1], v[3], f), alpha),
                            transform(horizontal(v[0], v[2], g), alpha),
                            transform(horizontal(v[1], v[3], g), alpha),
                        ];
                        if scene.reduced_motion {
                            glyph_quad(&mut mesh, quad);
                        } else {
                            // Four bilinear taps match the .6px spread before scaleY(-.78).
                            for dx in [-0.6, 0.6] {
                                for dy in [-0.6, 0.6] {
                                    glyph_quad(
                                        &mut mesh,
                                        quad.map(|mut v| {
                                            v.pos += egui::vec2(dx, dy * 0.78);
                                            v
                                        }),
                                    );
                                }
                            }
                        }
                        y = next;
                    }
                } else {
                    let quad = [
                        transform(v[0], 1.),
                        transform(v[1], 1.),
                        transform(v[2], 1.),
                        transform(v[3], 1.),
                    ];
                    if glow {
                        let (tint, opacity) = if scene.night {
                            (0xffdcec, 0.30)
                        } else {
                            (0xfff0f6, 0.45)
                        };
                        let taps = glow_offsets();
                        // Distribute fractional alpha across taps: rounding every
                        // faint shadow sample up to one makes entering letters flash.
                        let total = opacity * entrance * 255.;
                        for (i, &offset) in taps.iter().enumerate() {
                            let cumulative =
                                |n: usize| (total * n as f32 / taps.len() as f32).round();
                            let color = rgb(tint, (cumulative(i + 1) - cumulative(i)) / 255.);
                            if color.a() != 0 {
                                glyph_quad(
                                    &mut mesh,
                                    quad.map(|mut v| {
                                        v.pos += offset;
                                        v.color = color;
                                        v
                                    }),
                                );
                            }
                        }
                        continue;
                    }
                    let sigma = 10. * (1. - entrance);
                    if sigma < 0.5 / painter.pixels_per_point() {
                        glyph_quad(&mut mesh, quad);
                    } else {
                        // The 5x5 binomial footprint approximates CSS blur without
                        // a framebuffer. Only the entering letters need extra quads.
                        const KERNEL: [f32; 5] = [1. / 16., 4. / 16., 6. / 16., 4. / 16., 1. / 16.];
                        for (y, wy) in KERNEL.iter().enumerate() {
                            for (x, wx) in KERNEL.iter().enumerate() {
                                let offset = egui::vec2(x as f32 - 2., y as f32 - 2.) * sigma;
                                let alpha = color_alpha * wx * wy;
                                let color = rgb(ink, alpha);
                                if color.a() == 0 {
                                    continue;
                                }
                                glyph_quad(
                                    &mut mesh,
                                    quad.map(|mut v| {
                                        v.pos += offset;
                                        v.color = color;
                                        v
                                    }),
                                );
                            }
                        }
                    }
                }
            }
            shaped.num_vertices += mesh.vertices.len();
            shaped.num_indices += mesh.indices.len();
            row.pos = Pos2::ZERO;
            let row = Arc::make_mut(&mut row.row);
            row.visuals.mesh_bounds = mesh.calc_bounds();
            row.visuals.glyph_vertex_range = 0..mesh.vertices.len();
            row.visuals.glyph_index_start = 0;
            shaped.mesh_bounds = shaped.mesh_bounds.union(row.visuals.mesh_bounds);
            row.visuals.mesh = mesh;
        }
        if shaped.num_vertices == 0 {
            continue;
        }
        shaped.rect = shaped.mesh_bounds;
        let clip = Rect::from_min_max(
            pos2(
                layout.caption_left - if glow { 48. } else { 5. },
                if mirror {
                    layout.horizon_y
                } else {
                    top_pos.y - if glow { 48. } else { 2. }
                },
            ),
            pos2(
                layout.caption_left + layout.caption_width + if glow { 48. } else { 5. },
                if mirror {
                    layout.horizon_y + field_h
                } else {
                    layout.horizon_y
                },
            ),
        );
        painter
            .with_clip_rect(clip)
            .galley(top_pos, Arc::new(shaped), Color32::WHITE);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hard_break_cannot_join_two_graphemes() {
        let mut map = Vec::new();
        let mut offset = 0;
        append_paragraph(&mut map, &mut offset, "e");
        append_paragraph(&mut map, &mut offset, "́");
        assert_eq!(map, [0, 1]);
        assert_eq!(clusters("é"), [0, 0]);
    }
    #[test]
    fn complex_clusters_do_not_light_one_scalar_at_a_time() {
        assert_eq!(clusters("湖e\u{301}👩‍💻🇨🇳"), [0, 1, 1, 2, 2, 2, 3, 3]);
    }
    #[test]
    fn entrance_only_for_new_presentation() {
        assert_eq!(reveal(17, None), 1.);
        assert_eq!(reveal(1, Some(0.12)), 0.);
        assert_eq!(reveal(0, Some(0.9)), 1.);
        assert!(reveal(0, Some(0.5)) > 0.5);
    }
}
