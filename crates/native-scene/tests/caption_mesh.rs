use danmaku_native_scene::{Layout, Scene, paint_caption};
use egui::{Color32, FontId, Pos2, Rect, Shape, vec2};
#[test]
fn one_cached_galley_is_mirrored_on_the_other_side_of_the_horizon() {
    let ctx = egui::Context::default();
    let r = Rect::from_min_size(Pos2::ZERO, vec2(1040., 740.));
    let layout = Layout::new(r, false);
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(r),
            ..Default::default()
        },
        |ui| {
            let p = ui.painter();
            let g = p.layout(
                "A B".into(),
                FontId::proportional(48.),
                Color32::WHITE,
                480.,
            );
            paint_caption(
                p,
                &layout,
                Scene {
                    night: true,
                    reduced_motion: true,
                    ..Default::default()
                },
                &g,
                Some(1. / 3.),
                None,
            );
        },
    );
    // Headless mesh test has no GPU texture sink. Tessellation still checks UVs.
    assert!(!out.textures_delta.set.is_empty());
    out.textures_delta.clear();
    let pieces: Vec<_> = out
        .shapes
        .iter()
        .filter_map(|c| match &c.shape {
            Shape::Text(t) => Some(t),
            _ => None,
        })
        .collect();
    assert_eq!(pieces.len(), 2);
    let upper = pieces[0];
    let lower = pieces[1];
    let a = &upper.galley.rows[0].visuals.mesh;
    let b = &lower.galley.rows[0].visuals.mesh;
    assert!(a.is_valid() && b.is_valid());
    assert!(b.vertices.len() > a.vertices.len()); // reflection really was sliced for striping
    assert!(
        a.vertices
            .iter()
            .all(|v| v.pos.y + upper.pos.y < layout.horizon_y)
    );
    assert!(
        b.vertices
            .iter()
            .all(|v| v.pos.y + lower.pos.y > layout.horizon_y)
    );
    let alpha: Vec<_> = a.vertices.iter().map(|v| v.color.a()).collect();
    assert!(alpha.contains(&255) && alpha.contains(&107)); // lit A, unlit B
    assert_eq!(upper.galley.job.text, lower.galley.job.text);
    let tex = ctx.tessellate(out.shapes, out.pixels_per_point);
    assert!(!tex.is_empty());
}

#[test]
fn caption_requests_real_variable_weight() {
    let ctx = egui::Context::default();
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        let g = danmaku_native_scene::layout_caption(
            ui.painter(),
            "Nine words",
            1040.,
            620.,
            egui::FontFamily::Proportional,
        );
        assert_eq!(
            g.job.sections[0].format.coords,
            egui::epaint::text::VariationCoords::new([("wght", 700.)])
        );
    });
    out.textures_delta.clear();
}
