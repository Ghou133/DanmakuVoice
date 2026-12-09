//! Transient lake reveal. No retained framebuffer or texture and no work after
//! completion. Use paint() for normal frames, and don't wake hidden windows.
use crate::{Layout, Scene, build, build_scenery, circle, orb_mesh, paint};
use egui::epaint::Vertex;
use egui::{Mesh, Painter, Pos2, Rect, Shape};

pub const ORB_TRANSITION: std::time::Duration = std::time::Duration::from_millis(1220);

// Invert the CSS timing curve. Bisection also handles the flat endpoint
// of the setting orb's (.5,0,.75,0) easing.
fn bezier(x: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    if x <= 0. || x >= 1. {
        return x.clamp(0., 1.);
    }
    let curve = |t: f32, a: f32, b: f32| {
        let u = 1. - t;
        3. * u * t * (u * a + t * b) + t * t * t
    };
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..18 {
        let t = (lo + hi) * 0.5;
        if curve(t, x1, x2) < x {
            lo = t;
        } else {
            hi = t;
        }
    }
    curve((lo + hi) * 0.5, y1, y2)
}

fn append_transition_orb(mesh: &mut Mesh, layout: Layout, scene: Scene, down: f32, opacity: f32) {
    if opacity <= 0. {
        return;
    }
    let start = mesh.vertices.len();
    orb_mesh(mesh, layout, scene, true);
    let center = layout.orb.center();
    for vertex in &mut mesh.vertices[start..] {
        vertex.pos =
            center + (vertex.pos - center) * (1. - 0.08 * down) + egui::vec2(0., 72. * down);
        vertex.color = vertex.color.gamma_multiply(opacity);
    }
}

fn lerp(a: Vertex, b: Vertex, t: f32) -> Vertex {
    Vertex {
        pos: a.pos + (b.pos - a.pos) * t,
        uv: a.uv + (b.uv - a.uv) * t,
        color: a.color.lerp_to_gamma(b.color, t),
    }
}
fn append(out: &mut Mesh, polygon: &[Vertex]) {
    if polygon.len() < 3 {
        return;
    }
    let k = out.vertices.len() as u32;
    out.vertices.extend_from_slice(polygon);
    for n in 1..polygon.len() as u32 - 1 {
        out.indices.extend([k, k + n, k + n + 1]);
    }
}
// Conservative interior of the actual polygon, not its larger bounding circle.
fn inradius_squared(rad: f32) -> f32 {
    (rad * (std::f32::consts::PI / circle().len() as f32).cos()).powi(2)
}
fn covers_window(r: Rect, center: Pos2, rad: f32) -> bool {
    // The farthest rectangle corner has the farthest x AND y difference.
    // A convex polygon containing all four corners contains the clipped window.
    let dx = (center.x - r.left())
        .abs()
        .max((center.x - r.right()).abs());
    let dy = (center.y - r.top())
        .abs()
        .max((center.y - r.bottom()).abs());
    dx * dx + dy * dy <= inradius_squared(rad)
}

fn reveal_mesh(src: &Mesh, center: Pos2, rad: f32) -> Mesh {
    let mut out = Mesh::with_texture(src.texture_id);
    if rad <= 0. {
        return out;
    }
    let rim = Rect::from_center_size(center, egui::Vec2::splat(rad * 2.));
    let circle = circle();
    let in2 = inradius_squared(rad);
    let inside = |p: Pos2| (p - center).length_sq() <= in2;
    let mut old = Vec::with_capacity(circle.len() + 3);
    let mut new = Vec::with_capacity(circle.len() + 3);
    // Interior triangles keep the original index sharing. Avoid even allocating
    // the index map while a tiny reveal contains no complete source triangles.
    let mut remap = Vec::<u32>::new();
    for tri in src.triangles() {
        let a = src.vertices[tri[0] as usize];
        let b = src.vertices[tri[1] as usize];
        let c = src.vertices[tri[2] as usize];
        // Whole triangles are frequent; only geometry crossing the moving rim
        // is actually polygon-clipped against its 48 bounding half-planes.
        if [a, b, c].iter().all(|v| inside(v.pos)) {
            if remap.is_empty() {
                remap.resize(src.vertices.len(), u32::MAX);
            }
            for (i, vertex) in tri.into_iter().zip([a, b, c]) {
                let slot = &mut remap[i as usize];
                if *slot == u32::MAX {
                    *slot = out.vertices.len() as u32;
                    out.vertices.push(vertex);
                }
                out.indices.push(*slot);
            }
            continue;
        }
        let mut bb = Rect::from_two_pos(a.pos, b.pos);
        bb.extend_with(c.pos);
        if !bb.intersects(rim) {
            continue;
        }
        old.clear();
        old.extend([a, b, c]);
        for i in 0..circle.len() {
            if old.is_empty() {
                break;
            }
            new.clear();
            let u = circle[i];
            let v = circle[(i + 1) % circle.len()];
            let edge = v - u;
            let plane = |p: Pos2| {
                let n = (p - center) - u * rad;
                edge.x * n.y - edge.y * n.x
            };
            let mut prev = *old.last().unwrap();
            let mut pv = plane(prev.pos);
            for &cur in &old {
                let cv = plane(cur.pos);
                if (pv < 0.) != (cv < 0.) {
                    new.push(lerp(prev, cur, pv / (pv - cv)));
                }
                if cv >= 0. {
                    new.push(cur)
                }
                prev = cur;
                pv = cv;
            }
            std::mem::swap(&mut old, &mut new);
        }
        append(&mut out, &old);
    }
    out
}
/// Paint commands for the surface at the instant the orb was clicked. Only
/// the root UI layer participates; child windows keep their own lifetimes.
pub struct LakeForeground {
    shapes: Vec<egui::epaint::ClippedShape>,
    window: Rect,
    dpi: f32,
}

