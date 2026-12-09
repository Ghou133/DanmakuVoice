//! Match verified packet or catalog markers without interpreting arbitrary bracket text.
pub fn visit<'a, T>(
    mut body: &'a str,
    metadata: &[(&str, T)],
    mut emit: impl FnMut(&'a str, Option<&T>),
) {
    while !body.is_empty() {
        let next = metadata
            .iter()
            .take(32)
            .filter(|entry| !entry.0.is_empty())
            .filter_map(|entry| body.find(entry.0).map(|offset| (offset, entry)))
            .min_by_key(|(offset, entry)| (*offset, std::cmp::Reverse(entry.0.len())));
        let Some((offset, entry)) = next else {
            emit(body, None);
            return;
        };
        if offset > 0 {
            emit(&body[..offset], None);
        }
        let end = offset + entry.0.len();
        emit(&body[offset..end], Some(&entry.1));
        body = &body[end..];
    }
}

pub struct Inline {
    pub text: String,
    slots: Vec<Option<egui::TextureId>>,
}

impl Inline {
    pub fn new(body: &str, runs: &[(&str, Option<egui::TextureId>)]) -> Self {
        let mut result = Self {
            text: String::new(),
            slots: Vec::new(),
        };
        visit(body, runs, |part, image| {
            if let Some(id) = image.copied().flatten() {
                result.text.push('　');
                result.slots.push(Some(id));
            } else {
                result.text.push_str(part);
                result.slots.extend(part.matches('　').map(|_| None));
            }
        });
        result
    }
    pub fn paint(&self, p: &egui::Painter, origin: egui::Pos2, galley: &egui::Galley) {
        self.paint_runs(p, origin, galley, None);
    }
    pub fn paint_lake(&self, p: &egui::Painter, layout: &crate::Layout, galley: &egui::Galley) {
        if let Some(last) = galley.rows.iter().take(3).next_back() {
            let origin = egui::pos2(
                layout.caption_left,
                layout.horizon_y - 16. - last.rect().bottom(),
            );
            self.paint_runs(p, origin, galley, Some(layout.horizon_y));
        }
    }
    fn paint_runs(
        &self,
        p: &egui::Painter,
        origin: egui::Pos2,
        galley: &egui::Galley,
        horizon: Option<f32>,
    ) {
        let mut slots = self.slots.iter();
        for row in &galley.rows {
            for glyph in &row.glyphs {
                if glyph.chr == '　'
                    && let Some(Some(id)) = slots.next()
                {
                    let side = glyph.advance_width.min(row.size.y);
                    let min = origin
                        + row.pos.to_vec2()
                        + egui::vec2(glyph.pos.x, (row.size.y - side) * 0.5);
                    p.image(
                        *id,
                        egui::Rect::from_min_size(min, egui::Vec2::splat(side)),
                        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                        egui::Color32::WHITE,
                    );
                    if let Some(y) = horizon {
                        let top = y + (y - min.y - side) * 0.78;
                        p.image(
                            *id,
                            egui::Rect::from_min_size(
                                egui::pos2(min.x, top),
                                egui::vec2(side, side * 0.78),
                            ),
                            egui::Rect {
                                min: egui::pos2(0., 1.),
                                max: egui::pos2(1., 0.),
                            },
                            egui::Color32::WHITE.gamma_multiply(0.32),
                        );
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn received_emote_lake_paints_surface_reflection_and_literal_fallback() {
        use egui::{Color32, FontFamily, Shape};
        let ctx = egui::Context::default();
        let texture = ctx.load_texture(
            "memory",
            egui::ColorImage::filled([3, 3], Color32::BLUE),
            Default::default(),
        );
        for ready in [false, true] {
            let mut frame = ctx.run_ui(Default::default(), |ui| {
                let scene = crate::Scene::default();
                let layout = crate::paint(ui.painter(), ui.max_rect(), scene);
                let runs =
                    super::Inline::new("A[x][?][x]B", &[("[x]", ready.then_some(texture.id()))]);
                let galley = crate::layout_caption(
                    ui.painter(),
                    &runs.text,
                    1040.,
                    600.,
                    FontFamily::Proportional,
                );
                crate::paint_caption(ui.painter(), &layout, scene, &galley, None, None);
                runs.paint_lake(ui.painter(), &layout, &galley);
            });
            frame.textures_delta.clear();
            let images = frame
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    Shape::Mesh(m) if m.texture_id == texture.id() => Some(m.calc_bounds()),
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert_eq!(images.len(), if ready { 4 } else { 0 });
            assert!(frame.shapes.iter().any(|s|matches!(&s.shape,Shape::Text(t) if t.galley.job.text.replace('\n',"")==if ready {"A　[?]　B"} else {"A[x][?][x]B"})));
            if ready {
                assert!(images[0].right() < images[2].left());
                assert!(images[0].bottom() < images[1].top());
            }
        }
    }
    #[test]
    fn longest_verified_marker_wins() {
        let mut parts = Vec::new();
        super::visit(
            "中文 hello [ab][ab] [unknown]",
            &[("[a", 1), ("[ab]", 2)],
            |part, image| parts.push((part, image.copied())),
        );
        assert_eq!(
            parts,
            [
                ("中文 hello ", None),
                ("[ab]", Some(2)),
                ("[ab]", Some(2)),
                (" [unknown]", None)
            ]
        );
    }
}
