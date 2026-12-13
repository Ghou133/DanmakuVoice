//! The portable desktop uses its own marked directory beside the executable.
//! Empty profiles start without a connection. Opt-in trials stay separate.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod about;
mod audience;
mod backup;
mod bridge;
mod broadcast_console;
mod chat;
mod chrome;
mod clear_review;
mod click_target;
#[cfg(feature = "qa-fixtures")]
mod controller_login_host;
#[cfg(feature = "qa-fixtures")]
mod controller_receive;
#[cfg(feature = "qa-fixtures")]
mod controller_receive_view;
#[cfg(feature = "qa-fixtures")]
mod controller_transport_host;
#[cfg(feature = "qa-fixtures")]
mod controller_transport_view;
#[cfg(feature = "qa-fixtures")]
mod core_flow_host;
#[cfg(feature = "qa-fixtures")]
mod core_flow_status;
mod dots_form;
mod doubao_scan;
mod doubao_web;
mod drawer;
mod drawer_motion;
mod exit;
mod fish_form;
#[cfg(feature = "qa-fixtures")]
mod fixture;
mod fonts;
mod history;
mod lake_caption;
mod lake_depth;
mod lake_header;
mod lake_peek;
mod lake_volume;
#[cfg(feature = "qa-fixtures")]
mod live_fixture;
#[cfg(feature = "qa-fixtures")]
mod live_fixture_scene;
mod motion;
mod native_login_trial_host;
mod native_login_trial_view;
#[cfg(feature = "native-receive-trial")]
mod native_receive_trial_view;
mod obs_settings;
mod onboarding;
mod onboarding_presenter;
#[cfg(feature = "qa-fixtures")]
mod overlay_preview;
mod overlay_settings;
mod pacing;
mod panel_motion;
mod readings;
mod reference_edit;
#[cfg(feature = "qa-resident")]
mod resident;
mod rule_toggles;
mod settings;
mod settings_ui;
mod sound_file;
mod sovits_catalog;
mod sovits_form;
mod speech_notice;
#[cfg(all(test, feature = "qa-fixtures"))]
mod test_platform;
#[cfg(windows)]
mod tray;
mod version_row;
mod viewer_alias;
mod viewer_moderation;
mod viewer_sheet;
#[cfg(windows)]
mod visibility;
mod voice_edit;
mod voices;

mod emote_assets;
use danmaku_native_scene::Scene;
use eframe::egui::{self, Align2, Color32, FontFamily, FontId, Rect, Sense, ViewportCommand, vec2};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

#[cfg(feature = "native-login-trial")]
const NATIVE_LOGIN_TRIAL_ISOLATION_ERROR: &str =
    "--native-login-trial is a separate temporary sign-in mode";

#[cfg(feature = "native-receive-trial")]
const NATIVE_RECEIVE_TRIAL_ISOLATION_ERROR: &str =
    "--native-receive-trial is a separate private room receive mode";

#[derive(Clone)]
enum ProfileHome {
    Installed,
    UserLocal,
    Directory(PathBuf),
    /// Only the no-argument entry may check for an installed v0.3 profile.
    Portable(PathBuf),
}

#[derive(Default)]
struct Options {
    #[cfg(feature = "qa-resident")]
    resident: Option<PathBuf>,
    day: bool,
    deep: bool,
    smoke: bool,
    settings: bool,
    setup: bool,
    local_profile: Option<ProfileHome>,
    account_profile: bool,
    tray: bool,
    fixture: bool,
    synthetic_feed: bool,
    qa_core_flow: bool,
    qa_controller_login: bool,
    qa_controller_receive: bool,
    #[cfg(any(test, feature = "native-login-trial"))]
    native_login_trial: bool,
    #[cfg(feature = "native-receive-trial")]
    native_receive_trial: bool,
    seconds: Option<u64>,
    scene_only: bool,
    scene_time_ms: Option<u64>,
    capture: Option<PathBuf>,
    engine: bool,
    voice_editor_fixture: bool,
    overlay_preview_fixture: bool,
}
impl Options {
    fn controller_qa(&self) -> bool {
        self.qa_controller_login || self.qa_controller_receive
    }

    fn parse() -> Result<Self, String> {
        Self::launch(
            danmakuvoice::installed_package_root()?.is_some(),
            std::env::args_os().skip(1),
        )
    }

    fn launch(
        packaged: bool,
        mut args: impl Iterator<Item = std::ffi::OsString>,
    ) -> Result<Self, String> {
        if !packaged {
            return Self::parse_args(args);
        }
        if args.next().is_some() {
            return Err("请从开始菜单打开应用。商店版不接受命令行参数。".into());
        }
        Ok(Self {
            engine: true,
            tray: true,
            account_profile: true,
            local_profile: Some(ProfileHome::Installed),
            ..Self::default()
        })
    }

    fn parse_args(args: impl Iterator<Item = std::ffi::OsString>) -> Result<Self, String> {
        let mut args = args.peekable();
        #[cfg(feature = "qa-resident")]
        if args.peek().and_then(|s| s.to_str()) == Some("--qa-resident") {
            args.next();
            let path = PathBuf::from(args.next().ok_or("new absolute QA directory required")?);
            if args.next().is_some() || !path.is_absolute() || path.exists() {
                return Err("use --qa-resident alone with a new absolute directory".into());
            }
            return Ok(Self {
                engine: true,
                tray: true,
                account_profile: true,
                local_profile: Some(ProfileHome::Directory(path.clone())),
                resident: Some(path),
                ..Default::default()
            });
        }
        // Each separate native trial has exactly one accepted argv token.
        // Check the tokens, not their final values: ignored theme flags and a
        // repeated opt-in must not silently become part of the login launcher.
        #[cfg(feature = "native-login-trial")]
        if args.peek().and_then(|arg| arg.to_str()) == Some("--native-login-trial") {
            args.next();
            if args.next().is_some() {
                return Err(NATIVE_LOGIN_TRIAL_ISOLATION_ERROR.into());
            }
            return Ok(Self {
                native_login_trial: true,
                ..Self::default()
            });
        }

        #[cfg(feature = "native-receive-trial")]
        if args.peek().and_then(|arg| arg.to_str()) == Some("--native-receive-trial") {
            args.next();
            if args.next().is_some() {
                return Err(NATIVE_RECEIVE_TRIAL_ISOLATION_ERROR.into());
            }
            return Ok(Self {
                native_receive_trial: true,
                ..Self::default()
            });
        }

        let account_profile = args.peek().and_then(|arg| arg.to_str()) == Some("--account-profile");
        if account_profile || args.peek().and_then(|arg| arg.to_str()) == Some("--local-profile") {
            args.next();
            let home = if args
                .peek()
                .is_some_and(|arg| std::path::Path::new(arg).is_absolute())
            {
                ProfileHome::Directory(args.next().unwrap().into())
            } else {
                ProfileHome::UserLocal
            };
            let setup = match args.next() {
                None => false,
                Some(arg) if arg == "--setup" && args.next().is_none() => true,
                _ => {
                    return Err(format!(
                        "usage: {} [absolute parent directory] [--setup]",
                        if account_profile {
                            "--account-profile"
                        } else {
                            "--local-profile"
                        }
                    ));
                }
            };
            return Ok(Self {
                engine: true,
                local_profile: Some(home),
                tray: true,
                account_profile,
                setup,
                ..Default::default()
            });
        }
        if args.peek().is_none() {
            // Double-click and the ordinary launcher must agree even if the
            // process was started with an unrelated working directory.
            let executable = std::env::current_exe().map_err(|e| e.to_string())?;
            let parent = executable.parent().ok_or("找不到便携目录")?;
            return Ok(Self {
                engine: true,
                tray: true,
                account_profile: true,
                local_profile: Some(ProfileHome::Portable(parent.to_owned())),
                ..Self::default()
            });
        }
        let mut res = Self::default();

        while let Some(arg) = args.next() {
            match arg.to_str() {
                Some("--day") => res.day=true,
                Some("--night") => res.day=false,
                Some("--deep") => res.deep=true,
                Some("--scene-only") => res.scene_only=true,
                #[cfg(feature="qa-fixtures")]
                Some("--scene-time-ms")=>res.scene_time_ms=Some(args.next().and_then(|v|v.to_str().and_then(|s|s.parse::<u64>().ok())).filter(|v|*v<=60_000).ok_or("scene phase must be 0..60000 ms")?),
                Some("--tray")=>res.tray=true,
                #[cfg(feature="qa-fixtures")] Some("--fixture")=>res.fixture=true,
                #[cfg(feature="qa-fixtures")] Some("--synthetic-feed")=>res.synthetic_feed=true,
                #[cfg(feature="qa-fixtures")] Some("--qa-core-flow")=>res.qa_core_flow=true,
                #[cfg(feature="qa-fixtures")] Some("--qa-controller-login")=>res.qa_controller_login=true,
                #[cfg(feature="qa-fixtures")] Some("--qa-controller-receive")=>res.qa_controller_receive=true,
                #[cfg(feature="native-login-trial")] Some("--native-login-trial")=>return Err(NATIVE_LOGIN_TRIAL_ISOLATION_ERROR.into()),
                #[cfg(feature="native-receive-trial")] Some("--native-receive-trial")=>return Err(NATIVE_RECEIVE_TRIAL_ISOLATION_ERROR.into()),
                #[cfg(feature="qa-fixtures")] Some("--fixture-seconds")=>res.seconds=Some(args.next().and_then(|v|v.to_str().and_then(|s|s.parse::<u64>().ok())).filter(|v|(1..=1800).contains(v)).ok_or("fixture duration must be 1..1800 s")?),
                Some("--setup") => { res.setup=true; res.engine=true; },
                Some("--settings")=>res.settings=true,
                Some("--smoke") => res.smoke=true,
                Some("--offline-engine") => res.engine=true,
                #[cfg(feature="qa-fixtures")]
                Some("--voice-editor-fixture")=>res.voice_editor_fixture=true,
                #[cfg(feature="qa-fixtures")]
                Some("--overlay-preview-fixture")=>res.overlay_preview_fixture=true,
                Some("--capture") => {
                    let path = args.next().filter(|part| {
                        !part.is_empty() && !part.to_str().is_some_and(|s| s.starts_with("--"))
                    }).ok_or("--capture requires a new .png path")?;
                    res.capture = Some(path.into());
                }
                _ => return Err("usage: danmakuvoice-native [--day|--night] [--deep] [--setup] [--offline-engine] [--smoke] [--capture new.png]".into())
            }
        }
        if res.setup && (res.scene_only || res.voice_editor_fixture || res.overlay_preview_fixture)
        {
            return Err("首次引导不能与独立场景或编辑夹具混用".into());
        }
        if res.qa_controller_login && res.qa_controller_receive {
            return Err(
                "--qa-controller-login and --qa-controller-receive are separate QA scenarios"
                    .into(),
            );
        }
        if res.controller_qa()
            && (res.engine
                || res.qa_core_flow
                || res.synthetic_feed
                || res.fixture
                || res.tray
                || res.smoke
                || res.capture.is_some()
                || res.scene_only
                || res.scene_time_ms.is_some()
                || res.seconds.is_some()
                || res.deep
                || res.settings
                || res.overlay_preview_fixture
                || res.voice_editor_fixture)
        {
            return Err(if res.qa_controller_receive {
                "--qa-controller-receive is an isolated QA scenario"
            } else {
                "--qa-controller-login is an isolated QA scenario"
            }
            .into());
        }
        if res.qa_core_flow && res.synthetic_feed {
            return Err("--qa-core-flow and --synthetic-feed are separate QA scenarios".into());
        }
        // Both QA modes render through the same synthetic archive projection,
        // but only the standalone feed starts immediately.
        res.synthetic_feed |= res.qa_core_flow;
        if res.synthetic_feed
            && (res.engine
                || res.fixture
                || res.tray
                || res.smoke
                || res.capture.is_some()
                || res.scene_only
                || res.settings
                || res.overlay_preview_fixture
                || res.voice_editor_fixture)
        {
            return Err("Each synthetic flow is an independent QA scene (no engine, settings, capture, smoke, tray or other fixture)".into());
        }
        if res.scene_only && res.capture.is_none() {
            return Err("--scene-only requires --capture".into());
        }
        if res.scene_time_ms.is_some()
            && (!res.scene_only || res.capture.is_none() || res.engine || res.fixture)
        {
            return Err("--scene-time-ms needs an isolated --scene-only --capture, without an engine or synthetic chat fixture".into());
        }
        if res.voice_editor_fixture && (!res.engine || res.scene_only || res.fixture) {
            return Err("--voice-editor-fixture requires --offline-engine, without --scene-only or --fixture".into());
        }
        if res.overlay_preview_fixture
            && (!res.engine
                || res.scene_only
                || res.capture.is_some()
                || res.smoke
                || res.tray
                || res.fixture
                || res.voice_editor_fixture)
        {
            return Err("--overlay-preview-fixture requires only an isolated --offline-engine (no capture, smoke, tray or other fixture)".into());
        }
        if res.fixture && res.engine {
            return Err("cannot mix synthetic and controller profiles".into());
        }
        if res.seconds.is_some() && !res.fixture {
            return Err("--fixture-seconds requires --fixture".into());
        }
        Ok(res)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Nav {
    Back,
    CloseDrawer,
    Voice,
    Exit,
}
#[derive(Default)]
struct LeaveQueue {
    dest: Option<Nav>,
    sent: bool,
    exit_since: Option<Instant>,
    review: bool,
    wait_shown: bool,
    focus_cancel: bool,
}
impl LeaveQueue {
    fn request(&mut self, n: Nav, now: Instant) {
        if self.dest == Some(Nav::Exit) {
            return;
        }
        self.dest = Some(n);
        if n == Nav::Exit {
            self.exit_since = Some(now);
            self.focus_cancel = true;
        }
    }
    fn timed_out(&self, now: Instant) -> bool {
        self.exit_since
            .is_some_and(|s| now.saturating_duration_since(s) >= Duration::from_secs(2))
    }
}
struct App {
    click_target: click_target::ClickTarget,
    #[cfg(windows)]
    surface: visibility::LakeSurface,
    header: lake_header::Clock,
    caption: lake_caption::Presentation,
    #[cfg(feature = "native-receive-trial")]
    receive_trial: Option<TrialWindow>,
    leave: LeaveQueue,
    exit_authorized: bool,
    options: Options,
    start: Instant,
    depth_motion: lake_depth::Motion,
    last_day: Option<bool>,
    transition: Option<(Instant, egui::Pos2)>,
    click_origin: Option<egui::Pos2>,
    lake_foreground: Option<danmaku_native_scene::LakeForeground>,
    frame: usize,
    previous_focus: Option<egui::Id>,
    anim_until: Option<Instant>,
    #[cfg(windows)]
    tray: Option<tray::Tray>,
    fallback: fonts::SystemFallback,
    history: history::HistoryPane,
    glass: danmaku_native_scene::GlassBackdrop,
    lake_volume: lake_volume::LakeVolume,
    voice_open: bool,
    picker_motion: panel_motion::Motion,
    audience: audience::Pane,
    editing_preset: Option<String>,
    audition_text: Option<String>,
    awaiting_reference: Option<String>,
    model_form: Option<sovits_form::Form>,
    model_connection: Option<String>,
    dots_form: Option<dots_form::Form>,
    voice_review: Option<voices::Review>,
    reference: Option<reference_edit::Editor>,
    aliases: viewer_alias::Editor,
    voice_editor: crate::voice_edit::Editor,
    #[cfg(feature = "qa-fixtures")]
    overlay: Option<overlay_preview::OverlayPreview>,
    #[cfg(feature = "qa-fixtures")]
    overlay_error: Option<String>,
    guide: Option<onboarding::Guide>,
    backup_open: bool,
    rule_toggles_open: bool,
    backup_pane: backup::BackupPane,
    about: about::AboutPane,
    obs_pane: obs_settings::ObsPane,
    readings: Option<readings::ReadingsPane>,
    first_snapshot: bool,
    reduced: bool,
    motion: motion::Preference,
    drawer: bool,
    drawer_motion: drawer_motion::Motion,
    drawer_exit: drawer::ExitPaint,
    drawer_page: drawer::Page,
    bridge: Option<bridge::Bridge>,
    #[cfg(feature = "qa-fixtures")]
    synthetic_feed: Option<live_fixture::LiveFixture>,
    #[cfg(feature = "qa-fixtures")]
    core_flow: Option<core_flow_host::CoreFlowHost>,
    #[cfg(feature = "qa-fixtures")]
    controller_login: Option<ControllerQa>,
    controller_status: String,
    capture_requested: bool,
    capture_result: std::sync::Arc<std::sync::OnceLock<Result<(), String>>>,
}

#[cfg(feature = "qa-fixtures")]
type RetiredControllerBackend<Backend> = std::sync::Arc<std::sync::Mutex<Option<Backend>>>;

#[cfg(feature = "qa-fixtures")]
type RetiredControllerReceive = RetiredControllerBackend<controller_receive::ControllerReceive>;

#[cfg(feature = "qa-fixtures")]
type RetiredControllerTransport =
    RetiredControllerBackend<controller_transport_host::ControllerTransportHost>;

#[cfg(feature = "qa-fixtures")]
trait ControllerQaBackend {
    fn sync(&mut self, ctx: &egui::Context, room: Option<controller_login_host::RoomAuthorization>);
    fn show(
        &mut self,
        ui: &mut egui::Ui,
        english: bool,
        verified_room: bool,
    ) -> ControllerLoginFrame;
    fn request_close(&mut self);
    fn try_close(&mut self, budget: Duration) -> Result<(), String>;
}

#[cfg(feature = "qa-fixtures")]
struct ControllerLoginQa<Backend: ControllerQaBackend = controller_receive::ControllerReceive> {
    login: controller_login_host::ControllerLoginHost,
    receive: Option<Backend>,
    retired: RetiredControllerBackend<Backend>,
}

#[cfg(feature = "qa-fixtures")]
struct ControllerLoginFrame {
    page: Option<std::sync::Arc<danmakuvoice::HistoryPage>>,
    label: &'static str,
}

#[cfg(feature = "qa-fixtures")]
impl<Backend: ControllerQaBackend> ControllerLoginQa<Backend> {
    fn sync(&mut self, ctx: &egui::Context) {
        if let Some(receive) = &mut self.receive {
            receive.sync(ctx, self.login.authorized_room());
        }
    }

    fn show(&mut self, ui: &mut egui::Ui, english: bool) -> Option<ControllerLoginFrame> {
        self.login.show(ui, english);
        // Apply the control action first: withdraw/restart masks both the old
        // lake and its verification status in the same frame.
        let room = self.login.authorized_room();
        let verified_room = room.is_some();
        let receive = self.receive.as_mut()?;
        receive.sync(ui.ctx(), room);
        ui.separator();
        Some(receive.show(ui, english, verified_room))
    }

    fn request_close(&mut self) {
        self.login.request_close();
        if let Some(mut receive) = self.receive.take() {
            receive.request_close();
            // No joins inside a window callback. main drains this exact
            // receiver and the login actor under one post-window budget.
            *self.retired.lock().unwrap_or_else(|e| e.into_inner()) = Some(receive);
        }
    }
}

#[cfg(feature = "qa-fixtures")]
impl<Backend: ControllerQaBackend> Drop for ControllerLoginQa<Backend> {
    fn drop(&mut self) {
        self.request_close();
    }
}

#[cfg(feature = "qa-fixtures")]
impl ControllerQaBackend for controller_receive::ControllerReceive {
    fn sync(
        &mut self,
        ctx: &egui::Context,
        room: Option<controller_login_host::RoomAuthorization>,
    ) {
        self.sync(ctx, room);
    }

    fn show(
        &mut self,
        ui: &mut egui::Ui,
        english: bool,
        verified_room: bool,
    ) -> ControllerLoginFrame {
        let verified_room = verified_room && self.has_authorization();
        let (stage, page) = self.presentation();
        let page = if verified_room { page } else { None };
        let view = controller_receive_view::View::from_stage(
            verified_room,
            Some(stage),
            page.as_ref().map(|page| page.stats.messages),
        );
        view.show(ui, english);
        ControllerLoginFrame {
            page,
            label: view.label(english),
        }
    }

    fn request_close(&mut self) {
        self.request_close();
    }

    fn try_close(&mut self, budget: Duration) -> Result<(), String> {
        self.try_close(budget)
    }
}

#[cfg(feature = "qa-fixtures")]
impl ControllerQaBackend for controller_transport_host::ControllerTransportHost {
    fn sync(
        &mut self,
        ctx: &egui::Context,
        room: Option<controller_login_host::RoomAuthorization>,
    ) {
        self.sync(ctx, room);
    }

    fn show(
        &mut self,
        ui: &mut egui::Ui,
        english: bool,
        verified_room: bool,
    ) -> ControllerLoginFrame {
        use controller_transport_view::{Phase, View};
        use danmakuvoice_engine::live::trial_transport::TrialAction;
        let tr = |zh, en| if english { en } else { zh };
        // Controls, archive and status all use one observation. A transport
        // action changes a later frame; login withdrawal was applied above.
        let (phase, mut page) = if verified_room {
            self.presentation()
        } else {
            (Phase::Unauthorized, None)
        };
        let button =
            |ui: &mut egui::Ui, id, label| ui.push_id(id, |ui| ui.button(label)).inner.clicked();
        let action = match phase {
            Phase::Connected => {
                let batch = button(
                    ui,
                    "qa-transport-batch",
                    tr("注入一批测试弹幕", "Submit test chat batch"),
                );
                let disconnect = button(
                    ui,
                    "qa-transport-disconnect",
                    tr("模拟断开", "Simulate disconnect"),
                );
                if disconnect {
                    Some(TrialAction::Disconnect)
                } else if batch {
                    Some(TrialAction::Batch)
                } else {
                    None
                }
            }
            Phase::Reconnecting
                if button(
                    ui,
                    "qa-transport-reconnect",
                    tr("模拟重连", "Simulate reconnect"),
                ) =>
            {
                Some(TrialAction::Reconnect)
            }
            _ => None,
        };
        if let Some(action) = action {
            self.act(ui.ctx(), action);
        }
        if matches!(phase, Phase::Unauthorized | Phase::Ready | Phase::Closed) {
            page = None;
        }
        let view = View::new(phase, page.as_ref().map(|page| page.stats.messages));
        view.show(ui, english);
        ControllerLoginFrame {
            page,
            label: view.label(english),
        }
    }

    fn request_close(&mut self) {
        self.request_close();
    }

    fn try_close(&mut self, budget: Duration) -> Result<(), String> {
        self.try_close(budget)
    }
}

#[cfg(feature = "qa-fixtures")]
enum ControllerQa {
    Login(Box<ControllerLoginQa>),
    Transport(ControllerLoginQa<controller_transport_host::ControllerTransportHost>),
}

#[cfg(feature = "qa-fixtures")]
impl ControllerQa {
    fn sync(&mut self, ctx: &egui::Context) {
        match self {
            Self::Login(qa) => qa.sync(ctx),
            Self::Transport(qa) => qa.sync(ctx),
        }
    }

    fn show(&mut self, ui: &mut egui::Ui, english: bool) -> Option<ControllerLoginFrame> {
        match self {
            Self::Login(qa) => qa.show(ui, english),
            Self::Transport(qa) => qa.show(ui, english),
        }
    }

    fn request_close(&mut self) {
        match self {
            Self::Login(qa) => qa.request_close(),
            Self::Transport(qa) => qa.request_close(),
        }
    }
}

#[cfg(feature = "qa-fixtures")]
fn finish_retired_controller<Backend: ControllerQaBackend>(
    retired: Option<RetiredControllerBackend<Backend>>,
    start: Instant,
    budget: Duration,
) -> Result<(), String> {
    retired
        .and_then(|slot| slot.lock().unwrap_or_else(|e| e.into_inner()).take())
        .map_or(Ok(()), |mut receive| {
            receive.try_close(budget.saturating_sub(start.elapsed()))
        })
}

fn save_capture(path: &std::path::Path, image: &egui::ColorImage) -> Result<(), String> {
    let f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| e.to_string())?;
    let mut enc = png::Encoder::new(
        std::io::BufWriter::new(f),
        image.size[0] as u32,
        image.size[1] as u32,
    );
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let bytes: Vec<u8> = image
        .pixels
        .iter()
        .flat_map(|p| p.to_srgba_unmultiplied())
        .collect();
    let mut w = enc.write_header().map_err(|e| e.to_string())?;
    w.write_image_data(&bytes).map_err(|e| e.to_string())?;
    w.finish().map_err(|e| e.to_string())
}

impl App {
    fn retire_guide(&mut self) {
        if self
            .guide
            .take()
            .is_some_and(|guide| guide.step() == onboarding::Step::Doubao)
            && let Some(b) = self.bridge.as_mut()
        {
            b.doubao_scan.retire();
            if let Some(cancel) = &b.lake_cancel {
                cancel.cancel();
            }
        }
    }

