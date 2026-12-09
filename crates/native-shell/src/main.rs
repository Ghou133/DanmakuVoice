//! The default native candidate stays offline and does not open the old
//! profile. Separate opt-in trials use fresh profiles, without chat sending,
//! speech or OBS.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod about;
mod audience;
mod backup;
mod bridge;
mod broadcast_console;
mod chat;
mod chrome;
mod clear_review;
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
mod exit;
mod fish_form;
#[cfg(feature = "qa-fixtures")]
mod fixture;
mod fonts;
mod history;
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
#[cfg(feature = "qa-fixtures")]
mod overlay_preview;
mod overlay_settings;
mod pacing;
mod readings;
mod reference_edit;
mod rule_toggles;
mod settings;
mod sound_file;
mod sovits_catalog;
mod sovits_form;
#[cfg(all(test, feature = "qa-fixtures"))]
mod test_platform;
#[cfg(windows)]
mod tray;
mod viewer_alias;
mod viewer_moderation;
mod voice_edit;
mod voices;

mod emote_assets;
use danmaku_native_scene::{Scene, paint};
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
    UserLocal,
    Directory(PathBuf),
}

#[derive(Default)]
struct Options {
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
        Self::parse_args(std::env::args_os().skip(1))
    }

    fn parse_args(args: impl Iterator<Item = std::ffi::OsString>) -> Result<Self, String> {
        let mut args = args.peekable();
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
        let first_run = args.peek().is_none();
        let mut res = Self {
            tray: first_run,
            setup: first_run,
            engine: first_run,
            ..Self::default()
        };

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
}
impl LeaveQueue {
    fn request(&mut self, n: Nav, now: Instant) {
        if self.dest == Some(Nav::Exit) {
            return;
        }
        self.dest = Some(n);
        if n == Nav::Exit {
            self.exit_since = Some(now);
        }
    }
    fn timed_out(&self, now: Instant) -> bool {
        self.exit_since
            .is_some_and(|s| now.saturating_duration_since(s) >= Duration::from_secs(2))
    }
}
struct App {
    header: lake_header::Clock,
    #[cfg(feature = "native-receive-trial")]
    receive_trial: Option<TrialWindow>,
    leave: LeaveQueue,
    exit_authorized: bool,
    options: Options,
    start: Instant,
    last_day: Option<bool>,
    transition: Option<(Instant, egui::Pos2)>,
    click_origin: Option<egui::Pos2>,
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
    audience: audience::Pane,
    editing_preset: Option<String>,
    awaiting_reference: Option<String>,
    model_form: Option<sovits_form::Form>,
    model_connection: Option<String>,
    dots_form: Option<dots_form::Form>,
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
    draft: String,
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
    fn navigate(&mut self, ctx: &egui::Context) {
        let Some(dest) = self.leave.dest else {
            return;
        };
        if let Some(cancel) = self.bridge.as_ref().and_then(|b| b.room_cancel.as_ref()) {
            cancel.cancel();
        }
        if dest == Nav::Exit {
            self.drive_exit(ctx);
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
            b.close_console();
        }
        self.guide = None;
        self.options.setup = false;
        match dest {
            Nav::Back => self.drawer = true,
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
impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let active =
            ctx.input(|input| input.focused && !input.viewport().minimized.unwrap_or(false));
        self.reduced = self.motion.refresh(active, motion::read);
        if self.reduced {
            self.transition = None;
            self.click_origin = None;
        }
        if let Some(guide) = &mut self.guide
            && ctx.input(|i| i.viewport().minimized.unwrap_or(false))
        {
            guide.suspend_account();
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
    }
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.exit_authorized {
            return;
        }
        if self.leave.dest == Some(Nav::Exit) {
            self.exit_controls(ui);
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
                        self.model_connection = None;
                        self.editing_preset = Some(id);
                        self.voice_editor = Default::default();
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
        if self.leave.dest.is_some() {
            self.navigate(&ctx);
        }
        let ready = self.bridge.as_ref().is_none_or(|b| !b.pending);
        let asset_room = self
            .bridge
            .as_ref()
            .and_then(|b| b.room.as_ref())
            .filter(|room| {
                room.running && self.options.account_profile && !self.options.controller_qa()
            });
        self.history.assets.motion_allowed =
            !self.reduced && ctx.input(|i| i.focused && !i.viewport().minimized.unwrap_or(false));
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
            speaking: self.options.fixture,
            night: !self.options.day,
            deep: self.options.deep,
            elapsed_secs: sec,
            // Captures freeze the timeline above; they do not change CSS accessibility semantics.
            reduced_motion: self.reduced,
            ..Default::default()
        };
        if self.last_day.is_some_and(|day| day != self.options.day) && !self.reduced {
            self.transition = Some((
                now,
                self.click_origin.take().unwrap_or(
                    danmaku_native_scene::Layout::new(r, scene.deep)
                        .orb
                        .center(),
                ),
            ));
            self.anim_until = Some(now + Duration::from_millis(950));
            ctx.request_repaint();
        }
        self.last_day = Some(self.options.day);
        let l = if let Some((at, origin)) = self.transition
            && active
            && !self.reduced
            && at.elapsed().as_millis() < 950
        {
            danmaku_native_scene::paint_theme_transition(
                ui.painter(),
                r,
                Scene {
                    night: !scene.night,
                    ..scene
                },
                scene,
                origin,
                at.elapsed().as_secs_f32(),
            )
        } else {
            self.transition = None;
            paint(ui.painter(), r, scene)
        };
        if !self.options.scene_only {
            let ink = if scene.night {
                Color32::from_rgb(231, 227, 249)
            } else {
                Color32::from_rgb(63, 51, 76)
            };
            let muted = if scene.night {
                Color32::from_rgb(169, 160, 192)
            } else {
                Color32::from_rgb(97, 82, 106)
            };
            let sx = r.width() / 1040.;
            let sy = r.height() / 740.;
            let rect = |x: f32, y: f32, w: f32, h: f32| {
                Rect::from_min_size(r.min + vec2(x * sx, y * sy), vec2(w * sx, h * sy))
            };
            let serif = |s| FontId::new(s, FontFamily::Name(fonts::DISPLAY.into()));
            let body = |s| FontId::proportional(s);
            let orb_clicked = !self.drawer && {
                let response = ui
                    .interact(l.orb, ui.id().with("orb"), Sense::click())
                    .on_hover_text(tr("晨雾 / 夜幕", "Morning mist / Nightfall"));
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::WidgetType::Button,
                        true,
                        tr("切换深浅色", "Toggle light or dark theme"),
                    )
                });
                response.clicked()
            };
            if orb_clicked {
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
                if let Some(delay) = pacing::next_frame(active, false, self.reduced, active_anim) {
                    ctx.request_repaint_after(delay);
                }
                return;
            }
            if !scene.deep || self.drawer || self.voice_open {
                self.history.clear_moderation();
            }
            let header_area = if scene.deep {
                Rect::NOTHING
            } else {
                let delay = self
                    .header
                    .refresh(ctx.input(|input| input.time), scene.night);
                if active {
                    ctx.request_repaint_after(delay);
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
                .and_then(|b| b.room.as_ref().zip(b.audience.as_ref()))
                && room.running
                && !scene.deep
                && !self.drawer
                && !self.voice_open
            {
                self.audience.show_feed(
                    ui,
                    Rect::from_min_size(
                        header_area.right_center() + vec2(10. * sx, -12. * sy),
                        vec2(100. * sx, 24. * sy),
                    ),
                    &room.history.session_id,
                    room.account_uid,
                    feed,
                    english,
                );
            } else {
                self.audience.clear();
            }
            let voice_button = rect(785., 634., 160., 35.);
            let volume_bounds = rect(785., 673., 160., 29.);
            let voice_dock = voice_button.union(volume_bounds);
            let dock_active = !self.drawer
                && !self.voice_open
                && !self.audience.open()
                && self.bridge.as_ref().is_some_and(|b| b.view.is_some());
            if dock_active
                && let Some(b) = &mut self.bridge
                && let Some(v) = &b.view
                && let Some(action) =
                    self.lake_volume
                        .show(ui, volume_bounds, voice_dock, v, b.pending)
            {
                b.submit(action);
            }
            let scroll = ctx.input(|i| i.smooth_scroll_delta.y);
            if active
                && !self.drawer
                && !self.options.setup
                && !self.voice_open
                && !self.audience.open()
                && !(scene.deep && self.history.viewer_open())
                && !self
                    .bridge
                    .as_ref()
                    .is_some_and(|b| b.chat.owns_keyboard() || b.console_pane.is_open())
                && !egui::Popup::is_any_open(&ctx)
                && ctx.memory(|m| {
                    m.focused().is_none()
                        && m.top_modal_layer().is_none()
                        && !self
                            .previous_focus
                            .is_some_and(|id| m.had_focus_last_frame(id))
                })
            {
                let has_messages = self
                    .bridge
                    .as_ref()
                    .and_then(|b| b.view.as_ref())
                    .is_some_and(|view| view.history.total() > 0);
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
                        has_messages && take(egui::Key::PageDown)
                    }
                });
                if navigate {
                    self.options.deep = !scene.deep;
                    ctx.request_repaint();
                }
            }
            if active
                && !self.drawer
                && !self.voice_open
                && !self.audience.open()
                && (!scene.deep
                    || !ctx
                        .pointer_hover_pos()
                        .is_some_and(|p| danmaku_native_scene::history_list_rect(r).contains(p)))
                && !(dock_active && ui.rect_contains_pointer(voice_dock))
                && scroll.abs() > 1.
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
            if !scene.deep {
                let view = self.bridge.as_ref().and_then(|b| b.view.as_ref());
                if !self.drawer
                    && !self.voice_open
                    && !self.audience.open()
                    && self
                        .bridge
                        .as_ref()
                        .is_some_and(|b| b.login.is_some() && !b.pending)
                    && view.is_some_and(|v| {
                        v.moderation_enabled
                            && v.console.scope.room.is_some()
                            && v.console.scope.room == v.console.scope.selected
                    })
                    && ui
                        .interact(header_area, ui.id().with("lake-title"), Sense::click())
                        .on_hover_text(tr("修改直播标题和分区", "Edit stream title and category"))
                        .clicked()
                    && let Some(b) = self.bridge.as_mut()
                {
                    b.console_pane.open_from_header();
                    self.drawer = true;
                }
                p.text(
                    rect(96., 177., 1., 1.).min,
                    Align2::LEFT_TOP,
                    if self.options.controller_qa() {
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
                    } else if let Some(room) = self.bridge.as_ref().and_then(|b| b.room.as_ref()) {
                        match room.status {
                            "connected" => tr("正在接收", "Receiving"),
                            "connecting" => tr("正在连接直播间", "Connecting"),
                            "reconnecting" => tr("正在重连", "Reconnecting"),
                            "session_expired" => tr("登录已失效", "Sign-in expired"),
                            "room_not_found" => tr("未找到直播间", "Room not found"),
                            _ if room.running => tr("等待直播间", "Waiting for room"),
                            _ => tr("接收已停止", "Reception stopped"),
                        }
                    } else if self.options.fixture {
                        tr("QA 场景 · 虚构数据", "QA scene · synthetic data")
                    } else {
                        tr("未连接直播间", "No room connected")
                    },
                    body(12.),
                    muted,
                );
            }
            if !scene.deep {
                let room = self.bridge.as_ref().and_then(|bridge| bridge.room.as_ref());
                let featured = room.and_then(|room| room.featured());
                let caption_progress = room
                    .filter(|room| !self.options.fixture && room.caption_speaking())
                    .and_then(|room| {
                        if active && !self.reduced && !self.drawer && !self.voice_open {
                            ctx.request_repaint_after(Duration::from_millis(33));
                        }
                        room.caption_fraction()
                    });
                let incoming = featured.map(|event| history::lake_event_text(event, english));
                let (spoken, progress) = (
                    incoming.as_deref().unwrap_or("waiting for the first word…"),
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
                let galley = if self.options.fixture || incoming.is_some() {
                    danmaku_native_scene::layout_caption(
                        &p,
                        inline.as_ref().map_or(spoken, |runs| runs.text.as_str()),
                        r.width(),
                        l.caption_width,
                        FontFamily::Name(fonts::BOLD.into()),
                    )
                } else {
                    let mut job = egui::text::LayoutJob::default();
                    job.wrap.max_width = l.caption_width;
                    job.append(
                        spoken,
                        0.,
                        egui::TextFormat {
                            font_id: FontId::new(54., FontFamily::Name(fonts::ITALIC.into())),
                            color: ink,
                            line_height: Some(54. * 1.15),
                            ..Default::default()
                        },
                    );
                    p.layout_job(job)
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
                if !painted {
                    danmaku_native_scene::paint_caption(&p, &l, scene, &galley, progress, None);
                    if let Some(inline) = inline {
                        inline.paint_lake(&p, &l, &galley);
                    }
                }
                let peek = room
                    .zip(self.bridge.as_ref().and_then(|b| b.view.as_ref()))
                    .filter(|(room, view)| {
                        room.history.session_id == view.history.session()
                            && active
                            && !self
                                .bridge
                                .as_ref()
                                .is_some_and(|b| b.chat.owns_keyboard() || b.console_pane.is_open())
                            && !egui::Popup::is_any_open(&ctx)
                            && ctx.memory(|m| m.top_modal_layer().is_none())
                            && !self.options.deep
                            && !self.options.setup
                            && !self.drawer
                            && !self.voice_open
                            && !self.audience.open()
                    })
                    .and_then(|(room, view)| {
                        lake_peek::show(
                            ui,
                            lake_peek::Layout::new(r, l.horizon_y, voice_dock),
                            room,
                            english,
                            ink,
                        )
                        .map(|selected| {
                            selected.is_some_and(|item| self.history.open_peek(&view.history, item))
                        })
                    });
                if peek == Some(true) {
                    self.options.deep = true;
                    ctx.request_repaint();
                }
                if peek.is_none() {
                    p.text(
                        rect(52., 686., 1., 1.).min,
                        Align2::LEFT_BOTTOM,
                        {
                            let n = self
                                .bridge
                                .as_ref()
                                .and_then(|b| b.view.as_ref())
                                .map_or(0, |v| v.history.total());
                            #[cfg(feature = "qa-fixtures")]
                            let n = if let Some(projected) = &synthetic_projection {
                                projected.total
                            } else if self.options.fixture {
                                fixture::count()
                            } else {
                                n
                            };
                            history_count(n, english)
                        },
                        body(14.),
                        muted,
                    );
                }
            } else {
                p.text(
                    rect(218., 105., 1., 1.).min,
                    Align2::LEFT_TOP,
                    tr("湖底", "Under the surface"),
                    serif(24.),
                    ink,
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
                    let mut child = ui.new_child(
                        egui::UiBuilder::new()
                            .id_salt("history")
                            .max_rect(danmaku_native_scene::history_list_rect(r)),
                    );
                    if let Some((seq, name)) = self.history.alias_target(&v.history) {
                        self.aliases.show(&mut child, v, seq, name);
                    }
                    let moderation = if v.moderation_enabled && !self.drawer && !self.voice_open {
                        self.history.moderation_controls(
                            &mut child,
                            b.room.as_ref(),
                            english,
                            !b.pending,
                        )
                    } else {
                        self.history.clear_moderation();
                        None
                    };
                    if !self.drawer
                        && !self.voice_open
                        && !self.options.setup
                        && b.login.is_some()
                        && let Some(chat) = &v.chat
                        && let Some(name) = self.history.mention_control(
                            &mut child,
                            v,
                            &mut self.aliases,
                            !b.pending,
                        )
                    {
                        b.chat.mention(chat, &name);
                        self.options.deep = false;
                        ctx.request_repaint();
                    }
                    let binding = self.history.binding_control(&mut child, v, !b.pending);
                    let scope = self.history.voice_scope(&v.history);
                    let visible = !self.drawer && !self.voice_open && !self.options.setup;
                    if visible && scope.is_some() && scope == b.viewer_playback {
                        if let Some(cancel) = &b.lake_cancel {
                            if child.button(tr("取消试听", "Cancel preview")).clicked() {
                                cancel.cancel();
                            }
                        } else if let Some(result) = &b.lake_result {
                            child.label(match result {
                                Ok(()) => tr("试听完成", "Preview complete"),
                                Err(error) => error,
                            });
                        }
                    }
                    let action = visible
                        .then(|| {
                            self.history.voice_control(
                                &mut child,
                                v,
                                &mut self.aliases,
                                !b.pending,
                                b.lake_cancel.is_some(),
                            )
                        })
                        .flatten();
                    if action == Some(true) {
                        self.voice_open = true;
                        ctx.request_repaint();
                    } else if action == Some(false)
                        && let Some((session, sequence)) = scope
                    {
                        b.audition_lake(
                            danmakuvoice::preview_sounds::LakeAudition::Viewer {
                                session,
                                sequence,
                            },
                            v.revision,
                        );
                    } else if let Some(req) = moderation {
                        b.moderate_viewer(req);
                    } else if let Some(edit) = binding {
                        b.edit_viewer_voice(edit);
                    } else if let Some(req) =
                        self.history
                            .show(&mut child, &v.history, english, scene.night, !b.pending)
                    {
                        b.submit_history(req);
                    }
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
                if ui
                    .put(
                        rect(80., 105., 110., 32.),
                        egui::Button::new(tr("回到水面", "Back to the surface")),
                    )
                    .clicked()
                {
                    self.options.deep = false;
                    ctx.request_repaint();
                }
            }
            let mut want_drawer = self.drawer;
            if !self.options.deep || self.drawer || self.voice_open || self.options.setup {
                self.history.cancel_mention();
            }
            if !self.drawer
                && !self.voice_open
                && !scene.deep
                && !self.options.setup
                && let Some(b) = &mut self.bridge
                && b.login.is_some()
            {
                let mut composer = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt("account-chat")
                        .max_rect(rect(85., 626., 615., 48.)),
                );
                b.show_chat(&mut composer, english);
                self.fallback.ensure(&ctx, b.chat.draft());
            }
            if !self.options.qa_controller_receive {
                chrome::show(ui, r, scene.night, english, &mut want_drawer);
            }
            if self.drawer && !want_drawer {
                self.leave.request(Nav::CloseDrawer, now);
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
                self.drawer = true;
                self.voice_open = false;
            }
            let mut voice_switch = None;
            if let Some(v) = self.bridge.as_ref().and_then(|b| b.view.as_ref()) {
                let name = v
                    .voices
                    .current_name()
                    .unwrap_or(tr("还没有声音", "No voices yet"));
                let switch = ui.put(voice_button, egui::Button::new(name));
                voice_switch = Some(switch.id);
                if switch.clicked() {
                    if self.drawer {
                        self.leave.request(Nav::Voice, now);
                    } else {
                        self.voice_open = !self.voice_open;
                    }
                }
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
                self.awaiting_reference = None;
                self.model_form = None;
                self.model_connection = None;
                self.reference = None;
            }
            if self.voice_open
                && !self.drawer
                && let Some(b) = &mut self.bridge
                && b.view.is_some()
            {
                let panel = danmaku_native_scene::panel_rect(r, danmaku_native_scene::Panel::Voice);
                self.glass.paint_sheet(ui.painter(), panel, scene.night);
                let mut child = ui.new_child(
                    egui::UiBuilder::new()
                        .id_salt("voices")
                        .max_rect(panel.shrink(16.)),
                );
                child.heading(tr("声音", "Voices"));
                voices::sheet_body(&mut child, |child| {
                    let Some(v) = &b.view else { return };
                    if b.fish
                        .as_ref()
                        .and_then(|form| form.binding.as_ref())
                        .is_some_and(|(scope, connection)| {
                            *scope != v.console.scope || *connection != v.voices.fish_connection
                        })
                    {
                        b.fish = None;
                    }
                    let show_scan = b.doubao_scan.active();
                    b.doubao_scan.show(child, english);
                    if show_scan {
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
                        if form.confirm_back
                            && child.button(tr("继续编辑", "Keep editing")).clicked()
                        {
                            form.confirm_back = false;
                        }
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
                        if child
                            .button(if form.confirm_back {
                                tr("放弃草稿并返回", "Discard draft and return")
                            } else {
                                tr("返回声音列表", "Back to voices")
                            })
                            .clicked()
                        {
                            if form.back() {
                                b.fish = None;
                            }
                        } else if let Some(request) = action {
                            b.fish_request(rev, request);
                        } else if let Some((connection, model)) = preview {
                            b.audition_lake(
                                danmakuvoice::preview_sounds::LakeAudition::FishDraft {
                                    connection,
                                    model,
                                },
                                rev,
                            );
                        }
                    } else if let Some(form) = &mut self.model_form {
                        match form.show(child, v.revision, english, !b.pending, || {
                            sound_file::choose_reference(frame)
                        }) {
                            Some(sovits_form::Action::Save(edit)) => b.save_model(*edit),
                            Some(sovits_form::Action::Back) => self.model_form = None,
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
                        if let Some(edit) =
                            form.show(child, v.revision, english, !b.pending, || {
                                sound_file::choose_reference(frame)
                            })
                            && !b.add_dots_voice(edit)
                        {
                            form.error =
                                Some(tr("保存请求未送达", "Save request could not be sent").into());
                        }
                    } else if let Some(id) = self.editing_preset.as_deref() {
                        if let Some(fields) = v.voices.fields(id) {
                            let revision = v.revision;
                            let edit = if self.voice_editor.reviewing_removal(id, revision) {
                                None
                            } else {
                                self.voice_editor
                                    .show(child, fields, revision, english, !b.pending)
                            };
                            let remove = self.voice_editor.confirm_removal(
                                child,
                                id,
                                &fields.name,
                                revision,
                                english,
                                !b.pending && edit.is_none(),
                            );
                            if remove {
                                b.remove_saved_preset(revision, id);
                            } else if let Some(edit) = edit {
                                if b.edit_saved_preset(id, edit.clone()) {
                                    self.voice_editor.submitted(edit);
                                } else {
                                    self.voice_editor.failed_queue();
                                }
                            }
                        } else {
                            child.label(tr("此声音预设已移除", "This voice preset was removed"));
                        }
                        if child
                            .add_enabled(
                                !self.voice_editor.saving(),
                                egui::Button::new(tr("返回声音列表", "Back to voices")),
                            )
                            .clicked()
                        {
                            self.editing_preset = None;
                            self.voice_editor = Default::default();
                        }
                    } else {
                        if let Some(cancel) = &b.lake_cancel {
                            if child.button(tr("取消试听", "Cancel preview")).clicked() {
                                cancel.cancel();
                            }
                        } else if let Some(result) = &b.lake_result {
                            child.label(match result {
                                Ok(()) => tr("试听完成", "Preview finished"),
                                Err(error) => error.as_str(),
                            });
                        }
                        match v.voices.ui(
                            child,
                            v.english,
                            !b.pending && b.lake_cancel.is_none(),
                            v.speech,
                            v.revision,
                        ) {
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
                            Some(voices::VoiceAction::Audition(target)) => {
                                b.audition_lake(target, v.revision)
                            }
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
                            Some(voices::VoiceAction::Edit(id)) => {
                                self.editing_preset = Some(id);
                                self.voice_editor = Default::default();
                            }
                            None => {}
                        }
                    }
                    if child
                        .add_enabled(
                            !self.voice_editor.saving()
                                && !((self.model_form.is_some()
                                    || self.dots_form.is_some()
                                    || self.reference.is_some())
                                    && b.pending),
                            egui::Button::new(tr("关闭", "Close")),
                        )
                        .clicked()
                    {
                        self.editing_preset = None;
                        self.voice_editor = Default::default();
                        self.dots_form = None;
                        self.reference = None;
                        self.voice_open = false;
                        if let Some(id) = voice_switch {
                            ctx.memory_mut(|memory| memory.request_focus(id));
                        }
                    }
                });
            }
            if self.drawer {
                let panel =
                    danmaku_native_scene::panel_rect(r, danmaku_native_scene::Panel::Settings);
                self.glass.paint(ui.painter(), r, panel, scene.night);
                let mut open = true;
                egui::Window::new(tr("预览设置", "Preview settings"))
                    .id("preview-settings".into())
                    .open(&mut open)
                    .fixed_pos(panel.min + vec2(14., 12.))
                    .fixed_size((panel.size() - vec2(28., 24.)).max(vec2(50., 50.)))
                    .frame(egui::Frame::NONE)
                    .collapsible(false)
                    .resizable(false)
                    .show(&ctx, |ui| {
                        ui.set_width(300.);
                        if self.aliases.has_drafts() {
                            ui.label(tr(
                                "观众读法尚未保存，请回到观众卡核对。",
                                "Viewer pronunciation not saved. Review the viewer card.",
                            ));
                        }
                        if let Some(b) = &mut self.bridge {
                            if b.clear_review.is_some() {
                                b.profile_clear_control(ui, english);
                                return;
                            }
                            if b.logout_review.is_some() && b.show_logout(ui, english) {
                                return;
                            }
                            if let Some(cancel) = &b.room_cancel {
                                if ui.button(tr("取消连接", "Cancel connection")).clicked() {
                                    cancel.cancel();
                                }
                                return;
                            }
                            if b.room.is_some()
                                && ui
                                    .add_enabled(
                                        !b.pending,
                                        egui::Button::new(tr("停止接收", "Stop receiving")),
                                    )
                                    .clicked()
                            {
                                b.stop_room();
                                return;
                            }
                        }
                        #[cfg(feature = "qa-fixtures")]
                        if self.options.overlay_preview_fixture {
                            settings::overlay_controls(
                                ui,
                                english,
                                &mut self.overlay,
                                &mut self.overlay_error,
                            );
                            return;
                        }
                        #[cfg(feature = "qa-fixtures")]
                        if self.options.voice_editor_fixture {
                            if let Some(b) = &mut self.bridge
                                && let Some(v) = &b.view
                                && let Some(preset) = &v.demo_preset
                            {
                                if let Some(edit) = self
                                    .voice_editor
                                    .show(ui, preset, v.revision, english, !b.pending)
                                {
                                    if b.submit_preset(edit.clone()) {
                                        self.voice_editor.submitted(edit);
                                    } else {
                                        self.voice_editor.failed_queue();
                                    }
                                }
                            } else {
                                ui.label(&self.controller_status);
                            }
                            return;
                        }
                        if let Some(g) = &mut self.guide
                            && let Some(b) = &mut self.bridge
                            && let Some(v) = &b.view
                        {
                            if let Some(login) = &b.login {
                                if let Some(entry) =
                                    g.show_account(ui, &v.onboarding, english, login, v.revision)
                                {
                                    b.enter_room(entry);
                                    return;
                                }
                            } else {
                                g.show(ui, &v.onboarding, english);
                            }
                            if self.options.setup {
                                if let Some(error) = &b.error {
                                    ui.label(error);
                                }
                                match g.open_lake(
                                    ui,
                                    &v.onboarding,
                                    self.options.local_profile.is_some(),
                                    b.pending,
                                    english,
                                ) {
                                    Some(onboarding::LakeAction::SaveLanding) => {
                                        b.submit(danmakuvoice::PreviewAction::DismissNativeWelcome)
                                    }
                                    Some(onboarding::LakeAction::Enter) => {
                                        self.options.setup = false;
                                        self.leave.request(Nav::CloseDrawer, now);
                                    }
                                    None => {}
                                }
                            } else if ui.button(tr("返回设置", "Back to settings")).clicked() {
                                if let Some(login) =
                                    self.bridge.as_ref().and_then(|b| b.login.as_ref())
                                {
                                    login.dismiss();
                                }
                                self.guide = None;
                            }
                            return;
                        }
                        if !self.rule_toggles_open
                            && !self.backup_open
                            && self.readings.is_none()
                            && !self.obs_pane.is_open()
                            && let Some(v) = self.bridge.as_ref().and_then(|b| b.view.as_ref())
                            && self.about.show(ui, &v.about, english)
                        {
                            return;
                        }
                        ui.heading(tr("原生窗口验证", "Native preview"));
                        ui.separator();
                        ui.label(&self.controller_status);
                        if let Some(b) = &mut self.bridge
                            && b.view.is_some()
                        {
                            if !self.rule_toggles_open
                                && !self.backup_open
                                && self.guide.is_none()
                                && self.readings.is_none()
                            {
                                if !self.obs_pane.is_open()
                                    && !b.overlay_pane.is_open()
                                    && b.show_console(ui)
                                {
                                    return;
                                }
                                if !self.obs_pane.is_open() && b.show_overlay(ui) {
                                    return;
                                }
                                let was_open = self.obs_pane.is_open();
                                b.show_obs(&mut self.obs_pane, ui, english);
                                if was_open || self.obs_pane.is_open() {
                                    return;
                                }
                            }
                            if let Some(login) = &b.login
                                && b.room.is_none()
                                && !self.rule_toggles_open
                                && !self.backup_open
                                && self.readings.is_none()
                            {
                                if let Some(entry) = b
                                    .view
                                    .as_ref()
                                    .and_then(|v| v.onboarding.reconnect_entry(v.revision))
                                {
                                    let label = format!(
                                        "{} {}",
                                        tr("连接直播间", "Connect to room"),
                                        entry.room
                                    );
                                    if ui
                                        .add_enabled(!b.pending, egui::Button::new(label))
                                        .clicked()
                                    {
                                        b.enter_room(entry);
                                        return;
                                    }
                                }
                                if ui
                                    .add_enabled(
                                        !b.pending,
                                        egui::Button::new(tr(
                                            "扫码更换或重新核验账号",
                                            "Change or verify account",
                                        )),
                                    )
                                    .clicked()
                                {
                                    login.dismiss();
                                    self.guide = Some(onboarding::Guide::change_account());
                                    return;
                                }
                            }
                            if !self.rule_toggles_open
                                && !self.backup_open
                                && self.readings.is_none()
                                && b.show_logout(ui, english)
                            {
                                return;
                            }
                            let Some(v) = &b.view else { return };
                            if !self.rule_toggles_open
                                && !self.backup_open
                                && self.readings.is_none()
                                && self.guide.is_none()
                                && ui.button(tr("播报规则", "Announcement rules")).clicked()
                            {
                                self.rule_toggles_open = true;
                            }
                            if self.rule_toggles_open {
                                if let Some(cancel) = &b.audition_cancel {
                                    if ui.button(tr("停止试听", "Stop sound preview")).clicked()
                                    {
                                        cancel.cancel();
                                    }
                                } else if let Some(result) = &b.audition_result {
                                    match result {
                                        Ok(()) => {
                                            ui.label(tr("试听完成", "Sound preview finished"))
                                        }
                                        Err(err) => ui.label(err),
                                    };
                                }
                                let edit = egui::ScrollArea::vertical()
                                    .id_salt("preview-announcement-rules")
                                    .show(ui, |ui| {
                                        let edit = v
                                            .rule_toggles
                                            .show(ui, v.revision, english, !b.pending);
                                        if ui
                                            .button(tr("返回预览设置", "Back to preview settings"))
                                            .clicked()
                                        {
                                            self.rule_toggles_open = false;
                                        }
                                        edit
                                    })
                                    .inner;
                                if let Some(edit) = edit {
                                    b.edit_rule_toggle(edit, || sound_file::choose(frame));
                                }
                                return;
                            }
                            if !self.backup_open
                                && self.readings.is_none()
                                && self.guide.is_none()
                                && ui
                                    .button(tr("配置备份预览", "Configuration backup preview"))
                                    .clicked()
                            {
                                self.backup_open = true;
                            }
                            if self.backup_open {
                                let revision = v.revision;
                                if self.backup_pane.show(ui, english, !b.pending)
                                    && b.submit_backup()
                                {
                                    self.backup_pane.submitted();
                                }
                                match self.backup_pane.show_restore(ui, english, !b.pending) {
                                    Some(
                                        action @ (backup::RestoreAction::Choose
                                        | backup::RestoreAction::ChooseLegacy),
                                    ) => match sound_file::choose_backup(frame) {
                                        Ok(Some(path))
                                            if match action {
                                                backup::RestoreAction::ChooseLegacy => {
                                                    b.prepare_legacy(revision, path.clone())
                                                }
                                                _ => b.prepare_restore(revision, path.clone()),
                                            } =>
                                        {
                                            self.backup_pane.checking_restore()
                                        }
                                        Ok(None) => {}
                                        _ => self.backup_pane.restore_failed(),
                                    },
                                    Some(backup::RestoreAction::Confirm(prepared)) => {
                                        if !b.apply_restore(prepared) {
                                            self.backup_pane.restore_failed();
                                        }
                                    }
                                    None => {}
                                }
                                if ui
                                    .button(tr("返回预览设置", "Back to preview settings"))
                                    .clicked()
                                {
                                    self.backup_open = false;
                                    self.backup_pane.close();
                                }
                                return;
                            }
                            if self.readings.is_none()
                                && self.guide.is_none()
                                && ui.button(tr("记住的读法", "Saved readings")).clicked()
                            {
                                self.readings = Some(Default::default());
                            }
                            if let Some(page) = &mut self.readings {
                                if let Some(edit) = page.show(ui, &v.readings, english, !b.pending)
                                {
                                    b.edit_reading(edit);
                                } else if let Some(edit) = page.voice_edit.take() {
                                    b.edit_dictionary_voice(edit);
                                }
                                if ui
                                    .button(tr("返回预览设置", "Back to preview settings"))
                                    .clicked()
                                {
                                    self.leave.request(Nav::Back, now);
                                }
                                return;
                            }
                            if self.guide.is_none()
                                && ui.button(tr("查看首次引导", "Setup preview")).clicked()
                            {
                                self.guide = Some(Default::default());
                            }
                        }
                        if let Some(b) = &mut self.bridge
                            && let Some(v) = &b.view
                            && let Some(a) = settings::controls(ui, v, !b.pending)
                        {
                            b.submit(a);
                        }
                        if let Some(b) = &mut self.bridge {
                            b.profile_clear_control(ui, english);
                            #[cfg(windows)]
                            b.startup_control(ui, english);
                            settings::diagnostics(ui, b, english);
                        }
                        ui.checkbox(
                            &mut self.motion.simulate,
                            "模拟减少动态效果（仍遵循系统设置）",
                        );
                        if ui.button("播放水波动画（两秒）").clicked() {
                            self.anim_until = Some(now + Duration::from_secs(2));
                        }
                        ui.label(tr(
                            "输入法试写（仅内存，不会发送）",
                            "IME test (draft only; never sent)",
                        ));
                        if ui.text_edit_singleline(&mut self.draft).changed() {
                            self.fallback.ensure(&ctx, &self.draft);
                        }
                        ui.weak("可点击天体切换晨雾/夜幕；滚轮下潜或浮回水面。");
                    });
                if !open {
                    self.leave.request(Nav::CloseDrawer, now);
                }
            }
        }
        if self.leave.dest.is_some() {
            self.navigate(&ctx);
        }
        if !self.drawer {
            if let Some(b) = &mut self.bridge {
                b.diagnostics.close();
                b.clear_review = None;
                b.logout_review = None;
                b.close_console();
                b.overlay_pane = Default::default();
            }
            self.about = Default::default();
            self.obs_pane = Default::default();
            if let Some(login) = self.bridge.as_ref().and_then(|b| b.login.as_ref()) {
                login.dismiss();
            }
            self.guide = None;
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
            && !b.edit_viewer_alias(edit)
        {
            self.aliases.settle(Err("保存请求未送达".into()), 0);
        }
        if let Some(delay) = pacing::next_frame(active, false, self.reduced, active_anim) {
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
    } else if options.account_profile {
        "DanmakuVoice · 原生账号配置"
    } else {
        "DanmakuVoice · 原生离线预览"
    };
    let app_result = eframe::run_native(
        title,
        native,
        Box::new(move |cc| {
            fonts::install(
                &cc.egui_ctx,
                receive_mode
                    || options.fixture
                    || options.synthetic_feed
                    || options.controller_qa(),
            )?;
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
            let bridge = options.engine.then(|| {
                if let Some(home) = options.local_profile.clone() {
                    let parent = match home {
                        ProfileHome::UserLocal => None,
                        ProfileHome::Directory(p) => Some(p),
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
                "正在打开原生试用配置"
            } else if bridge.is_some() {
                "正在读取独立临时配置"
            } else {
                "未连接业务引擎（仅画面）"
            }
            .into();
            let mut motion = motion::Preference::attach(cc);
            let reduced = motion.refresh(false, motion::read);
            Ok(Box::new(App {
                header: Default::default(),
                #[cfg(feature = "native-receive-trial")]
                receive_trial,
                leave: Default::default(),
                exit_authorized: false,
                options,
                start,
                last_day: None,
                transition: None,
                click_origin: None,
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
                audience: Default::default(),
                editing_preset: None,
                awaiting_reference: None,
                model_form: None,
                model_connection: None,
                dots_form: None,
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
                draft: String::new(),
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
            header: Default::default(),
            #[cfg(feature = "native-receive-trial")]
            receive_trial: None,
            leave: LeaveQueue::default(),
            exit_authorized: false,
            options: Options {
                deep,
                ..Default::default()
            },
            start: Instant::now(),
            last_day: None,
            transition: None,
            click_origin: None,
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
            audience: Default::default(),
            editing_preset: None,
            awaiting_reference: None,
            model_form: None,
            model_connection: None,
            dots_form: None,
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
            draft: String::new(),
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

    fn scene_frame(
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
    fn click_settings_control(app: &mut App, ctx: &egui::Context, label: &str) {
        let (_, pos) = scene_frame_at(app, ctx, vec![], Some(label));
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
                if app.first_snapshot && labels.iter().any(|s| s == "播报规则") {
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
                let (labels, _) = scene_frame(&mut app, &ctx, vec![]);
                assert!(
                    labels.iter().any(|s| s == "发送"),
                    "lake chat composer missing"
                );
                app.drawer = true;
            }
            let labels = loop {
                let (labels, _) = scene_frame(&mut app, &ctx, vec![]);
                if !app.bridge.as_ref().unwrap().pending {
                    break labels;
                }
                assert!(Instant::now() < deadline, "settings controls still pending");
            };
            assert_eq!(labels.iter().any(|s| s == "退出这个账号"), account);
            assert_eq!(
                labels.iter().any(|s| s == "扫码更换或重新核验账号"),
                account
            );
            if account {
                for label in ["扫码更换或重新核验账号", "返回设置"] {
                    click_settings_control(&mut app, &ctx, label);
                    let (labels, _) = scene_frame(&mut app, &ctx, vec![]);
                    if label == "扫码更换或重新核验账号" {
                        assert!(labels.iter().any(|s| s == "开始哔哩哔哩登录"));
                        assert!(!labels.iter().any(|s| s == "继续"));
                        let login = app.bridge.as_ref().unwrap().login.as_ref().unwrap();
                        assert!(matches!(
                            login.snapshot().phase,
                            crate::native_login_trial_host::Phase::Idle
                        ));
                    } else {
                        assert!(labels.iter().any(|s| s == "播报规则"));
                    }
                }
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
                        assert!(has("声音：离线测试音色"));
                        assert!(has("直播间: 77"));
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
            assert_ne!(
                app.options.deep, starts_deep,
                "wheel did not change next frame"
            );
            assert_eq!(queued.iter().any(|text| text == "湖底"), starts_deep);
            assert_ne!(
                queued.iter().any(|text| text.contains("evening")),
                starts_deep
            );
            let (applied, _) = scene_frame(&mut app, &ctx, vec![]);
            assert_ne!(applied.iter().any(|text| text == "湖底"), starts_deep);
            assert_eq!(
                applied.iter().any(|text| text.contains("evening")),
                starts_deep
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
            node.role() == egui::accesskit::Role::Button && node.label() == Some("切换深浅色")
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
        let (released, _) = scene_frame(&mut app, &ctx, click(false));
        assert!(app.options.day, "orb did not change next frame");
        assert_eq!(app.click_origin, Some(orb));
        assert!(released.iter().any(|text| text.contains("evening")));
        assert!(!released.iter().any(|text| text.contains("afternoon")));
        let (applied, _) = scene_frame(&mut app, &ctx, vec![]);
        assert!(applied.iter().any(|text| text.contains("afternoon")));
        assert!(!applied.iter().any(|text| text.contains("evening")));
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
        assert!(!parse(&[]).unwrap().account_profile);
        assert!(!parse(&["--local-profile"]).unwrap().account_profile);
        assert!(parse(&["--account-profile", "--capture", "scan.png"]).is_err());
    }

    #[test]
    fn double_click_starts_the_empty_profile_and_welcome_without_a_trial_or_fixture() {
        for args in [
            &[][..],
            &["--setup"][..],
            &["--setup", "--offline-engine"][..],
        ] {
            let options = parse(args).unwrap();
            assert!(options.engine && options.setup);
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
