//! Sample the legacy lake theme-reveal timeline with no window or GPU.
//! These are coverage tests on the actual epaint triangles, not screenshots.

use danmaku_native_scene::{Scene, paint, paint_theme_transition};
use egui::{Context, Mesh, Painter, Pos2, RawInput, Rect, Shape, pos2, vec2};
use std::sync::Arc;

fn draw(draw_scene: impl Fn(&Painter, Rect)) -> Vec<Arc<Mesh>> {
    let ctx = Context::default();
    let rect = Rect::from_min_size(Pos2::ZERO, vec2(1040., 740.));
    let mut frame = ctx.run_ui(
        RawInput {
            screen_rect: Some(rect),
            ..Default::default()
        },
        |ui| draw_scene(ui.painter(), rect),
    );
    frame.textures_delta.clear(); // No texture sink in an epaint geometry test.
    frame
        .shapes
        .into_iter()
        .filter_map(|entry| match entry.shape {
            Shape::Mesh(mesh) => {
                assert_eq!(entry.clip_rect, rect, "reveal must stay inside the app");
                assert!(mesh.is_valid());
                Some(mesh)
            }
            _ => None,
        })
        .collect()
}

fn scene(scene: Scene) -> Vec<Arc<Mesh>> {
    draw(|p, r| {
        paint(p, r, scene);
    })
}

fn transition(from: Scene, to: Scene, origin: Pos2, age_ms: f32) -> Vec<Arc<Mesh>> {
    draw(|p, r| {
        paint_theme_transition(p, r, from, to, origin, age_ms / 1000.);
    })
}

fn covered(mesh: &Mesh, p: Pos2) -> bool {
    fn side(a: Pos2, b: Pos2, point: Pos2) -> f32 {
        let edge = b - a;
        let pos = point - a;
        edge.x * pos.y - edge.y * pos.x
    }
    mesh.triangles().any(|indices| {
        let [a, b, c] = indices.map(|i| mesh.vertices[i as usize].pos);
        let area = side(a, b, c);
        area.abs() > 1e-4
            && [side(a, b, p), side(b, c, p), side(c, a, p)]
                .into_iter()
                .all(|value| value * area >= 0.)
    })
}

#[test]
fn theme_reveal_storyboard_uses_the_click_origin_and_retires_both_directions() {
    // lake.css ::view-transition-new(root) / lake-theme-reveal:
    // 950ms, cubic-bezier(.4,0,.2,1), circle from 0px to 160vmax.
    // Sample well away from the moving boundary so antialiasing and the
    // local polygon approximation do not count as parity failures.
    let origin = pos2(850., 123.);
    let spots = [pos2(838., 130.), pos2(602., 310.), pos2(78., 620.)];
    for night in [false, true] {
        let from = Scene {
            night,
            ..Scene::default()
        };
        let to = Scene {
            night: !night,
            ..from
        };
        let starting = scene(from);
        let target = scene(to);
        assert_ne!(starting, target, "day and night decoration must differ");
        assert!(transition(from, to, origin, 0.) == starting);
        for (ms, visibility) in [
            (100., [true, false, false]),
            (237.5, [true, true, false]),
            (475., [true, true, true]),
        ] {
            let frame = transition(from, to, origin, ms);
            assert_eq!(frame.len(), 2, "{ms}ms still uses base and reveal layers");
            assert!(
                frame[0] == starting[0],
                "source must remain underneath at {ms}ms"
            );
            assert_eq!(
                spots.map(|spot| covered(&frame[1], spot)),
                visibility,
                "coverage at {ms}ms"
            );
        }
        // The click, rather than a hardcoded sun/moon origin, starts the reveal.
        let moved = transition(from, to, spots[2], 100.);
        assert_eq!(
            spots.map(|spot| covered(&moved[1], spot)),
            [false, false, true]
        );
        assert!(transition(from, to, origin, 950.) == target);
        assert!(transition(from, to, origin, 970.) == target);

        let reduced = Scene {
            reduced_motion: true,
            ..to
        };
        let stationary = scene(reduced);
        for ms in [0., 100., 475., 950.] {
            assert!(
                transition(from, reduced, origin, ms) == stationary,
                "reduced motion jumped or retained an overlay at {ms}ms"
            );
        }
    }
}