    fn navigate(&mut self, ctx: &egui::Context) {
        let Some(dest) = self.leave.dest else {
            return;
        };
        if let Some(b) = &mut self.bridge {
            if dest != Nav::Exit && b.room_edit.is_some() {
                // The in-drawer Back control commits a valid number, just as
                // the inline button does. Window focus changes never switch rooms.
                if dest == Nav::Back || b.editing_receipt_pending() {
                    if self.leave.sent && !b.pending && !b.editing_receipt_pending() {
                        self.leave = Default::default();
                        return;
                    }
                    b.commit_room_edit();
                    self.leave.sent = b.editing_receipt_pending();
                    if b.pending {
                        ctx.request_repaint();
                        return;
                    }
                } else {
                    b.room_edit = None;
                }
            }
            if let Some(cancel) = &b.room_cancel {
                cancel.cancel();
            }
        }
        if dest == Nav::Exit {
            self.drive_exit(ctx);
            return;
        }
        if self.drawer_page == drawer::Page::Obs
            && let Some(b) = &mut self.bridge
            && let Some(v) = &b.view
            && (b.overlay_pane.has_draft(v) || self.obs_pane.has_draft(&v.obs_settings))
        {
            if b.pending {
                return;
            }
            if b.overlay_pane.has_draft(v) {
                b.overlay_pane.review_leave();
            } else {
                self.obs_pane.review_leave();
            }
            self.leave = Default::default();
            self.drawer = true;
            ctx.request_repaint();
            return;
        }
        if let Some(page) = &mut self.readings
            && let Some(b) = &mut self.bridge
            && let Some(v) = &b.view
        {
            if b.pending {
                return;
            }
            let may_leave = if self.leave.sent {
                page.confirm_leave(&v.readings)
            } else {
                match page.leave(&v.readings) {
                    readings::Leave::Close => true,
                    readings::Leave::Stay => false,
                    readings::Leave::Save(edit) => {
                        self.leave.sent = true;
                        b.edit_reading(edit);
                        ctx.request_repaint();
                        return;
                    }
                }
            };
            if !may_leave {
                self.leave = Default::default();
                self.drawer = true;
                ctx.request_repaint();
                return;
            }
        }
        self.leave = Default::default();
        self.readings = None;
        if let Some(login) = self.bridge.as_ref().and_then(|b| b.login.as_ref()) {
            login.dismiss();
        }
        if let Some(b) = &mut self.bridge {
            b.room_edit = None;
            b.room_qr = None;
            b.close_console();
        }
        self.retire_guide();
        self.options.setup = false;
        match dest {
            Nav::Back => {
                self.drawer_page = if self.drawer_page == drawer::Page::About {
                    self.about = Default::default();
                    drawer::Page::General
                } else {
                    drawer::Page::Home
                };
                self.drawer = true;
            }
            Nav::CloseDrawer => self.drawer = false,
            Nav::Voice => {
                self.drawer = false;
                self.voice_open = true;
            }
            Nav::Exit => unreachable!("handled above"),
        }
        ctx.request_repaint();
    }
}
fn room_status(room: &danmakuvoice::NativeRoomFrame, english: bool) -> &'static str {
    let tr = |zh, en| if english { en } else { zh };
    match room.status {
        "connected" => tr("正在接收", "Receiving"),
        "connecting" => tr("正在连接直播间", "Connecting"),
        "reconnecting" => tr("正在重连", "Reconnecting"),
        "session_expired" => tr("登录已失效", "Sign-in expired"),
        "room_not_found" => tr("未找到直播间", "Room not found"),
        _ if room.running => tr("等待直播间", "Waiting for room"),
        _ => tr("接收已停止", "Reception stopped"),
    }
}
impl App {
    fn show_viewer_panel(
        &mut self,
        parent: &egui::Ui,
        window: Rect,
        night: bool,
        english: bool,
        settings_modal: bool,
        active: bool,
    ) {
        use panel_motion::Panel;
        let open = self.history.viewer_open();
        let ctx = parent.ctx();
        let now = ctx.input(|i| i.time);
        let reduced = self.reduced || !active;
        let pose = self.history.motion.frame(Panel::Viewer, open, now, reduced);
        if pose.moving {
            ctx.request_repaint();
        }
        if !open && !pose.moving {
            self.history.exit = Default::default();
            return;
        }
        let sheet = danmaku_native_scene::panel_rect(window, danmaku_native_scene::Panel::Viewer)
            .translate(pose.shift);
        let veil = Rect::from_min_max(window.min + vec2(0., 40.), window.max);
        let paint = |p: &egui::Painter, glass: &danmaku_native_scene::GlassBackdrop| {
            let mut p = p.with_clip_rect(veil);
            let tint = if night {
                Color32::from_rgba_unmultiplied(4, 4, 10, 89)
            } else {
                Color32::from_rgba_unmultiplied(40, 40, 90, 36)
            };
            p.rect_filled(veil, 0., tint.gamma_multiply(pose.scrim));
            p.set_opacity(pose.opacity);
            glass.paint_sheet(&p, sheet, night);
        };
        let layer = egui::LayerId::new(egui::Order::Middle, "viewer-layer".into());
        if !open {
            // Keep leaving paint above the lake when its controls become active again.
            let painter = ctx.layer_painter(layer);
            paint(&painter, &self.glass);
            self.history.exit.paint(&painter, sheet.min, pose.opacity);
            return;
        }
        egui::Area::new(layer.id)
            .order(egui::Order::Middle)
            .movable(false)
            .fade_in(false)
            .constrain(false)
            .fixed_pos(veil.min)
            .default_size(veil.size())
            .show(ctx, |ui| {
                if ui.is_sizing_pass() {
                    ctx.request_discard("measure viewer sheet");
                }
                ui.set_min_size(veil.size());
                if !settings_modal && !self.voice_open {
                    ui.memory_mut(|m| m.set_modal_layer(ui.layer_id()));
                }
                paint(ui.painter(), &self.glass);
                let sense = egui::Sense::click() - egui::Sense::focusable_noninteractive();
                let outside = ui.interact(veil, ui.id().with("scrim"), sense).clicked();
                ui.interact(sheet, ui.id().with("sheet"), sense);
                let first = panel_motion::first(ui);
                let inner = sheet.shrink2(vec2(22., 18.));
                let mut panel = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt("viewer-card")
                        .max_rect(inner),
                );
                panel.set_clip_rect(inner.intersect(veil));
                panel.style_mut().visuals = if night {
                    egui::Visuals::dark()
                } else {
                    egui::Visuals::light()
                };
                settings_ui::apply(&mut panel);
                let scroll_id = panel.make_persistent_id(egui::IdSalt::new("viewer-body"));
                let back = panel
                    .horizontal(|ui| {
                        let back = self.history.back_control(ui, english, scroll_id);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if !settings_modal
                                && !self.voice_open
                                && !self.options.setup
                                && let Some(b) = &mut self.bridge
                                && b.login.is_some()
                                && let Some(v) = &b.view
                                && let Some(chat) = &v.chat
                                && let Some(name) = self.history.mention_control(
                                    ui,
                                    v,
                                    &mut self.aliases,
                                    !b.pending,
                                )
                            {
                                b.chat.mention(chat, &name);
                                self.options.deep = false;
                                ui.ctx().request_repaint();
                            }
                        });
                        back
                    })
                    .inner;
                if !self.history.viewer_open() {
                    return;
                }
                self.history.card_header(&mut panel, english);
                panel.add_space(3.);
                panel.separator();
                panel.add_space(3.);
                let focus = panel.id().with("viewer-body-keyboard");
                history::keyboard_scroll_area(
                    &mut panel,
                    egui::ScrollArea::vertical().id_salt("viewer-body"),
                    focus,
                    if english {
                        "Viewer card"
                    } else {
                        "观众卡片"
                    },
                    |ui| self.show_history_contents(ui, settings_modal, english, night),
                );
                if (outside || back) && self.history.viewer_open() {
                    if let Some(target) = self.history.audience_target() {
                        self.options.deep = false;
                        self.audience.restore_after_card(target.uid(), false);
                    }
                    self.history.dismiss();
                }
                if !self.history.viewer_open() {
                    self.history.exit = panel_motion::Exit::capture(ui, first, sheet.min);
                    self.history
                        .motion
                        .frame(Panel::Viewer, false, now, reduced);
                    ctx.request_repaint();
                }
                panel_motion::fade(ui, first, pose.opacity);
            });
    }

    fn show_history_contents(
        &mut self,
        child: &mut egui::Ui,
        settings_modal: bool,
        english: bool,
        night: bool,
    ) {
        let tr = |zh, en| if english { en } else { zh };
        let Some(b) = &mut self.bridge else { return };
        let Some(v) = b.view.as_ref() else { return };
        let card = self.history.viewer_open();
        if let Some(read) = self
            .history
            .show_page(child, &v.history, english, night, !b.pending)
        {
            b.submit_history(read);
        }
        if !card {
            return;
        }
        let Some(v) = b.view.as_ref() else { return };
        child.add_space(8.);
        child.separator();
        if let Some((origin, uid, name)) = self.history.viewer_target(&v.history) {
            child.add_space(4.);
            self.aliases.show(child, v, origin, uid, name);
        }
        child.add_space(5.);
        let pending_voice = self
            .history
            .viewer_target(&v.history)
            .and_then(|(_, uid, name)| self.aliases.pending_voice(uid, name));
        let binding = self
            .history
            .binding_control(child, v, !b.pending, pending_voice);
        let scope = self.history.voice_scope(&v.history);
        let visible = !settings_modal && !self.voice_open && !self.options.setup;
        use viewer_sheet::VoiceAction;
        let own_preview = scope.is_some() && scope == b.viewer_playback;
        let action = visible
            .then(|| {
                self.history.voice_control(
                    child,
                    v,
                    &mut self.aliases,
                    !b.pending && (b.lake_cancel.is_none() || own_preview),
                    own_preview && b.lake_cancel.is_some(),
                )
            })
            .flatten();
        if visible
            && own_preview
            && b.lake_cancel.is_none()
            && let Some(result) = &b.lake_result
        {
            let ink = settings_ui::Ink::new(child);
            match result {
                Ok(()) => child.colored_label(ink.live, tr("试听完成", "Preview complete")),
                Err(error) => child.colored_label(ink.rose, error),
            };
        }
        child.add_space(5.);
        let moderation = if v.moderation_enabled && visible {
            self.history.moderation_controls(
                child,
                b.room
                    .as_deref()
                    .filter(|r| Some(r.account_uid) == v.console.scope.uid),
                english,
                !b.pending && action.is_none() && binding.is_none(),
            )
        } else {
            self.history.clear_moderation();
            None
        };
        if action == Some(VoiceAction::Cancel) {
            if let Some(cancel) = &b.lake_cancel {
                cancel.cancel();
            }
        } else if action == Some(VoiceAction::Manage) {
            self.drawer_page = drawer::Page::Voices;
            self.voice_open = true;
            child.ctx().request_repaint();
        } else if action == Some(VoiceAction::Play)
            && let Some((session, origin)) = scope
        {
            b.audition_lake(
                danmakuvoice::preview_sounds::LakeAudition::Viewer { session, origin },
                v.revision,
            );
        } else if let Some(req) = moderation {
            b.moderate_viewer(req);
        } else if let Some(edit) = binding
            && let Some((_, uid, name)) = self.history.viewer_target(&v.history)
        {
            self.aliases.choose_voice(uid, name, edit);
        }
    }
}

