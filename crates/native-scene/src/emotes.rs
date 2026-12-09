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
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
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
