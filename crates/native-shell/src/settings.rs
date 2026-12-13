//! General settings and appearance and sound controls backed by the controller snapshot.
mod appearance;
use crate::bridge::View;
use crate::settings_ui::Ink;
use danmakuvoice::{AppearancePreference as Theme, LanguagePreference as Language, PreviewAction};
use eframe::egui::{self, Response, Ui};

#[derive(Clone, Copy)]
struct VolumeDrag {
    value: u8,
    edited: bool,
    revision: u64,
    frame: u64,
    widget: egui::Id,
}

pub fn controls(ui: &mut Ui, state: &View, enabled: bool) -> Option<PreviewAction> {
    draw(ui, state, enabled, |_, _| {})
}

pub(super) fn language_choices(
    ui: &mut Ui,
    current_english: bool,
    mut widget: impl FnMut(&'static str, &Response),
) -> Option<PreviewAction> {
    let mut action = None;
    ui.horizontal_wrapped(|ui| {
        for (id, english, language, label) in [
            ("zh", false, Language::Chinese, "简体中文"),
            ("en", true, Language::English, "English"),
        ] {
            let ink = Ink::new(ui);
            let selected = current_english == english;
            let text = egui::RichText::new(label).size(13.).color(if selected {
                ink.on_accent
            } else {
                ink.text
            });
            let button = egui::Button::new(text)
                .selected(selected)
                .corner_radius(17)
                .min_size(egui::vec2(78., 34.));
            let resp = ui.add(if selected {
                button.fill(ink.accent).stroke(egui::Stroke::NONE)
            } else if ui.visuals().dark_mode {
                button.frame_when_inactive(false)
            } else {
                button
                    .fill(crate::onboarding::footer_glass(ui))
                    .stroke(egui::Stroke::new(1., ink.line))
            });
            widget(id, &resp);
            if resp.clicked() && current_english != english {
                action = Some(PreviewAction::Language(language));
            }
        }
    });
    action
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
        ui.horizontal(|ui| {
            let width = ((ui.available_width() - ui.spacing().item_spacing.x * 2.) / 3.)
                .floor()
                .max(56.);
            for (id, day, theme, label) in [
                ("system", None, Theme::System, tr("跟随系统", "System")),
                ("day", Some(true), Theme::Light, tr("晨雾", "Mist")),
                ("night", Some(false), Theme::Dark, tr("夜幕", "Night")),
            ] {
                let resp = appearance::swatch(ui, width, label, day, state.day == day);
                widget(id, &resp);
                if resp.clicked() && state.day != day {
                    action = Some(PreviewAction::Appearance(theme));
                }
            }
        });
        ui.separator();
        ui.horizontal(|ui| {
            let width = ui.available_width();
            let right = if state.english { 101. } else { 96. };
            let left = (width - ui.spacing().item_spacing.x - right).max(66.);
            let mut speech = state.speech;
            let resp = crate::settings_ui::toggle(
                ui,
                &mut speech,
                tr("播报弹幕", "Read messages aloud"),
                left,
            );
            widget("speech", &resp);
            if resp.changed() {
                action = Some(PreviewAction::Speech(speech));
            }
            let mut muted = state.muted || state.volume == 0;
            let resp = crate::settings_ui::toggle(ui, &mut muted, tr("静音", "Mute"), right);
            widget("mute", &resp);
            if resp.changed() {
                action = Some(PreviewAction::Muted(muted));
            }
        });
        let (response, adjustment) = volume_control(ui, state, enabled, tr("播报音量", "Volume"));
        widget("volume", &response);
        if adjustment.is_some() {
            action = adjustment;
        }
    });
    if enabled { action } else { None }
}