impl App {
    /// Keyboard ownership is independent of the presentation clock. A streamer
    /// can watch the lake on a second screen while another window owns input.
    fn lake_exposed(&self, ctx: &egui::Context) -> bool {
        ctx.input(|i| i.viewport().visible() != Some(false))
            && self
                .bridge
                .as_ref()
                .and_then(|b| b.root_visible.as_ref())
                .is_none_or(|tx| tx.borrow().visible)
    }
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        self.click_target.prepare(ctx, raw);
        // egui uses this width even for the very first, nearly empty glyph
        // atlas. Grow rows on demand at the original DPI and raster size.
        // Smaller hardware limits still win. This does not size the viewport.
        raw.max_texture_side = raw.max_texture_side.map(|limit| limit.min(4096));
    }

    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        // In multi-viewport mode Glow clears immediately before drawing.
        // Keep that path untouched for the transparent output's alpha.
        #[cfg(windows)]
        if !self.bridge.as_ref().is_some_and(|b| b.overlay_open()) {
            self.surface.before_clear();
        }
        [0.; 4]
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        #[cfg(feature = "qa-resident")]
        resident::wake();
        // logic can run even when the main window has no visible ui pass.
        if !self.exit_authorized
            && let Some(bridge) = &self.bridge
        {
            bridge.output_window(ctx);
        }
        let active =
            ctx.input(|input| input.focused && !input.viewport().minimized.unwrap_or(false));
        self.reduced = self.motion.refresh(active, motion::read);
        if !self.lake_exposed(ctx) || self.reduced {
            self.caption.settle();
        }
        if self.reduced {
            self.transition = None;
            self.click_origin = None;
        }
        if let Some(guide) = &mut self.guide
            && ctx.input(|i| i.viewport().minimized.unwrap_or(false))
        {
            guide.suspend_account();
        }
        if ctx.input(|i| i.viewport().minimized.unwrap_or(false))
            && let Some(qr) = self.bridge.as_mut().and_then(|b| b.room_qr.as_mut())
        {
            qr.suspend_texture();
        }
        #[cfg(feature = "native-receive-trial")]
        if let Some(trial) = &mut self.receive_trial {
            trial.logic(ctx, _frame);
        }
        #[cfg(feature = "qa-fixtures")]
        if let Some(qa) = &mut self.controller_login {
            if ctx.input(|i| i.viewport().close_requested()) {
                qa.request_close();
            } else if ctx.input(|i| i.viewport().minimized.unwrap_or(false)) {
                // A reported-minimized viewport can receive a worker wake
                // without a visible ui pass. When visible, defer to the
                // after-controls sync so withdrawal wins that same frame.
                qa.sync(ctx);
            }
        }
        if ctx.input(|i| i.viewport().close_requested())
            && !self.exit_authorized
            && (self.leave.dest == Some(Nav::Exit) || self.needs_exit_flush())
        {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            if self.leave.review || self.leave.wait_shown {
                exit::restore_for_exit(ctx);
            }
            self.leave.request(Nav::Exit, Instant::now());
        }
        // Minimized windows can receive a tray close without a visible ui()
        // pass. Drive the same receipt/flush path here as in the active window.
        if self.leave.dest == Some(Nav::Exit) {
            self.navigate(ctx);
        }

        #[cfg(windows)]
        if let Some(t) = &self.tray {
            while let Some(a) = t.try_recv() {
                a.apply(ctx);
            }
        }
        if self
            .options
            .seconds
            .is_some_and(|s| self.start.elapsed() >= Duration::from_secs(s))
        {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }
    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        #[cfg(feature = "native-receive-trial")]
        if let Some(trial) = &mut self.receive_trial {
            trial.on_exit(gl);
        }
        #[cfg(feature = "qa-fixtures")]
        if let Some(mut fixture) = self.synthetic_feed.take()
            && let Err(error) = fixture.try_close(Duration::from_millis(250))
        {
            eprintln!("{error}");
        }

        #[cfg(feature = "qa-fixtures")]
        if let Some(mut host) = self.core_flow.take()
            && let Err(error) = host.try_close(Duration::from_millis(250))
        {
            eprintln!("{error}");
        }

        #[cfg(feature = "qa-fixtures")]
        if let Some(mut login) = self.controller_login.take() {
            login.request_close();
        }

        #[cfg(feature = "qa-fixtures")]
        if let Some(mut preview) = self.overlay.take() {
            // This hook is not part of the render loop. Never wait on the
            // background process indefinitely.
            if let Err(error) = preview.wait_closed(Duration::from_millis(250)) {
                eprintln!("{error}");
            }
        }
        if let Some(gl) = gl {
            self.glass.release(gl);
        }
        #[cfg(windows)]
        self.surface.release();
    }
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        #[cfg(windows)]
        self.surface.begin_frame();
        let ctx = ui.ctx().clone();
        // With an independent capture viewport open, eframe can still call
        // root ui() for the tiny iconic Win32 client (even 157 x 25 points).
        // A settings sheet below the 40-point title bar cannot be laid out.
        // Keep the controller, tray and output viewport alive in logic().
        if ctx.content_rect().height() <= 40. {
            return;
        }
        #[cfg(feature = "qa-resident")]
        let _frame_sample = resident::Frame::begin(false);
        self.motion.apply_to_widgets(&ctx, self.reduced);
        if self.exit_authorized {
            return;
        }
        if self.leave.dest == Some(Nav::Exit) {
            let night = !self.options.day;
            drawer::style(ui, night);
            let frame = egui::Frame::window(ui.style()).inner_margin(20);
            egui::Modal::new("exit-review".into())
                .frame(frame)
                .show(&ctx, |ui| {
                    drawer::style(ui, night);
                    ui.set_width(360.);
                    self.exit_controls(ui);
                });
            return;
        }
        if let Some(b) = self.bridge.as_mut() {
            b.poll_doubao(&ctx);
            b.poll_lake_audition();
            b.refresh_account();
            if self.voice_open {
                b.refresh_services(&ctx);
            }
            let was_pending = b.pending;
            if let Some(v) = b.receive() {
                if self.options.local_profile.is_some() {
                    let title = profile_title(self.options.account_profile, v.english);
                    if !ctx.input(|i| i.viewport().title.as_deref() == Some(title)) {
                        ctx.send_viewport_cmd(ViewportCommand::Title(title.to_owned()));
                    }
                }
                if self
                    .editing_preset
                    .as_ref()
                    .is_some_and(|id| v.voices.fields(id).is_none())
                {
                    self.editing_preset = None;
                    self.voice_editor = Default::default();
                }
                if let Some(name) = v.voices.current_name() {
                    self.fallback.ensure(&ctx, name);
                }
                if !self.first_snapshot {
                    if self.options.local_profile.is_some()
                        && !self.options.setup
                        && v.onboarding.needs_welcome()
                    {
                        self.guide = Some(onboarding::Guide::resume(&v.onboarding));
                        self.drawer = true;
                        self.options.setup = true;
                    } else if matches!(self.options.local_profile, Some(ProfileHome::Installed))
                        && !self.options.setup
                        && let Some(entry) = v.onboarding.reconnect_entry(v.revision)
                    {
                        // Same installed profile only. Later refreshes, including a manual
                        // disconnect, must never request another connection on their own.
                        b.resume_room(entry);
                    }
                    println!(
                        "native_engine_ready_ms={}",
                        self.start.elapsed().as_millis()
                    );
                    self.first_snapshot = true;
                }
                if let Some(day) = v.day {
                    self.options.day = day;
                }
                self.controller_status = format!("已读取隔离引擎快照 · 配置修订 {}", v.revision);
            }
            b.refresh_room();
            if let Some(target) = self.history.audience_target()
                && !b
                    .room
                    .as_deref()
                    .zip(b.audience.as_ref())
                    .is_some_and(|(room, feed)| {
                        feed.snapshot()
                            .is_some_and(|data| target.is_current(room, &data))
                    })
            {
                self.aliases
                    .retire_target(target, b.view.as_ref().is_some_and(|v| v.english));
                self.history.dismiss();
                self.history.clear_moderation();
                self.options.deep = false;
                if b.room
                    .as_deref()
                    .is_some_and(|room| target.same_reception(room))
                {
                    self.audience.restore_after_card(target.uid(), true);
                } else {
                    self.audience.clear();
                }
                ctx.request_repaint();
            }
            self.history.observe_moderation_scope(
                b.view
                    .as_ref()
                    .filter(|v| v.moderation_enabled)
                    .map(|v| v.console.scope),
            );
            if std::mem::take(&mut b.entered) {
                self.options.setup = false;
                self.leave.request(Nav::CloseDrawer, Instant::now());
            }
            if let Some(result) = b.alias_reply.take()
                && let Some(view) = &b.view
            {
                if result.is_err() {
                    self.history.cancel_mention();
                }
                self.aliases.settle(result, view.revision);
            }
            if let Some((id, result)) = b.reference_reply.take()
                && let Some(editor) = &mut self.reference
                && editor.id == id
            {
                editor.settle(result);
            }
            if let Some((id, revision, result)) = b.model_reference.take()
                && self.awaiting_reference.take().as_ref() == Some(&id)
                && self.voice_open
                && b.view.as_ref().is_some_and(|v| v.revision == revision)
            {
                match result {
                    Ok(edit) => self.model_form = Some(sovits_form::Form::new(edit)),
                    Err(err) => b.error = Some(err),
                }
            }
            if let Some((id, revision, result)) = b.selected_model.take()
                && self.voice_open
                && self.model_connection.as_ref() == Some(&id)
                && b.view.as_ref().is_some_and(|v| v.revision == revision)
            {
                match result {
                    Ok(danmakuvoice::preview_models::ModelSelection::New(edit)) => {
                        self.model_form = Some(sovits_form::Form::new(*edit))
                    }
                    Ok(danmakuvoice::preview_models::ModelSelection::Existing(id)) => {
                        self.model_form = None;
                        self.model_connection = None;
                        self.drawer_page = drawer::Page::Voices;
                        self.editing_preset = Some(id);
                        self.voice_editor = voice_edit::Editor::inline();
                    }
                    Err(error) => b.error = Some(error),
                }
            }
            if let Some(result) = b.saved_model.take()
                && let Some(form) = self.model_form.as_mut()
            {
                match result {
                    Ok(()) if form.saved_id().is_some() => {
                        if let (Some(id), Some(view)) = (form.saved_id(), b.view.as_ref()) {
                            self.awaiting_reference = Some(id.into());
                            b.load_model_reference(view.revision, id.into());
                        }
                    }
                    Ok(()) => {
                        self.model_form = None;
                        self.model_connection = None;
                    }
                    Err(error) => form.error = Some(error),
                }
            }
            if let Some(result) = b.dots_reply.take() {
                match result {
                    Ok(()) => self.dots_form = None,
                    Err(error) => {
                        if let Some(form) = &mut self.dots_form {
                            form.error = Some(error);
                        }
                    }
                }
            }
            if let Some(receipt) = b.preset_reply.take() {
                let after = b.view.as_ref().and_then(|v| {
                    let id = self
                        .editing_preset
                        .as_deref()
                        .unwrap_or(danmakuvoice::preview_presets::DEMO_PRESET_ID);
                    v.voices.fields(id).map(|fields| (fields, v.revision))
                });
                self.voice_editor.settle(receipt, after);
            }
            if let Some(reply) = b.restore_reply.take() {
                self.backup_pane.finish_restore(reply);
            }
            if let Some(receipt) = b.backup_reply.take() {
                self.backup_pane.finish(receipt);
            }
            if let Some(r) = b.history_reply.take() {
                self.history.accept(r);
            }
            if let Some(e) = &b.error {
                if was_pending
                    && !b.pending
                    && !self.first_snapshot
                    && self.options.local_profile.is_some()
                {
                    self.drawer = true;
                }
                self.controller_status = format!("隔离引擎错误：{e}");
            }
        }
        // A close can arrive with a worker receipt at the start of the pass.
        // Paint the last live page before an approved close retires its editor.
        if self.leave.dest.is_some() && !(self.drawer && self.leave.dest == Some(Nav::CloseDrawer))
        {
            self.navigate(&ctx);
        }
        let ready = self.bridge.as_ref().is_none_or(|b| !b.pending);
        let asset_room = self
            .bridge
            .as_ref()
            .and_then(|b| b.room.as_deref())
            .filter(|room| {
                room.running && self.options.account_profile && !self.options.controller_qa()
            });
        let exposed = self.lake_exposed(&ctx);
        self.history.assets.motion_allowed = !self.reduced && exposed;
        self.history.assets.scope(
            asset_room.map(|r| r.session),
            asset_room.map_or("", |r| r.history.session_id.as_str()),
        );
        let english = self
            .bridge
            .as_ref()
            .and_then(|b| b.view.as_ref())
            .is_some_and(|v| v.english);
        #[cfg(windows)]
        if let Some(t) = &self.tray {
            t.set_english(english);
        }
        let tr = |zh: &'static str, en: &'static str| if english { en } else { zh };
        #[cfg(feature = "qa-fixtures")]
        if let Some(host) = &mut self.core_flow {
            egui::Window::new(tr("QA 核心流程", "QA core flow"))
                .id("qa-core-flow-controls".into())
                .anchor(Align2::RIGHT_TOP, vec2(-34., 72.))
                .default_width(286.)
                .collapsible(false)
                .resizable(false)
                .show(&ctx, |ui| host.show(ui, english));
        }
        #[cfg(feature = "qa-fixtures")]
        let controller_login_frame = self.controller_login.as_mut().and_then(|qa| {
            let title = if self.options.qa_controller_receive {
                tr(
                    "QA · 模拟登录与离线接收",
                    "QA · Simulated sign-in and receive",
                )
            } else {
                tr("QA · 模拟控制器登录", "QA · Simulated controller sign-in")
            };
            egui::Window::new(title)
                .id("qa-controller-login-controls".into())
                .anchor(Align2::RIGHT_TOP, vec2(-34., 72.))
                .default_width(286.)
                .collapsible(false)
                .resizable(false)
                .show(&ctx, |ui| qa.show(ui, english))
                .and_then(|window| window.inner.flatten())
        });
        // Read after all controls. This path never falls back to another
        // fixture's archive when the active controller lost its authorization.
        #[cfg(feature = "qa-fixtures")]
        let synthetic_page = if self.options.controller_qa() {
            controller_login_frame
                .as_ref()
                .and_then(|frame| frame.page.clone())
        } else {
            self.synthetic_feed
                .as_ref()
                .and_then(live_fixture::LiveFixture::page)
                .or_else(|| {
                    self.core_flow
                        .as_ref()
                        .and_then(core_flow_host::CoreFlowHost::page)
                })
        };
        #[cfg(feature = "qa-fixtures")]
        let synthetic_projection = synthetic_page
            .as_deref()
            .map(live_fixture_scene::Projection::from_page);
        let active = ctx.input(|i| i.focused && !i.viewport().minimized.unwrap_or(false));
        let r = ui.max_rect();
        let now = Instant::now();
        let active_anim = self.options.fixture || self.anim_until.is_some_and(|t| t > now);
        let sec = if let Some(frozen_ms) = self.options.scene_time_ms {
            (frozen_ms as f64) / 1000.
        } else if self.options.capture.is_some() || self.reduced {
            0.
        } else {
            self.start.elapsed().as_secs_f64()
        };
        #[cfg(feature = "native-receive-trial")]
        let receive_only = self.receive_trial.is_some();
        #[cfg(not(feature = "native-receive-trial"))]
        let receive_only = false;
        let scene = Scene {
            speech_off: receive_only
                || self.options.synthetic_feed
                || self.options.controller_qa()
                || self
                    .bridge
                    .as_ref()
                    .and_then(|b| b.view.as_ref())
                    .is_some_and(|v| !v.speech),
            speaking: self.options.fixture
                || self
                    .bridge
                    .as_ref()
                    .and_then(|b| b.room.as_deref())
                    .is_some_and(|r| r.caption_speaking()),
            night: !self.options.day,
            deep: self.options.deep,
            elapsed_secs: sec,
            // Captures freeze the timeline above; they do not change CSS accessibility semantics.
            reduced_motion: self.reduced,
            ..Default::default()
        };
        let room = self.bridge.as_ref().and_then(|b| b.room.as_deref());
        let identity =
            room.and_then(|r| r.featured().map(|event| lake_caption::identity(r, event)));
        let age = self.caption.observe(
            identity,
            exposed && !self.reduced && !scene.deep,
            ctx.input(|i| i.time),
        );
        if self.last_day.is_some_and(|day| day != self.options.day) && !self.reduced {
            self.transition = Some((
                now,
                self.click_origin.take().unwrap_or(
                    danmaku_native_scene::Layout::new(r, scene.deep)
                        .orb
                        .center(),
                ),
            ));
            self.anim_until = Some(now + danmaku_native_scene::ORB_TRANSITION);
            ctx.request_repaint();
        }
        self.last_day = Some(self.options.day);
        let setup = self
            .guide
            .as_mut()
            .filter(|_| self.drawer && !self.options.scene_only)
            .map(|guide| {
                guide.motion.frame(
                    guide.step(),
                    r.size(),
                    ctx.input(|i| i.time),
                    self.reduced || !active,
                )
            });
        let depth =
            self.depth_motion
                .frame(scene.deep, ctx.input(|i| i.time), self.reduced || !active);
        if depth.moving {
            pacing::animate(&ctx);
            self.transition = None;
        }
        if !active
            || self.reduced
            || scene.deep
            || self.drawer
            || self.voice_open
            || self.options.setup
            || self
                .lake_foreground
                .as_ref()
                .is_some_and(|old| !old.matches(ui.painter(), r))
            || (self.transition.is_none() && (self.click_origin.is_none() || !active_anim))
        {
            self.lake_foreground = None;
        }
        let mut reveal = None;
        let l = if let Some(pose) = setup {
            danmaku_native_scene::paint_setup(ui.painter(), r, scene, pose.scene)
        } else if let Some((at, origin)) = self.transition
            && active
            && !self.reduced
            && at.elapsed() < danmaku_native_scene::ORB_TRANSITION
        {
            let age = at.elapsed().as_secs_f32();
            reveal = Some((origin, age));
            danmaku_native_scene::paint_lake_transition(
                ui.painter(),
                r,
                Scene {
                    night: !scene.night,
                    ..scene
                },
                scene,
                origin,
                age,
                self.lake_foreground.as_ref(),
            )
        } else {
            self.transition = None;
            danmaku_native_scene::paint_depth(ui.painter(), r, scene, depth.position)
        };
        let initial_clip = ui.clip_rect();
        if depth.moving {
            let below_chrome = Rect::from_min_max(r.left_top() + vec2(0., 40.), r.max);
            ui.set_clip_rect(initial_clip.intersect(below_chrome));
            let session = self
                .bridge
                .as_ref()
                .and_then(|b| b.view.as_ref())
                .map(|v| v.history.session());
            self.depth_motion.paint_exit(ui, r, scene, session, depth);
        }
        let foreground_start = danmaku_native_scene::LakeForeground::mark(ui.painter());
        let mut capture_foreground = false;
        if let Some(pose) = setup {
            self.show_onboarding(ui, l.orb, pose, scene.night, english, now);
            if self.leave.dest == Some(Nav::CloseDrawer) {
                self.navigate(&ctx);
            }
        } else if !self.options.scene_only {
            let window = r;
            let (r, content) = depth.layer(scene.deep, window);
            let history_link = ui.id().with("open-lake-history");
            let surface_link = ui.id().with("return-to-surface");
            let count = self
                .bridge
                .as_ref()
                .and_then(|b| b.view.as_ref())
                .map_or(0, |view| view.history.total());
            #[cfg(feature = "qa-fixtures")]
            let count = synthetic_projection.as_ref().map_or_else(
                || {
                    if self.options.fixture {
                        fixture::count()
                    } else {
                        count
                    }
                },
                |page| page.total,
            );
            // The lake footer and hover preview stay over water, even when the
            // morning sky above them needs dark text.
            let (water_ink, water_muted) = lake_depth::archive_ink(scene.night);
            let (ink, muted) = if scene.deep || scene.night {
                (water_ink, water_muted)
            } else {
                (
                    Color32::from_rgb(63, 51, 76),
                    Color32::from_rgb(97, 82, 106),
                )
            };
            let sx = r.width() / 1040.;
            let sy = r.height() / 740.;
            let rect = |x: f32, y: f32, w: f32, h: f32| {
                Rect::from_min_size(r.min + vec2(x * sx, y * sy), vec2(w * sx, h * sy))
            };
            let body = |s| FontId::proportional(s);
            let settings_modal = self.drawer
                || (self.voice_open
                    && matches!(
                        self.drawer_page,
                        drawer::Page::Voices | drawer::Page::AddVoice
                    ))
                || (!self.reduced
                    && active
                    && self.drawer_motion.blocks_lake(ctx.input(|i| i.time)));
            if let Some(b) = &mut self.bridge
                && b.lake_editor.as_ref().is_some_and(|editor| {
                    scene.deep
                        || settings_modal
                        || self.voice_open
                        || self.options.setup
                        || self.audience.open()
                        || b.login.is_none()
                        || !b
                            .view
                            .as_ref()
                            .is_some_and(|v| v.moderation_enabled && editor.matches(&v.console))
                })
            {
                b.lake_editor = None;
            }
            if let Some(b) = &mut self.bridge {
                b.poll_owner(
                    &ctx,
                    active
                        && !scene.deep
                        && !settings_modal
                        && !self.options.setup
                        && !self.voice_open
                        && !self.audience.open(),
                    now,
                );
            }
            let editing_title = self
                .bridge
                .as_ref()
                .is_some_and(|b| b.lake_editor.is_some());
            let orb_clicked = !settings_modal && !scene.deep && !depth.moving && {
                let response = ui.interact(l.orb, ui.id().with("orb"), Sense::click());
                if response.hovered() || response.has_focus() {
                    let hint = if scene.night {
                        tr("日间 · afternoon", "afternoon")
                    } else {
                        tr("夜间 · evening", "evening")
                    };
                    ui.painter().text(
                        rect(790., 286., 0., 0.).min,
                        Align2::CENTER_TOP,
                        hint,
                        FontId::new(
                            if r.width() <= 780. { 12. } else { 14. },
                            FontFamily::Name(fonts::ITALIC.into()),
                        ),
                        muted,
                    );
                }
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::WidgetType::Button,
                        true,
                        if scene.night {
                            tr("切换到日间", "Switch to daytime")
                        } else {
                            tr("切换到夜间", "Switch to nighttime")
                        },
                    )
                });
                response.clicked()
            };
            if orb_clicked {
                capture_foreground = active && !self.reduced && !self.voice_open;
                self.click_origin = Some(l.orb.center());
                if let Some(b) = &mut self.bridge {
                    let theme = if self.options.day {
                        danmakuvoice::AppearancePreference::Dark
                    } else {
                        danmakuvoice::AppearancePreference::Light
                    };
                    b.submit(danmakuvoice::PreviewAction::Appearance(theme));
                } else {
                    self.options.day = !self.options.day;
                }
                self.anim_until = Some(now + Duration::from_millis(800));
                ctx.request_repaint();
            }
            #[cfg(feature = "native-receive-trial")]
            if let Some(trial) = &mut self.receive_trial {
                if ctx.input(|input| {
                    input.viewport().close_requested()
                        || input.viewport().minimized.unwrap_or(false)
                }) {
                    return;
                }
                let area = if scene.deep {
                    danmaku_native_scene::history_list_rect(r)
                } else {
                    rect(50., 90., 580., 610.)
                };
                let mut panel = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt("receive-lake-controls")
                        .max_rect(area),
                );
                egui::Frame::window(panel.style()).show(&mut panel, |ui| {
                    if ui
                        .button(if scene.deep {
                            "返回湖面"
                        } else {
                            "查看湖底历史"
                        })
                        .clicked()
                    {
                        self.options.deep = !scene.deep;
                        ctx.request_repaint();
                    }
                    egui::ScrollArea::vertical()
                        .id_salt("receive-lake-panel")
                        .max_height(ui.available_height())
                        .show(ui, |ui| {
                            let snapshot = trial.host.snapshot();
                            trial.draw_receive(ui, &snapshot, scene.deep);
                        });
                });
                if let Some(delay) = pacing::next_frame(exposed, false, self.reduced, active_anim) {
                    ctx.request_repaint_after(delay);
                }
                return;
            }
            if !scene.deep || self.drawer || self.voice_open {
                self.history.clear_moderation();
            }
            #[cfg(feature = "qa-resident")]
            resident::root_read(self.bridge.as_ref().and_then(|b| b.room.as_deref()));
            let header_area = if scene.deep {
                Rect::NOTHING
            } else {
                let delay = self
                    .header
                    .refresh(ctx.input(|input| input.time), scene.night);
                if exposed {
                    pacing::deadline(&ctx, delay);
                }
                let room = self
                    .bridge
                    .as_ref()
                    .and_then(|b| b.view.as_ref())
                    .map_or(tr("直播间", "Live room"), |view| {
                        view.console.lake_room.as_str()
                    });
                self.header.paint(ui.painter(), r, room, ink, muted)
            };
            if let Some((room, feed)) = self
                .bridge
                .as_ref()
                .and_then(|b| b.room.as_deref().zip(b.audience.as_ref()))
                && room.running
                && !scene.deep
                && !settings_modal
                && !self.voice_open
            {
                let mut panel = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt("audience-header")
                        .max_rect(r),
                );
                panel.style_mut().visuals = if scene.night {
                    egui::Visuals::dark()
                } else {
                    egui::Visuals::light()
                };
                self.audience.animated = !self.reduced && active;
                self.audience.glass = self.glass.clone();
                let selected = self.audience.show_feed(
                    &mut panel,
                    Rect::from_min_size(
                        header_area.right_center() + vec2(10. * sx, -12. * sy),
                        vec2(100. * sx, 24. * sy),
                    ),
                    (&room.history.session_id, room.account_uid),
                    feed,
                    english,
                    Some(audience::Access {
                        room,
                        assets: &mut self.history.assets,
                    }),
                );
                if let Some(target) = selected
                    && let Some(view) = self.bridge.as_ref().and_then(|b| b.view.as_ref())
                    && view.history.session() == room.history.session_id
                {
                    self.history.open_audience(&view.history, target);
                    self.options.deep = true;
                    ctx.request_repaint();
                }
            } else if self.history.audience_target().is_none() {
                self.audience.clear();
            }
            let (foot_left, foot_width) = if scene.deep {
                // Keep the input, counter and both actions in the statistics
                // column, clear of the clickable archive even at minimum width.
                let column = history::stats_rect(r);
                (column.left(), (column.width() - 6.).min(400.))
            } else {
                let width = lake_peek::footer_width(r.width());
                (r.right() - 96. * sx - width, width)
            };
            let foot_bottom = r.bottom() - if r.width() <= 780. { 24. } else { 36. };
            let composer_bounds = Rect::from_min_size(
                egui::pos2(foot_left, foot_bottom - 43.),
                vec2(foot_width, 43.),
            );
            let dock_origin = egui::pos2(foot_left - 16., foot_bottom - 98.);
            let card_on_lake = scene.deep && self.history.viewer_open();
            let switch = self
                .bridge
                .as_ref()
                .and_then(|b| b.view.as_ref())
                .filter(|_| !card_on_lake)
                .map(|view| {
                    voices::dock(
                        ui,
                        dock_origin,
                        view,
                        scene.night,
                        (r.right() - dock_origin.x - 16.).max(145.),
                    )
                });
            let voice_button = switch.as_ref().map_or(
                Rect::from_min_size(dock_origin, vec2(145., 32.)),
                |response| response.rect,
            );
            let volume_bounds = Rect::from_min_size(
                egui::pos2(foot_left, foot_bottom - 65.),
                vec2((voice_button.width() - 60.).max(45.), 12.),
            );
            let voice_dock = voice_button.union(volume_bounds);
            let dock_active = !card_on_lake
                && !settings_modal
                && !self.audience.open()
                && self.bridge.as_ref().is_some_and(|b| b.view.is_some());
            if dock_active
                && let Some(b) = &mut self.bridge
                && let Some(v) = &b.view
                && let Some(action) = self.lake_volume.show(
                    ui,
                    lake_volume::VolumeArea {
                        slider: volume_bounds,
                        dock: voice_dock,
                    },
                    v,
                    b.pending,
                    self.reduced || !active,
                    scene.night,
                )
            {
                b.submit(action);
            }
            let scroll = ctx.input(lake_depth::wheel);
            if active
                && !settings_modal
                && !self.options.setup
                && !self.voice_open
                && !self.audience.open()
                && !(scene.deep && self.history.viewer_open())
                && !self.bridge.as_ref().is_some_and(|b| {
                    b.chat.owns_keyboard() || b.console_pane.is_open() || b.lake_editor.is_some()
                })
                && !egui::Popup::is_any_open(&ctx)
                && ctx.memory(|m| {
                    (m.focused().is_none()
                        || (scene.deep
                            && m.focused().is_some_and(|id| self.history.top_row_focus(id)))
                        || m.has_focus(if scene.deep {
                            surface_link
                        } else {
                            history_link
                        }))
                        && m.top_modal_layer().is_none()
                        && !self.previous_focus.is_some_and(|id| {
                            id != surface_link
                                && id != history_link
                                && !(scene.deep && self.history.top_row_focus(id))
                                && m.had_focus_last_frame(id)
                        })
                })
            {
                let navigate = ctx.input_mut(|input| {
                    if input
                        .events
                        .iter()
                        .any(|event| matches!(event, egui::Event::Ime(_)))
                    {
                        return false;
                    }
                    let mut take = |key| {
                        input.events.iter().any(|event| {
                            matches!(event, egui::Event::Key {
                        key: pressed_key, pressed: true, repeat: false, modifiers, ..
                    } if *pressed_key == key && modifiers.is_none())
                        }) && input.consume_key(egui::Modifiers::NONE, key)
                    };
                    if scene.deep {
                        take(egui::Key::PageUp) || take(egui::Key::Escape)
                    } else {
                        count > 0 && take(egui::Key::PageDown)
                    }
                });
                if navigate {
                    self.options.deep = !scene.deep;
                    ctx.request_repaint();
                }
            }
            if active
                && !settings_modal
                && !self.voice_open
                && !self.audience.open()
                && if scene.deep {
                    !self.history.viewer_open() && self.history.at_top()
                } else {
                    count > 0
                }
                && !self
                    .bridge
                    .as_ref()
                    .is_some_and(|b| b.chat.owns_keyboard() || b.console_pane.is_open())
                && !egui::Popup::is_any_open(&ctx)
                && ctx.memory(|m| m.top_modal_layer().is_none())
                && !ui.rect_contains_pointer(composer_bounds)
                && !(dock_active && ui.rect_contains_pointer(voice_dock))
                && !editing_title
                && scroll.abs() > 12.
            {
                let deep = scroll < 0.;
                if deep != self.options.deep {
                    self.options.deep = deep;
                    ctx.request_repaint();
                }
            }
            // Input above only changes next-frame options. This frame's
            // content must use the same scene as its already-painted lake.
            let p = ui.painter().clone();
            let lake_title_enabled = !scene.deep
                && !settings_modal
                && !self.voice_open
                && !self.audience.open()
                && self.bridge.as_ref().is_some_and(|b| {
                    b.login.is_some()
                        && (!b.pending || editing_title)
                        && b.view
                            .as_ref()
                            .is_some_and(|v| v.moderation_enabled && v.console.scope.uid.is_some())
                });
            let mut title_clicked = false;
            if !scene.deep {
                if lake_title_enabled {
                    title_clicked =
                        broadcast_console::edit_gesture(ui, header_area, "lake-title", english);
                }
                let reception = if self.options.controller_qa() {
                    #[cfg(feature = "qa-fixtures")]
                    let label = controller_login_frame.as_ref().map_or_else(
                        || {
                            if self.options.qa_controller_receive {
                                controller_transport_view::View::new(
                                    controller_transport_view::Phase::Unauthorized,
                                    None,
                                )
                                .label(english)
                            } else {
                                controller_receive_view::View::from_stage(false, None, None)
                                    .label(english)
                            }
                        },
                        |frame| frame.label,
                    );
                    #[cfg(not(feature = "qa-fixtures"))]
                    let label = tr("NATIVE PREVIEW · 本地预览", "NATIVE PREVIEW · Offline");
                    label
                } else if self.options.synthetic_feed {
                    #[cfg(feature = "qa-fixtures")]
                    let label = self.core_flow.as_ref().map_or_else(
                        || match self
                            .synthetic_feed
                            .as_ref()
                            .map(live_fixture::LiveFixture::status)
                        {
                            Some(live_fixture::Status::Ready) => {
                                core_flow_status::Stage::Received.label(english)
                            }
                            Some(live_fixture::Status::Failed(_)) => {
                                core_flow_status::Stage::FeedFailed.label(english)
                            }
                            Some(live_fixture::Status::Closed) => {
                                core_flow_status::Stage::Closed.label(english)
                            }
                            _ => core_flow_status::Stage::Receiving.label(english),
                        },
                        |host| host.stage().label(english),
                    );
                    #[cfg(not(feature = "qa-fixtures"))]
                    let label = tr("NATIVE PREVIEW · 离线预览", "NATIVE PREVIEW · Offline");
                    label
                } else if let Some(room) = self.bridge.as_ref().and_then(|b| b.room.as_deref()) {
                    room_status(room, english)
                } else if self.options.fixture {
                    tr("QA 场景 · 虚构数据", "QA scene · synthetic data")
                } else {
                    tr("未连接直播间", "No room connected")
                };
                let interactive = active
                    && !settings_modal
                    && !self.voice_open
                    && !self.audience.open()
                    && !editing_title;
                let connection = self.bridge.as_ref().and_then(|b| b.room.as_deref());
                let explicit_qa = self.options.fixture
                    || self.options.controller_qa()
                    || self.options.synthetic_feed;
                if !explicit_qa && connection.is_some_and(|room| room.status == "connected") {
                    self.header
                        .reception_light(ui, header_area, reception, interactive);
                } else if explicit_qa || connection.is_some() {
                    p.text(
                        rect(96., 177., 1., 1.).min,
                        Align2::LEFT_TOP,
                        reception,
                        body(12.),
                        muted,
                    );
                }
                if let Some(clock) =
                    self.bridge
                        .as_ref()
                        .and_then(|b| b.view.as_ref())
                        .and_then(|v| {
                            v.console
                                .on_air_time(&ctx, active && !settings_modal && !self.voice_open)
                        })
                {
                    self.header.live_timer(ui, r, &clock, english, interactive);
                }
            }
            if !scene.deep {
                let room = self
                    .bridge
                    .as_ref()
                    .and_then(|bridge| bridge.room.as_deref());
                let featured = room.and_then(|room| room.featured());
                let caption_progress = room
                    .filter(|room| !self.options.fixture && room.caption_speaking())
                    .and_then(|room| room.caption_fraction());
                let incoming = featured.map(|event| history::lake_event_text(event, english));
                let preparation = self
                    .bridge
                    .as_ref()
                    .filter(|b| b.login.is_some())
                    .and_then(|b| b.view.as_ref())
                    .filter(|v| v.moderation_enabled)
                    .and_then(|v| v.console.preparation_title())
                    .filter(|_| incoming.is_none() && !self.options.fixture);
                let (spoken, progress) = (
                    incoming
                        .as_deref()
                        .or(preparation)
                        .unwrap_or("waiting for the first word…"),
                    caption_progress,
                );
                #[cfg(feature = "qa-fixtures")]
                let (spoken, progress) = if self.options.fixture {
                    let (s, f) = fixture::line(sec);
                    (
                        s,
                        Some(if self.options.capture.is_some() {
                            0.55
                        } else {
                            f
                        }),
                    )
                } else {
                    (spoken, progress)
                };
                let inline = featured.filter(|_| !self.options.fixture).map(|event| {
                    danmaku_native_scene::emotes::Inline::new(
                        spoken,
                        &self.history.assets.runs(ui.ctx(), event),
                    )
                });
                let galley = if self.options.fixture || incoming.is_some() || preparation.is_some()
                {
                    danmaku_native_scene::layout_caption(
                        &p,
                        inline.as_ref().map_or(spoken, |runs| runs.text.as_str()),
                        r.width(),
                        l.caption_width,
                        FontFamily::Name(fonts::BOLD.into()),
                    )
                } else {
                    lake_header::waiting_caption(&p, l.caption_width, ink, spoken)
                };
                #[cfg(not(feature = "qa-fixtures"))]
                let painted = false;
                #[cfg(feature = "qa-fixtures")]
                let mut painted = false;
                #[cfg(feature = "qa-fixtures")]
                if let Some(caption) = synthetic_projection
                    .as_ref()
                    .and_then(|projected| projected.caption)
                {
                    live_fixture_scene::paint_caption(&p, &l, scene, r.width(), caption);
                    painted = true;
                }
                if !painted && !editing_title {
                    let caption_layout = l;
                    if preparation.is_some() && lake_title_enabled {
                        let bottom = egui::pos2(l.caption_left, caption_layout.horizon_y - 16.);
                        let bounds =
                            Rect::from_min_size(bottom - vec2(0., galley.size().y), galley.size());
                        title_clicked |= broadcast_console::edit_gesture(
                            ui,
                            bounds,
                            "lake-preparation-title",
                            english,
                        );
                    }
                    if let Some(event) = featured {
                        let bounds = lake_caption::byline(
                            ui,
                            &caption_layout,
                            &galley,
                            event,
                            english,
                            muted,
                        );
                        if !settings_modal
                            && !self.voice_open
                            && let Some((room, view)) =
                                room.zip(self.bridge.as_ref().and_then(|b| b.view.as_ref()))
                            && room.history.session_id == view.history.session()
                            && let Some(item) = room.featured_item()
                            && lake_peek::same_event(&item.event, event)
                        {
                            let button = ui.interact(
                                bounds,
                                ui.id().with(("featured-viewer", identity)),
                                Sense::click(),
                            );
                            button.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::WidgetType::Button,
                                    true,
                                    &event.user_name,
                                )
                            });
                            if button.clicked() && self.history.open_peek(&view.history, item) {
                                self.options.deep = true;
                            }
                        }
                    }
                    if !title_clicked
                        && incoming.is_none()
                        && preparation.is_none()
                        && !self.options.fixture
                    {
                        danmaku_native_scene::paint_waiting(&p, &caption_layout, scene, &galley);
                    } else if !title_clicked {
                        danmaku_native_scene::paint_caption(
                            &p,
                            &caption_layout,
                            scene,
                            &galley,
                            progress,
                            age,
                        );
                    }
                    if !title_clicked && let Some(inline) = inline {
                        inline.paint_lake(&p, &caption_layout, &galley);
                    }
                }
                let peek = room
                    .zip(self.bridge.as_ref().and_then(|b| b.view.as_ref()))
                    .filter(|(room, view)| {
                        room.history.session_id == view.history.session()
                            && active
                            && !self.bridge.as_ref().is_some_and(|b| {
                                b.chat.owns_keyboard()
                                    || b.console_pane.is_open()
                                    || b.lake_editor.is_some()
                            })
                            && !egui::Popup::is_any_open(&ctx)
                            && ctx.memory(|m| m.top_modal_layer().is_none())
                            && !self.options.deep
                            && !self.options.setup
                            && !settings_modal
                            && !self.voice_open
                            && !self.audience.open()
                    })
                    .and_then(|(room, view)| {
                        lake_peek::show(
                            ui,
                            lake_peek::Layout::new(r, l.horizon_y, voice_dock),
                            room,
                            english,
                            water_ink,
                        )
                        .map(|selected| {
                            selected.is_some_and(|item| self.history.open_peek(&view.history, item))
                        })
                    });
                if peek == Some(true) {
                    self.options.deep = true;
                    ctx.request_repaint();
                }
                if count > 0 {
                    let label = history_count(count, english);
                    let response = lake_depth::link(
                        ui,
                        history_link,
                        &label,
                        egui::pos2(r.left() + 96. * sx, r.bottom() - 40. * sy),
                        water_muted,
                        peek.is_none(),
                    );
                    if depth.changed
                        && !settings_modal
                        && !self.voice_open
                        && !self.bridge.as_ref().is_some_and(|b| b.chat.owns_keyboard())
                    {
                        response.request_focus();
                    }
                    if response.clicked()
                        && !settings_modal
                        && !self.voice_open
                        && !self.audience.open()
                    {
                        self.options.deep = true;
                        ctx.request_repaint();
                    }
                }
            } else {
                let back = lake_depth::archive_header(
                    ui,
                    surface_link,
                    r,
                    english,
                    scene.night,
                    !self.history.viewer_open(),
                );
                #[cfg(feature = "qa-fixtures")]
                if self.options.fixture {
                    fixture::history(ui, r, scene.night);
                } else if let Some(projected) = &synthetic_projection {
                    live_fixture_scene::paint_history(ui, r, scene.night, projected);
                }
                if let Some(b) = &mut self.bridge
                    && let Some(v) = &b.view
                {
                    v.history
                        .paint_stats(ui, history::stats_rect(r), english, active, ink, muted);
                    self.history.observe(&v.history);
                    let card_open = self.history.viewer_open();
                    if depth.changed && !card_open {
                        self.history.reopen_archive(&v.history);
                    }
                    if card_open {
                        let mut backdrop = ui.new_child(
                            egui::UiBuilder::new()
                                .id_salt("history")
                                .max_rect(danmaku_native_scene::history_list_rect(r))
                                .disabled(),
                        );
                        // Give the viewer's recent messages priority. A peek from the
                        // surface may have no cached archive to show behind the glass.
                        let ready = !b.pending && self.history.viewer_loaded();
                        if let Some(read) = self.history.show_archive(
                            &mut backdrop,
                            &v.history,
                            english,
                            scene.night,
                            ready,
                        ) {
                            b.submit_history(read);
                        }
                    }
                    if !card_open {
                        let mut child = ui.new_child(
                            egui::UiBuilder::new()
                                .id_salt("history")
                                .max_rect(danmaku_native_scene::history_list_rect(r)),
                        );
                        self.show_history_contents(
                            &mut child,
                            settings_modal,
                            english,
                            scene.night,
                        );
                    }
                    self.show_viewer_panel(
                        ui,
                        window,
                        scene.night,
                        english,
                        settings_modal,
                        active,
                    );
                } else if !self.options.fixture
                    && !self.options.synthetic_feed
                    && !self.options.controller_qa()
                {
                    p.text(
                        rect(80., 280., 1., 1.).min,
                        Align2::LEFT_TOP,
                        tr("本场还没有弹幕", "No messages this session"),
                        body(18.),
                        muted,
                    );
                }
                if let Some((name, text)) = self
                    .bridge
                    .as_ref()
                    .and_then(|b| b.room.as_deref())
                    .and_then(|room| room.now_reading())
                {
                    let colon = if english { ": " } else { "：" };
                    let label = format!("{} · {name}{colon}{text}", tr("正在读", "Now reading"));
                    let mut job = egui::text::LayoutJob::simple_singleline(
                        label,
                        body(12.5),
                        voices::water_ink(scene.night),
                    );
                    let now_column = history::stats_rect(r);
                    job.wrap.max_width = now_column.width();
                    job.wrap.max_rows = 1;
                    let text = p.layout_job(job);
                    let right = now_column.right();
                    let pos = egui::pos2(
                        right - text.size().x,
                        r.top() + 112. * sy + 9. - text.size().y / 2.,
                    );
                    p.galley(pos, text, muted);
                }
                if let Some(response) = back {
                    if depth.changed && !settings_modal && !self.voice_open {
                        response.request_focus();
                    }
                    if response.clicked() {
                        self.options.deep = false;
                        ctx.request_repaint();
                    }
                }
            }
            if title_clicked && let Some(b) = &mut self.bridge {
                b.toggle_lake_editor();
                ctx.request_repaint();
            }
            if let Some(b) = &mut self.bridge
                && b.lake_editor.is_some()
            {
                let left = 94. * sx;
                let width = (r.width() - 2. * left).min(750.);
                let area = Rect::from_min_size(
                    egui::pos2(
                        r.left() + left,
                        l.horizon_y - if width < 625. { 105. } else { 118. },
                    ),
                    vec2(width, 118.),
                );
                let mut editor_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt("lake-broadcast-editor")
                        .max_rect(area),
                );
                drawer::style(&mut editor_ui, scene.night);
                let outside = !title_clicked
                    && !egui::Popup::is_any_open(&ctx)
                    && ctx.input(|i| {
                        i.pointer.primary_pressed()
                            && i.pointer.interact_pos().is_some_and(|pos| {
                                !area.contains(pos) && !header_area.contains(pos)
                            })
                    });
                if outside {
                    b.lake_editor = None;
                } else {
                    b.show_lake_editor(&mut editor_ui);
                    if b.lake_editor.is_none() {
                        ctx.memory_mut(|m| m.request_focus(ui.id().with("lake-title")));
                    }
                }
            }
            let settings_voice = self.voice_open
                && matches!(
                    self.drawer_page,
                    drawer::Page::Voices | drawer::Page::AddVoice
                );
            let mut want_drawer = self.drawer || settings_voice;
            let mut close_voice = false;
            if !self.options.deep || self.drawer || self.voice_open || self.options.setup {
                self.history.cancel_mention();
            }
            if !settings_modal
                && !self.voice_open
                && (!scene.deep || (!card_on_lake && !self.history.viewer_open()))
                && !self.options.setup
                && let Some(b) = &mut self.bridge
                && b.login.is_some()
            {
                let mut composer = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt("account-chat")
                        .max_rect(composer_bounds),
                );
                if !scene.night {
                    composer.visuals_mut().weak_text_color = Some(water_muted);
                    composer.visuals_mut().widgets.noninteractive.bg_stroke =
                        egui::Stroke::new(1., water_muted.gamma_multiply(0.42));
                }
                b.chat.glass = self.glass.clone();
                b.show_chat(&mut composer, english, scene.night, active && !self.reduced);
                self.fallback.ensure(&ctx, b.chat.draft());
            }
            if self.options.deep != scene.deep && active && !self.reduced && !settings_modal {
                let session = self
                    .bridge
                    .as_ref()
                    .and_then(|b| b.view.as_ref())
                    .map(|v| v.history.session());
                self.depth_motion
                    .depart(ui, foreground_start, window, scene, session, depth);
            }
            panel_motion::fade(ui, foreground_start, content);
            ui.set_clip_rect(initial_clip);
            let r = window;
            if !self.options.qa_controller_receive {
                egui::Area::new("window-chrome".into())
                    .order(egui::Order::Foreground)
                    .fixed_pos(r.min)
                    .movable(false)
                    .fade_in(false)
                    .constrain(false)
                    .show(&ctx, |ui| {
                        ui.set_min_size(vec2(r.width(), 40.));
                        chrome::show(
                            ui,
                            r,
                            scene.night,
                            english,
                            &mut want_drawer,
                            self.guide.is_none() && (!self.voice_open || settings_voice),
                        );
                    });
            }
            if self.drawer && !want_drawer {
                self.leave.request(Nav::CloseDrawer, now);
            } else if settings_voice {
                close_voice = !want_drawer;
            } else if !self.drawer
                && self
                    .bridge
                    .as_ref()
                    .and_then(|b| b.view.as_ref())
                    .map_or(want_drawer, |view| {
                        self.history
                            .settings_transition(view, &mut self.aliases, want_drawer)
                    })
            {
                self.drawer_page = drawer::Page::Home;
                self.drawer = true;
                self.voice_open = false;
            }
            if !self.voice_editor.unsaved()
                && !self.voice_editor.saving()
                && !settings_modal
                && switch.is_some_and(|response| response.clicked())
            {
                self.voice_open = !self.voice_open;
            }
            if let Some(b) = &mut self.bridge
                && let Some(scope) = &b.viewer_playback
                && (!self.options.deep
                    || self.voice_open
                    || self.drawer
                    || self.options.setup
                    || b.view
                        .as_ref()
                        .and_then(|v| self.history.voice_scope(&v.history))
                        .as_ref()
                        != Some(scope))
            {
                if let Some(cancel) = &b.lake_cancel {
                    cancel.cancel();
                }
                b.viewer_playback = None;
                b.lake_result = None;
            }
            if !self.voice_open {
                if let Some(b) = &mut self.bridge {
                    b.fish = None;
                    if b.recovery.is_some() {
                        b.cancel_recovery();
                        ctx.data_mut(|d| d.remove::<bool>("drawer-edit-key".into()));
                    }
                    b.doubao_scan.retire();
                }
                if let Some(cancel) = self
                    .bridge
                    .as_ref()
                    .filter(|b| b.viewer_playback.is_none())
                    .and_then(|b| b.lake_cancel.as_ref())
                {
                    cancel.cancel();
                }
                self.voice_editor.cancel_removal();
                self.voice_review = None;
                self.awaiting_reference = None;
                self.model_form = None;
                self.model_connection = None;
                self.reference = None;
            }
            let settings_open = self.drawer || settings_voice;
            // A dismissed login or provider editor must retire its ticket and
            // texture immediately, including during the decorative sheet exit.
            let private_console = self
                .bridge
                .as_ref()
                .is_some_and(|b| b.console_pane.showing_private_content());
            let retain_contents = !private_console
                && self.guide.is_none()
                && !self.obs_pane.is_open()
                && !self.bridge.as_ref().is_some_and(|b| {
                    b.room_qr.is_some() || b.doubao_scan.active() || b.fish.is_some()
                });
            let incoming_page = self.drawer_page;
            let depth = u8::from(self.drawer_page != drawer::Page::Home)
                + u8::from(self.drawer_page == drawer::Page::About || self.nested_drawer_editor())
                + u8::from(self.voice_review.is_some());
            let wide = self.drawer
                && self.drawer_page == drawer::Page::Obs
                && !self.obs_pane.is_open()
                && self
                    .bridge
                    .as_ref()
                    .is_some_and(|b| !b.console_pane.is_open() && b.overlay_pane.wide());
            let (panel, width_animating) = self.drawer_motion.panel(
                r,
                ctx.input(|i| i.time),
                settings_open.then_some(wide),
                self.reduced || !active,
            );
            let pose = self.drawer_motion.frame(
                ctx.input(|i| i.time),
                settings_open.then_some((self.drawer_page, depth)),
                self.reduced || !active,
            );
            if width_animating
                || pose.sheet != u8::from(settings_open) as f32
                || pose.scrim != u8::from(settings_open) as f32
                || pose.page_alpha < 1. && settings_open
            {
                pacing::animate(&ctx);
            }
            let mut surface = (settings_open || pose.sheet > 0.)
                .then(|| drawer::Surface::new(ui, r, panel, scene.night, pose, &self.glass));
            if let Some(surface) = &mut surface {
                if !settings_open {
                    self.drawer_exit.show(surface, pose.sheet);
                } else if retain_contents && pose.page_alpha < 1. {
                    self.drawer_exit.depart(surface, pose);
                }
                if settings_open && surface.outside {
                    if settings_voice {
                        close_voice = true;
                    } else {
                        self.leave.request(Nav::CloseDrawer, now);
                    }
                }
            } else {
                self.drawer_exit = Default::default();
            }
            let picker_open = self.voice_open && !settings_open;
            let picker = self.picker_motion.frame(
                panel_motion::Panel::Picker,
                picker_open,
                ctx.input(|i| i.time),
                self.reduced || !active,
            );
            if picker.moving {
                pacing::animate(&ctx);
            }
            let amount = picker.opacity;
            let picker_visible = !settings_open && (picker_open || amount > 0.);
            if let Some(b) = &mut self.bridge {
                b.show_picker_queue(picker_visible);
            }
            if picker_visible
                && let Some(b) = &mut self.bridge
                && let Some(v) = &b.view
            {
                let feedback =
                    b.error.is_some() || b.lake_cancel.is_some() || b.lake_result.is_some();
                let live = b.room.as_deref().filter(|room| room.running);
                let recovering = b.recovery.is_some();
                let mut bounds = voices::picker_rect(r, v.voices.count(), feedback, live.is_some());
                let morph = if self.reduced || !active || !picker_open {
                    0.
                } else {
                    0.17
                };
                let progress = ctx.animate_bool_with_time(
                    ui.id().with("voice-service-sheet"),
                    recovering,
                    morph,
                );
                let target_height = b.recovery.as_ref().map_or(bounds.height(), |target| {
                    let rows = target.rows(&v.voices, b.doubao_scan.active(), b.error.is_some());
                    voices::picker_rect(r, rows, false, false).height()
                });
                let height = ctx.animate_value_with_time(
                    ui.id().with("voice-service-height"),
                    target_height,
                    if recovering || progress > 0. {
                        morph
                    } else {
                        0.
                    },
                );
                bounds.min.y = bounds.bottom() - height.min((r.height() - 186.).max(1.));
                let panel = Rect::from_center_size(
                    bounds.center() + picker.shift,
                    bounds.size() * picker.scale,
                );
                let mut exit_recovery = false;
                if picker_open {
                    // A newly opened or reopened menu must own the very next outside press.
                    // Keep the dock available to toggle it closed and operate the waterline.
                    let above_dock =
                        Rect::from_min_max(r.min, egui::pos2(r.right(), voice_button.top()));
                    let outside = ui
                        .interact(
                            above_dock,
                            ui.id().with("picker-outside"),
                            Sense::click() - Sense::focusable_noninteractive(),
                        )
                        .clicked();
                    let pointer_close = ctx.input(|i| {
                        i.pointer.primary_clicked()
                            && i.pointer
                                .interact_pos()
                                .is_some_and(|p| !panel.contains(p) && !voice_button.contains(p))
                    });
                    let escape = if recovering {
                        settings_ui::back_key(ui)
                    } else {
                        ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
                    };
                    exit_recovery = escape && recovering;
                    if outside || pointer_close || escape && !recovering {
                        self.voice_open = false;
                        ctx.memory_mut(|m| m.request_focus(ui.id().with("voice-switch")));
                        ctx.request_repaint();
                    }
                }
                let mut painter = ui.painter().clone();
                painter.set_opacity(amount.clamp(0., 1.));
                self.glass
                    .paint_rounded_sheet(&painter, panel, scene.night, 20);
                let mut child = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt("lake-picker")
                        .max_rect(panel.shrink(16.)),
                );
                child.set_clip_rect(panel.shrink(12.).intersect(r));
                drawer::style(&mut child, scene.night);
                settings_ui::apply(&mut child);
                child.spacing_mut().item_spacing.y = 4.;
                if !active || self.reduced {
                    child.style_mut().animation_time = 0.;
                }
                let entering = if recovering { progress } else { 1. - progress };
                child.set_opacity((amount * (0.60 + 0.40 * entering)).clamp(0., 1.));
                if !self.voice_open {
                    child.disable();
                }
                if picker_open {
                    child.interact(
                        panel,
                        child.id().with("surface"),
                        Sense::click() - Sense::focusable_noninteractive(),
                    );
                }
                if recovering {
                    if exit_recovery {
                        b.cancel_recovery();
                        ctx.request_repaint();
                    } else if picker_open && self.voice_open {
                        b.recover_picker(&mut child, self.audition_text.as_deref(), || {
                            sound_file::choose_directory(frame)
                        });
                    }
                    let editor = b.recovery.is_some() && ctx.output(|o| o.ime.is_some());
                    ctx.data_mut(|d| d.insert_temp("drawer-edit-key".into(), editor));
                    if b.recovery.is_none() && picker_open && self.voice_open {
                        ctx.request_discard("return to the voice list without a blank frame");
                    }
                } else {
                    voices::audition_status(&mut child, b, english);
                    let action = v.voices.picker(
                        &mut child,
                        voices::VoiceListState {
                            english,
                            enabled: !b.pending && b.lake_cancel.is_none(),
                            speech: v.speech,
                            revision: v.revision,
                        },
                        live,
                        &mut b.picker_queue,
                        !self.reduced && active && picker_open,
                    );
                    if self.voice_open {
                        match action {
                            Some(voices::VoiceAction::Manage) => {
                                self.drawer_page = drawer::Page::Voices
                            }
                            Some(voices::VoiceAction::Add) => {
                                self.drawer_page = drawer::Page::AddVoice
                            }
                            Some(voices::VoiceAction::Audition(target)) => b
                                .audition_lake_with_text(
                                    target,
                                    v.revision,
                                    self.audition_text.as_deref(),
                                ),
                            Some(voices::VoiceAction::Speech(value)) => {
                                b.submit(danmakuvoice::PreviewAction::Speech(value))
                            }
                            Some(voices::VoiceAction::Default(edit)) => {
                                b.select_default_preset(edit)
                            }
                            Some(voices::VoiceAction::Recover(id, goal)) => {
                                b.begin_recovery(id, goal);
                                ctx.request_repaint();
                            }
                            _ => {}
                        }
                    }
                }
            }
            let escape = if settings_voice {
                self.drawer_escape(&ctx)
            } else {
                None
            };
            if settings_voice
                && self.voice_open
                && !self.drawer
                && let Some(b) = &mut self.bridge
                && b.view.is_some()
                && let Some(surface) = surface.as_mut()
            {
                let page = self.drawer_page;
                let voice_ui = &mut surface.ui;
                let content = voice_ui.max_rect();
                let mut child = voice_ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt(("voices", page))
                        .max_rect(content),
                );
                let mut header_action = {
                    let ink = drawer::style(&mut child, scene.night);
                    let can_leave = !((self.model_form.is_some()
                        || self.dots_form.is_some()
                        || self.reference.is_some())
                        && b.pending);
                    let nested_voice = self.editing_preset.is_some()
                        || b.doubao_scan.active()
                        || self.dots_form.is_some()
                        || self.reference.is_some()
                        || self.model_form.is_some()
                        || b.fish.is_some()
                        || self.voice_review.is_some();
                    let back = can_leave && nested_voice && settings_ui::back_key(&child);
                    child
                        .add_enabled_ui(can_leave, |ui| {
                            drawer::heading(ui, page, true, english, ink, pose, false)
                        })
                        .inner
                        .or((can_leave && close_voice).then_some(Nav::CloseDrawer))
                        .or(back.then_some(Nav::Back))
                        .or(escape.filter(|_| can_leave))
                };
                let mut page_body = drawer::page_body(&mut child, pose);
                let child = &mut page_body;
                let inventory = !b.doubao_scan.active()
                    && b.fish.is_none()
                    && self.model_form.is_none()
                    && self.model_connection.is_none()
                    && self.reference.is_none()
                    && self.dots_form.is_none()
                    && self.editing_preset.is_none();
                voices::style_form(child);
                settings_ui::apply(child);
                if inventory || self.editing_preset.is_some() {
                    voices::audition_status(child, b, english);
                }
                voices::sheet_body(child, |child| {
                    let Some(v) = &b.view else { return };
                    if inventory
                        && page == drawer::Page::Voices
                        && let Some(notice) = b
                            .room
                            .as_deref()
                            .filter(|r| r.running)
                            .and_then(|room| room.speech_notice())
                    {
                        let label = tr("本场最近提醒", "Latest session notice");
                        child.label(
                            egui::RichText::new(format!("{label} · {}", notice.text(english)))
                                .size(13.)
                                .color(settings_ui::Ink::new(child).rose),
                        );
                        child.add_space(5.);
                    }
                    if b.fish
                        .as_ref()
                        .and_then(|form| form.binding.as_ref())
                        .is_some_and(|(scope, connection)| {
                            *scope != v.console.scope || *connection != v.voices.fish_connection
                        })
                    {
                        b.fish = None;
                    }
                    let provider = if page == drawer::Page::AddVoice && self.voice_review.is_none()
                    {
                        let can_switch = !b.pending
                            && b.lake_cancel.is_none()
                            && !self
                                .dots_form
                                .as_ref()
                                .is_some_and(dots_form::Form::has_draft)
                            && !self
                                .model_form
                                .as_ref()
                                .is_some_and(sovits_form::Form::has_draft)
                            && !b.doubao_scan.active()
                            && b.fish.as_ref().is_none_or(|f| !f.has_draft());
                        let (provider, changed) = v.voices.tabs(child, english, can_switch);
                        if changed {
                            b.fish = None;
                            self.dots_form = None;
                            self.model_form = None;
                            self.model_connection = None;
                        }
                        if provider == voices::Service::Fish && b.fish.is_none() {
                            b.fish = Some(fish_form::Form {
                                revision: v.revision,
                                binding: Some((v.console.scope, v.voices.fish_connection.clone())),
                                ..Default::default()
                            });
                        }
                        Some(provider)
                    } else {
                        None
                    };
                    let show_scan = b.doubao_scan.active();
                    b.doubao_scan.show(child, english);
                    let reviewing = self.voice_review.is_some();
                    if let Some(review) = &mut self.voice_review {
                        match review.show(child, english, header_action.is_some()) {
                            voices::Decision::Waiting => return,
                            voices::Decision::Keep => {
                                self.voice_review = None;
                                child.ctx().request_repaint();
                                return;
                            }
                            voices::Decision::Discard(destination) => {
                                self.voice_review = None;
                                header_action = Some(destination);
                            }
                        }
                    } else if show_scan {
                        // The challenge and cancel action occupy the voice sheet.
                    } else if let Some(form) = &mut b.fish {
                        let rev = v.revision;
                        let action = form.show(
                            child,
                            v.voices.fish_connection.as_deref(),
                            rev,
                            b.pending || b.lake_cancel.is_some(),
                            english,
                        );
                        let preview = form.preview.take();
                        if let Some(cancel) = &b.lake_cancel {
                            if child.button(tr("取消试听", "Cancel preview")).clicked() {
                                cancel.cancel();
                            }
                        } else if let Some(result) = &b.lake_result {
                            child.label(match result {
                                Ok(()) => tr("试听完成", "Preview finished"),
                                Err(reason) => reason.split_once(" / ").map_or_else(
                                    || {
                                        if english {
                                            "Preview failed. Check the model and connection."
                                        } else {
                                            reason.as_str()
                                        }
                                    },
                                    |(zh, en)| if english { en } else { zh },
                                ),
                            });
                        }
                        if settings_ui::back_link(child, tr("返回声音列表", "Back to voices"))
                        {
                            header_action = Some(Nav::Back);
                        } else if let Some(request) = action {
                            b.fish_request(rev, request);
                        } else if let Some((connection, model)) = preview {
                            b.audition_lake_with_text(
                                danmakuvoice::preview_sounds::LakeAudition::FishDraft {
                                    connection,
                                    model,
                                },
                                rev,
                                self.audition_text.as_deref(),
                            );
                        }
                    } else if let Some(form) = &mut self.model_form {
                        let choose = || sound_file::choose_reference(frame);
                        let action = match (&self.model_connection, &b.models) {
                            (Some(_), Some((rev, Ok(scan)))) if *rev == v.revision => {
                                form.catalog(child, scan, v.revision, english, !b.pending, choose)
                            }
                            _ => form.show(child, v.revision, english, !b.pending, choose),
                        };
                        match action {
                            Some(sovits_form::Action::Pick(pair)) => {
                                if let Some(connection) = &self.model_connection {
                                    b.select_model(v.revision, connection, pair);
                                }
                            }
                            Some(sovits_form::Action::Refresh) => {
                                self.model_form = None;
                                if let Some(connection) = &self.model_connection {
                                    b.scan_models(v.revision, connection);
                                }
                            }
                            Some(sovits_form::Action::Save(edit)) => b.save_model(*edit),
                            Some(sovits_form::Action::Back) => header_action = Some(Nav::Back),
                            None => {}
                        }
                    } else if let Some(connection) = self.model_connection.as_deref() {
                        let revision = v.revision;
                        match sovits_catalog::show(
                            child,
                            b.models.as_ref(),
                            revision,
                            english,
                            !b.pending,
                        ) {
                            Some(sovits_catalog::Action::Pick(pair)) => {
                                b.select_model(revision, connection, pair)
                            }
                            Some(sovits_catalog::Action::Refresh) => {
                                b.scan_models(revision, connection)
                            }
                            Some(sovits_catalog::Action::Back) => self.model_connection = None,
                            None => {}
                        }
                    } else if let Some(editor) = &mut self.reference {
                        if let Some((source, path, text)) =
                            editor.show(child, v.revision, english, !b.pending, || {
                                sound_file::choose_reference(frame)
                            })
                            && !b.save_dots_reference(source, path, text)
                        {
                            editor.settle(Err(
                                tr("未能提交修改", "Could not submit the change").into()
                            ));
                        }
                    } else if let Some(form) = &mut self.dots_form {
                        child.add_space(8.);
                        let settings = child
                            .add_enabled_ui(!b.pending, |ui| {
                                settings_ui::back_link(ui, tr("连接设置", "Connection settings"))
                            })
                            .inner;
                        child.heading(tr("用一段录音做一个声音", "Make a voice from a recording"));
                        if settings {
                            header_action = Some(Nav::Back);
                        } else if let Some(edit) =
                            form.show(child, v.revision, english, !b.pending, || {
                                sound_file::choose_reference(frame)
                            })
                            && !b.add_dots_voice(edit)
                        {
                            form.error =
                                Some(tr("保存请求未送达", "Save request could not be sent").into());
                        }
                    } else {
                        let enabled = !b.pending && b.lake_cancel.is_none();
                        let action = match page {
                            drawer::Page::Voices => v.voices.management(
                                child,
                                voices::VoiceListState {
                                    english,
                                    enabled,
                                    speech: v.speech,
                                    revision: v.revision,
                                },
                                &mut self.audition_text,
                                self.editing_preset.as_deref(),
                                &mut self.voice_editor,
                            ),
                            drawer::Page::AddVoice => {
                                v.voices
                                    .add(child, english, enabled, v.revision, provider.unwrap())
                            }
                            _ => None,
                        };
                        match action {
                            Some(voices::VoiceAction::Manage) => {
                                self.drawer_page = drawer::Page::Voices
                            }
                            Some(voices::VoiceAction::Add) => {
                                self.editing_preset = None;
                                self.voice_editor = Default::default();
                                self.drawer_page = drawer::Page::AddVoice
                            }
                            Some(voices::VoiceAction::BeginDoubao(revision)) => {
                                b.begin_doubao(revision, false)
                            }
                            Some(voices::VoiceAction::Fish) => {
                                b.fish = Some(fish_form::Form {
                                    revision: v.revision,
                                    binding: Some((
                                        v.console.scope,
                                        v.voices.fish_connection.clone(),
                                    )),
                                    ..Default::default()
                                });
                            }
                            Some(voices::VoiceAction::WebDoubao(revision)) => {
                                b.begin_doubao(revision, true)
                            }
                            Some(voices::VoiceAction::ResumeDoubao(revision)) => {
                                b.resume_doubao(revision)
                            }
                            Some(voices::VoiceAction::Audition(target)) => b
                                .audition_lake_with_text(
                                    target,
                                    v.revision,
                                    self.audition_text.as_deref(),
                                ),
                            Some(voices::VoiceAction::Speech(value)) => {
                                b.submit(danmakuvoice::PreviewAction::Speech(value))
                            }
                            Some(voices::VoiceAction::Service(rev, kind, id, action)) => {
                                b.control_local_service(rev, kind, id, action)
                            }
                            Some(voices::VoiceAction::ChooseDirectory(revision, kind)) => b
                                .choose_local_directory(revision, kind, || {
                                    sound_file::choose_directory(frame)
                                }),
                            Some(voices::VoiceAction::ClearDirectory(revision, kind)) => {
                                b.clear_local_directory(revision, kind)
                            }
                            Some(voices::VoiceAction::AddCatalog(revision, connection, voice)) => {
                                b.add_catalog(revision, connection, voice)
                            }
                            Some(voices::VoiceAction::EditConnection(
                                revision,
                                id,
                                name,
                                timeout,
                            )) => b.edit_saved_connection(revision, id, name, timeout),
                            Some(voices::VoiceAction::AddConnection(revision, kind)) => {
                                b.add_local_connection(revision, kind)
                            }
                            Some(voices::VoiceAction::ModelReference(id)) => {
                                self.awaiting_reference = Some(id.clone());
                                b.load_model_reference(v.revision, id);
                            }
                            Some(voices::VoiceAction::Reference(id)) => {
                                if b.load_dots_reference(v.revision, id.clone()) {
                                    self.reference = Some(reference_edit::Editor::new(id));
                                }
                            }
                            Some(voices::VoiceAction::ScanModels(id)) => {
                                b.scan_models(v.revision, &id);
                                self.model_connection = Some(id);
                            }
                            Some(voices::VoiceAction::NewDots(id)) => {
                                self.dots_form = Some(dots_form::Form::new(id, v.revision))
                            }
                            Some(voices::VoiceAction::Default(edit)) => {
                                b.select_default_preset(edit)
                            }
                            Some(voices::VoiceAction::Recover(id, goal)) => {
                                self.drawer_page = drawer::Page::Home;
                                b.begin_recovery(id, goal);
                                ctx.request_repaint();
                            }
                            Some(voices::VoiceAction::Edit(id)) => {
                                self.editing_preset =
                                    (self.editing_preset.as_ref() != Some(&id)).then_some(id);
                                self.voice_editor = voice_edit::Editor::inline();
                            }
                            Some(voices::VoiceAction::SavePreset(id, edit)) => {
                                if b.edit_saved_preset(&id, edit.clone()) {
                                    self.voice_editor.submitted(edit);
                                } else {
                                    self.voice_editor.failed_queue();
                                }
                            }
                            Some(voices::VoiceAction::RemovePreset(id)) => {
                                b.remove_saved_preset(v.revision, &id);
                            }
                            None => {}
                        }
                    }
                    let header_action = self.voice_editor.leave_when_saved(header_action);
                    if let Some(dest) = header_action
                        && !reviewing
                        && (b.fish.as_ref().is_some_and(fish_form::Form::has_draft)
                            || self
                                .dots_form
                                .as_ref()
                                .is_some_and(dots_form::Form::has_draft)
                            || self
                                .model_form
                                .as_ref()
                                .is_some_and(sovits_form::Form::has_draft)
                            || self
                                .reference
                                .as_ref()
                                .is_some_and(reference_edit::Editor::has_draft))
                    {
                        self.voice_review = Some(voices::Review::new(dest));
                        child.ctx().request_repaint();
                        return;
                    }
                    if header_action.is_some() {
                        self.editing_preset = None;
                        self.voice_editor = Default::default();
                        self.dots_form = None;
                        self.reference = None;
                        self.voice_open = false;
                        if header_action == Some(Nav::Back)
                            && !inventory
                            && !(page == drawer::Page::AddVoice && b.fish.is_some())
                        {
                            // Return to the page that opened this form, or to the model list
                            // when the user was editing a selection from that list.
                            if self.model_form.take().is_none() {
                                self.model_connection = None;
                            }
                            self.awaiting_reference = None;
                            b.fish = None;
                            b.doubao_scan.retire();
                            self.voice_open = true;
                        } else if page == drawer::Page::AddVoice && header_action == Some(Nav::Back)
                        {
                            b.fish = None;
                            self.drawer_page = drawer::Page::Voices;
                            self.voice_open = true;
                        } else {
                            self.drawer_page = drawer::Page::Home;
                            self.drawer = header_action == Some(Nav::Back);
                        }
                    }
                });
            }
            if let Some(surface) = &mut surface {
                if self.drawer
                    && !settings_voice
                    && !(private_console && self.leave.dest == Some(Nav::CloseDrawer))
                {
                    self.show_drawer(&mut surface.ui, frame, english, scene.night, now, pose);
                }
                if self.drawer && self.leave.dest == Some(Nav::CloseDrawer) {
                    self.navigate(&ctx);
                }
                let close = !self.voice_open && !self.drawer;
                let change =
                    self.drawer_page != incoming_page || self.leave.dest == Some(Nav::Back);
                // Keep only paint from the actual navigation frame. A private
                // form never becomes a second, retained copy behind the next page.
                if settings_open
                    && retain_contents
                    && !self.reduced
                    && active
                    && (close || (change && depth <= 1))
                {
                    self.drawer_exit.remember(surface);
                    ctx.request_repaint();
                } else if settings_open && (pose.page_alpha >= 1. || !retain_contents) {
                    self.drawer_exit = Default::default();
                }
                if settings_open {
                    surface.fade_contents(pose.sheet);
                }
                let editor = settings_open
                    && (ctx.output(|o| o.ime.is_some())
                        || ctx.any_popup_open()
                        || ctx.dragged_id().is_some());
                ctx.data_mut(|d| d.insert_temp("drawer-edit-key".into(), editor));
            }
        }
        if self.leave.dest.is_some() && self.leave.dest != Some(Nav::CloseDrawer) {
            self.navigate(&ctx);
        }
        if !self.drawer {
            if !self.voice_open
                || !matches!(
                    self.drawer_page,
                    drawer::Page::Voices | drawer::Page::AddVoice
                )
            {
                self.drawer_page = drawer::Page::Home;
            }
            if let Some(b) = &mut self.bridge {
                b.diagnostics.close();
                b.clear_review = None;
                b.advanced_review = None;
                b.logout_review = None;
                b.room_edit = None;
                b.room_qr = None;
                b.close_console();
                b.overlay_pane = Default::default();
            }
            self.about = Default::default();
            self.obs_pane = Default::default();
            if let Some(login) = self.bridge.as_ref().and_then(|b| b.login.as_ref()) {
                login.dismiss();
            }
            self.retire_guide();
            self.readings = None;
            self.rule_toggles_open = false;
            if self.backup_open {
                self.backup_open = false;
                self.backup_pane.close();
            }
            #[cfg(feature = "qa-fixtures")]
            {
                self.overlay = None;
                self.overlay_error = None;
            }
        }
        if !self.rule_toggles_open
            && let Some(b) = &mut self.bridge
        {
            if let Some(cancel) = &b.audition_cancel {
                cancel.cancel();
            }
            b.audition_result = None;
        }
        if let Some(b) = self.bridge.as_mut()
            && let Some(v) = &b.view
            && let Some(edit) = self.aliases.due(&ctx, v, !b.pending)
            && !b.edit_viewer_card(edit)
        {
            self.aliases.settle(Err("保存请求未送达".into()), 0);
        }
        if let Some((origin, age)) = reveal
            && let Some(old) = &self.lake_foreground
        {
            old.clip_destination(ui.painter(), foreground_start, origin, age);
        }
        if capture_foreground {
            self.lake_foreground = Some(danmaku_native_scene::LakeForeground::capture(
                ui.painter(),
                foreground_start,
                r,
            ));
        }
        if let Some(b) = &mut self.bridge {
            viewer_moderation::show_toast(
                &mut self.history,
                b,
                &ctx,
                english,
                scene.night,
                !self.drawer && !self.voice_open && !self.options.setup,
            );
        }
        if active
            && !scene.deep
            && !self.drawer
            && !self.voice_open
            && !self.options.setup
            && !self.audience.open()
            && self.history.moderation_toast.is_none()
            && let Some(b) = &self.bridge
        {
            if b.room.as_deref().is_none_or(|room| !room.running)
                && let Some(since) = b.migrated_at()
            {
                speech_notice::imported(&ctx, english, scene.night, since);
            } else {
                speech_notice::show(&ctx, b.room.as_deref(), english, scene.night);
            }
        }
        // A settings sheet can still leave most of the lake visible. Keep
        // the water, letters and reflection on one clock even without input.
        let surface_moving = !scene.deep
            && !self.options.setup
            && self.options.capture.is_none()
            && self.options.scene_time_ms.is_none();
        if let Some(delay) =
            pacing::next_frame(exposed, false, self.reduced, active_anim || surface_moving)
        {
            ctx.request_repaint_after(delay);
        }
        if let Some(s) = self.options.seconds {
            ctx.request_repaint_after(Duration::from_secs(s).saturating_sub(self.start.elapsed()));
        }
        if self.frame == 0 {
            println!(
                "native_first_ui_ms={} scale={}",
                self.start.elapsed().as_millis(),
                ctx.pixels_per_point()
            );
        }
        self.frame += 1;
        self.previous_focus = ctx.memory(|memory| memory.focused());
        if self.options.capture.is_some() && !self.capture_requested && ready {
            ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default()));
            self.capture_requested = true;
            ctx.request_repaint_after(Duration::from_millis(50));
        }
        if let Some(path) = &self.options.capture {
            let img = ctx.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::Screenshot { image, .. } => Some(image.clone()),
                    _ => None,
                })
            });
            if let Some(img) = img {
                let _ = self.capture_result.set(save_capture(path, &img));
                ctx.send_viewport_cmd(ViewportCommand::Close);
            } else if self.start.elapsed() > Duration::from_secs(30) {
                let _ = self
                    .capture_result
                    .set(Err("renderer screenshot timed out".into()));
                ctx.send_viewport_cmd(ViewportCommand::Close);
            } else {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
        } else if self.options.smoke {
            if self.frame > 1 && ready {
                if !self.capture_requested {
                    self.capture_requested = true;
                    println!("smoke: {}", self.controller_status);
                    if let Some(b) = &self.bridge {
                        let _ = self
                            .capture_result
                            .set(b.view.as_ref().map(|_| ()).ok_or_else(|| {
                                b.error
                                    .clone()
                                    .unwrap_or_else(|| "no verified snapshot".into())
                            }));
                    }
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
            } else {
                ctx.request_repaint_after(Duration::from_millis(30));
            }
        }
    }
}