impl LakeForeground {
    pub fn mark(p: &Painter) -> usize {
        p.ctx()
            .graphics(|g| g.get(p.layer_id()).map_or(0, |list| list.next_idx().0))
    }

    pub fn capture(p: &Painter, first: usize, window: Rect) -> Self {
        let shapes = p.ctx().graphics(|g| {
            g.get(p.layer_id())
                .into_iter()
                .flat_map(|list| list.all_entries().skip(first))
                .cloned()
                .collect()
        });
        Self {
            shapes,
            window,
            dpi: p.pixels_per_point(),
        }
    }

    pub fn matches(&self, p: &Painter, window: Rect) -> bool {
        self.window == window && self.dpi == p.pixels_per_point()
    }

    /// Whole shapes keep their original atlas handling. Only shapes on the
    /// moving edge need tessellation and interpolation of texture coordinates.
    pub fn clip_destination(&self, p: &Painter, first: usize, origin: Pos2, age: f32) {
        let radius = reveal_radius(self.window, age);
        if covers_window(self.window, origin, radius) {
            return;
        }
        let ctx = p.ctx();
        let changes = ctx.graphics(|g| {
            g.get(p.layer_id())
                .into_iter()
                .flat_map(|list| {
                    list.all_entries()
                        .enumerate()
                        .skip(first)
                        .filter_map(|(i, entry)| {
                            let bounds = entry
                                .clip_rect
                                .intersect(entry.shape.visual_bounding_rect());
                            (bounds.is_positive() && !covers_window(bounds, origin, radius))
                                .then(|| (i, bounds, entry.clone()))
                        })
                })
                .collect::<Vec<_>>()
        });
        for (index, bounds, entry) in changes {
            let clip = entry.clip_rect;
            let shape = if bounds.distance_to_pos(origin) >= radius {
                Shape::Noop
            } else {
                Shape::Vec(
                    ctx.tessellate(vec![entry], self.dpi)
                        .into_iter()
                        .filter_map(|piece| {
                            if let egui::epaint::Primitive::Mesh(mesh) = piece.primitive {
                                Some(Shape::mesh(reveal_mesh(&mesh, origin, radius)))
                            } else {
                                None
                            }
                        })
                        .collect(),
                )
            };
            ctx.graphics_mut(|g| {
                g.entry(p.layer_id())
                    .set(egui::layers::ShapeIdx(index), clip, shape)
            });
        }
    }
}

fn reveal_radius(window: Rect, age: f32) -> f32 {
    window.width().max(window.height()) * 1.6 * bezier(age / 0.95, 0.4, 0., 0.2, 1.)
}

/// The 950ms root reveal and the orb-centered set/rise (ending at 1220ms) use
/// the supplied transition age. Reduced motion immediately paints the destination.
pub fn paint_theme_transition(
    p: &Painter,
    r: Rect,
    from: Scene,
    to: Scene,
    origin: Pos2,
    age_secs: f32,
) -> Layout {
    paint_lake_transition(p, r, from, to, origin, age_secs, None)
}

