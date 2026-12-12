use crate::settings_ui::{self, Ink};
use eframe::egui::{self, Stroke, Ui, vec2};

// A low moon breaking into short reflections. Reserve rose for the
// irreversible action, keeping the default keyboard target on Cancel.
fn moon(ui: &mut Ui, ink: Ink) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 94.), egui::Sense::hover());
    let p = ui.painter();
    let c = r.center() - vec2(0., 6.);
    for (radius, a) in [(40., 0.025), (32., 0.045), (23., 0.065)] {
        p.circle_filled(c, radius, ink.rose.gamma_multiply(a));
    }
    let horizon = c.y + 9.;
    p.with_clip_rect(p.clip_rect().intersect(r.with_max_y(horizon)))
        .circle_stroke(c, 17., Stroke::new(1.45, ink.rose));
    for (i, (x, w)) in [(0., 76.), (-3., 20.), (4., 13.), (-1., 9.), (2., 4.)]
        .into_iter()
        .enumerate()
    {
        let y = horizon + 0.5 + 4. * i as f32;
        let color = if i == 0 { ink.quiet } else { ink.rose };
        p.hline(
            c.x + x - w..=c.x + x + w,
            y,
            Stroke::new(1., color.gamma_multiply(0.82 - i as f32 * 0.12)),
        );
    }
    for (x, y, r) in [
        (-62., 1., 1.),
        (-38., -4., 1.7),
        (-45., -15., 0.8),
        (34., -15., 1.3),
        (54., -1., 0.9),
    ] {
        p.circle_filled(c + vec2(x, y), r, ink.secondary.gamma_multiply(0.8));
    }
}

pub(crate) fn show(
    ui: &mut Ui,
    english: bool,
    review: &mut Option<u64>,
    current: u64,
    pending: bool,
) -> Option<u64> {
    let tr = |zh, en| if english { en } else { zh };
    let ink = Ink::new(ui);
    let width = ui.available_width().min(350.);
    ui.add_space(if ui.ctx().content_rect().height() > 600. {
        46.
    } else {
        14.
    });
    moon(ui, ink);
    ui.vertical_centered(|ui| {
        let title = tr("清除当前档案？", "Clear this profile?");
        ui.label(egui::RichText::new(title)
            .font(settings_ui::section_font(ui, 21.))
            .color(ink.text));
        ui.add_space(8.);
        ui.set_max_width(width);
        let detail = tr(
            "将删除本档案中的设置、登录信息、历史、托管素材和备份。",
            "Settings, sign-in details, history, managed assets and backups in this profile will be deleted.",
        );
        ui.label(egui::RichText::new(detail).size(14.).color(ink.secondary));
        ui.add_space(2.);
        let warning = tr("清除后无法撤销。", "This cannot be undone.");
        ui.label(egui::RichText::new(warning).size(14.).color(ink.rose));
        ui.add_space(20.);
        ui.horizontal(|ui| {
            let space = ui.spacing().item_spacing.x;
            let cancel_width = if english { 96. } else { 124. };
            let confirm_width = width - cancel_width - space;
            let cancel = ui.add(ink.primary(tr("取消","Cancel"))
                .min_size(vec2(cancel_width,38.))
                .corner_radius(19));
            if ui.data_mut(|d| d.remove_temp::<bool>("open-profile-clear".into()).unwrap_or(false)) {
                cancel.request_focus();
            }
            let cancelled = cancel.clicked() || settings_ui::back_key(ui);
            resolve(review, current, cancelled, || {
                let caption = tr("确认永久清除","Confirm permanent deletion");
                let button = egui::Button::new(egui::RichText::new(caption).size(13.5).color(ink.rose))
                    .stroke(Stroke::new(1.,ink.rose.gamma_multiply(0.4)))
                    .fill(ink.rose.gamma_multiply(0.05))
                    .min_size(vec2(confirm_width,38.))
                    .corner_radius(19);
                ui.add_enabled(!pending, button).clicked()
            })
        }).inner
    }).inner
}

pub(crate) fn resolve(
    review: &mut Option<u64>,
    current: u64,
    cancelled: bool,
    confirm: impl FnOnce() -> bool,
) -> Option<u64> {
    let revision = (*review)?;
    if cancelled || current != revision {
        *review = None;
        return None;
    }
    if confirm() { review.take() } else { None }
}

#[cfg(test)]
mod tests {
    #[test]
    fn cancellation_and_expiry_never_reach_confirmation() {
        for (current, cancelled) in [(7, true), (8, false)] {
            let mut review = Some(7);
            assert_eq!(
                super::resolve(&mut review, current, cancelled, || panic!()),
                None
            );
            assert_eq!(review, None);
        }
    }
}
