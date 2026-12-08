//! The five writable settings of the isolated native candidate. The controller
//! is authoritative; no snapshot is edited in place and no provider call is made.
use crate::bridge::View;
use danmakuvoice::{AppearancePreference as Theme, LanguagePreference as Language, PreviewAction};
use eframe::egui::{self, Response, Ui};

pub fn controls(ui: &mut Ui, state: &View, enabled: bool) -> Option<PreviewAction> {
    draw(ui, state, enabled, |_, _| {})
}

fn draw(
    ui: &mut Ui,
    state: &View,
    enabled: bool,
    mut widget: impl FnMut(&'static str, &Response),
) -> Option<PreviewAction> {
    let mut action = None;
    let tr = |zh: &'static str, en: &'static str| if state.english { en } else { zh };
    ui.add_enabled_ui(enabled, |ui| {
        ui.strong(tr("外观", "Appearance"));
        ui.horizontal_wrapped(|ui| {
            for (id, day, theme, label) in [
                ("system", None, Theme::System, tr("跟随系统", "System")),
                ("day", Some(true), Theme::Light, tr("晨雾", "Mist")),
                ("night", Some(false), Theme::Dark, tr("夜幕", "Night")),
            ] {
                let resp = ui.selectable_label(state.day == day, label);
                widget(id, &resp);
                if resp.clicked() && state.day != day {
                    action = Some(PreviewAction::Appearance(theme));
                }
            }
        });
        ui.separator();
        ui.strong(tr("界面语言", "Interface language"));
        ui.horizontal_wrapped(|ui| {
            for (id, english, language, label) in [
                ("zh", false, Language::Chinese, "简体中文"),
                ("en", true, Language::English, "English"),
            ] {
                let resp = ui.selectable_label(state.english == english, label);
                widget(id, &resp);
                if resp.clicked() && state.english != english {
                    action = Some(PreviewAction::Language(language));
                }
            }
        });
        ui.separator();
        let mut speech = state.speech;
        let resp = ui.checkbox(&mut speech, tr("播报弹幕", "Read messages aloud"));
        widget("speech", &resp);
        if resp.changed() {
            action = Some(PreviewAction::Speech(speech));
        }
        let mut muted = state.muted || state.volume == 0;
        let resp = ui.checkbox(&mut muted, tr("静音", "Mute"));
        widget("mute", &resp);
        if resp.changed() {
            action = Some(PreviewAction::Muted(muted));
        }

        // Keep the drag position local until release: the bridge intentionally
        // disables subsequent actions while a validated write is pending.
        let id = ui.make_persistent_id("preview-volume-drag");
        let dragging = ui.data(|d| d.get_temp::<u8>(id));
        let mut volume = dragging.unwrap_or(state.volume);
        let resp = ui.add(
            egui::Slider::new(&mut volume, 0..=100)
                .text(tr("播报音量", "Volume"))
                .suffix("%"),
        );
        widget("volume", &resp);
        if enabled && resp.dragged() {
            ui.data_mut(|d| d.insert_temp(id, volume));
        } else {
            ui.data_mut(|d| d.remove::<u8>(id));
            if enabled && (resp.changed() || resp.drag_stopped()) && volume != state.volume {
                action = Some(PreviewAction::VolumePercent(volume));
            }
        }
    });
    if enabled { action } else { None }
}

#[cfg(feature = "qa-fixtures")]
pub fn overlay_controls(
    ui: &mut Ui,
    english: bool,
    preview: &mut Option<crate::overlay_preview::OverlayPreview>,
    error: &mut Option<String>,
) {
    use crate::overlay_preview::{Command, OverlayPreview, Status, SubmitError};

    let tr = |zh: &'static str, en: &'static str| if english { en } else { zh };
    ui.heading(tr("OBS 本地叠加层预览", "Local OBS overlay preview"));
    ui.label(tr(
        "仅用于空白预览，不连接 OBS 或直播间。五分钟后自动关闭。",
        "Empty preview only. Does not connect to OBS or a live room. Closes after five minutes.",
    ));
    let status = preview
        .as_ref()
        .map_or(Status::Idle, OverlayPreview::status);
    let command = match status {
        Status::Idle | Status::Failed(_) | Status::Closed => {
            if let Status::Failed(message) = &status {
                ui.label(message);
            }
            ui.button(tr("启动本地预览", "Start local preview"))
                .clicked()
                .then_some(Command::Start)
        }
        Status::Starting => {
            ui.label(tr("正在启动…", "Starting…"));
            None
        }
        Status::Stopping => {
            ui.label(tr("正在关闭…", "Stopping…"));
            None
        }

        Status::Running { generation, port } => {
            ui.label(format!("{} {port}", tr("本地端口", "Local port")));
            if ui.button(tr("复制本地链接", "Copy local link")).clicked() {
                // Resolve only a still-current capability. Never open a
                // browser, show it in the UI, or clear the user's clipboard.
                match preview
                    .as_ref()
                    .and_then(|worker| worker.copyable_url(&generation))
                {
                    Some(url) => {
                        *error = None;
                        ui.ctx().copy_text(url.to_string());
                    }
                    None => {
                        *error = Some(
                            tr(
                                "链接已失效，未复制。请重新启动预览。",
                                "This link expired and wasn’t copied. Restart the preview.",
                            )
                            .into(),
                        )
                    }
                }
            }
            ui.button(tr("停止本地预览", "Stop local preview"))
                .clicked()
                .then_some(Command::Stop)
        }
    };
    if let Some(command) = command {
        if matches!(command, Command::Start)
            && preview
                .as_ref()
                .is_none_or(|p| matches!(p.status(), Status::Closed | Status::Failed(_)))
        {
            *error = None;
            let ctx = ui.ctx().clone();
            match OverlayPreview::new(move || ctx.request_repaint()) {
                Ok(worker) => *preview = Some(worker),
                Err(message) => *error = Some(message),
            }
        }
        if let Some(worker) = preview
            && let Err(err) = worker.submit(command)
        {
            *error = Some(
                match err {
                    SubmitError::Busy => tr("稍候再试。", "Try again in a moment."),
                    SubmitError::Closed => tr("预览后台已关闭。", "The preview worker has closed."),
                }
                .into(),
            );
        }
    }
    if let Some(error) = error.as_deref() {
        ui.label(error);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2};

    fn view() -> View {
        View {
            day: None,
            english: false,
            volume: 0,
            muted: false,
            speech: false,
            revision: 1,
            voices: Default::default(),
            rule_toggles: Default::default(),
            readings: Default::default(),
            onboarding: Default::default(),
            #[cfg(feature = "qa-fixtures")]
            demo_preset: None,
            history: Default::default(),
        }
    }

    // Drive real egui buttons using the preceding frame's laid-out bounds.
    // This is a headless widget test, not evidence for Windows visual fidelity.
    fn click(name: &str, enabled: bool, state: &View) -> Option<PreviewAction> {
        let ctx = Context::default();
        let mut bounds = None;
        let mut action = None;
        let mut pos = Pos2::ZERO;
        for frame in 0..3 {
            let events = match frame {
                0 => vec![],
                _ => vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed: frame == 1,
                        modifiers: Modifiers::default(),
                    },
                ],
            };
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(400., 600.))),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                let next = draw(ui, state, enabled, |id, resp| {
                    if id == name {
                        bounds = Some(resp.rect);
                    }
                });
                if next.is_some() {
                    action = next;
                }
            });
            output.textures_delta.clear(); // headless test: no renderer to consume uploads
            let box_ = bounds.expect("widget present");
            pos = if name == "volume" {
                pos2(box_.left() + 35.0, box_.center().y)
            } else {
                box_.center()
            };
        }
        action
    }

    #[test]
    fn native_controls_emit_typed_actions_without_mutating_snapshot() {
        let s = view();
        assert!(matches!(
            click("day", true, &s),
            Some(PreviewAction::Appearance(Theme::Light))
        ));
        assert!(matches!(
            click("en", true, &s),
            Some(PreviewAction::Language(Language::English))
        ));
        assert!(matches!(
            click("speech", true, &s),
            Some(PreviewAction::Speech(true))
        ));
        assert!(matches!(
            click("mute", true, &s),
            Some(PreviewAction::Muted(false))
        ));
        assert!(matches!(
            click("volume", true, &s),
            Some(PreviewAction::VolumePercent(1..=100))
        ));
        assert!(click("zh", true, &s).is_none());
        assert!(click("night", false, &s).is_none());
    }
}
