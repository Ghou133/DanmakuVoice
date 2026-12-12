use super::*;
use crate::{chrome, fonts, readings};
use image::{GrayImage, Luma};
use serde_json::json;

// Sample the galleys produced by the ordinary widgets. Preserve physical glyph
// masks and logical advances without mixing in theme colors or backdrop blur.
#[test]
fn ordinary_readings_typography() {
    for english in [false, true] {
        for dpi in [1., 1.5, 2.] {
            let ctx = egui::Context::default();
            fonts::install(&ctx, true).unwrap();
            let mut input = egui::RawInput::default();
            let bounds = Rect::from_min_size(Pos2::ZERO, vec2(1040., 740.));
            input.screen_rect = Some(bounds);
            input
                .viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(dpi);
            let mut output = ctx.run_ui(input, |ui| {
                chrome::show(ui, bounds, true, english, &mut false, false);
                ui.set_width(330.);
                let ink = style(ui, true);
                crate::settings_ui::apply(ui);
                let pose = crate::drawer_motion::Motion::default().frame(
                    0.,
                    Some((Page::Readings, 1)),
                    true,
                );
                heading(ui, Page::Readings, true, english, ink, pose, false);
                readings::ReadingsPane::default().show(ui, &Default::default(), english, true);
            });
            output.textures_delta.clear();
            let locale = if english { "en" } else { "zh-CN" };
            let samples = [
                ("brand", "超绝可爱弹幕姬", "DanmakuVoice"),
                ("title", "观众与读法", "Viewers & readings"),
                ("subtitle", "readings", "readings"),
                ("empty", "还没有记住的读法", "No saved readings yet"),
                ("group", "观众", "Viewer"),
                (
                    "example",
                    "同名共用，点弹幕可指定单个观众",
                    "Shared by name. Click a message for one viewer.",
                ),
                (
                    "body",
                    "教它几个名字、词和表情，下次就会这样读。",
                    "Teach it names, words and emoticons for next time.",
                ),
            ];
            let dest = std::env::var_os("TYPOGRAPHY_CAPTURE")
                .map(|root| std::path::PathBuf::from(root).join(format!("{locale}-{dpi}")));
            if let Some(dir) = &dest {
                std::fs::create_dir_all(dir).unwrap();
            }
            let mut measures = serde_json::Map::new();
            for (role, zh, en) in samples {
                let label = if english { en } else { zh };
                if role == "subtitle" && english {
                    // The English title already ends with “readings”. There
                    // must be no duplicate word under the close button.
                    assert!(!output.shapes.iter().any(|item| matches!(&item.shape,
                        egui::Shape::Text(t) if t.galley.text() == en)));
                    continue;
                }
                let g = output
                    .shapes
                    .iter()
                    .find_map(|shape| match &shape.shape {
                        egui::Shape::Text(t) if t.galley.text() == label => Some(&t.galley),
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("missing {role} in {locale}"));
                let family = match role {
                    "title" => egui::FontFamily::Name(fonts::BLACK.into()),
                    "subtitle" => egui::FontFamily::Name(fonts::ITALIC.into()),
                    "empty" | "group" => egui::FontFamily::Name(fonts::BOLD.into()),
                    _ => egui::FontFamily::Proportional,
                };
                assert_eq!(g.job.sections[0].format.font_id.family, family, "{role}");
                assert_eq!(g.rows.len(), 1, "{role} wrapped at {dpi}x");
                assert!(!g.elided, "{role} elided at {dpi}x");
                if matches!(role, "empty" | "group" | "example") {
                    let size = match role {
                        "empty" => 20.,
                        "group" => 16.,
                        _ => 12.5,
                    };
                    assert_eq!(g.job.sections[0].format.font_id.size, size, "{role}");
                }
                if role == "title" {
                    assert!(
                        g.size().x < 330. - 26. - 32.,
                        "heading hits the close button"
                    );
                }
                let Some(dir) = &dest else { continue };
                let atlas = ctx.fonts(|fonts| fonts.image());
                let mut mask = GrayImage::new(
                    (g.size().x * dpi).ceil() as u32 + 8,
                    (g.size().y * dpi).ceil() as u32 + 8,
                );
                for row in &g.rows {
                    for glyph in &row.glyphs {
                        let uv = glyph.uv_rect;
                        let pos = (row.pos + glyph.pos.to_vec2() + uv.offset) * dpi;
                        for sy in uv.min[1]..uv.max[1] {
                            for sx in uv.min[0]..uv.max[0] {
                                let x = pos.x.round() as i32 + i32::from(sx - uv.min[0]) + 4;
                                let y = pos.y.round() as i32 + i32::from(sy - uv.min[1]) + 4;
                                if let Some(pixel) = mask.get_pixel_mut_checked(x as u32, y as u32)
                                {
                                    *pixel =
                                        Luma([pixel[0].max(atlas[(sx as usize, sy as usize)].a())]);
                                }
                            }
                        }
                    }
                }
                mask.save(dir.join(format!("{role}.png"))).unwrap();
                measures.insert(
                    role.into(),
                    json!({
                        "text": label,
                        "width": g.size().x,
                        "height": g.size().y,
                        "rows": g.rows.len(),
                        "family": format!("{family:?}"),
                    }),
                );
            }
            if let Some(dir) = dest {
                std::fs::write(
                    dir.join("native.json"),
                    serde_json::to_vec_pretty(&measures).unwrap(),
                )
                .unwrap();
            }
        }
    }
}