fn volume_control(
    ui: &mut Ui,
    state: &View,
    enabled: bool,
    label: &str,
) -> (Response, Option<PreviewAction>) {
    // Keep the drag position local until release: the bridge intentionally
    // disables subsequent actions while a validated write is pending.
    let id = ui.make_persistent_id("preview-volume-drag");
    let frame = ui.ctx().cumulative_frame_nr();
    let draft = ui.data(|d| d.get_temp::<VolumeDrag>(id));
    let can_edit = enabled && ui.input(|i| i.focused && !i.key_pressed(egui::Key::Escape));
    let dragging = draft
        .filter(|d| can_edit && d.revision == state.revision && frame.saturating_sub(d.frame) <= 1);
    if dragging.is_none()
        && let Some(draft) = draft
        && ui.ctx().is_being_dragged(draft.widget)
    {
        // Losing the pane, the revision, or write permission cancels only
        // this capture; an unrelated drag must not be interrupted.
        ui.ctx().stop_dragging();
    }
    // Muting preserves the stored gain for the mute toggle, but the slider
    // displays and edits audible gain. In particular, choosing the old gain
    // while muted must still send VolumePercent (which also unmutes).
    let audible_volume = if state.muted { 0 } else { state.volume };
    let mut volume = dragging.map_or(audible_volume, |d| d.value);
    let accept_input = can_edit && (draft.is_none() || dragging.is_some());
    let resp = crate::settings_ui::master_gain(ui, label, &mut volume, accept_input);
    let mut action = None;
    // The rail accepts same-frame clicks. A slower click also has a
    // press-only frame before egui crosses the click-and-drag threshold.
    // Keep all those intermediate positions local until physical release.
    let pressed = resp.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down());
    if accept_input && (pressed || resp.dragged()) {
        let widget = ui.ctx().dragged_id().unwrap_or(resp.id);
        ui.data_mut(|d| {
            d.insert_temp(
                id,
                VolumeDrag {
                    value: volume,
                    edited: volume != audible_volume || dragging.is_some_and(|d| d.edited),
                    revision: state.revision,
                    frame,
                    widget,
                },
            )
        });
    } else {
        ui.data_mut(|d| d.remove::<VolumeDrag>(id));
        // Escape, losing capture and a physical release all stop an egui
        // drag. Only the last commits. An explicit excursion back to zero
        // replaces a preserved muted gain; an untouched zero does not.
        let changed = if resp.drag_stopped() {
            resp.drag_stopped_by(egui::PointerButton::Primary)
                && dragging.is_some_and(|d| {
                    volume != audible_volume || (d.edited && state.muted && state.volume != 0)
                })
        } else if let Some(d) = dragging {
            resp.clicked_by(egui::PointerButton::Primary)
                && (volume != audible_volume || (d.edited && state.muted && state.volume != 0))
        } else {
            // Keyboard edits and the numeric field need no pointer drag.
            !resp.dragged() && resp.changed() && volume != audible_volume
        };
        if can_edit && changed {
            action = Some(PreviewAction::VolumePercent(volume));
        }
    }
    // egui surrenders the focus of a disabled widget. Restore only this
    // rail after its own short write, never after a page change, blur,
    // another control taking focus or a new pointer/key navigation.
    let rail = resp.id;
    let restore = rail.with("refocus");
    let pending = ui.data_mut(|d| d.remove_temp::<u64>(restore));
    if action.is_some() && resp.has_focus() {
        ui.data_mut(|d| d.insert_temp(restore, frame));
    } else if let Some(previous) = pending
        && frame.saturating_sub(previous) <= 1
        && ui.memory(|m| m.focused().is_none_or(|target| target == rail))
        && ui.input(|i| {
            i.focused
                && !i.pointer.any_pressed()
                && !i.key_pressed(egui::Key::Tab)
                && !i.key_pressed(egui::Key::Escape)
        })
    {
        if enabled {
            resp.request_focus();
        } else {
            ui.data_mut(|d| d.insert_temp(restore, frame));
        }
    }
    (resp, action)
}

mod clipboard;
pub use clipboard::Diagnostics;

