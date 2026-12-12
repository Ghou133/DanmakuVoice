//! Display-only, borrowed history rows. Identity checks, cursor ordering, archive
//! ownership and viewer actions stay in the desktop controller. This widget never
//! opens URLs, handles credentials, persists messages, or invents archive rows.
use crate::rgb;
use egui::{
    self, Color32, FontFamily, FontId, Mesh, Pos2, Rect, Response, Sense, Shape, Stroke,
    StrokeKind, TextureId, Ui, pos2, vec2,
};
pub struct HistoryEntry<'a> {
    pub viewer: &'a str,
    pub body: &'a str,
    pub timestamp: &'a str,
    /// Already validated/displayable texture, or the local fallback.
    pub avatar: Option<TextureId>,
    pub fallback_color: Color32,
    pub gold: bool,
}
/// Window-relative content rectangle, before adding native scroll bars. The
/// caller provides a cursor-paged list and preserves the anchor on new entries.
pub fn history_list_rect(window: Rect) -> Rect {
    let sx = window.width() / 1040.;
    let sy = window.height() / 740.;
    let origin = window.min + vec2(96. * sx, 164. * sy);
    Rect::from_min_max(
        origin,
        pos2(
            origin.x
                + if window.width() <= 820. {
                    window.width() * 0.54
                } else {
                    560. * sx
                },
            window.bottom(),
        ),
    )
}
pub fn lake_avatar(
    ui: &Ui,
    center: Pos2,
    radius: f32,
    tex: Option<TextureId>,
    fallback: Color32,
    opacity: f32,
) {
    if let Some(texture) = tex {
        let mut m = Mesh::with_texture(texture);
        let col = Color32::WHITE.gamma_multiply(opacity);
        m.vertices.push(egui::epaint::Vertex {
            pos: center,
            uv: pos2(0.5, 0.5),
            color: col,
        });
        for i in 0..24 {
            let (s, c) = (i as f32 * std::f32::consts::TAU / 24.).sin_cos();
            let v = vec2(c, s);
            m.vertices.push(egui::epaint::Vertex {
                pos: center + radius * v,
                uv: pos2(0.5, 0.5) + 0.5 * v,
                color: col,
            });
        }
        for i in 0..24 {
            m.indices.extend([0, i + 1, (i + 1) % 24 + 1]);
        }
        ui.painter().add(Shape::mesh(m));
    } else {
        fallback_avatar(ui.painter(), center, radius, fallback, opacity);
    }
}

pub fn fallback_avatar(p: &egui::Painter, center: Pos2, radius: f32, color: Color32, opacity: f32) {
    let unit = radius / 10.;
    p.circle_filled(center, radius, color.gamma_multiply(opacity));
    let ink = rgb(0x493a59, 0.68 * opacity);
    for x in [-3., 3.] {
        p.circle_filled(center + vec2(x, -1.) * unit, unit, ink);
    }
    p.add(Shape::line(
        vec![
            center + vec2(-2., 3.) * unit,
            center + vec2(0., 4.) * unit,
            center + vec2(2., 3.) * unit,
        ],
        Stroke::new(unit, ink),
    ));
}
/// Use a stable per-session event key in the parent's ui.push_id, not a viewport index.
pub fn history_entry(
    ui: &mut Ui,
    row: &HistoryEntry<'_>,
    index: usize,
    night: bool,
    display_font: FontFamily,
) -> Response {
    paint_entry(ui, row, index, night, display_font, None)
}

const BODY_LEFT: f32 = 42.;
const BODY_TOP: f32 = 32.;
const LINE_HEIGHT: f32 = 27.;
const BOTTOM_PAD: f32 = 8.;
pub const COMPACT_ROW_HEIGHT: f32 = BODY_TOP + LINE_HEIGHT + BOTTOM_PAD;

/// A single-line summary of an archive row for a virtualized list. Keeping a
/// fixed height lets the archive retain its bounded paging and scroll anchor.
pub fn compact_history_entry(
    ui: &mut Ui,
    row: &HistoryEntry<'_>,
    index: usize,
    night: bool,
    display_font: FontFamily,
    // Already formatted total and the host's installed italic numeral face.
    price: Option<(&str, FontFamily)>,
    runs: &[(&str, Option<TextureId>)],
) -> Response {
    paint_entry(
        ui,
        row,
        index,
        night,
        display_font,
        Some(CompactRow { price, runs }),
    )
}

