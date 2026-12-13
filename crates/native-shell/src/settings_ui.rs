//! Shared ink, spacing and interaction states for glass settings drawers.
//! All style changes are scoped to the drawer UI, never to the lake canvas.
mod controls;
mod inset;
pub(crate) use inset::{Glyph, back_link, back_response, external, section};
mod level;
pub(crate) use level::{Readout, master_gain, percent, speed_text};
mod navigation;
pub(crate) use controls::{check, disclosure, hint, seconds, toggle};
use eframe::egui::{
    self, Align2, Color32, FontId, Painter, Pos2, Rect, Response, Stroke, Ui, vec2,
};
pub(crate) use navigation::{Mark, route, status_route};

/// Replace a saved number when editing begins. The caller owns the initial
/// focus decision and excludes drafts and active IME composition.
pub(crate) fn select_number(field: &Response, text: &str) {
    use egui::text::{CCursor, CCursorRange};
    if !text.is_empty()
        && !field.changed()
        && field.enabled()
        && let Some(mut state) = egui::TextEdit::load_state(&field.ctx, field.id)
    {
        state.cursor.set_char_range(Some(CCursorRange::two(
            CCursor::new(0),
            CCursor::new(text.chars().count()),
        )));
        state.store(&field.ctx, field.id);
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Ink {
    pub text: Color32,
    pub secondary: Color32,
    pub quiet: Color32,
    pub accent: Color32,
    pub rose: Color32,
    pub live: Color32,
    pub line: Color32,
    pub wash: Color32,
    pub on_accent: Color32,
}

impl Ink {
    pub fn new(ui: &Ui) -> Self {
        let rgb = Color32::from_rgb;
        if ui.visuals().dark_mode {
            Self {
                text: rgb(246, 243, 252),
                secondary: rgb(181, 178, 204),
                quiet: rgb(160, 156, 186),
                accent: rgb(211, 190, 251),
                rose: rgb(248, 181, 205),
                live: rgb(144, 219, 207),
                line: Color32::from_rgba_unmultiplied(210, 205, 238, 25),
                wash: Color32::from_rgba_unmultiplied(205, 193, 251, 19),
                on_accent: rgb(39, 29, 62),
            }
        } else {
            Self {
                text: rgb(41, 41, 72),
                secondary: rgb(81, 84, 113),
                quiet: rgb(98, 104, 133),
                accent: rgb(92, 68, 156),
                rose: rgb(157, 57, 101),
                live: rgb(23, 105, 99),
                line: Color32::from_rgba_unmultiplied(62, 66, 107, 30),
                wash: Color32::from_rgba_unmultiplied(106, 92, 159, 20),
                on_accent: Color32::WHITE,
            }
        }
    }

    pub fn primary(self, label: &str) -> egui::Button<'_> {
        egui::Button::new(egui::RichText::new(label).size(13.5).color(self.on_accent))
            .min_size(vec2(96., 34.))
            .fill(self.accent)
            .stroke(Stroke::NONE)
            .corner_radius(17.)
    }

    pub fn focus(self, ui: &Ui, rect: Rect, response: &Response) {
        if response.has_focus() {
            ui.painter().rect_stroke(
                rect.shrink(1.),
                10.,
                Stroke::new(1.3, self.accent),
                egui::StrokeKind::Inside,
            );
        }
    }
}

/// Let the current or just-dismissed editor (including IME candidates),
/// a drag and a popup keep their own Esc before navigating a nested pane.
pub(crate) fn back_key(ui: &Ui) -> bool {
    !ui.ctx().any_popup_open()
        && !ui.data(|d| {
            d.get_temp::<bool>("drawer-edit-key".into())
                .unwrap_or(false)
        })
        && ui.input_mut(|i| {
            i.focused
                && !i.events.iter().any(|e| {
                    matches!(
                        e,
                        egui::Event::Ime(_)
                            | egui::Event::Key {
                                key: egui::Key::Escape,
                                repeat: true,
                                ..
                            }
                    )
                })
                && i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
        })
}

pub fn apply(ui: &mut Ui) {
    let ink = Ink::new(ui);
    let mut heading = FontId::new(20., egui::FontFamily::Name(crate::fonts::BOLD.into()));
    if !ui.fonts(|fonts| fonts.definitions().families.contains_key(&heading.family)) {
        heading = FontId::proportional(20.);
    }
    let style = ui.style_mut();
    settings_style(ink, style);
    style.text_styles.insert(egui::TextStyle::Heading, heading);
}

/// One display face for destinations and section titles. Keep action names,
/// editable values and descriptive lines in the system text face.
pub(crate) fn section_font(ui: &Ui, size: f32) -> FontId {
    let mut id = egui::TextStyle::Heading.resolve(ui.style());
    id.size = size;
    id
}

pub(crate) fn section_text(ui: &Ui, text: impl Into<String>) -> egui::RichText {
    egui::RichText::new(text)
        .font(section_font(ui, 16.))
        .color(Ink::new(ui).text)
}

fn settings_style(ink: Ink, style: &mut egui::Style) {
    style.spacing.button_padding = vec2(11., 5.);
    style.spacing.interact_size.y = 30.;
    style.spacing.item_spacing = vec2(8., 6.);
    style.spacing.icon_width = 17.;
    style.spacing.icon_spacing = 6.;
    style.spacing.slider_width = 132.;
    for (role, size) in [
        (egui::TextStyle::Small, 12.),
        (egui::TextStyle::Body, 14.),
        (egui::TextStyle::Button, 13.5),
    ] {
        style.text_styles.insert(role, FontId::proportional(size));
    }
    let visuals = &mut style.visuals;
    visuals.override_text_color = Some(ink.text);
    visuals.weak_text_color = Some(ink.secondary);
    visuals.hyperlink_color = ink.accent;
    visuals.error_fg_color = ink.rose;
    visuals.text_edit_bg_color = Some(ink.wash);
    visuals.selection.bg_fill = if visuals.dark_mode {
        Color32::from_rgb(98, 75, 137)
    } else {
        Color32::from_rgb(212, 199, 250)
    };
    visuals.selection.stroke = Stroke::new(1.4, ink.accent);
    let w = &mut visuals.widgets;
    w.noninteractive.bg_stroke = Stroke::new(1., ink.line);
    w.noninteractive.fg_stroke = Stroke::new(1.2, ink.secondary);
    for (state, amount) in [
        (&mut w.inactive, 0.08),
        (&mut w.hovered, 0.16),
        (&mut w.active, 0.23),
        (&mut w.open, 0.18),
    ] {
        state.corner_radius = egui::CornerRadius::same(10);
        state.weak_bg_fill = ink.accent.gamma_multiply(amount);
        state.bg_fill = ink.accent.gamma_multiply(amount + 0.04);
        state.bg_stroke = Stroke::new(
            1.,
            if amount > 0.1 {
                ink.accent.gamma_multiply(0.68)
            } else {
                ink.line
            },
        );
        state.fg_stroke = Stroke::new(1.4, if amount > 0.1 { ink.accent } else { ink.text });
        state.expansion = 0.;
    }
}

/// Popup menus are a separate egui Area. Carry over the drawer's theme,
/// hit targets and selection ink even if the global canvas uses another theme.
pub fn combo(ui: &Ui, combo: egui::ComboBox) -> egui::ComboBox {
    let ink = Ink::new(ui);
    let dark = ui.visuals().dark_mode;
    let motion = ui.style().animation_time;
    let id = ui.next_auto_id().with("choice-chevron");
    combo
        .icon(move |ui, r, _, open| {
            let t = ui.ctx().animate_bool_with_time(id, open, motion);
            let center = r.center();
            let y = 2.1 * (1. - 2. * t);
            ui.painter().add(egui::Shape::line(
                vec![
                    center + vec2(-4.4, -y),
                    center + vec2(0., y),
                    center + vec2(4.4, -y),
                ],
                Stroke::new(1.55, ink.secondary.lerp_to_gamma(ink.accent, t)),
            ));
        })
        .popup_style(
            (move |style: &mut egui::Style| {
                style.visuals = if dark {
                    egui::Visuals::dark()
                } else {
                    egui::Visuals::light()
                };
                settings_style(ink, style);
                style.animation_time = motion;
                style.spacing.button_padding = vec2(10., 6.);
                style.spacing.item_spacing = vec2(4., 2.);
                style.spacing.menu_margin = egui::Margin::same(6);
                let v = &mut style.visuals;
                v.window_fill = if dark {
                    Color32::from_rgb(38, 36, 58)
                } else {
                    Color32::from_rgb(250, 249, 255)
                };
                v.window_stroke = Stroke::new(1., ink.accent.gamma_multiply(0.28));
                v.menu_corner_radius = egui::CornerRadius::same(13);
                v.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
                v.widgets.inactive.bg_stroke = Stroke::NONE;
                v.widgets.hovered.bg_stroke = Stroke::NONE;
                v.widgets.active.bg_stroke = Stroke::NONE;
            })
            .into(),
        )
}

/// Keep a full name in the hover text/accessibility tree and show an ellipsis
/// instead of clipping a glyph or pushing an adjacent control out of view.
pub fn line(
    p: &Painter,
    start: Pos2,
    width: f32,
    text: &str,
    font: FontId,
    color: Color32,
) -> Rect {
    if width <= 0. {
        return Rect::NOTHING;
    }
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    let galley = p.layout_job(job);
    let rect = Align2::LEFT_CENTER.anchor_size(start, galley.size());
    p.galley(rect.min, galley, color);
    rect
}

pub fn chevron(p: &Painter, c: Pos2, ink: Color32) {
    p.add(egui::Shape::line(
        vec![c + vec2(-2., -4.), c + vec2(2., 0.), c + vec2(-2., 4.)],
        Stroke::new(1.25, ink),
    ));
}

pub fn switch_track(ui: &Ui, response: &Response, center: Pos2, on: bool) {
    let ink = Ink::new(ui);
    let painter = ui.painter();
    let track = Rect::from_center_size(center, vec2(34., 19.));
    if !painter.clip_rect().intersects(track) {
        return;
    }
    let time = ui.style().animation_time;
    let phase = ui
        .ctx()
        .animate_bool_with_time(response.id.with("track"), on, time);
    let t = phase * phase * (3. - 2. * phase);
    let held = ui.ctx().animate_bool_with_time(
        response.id.with("held"),
        time > 0. && response.is_pointer_button_down_on() && response.enabled(),
        time.min(0.09),
    );
    let fill = ink
        .secondary
        .gamma_multiply(0.16)
        .lerp_to_gamma(ink.accent, t);
    let rim = ink.secondary.gamma_multiply(0.42 * (1. - t));
    painter.rect(
        track,
        10.,
        fill,
        Stroke::new(1., rim),
        egui::StrokeKind::Inside,
    );
    let handle = ink.secondary.lerp_to_gamma(ink.on_accent, t);
    // Keep an unbroken three-point inset at either end of the track as
    // the thumb yields to the pointer. Only interaction moves the light.
    let stretch = 1.35 * held + 4. * t * (1. - t);
    let thumb = center + vec2((15. - 2. * stretch) * (t - 0.5), 0.);
    painter.rect_filled(
        Rect::from_center_size(thumb, vec2(13. + 2. * stretch, 13.)),
        7.,
        handle,
    );
    if t > 0.5 {
        let a = 2. * t - 1.;
        let c = center - vec2(7.5, 0.);
        let color = ink.on_accent.gamma_multiply(0.76 * a);
        let dx = vec2(2. * a, 0.);
        let dy = vec2(0., 2.85 * a);
        painter.add(egui::Shape::convex_polygon(
            vec![c - dy, c + dx, c + dy, c - dx],
            color,
            Stroke::NONE,
        ));
    }
}

pub fn switch(ui: &mut Ui, label: &str, value: bool, enabled: bool) -> Response {
    let ink = Ink::new(ui);
    ui.add_enabled_ui(enabled, |ui| {
        let (rect, r) =
            ui.allocate_exact_size(vec2(ui.available_width(), 42.), egui::Sense::click());
        r.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ui.is_enabled(), value, label)
        });
        if r.hovered() {
            ui.painter().rect_filled(rect, 10., ink.wash);
        }
        ink.focus(ui, rect, &r);
        line(
            ui.painter(),
            rect.left_center() + vec2(5., 0.),
            rect.width() - 60.,
            label,
            FontId::proportional(14.),
            ink.text,
        );
        switch_track(ui, &r, rect.right_center() - vec2(22., 0.), value);
        r.on_hover_cursor(egui::CursorIcon::PointingHand)
    })
    .inner
}