#[cfg(feature = "native-login-trial")]
struct TrialWindow {
    host: native_login_trial_host::NativeLoginTrialHost,
    view: native_login_trial_view::NativeLoginTrialView,
}

#[cfg(feature = "native-login-trial")]
impl TrialWindow {
    fn draw_login(&mut self, ui: &mut egui::Ui, snapshot: &native_login_trial_host::Snapshot) {
        use native_login_trial_view::LoginTrialAction;
        match self.view.show(ui, snapshot, false) {
            Some(LoginTrialAction::Begin) => {
                let _ = self.host.begin();
            }
            Some(LoginTrialAction::Cancel(id)) => {
                let _ = self.host.cancel(&id);
            }
            None => {}
        }
    }

    #[cfg(feature = "native-receive-trial")]
    fn draw_receive(
        &mut self,
        ui: &mut egui::Ui,
        login: &native_login_trial_host::Snapshot,
        deep: bool,
    ) {
        use danmakuvoice::NativeBiliQrStatus;
        use native_login_trial_host::Phase as LoginPhase;
        use native_receive_trial_view::{Action, Phase, show, show_history};
        let verified = match (&login.phase, login.owner.as_ref()) {
            (LoginPhase::Active(NativeBiliQrStatus::OwnRoomReady { room, .. }), Some(owner)) => {
                Some((owner, *room))
            }
            _ => None,
        };
        let Some((owner, room)) = verified else {
            // Only the normal QR controller can produce room authorization.
            self.draw_login(ui, login);
            ui.separator();
            let _ = show(ui, Phase::NotVerified, None, false);
            show_history(ui, None, false);
            return;
        };

        // The QR pane says receipt is not connected. Once it has verified
        // the room, replace it with receipt state and a separately gated
        // fresh-login control, not another Start while receipt is settling.
        self.view.retire();
        if self.host.can_begin_login()
            && ui
                .push_id("native-receive-trial-fresh-login", |ui| {
                    ui.button("重新扫码登录")
                })
                .inner
                .clicked()
            && self.host.begin()
        {
            // A fresh login retires old authorization before any history paint.
            ui.ctx().request_repaint();
            show_history(ui, None, false);
            return;
        }

        let receive = self.host.receive_snapshot();
        let (phase, displayed) = receive_trial_presentation(owner, receive.as_ref());
        // Render the decision first. If Stop is accepted, neither the count
        // nor any history/room detail has been emitted in this frame.
        match show(ui, phase, None, false) {
            Some(Action::Start) if self.host.begin_receive(owner) => {
                ui.ctx().request_repaint();
            }
            Some(Action::Stop) if self.host.stop_receive(owner) => {
                ui.ctx().request_repaint();
                show_history(ui, None, false);
                return;
            }
            _ => {}
        }
        if matches!(
            phase,
            Phase::Ready
                | Phase::Connecting
                | Phase::Connected
                | Phase::Reconnecting
                | Phase::Stopped {
                    same_authority: true
                }
        ) {
            ui.add(egui::Label::new(format!("本次核验直播间：{room}")).selectable(false));
        }
        if let Some(page) = displayed.and_then(|view| view.page.as_ref()) {
            ui.add(
                egui::Label::new(format!("本次已归档 {} 条弹幕。", page.messages))
                    .selectable(false),
            );
        }
        if !deep {
            if let Some(row) = displayed
                .and_then(|view| view.page.as_ref())
                .and_then(|page| {
                    page.latest_while_paging.as_ref().or_else(|| {
                        page.rows
                            .first()
                            .filter(|row| row.sequence == page.messages)
                    })
                })
            {
                ui.add(egui::Label::new(&row.user_name).selectable(false).wrap());
                ui.add(egui::Label::new(&row.text).selectable(false).wrap());
            }
            return;
        }
        if let Some(view) = displayed
            && let Some(page) = &view.page
            && matches!(
                phase,
                Phase::Connected | Phase::Reconnecting | Phase::LimitReached
            )
        {
            ui.horizontal(|ui| {
                if page.rows.last().is_some_and(|row| row.sequence > 1)
                    && ui.button("更早弹幕").clicked()
                {
                    self.host.page_receive(owner, view, true);
                }
                if page
                    .rows
                    .first()
                    .is_some_and(|row| row.sequence < page.messages)
                    && ui.button("返回最新").clicked()
                {
                    self.host.page_receive(owner, view, false);
                }
            });
        }
        show_history(ui, displayed, false);
    }
}