struct CompactRow<'a> {
    price: Option<(&'a str, FontFamily)>,
    runs: &'a [(&'a str, Option<TextureId>)],
}

fn paint_entry(
    ui: &mut Ui,
    row: &HistoryEntry<'_>,
    index: usize,
    night: bool,
    display_font: FontFamily,
    details: Option<CompactRow<'_>>,
) -> Response {
    let compact = details.is_some();
    let CompactRow { price, runs } = details.unwrap_or(CompactRow {
        price: None,
        runs: &[],
    });
    let width = ui.available_width().max(1.);
    let body_width = (width - BODY_LEFT - 12.).max(1.);
    const PRICE_GAP: f32 = 8.;
    let price_galley = price.as_ref().map(|(label, face)| {
        let mut job = egui::text::LayoutJob::default();
        // Very narrow views and abnormally wide amounts must leave room for
        // the message. The whole value stays available in hover and accessibility.
        job.wrap.max_width = (body_width * 0.5).max(1.);
        job.wrap.max_rows = 1;
        job.wrap.overflow_character = Some('…');
        job.append(
            label,
            0.,
            egui::TextFormat {
                font_id: FontId::new(19., face.clone()),
                line_height: Some(LINE_HEIGHT),
                color: Color32::PLACEHOLDER,
                ..Default::default()
            },
        );
        ui.painter().layout_job(job)
    });
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width =
        (body_width - price_galley.as_ref().map_or(0., |p| p.size().x + PRICE_GAP)).max(1.);
    if compact {
        job.wrap.max_rows = 1;
        job.wrap.overflow_character = Some('…');
    }
    let inline = crate::emotes::Inline::new(row.body, runs);
    job.append(
        &inline.text,
        0.,
        egui::TextFormat {
            font_id: FontId::new(18., display_font),
            coords: egui::epaint::text::VariationCoords::new([("wght", 500.)]),
            extra_letter_spacing: 18. * 0.03,
            line_height: Some(LINE_HEIGHT),
            color: Color32::PLACEHOLDER,
            ..Default::default()
        },
    );
    let galley = ui.painter().layout_job(job);
    let height = if compact {
        COMPACT_ROW_HEIGHT
    } else {
        BODY_TOP + galley.size().y + BOTTOM_PAD
    };
    let (r, res) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    res.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::WidgetType::Button,
            true,
            match &price {
                Some((label, _)) => {
                    format!("{} {} {} {}", row.viewer, row.timestamp, row.body, label)
                }
                None => format!("{} {} {}", row.viewer, row.timestamp, row.body),
            },
        )
    });
    if !ui.is_rect_visible(r) {
        return res;
    }
    let p = ui.painter().with_clip_rect(r);
    let active = res.hovered() || res.has_focus();
    let opacity = if active || index < 3 {
        1.
    } else if index < 6 {
        0.82
    } else {
        0.65
    };
    if active {
        p.rect_filled(r, 12, Color32::from_white_alpha(10));
    }
    if res.has_focus() {
        p.rect_stroke(
            r,
            12,
            Stroke::new(1., rgb(0xc8b6f0, 1.)),
            StrokeKind::Inside,
        );
    }
    let center = r.left_top() + vec2(22., 18.);
    lake_avatar(ui, center, 10., row.avatar, row.fallback_color, opacity);
    let meta = rgb(
        if night { 0xf5f2f8 } else { 0xf8f4fc },
        opacity * if night { 0.66 } else { 0.8 },
    );
    // Long untrusted viewer names never displace the timestamp out of the row.
    let x = r.left() + BODY_LEFT;
    let right = r.right() - 12.;
    let clock = p.layout_no_wrap(row.timestamp.to_owned(), FontId::proportional(14.), meta);
    let time_x = (right - clock.size().x).max(x);
    let name = p.layout_no_wrap(row.viewer.to_owned(), FontId::proportional(12.5), meta);
    let desired_time = (x + name.size().x + 10.).min(time_x);
    let clipped_name = x + name.size().x > desired_time - 4.;
    let res = if compact
        && (clipped_name || galley.elided || price_galley.as_ref().is_some_and(|g| g.elided))
    {
        res.on_hover_ui(|ui| {
            ui.set_max_width(ui.spacing().tooltip_width);
            if clipped_name {
                ui.strong(row.viewer);
            }
            ui.label(row.body);
            if let Some((label, _)) = &price {
                ui.label(*label);
            }
        })
    } else {
        res
    };
    if desired_time > x {
        p.with_clip_rect(Rect::from_min_max(
            pos2(x, r.top()),
            pos2(desired_time - 4., r.bottom()),
        ))
        .galley(pos2(x, center.y - name.size().y / 2.), name, meta);
    }
    p.galley(
        pos2(desired_time, center.y - clock.size().y / 2.),
        clock,
        meta,
    );
    let ink = rgb(
        if row.gold {
            if night { 0xebcb93 } else { 0xffe0a6 }
        } else if night {
            0xf5f2f8
        } else {
            0xf8f4fc
        },
        opacity,
    );
    let body_y = r.top() + BODY_TOP;
    inline.paint(&p, pos2(x, body_y), &galley);
    if let Some(price) = price_galley {
        let price_x = (x + galley.size().x + PRICE_GAP)
            .min(right - price.size().x)
            .max(x);
        p.with_clip_rect(Rect::from_min_max(
            pos2(x, body_y),
            pos2((price_x - PRICE_GAP).max(x), r.bottom()),
        ))
        .galley(pos2(x, body_y), galley, ink);
        p.galley(pos2(price_x, body_y), price, ink);
    } else {
        p.galley(pos2(x, body_y), galley, ink);
    }
    res
}
#[cfg(test)]
mod tests {
    use super::*;
    // Inspect text geometry from a headless egui frame. No GPU, system font,
    // live archive, or screenshot is required for these CSS layout invariants.
    #[test]
    fn wrapped_history_body_keeps_line_height_and_row_hitbox() {
        let message = "弹幕 history record with enough words to wrap on a narrow history list. ";
        let ctx = egui::Context::default();
        for width in [200., 560.] {
            let mut hitbox = Rect::NOTHING;
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                ui.set_width(width);
                hitbox = history_entry(
                    ui,
                    &HistoryEntry {
                        viewer: "sample",
                        body: message,
                        timestamp: "23:59",
                        avatar: None,
                        fallback_color: Color32::WHITE,
                        gold: false,
                    },
                    0,
                    false,
                    FontFamily::Proportional,
                )
                .rect;
            });
            out.textures_delta.clear();
            let body = out
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Text(text) if text.galley.job.text == message => Some(text),
                    _ => None,
                })
                .expect("history body must be painted");
            let format = &body.galley.job.sections[0].format;
            assert_eq!(format.line_height, Some(27.));
            assert_eq!(
                format.coords,
                egui::epaint::text::VariationCoords::new([("wght", 500.)])
            );
            assert!((format.extra_letter_spacing - 0.54).abs() < 0.001);
            if width == 200. {
                assert!(body.galley.rows.len() > 2);
            }
            assert_eq!(body.pos, hitbox.min + vec2(42., 32.));
            assert_eq!(hitbox.bottom() - (body.pos.y + body.galley.size().y), 8.);
            for row in &body.galley.rows {
                assert_eq!(row.size.y, 27.);
                assert!(body.pos.x + row.rect().right() <= hitbox.right() - 12. + 0.01);
            }
        }
    }
    #[test]
    fn history_geometry() {
        let r = Rect::from_min_max(pos2(0., 0.), pos2(1040., 740.));
        assert_eq!(
            history_list_rect(r),
            Rect::from_min_max(pos2(96., 164.), pos2(656., 740.))
        );
        let small = Rect::from_min_max(pos2(0., 0.), pos2(780., 580.));
        assert!((history_list_rect(small).width() - 421.2).abs() < 0.01);
    }
}
