//! What changed between two successive paintings of the capture layer.
//! The overlay draws only shapes, font glyphs and untextured meshes. Include
//! both the old and new extents so scrolling or removal clears old ink too.
use eframe::egui::{self, Rect, epaint::ClippedShape};
use std::sync::Arc;

#[derive(Clone)]
pub(super) struct Ink {
    scale: f32,
    shapes: Arc<[ClippedShape]>,
}

impl Ink {
    pub fn record(ui: &egui::Ui) -> Option<Self> {
        // This viewport has one untransformed artwork layer. A future
        // transform needs a full frame until its bounds have been mapped.
        if ui
            .ctx()
            .layer_transform_to_global(ui.layer_id())
            .is_some_and(|t| t != egui::emath::TSTransform::IDENTITY)
        {
            return None;
        }
        let scale = ui.ctx().pixels_per_point();
        let id = ui.layer_id();
        let shapes = ui.ctx().graphics(|draw| {
            draw.get(id)
                .map(|list| list.all_entries().cloned().collect())
        })?;
        Some(Self { scale, shapes })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Region {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Region {
    pub fn between(
        previous: Option<&Ink>,
        next: Option<&Ink>,
        width: i32,
        height: i32,
    ) -> Option<Self> {
        let full = Self {
            left: 0,
            top: 0,
            right: width,
            bottom: height,
        };
        let (Some(previous), Some(next)) = (previous, next) else {
            return Some(full);
        };
        let scale = next.scale;
        if scale != previous.scale || !scale.is_finite() || scale <= 0. {
            return Some(full);
        }
        let mut change = Rect::NOTHING;
        for i in 0..previous.shapes.len().max(next.shapes.len()) {
            let before = previous.shapes.get(i);
            let after = next.shapes.get(i);
            if before == after {
                continue;
            }
            for entry in before.into_iter().chain(after) {
                // Include edge feathering, glyph snapping and clip rounding.
                let r = entry
                    .shape
                    .visual_bounding_rect()
                    .expand(3. / scale)
                    .intersect(entry.clip_rect.expand(1. / scale));
                if r.is_positive() {
                    change |= r;
                }
            }
        }
        if !change.is_positive() {
            return None;
        }
        if !change.is_finite() {
            return Some(full);
        }
        let rect = Self {
            left: ((change.left() * scale).floor() as i32).clamp(0, width),
            top: ((change.top() * scale).floor() as i32).clamp(0, height),
            right: ((change.right() * scale).ceil() as i32).clamp(0, width),
            bottom: ((change.bottom() * scale).ceil() as i32).clamp(0, height),
        };
        (rect.left < rect.right && rect.top < rect.bottom).then_some(rect)
    }

    /// OpenGL and the reusable DIB start in the bottom-left corner.
    pub fn offset(&self, width: i32, height: i32) -> usize {
        ((height - self.bottom) * width + self.left) as usize * 4
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Color32, pos2};

    fn painted(squares: &[(f32, f32, u8)]) -> Ink {
        let ctx = egui::Context::default();
        let mut result = None;
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let clip = Rect::from_min_max(pos2(0., 0.), pos2(80., 70.));
            let p = ui.painter().with_clip_rect(clip);
            for &(x, y, shade) in squares {
                p.rect_filled(
                    Rect::from_min_size(pos2(x, y), egui::vec2(10., 10.)),
                    0,
                    Color32::from_gray(shade),
                );
            }
            result = Ink::record(ui);
        });
        output.textures_delta.clear();
        result.unwrap()
    }

    #[test]
    fn changes_include_old_and_new_ink_but_skip_the_static_background() {
        let before = painted(&[(0., 0., 9), (30., 20., 44)]);
        let same = painted(&[(0., 0., 9), (30., 20., 44)]);
        let moved = painted(&[(0., 0., 9), (67., 53., 44)]);
        let dim = painted(&[(0., 0., 9), (30., 20., 43)]);
        let expired = painted(&[(0., 0., 9)]);
        let diff = |b: &Ink| Region::between(Some(&before), Some(b), 80, 70);
        assert_eq!(diff(&same), None);
        let small = Region {
            left: 27,
            top: 17,
            right: 43,
            bottom: 33,
        };
        assert_eq!(diff(&expired), Some(small));
        assert_eq!(diff(&dim), Some(small));
        assert_eq!(
            diff(&moved),
            Some(Region {
                left: 27,
                top: 17,
                right: 80,
                bottom: 66
            })
        );
        assert_eq!(small.offset(80, 70), (37 * 80 + 27) * 4);
    }

    #[test]
    fn initial_scale_change_and_fractional_clipping_preserve_full_pixel_rows() {
        let mut prior = painted(&[(1.5, 2.25, 42)]);
        let mut fresh = painted(&[(1.5, 2.25, 100)]);
        let full = Some(Region {
            left: 0,
            top: 0,
            right: 120,
            bottom: 105,
        });
        assert_eq!(Region::between(None, Some(&prior), 120, 105), full);
        fresh.scale = 1.5;
        assert_eq!(Region::between(Some(&prior), Some(&fresh), 120, 105), full);
        prior.scale = 1.5;
        let roi = Region::between(Some(&prior), Some(&fresh), 120, 105).unwrap();
        assert_eq!(
            roi,
            Region {
                left: 0,
                top: 0,
                right: 21,
                bottom: 22
            }
        );
        assert_eq!(roi.offset(120, 105), 83 * 120 * 4);
        let last = Region {
            left: 119,
            top: 0,
            right: 120,
            bottom: 1,
        };
        assert_eq!(last.offset(120, 105), 120 * 105 * 4 - 4);
    }
}
