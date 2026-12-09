use chrono::{NaiveDateTime, Timelike};
use eframe::egui::{self, Color32, FontFamily, FontId, Painter, Rect};
use std::time::Duration;

pub struct Clock {
    pub read: fn() -> NaiveDateTime,
    next: f64,
    night: bool,
    weekday: String,
    pub title: String,
    pub date: String,
    layout: Option<Layout>,
}

struct Layout {
    scale: f32,
    density: f32,
    ink: Color32,
    muted: Color32,
    title: std::sync::Arc<egui::Galley>,
    date: std::sync::Arc<egui::Galley>,
    room: std::sync::Arc<egui::Galley>,
}

impl Default for Clock {
    fn default() -> Self {
        Self {
            read: || chrono::Local::now().naive_local(),
            next: f64::NEG_INFINITY,
            night: false,
            weekday: String::new(),
            title: String::new(),
            date: String::new(),
            layout: None,
        }
    }
}

impl Clock {
    pub fn paint(
        &mut self,
        painter: &Painter,
        bounds: Rect,
        room: &str,
        ink: Color32,
        muted: Color32,
    ) -> Rect {
        let scale = bounds.width() / 1040.;
        let point = |x, y| bounds.min + egui::vec2(x * scale, y * bounds.height() / 740.);
        let font =
            |size, family: &'static str| FontId::new(size * scale, FontFamily::Name(family.into()));
        let density = painter.ctx().pixels_per_point();
        let dim = if self.night {
            Color32::from_rgba_unmultiplied(245, 242, 248, 107)
        } else {
            Color32::from_rgba_unmultiplied(42, 35, 64, 133)
        };
        if self.layout.as_ref().is_none_or(|layout| {
            layout.scale != scale
                || layout.density != density
                || layout.ink != ink
                || layout.muted != muted
                || layout.room.text() != room
        }) {
            let mut title = egui::text::LayoutJob::simple_singleline(
                self.title.clone(),
                font(64., crate::fonts::ITALIC),
                dim,
            );
            title.sections[0].format.line_height = Some(64. * scale);
            let title = painter.layout_job(title);
            let mut date = egui::text::LayoutJob::simple_singleline(
                self.date.clone(),
                FontId::new(
                    if bounds.width() <= 780. { 11. } else { 13. },
                    FontFamily::Name(crate::fonts::NUMERAL.into()),
                ),
                dim,
            );
            date.sections[0].format.extra_letter_spacing =
                if bounds.width() <= 780. { 2.64 } else { 4.16 };
            let date = painter.layout_job(date);
            let mut label = egui::text::LayoutJob::simple_singleline(
                room.to_owned(),
                font(14.5, crate::fonts::DISPLAY),
                ink,
            );
            label.wrap = egui::text::TextWrapping::truncate_at_width(430. * scale);
            label.sections[0].format.extra_letter_spacing = 1.16 * scale;
            self.layout = Some(Layout {
                scale,
                density,
                ink,
                muted,
                title,
                date,
                room: painter.layout_job(label),
            });
        }
        let layout = self.layout.as_ref().unwrap();
        painter.galley(
            point(92., 52.) - egui::vec2(0., 9. * scale),
            layout.title.clone(),
            muted,
        );
        painter.galley(point(96., 128.), layout.date.clone(), muted);
        let area = Rect::from_min_size(point(96., 152.), layout.room.size());
        painter.galley(area.min, layout.room.clone(), ink);
        area
    }

    pub fn refresh(&mut self, elapsed: f64, night: bool) -> Duration {
        let due = elapsed >= self.next;
        if due {
            let now = (self.read)();
            self.next = elapsed + 60. - f64::from(now.second()) - f64::from(now.nanosecond()) / 1e9;
            self.date = now.format("%b %d · %H:%M").to_string().to_ascii_uppercase();
            self.weekday = now.format("%A").to_string();
        }
        if due || night != self.night {
            self.layout = None;
            self.night = night;
            self.title = format!(
                "{} {}",
                self.weekday,
                if night { "evening" } else { "afternoon" }
            );
        }
        Duration::from_secs_f64((self.next - elapsed).max(0.))
    }
}

