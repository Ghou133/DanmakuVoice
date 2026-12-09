use danmaku_native_scene::{Layout, Scene, paint_caption};
use egui::epaint::Vertex;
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
    assert_eq!(pieces.len(), 3);
    assert!(pieces[0].galley.mesh_bounds.width() > pieces[1].galley.mesh_bounds.width());
    let upper = pieces[1];
    let lower = pieces[2];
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

fn progress_frame(night: bool, progress: Option<f32>) -> [Vec<Vertex>; 2] {
    let ctx = egui::Context::default();
    let r = Rect::from_min_size(Pos2::ZERO, vec2(1040., 740.));
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(r),
            ..Default::default()
        },
        |ui| {
            let p = ui.painter();
            // Distinct glyph atlas cells avoid depending on whitespace,
            // installed OS fonts, or accidental ligatures in the fixture.
            let g = p.layout(
                "ABCDEFGHI".into(),
                FontId::monospace(48.),
                Color32::WHITE,
                500.,
            );
            paint_caption(
                p,
                &Layout::new(r, false),
                Scene {
                    night,
                    reduced_motion: true,
                    ..Default::default()
                },
                &g,
                progress,
                Some(0.), // In reduced motion the phrase is already visible.
            );
        },
    );
    out.textures_delta.clear();
    let meshes: Vec<_> = out
        .shapes
        .iter()
        .filter_map(|entry| match &entry.shape {
            Shape::Text(t) => {
                assert_eq!(t.galley.rows.len(), 1);
                let mesh = &t.galley.rows[0].visuals.mesh;
                assert!(mesh.is_valid());
                Some(mesh.vertices.clone())
            }
            _ => None,
        })
        .collect();
    meshes
        .into_iter()
        .skip(1)
        .collect::<Vec<_>>()
        .try_into()
        .expect("surface and reflection following the shadow")
}

#[test]
fn nine_glyph_progress_changes_the_same_cells_above_and_below_the_horizon() {
    // Legacy's syncLakeReadingProgress (app.js) uses ceil(letters * ratio)
    // for both copies. Its 55% screenshot fixture has 5 lit / 4 unread.
    for night in [false, true] {
        let lit = progress_frame(night, Some(1.));
        let unread = progress_frame(night, Some(0.));
        assert_eq!(lit[0].len(), 9 * 4);
        let atlas_cells: Vec<_> = lit[0]
            .as_chunks::<4>()
            .0
            .iter()
            .map(|cell| Rect::from_two_pos(cell[0].uv, cell[3].uv))
            .collect();
        let mirror_cells: Vec<_> = lit[1]
            .iter()
            .map(|v| {
                atlas_cells
                    .iter()
                    .position(|cell| cell.expand(0.001).contains(v.uv))
                    .expect("reflection reuses the source glyph atlas cells")
            })
            .collect();
        assert!(lit[1].len() > lit[0].len()); // Each mirror glyph has stripes.
        for glyph in 0..9 {
            assert!(
                mirror_cells.iter().enumerate().any(|(vertex, cell)| {
                    *cell == glyph && lit[1][vertex].color != unread[1][vertex].color
                }),
                "mirror glyph {glyph} must have at least one visibly different vertex"
            );
            assert_ne!(lit[0][glyph * 4].color, unread[0][glyph * 4].color);
        }
        for (progress, expected) in [
            (Some(-0.3), 0),
            (Some(0.0001), 1),
            (Some(0.44), 4),
            (Some(0.55), 5),
            (Some(0.56), 6),
            (Some(1.3), 9),
            (None, 9), // No verified clock: no fictitious unread timing.
        ] {
            let frame = progress_frame(night, progress);
            for pass in 0..2 {
                assert_eq!(frame[pass].len(), lit[pass].len());
                for (vertex, actual) in frame[pass].iter().enumerate() {
                    let glyph = if pass == 0 {
                        vertex / 4
                    } else {
                        mirror_cells[vertex]
                    };
                    let reference = if glyph < expected { &lit } else { &unread };
                    // Color changes; atlas coordinates and geometry must not.
                    assert_eq!(
                        *actual, reference[pass][vertex],
                        "night={night}, progress={progress:?}, pass={pass}, glyph={glyph}"
                    );
                }
            }
        }
    }
}

#[test]
fn arriving_glyph_softens_only_on_the_surface_and_reduced_motion_settles_immediately() {
    fn frame(age: f32, reduced: bool) -> [Vec<Vertex>; 2] {
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(Default::default(), |ui| {
            let p = ui.painter();
            let g = p.layout("A".into(), FontId::proportional(48.), Color32::WHITE, 480.);
            paint_caption(
                p,
                &Layout::new(ui.max_rect(), false),
                Scene {
                    reduced_motion: reduced,
                    elapsed_secs: age as f64,
                    ..Default::default()
                },
                &g,
                None,
                Some(age),
            );
        });
        out.textures_delta.clear();
        out.shapes
            .into_iter()
            .filter_map(|s| match s.shape {
                Shape::Text(t) => Some(t.galley.rows[0].visuals.mesh.vertices.clone()),
                _ => None,
            })
            .skip(1) // surface and reflection following the shadow
            .collect::<Vec<_>>()
            .try_into()
            .expect("two caption passes")
    }
    let early = frame(0.10, false);
    let done = frame(2., false);
    assert!(early[0].len() > 4 && early[0].len() <= 25 * 4);
    assert_eq!(done[0].len(), 4);
    assert_eq!(early[1].len(), done[1].len());
    // Compare a complete cycle of the SVG frequency sweep independently
    // of the now-finished entrance.
    assert_eq!(frame(2., false), frame(8., false));
    assert_ne!(done[1], frame(5., false)[1]);
    assert_eq!(frame(0.10, true), frame(2., true));
}