#[cfg(feature = "native-receive-trial")]
fn receive_trial_presentation<'a>(
    owner: &native_login_trial_host::AttemptId,
    snapshot: Option<&'a native_login_trial_host::ReceiveSnapshot>,
) -> (
    native_receive_trial_view::Phase,
    Option<&'a danmakuvoice::NativeReceiveView>,
) {
    use danmakuvoice::NativeReceivePhase as CorePhase;
    use native_login_trial_host::ReceivePhase as HostPhase;
    use native_receive_trial_view::Phase;

    let Some(snapshot) = snapshot.filter(|snapshot| snapshot.owner.as_ref() == Some(owner)) else {
        return (Phase::NotVerified, None);
    };
    // Outer host phases attest the checked lifecycle. Never infer a new
    // consent from a transport's phase or counts.
    match &snapshot.phase {
        HostPhase::Unavailable => (Phase::Unavailable, None),
        HostPhase::Ready => (Phase::Ready, None),
        HostPhase::Starting => (Phase::Connecting, None),
        HostPhase::Settling | HostPhase::Stopping => (Phase::Stopping, None),
        HostPhase::Stopped => (
            Phase::Stopped {
                same_authority: true,
            },
            None,
        ),
        HostPhase::NeedsVerification => (
            Phase::Stopped {
                same_authority: false,
            },
            None,
        ),
        HostPhase::Failed => (Phase::Failed, None),
        HostPhase::Active(view) => match view.phase {
            CorePhase::Connecting => (Phase::Connecting, None),
            CorePhase::Connected => (Phase::Connected, Some(view.as_ref())),
            CorePhase::Reconnecting => (Phase::Reconnecting, Some(view.as_ref())),
            _ => (Phase::Stopping, None),
        },
        HostPhase::Terminal(view) => match view.phase {
            CorePhase::LimitReached => (Phase::LimitReached, Some(view.as_ref())),
            CorePhase::SignInExpired => (Phase::SignInExpired, None),
            CorePhase::RoomUnavailable => (Phase::RoomUnavailable, None),
            CorePhase::Stopped => (
                Phase::Stopped {
                    same_authority: false,
                },
                None,
            ),
            _ => (Phase::Failed, None),
        },
    }
}

