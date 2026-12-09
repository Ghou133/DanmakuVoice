use super::*;

pub struct Toast {
    target: ViewerTarget,
    message: String,
    error: bool,
    until: f64,
    pub(super) undo_room: Option<u64>,
    pub(super) pending: Option<Pending>,
}

impl Toast {
    pub(super) fn new(
        ctx: &egui::Context,
        target: &ViewerTarget,
        message: String,
        error: bool,
    ) -> Self {
        let duration = Duration::from_millis(if error { 8000 } else { 3600 });
        ctx.request_repaint_after(duration);
        Self {
            target: target.clone(),
            message,
            error,
            until: ctx.input(|i| i.time) + duration.as_secs_f64(),
            undo_room: None,
            pending: None,
        }
    }

    pub fn show(
        slot: &mut Option<Self>,
        ctx: &egui::Context,
        in_scope: impl FnOnce(&ViewerTarget) -> bool,
        english: bool,
        night: bool,
        ready: bool,
    ) -> Option<Request> {
        let toast = slot.as_mut()?;
        if !in_scope(&toast.target)
            || (toast.pending.is_none() && ctx.input(|i| i.time) >= toast.until)
        {
            *slot = None;
            return None;
        }
        if let Some(pending) = &toast.pending {
            if !ready {
                return None;
            }
            let result = pending.result(english)?;
            ctx.request_repaint();
            match result {
                Ok(view)
                    if pending.action == Action::Inspect
                        && view["user_id"]
                            .as_str()
                            .and_then(|uid| uid.parse::<u64>().ok())
                            == Some(toast.target.uid)
                        && view["room_id"].as_u64() == toast.undo_room
                        && view["muted"] == true
                        && view["can_moderate"] == true =>
                {
                    let (pending, req) =
                        Pending::start(&toast.target, Action::Unmute, toast.undo_room);
                    toast.pending = Some(pending);
                    return Some(req);
                }
                Ok(view) if pending.action == Action::Unmute && view["muted"] == false => {
                    *toast = Self::new(
                        ctx,
                        &toast.target,
                        if english {
                            "User unmuted"
                        } else {
                            "已解除禁言"
                        }
                        .into(),
                        false,
                    );
                }
                other => {
                    let message = other.err().unwrap_or_else(|| {
                        if english {
                            "Room or moderation status changed. Undo unavailable."
                        } else {
                            "直播间或管理状态已变更，无法撤销禁言"
                        }
                        .into()
                    });
                    *toast = Self::new(ctx, &toast.target, message, true);
                }
            }
        }
        let c = egui::Color32::from_rgb;
        let (fill, ink) = match (night, toast.error) {
            (true, true) => (c(32, 27, 46), c(235, 203, 147)),
            (true, false) => (c(245, 242, 248), c(22, 19, 29)),
            (false, true) => (c(160, 42, 60), egui::Color32::WHITE),
            (false, false) => (c(42, 35, 64), egui::Color32::WHITE),
        };
        let clicked = egui::Area::new("viewer-moderation-toast".into())
            .order(egui::Order::Foreground)
            .movable(false)
            .anchor(egui::Align2::CENTER_BOTTOM, [0., -176.])
            .show(ctx, |ui| {
                ui.set_max_width((ctx.content_rect().width() - 48.).clamp(80., 560.));
                egui::Frame::NONE
                    .fill(fill)
                    .corner_radius(20)
                    .inner_margin(egui::Margin::symmetric(18, 9))
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(egui::RichText::new(&toast.message).color(ink));
                            toast.undo_room.is_some()
                                && ui
                                    .add_enabled(
                                        ready,
                                        egui::Button::new(
                                            egui::RichText::new(if english {
                                                "Undo"
                                            } else {
                                                "撤销"
                                            })
                                            .underline()
                                            .color(ink),
                                        )
                                        .frame(false),
                                    )
                                    .clicked()
                        })
                        .inner
                    })
                    .inner
            })
            .inner;
        if clicked {
            let (pending, req) = Pending::start(&toast.target, Action::Inspect, None);
            toast.pending = Some(pending);
            Some(req)
        } else {
            None
        }
    }
}

pub(crate) fn show_toast(
    history: &mut crate::history::HistoryPane,
    b: &mut crate::bridge::Bridge,
    ctx: &egui::Context,
    english: bool,
    night: bool,
    interactive: bool,
) {
    let request = Toast::show(
        &mut history.moderation_toast,
        ctx,
        |target| {
            b.view
                .as_ref()
                .is_some_and(|v| v.moderation_enabled && v.history.session() == target.history)
                && b.room.as_ref().is_some_and(|room| {
                    room.running
                        && room.account_uid == target.account
                        && room.session == target.session
                        && room.history.session_id == target.history
                })
        },
        english,
        night,
        !b.pending && interactive,
    );
    if let Some(req) = request {
        history.clear_moderation();
        b.moderate_viewer(req);
    }
}
