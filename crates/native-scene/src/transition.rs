//! Transient sky reveal only. No retained screen or texture and no work after
//! completion. Use paint() for normal frames, and don't wake hidden windows.
use crate::{Layout, Scene, build, circle, paint};
use egui::epaint::Vertex;
use egui::{Mesh, Painter, Pos2, Rect, Shape};

fn tween(x: f32) -> f32 {
    // CSS cubic-bezier(.4,0,.2,1) solves x(t), then y(t).
    let mut t = x.clamp(0., 1.);
    for _ in 0..4 {
        let a = 1. - t;
        let xx = 1.2 * a * a * t + 0.6 * a * t * t + t * t * t;
        let dx = 1.2 * a * a - 1.2 * a * t + 2.4 * t * t;
        t = (t - (xx - x) / dx).clamp(0., 1.);
    }
    t * t * (3. - 2. * t)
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
fn reveal_mesh(src: &Mesh, center: Pos2, rad: f32) -> Mesh {
    let mut out = Mesh::default();
    if rad <= 0. {
        return out;
    }
    let rim = Rect::from_center_size(center, egui::Vec2::splat(rad * 2.));
    let circle = circle();
    let in2 = (rad * (std::f32::consts::PI / circle.len() as f32).cos()).powi(2);
    let inside = |p: Pos2| (p - center).length_sq() <= in2;
    let mut old = Vec::with_capacity(circle.len() + 3);
    let mut new = Vec::with_capacity(circle.len() + 3);
    for tri in src.triangles() {
        let a = src.vertices[tri[0] as usize];
        let b = src.vertices[tri[1] as usize];
        let c = src.vertices[tri[2] as usize];
        // Whole triangles are frequent; only geometry crossing the moving rim
        // is actually polygon-clipped against its 48 bounding half-planes.
        if [a, b, c].iter().all(|v| inside(v.pos)) {
            append(&mut out, &[a, b, c]);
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
/// 950ms circle expanding to 160vmax from the clicked body. The shell supplies
/// the real elapsed transition time; always skip animation for reduced motion.
pub fn paint_theme_transition(
    p: &Painter,
    r: Rect,
    from: Scene,
    to: Scene,
    origin: Pos2,
    age_secs: f32,
) -> Layout {
    if !age_secs.is_finite() || age_secs >= 0.95 || to.reduced_motion || from.night == to.night {
        return paint(p, r, to);
    }
    let layout = paint(p, r, from);
    if age_secs > 0. && r.is_finite() && r.is_positive() && origin.is_finite() {
        let radius = r.width().max(r.height()) * 1.6 * tween(age_secs / 0.95);
        let dst = build(r, Layout::new(r, to.deep), to);
        let masked = reveal_mesh(&dst, origin, radius);
        if !masked.indices.is_empty() {
            p.with_clip_rect(r).add(Shape::mesh(masked));
        }
    }
    layout
}
#[cfg(test)]
mod tests {
    use super::*;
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
