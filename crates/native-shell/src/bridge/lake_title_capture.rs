use eframe::egui;
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Capture(HashMap<egui::TextureId, egui::ColorImage>);

impl Capture {
    pub(super) fn textures(&mut self, output: &egui::FullOutput) {
        for (id, updates) in &output.textures_delta.set {
            for update in updates {
                let egui::ImageData::Color(src) = &update.image;
                if let Some([x, y]) = update.pos {
                    let dst = self.0.get_mut(id).unwrap();
                    for (row, pixels) in src.pixels.chunks_exact(src.width()).enumerate() {
                        let start = (y + row) * dst.width() + x;
                        dst.pixels[start..start + pixels.len()].copy_from_slice(pixels);
                    }
                } else {
                    self.0.insert(*id, src.as_ref().clone());
                }
            }
        }
    }

    pub(super) fn save(
        &self,
        ctx: &egui::Context,
        output: &egui::FullOutput,
        size: egui::Vec2,
        path: &std::path::Path,
    ) {
        let dpi = output.pixels_per_point;
        let mut image = image::RgbImage::new((size.x * dpi) as u32, (size.y * dpi) as u32);
        let cross = |a: egui::Vec2, b: egui::Vec2| a.x * b.y - a.y * b.x;
        for primitive in ctx.tessellate(output.shapes.clone(), dpi) {
            let egui::epaint::Primitive::Mesh(mesh) = primitive.primitive else {
                println!(
                    "CPU capture omitted GPU paint callback at {:?}",
                    primitive.clip_rect
                );
                continue;
            };
            let texture = &self.0[&mesh.texture_id];
            for indices in mesh.indices.as_chunks::<3>().0 {
                let vertices =
                    [indices[0], indices[1], indices[2]].map(|i| mesh.vertices[i as usize]);
                let points = vertices.map(|v| v.pos * dpi);
                let [a, b, c] = points;
                let area = cross(b - a, c - a);
                if area.abs() < 1e-6 {
                    continue;
                }
                let clip = primitive.clip_rect;
                let bounds = egui::Rect::from_points(&points)
                    .intersect(egui::Rect::from_min_max(clip.min * dpi, clip.max * dpi));
                for y in bounds.top() as u32..(bounds.bottom().ceil() as u32).min(image.height()) {
                    for x in bounds.left() as u32..(bounds.right().ceil() as u32).min(image.width())
                    {
                        let q = egui::pos2(x as f32 + 0.5, y as f32 + 0.5);
                        let w0 = cross(b - q, c - q) / area;
                        let w1 = cross(c - q, a - q) / area;
                        let weights = [w0, w1, 1. - w0 - w1];
                        if weights.iter().any(|&w| w < 0.) {
                            continue;
                        }
                        let uv: egui::Vec2 = vertices
                            .iter()
                            .zip(weights)
                            .map(|(v, w)| v.uv.to_vec2() * w)
                            .fold(egui::Vec2::ZERO, |a, b| a + b);
                        let sample = texture[(
                            (uv.x * texture.width() as f32) as usize % texture.width(),
                            (uv.y * texture.height() as f32) as usize % texture.height(),
                        )];
                        let src: [f32; 4] = std::array::from_fn(|i| {
                            vertices
                                .iter()
                                .zip(weights)
                                .map(|(v, w)| v.color[i] as f32 * w)
                                .sum::<f32>()
                                * sample[i] as f32
                                / 255.
                        });
                        let pixel = image.get_pixel_mut(x, y);
                        for i in 0..3 {
                            pixel[i] =
                                (src[i] + pixel[i] as f32 * (1. - src[3] / 255.)).round() as u8;
                        }
                    }
                }
            }
        }
        image.save(path).unwrap();
    }
}