#[cfg(feature = "native-login-trial")]
impl eframe::App for TrialWindow {
    fn logic(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if ctx.input(|i| i.viewport().close_requested()) {
            self.view.retire();
            self.host.request_close();
        } else if ctx.input(|i| i.viewport().minimized.unwrap_or(false)) {
            self.view.suspend_texture();
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        if ui.ctx().input(|i| i.viewport().close_requested()) {
            self.view.retire();
            self.host.request_close();
            return;
        }
        if ui.ctx().input(|i| i.viewport().minimized.unwrap_or(false)) {
            self.view.suspend_texture();
            return;
        }
        let snapshot = self.host.snapshot();
        self.draw_login(ui, &snapshot);
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.view.retire();
        self.host.request_close();
    }
}

#[cfg(feature = "native-login-trial")]
fn run_native_login_trial() -> Result<(), Box<dyn std::error::Error>> {
    let (title, inner, minimum) = ("DanmakuVoice · 独立登录试用", [620., 640.], [420., 500.]);
    let cleanup = bridge::Cleanup::default();
    let actor_cleanup = cleanup.clone();
    let app_result = eframe::run_native(
        title,
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_inner_size(inner)
                .with_min_inner_size(minimum),
            renderer: eframe::Renderer::Glow,
            ..Default::default()
        },
        Box::new(move |cc| {
            fonts::install(&cc.egui_ctx, true)?;
            let ctx = cc.egui_ctx.clone();
            let wake = move || ctx.request_repaint();
            let host = native_login_trial_host::NativeLoginTrialHost::open(wake, actor_cleanup)?;
            Ok(Box::new(TrialWindow {
                host,
                view: Default::default(),
            }))
        }),
    );
    let cleanup_result = cleanup.finish(Duration::from_secs(5));
    app_result?;
    cleanup_result?;
    Ok(())
}

fn profile_title(account: bool, english: bool) -> &'static str {
    match (account, english) {
        (true, false) => "超绝可爱弹幕姬",
        (true, true) => "DanmakuVoice",
        (false, false) => "超绝可爱弹幕姬 · 离线测试",
        (false, true) => "DanmakuVoice · Offline test",
    }
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let start = Instant::now();
    let options = Options::parse()?;
    #[cfg(feature = "native-login-trial")]
    if options.native_login_trial {
        return run_native_login_trial();
    }
    let capture = options.capture.is_some();
    let verify_engine = options.smoke && options.engine;
    let result = std::sync::Arc::new(std::sync::OnceLock::new());
    let capture_result = result.clone();
    let cleanup = bridge::Cleanup::default();
    let thread_cleanup = cleanup.clone();
    #[cfg(feature = "qa-fixtures")]
    let retired_controller_receive: Option<RetiredControllerReceive> =
        options.qa_controller_login.then(Default::default);
    #[cfg(feature = "qa-fixtures")]
    let app_retired_controller_receive = retired_controller_receive.clone();
    #[cfg(feature = "qa-fixtures")]
    let retired_controller_transport: Option<RetiredControllerTransport> =
        options.qa_controller_receive.then(Default::default);
    #[cfg(feature = "qa-fixtures")]
    let app_retired_controller_transport = retired_controller_transport.clone();
    let cleanup_budget = if options.controller_qa() {
        Duration::from_secs(5)
    } else {
        Duration::from_secs(2)
    };
    // Leave space beside the lake history for the fixed-width QA transport panel.
    let min_width = if options.qa_controller_receive {
        900.
    } else {
        780.
    };
    let native = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_decorations(options.qa_controller_receive)
            .with_inner_size([1040., 740.])
            .with_min_inner_size([min_width, 580.])
            .with_icon(egui::IconData {
                rgba: include_bytes!("../../desktop/icons/tray.rgba").to_vec(),
                width: 32,
                height: 32,
            }),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    #[cfg(feature = "native-receive-trial")]
    let receive_mode = options.native_receive_trial;
    #[cfg(not(feature = "native-receive-trial"))]
    let receive_mode = false;
    let title = if receive_mode {
        "DanmakuVoice · 接收试用"
    } else if options.local_profile.is_some() {
        profile_title(options.account_profile, false)
    } else {
        "DanmakuVoice · 原生离线预览"
    };
    let app_result = eframe::run_native(
        title,
        native,
        Box::new(move |cc| {
            fonts::install(&cc.egui_ctx, true)?;
            #[cfg(windows)]
            let tray =
                (options.tray && options.capture.is_none() && !options.smoke && !options.fixture)
                    .then(|| tray::Tray::start(cc.egui_ctx.clone(), false))
                    .transpose()?;
            #[cfg(feature = "native-receive-trial")]
            let receive_trial = if options.native_receive_trial {
                let wake = cc.egui_ctx.clone();
                Some(TrialWindow {
                    host: native_login_trial_host::NativeLoginTrialHost::open_receive(
                        move || wake.request_repaint(),
                        thread_cleanup.clone(),
                    )?,
                    view: Default::default(),
                })
            } else {
                None
            };
            let guide = options.setup.then(onboarding::Guide::default);
            let drawer = guide.is_some()
                || options.settings
                || options.voice_editor_fixture
                || options.overlay_preview_fixture;
            #[cfg(feature = "qa-resident")]
            let measured = options
                .resident
                .as_ref()
                .map(|dir| resident::open(&cc.egui_ctx, thread_cleanup.clone(), dir))
                .transpose()?;
            let bridge = options.engine.then(|| {
                #[cfg(feature = "qa-resident")]
                if let Some(bridge) = measured {
                    return bridge;
                }
                if let Some(home) = options.local_profile.clone() {
                    let parent = match home {
                        ProfileHome::Installed => {
                            return bridge::Bridge::open_installed(
                                cc.egui_ctx.clone(),
                                thread_cleanup.clone(),
                            );
                        }
                        ProfileHome::UserLocal => None,
                        ProfileHome::Directory(p) => Some(p),
                        ProfileHome::Portable(p) => {
                            return bridge::Bridge::open_portable(
                                cc.egui_ctx.clone(),
                                thread_cleanup.clone(),
                                p,
                            );
                        }
                    };
                    if options.account_profile {
                        bridge::Bridge::open_account(
                            cc.egui_ctx.clone(),
                            thread_cleanup.clone(),
                            parent,
                        )
                    } else {
                        bridge::Bridge::open_saved(
                            cc.egui_ctx.clone(),
                            thread_cleanup.clone(),
                            parent,
                        )
                    }
                } else {
                    bridge::Bridge::open(
                        cc.egui_ctx.clone(),
                        thread_cleanup.clone(),
                        options.voice_editor_fixture,
                    )
                }
            });
            #[cfg(feature = "qa-fixtures")]
            let synthetic_feed = if options.synthetic_feed && !options.qa_core_flow {
                let wake = cc.egui_ctx.clone();
                Some(live_fixture::LiveFixture::open(move || {
                    wake.request_repaint()
                })?)
            } else {
                None
            };
            #[cfg(feature = "qa-fixtures")]
            let core_flow = options
                .qa_core_flow
                .then(core_flow_host::CoreFlowHost::default);
            #[cfg(feature = "qa-fixtures")]
            let controller_login = if options.controller_qa() {
                let wake = cc.egui_ctx.clone();
                let login = controller_login_host::ControllerLoginHost::open(
                    move || wake.request_repaint(),
                    thread_cleanup,
                )?;
                Some(
                    match (
                        app_retired_controller_receive,
                        app_retired_controller_transport,
                    ) {
                        (Some(retired), None) => ControllerQa::Login(Box::new(ControllerLoginQa {
                            login,
                            receive: Some(controller_receive::ControllerReceive::default()),
                            retired,
                        })),
                        (None, Some(retired)) => ControllerQa::Transport(ControllerLoginQa {
                            login,
                            receive: Some(
                                controller_transport_host::ControllerTransportHost::default(),
                            ),
                            retired,
                        }),
                        _ => return Err("controller QA mode has inconsistent ownership".into()),
                    },
                )
            } else {
                None
            };
            let controller_status = if options.local_profile.is_some() {
                "正在打开应用档案"
            } else if bridge.is_some() {
                "正在读取独立临时配置"
            } else {
                "未连接业务引擎（仅画面）"
            }
            .into();
            #[cfg(windows)]
            if let Some(visible) = bridge.as_ref().and_then(|b| b.root_visible.clone()) {
                visibility::attach(
                    cc,
                    visible,
                    tray.as_ref().map(tray::Tray::resume).unwrap_or_default(),
                );
            }
            let mut motion = motion::Preference::attach(cc);
            let reduced = motion.refresh(false, motion::read);
            Ok(Box::new(App {
                #[cfg(windows)]
                surface: visibility::LakeSurface::new(cc),
                click_target: Default::default(),
                header: Default::default(),
                caption: Default::default(),
                #[cfg(feature = "native-receive-trial")]
                receive_trial,
                leave: Default::default(),
                exit_authorized: false,
                options,
                start,
                depth_motion: Default::default(),
                last_day: None,
                transition: None,
                click_origin: None,
                lake_foreground: None,
                frame: 0,
                previous_focus: None,
                anim_until: None,
                #[cfg(windows)]
                tray,
                fallback: Default::default(),
                history: Default::default(),
                glass: Default::default(),
                lake_volume: Default::default(),
                voice_open: false,
                picker_motion: Default::default(),
                audience: Default::default(),
                editing_preset: None,
                audition_text: None,
                awaiting_reference: None,
                model_form: None,
                model_connection: None,
                dots_form: None,
                voice_review: None,
                reference: None,
                aliases: Default::default(),
                voice_editor: Default::default(),
                #[cfg(feature = "qa-fixtures")]
                overlay: None,
                #[cfg(feature = "qa-fixtures")]
                overlay_error: None,
                guide,
                backup_open: false,
                rule_toggles_open: false,
                backup_pane: Default::default(),
                about: Default::default(),
                obs_pane: Default::default(),
                readings: None,
                first_snapshot: false,
                reduced,
                motion,
                drawer,
                drawer_page: Default::default(),
                drawer_motion: Default::default(),
                drawer_exit: Default::default(),
                bridge,
                #[cfg(feature = "qa-fixtures")]
                synthetic_feed,
                #[cfg(feature = "qa-fixtures")]
                core_flow,
                #[cfg(feature = "qa-fixtures")]
                controller_login,
                controller_status,
                capture_requested: false,
                capture_result,
            }))
        }),
    );
    let cleanup_start = Instant::now();
    #[cfg(feature = "qa-fixtures")]
    let receive_cleanup_result =
        finish_retired_controller(retired_controller_receive, cleanup_start, cleanup_budget).and(
            finish_retired_controller(retired_controller_transport, cleanup_start, cleanup_budget),
        );
    let cleanup_result = cleanup.finish(cleanup_budget.saturating_sub(cleanup_start.elapsed()));
    app_result?;
    #[cfg(feature = "qa-fixtures")]
    receive_cleanup_result?;
    cleanup_result?;
    if capture || verify_engine {
        result.get().ok_or("capture cancelled")?.clone()?;
    }
    Ok(())
}