#[test]
fn once_the_reveal_contains_the_window_use_the_target_mesh_verbatim() {
    let origin = pos2(850., 123.);
    for night in [false, true] {
        let from = Scene {
            night,
            ..Default::default()
        };
        let to = Scene {
            night: !night,
            ..from
        };
        let partial = transition(from, to, origin, 237.5);
        let full = transition(from, to, origin, 800.);
        let target = scene(to);
        eprintln!(
            "night={night}: partial={} full={} target={}",
            partial[1].vertices.len(),
            full[1].vertices.len(),
            target[0].vertices.len()
        );
        assert_eq!(full.len(), 2);
        assert!(
            full[1] == target[0],
            "the fully revealed frame need not reclip or expand any geometry"
        );
    }
}

#[test]
fn named_orb_sets_and_rises_outside_the_root_reveal() {
    let origin = pos2(790., 206.);
    let from = Scene {
        night: true,
        ..Default::default()
    };
    let to = Scene {
        night: false,
        ..from
    };
    let orbit = |ms| transition(from, to, origin, ms).pop().unwrap();
    // At 300ms only the setting body remains. At 800ms only the rising
    // body remains. Its halo bounds and the disk share the same center.
    for (ms, dy, alpha) in [(300., 9.36581, 0.55), (800., 6.63243, 0.907883)] {
        let mesh = orbit(ms);
        assert!((mesh.calc_bounds().center().y - origin.y - dy).abs() < 0.015);
        let max_alpha = mesh.vertices.iter().map(|v| v.color.a()).max().unwrap();
        assert!((max_alpha as f32 - alpha * 255.).abs() < 1.);
    }
    assert_eq!(transition(from, to, origin, 1220.), scene(to));
    let reduced = Scene {
        reduced_motion: true,
        ..to
    };
    assert_eq!(transition(from, reduced, origin, 300.), scene(reduced));
}

#[test]
fn orb_reveal_composites_the_old_root_and_clips_textured_destination_content() {
    use danmaku_native_scene::{LakeForeground, paint_lake_transition};
    use egui::{Color32, TextureId};

    let ctx = Context::default();
    let r = Rect::from_min_size(Pos2::ZERO, vec2(1040., 740.));
    let origin = pos2(790., 206.);
    let uv = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
    let id = TextureId::User(7);
    let mut saved = None;
    let input = || RawInput {
        screen_rect: Some(r),
        ..Default::default()
    };
    let mut initial = ctx.run_ui(input(), |ui| {
        let p = ui.painter();
        let start = LakeForeground::mark(p);
        p.rect_filled(r, 0., Color32::RED);
        saved = Some(LakeForeground::capture(p, start, r));
    });
    initial.textures_delta.clear();
    let source = saved.unwrap();
    let mut output = ctx.run_ui(input(), |ui| {
        let p = ui.painter();
        let to = Scene::default();
        let from = Scene { night: true, ..to };
        paint_lake_transition(p, r, from, to, origin, 0.2375, Some(&source));
        let start = LakeForeground::mark(p);
        p.image(id, r, uv, Color32::WHITE);
        source.clip_destination(p, start, origin, 0.2375);
    });
    output.textures_delta.clear();
    // The fully opaque source UI is below the masked destination scenery.
    let old = output
        .shapes
        .iter()
        .position(|s| matches!(&s.shape, Shape::Rect(r) if r.fill == Color32::RED))
        .unwrap();
    assert!(matches!(output.shapes[old + 1].shape, Shape::Mesh(_)));
    let pieces = ctx.tessellate(output.shapes, output.pixels_per_point);
    let clipped = pieces
        .iter()
        .find_map(|p| match &p.primitive {
            egui::epaint::Primitive::Mesh(m) if m.texture_id == id => Some(m),
            _ => None,
        })
        .unwrap();
    assert!(covered(clipped, origin));
    assert!(!covered(clipped, pos2(78., 620.)));
    for vertex in &clipped.vertices {
        assert!((vertex.uv.x - vertex.pos.x / r.width()).abs() < 0.0001);
        assert!((vertex.uv.y - vertex.pos.y / r.height()).abs() < 0.0001);
    }
}
