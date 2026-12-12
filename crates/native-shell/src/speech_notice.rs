//! Short-lived playback feedback for the visible lake. No timer runs between notices.
use eframe::egui;

pub(crate) fn show(
    ctx: &egui::Context,
    room: Option<&danmakuvoice::NativeRoomFrame>,
    english: bool,
    night: bool,
) {
    let Some(notice) = room
        .filter(|room| room.running)
        .and_then(|room| room.speech_notice())
    else {
        return;
    };
    let remaining = notice.remaining();
    if remaining.is_zero() {
        return;
    }
    ctx.request_repaint_after(remaining);
    let c = egui::Color32::from_rgb;
    let (fill, ink) = if night {
        (c(32, 27, 46), c(235, 203, 147))
    } else {
        (c(160, 42, 60), egui::Color32::WHITE)
    };
    egui::Area::new("live-speech-notice".into())
        .order(egui::Order::Foreground)
        .movable(false)
        .interactable(false)
        .anchor(egui::Align2::RIGHT_TOP, [-20., 52.])
        .show(ctx, |ui| {
            ui.set_max_width((ctx.content_rect().width() * 0.44).clamp(80., 520.));
            egui::Frame::NONE
                .fill(fill)
                .corner_radius(16)
                .inner_margin(egui::Margin::symmetric(14, 8))
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new(notice.text(english))
                            .color(ink)
                            .size(13.),
                    );
                });
        });
}
