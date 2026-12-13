//! Short-lived feedback for the visible lake. No timer runs between notices.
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
    paint(ctx, "live-speech-notice", &notice.text(english), fill, ink);
}

pub(crate) fn imported(ctx: &egui::Context, english: bool, night: bool, since: std::time::Instant) {
    let remaining = std::time::Duration::from_secs(7).saturating_sub(since.elapsed());
    if remaining.is_zero() {
        return;
    }
    crate::pacing::deadline(ctx, remaining);
    let text = if english {
        "Settings carried over. Sign in again and re-enter any service keys."
    } else {
        "已沿用旧版设置。账号需要重新登录，密钥需重新填写。"
    };
    let c = egui::Color32::from_rgb;
    let (fill, ink) = if night {
        (c(43, 38, 65), c(230, 222, 255))
    } else {
        (c(240, 235, 252), c(70, 53, 105))
    };
    paint(ctx, "settings-carried-over", text, fill, ink);
}

fn paint(
    ctx: &egui::Context,
    id: &'static str,
    text: &str,
    fill: egui::Color32,
    ink: egui::Color32,
) {
    egui::Area::new(id.into())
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
                    ui.label(egui::RichText::new(text).color(ink).size(13.));
                });
        });
}