pub(super) fn general(
    ui: &mut Ui,
    bridge: &mut crate::bridge::Bridge,
    pane: &mut crate::backup::BackupPane,
    english: bool,
    height: f32,
    save: impl FnOnce() -> Result<Option<std::path::PathBuf>, String>,
    open: impl FnOnce() -> Result<Option<std::path::PathBuf>, String>,
) -> bool {
    use crate::backup::RestoreAction;
    let Some(v) = &bridge.view else { return false };
    let revision = v.revision;
    let info = v.about.clone();
    // Keep the version baseline inside the standard 740-point sheet.
    ui.spacing_mut().item_spacing.y = 4.;
    let top = ui.cursor().top();
    let tr = |zh, en| if english { en } else { zh };
    let ink = Ink::new(ui);
    let reviewing = pane.reviewing();
    let mut about = false;
    if !reviewing {
        ui.horizontal(|ui| {
            crate::settings_ui::section(
                ui,
                crate::settings_ui::Glyph::Appearance,
                tr("外观与声音", "Appearance & sound"),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                about = ui
                    .add(
                        egui::Button::new(
                            egui::RichText::new(tr("关于", "About"))
                                .size(13.5)
                                .color(ink.accent),
                        )
                        .frame_when_inactive(false)
                        .corner_radius(16)
                        .min_size(egui::vec2(64., 32.)),
                    )
                    .clicked();
            });
        });
        if let Some(action) = controls(ui, v, !bridge.pending) {
            bridge.submit(action);
        }
        ui.horizontal(|ui| {
            ui.label(tr("语言", "Language"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                for (label, en, value) in [
                    ("English", true, Language::English),
                    ("简体中文", false, Language::Chinese),
                ] {
                    let selected = english == en;
                    let text = egui::RichText::new(label).size(13.5).color(if selected {
                        ink.accent
                    } else {
                        ink.secondary
                    });
                    let button = egui::Button::new(text)
                        .selected(selected)
                        .frame_when_inactive(selected)
                        .corner_radius(16);
                    if ui.add_enabled(!bridge.pending, button).clicked() && !selected {
                        bridge.submit(PreviewAction::Language(value));
                    }
                }
            });
        });
        #[cfg(windows)]
        bridge.startup_control(ui, english);
        ui.separator();
    }
    ui.add_space(4.);
    let enabled = !bridge.pending;
    let (export, restore) = pane.controls(ui, english, enabled);
    if export {
        pane.select_export(save, |path| bridge.export_backup(path));
    }
    match restore {
        Some(action @ (RestoreAction::Choose | RestoreAction::ChooseLegacy)) => match open() {
            Ok(Some(path)) => {
                let accepted = if matches!(action, RestoreAction::ChooseLegacy) {
                    bridge.prepare_legacy(revision, path)
                } else {
                    bridge.prepare_restore(revision, path)
                };
                if accepted {
                    pane.checking_restore();
                } else {
                    pane.restore_failed();
                }
            }
            Ok(None) => {}
            Err(_) => pane.restore_failed(),
        },
        Some(RestoreAction::Confirm(prepared)) => {
            if !bridge.apply_restore(prepared) {
                pane.restore_failed();
            }
        }
        None => {}
    }
    if reviewing {
        return false;
    }
    // Keep the first diagnostic action with its heading in short drawers.
    // Use the content origin, so scrolling never changes the layout.
    let remaining = top + height - ui.cursor().top();
    if (0. ..60.).contains(&remaining) {
        ui.add_space(remaining);
    }
    ui.add_space(2.);
    ui.separator();
    diagnostics(ui, bridge, english);
    ui.add_space(2.);
    ui.separator();
    let data_id = ui.make_persistent_id("general-profile-disclosure");
    let mut expanded = ui.data(|d| d.get_temp::<bool>(data_id).unwrap_or(false));
    crate::settings_ui::disclosure(
        ui,
        &mut expanded,
        tr("档案数据", "Profile data"),
        tr("清空当前档案", "Clear profile"),
        |ui| {
            ui.label(
                egui::RichText::new(tr(
                    "清除会移除整个当前档案。只想恢复默认播报内容，请到「播报规则」。",
                    "Clears this entire profile. For default speech rules, open Speech rules.",
                ))
                .color(ink.secondary)
                .size(12.5),
            );
            bridge.profile_clear_control(ui, english);
        },
    );
    ui.data_mut(|d| d.insert_temp(data_id, expanded));
    ui.add_space((top + height - ui.cursor().top() - 42.).max(5.));
    bridge.version_row.show(ui, &info, english, true);
    about
}

pub(super) fn startup_switch(ui: &mut Ui, label: &str, value: bool, enabled: bool) -> bool {
    crate::settings_ui::switch(ui, label, value, enabled).clicked()
}