#[cfg(test)]
mod navigation_tests {
    use super::*;
    mod depth_keys;
    mod locale_tests;

    pub(super) fn scene_harness(deep: bool) -> App {
        App {
            #[cfg(windows)]
            surface: Default::default(),
            click_target: Default::default(),
            header: Default::default(),
            caption: Default::default(),
            #[cfg(feature = "native-receive-trial")]
            receive_trial: None,
            leave: LeaveQueue::default(),
            exit_authorized: false,
            options: Options {
                deep,
                ..Default::default()
            },
            start: Instant::now(),
            depth_motion: Default::default(),
            last_day: None,
            transition: None,
            click_origin: None,
            lake_foreground: None,
            frame: 1,
            previous_focus: None,
            anim_until: None,
            #[cfg(windows)]
            tray: None,
            fallback: Default::default(),
            history: Default::default(),
            glass: Default::default(),
            lake_volume: Default::default(),
            voice_open: false,
            picker_motion: Default::default(),
            audience: Default::default(),
            editing_preset: None,
            audition_text: None,
            awaiting_reference: None,
            model_form: None,
            model_connection: None,
            dots_form: None,
            voice_review: None,
            reference: None,
            aliases: Default::default(),
            voice_editor: Default::default(),
            #[cfg(feature = "qa-fixtures")]
            overlay: None,
            #[cfg(feature = "qa-fixtures")]
            overlay_error: None,
            guide: None,
            backup_open: false,
            rule_toggles_open: false,
            backup_pane: Default::default(),
            about: Default::default(),
            obs_pane: Default::default(),
            readings: None,
            first_snapshot: false,
            reduced: true,
            motion: motion::Preference::simulated(),
            drawer: false,
            drawer_page: Default::default(),
            drawer_motion: Default::default(),
            drawer_exit: Default::default(),
            bridge: None,
            #[cfg(feature = "qa-fixtures")]
            synthetic_feed: None,
            #[cfg(feature = "qa-fixtures")]
            core_flow: None,
            #[cfg(feature = "qa-fixtures")]
            controller_login: None,
            controller_status: String::new(),
            capture_requested: false,
            capture_result: Default::default(),
        }
    }

    pub(super) fn scene_frame(
        app: &mut App,
        ctx: &egui::Context,
        events: Vec<egui::Event>,
    ) -> (Vec<String>, egui::Pos2) {
        scene_frame_at(app, ctx, events, None)
    }

    // Locate the label within the same frame that renders the real settings window.
    fn scene_frame_at(
        app: &mut App,
        ctx: &egui::Context,
        events: Vec<egui::Event>,
        button: Option<&str>,
    ) -> (Vec<String>, egui::Pos2) {
        fn labels(shape: &egui::Shape, out: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(text) => out.push(text.galley.text().to_owned()),
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| labels(shape, out)),
                _ => {}
            }
        }
        let mut frame = eframe::Frame::_new_kittest();
        let mut orb = egui::Pos2::ZERO;
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1040., 740.))),
                events,
                ..Default::default()
            },
            |ui| {
                orb = danmaku_native_scene::Layout::new(ui.max_rect(), app.options.deep)
                    .orb
                    .center();
                eframe::App::ui(app, ui, &mut frame);
            },
        );
        let mut text = Vec::new();
        for item in &out.shapes {
            labels(&item.shape, &mut text);
        }
        let position = button.map_or(orb, |label| {
            out.shapes
                .iter()
                .find_map(|item| match &item.shape {
                    egui::Shape::Text(t) if t.galley.text() == label => {
                        Some(t.pos + t.galley.size() * 0.5)
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing control: {label}"))
        });
        out.textures_delta.clear();
        (text, position)
    }

    #[cfg(all(windows, feature = "qa-fixtures"))]
    pub(super) fn click_settings_control(app: &mut App, ctx: &egui::Context, label: &str) {
        let (_, pos) = scene_frame_at(app, ctx, vec![], Some(label));
        click_scene_at(app, ctx, pos);
    }

    #[cfg(all(windows, feature = "qa-fixtures"))]
    pub(super) fn click_scene_at(app: &mut App, ctx: &egui::Context, pos: egui::Pos2) {
        for pressed in [true, false] {
            scene_frame(
                app,
                ctx,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
    }

    #[cfg(all(windows, feature = "qa-fixtures"))]
    mod chat_tests;

    #[cfg(all(windows, feature = "qa-fixtures"))]
    mod dock_tests;

    #[cfg(all(windows, feature = "qa-fixtures"))]
    mod ordinary_lake;

    #[cfg(all(windows, feature = "qa-fixtures"))]
    mod onboarding_flow;

    #[cfg(all(any(windows, target_os = "linux"), feature = "qa-fixtures"))]
    mod ordinary_locale;

    #[cfg(all(windows, feature = "qa-fixtures"))]
    #[test]
    fn saved_room_connection_control_requires_finished_current_account() {
        use danmakuvoice_engine::{bilibili::BiliSession, storage::DataStore};
        let parent = tempfile::tempdir().unwrap();
        drop(danmakuvoice::OfflinePreview::open_saved(Some(parent.path())).unwrap());
        let path = parent.path().join("DanmakuVoice-native-internal");
        for (owner, finished, account, visible) in [
            (42, true, true, true),
            (22, true, true, false),
            (42, false, true, false),
            (42, true, false, false),
        ] {
            let mut store = DataStore::open(&path).unwrap();
            let session = BiliSession::from_secret_payload(
                br#"{"user_id":42,"sessdata":"reconnect-test-only","bili_jct":"local-only"}"#,
            )
            .unwrap();
            store.save_bili_session(&session).unwrap();
            let mut settings = store.load_live_settings().unwrap();
            settings.room_id = Some(77);
            store.save_live_settings(&settings).unwrap();
            let mut prefs = store.load_desktop_preferences().unwrap();
            prefs.onboarding_done = finished;
            prefs.native_welcome_dismissed = true;
            prefs.tts_enabled = false;
            prefs.broadcaster_uid = Some(owner);
            store.save_desktop_preferences(&prefs).unwrap();
            drop(store);
            let ctx = egui::Context::default();
            fonts::install(&ctx, true).unwrap();
            let mut app = scene_harness(false);
            app.drawer = true;
            app.options.local_profile = Some(ProfileHome::Directory(parent.path().into()));
            app.options.account_profile = account;
            let cleanup = bridge::Cleanup::default();
            let platform = test_platform::Platform::open(|path, _| match path {
                "/x/web-interface/nav" => serde_json::json!({"code":-400}),
                "/x/emote/user/panel/web" => serde_json::json!({"code":0,"data":{"packages":[]}}),
                other => panic!("unexpected request {other}"),
            });
            let port = platform.port;
            let home = parent.path().to_owned();
            app.bridge = Some(bridge::Bridge::open_worker(
                ctx.clone(),
                cleanup.clone(),
                false,
                danmakuvoice::preview_sounds::AuditionOutput::Memory(
                    danmakuvoice_engine::audio::AudioWriter::memory_fixture(24000, 32768),
                ),
                account,
                move || {
                    if account {
                        let preview =
                            danmakuvoice::OfflinePreview::open_account_profile(Some(&home))?;
                        preview.inject_chat_fixture(port)?;
                        Ok(preview)
                    } else {
                        danmakuvoice::OfflinePreview::open_saved(Some(&home))
                    }
                },
            ));
            let deadline = Instant::now() + Duration::from_secs(3);
            loop {
                let (labels, _) = scene_frame(&mut app, &ctx, vec![]);
                if app.first_snapshot && labels.iter().any(|s| s == "通用") {
                    click_settings_control(&mut app, &ctx, "直播间");
                    let (labels, _) = scene_frame(&mut app, &ctx, vec![]);
                    assert_eq!(
                        labels.iter().any(|s| s == "连接直播间 77"),
                        visible,
                        "{labels:?}"
                    );
                    break;
                }
                assert!(Instant::now() < deadline, "settings not ready: {labels:?}");
                std::thread::sleep(Duration::from_millis(5));
            }
            let b = app.bridge.as_ref().unwrap();
            assert!(b.room.is_none() && b.room_cancel.is_none());
            if account && visible {
                app.drawer = false;
                // The closing sheet releases its input layer on the following frame.
                scene_frame(&mut app, &ctx, vec![]);
                scene_frame(&mut app, &ctx, vec![]);
                assert!(
                    ctx.read_response(egui::Id::new(chat::SEND_ID)).is_some(),
                    "lake chat composer missing"
                );
                app.drawer = true;
                scene_frame(&mut app, &ctx, vec![]);
                click_settings_control(&mut app, &ctx, "直播间");
            }
            let labels = loop {
                let (labels, _) = scene_frame(&mut app, &ctx, vec![]);
                if !app.bridge.as_ref().unwrap().pending {
                    break labels;
                }
                assert!(Instant::now() < deadline, "settings controls still pending");
            };
            assert_eq!(labels.iter().any(|s| s == "退出这个账号"), account);
            assert_eq!(labels.iter().any(|s| s == "换一个账号"), account);
            if account {
                // Keep the ordinary room buttons, replacing only their transport.
                let (host, _inbox) = crate::native_login_trial_host::NativeLoginTrialHost::saved();
                app.bridge.as_mut().unwrap().login = Some(host);
                click_settings_control(&mut app, &ctx, "换一个账号");
                let labels = scene_frame(&mut app, &ctx, vec![]).0;
                assert!(app.guide.is_none() && labels.iter().any(|s| s == "直播间"));
                assert!(matches!(
                    app.bridge
                        .as_ref()
                        .unwrap()
                        .login
                        .as_ref()
                        .unwrap()
                        .snapshot()
                        .phase,
                    crate::native_login_trial_host::Phase::Opening
                ));
                click_settings_control(&mut app, &ctx, "取消本次登录");
                let labels = scene_frame(&mut app, &ctx, vec![]).0;
                assert!(labels.iter().any(|s| s == "查看首次引导"));
                assert!(matches!(
                    app.bridge
                        .as_ref()
                        .unwrap()
                        .login
                        .as_ref()
                        .unwrap()
                        .snapshot()
                        .phase,
                    crate::native_login_trial_host::Phase::Idle
                ));
            }
            if visible {
                // Simulate clicking a frame rendered before a settings revision change.
                // The controller must refuse this request before starting any transport.
                app.bridge.as_mut().unwrap().view.as_mut().unwrap().revision += 1;
                click_settings_control(&mut app, &ctx, "连接直播间 77");
                let bridge = app.bridge.as_mut().unwrap();
                assert!(bridge.room_cancel.is_some());
                let deadline = Instant::now() + Duration::from_secs(3);
                while bridge.pending {
                    bridge.receive();
                    assert!(Instant::now() < deadline);
                    std::thread::yield_now();
                }
                assert!(bridge.error.as_deref().unwrap().contains("重新确认"));
                assert!(!bridge.entered && bridge.room.is_none() && bridge.room_cancel.is_none());
            }
            if account {
                // A rejected reconnect schedules a fresh view. Drain it before opening the review.
                let until = Instant::now() + Duration::from_secs(3);
                loop {
                    scene_frame(&mut app, &ctx, vec![]);
                    if !app.bridge.as_ref().unwrap().pending {
                        break;
                    }
                    assert!(Instant::now() < until);
                }
                if visible {
                    click_settings_control(&mut app, &ctx, "换一个");
                    scene_frame(&mut app, &ctx, vec![]);
                    let enter = egui::Event::Key {
                        key: egui::Key::Enter,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    };
                    // Opening the editor now selects the stored number. Keep the same
                    // append operation and destination, moving to the end explicitly.
                    let id = ctx.memory(|m| m.focused()).expect("room input focus");
                    let selection = || {
                        egui::TextEdit::load_state(&ctx, id)
                            .unwrap()
                            .cursor
                            .char_range()
                            .unwrap()
                            .as_sorted_char_range()
                    };
                    assert_eq!(selection(), 0usize.into()..2usize.into());
                    let end = egui::Event::Key {
                        key: egui::Key::End,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    };
                    scene_frame(&mut app, &ctx, vec![end]);
                    assert_eq!(selection(), 2usize.into()..2usize.into());
                    scene_frame(&mut app, &ctx, vec![egui::Event::Text("8".into())]);
                    scene_frame(&mut app, &ctx, vec![enter]);
                    loop {
                        let labels = scene_frame(&mut app, &ctx, vec![]).0;
                        if labels.iter().any(|s| s == "请扫码核验本账号的直播间。") {
                            assert!(labels.iter().any(|s| s == "778"), "{labels:?}");
                            assert_eq!(
                                DataStore::open(&path)
                                    .unwrap()
                                    .load_live_settings()
                                    .unwrap()
                                    .room_id,
                                Some(778)
                            );
                            assert!(!labels.iter().any(|s| s.starts_with("连接直播间 ")));
                            break;
                        }
                        assert!(Instant::now() < until, "{labels:?}");
                    }
                }
                for label in ["退出这个账号", "取消", "退出这个账号", "确认退出账号"]
                {
                    click_settings_control(&mut app, &ctx, label);
                    if label == "退出这个账号" {
                        let (labels, _) = scene_frame(&mut app, &ctx, vec![]);
                        assert!(labels.iter().any(|s| s == "UID 42"));
                        assert!(labels.iter().any(|s| s == "将清除本机保存的账号凭据。"));
                        assert!(!app.bridge.as_ref().unwrap().pending);
                    }
                }
                let until = Instant::now() + Duration::from_secs(3);
                loop {
                    let (labels, _) = scene_frame(&mut app, &ctx, vec![]);
                    if app
                        .bridge
                        .as_ref()
                        .unwrap()
                        .view
                        .as_ref()
                        .unwrap()
                        .onboarding
                        .account_uid()
                        .is_none()
                    {
                        assert!(
                            !labels
                                .iter()
                                .any(|s| s == "连接直播间 77" || s == "退出这个账号")
                        );
                        break;
                    }
                    assert!(Instant::now() < until, "{labels:?}");
                }
            }
            drop(app);
            cleanup.finish(Duration::from_secs(3)).unwrap();
            assert!(platform.finish().is_empty());
            let store = DataStore::open(&path).unwrap();
            assert_eq!(store.load_bili_session().unwrap().is_none(), account);
        }
    }

    #[cfg(all(windows, feature = "qa-fixtures"))]
    #[tokio::test]
    async fn saved_room_reopens_at_its_current_onboarding_step() {
        use danmakuvoice::preview_presets::{DEMO_PRESET_ID, DefaultPresetEdit};
        use danmakuvoice_engine::{bilibili::BiliSession, storage::DataStore};
        let parent = tempfile::tempdir().unwrap();
        let profile = danmakuvoice::OfflinePreview::open_saved(Some(parent.path())).unwrap();
        let initial = profile.ensure_demo_preset().await.unwrap();
        profile
            .select_default_preset(DefaultPresetEdit {
                revision: initial["config_revision"].as_u64().unwrap(),
                id: DEMO_PRESET_ID.into(),
            })
            .await
            .unwrap();
        drop(profile);
        let path = parent.path().join("DanmakuVoice-native-internal");
        let mut store = DataStore::open(&path).unwrap();
        let session = BiliSession::from_secret_payload(
            br#"{"user_id":11,"sessdata":"setup-test-only","bili_jct":"local-only"}"#,
        )
        .unwrap();
        store.save_bili_session(&session).unwrap();
        let mut settings = store.load_live_settings().unwrap();
        settings.room_id = Some(77);
        store.save_live_settings(&settings).unwrap();
        drop(store);
        for (owner, speech, replay, heading) in [
            (22, true, false, "连接直播间"),
            (11, false, false, "选择声音"),
            (11, true, false, "准备好了"),
            (11, true, true, "超绝可爱弹幕姬"),
        ] {
            let mut store = DataStore::open(&path).unwrap();
            let mut prefs = store.load_desktop_preferences().unwrap();
            prefs.broadcaster_uid = Some(owner);
            prefs.tts_enabled = speech;
            store.save_desktop_preferences(&prefs).unwrap();
            drop(store);

            let ctx = egui::Context::default();
            fonts::install(&ctx, true).unwrap();
            let mut app = scene_harness(false);
            app.options.local_profile = Some(ProfileHome::Directory(parent.path().into()));
            app.options.setup = replay;
            app.drawer = replay;
            app.guide = replay.then(onboarding::Guide::default);
            let cleanup = bridge::Cleanup::default();
            app.bridge = Some(bridge::Bridge::open_saved(
                ctx.clone(),
                cleanup.clone(),
                Some(parent.path().into()),
            ));
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                let (labels, _) = scene_frame(&mut app, &ctx, vec![]);
                let has = |needle: &str| labels.iter().any(|label| label == needle);
                if app.first_snapshot && has(heading) && has("进入湖面，下次直接打开") {
                    if heading == "准备好了" {
                        assert!(has("离线测试音色"));
                        assert!(has("77"));
                    }
                    if replay {
                        assert!(has("开始"));
                    }
                    if owner != 11 {
                        assert!(!has("继续"));
                    }
                    break;
                }
                assert!(
                    Instant::now() < deadline,
                    "expected {heading}, saw {labels:?}"
                );
                std::thread::sleep(Duration::from_millis(5));
            }
            drop(app);
            cleanup.finish(Duration::from_secs(2)).unwrap();
            assert!(
                !DataStore::open(&path)
                    .unwrap()
                    .load_desktop_preferences()
                    .unwrap()
                    .onboarding_done
            );
        }
    }

    #[test]
    fn interactive_day_and_night_keep_readable_content_under_system_reduction() {
        let ctx = egui::Context::default();
        fonts::install(&ctx, true).unwrap();
        let mut app = scene_harness(false);
        app.motion = Default::default();
        app.reduced = app.motion.refresh(true, || Some(0));
        assert!(app.reduced);
        app.anim_until = Some(Instant::now() + Duration::from_secs(2));
        for (day, title) in [(false, "evening"), (true, "afternoon")] {
            app.header.read = || "2026-12-10T03:04:00".parse().unwrap();
            app.options.day = day;
            let (labels, _) = scene_frame(&mut app, &ctx, vec![]);
            assert!(labels.contains(&format!("Thursday {title}")));
            assert!(labels.contains(&"DEC 10 · 03:04".to_owned()));
            assert!(labels.iter().any(|label| label.contains(title)));
            assert!(
                labels
                    .iter()
                    .any(|label| label.contains("waiting for the first word"))
            );
            assert!(app.transition.is_none());
            assert!(pacing::next_frame(true, false, app.reduced, true).is_none());
        }
    }

    #[test]
    fn a_frozen_scene_capture_does_not_imply_reduced_motion() {
        for reduced in [false, true] {
            let ctx = egui::Context::default();
            let mut app = scene_harness(false);
            app.reduced = reduced;
            app.options.scene_only = true;
            app.options.capture = Some("unused-no-screenshot-event.png".into());
            // No OS window, engine, account, path access or screenshot event.
            let mut frame = eframe::Frame::_new_kittest();
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1040., 740.))),
                    ..Default::default()
                },
                |ui| eframe::App::ui(&mut app, ui, &mut frame),
            );
            out.textures_delta.clear();
            let water_patch = Rect::from_min_max(egui::pos2(450., 550.), egui::pos2(490., 572.));
            let meshes = out
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Mesh(mesh) => Some(mesh),
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert_eq!(meshes.len(), 1);
            let lit_ring = meshes[0]
                .vertices
                .iter()
                .any(|v| v.color.a() > 0 && water_patch.contains(v.pos));
            assert_eq!(
                lit_ring, !reduced,
                "capture should only freeze the presentation clock"
            );
        }
    }

    #[test]
    fn wheel_switches_the_lake_and_content_on_the_same_following_frame() {
        for (starts_deep, delta) in [(false, -6.0), (true, 6.0)] {
            let ctx = egui::Context::default();
            fonts::install(&ctx, true).unwrap();
            let mut app = scene_harness(starts_deep);
            let (queued, _) = scene_frame(
                &mut app,
                &ctx,
                vec![
                    egui::Event::PointerMoved(egui::pos2(24.0, 570.0)),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Line,
                        delta: vec2(0.0, delta),
                        phase: egui::TouchPhase::Move,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
            assert!(!app.options.deep);
            assert_eq!(queued.iter().any(|text| text == "湖底"), starts_deep);
            assert_ne!(
                queued.iter().any(|text| text.contains("evening")),
                starts_deep
            );
            let (applied, _) = scene_frame(&mut app, &ctx, vec![]);
            assert!(!applied.iter().any(|text| text == "湖底"));
            assert!(applied.iter().any(|text| text.contains("evening")));
        }
    }

    #[test]
    fn visible_lake_animates_without_focus_but_sleeps_when_covered_or_minimized() {
        let ctx = egui::Context::default();
        fonts::install(&ctx, true).unwrap();
        let mut app = scene_harness(false);
        app.reduced = false;
        let mut frame = eframe::Frame::_new_kittest();
        for (focused, minimized, occluded, reduced, moving) in [
            (true, false, false, false, true),
            (false, false, false, false, true),
            (false, false, true, false, false),
            (false, false, false, false, true),
            (true, true, false, false, false),
            (true, false, false, false, true),
            (true, false, false, true, false),
            (false, false, false, true, false),
        ] {
            app.reduced = reduced;
            // Drain repaint requests from the preceding state before sampling the timer.
            let mut delay = Duration::ZERO;
            for _ in 0..4 {
                let mut input = egui::RawInput {
                    focused,
                    ..Default::default()
                };
                let viewport = input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap();
                viewport.minimized = Some(minimized);
                viewport.occluded = Some(occluded);
                let mut out = ctx.run_ui(input, |ui| eframe::App::ui(&mut app, ui, &mut frame));
                out.textures_delta.clear();
                delay = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
            }
            assert_eq!(
                delay <= Duration::from_millis(33),
                moving,
                "focused={focused} minimized={minimized} occluded={occluded} reduced={reduced} delay={delay:?}"
            );
        }
    }

    #[test]
    fn lake_orb_exposes_named_accessible_button() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        fonts::install(&ctx, true).unwrap();
        let mut app = scene_harness(false);
        let mut frame = eframe::Frame::_new_kittest();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            eframe::App::ui(&mut app, ui, &mut frame);
        });
        out.textures_delta.clear();
        let tree = out.platform_output.accesskit_update.unwrap();
        assert!(tree.nodes.iter().any(|(_, node)| {
            node.role() == egui::accesskit::Role::Button && node.label() == Some("切换到日间")
        }));
    }

    #[test]
    fn orb_click_keeps_the_daypart_title_on_the_presented_palette_until_repaint() {
        let ctx = egui::Context::default();
        fonts::install(&ctx, true).unwrap();
        let mut app = scene_harness(false);
        let (_, orb) = scene_frame(&mut app, &ctx, vec![]);
        let hit = orb + vec2(4., 3.);
        let click = |pressed| {
            vec![
                egui::Event::PointerMoved(hit),
                egui::Event::PointerButton {
                    pos: hit,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]
        };
        scene_frame(&mut app, &ctx, click(true));
        let previous_title = app.header.title.clone();
        let (released, _) = scene_frame(&mut app, &ctx, click(false));
        assert!(app.options.day, "orb did not change next frame");
        assert_eq!(app.click_origin, Some(orb));
        assert!(released.contains(&previous_title));
        let (applied, _) = scene_frame(&mut app, &ctx, vec![]);
        assert!(applied.iter().any(|text| text.contains("afternoon")));
        assert!(!applied.contains(&previous_title));
    }

    #[test]
    fn application_exit_dominates_nav_and_keeps_original_deadline() {
        let now = Instant::now();
        let mut q = LeaveQueue::default();
        q.request(Nav::Back, now);
        q.sent = true;
        q.request(Nav::Exit, now);
        q.request(Nav::CloseDrawer, now + Duration::from_secs(1));
        q.request(Nav::Exit, now + Duration::from_secs(1));
        assert_eq!(q.dest, Some(Nav::Exit));
        assert!(q.sent);
        assert!(!q.timed_out(now + Duration::from_millis(1999)));
        assert!(q.timed_out(now + Duration::from_secs(2)));
    }
}