pub fn room_label(snapshot: &serde_json::Value, english: bool) -> String {
    if snapshot["account"]["user_id"]
        .as_u64()
        .is_some_and(|id| id > 0)
    {
        let name = snapshot["account"]["name"]
            .as_str()
            .filter(|name| !name.is_empty())
            .unwrap_or(if english {
                "Bilibili user"
            } else {
                "哔哩哔哩用户"
            });
        return if english {
            format!("{name}'s live room")
        } else {
            format!("{name}的直播间")
        };
    }
    let label = if english { "Live room" } else { "直播间" };
    snapshot["live"]["room_id"]
        .as_u64()
        .filter(|id| *id > 0)
        .or_else(|| snapshot["setup"]["room_id"].as_u64().filter(|id| *id > 0))
        .map_or_else(|| label.to_owned(), |id| format!("{label} {id}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn offscreen_midnight_theme_and_room() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx, true).unwrap();
        let mut clock = Clock {
            read: || "2026-10-16T23:59:59".parse().unwrap(),
            ..Default::default()
        };
        for (elapsed, night, snapshot, title, date, room) in [
            (
                0.,
                true,
                json!({}),
                "Friday evening",
                "OCT 16 · 23:59",
                "Live room",
            ),
            (
                0.5,
                false,
                json!({"setup":{"room_id":77}}),
                "Friday afternoon",
                "OCT 16 · 23:59",
                "Live room 77",
            ),
            (
                1.,
                false,
                json!({"account":{"user_id":1,"name":"Yura"}}),
                "Saturday afternoon",
                "OCT 17 · 00:00",
                "Yura's live room",
            ),
        ] {
            if elapsed == 0.5 {
                clock.read = || panic!("unexpected clock query between minutes");
            }
            if elapsed == 1. {
                clock.read = || "2026-10-17T00:00:00".parse().unwrap();
            }
            clock.refresh(elapsed, night);
            let label = room_label(&snapshot, true);
            let bounds = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1040., 740.));
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(bounds),
                    ..Default::default()
                },
                |ui| {
                    clock.paint(ui.painter(), bounds, &label, Color32::WHITE, Color32::GRAY);
                },
            );
            out.textures_delta.clear();
            let shapes: Vec<_> = out
                .shapes
                .iter()
                .filter_map(|item| match &item.shape {
                    egui::Shape::Text(text) => Some(text),
                    _ => None,
                })
                .collect();
            assert_eq!(
                shapes
                    .iter()
                    .map(|text| text.galley.text())
                    .collect::<Vec<_>>(),
                [title, date, room]
            );
            assert!(
                shapes
                    .windows(2)
                    .all(|pair| pair[0].pos.y + pair[0].galley.size().y <= pair[1].pos.y)
            );
            if let Some(dir) = std::env::var_os("C04_HEADER_EVIDENCE") {
                let atlas = ctx.fonts(|fonts| fonts.image());
                let mut pixels = image::GrayImage::from_pixel(640, 200, image::Luma([24]));
                for text in shapes {
                    for row in &text.galley.rows {
                        for glyph in &row.glyphs {
                            let uv = glyph.uv_rect;
                            let origin =
                                text.pos + row.pos.to_vec2() + glyph.pos.to_vec2() + uv.offset;
                            for source_y in uv.min[1]..uv.max[1] {
                                for source_x in uv.min[0]..uv.max[0] {
                                    let x =
                                        origin.x.round() as i32 + i32::from(source_x - uv.min[0]);
                                    let y =
                                        origin.y.round() as i32 + i32::from(source_y - uv.min[1]);
                                    if let Some(pixel) =
                                        pixels.get_pixel_mut_checked(x as u32, y as u32)
                                    {
                                        let alpha =
                                            atlas[(source_x as usize, source_y as usize)].a();
                                        pixel.0[0] = pixel.0[0].max(alpha);
                                    }
                                }
                            }
                        }
                    }
                }
                pixels
                    .save(std::path::Path::new(&dir).join(format!("{title}.png")))
                    .unwrap();
            }
        }
    }
}