pub fn diagnostics(ui: &mut egui::Ui, bridge: &mut crate::bridge::Bridge, english: bool) {
    if bridge.diagnostics.show(
        ui,
        english,
        !bridge.pending && bridge.view.is_some(),
        clipboard::write,
    ) {
        bridge.submit_diagnostics();
    }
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
                    .and_then(|worker| worker.copy_with(&generation, clipboard::write))
                {
                    Some(result) => {
                        *error = result.err().map(|_| clipboard::failed(english).into());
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
            chat: None,
            about: crate::about::AboutInfo {
                version: env!("CARGO_PKG_VERSION").into(),
                checks: false,
                store: false,
                data_dir: String::new(),
            },
            day: None,
            english: false,
            volume: 0,
            muted: false,
            moderation_enabled: false,
            speech: false,
            revision: 1,
            console: Default::default(),
            overlay: Default::default(),
            obs_settings: Default::default(),
            obs_has_password: false,
            voices: Default::default(),
            rule_toggles: Default::default(),
            readings: Default::default(),
            onboarding: Default::default(),
            #[cfg(feature = "qa-fixtures")]
            demo_preset: None,
            history: Default::default(),
        }
    }

    struct Frame {
        rect: Rect,
        action: Option<PreviewAction>,
        text: Vec<String>,
    }

    impl Frame {
        fn painted_volume(&self) -> u8 {
            self.text
                .windows(2)
                .find_map(|pair| {
                    (pair[1] == "%")
                        .then(|| pair[0].parse::<u8>().ok())
                        .flatten()
                })
                .unwrap_or_else(|| panic!("volume percentage missing in {:?}", self.text))
        }
    }

    fn collect_text(shape: &egui::Shape, out: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(t) => out.push(t.galley.text().to_owned()),
            egui::Shape::Vec(v) => v.iter().for_each(|s| collect_text(s, out)),
            _ => {}
        }
    }

    // Uses actual laid-out coordinates, not a Windows visual-fidelity test.
    fn frame(ctx: &Context, id: &str, state: &View, enabled: bool, events: Vec<Event>) -> Frame {
        let mut rect = None;
        let mut action = None;
        let mut output = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(400., 600.))),
                // Winit reports focus both as aggregate state and as an event.
                focused: !events.contains(&Event::WindowFocused(false)),
                events,
                ..Default::default()
            },
            |ui| {
                action = draw(ui, state, enabled, |widget, response| {
                    if widget == id {
                        rect = Some(response.rect);
                    }
                });
            },
        );
        output.textures_delta.clear(); // no renderer consumes uploads in this headless harness
        let mut text = Vec::new();
        for shape in &output.shapes {
            collect_text(&shape.shape, &mut text);
        }
        Frame {
            rect: rect.expect("widget present"),
            action,
            text,
        }
    }

    fn pointer(pos: Pos2, pressed: bool) -> Vec<Event> {
        vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::default(),
            },
        ]
    }

    fn click(name: &str, enabled: bool, state: &View) -> Option<PreviewAction> {
        let ctx = Context::default();
        let rect = frame(&ctx, name, state, enabled, vec![]).rect;
        let pos = if name == "volume" {
            pos2(rect.left() + 35.0, rect.center().y)
        } else {
            rect.center()
        };
        let down = frame(&ctx, name, state, enabled, pointer(pos, true)).action;
        let up = frame(&ctx, name, state, enabled, pointer(pos, false)).action;
        assert!(
            !(down.is_some() && up.is_some()),
            "one click must not save twice"
        );
        up.or(down)
    }

    #[test]
    fn mute_projects_zero_but_unmuting_keeps_the_saved_gain() {
        let mut state = view();
        state.volume = 67;
        state.muted = true;
        let ctx = Context::default();
        let muted = frame(&ctx, "volume", &state, true, vec![]);
        assert!(muted.action.is_none());
        assert_eq!(muted.painted_volume(), 0);
        assert!(matches!(
            click("mute", true, &state),
            Some(PreviewAction::Muted(false))
        ));
        state.muted = false; // simulate the authoritative reply
        let unmuted = frame(&ctx, "volume", &state, true, vec![]);
        assert!(unmuted.action.is_none());
        assert_eq!(unmuted.painted_volume(), 67);
    }

    #[test]
    fn dragging_while_muted_submits_only_the_final_audible_gain() {
        let mut state = view();
        state.volume = 76;
        state.muted = true;
        let ctx = Context::default();
        let rect = frame(&ctx, "volume", &state, true, vec![]).rect;
        let at = |x| pos2(rect.left() + x, rect.center().y);
        assert!(
            frame(&ctx, "volume", &state, true, pointer(at(20.), true))
                .action
                .is_none()
        );
        let mut last_gain = 0;
        for x in [30., 55., 70.] {
            let draft = frame(
                &ctx,
                "volume",
                &state,
                true,
                vec![Event::PointerMoved(at(x))],
            );
            assert!(
                draft.action.is_none(),
                "do not block later drag frames with a pending write"
            );
            let gain = draft.painted_volume();
            assert!(
                gain > last_gain,
                "drag must advance from {last_gain} to {gain}"
            );
            last_gain = gain;
        }
        let up = frame(&ctx, "volume", &state, true, pointer(at(70.), false));
        assert!(matches!(
            up.action,
            Some(PreviewAction::VolumePercent(value)) if value == last_gain
        ));
        let pending = frame(&ctx, "volume", &state, false, vec![]);
        assert!(pending.action.is_none());
        assert_eq!(pending.painted_volume(), 0);
    }

    #[test]
    fn explicit_drag_back_to_zero_replaces_the_muted_gain_but_clicking_zero_does_not() {
        let mut state = view();
        state.volume = 67;
        state.muted = true;
        let ctx = Context::default();
        let rect = frame(&ctx, "volume", &state, true, vec![]).rect;
        let at = |x| pos2(rect.left() + x, rect.center().y);

        let gesture = |events| frame(&ctx, "volume", &state, true, events);
        assert!(gesture(pointer(at(1.), true)).action.is_none());
        assert!(gesture(pointer(at(1.), false)).action.is_none());
        assert!(gesture(pointer(at(1.), true)).action.is_none());
        let excursion = gesture(vec![Event::PointerMoved(at(62.))]);
        assert!(excursion.action.is_none() && excursion.painted_volume() > 0);
        let back = gesture(vec![Event::PointerMoved(at(1.))]);
        assert!(back.action.is_none());
        assert_eq!(back.painted_volume(), 0);
        assert!(matches!(
            gesture(pointer(at(1.), false)).action,
            Some(PreviewAction::VolumePercent(0))
        ));
    }

    #[test]
    fn disabling_a_drag_drops_the_draft_and_does_not_replay_its_release() {
        let mut state = view();
        state.volume = 67;
        state.muted = true;
        let ctx = Context::default();
        let rect = frame(&ctx, "volume", &state, true, vec![]).rect;
        let at = |x| pos2(rect.left() + x, rect.center().y);
        let gesture = |enabled, events| frame(&ctx, "volume", &state, enabled, events);
        assert!(gesture(true, pointer(at(12.), true)).action.is_none());
        assert!(gesture(true, vec![Event::PointerMoved(at(40.))]).painted_volume() > 0);
        let disabled = gesture(false, vec![Event::PointerMoved(at(70.))]);
        assert!(disabled.action.is_none());
        assert_eq!(disabled.painted_volume(), 0);
        assert!(gesture(true, pointer(at(70.), false)).action.is_none());
        assert_eq!(gesture(true, vec![]).painted_volume(), 0);
        assert!(gesture(true, pointer(at(48.), true)).action.is_none());
        assert!(matches!(
            gesture(true, pointer(at(48.), false)).action,
            Some(PreviewAction::VolumePercent(1..=100))
        ));
    }

    #[test]
    fn cancelled_or_stale_drags_do_not_commit_on_release() {
        for interrupted_by in [
            "escape",
            "escape_and_release",
            "revision",
            "hidden",
            "focus_loss",
        ] {
            let mut state = view();
            state.volume = 67;
            state.muted = true;
            let ctx = Context::default();
            let rect = frame(&ctx, "volume", &state, true, vec![]).rect;
            let at = |x| pos2(rect.left() + x, rect.center().y);
            assert!(
                frame(&ctx, "volume", &state, true, pointer(at(30.), true))
                    .action
                    .is_none()
            );
            let draft = frame(
                &ctx,
                "volume",
                &state,
                true,
                vec![Event::PointerMoved(at(62.))],
            );
            assert!(draft.painted_volume() > 0 && draft.action.is_none());
            match interrupted_by {
                "escape" | "escape_and_release" => {
                    let cancel = Event::Key {
                        key: egui::Key::Escape,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::default(),
                    };
                    let mut events = vec![cancel];
                    if interrupted_by == "escape_and_release" {
                        events.extend(pointer(at(62.), false));
                    }
                    assert!(frame(&ctx, "volume", &state, true, events).action.is_none());
                }
                "revision" => {
                    state.revision += 1;
                    state.volume = 56;
                    state.muted = false;
                }
                "focus_loss" => {
                    let unfocused = frame(
                        &ctx,
                        "volume",
                        &state,
                        true,
                        vec![Event::WindowFocused(false)],
                    );
                    assert!(unfocused.action.is_none());
                    assert_eq!(unfocused.painted_volume(), 0);
                }
                "hidden" => {
                    // A different drawer was visible; no volume widget got a frame.
                    ctx.run_ui(RawInput::default(), |_| {})
                        .textures_delta
                        .clear();
                }
                _ => unreachable!(),
            }
            let up = frame(&ctx, "volume", &state, true, pointer(at(62.), false));
            assert!(up.action.is_none(), "stale {interrupted_by} release");
            let idle = frame(&ctx, "volume", &state, true, vec![]);
            assert_eq!(
                idle.painted_volume(),
                if state.muted { 0 } else { state.volume }
            );
        }
    }

    #[test]
    fn master_gain_keeps_the_release_position_when_capture_also_moves_the_pointer() {
        let mut state = view();
        state.volume = 71;
        state.muted = false;
        let ctx = Context::default();
        let rect = frame(&ctx, "volume", &state, true, vec![]).rect;
        let at = |x| pos2(rect.left() + x, rect.center().y);
        let start = at(118.);
        let stop = at(62.);
        let hover = at(-50.);
        let draw_gain = |events| frame(&ctx, "volume", &state, true, events);
        assert!(draw_gain(pointer(start, true)).action.is_none());
        let drag = draw_gain(vec![Event::PointerMoved(stop)]);
        let expected = drag.painted_volume();
        assert!(drag.action.is_none() && (1..71).contains(&expected));

        // Windows can append a fresh hover when capture is released. It
        // belongs to the next interaction, even if both reach one 60 Hz tick.
        let mut hook = crate::click_target::ClickTarget::default();
        let mut raw = RawInput {
            events: pointer(stop, false),
            ..Default::default()
        };
        raw.events.push(Event::PointerMoved(hover));
        hook.prepare(&ctx, &mut raw);
        let released = draw_gain(raw.events);
        assert_eq!(released.painted_volume(), expected);
        assert!(matches!(released.action, Some(PreviewAction::VolumePercent(v)) if v == expected));
        let mut next = RawInput::default();
        hook.prepare(&ctx, &mut next);
        assert!(draw_gain(next.events).action.is_none());
        assert_eq!(ctx.input(|i| i.pointer.hover_pos()), Some(hover));
    }

    #[test]
    fn master_gain_fast_click_commits_once_and_allows_keyboard_adjustment() {
        let mut state = view();
        state.volume = 0;
        state.muted = false;
        let ctx = Context::default();
        let rect = frame(&ctx, "volume", &state, true, vec![]).rect;
        let p = pos2(rect.left() + 65., rect.center().y);
        let mut click = pointer(p, true);
        click.extend(pointer(p, false));
        let result = frame(&ctx, "volume", &state, true, click);
        let Some(PreviewAction::VolumePercent(value @ 1..=99)) = result.action else {
            panic!("fast click on track should set gain once");
        };
        assert_eq!(result.painted_volume(), value);
        assert!(
            frame(&ctx, "volume", &state, false, vec![])
                .action
                .is_none()
        );
        state.volume = value;
        assert!(frame(&ctx, "volume", &state, true, vec![]).action.is_none());
        let right = Event::Key {
            key: egui::Key::ArrowRight,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::default(),
        };
        assert!(
            matches!(frame(&ctx, "volume", &state, true, vec![right]).action,
            Some(PreviewAction::VolumePercent(v)) if v == value + 1)
        );
    }

    #[test]
    fn muted_slider_adjustment_can_restore_the_same_stored_gain() {
        // Calibrate using the actual rail layout (font/DPI independent). The
        // same position in a muted view must be an explicit unmuting write.
        let mut state = view();
        let Some(PreviewAction::VolumePercent(gain @ 1..=100)) = click("volume", true, &state)
        else {
            panic!("synthetic pointer must select a nonzero gain");
        };
        state.volume = gain;
        state.muted = true;
        assert!(matches!(
            click("volume", true, &state),
            Some(PreviewAction::VolumePercent(value)) if value == gain
        ));
        assert!(click("volume", false, &state).is_none());
        assert_eq!(state.volume, gain);
        assert!(state.muted);
        state.muted = false;
        assert!(click("volume", true, &state).is_none());
    }

    #[test]
    fn native_controls_emit_typed_actions_without_mutating_snapshot() {
        let s = view();
        assert!(matches!(
            click("day", true, &s),
            Some(PreviewAction::Appearance(Theme::Light))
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
        assert!(click("night", false, &s).is_none());
    }
}