fn history_count(n: u64, english: bool) -> String {
    format!("{n} {}", history::count_label(n, english, false))
}
#[cfg(test)]
mod history_count_tests {
    use super::history_count;
    #[test]
    fn surface_uses_the_current_count_in_either_language() {
        assert_eq!(history_count(0, false), "0 句沉在湖里");
        assert_eq!(history_count(1, true), "1 message rests in the lake");
        assert_eq!(history_count(113, true), "113 messages rest in the lake");
        #[cfg(feature = "qa-fixtures")]
        assert_eq!(
            history_count(super::fixture::count(), false),
            "4 句沉在湖里"
        );
    }
}

#[cfg(test)]
mod fixture_arguments {
    use super::Options;
    #[cfg(feature = "native-receive-trial")]
    use super::{NATIVE_RECEIVE_TRIAL_ISOLATION_ERROR, receive_trial_presentation};
    fn parse(args: &[&str]) -> Result<Options, String> {
        Options::parse_args(args.iter().map(std::ffi::OsString::from))
    }
    #[cfg(feature = "qa-fixtures")]
    #[test]
    fn controller_receive_is_an_explicit_separate_offline_qa_entry() {
        let receive = parse(&["--qa-controller-receive", "--day"]).unwrap();
        assert!(receive.controller_qa() && receive.qa_controller_receive && receive.day);
        assert!(!receive.qa_controller_login && !receive.qa_core_flow && !receive.synthetic_feed);
        assert!(!receive.engine && !receive.native_login_trial && !receive.settings);
        for flag in [
            "--qa-controller-login",
            "--qa-core-flow",
            "--synthetic-feed",
            "--offline-engine",
            "--native-login-trial",
            "--tray",
            "--smoke",
            "--fixture",
            "--settings",
            "--scene-only",
            "--deep",
            "--voice-editor-fixture",
            "--overlay-preview-fixture",
        ] {
            assert!(parse(&["--qa-controller-receive", flag]).is_err());
            assert!(parse(&[flag, "--qa-controller-receive"]).is_err());
        }
        for (flag, value) in [
            ("--capture", "unused.png"),
            ("--scene-time-ms", "1000"),
            ("--fixture-seconds", "1"),
        ] {
            assert!(parse(&["--qa-controller-receive", flag, value]).is_err());
            assert!(parse(&[flag, value, "--qa-controller-receive"]).is_err());
        }
    }

    #[test]
    fn local_profile_is_an_explicit_offline_launch_with_optional_setup_replay() {
        for args in [&["--local-profile"][..], &["--local-profile", "--setup"]] {
            let options = parse(args).expect("saved internal profile mode");
            assert!(options.engine && options.tray);
            assert!(
                !options.controller_qa() && !options.synthetic_feed && !options.native_login_trial
            );
            assert_eq!(options.setup, args.len() == 2);
        }
        for flag in [
            "--native-receive-trial",
            "--native-login-trial",
            "--smoke",
            "--qa-controller-login",
            "--offline-engine",
        ] {
            assert!(parse(&["--local-profile", flag]).is_err());
            assert!(parse(&[flag, "--local-profile"]).is_err());
        }
    }

    #[test]
    fn account_profile_is_an_explicit_saved_entry() {
        let selected = parse(&["--account-profile", "--setup"]).unwrap();
        assert!(selected.engine && selected.account_profile && selected.setup && selected.tray);
        assert!(matches!(
            selected.local_profile,
            Some(crate::ProfileHome::UserLocal)
        ));
        let path = std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .to_owned();
        let explicit = Options::parse_args(
            [
                std::ffi::OsString::from("--account-profile"),
                path.clone().into_os_string(),
            ]
            .into_iter(),
        )
        .unwrap();
        assert!(
            matches!(explicit.local_profile,Some(crate::ProfileHome::Directory(dir)) if dir==path)
        );
        let portable = parse(&[]).unwrap();
        assert!(portable.account_profile && portable.engine && portable.tray);
        assert!(matches!(
            portable.local_profile,
            Some(crate::ProfileHome::Portable(path))
                if path == std::env::current_exe().unwrap().parent().unwrap()
        ));
        assert!(!parse(&["--local-profile"]).unwrap().account_profile);
        assert!(parse(&["--account-profile", "--capture", "scan.png"]).is_err());
    }

    #[test]
    fn packaged_launch_always_uses_the_app_profile_without_preview_switches() {
        let installed = crate::Options::launch(true, std::iter::empty()).unwrap();
        assert!(installed.tray && installed.engine && installed.account_profile);
        assert!(matches!(
            installed.local_profile,
            Some(crate::ProfileHome::Installed)
        ));
        for switch in [
            "--account-profile",
            "--local-profile",
            "--offline-engine",
            "--capture",
            "--fixture",
        ] {
            assert!(crate::Options::launch(true, std::iter::once(switch.into())).is_err());
        }
        let ordinary = crate::Options::launch(false, std::iter::empty()).unwrap();
        assert!(matches!(
            ordinary.local_profile,
            Some(crate::ProfileHome::Portable(_))
        ));
    }

    #[test]
    fn double_click_resumes_welcome_from_the_profile_without_a_trial_or_fixture() {
        for args in [
            &[][..],
            &["--setup"][..],
            &["--setup", "--offline-engine"][..],
        ] {
            let options = parse(args).unwrap();
            assert!(options.engine);
            assert_eq!(options.setup, !args.is_empty());
            assert_eq!(options.local_profile.is_some(), args.is_empty());
            assert!(
                !options.fixture
                    && !options.synthetic_feed
                    && options.tray == args.is_empty()
                    && !options.controller_qa()
            );
            assert!(!options.native_login_trial);
            #[cfg(feature = "native-receive-trial")]
            assert!(!options.native_receive_trial);
        }
        for flags in [
            &["--smoke"][..],
            &["--day"][..],
            &["--capture", "unused.png"][..],
        ] {
            let scene = parse(flags).unwrap();
            assert!(!scene.engine && !scene.setup);
        }
        let offline = parse(&["--offline-engine"]).unwrap();
        assert!(offline.engine && !offline.setup);
    }

    #[test]
    fn native_receive_trial_requires_its_own_single_exact_opt_in() {
        const TRIAL: &str = "--native-receive-trial";
        assert!(parse(&[]).is_ok());
        assert!(parse(&["--offline-engine"]).is_ok());
        assert!(parse(&["--native-receive-trial=true"]).is_err());
        assert!(parse(&["--NATIVE-RECEIVE-TRIAL"]).is_err());

        #[cfg(not(feature = "native-receive-trial"))]
        assert!(parse(&[TRIAL]).is_err());

        #[cfg(feature = "native-receive-trial")]
        {
            assert!(!parse(&[]).unwrap().native_receive_trial);
            assert!(
                !parse(&["--native-login-trial"])
                    .unwrap()
                    .native_receive_trial
            );
            let trial = parse(&[TRIAL]).unwrap();
            assert!(trial.native_receive_trial);
            assert!(!trial.native_login_trial && !trial.controller_qa() && !trial.engine);
            assert!(trial.capture.is_none() && !trial.tray && !trial.settings);
            assert_eq!(
                parse(&[TRIAL, "--native-login-trial"]).err().as_deref(),
                Some(NATIVE_RECEIVE_TRIAL_ISOLATION_ERROR)
            );
            for other in [
                TRIAL,
                "",
                "unused-profile",
                "--native-login-trial",
                "--offline-engine",
                "--qa-core-flow",
                "--qa-controller-login",
                "--qa-controller-receive",
                "--synthetic-feed",
                "--fixture",
                "--voice-editor-fixture",
                "--overlay-preview-fixture",
                "--day",
                "--night",
                "--deep",
                "--tray",
                "--settings",
                "--scene-only",
                "--smoke",
                "--clipboard",
            ] {
                assert!(
                    parse(&[TRIAL, other]).is_err(),
                    "accepted trailing {other:?}"
                );
                assert!(
                    parse(&[other, TRIAL]).is_err(),
                    "accepted leading {other:?}"
                );
            }
            for (flag, value) in [
                ("--capture", "unused.png"),
                ("--scene-time-ms", "1000"),
                ("--fixture-seconds", "1"),
                ("--room", "123"),
                ("--profile", "unused-profile"),
                ("--endpoint", "unused-provider"),
            ] {
                assert!(
                    parse(&[TRIAL, flag, value]).is_err(),
                    "accepted trailing {flag}"
                );
                assert!(
                    parse(&[flag, value, TRIAL]).is_err(),
                    "accepted leading {flag}"
                );
            }
            assert!(parse(&["--capture", TRIAL]).is_err());
        }
    }

    #[cfg(feature = "native-receive-trial")]
    #[test]
    fn native_receive_presentation_never_reuses_a_stale_scope_or_terminal_consent() {
        use crate::native_login_trial_host::{AttemptId, ReceivePhase, ReceiveSnapshot};
        use crate::native_receive_trial_view::Phase;
        use danmakuvoice::{NativeReceivePage, NativeReceivePhase, NativeReceiveView};
        use std::sync::Arc;

        let owner = AttemptId::new();
        let newer = AttemptId::new();
        let scoped = |phase| ReceiveSnapshot {
            owner: Some(owner.clone()),
            phase,
        };
        let with_page = |phase| {
            Arc::new(NativeReceiveView {
                phase,
                page: Some(NativeReceivePage {
                    latest_while_paging: None,
                    messages: 4,
                    rows: vec![],
                }),
            })
        };

        let active = scoped(ReceivePhase::Active(with_page(
            NativeReceivePhase::Connected,
        )));
        let (phase, page) = receive_trial_presentation(&owner, Some(&active));
        assert_eq!(phase, Phase::Connected);
        assert_eq!(
            page.and_then(|view| view.page.as_ref())
                .map(|page| page.messages),
            Some(4)
        );
        let (phase, page) = receive_trial_presentation(&newer, Some(&active));
        assert_eq!(phase, Phase::NotVerified);
        assert!(page.is_none());

        let capped = scoped(ReceivePhase::Terminal(with_page(
            NativeReceivePhase::LimitReached,
        )));
        let (phase, page) = receive_trial_presentation(&owner, Some(&capped));
        assert_eq!(phase, Phase::LimitReached);
        assert!(page.is_some());
        let old_terminal = scoped(ReceivePhase::Terminal(with_page(
            NativeReceivePhase::RoomUnavailable,
        )));
        let (phase, page) = receive_trial_presentation(&owner, Some(&old_terminal));
        assert_eq!(phase, Phase::RoomUnavailable);
        assert!(page.is_none());

        for (host, visible) in [
            (ReceivePhase::Starting, Phase::Connecting),
            (ReceivePhase::Stopping, Phase::Stopping),
            (
                ReceivePhase::Terminal(with_page(NativeReceivePhase::Ready)),
                Phase::Failed,
            ),
            (
                ReceivePhase::NeedsVerification,
                Phase::Stopped {
                    same_authority: false,
                },
            ),
            (
                ReceivePhase::Stopped,
                Phase::Stopped {
                    same_authority: true,
                },
            ),
        ] {
            let snapshot = scoped(host);
            let (phase, page) = receive_trial_presentation(&owner, Some(&snapshot));
            assert_eq!(phase, visible);
            assert!(page.is_none());
        }
    }

    #[test]
    fn native_login_trial_requires_the_single_exact_opt_in() {
        const TRIAL: &str = "--native-login-trial";
        assert!(!parse(&[]).unwrap().native_login_trial);
        assert!(!parse(&["--offline-engine"]).unwrap().native_login_trial);
        assert!(parse(&["--native-login-trial=true"]).is_err());
        assert!(parse(&["--NATIVE-LOGIN-TRIAL"]).is_err());

        #[cfg(not(feature = "native-login-trial"))]
        assert!(parse(&[TRIAL]).is_err());

        #[cfg(feature = "native-login-trial")]
        {
            let trial = parse(&[TRIAL]).unwrap();
            assert!(trial.native_login_trial);
            assert_eq!(
                parse(&[TRIAL, "--day"]).err().as_deref(),
                Some(super::NATIVE_LOGIN_TRIAL_ISOLATION_ERROR)
            );
            assert!(!trial.controller_qa() && !trial.engine && trial.capture.is_none());
            for other in [
                TRIAL,
                "",
                "unused-profile",
                "--day",
                "--night",
                "--deep",
                "--scene-only",
                "--settings",
                "--clipboard",
                "--copy-qr",
                "--tray",
                "--smoke",
                "--offline-engine",
                "--fixture",
                "--synthetic-feed",
                "--qa-core-flow",
                "--qa-controller-login",
                "--qa-controller-receive",
                "--voice-editor-fixture",
                "--overlay-preview-fixture",
            ] {
                assert!(
                    parse(&[TRIAL, other]).is_err(),
                    "accepted trailing {other:?}"
                );
                assert!(
                    parse(&[other, TRIAL]).is_err(),
                    "accepted leading {other:?}"
                );
            }
            for (flag, value) in [
                ("--capture", "unused.png"),
                ("--scene-time-ms", "1000"),
                ("--fixture-seconds", "1"),
                ("--profile", "unused-profile"),
                ("--endpoint", "unused-provider"),
            ] {
                assert!(
                    parse(&[TRIAL, flag, value]).is_err(),
                    "accepted {flag} after trial"
                );
                assert!(
                    parse(&[flag, value, TRIAL]).is_err(),
                    "accepted {flag} before trial"
                );
            }
            assert!(parse(&["--capture", TRIAL]).is_err());
        }
    }

    #[test]
    fn diagnostic_flags_are_gated_and_cannot_mutate_non_fixture_runs() {
        let normal = parse(&["--offline-engine"]).unwrap();
        assert!(!normal.voice_editor_fixture);
        assert!(!normal.overlay_preview_fixture);
        assert!(parse(&["--overlay-preview-fixture"]).is_err());
        assert!(normal.scene_time_ms.is_none());
        assert!(!normal.synthetic_feed);
        assert!(!normal.qa_core_flow);
        assert!(!normal.qa_controller_login);
        assert!(!normal.qa_controller_receive);
        assert!(!normal.native_login_trial);
        for opt in ["--qa-controller-login", "--night", "--smoke"] {
            assert!(parse(&["--capture", opt]).is_err());
        }
        assert!(parse(&["--capture", "snapshot.png"]).is_ok());
        #[cfg(not(feature = "qa-fixtures"))]
        assert!(parse(&["--qa-controller-login"]).is_err());
        #[cfg(not(feature = "qa-fixtures"))]
        assert!(parse(&["--qa-controller-receive"]).is_err());
        #[cfg(not(feature = "qa-fixtures"))]
        assert!(parse(&["--qa-core-flow"]).is_err());
        #[cfg(not(feature = "qa-fixtures"))]
        assert!(parse(&["--synthetic-feed"]).is_err());

        assert!(parse(&["--voice-editor-fixture"]).is_err());
        assert!(parse(&["--scene-time-ms", "12"]).is_err());
        #[cfg(feature = "qa-fixtures")]
        {
            assert!(
                parse(&["--offline-engine", "--voice-editor-fixture"])
                    .unwrap()
                    .voice_editor_fixture
            );
            assert!(
                parse(&[
                    "--offline-engine",
                    "--voice-editor-fixture",
                    "--scene-only",
                    "--capture",
                    "unused.png"
                ])
                .is_err()
            );
            assert!(
                parse(&["--offline-engine", "--overlay-preview-fixture"])
                    .unwrap()
                    .overlay_preview_fixture
            );
            for other in ["--voice-editor-fixture", "--tray", "--smoke", "--fixture"] {
                assert!(parse(&["--offline-engine", "--overlay-preview-fixture", other]).is_err());
            }
            assert!(
                parse(&[
                    "--offline-engine",
                    "--overlay-preview-fixture",
                    "--capture",
                    "unused.png"
                ])
                .is_err()
            );
            assert!(
                parse(&["--synthetic-feed", "--deep"])
                    .unwrap()
                    .synthetic_feed
            );
            for other in [
                "--offline-engine",
                "--fixture",
                "--smoke",
                "--tray",
                "--settings",
                "--scene-only",
            ] {
                assert!(parse(&["--synthetic-feed", other]).is_err());
            }
            assert!(parse(&["--synthetic-feed", "--capture", "unused.png"]).is_err());
            assert!(
                parse(&["--qa-controller-login"])
                    .unwrap()
                    .qa_controller_login
            );
            for flag in [
                "--qa-core-flow",
                "--synthetic-feed",
                "--offline-engine",
                "--tray",
                "--smoke",
                "--fixture",
                "--settings",
                "--scene-only",
                "--deep",
                "--voice-editor-fixture",
                "--overlay-preview-fixture",
            ] {
                assert!(parse(&["--qa-controller-login", flag]).is_err());
                assert!(parse(&[flag, "--qa-controller-login"]).is_err());
            }
            assert!(parse(&["--qa-controller-login", "--capture", "unused.png"]).is_err());
            assert!(parse(&["--qa-controller-login", "--fixture-seconds", "1"]).is_err());
            let qa = parse(&["--qa-core-flow"]).unwrap();
            assert!(qa.qa_core_flow && qa.synthetic_feed && !qa.engine);
            for other in [
                "--offline-engine",
                "--synthetic-feed",
                "--fixture",
                "--settings",
                "--voice-editor-fixture",
                "--overlay-preview-fixture",
                "--smoke",
                "--tray",
                "--scene-only",
            ] {
                assert!(parse(&["--qa-core-flow", other]).is_err());
            }
            assert!(parse(&["--qa-core-flow", "--capture", "unused.png"]).is_err());
            let mut sample = vec![
                "--scene-only",
                "--capture",
                "unused.png",
                "--scene-time-ms",
                "4150",
            ];
            assert_eq!(parse(&sample).unwrap().scene_time_ms, Some(4150));
            sample.push("--offline-engine");
            assert!(parse(&sample).is_err());
        }
        #[cfg(not(feature = "qa-fixtures"))]
        {
            assert!(parse(&["--offline-engine", "--voice-editor-fixture"]).is_err());
            assert!(parse(&["--offline-engine", "--overlay-preview-fixture"]).is_err());
            assert!(
                parse(&[
                    "--scene-only",
                    "--capture",
                    "unused.png",
                    "--scene-time-ms",
                    "4150"
                ])
                .is_err()
            );
        }
    }
}