pub fn paint_lake_transition(
    p: &Painter,
    r: Rect,
    from: Scene,
    to: Scene,
    origin: Pos2,
    age_secs: f32,
    foreground: Option<&LakeForeground>,
) -> Layout {
    let layout = Layout::new(r, to.deep);
    // Only the celestial button is a named snapshot in the legacy app.
    let named_orb = !to.deep && !from.deep && origin.distance(layout.orb.center()) < 0.01;
    let end = if named_orb {
        ORB_TRANSITION.as_secs_f32()
    } else {
        0.95
    };
    if !age_secs.is_finite() || age_secs >= end || to.reduced_motion || from.night == to.night {
        return paint(p, r, to);
    }
    if (age_secs <= 0. && foreground.is_none())
        || !origin.is_finite()
        || !r.is_finite()
        || !r.is_positive()
    {
        return paint(p, r, from);
    }
    let p = p.with_clip_rect(r);
    let make = if named_orb { build_scenery } else { build };
    let radius = reveal_radius(r, age_secs);
    let covered = covers_window(r, origin, radius);
    if !named_orb || !covered {
        p.add(Shape::mesh(make(r, Layout::new(r, from.deep), from)));
        if let Some(source) = foreground {
            for entry in &source.shapes {
                p.with_clip_rect(entry.clip_rect).add(entry.shape.clone());
            }
        }
    }
    {
        let dst = make(r, layout, to);
        // We still paint over the same base and use the same scissor. Geometry
        // beyond the window cannot affect the frame; no clipping is needed
        // once the inscribed reveal entirely covers the window.
        let masked = if covered {
            dst
        } else {
            reveal_mesh(&dst, origin, radius)
        };
        if !masked.indices.is_empty() {
            p.add(Shape::mesh(masked));
        }
    }
    if named_orb {
        let setting = |v| bezier(v, 0.5, 0., 0.75, 0.);
        let down = setting(age_secs / 0.5);
        let opacity = if age_secs < 0.3 {
            1. - 0.45 * setting(age_secs / 0.3)
        } else {
            0.55 * (1. - setting((age_secs - 0.3) / 0.2))
        };
        let rise = bezier((age_secs - 0.42) / 0.8, 0.2, 0.75, 0.3, 1.);
        let mut bodies = Mesh::default();
        append_transition_orb(&mut bodies, layout, from, down, opacity);
        append_transition_orb(&mut bodies, layout, to, 1. - rise, rise);
        p.add(Shape::mesh(bodies));
    }
    layout
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn full_reveal_rejects_bounding_circle_false_positives_and_respects_offset() {
        // Point the farthest corner between two polygon vertices. A test
        // against the outer circle alone would reveal a sliver too soon.
        let origin = egui::pos2(40., 20.);
        let angle = std::f32::consts::PI / circle().len() as f32;
        let r = Rect::from_min_size(origin, egui::vec2(100., 100. * angle.tan()));
        let corner_radius = (r.max - origin).length();
        assert!(!covers_window(r, origin, corner_radius));
        assert!(covers_window(r, origin, corner_radius + 1.));
        assert!(!covers_window(
            r,
            origin - egui::vec2(30., 0.),
            corner_radius + 1.
        ));
    }

    #[test]
    fn inside_triangles_keep_shared_vertices_and_original_draw_order() {
        let mut m = Mesh::default();
        m.add_colored_rect(
            Rect::from_min_max(egui::pos2(-3., -3.), egui::pos2(3., 3.)),
            egui::Color32::WHITE,
        );
        let out = reveal_mesh(&m, egui::Pos2::ZERO, 6.);
        assert_eq!(
            out.vertices.len(),
            m.vertices.len(),
            "do not expand indexed quads"
        );
        for (a, b) in m.triangles().zip(out.triangles()) {
            assert_eq!(
                a.map(|i| m.vertices[i as usize]),
                b.map(|i| out.vertices[i as usize])
            );
        }
        assert_eq!(out.indices.len(), m.indices.len());
    }

    #[test]
    fn clipped_triangles_never_escape_reveal() {
        let mut m = Mesh::default();
        m.add_colored_rect(
            Rect::from_min_max(egui::pos2(-100., -100.), egui::pos2(100., 100.)),
            egui::Color32::WHITE,
        );
        let c = egui::pos2(2., 1.);
        let a = reveal_mesh(&m, c, 10.);
        assert!(a.is_valid() && !a.is_empty());
        assert!(a.vertices.iter().all(|v| (v.pos - c).length() <= 10.001));
        assert!(reveal_mesh(&m, c, 0.).is_empty());
    }
}
