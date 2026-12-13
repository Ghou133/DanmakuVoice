//! Bounded single-owner actor; the egui thread never opens the DB, joins an
//! async runtime or polls it. At most one command is in flight. Only the typed,
//! explicitly offline facade can be invoked from this window.
use crate::broadcast_console::{ConsoleHost, LakeEditor};
use danmakuvoice::app::rule_history::{RuleArea, RuleChange, RuleUndo};
#[cfg(test)]
use danmakuvoice::preview_backup::PreviewBackup;
use danmakuvoice::preview_presets::DotsReference;
use danmakuvoice::preview_restore::PreparedRestore;
use danmakuvoice::preview_sounds::{
    AssetAudition, AuditionOutput, CancellationToken, LakeAudition,
};
use danmakuvoice::{OfflinePreview, PreviewAction};
use eframe::egui::ViewportId;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;

mod account_settings;
mod loading;
mod owner;
mod recovery;

#[derive(Clone, Debug)]
pub struct View {
    pub chat: Option<Arc<crate::chat::ChatView>>,
    pub about: crate::about::AboutInfo,
    pub day: Option<bool>,
    pub english: bool,
    pub volume: u8,
    pub muted: bool,
    pub moderation_enabled: bool,
    pub speech: bool,
    pub revision: u64,
    pub console: crate::broadcast_console::ConsoleView,
    pub overlay: crate::overlay_settings::OverlayView,
    pub obs_settings: danmakuvoice::preview_obs::ObsSettings,
    pub obs_has_password: bool,
    pub voices: crate::voices::VoicePanel,
    #[cfg(feature = "qa-fixtures")]
    pub demo_preset: Option<crate::voice_edit::Fields>,
    pub onboarding: crate::onboarding::OnboardingView,
    pub history: crate::history::HistoryHead,
    pub readings: crate::readings::ReadingsView,
    pub rule_toggles: crate::rule_toggles::RuleToggles,
}

impl View {
    fn read(mut v: serde_json::Value) -> Result<Box<Self>, String> {
        if v["network_disabled"].as_bool() != Some(true) {
            return Err("离线隔离校验不通过".into());
        }
        let chat = crate::chat::ChatView::read(v["chat_send"].take())?;
        let p = &v["preferences"];
        let voices = crate::voices::VoicePanel::read(&v)?;
        let onboarding = crate::onboarding::OnboardingView::read(&v, voices.current_name())?;
        let readings = crate::readings::ReadingsView::read(&v, &voices)?;
        Ok(Box::new(Self {
            chat,
            about: crate::about::AboutInfo::read(&v)?,
            moderation_enabled: p["broadcast_console"] == true,
            day: match p["appearance"].as_str() {
                Some("dark") => Some(false),
                Some("light") => Some(true),
                _ => None,
            },
            english: p["language"].as_str() == Some("en"),
            volume: (p["master_volume"]
                .as_f64()
                .ok_or("无音量字段")?
                .clamp(0., 1.)
                * 100.)
                .round() as u8,
            muted: p["muted"].as_bool().ok_or("无静音字段")?,
            speech: p["tts_enabled"]
                .as_bool()
                .or_else(|| v["setup"]["tts_enabled"].as_bool())
                .ok_or("无播报字段")?,
            voices,
            #[cfg(feature = "qa-fixtures")]
            demo_preset: crate::voice_edit::Fields::read(&v)?,
            onboarding,
            history: crate::history::HistoryHead::read(&v)?,
            readings,
            rule_toggles: crate::rule_toggles::RuleToggles::read(&v)?,
            console: crate::broadcast_console::ConsoleView::read(&v)?,
            overlay: crate::overlay_settings::OverlayView::read(&v)?,
            obs_has_password: v["obs"]["has_password"] == true,
            obs_settings: serde_json::from_value(v["obs"]["settings"].clone())
                .map_err(|_| "无 OBS 设置字段")?,
            revision: v["config_revision"].as_u64().ok_or("无配置修订字段")?,
        }))
    }
}

/// UI metadata only. The worker returns a receipt after the file is committed.
/// Deliberately no Debug: the local path is not for diagnostic output.
pub struct BackupReceipt {
    pub path: PathBuf,
    pub size_bytes: u64,
}

#[cfg(test)]
fn retain_backup(
    lease: &mut Option<PreviewBackup>,
    next: Result<PreviewBackup, String>,
) -> Result<BackupReceipt, String> {
    // Keep the former export until the new one has finished writing. On a
    // failed save the old file remains valid; success then retires it.
    let backup = next?;
    let receipt = BackupReceipt {
        path: backup.path().to_owned(),
        size_bytes: backup.size_bytes(),
    };
    drop(lease.replace(backup));
    Ok(receipt)
}

use danmakuvoice::preview_models::{ModelPair, ModelSelection, ModelVoice};
enum FishHost {
    Form,
    Picker,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum RoomTrigger {
    User,
    Startup,
}
enum Command {
    Fish(
        u64,
        danmakuvoice::native_fish::Request,
        tokio::sync::oneshot::Receiver<()>,
        FishHost,
    ),
    #[cfg(windows)]
    Startup(u64, Option<danmakuvoice::NativeStartup>),
    Chat(
        danmakuvoice::NativeChatScope,
        danmakuvoice::NativeChatAction,
    ),
    Logout(danmakuvoice::NativeLogout),
    RoomNumber {
        revision: u64,
        number: u64,
    },
    Console(
        ConsoleHost,
        danmakuvoice::native_console::ConsoleScope,
        danmakuvoice::native_console::ConsoleAction,
    ),
    ViewerModeration(crate::viewer_moderation::Request),
    EnterRoom(
        danmakuvoice::NativeRoomRequest,
        CancellationToken,
        RoomTrigger,
    ),
    StopRoom(danmakuvoice::NativeRoomSession),
    Refresh,
    ResumeDoubao(u64),
    DoubaoQr(crate::doubao_scan::Request),
    #[cfg(test)]
    RuntimeHandle(std::sync::mpsc::Sender<tokio::runtime::Handle>),
    LoadModelReference(u64, String),
    SelectModel(u64, String, ModelPair),
    SaveModel(Box<ModelVoice>),
    LakeAudition(
        LakeAudition,
        u64,
        Option<String>,
        CancellationToken,
        std::sync::mpsc::Sender<Result<(), String>>,
    ),
    Audition(AssetAudition, CancellationToken),
    Diagnostics,
    ClearProfile(u64),
    Overlay(u64, danmakuvoice::preview_obs::OverlayAction),
    ObsControl(danmakuvoice::preview_obs::ObsControl),
    Obs(danmakuvoice::preview_obs::ObsSettingsEdit),
    ExportBackup(PathBuf),
    #[cfg(test)]
    Backup,
    PrepareRestore(u64, PathBuf),
    PrepareLegacy(u64, PathBuf),
    ApplyRestore(Box<PreparedRestore>),
    Preset(Option<String>, danmakuvoice::preview_presets::PresetEdit),
    ViewerCard(danmakuvoice::preview_bindings::ViewerCardEdit),
    LoadDotsReference(u64, String),
    ScanModels(u64, String),
    SaveDotsReference(DotsReference, PathBuf, String),
    AddDots(danmakuvoice::preview_presets::NewDotsVoice),
    Service(
        u64,
        danmakuvoice::preview_presets::LocalServiceKind,
        String,
        danmakuvoice::preview_presets::LocalServiceAction,
    ),
    LocalDirectory(
        u64,
        danmakuvoice::preview_presets::LocalServiceKind,
        Option<PathBuf>,
    ),
    AddConnection(u64, danmakuvoice::preview_presets::LocalServiceKind),
    EditConnection(u64, String, String, u64),
    AddCatalog(u64, String, String),
    RemovePreset(u64, String),
    DefaultPreset(danmakuvoice::preview_presets::DefaultPresetEdit),
    Reading(danmakuvoice::preview_readings::ReadingEdit),
    Rules(RuleChange),
    RuleSample(danmakuvoice::preview_rule_toggles::sample::RuleSampleRequest),
    Setting(PreviewAction),
    History(crate::history::HistoryRead),
}
#[derive(Clone, Copy)]
pub(crate) struct RoomDisplay {
    pub visible: bool,
    pub picker: bool,
}

impl Default for RoomDisplay {
    fn default() -> Self {
        Self {
            visible: true,
            picker: false,
        }
    }
}

async fn forward_room_updates(
    mut updates: danmakuvoice::NativeRoomUpdates,
    tx: tokio::sync::watch::Sender<Arc<danmakuvoice::NativeRoomFrame>>,
    mut observer: Option<danmakuvoice::AudienceFeed>,
    mut display: tokio::sync::watch::Receiver<RoomDisplay>,
    wake: eframe::egui::Context,
) {
    loop {
        // Only the presentation snapshot is replaceable. The independent
        // ingress, history, audience, speech and overlay streams stay live.
        // Stop polling their watches while hidden, including during bursts.
        let painting = display.borrow().visible;
        tokio::select! {
            biased;
            _ = tx.closed() => break,
            change = display.changed() => {
                if change.is_err() { break; }
                if !display.borrow_and_update().visible { continue; }
                // Read current history and audio position once on restore,
                // including a disconnect that happened while we were away.
            }
            change = updates.changed(), if painting => {
                if !change { break; }
            }
            change = async { observer.as_mut().unwrap().changed().await },
                if painting && observer.is_some() => {
                if !change { observer = None; }
                crate::pacing::data_ready(&wake, ViewportId::ROOT);
                continue;
            }
        }

        let frame = updates.frame_for_picker(display.borrow().picker);
        #[cfg(feature = "qa-resident")]
        crate::resident::projected(&frame);
        let running = frame.running;
        if running && tx.borrow().same_presentation(&frame) {
            #[cfg(feature = "qa-resident")]
            crate::resident::unchanged();
            continue;
        }
        if tx.send(Arc::new(frame)).is_err() {
            break;
        }
        crate::pacing::data_ready(&wake, ViewportId::ROOT);
        if !running {
            break;
        }
    }
}

struct RoomSubscription {
    frames: tokio::sync::watch::Receiver<Arc<danmakuvoice::NativeRoomFrame>>,
    audience: Option<danmakuvoice::AudienceFeed>,
}

enum Reply {
    Fish(Result<(Box<View>, Option<String>), String>),
    #[cfg(windows)]
    Startup(Result<danmakuvoice::NativeStartup, String>),
    Chat(
        danmakuvoice::NativeChatScope,
        Result<(), String>,
        Result<Box<View>, String>,
    ),
    LoggedOut {
        retired: Option<danmakuvoice::NativeRoomSession>,
        signed_out: bool,
        view: Result<Box<View>, String>,
    },
    ViewerModeration,
    SavedRoomNumber(Result<Box<View>, String>),
    RoomEdited {
        previous: danmakuvoice::NativeRoomSession,
        retired: bool,
        reception: Result<(RoomSubscription, Option<String>), String>,
        view: Result<Box<View>, String>,
    },
    RoomStarted(Result<RoomSubscription, String>, RoomTrigger),
    RoomStopped(danmakuvoice::NativeRoomSession, Result<Box<View>, String>),
    Console(
        ConsoleHost,
        danmakuvoice::native_console::ConsoleScope,
        Result<danmakuvoice::native_console::ConsoleOutcome, String>,
        Result<Box<View>, String>,
    ),
    Overlay(Result<Box<View>, String>, Option<String>),
    WindowSource(Result<Box<View>, String>, Result<String, String>),
    ObsControl(crate::obs_settings::Receipt, Option<Box<View>>),
    ModelReference(String, u64, Result<ModelVoice, String>),
    SelectedModel(String, u64, Result<ModelSelection, String>),
    Rules(Result<(Box<View>, RuleReceipt), String>),
    SavedModel(Result<Box<View>, String>),
    Audition(Result<(), String>),
    Diagnostics(Result<String, String>),
    RuleSample(Result<danmakuvoice::preview_rule_toggles::sample::RuleSampleResult, String>),
    Backup(Result<BackupReceipt, String>),
    RestorePrepared(Result<Box<PreparedRestore>, String>),
    Restored(Result<Box<View>, String>),
    Models(u64, Result<danmakuvoice::preview_models::ModelScan, String>),
    AddedDots(Result<Box<View>, String>),
    DotsReference {
        id: String,
        result: Result<DotsReference, String>,
        view: Option<Box<View>>,
    },
    ViewerCard {
        receipt: Result<(), String>,
        view: Result<Box<View>, String>,
    },
    Preset {
        receipt: Result<(), String>,
        view: Option<Box<View>>,
    },
    View(Result<Box<View>, String>),
    History(crate::history::HistoryReply),
}
enum RuleReceipt {
    Saved(Arc<RuleUndo>),
    Undone(u64),
    NoChange,
}

pub struct Bridge {
    source: Option<loading::Source>,
    owner: owner::Monitor,
    pub(crate) root_visible: Option<tokio::sync::watch::Sender<RoomDisplay>>,
    picker_requested: bool,
    pub(crate) picker_queue: bool,
    output_source: Arc<std::sync::OnceLock<danmakuvoice::preview_obs::NativeOverlaySource>>,
    pub version_row: crate::version_row::VersionRow,
    pub fish: Option<crate::fish_form::Form>,
    pub(crate) recovery: Option<crate::voices::recovery::Recovery>,
    pub chat: crate::chat::Composer,
    pub(super) room_edit: Option<account_settings::RoomNumberEdit>,
    pub(super) room_qr: Option<crate::native_login_trial_view::NativeLoginTrialView>,
    pub(super) logout_review: Option<danmakuvoice::NativeLogout>,
    pub(crate) login: Option<crate::native_login_trial_host::NativeLoginTrialHost>,
    pub(crate) room_cancel: Option<CancellationToken>,
    room_frames: Option<tokio::sync::watch::Receiver<Arc<danmakuvoice::NativeRoomFrame>>>,
    pub(crate) room: Option<Arc<danmakuvoice::NativeRoomFrame>>,
    pub(crate) entered: bool,
    pub(crate) audience: Option<danmakuvoice::AudienceFeed>,
    account_changed: Arc<std::sync::atomic::AtomicBool>,
    tx: Option<mpsc::Sender<Command>>,
    result: Arc<Mutex<Option<Reply>>>,
    stop: Arc<std::sync::atomic::AtomicBool>,
    service_poll: std::time::Instant,
    pub pending: bool,
    pub(crate) doubao_scan: crate::doubao_scan::Scan,
    pub audition_cancel: Option<CancellationToken>,
    lake_reply: Option<std::sync::mpsc::Receiver<Result<(), String>>>,
    pub lake_cancel: Option<CancellationToken>,
    pub viewer_playback: Option<(String, danmakuvoice::ViewerOrigin)>,
    pub lake_result: Option<Result<(), String>>,
    pub audition_result: Option<Result<(), String>>,
    pub view: Option<View>,
    pub error: Option<String>,
    pub history_reply: Option<crate::history::HistoryReply>,
    pub backup_reply: Option<Result<BackupReceipt, String>>,
    forget_console: Option<danmakuvoice::native_console::ConsoleScope>,
    pub lake_editor: Option<LakeEditor>,
    pub console_pane: crate::broadcast_console::ConsolePane,
    pub overlay_pane: crate::overlay_settings::OverlayPane,
    pub obs_reply: Option<crate::obs_settings::Receipt>,
    pub diagnostics: crate::settings::Diagnostics,
    pub advanced_review: Option<u64>,
    rule_receipt: RuleReceipt,
    saving_rules: bool,
    rejected_rule: Option<(String, bool)>,
    pub advanced_editor_generation: u64,
    pub clear_review: Option<u64>,
    pub restore_reply: Option<RestoreReply>,
    #[cfg(windows)]
    startup: Option<Result<danmakuvoice::NativeStartup, String>>,
    pub alias_reply: Option<Result<(), String>>,
    pub reference_reply: Option<(String, Result<DotsReference, String>)>,
    pub model_reference: Option<(String, u64, Result<ModelVoice, String>)>,
    pub selected_model: Option<(String, u64, Result<ModelSelection, String>)>,
    pub saved_model: Option<Result<(), String>>,
    pub models: Option<(u64, Result<danmakuvoice::preview_models::ModelScan, String>)>,
    pub dots_reply: Option<Result<(), String>>,
    pub preset_reply: Option<Result<(), String>>,
}

pub enum RestoreReply {
    Prepared(Result<Box<PreparedRestore>, String>),
    Applied(Result<(), String>),
}
#[derive(Clone, Default)]
pub struct Cleanup(
    Arc<Mutex<Option<std::thread::JoinHandle<()>>>>,
    Arc<Mutex<Option<&'static str>>>,
);
impl Cleanup {
    #[cfg(any(feature = "qa-fixtures", feature = "native-login-trial"))]
    pub(crate) fn register(&self, worker: std::thread::JoinHandle<()>) -> Result<(), String> {
        let mut slot = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if slot.is_some() {
            return Err("two isolated preview workers cannot share cleanup ownership".into());
        }
        *slot = Some(worker);
        Ok(())
    }

    #[cfg(any(feature = "qa-fixtures", feature = "native-login-trial"))]
    pub(crate) fn report_failure(&self, sanitized: &'static str) {
        self.1
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_or_insert(sanitized);
    }

    fn result(&self) -> Result<(), String> {
        match *self.1.lock().unwrap_or_else(|e| e.into_inner()) {
            None => Ok(()),
            Some(message) => Err(message.to_owned()),
        }
    }

    pub fn finish(&self, budget: std::time::Duration) -> Result<(), String> {
        let start = std::time::Instant::now();
        loop {
            let mut slot = self.0.lock().unwrap_or_else(|e| e.into_inner());
            match slot.as_ref() {
                None => return self.result(),
                Some(h) if h.is_finished() => {
                    slot.take()
                        .unwrap()
                        .join()
                        .map_err(|_| "offline worker panicked".to_owned())?;
                    return self.result();
                }
                _ => {}
            }
            drop(slot);
            if start.elapsed() >= budget {
                return Err("offline profile cleanup timed out; closing the process".into());
            }
            std::thread::sleep(
                (budget - start.elapsed().min(budget)).min(std::time::Duration::from_millis(10)),
            );
        }
    }
}
#[cfg(all(test, feature = "qa-fixtures"))]
#[test]
fn registered_worker_can_report_path_free_cleanup_failure() {
    let cleanup = Cleanup::default();
    let worker_status = cleanup.clone();
    let worker = std::thread::spawn(move || {
        worker_status.report_failure("isolated fixture cleanup failed");
    });
    cleanup.register(worker).unwrap();
    assert_eq!(
        cleanup
            .finish(std::time::Duration::from_secs(2))
            .unwrap_err(),
        "isolated fixture cleanup failed"
    );
}

impl Bridge {
    pub fn open(ctx: eframe::egui::Context, cleanup: Cleanup, demo_voice: bool) -> Self {
        Self::open_with_output(ctx, cleanup, demo_voice, AuditionOutput::SelectedDevice)
    }

    pub fn open_installed(ctx: eframe::egui::Context, cleanup: Cleanup) -> Self {
        loading::Source::new(loading::Mode::Installed, None, cleanup).start(ctx)
    }

    pub fn open_portable(ctx: eframe::egui::Context, cleanup: Cleanup, parent: PathBuf) -> Self {
        loading::Source::new(
            loading::Mode::Portable(Default::default()),
            Some(parent),
            cleanup,
        )
        .start(ctx)
    }

    pub fn open_account(
        ctx: eframe::egui::Context,
        cleanup: Cleanup,
        parent: Option<PathBuf>,
    ) -> Self {
        loading::Source::new(loading::Mode::Account, parent, cleanup).start(ctx)
    }

    pub fn open_saved(
        ctx: eframe::egui::Context,
        cleanup: Cleanup,
        parent: Option<PathBuf>,
    ) -> Self {
        loading::Source::new(loading::Mode::Offline, parent, cleanup).start(ctx)
    }

    pub(crate) fn open_with_output(
        ctx: eframe::egui::Context,
        cleanup: Cleanup,
        demo_voice: bool,
        output: AuditionOutput,
    ) -> Self {
        Self::open_worker(
            ctx,
            cleanup,
            demo_voice,
            output,
            false,
            OfflinePreview::open,
        )
    }

    pub(crate) fn open_worker<P: Into<Arc<OfflinePreview>>>(
        ctx: eframe::egui::Context,
        cleanup: Cleanup,
        demo_voice: bool,
        output: AuditionOutput,
        account: bool,
        open: impl FnOnce() -> Result<P, String> + Send + 'static,
    ) -> Self {
        Self::worker_with_entry(
            ctx,
            cleanup,
            demo_voice,
            output,
            account,
            open,
            |runtime, controller, entry, cancel| {
                runtime.block_on(controller.receive_room(entry, cancel))
            },
        )
    }

    #[cfg(any(all(test, feature = "qa-fixtures"), feature = "qa-resident"))]
    pub(crate) fn memory_worker(
        ctx: eframe::egui::Context,
        cleanup: Cleanup,
        output: AuditionOutput,
        profile: Arc<OfflinePreview>,
        scheduler: danmakuvoice_engine::scheduler::SchedulerHandle,
        dials: mpsc::UnboundedSender<danmakuvoice_engine::bilibili::FixtureDial>,
    ) -> Self {
        let AuditionOutput::Memory(writer) = &output else {
            panic!("injected room requires memory output");
        };
        let clock = writer.progress_reader();
        let mut bridge = Self::worker_with_entry(
            ctx,
            cleanup,
            false,
            output,
            false,
            move || Ok(profile),
            move |runtime, controller, entry, cancel| {
                runtime
                    .block_on(controller.receive_memory_room(
                        entry,
                        cancel,
                        scheduler.clone(),
                        dials.clone(),
                    ))
                    .map(|(updates, notice)| (updates.with_memory_clock(clock.clone()), notice))
            },
        );
        bridge.login = Some(crate::native_login_trial_host::NativeLoginTrialHost::saved().0);
        bridge
    }

    fn worker_with_entry<P: Into<Arc<OfflinePreview>>>(
        ctx: eframe::egui::Context,
        cleanup: Cleanup,
        demo_voice: bool,
        output: AuditionOutput,
        account: bool,
        open: impl FnOnce() -> Result<P, String> + Send + 'static,
        enter: impl Fn(
            &tokio::runtime::Runtime,
            &OfflinePreview,
            danmakuvoice::NativeRoomRequest,
            &CancellationToken,
        ) -> Result<(danmakuvoice::NativeRoomUpdates, Option<String>), String>
        + Send
        + 'static,
    ) -> Self {
        #[cfg(not(feature = "qa-fixtures"))]
        debug_assert!(!demo_voice);
        let (tx, mut rx) = mpsc::channel(1);
        let (version_row, mut updates) = crate::version_row::VersionRow::new();
        let result = Arc::new(Mutex::new(None));
        let out = result.clone();
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let closing = stop.clone();
        let (login, login_worker) = account
            .then(crate::native_login_trial_host::NativeLoginTrialHost::saved)
            .unzip();
        let account_changed = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let changed = account_changed.clone();
        let output_source = Arc::new(std::sync::OnceLock::new());
        let output_handle = output_source.clone();
        let (root_visible, visibility) = tokio::sync::watch::channel(RoomDisplay::default());
        let (observe, observations) = mpsc::channel(1);
        let observe_account = account;
        #[cfg(feature = "qa-resident")]
        let observe_account = observe_account || crate::resident::using_owner_peer();
        let worker = std::thread::spawn(move || {
            let send = |v| {
                *out.lock().unwrap_or_else(|e| e.into_inner()) = Some(v);
                ctx.request_repaint_of(ViewportId::ROOT);
            };
            let runtime = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(v) => v,
                Err(e) => {
                    send(Reply::View(Err(e.to_string())));
                    return;
                }
            };
            let controller = match open() {
                Ok(v) => v.into(),
                Err(e) => {
                    send(Reply::View(Err(e)));
                    return;
                }
            };
            if let Some(source) = controller.native_overlay_source() {
                runtime.spawn(crate::overlay_settings::wake_output(
                    ctx.clone(),
                    source.clone(),
                ));
                let _ = output_handle.set(source);
            }
            let overlay_feed = if account {
                runtime.block_on(controller.start_native_overlay())
            } else {
                None
            };
            let initial = || {
                #[cfg(feature = "qa-fixtures")]
                if demo_voice {
                    controller.seed_viewer_fixture()?;
                    return runtime.block_on(controller.ensure_demo_preset());
                }
                controller.snapshot_since(None)
            };
            match initial().and_then(View::read) {
                Ok(v) => send(Reply::View(Ok(v))),
                Err(e) => {
                    send(Reply::View(Err(e)));
                    return;
                }
            }
            let owner_task = observe_account.then(|| {
                runtime.spawn(owner::run(
                    observations,
                    controller.clone(),
                    ctx.clone(),
                    visibility.clone(),
                ))
            });
            let update_task = runtime.spawn({
                let controller = controller.clone();
                let wake = ctx.clone();
                async move {
                    let checker = danmakuvoice::updates::UpdateChecker::default();
                    while let Some((action, reply)) = updates.recv().await {
                        let _ = reply.send(controller.native_update(&checker, action).await);
                        wake.request_repaint_of(ViewportId::ROOT);
                    }
                }
            });
            let login_task = login_worker.map(|worker| {
                let wake = ctx.clone();
                let notify = ctx.clone();
                runtime.spawn(worker.run(
                    controller.clone(),
                    move || wake.request_repaint_of(ViewportId::ROOT),
                    move || {
                        changed.store(true, std::sync::atomic::Ordering::Release);
                        notify.request_repaint_of(ViewportId::ROOT);
                    },
                ))
            });
            // The metadata sent to the GUI neither owns nor extends this lease.
            let output = Arc::new(output);
            #[cfg(test)]
            let mut backup_lease = None;
            #[cfg(all(test, windows))]
            let run_value = std::cell::RefCell::new(None);
            let mut room_task: Option<tokio::task::JoinHandle<()>> = None;
            // Keep the controller runtime polling while the window awaits user input.
            while let Some(action) = runtime.block_on(rx.recv()) {
                // Disconnect drains the one accepted operation in a saved profile.
                // Auditions have their own cancellation token on window close.
                if closing.load(std::sync::atomic::Ordering::Acquire)
                    && !controller.is_saved_profile()
                {
                    break;
                }
                match action {
                    Command::ViewerModeration(req) => {
                        let result = runtime.block_on(controller.moderate_viewer(
                            &req.target,
                            req.action,
                            req.room,
                        ));
                        let _ = req.reply.send(result);
                        send(Reply::ViewerModeration);
                    }
                    #[cfg(test)]
                    Command::RuntimeHandle(out) => {
                        out.send(runtime.handle().clone()).unwrap();
                    }
                    Command::LakeAudition(request, revision, text, cancel, tx) => {
                        let controller = controller.clone();
                        let output = output.clone();
                        let wake = ctx.clone();
                        runtime.spawn(async move {
                            let result = controller
                                .audition_lake_with_text(
                                    request,
                                    revision,
                                    text.as_deref(),
                                    &output,
                                    cancel,
                                )
                                .await;
                            let _ = tx.send(result);
                            wake.request_repaint_of(ViewportId::ROOT);
                        });
                    }
                    Command::Audition(request, cancel) => send(Reply::Audition(
                        runtime.block_on(controller.audition_asset(request, &output, cancel)),
                    )),
                    Command::Console(host, scope, action) => {
                        let result = runtime.block_on(controller.console_action(scope, action));
                        send(Reply::Console(
                            host,
                            scope,
                            result,
                            controller.snapshot_since(None).and_then(View::read),
                        ));
                    }
                    Command::Diagnostics => {
                        send(Reply::Diagnostics(controller.diagnostics_report()))
                    }
                    Command::ClearProfile(revision) => send(Reply::View(
                        runtime
                            .block_on(controller.clear_reviewed_profile(revision))
                            .and_then(View::read),
                    )),
                    #[cfg(windows)]
                    Command::Startup(revision, change) => {
                        #[cfg(not(test))]
                        let result = controller.native_startup(revision, change);
                        #[cfg(test)]
                        let result = controller.native_startup_with(
                            revision,
                            change,
                            || Ok(PathBuf::from(r"C:\synthetic\native.exe")),
                            || Ok(run_value.borrow().clone()),
                            |line| {
                                run_value.replace(line);
                                Ok(())
                            },
                        );
                        send(Reply::Startup(result))
                    }
                    Command::ExportBackup(path) => send(Reply::Backup(
                        runtime
                            .block_on(controller.export_configuration_to(&path))
                            .map(|size_bytes| BackupReceipt { path, size_bytes }),
                    )),
                    #[cfg(test)]
                    Command::Backup => send(Reply::Backup(retain_backup(
                        &mut backup_lease,
                        runtime.block_on(controller.export_configuration_preview()),
                    ))),
                    Command::PrepareRestore(revision, path) => send(Reply::RestorePrepared(
                        runtime
                            .block_on(controller.prepare_restore(revision, &path))
                            .map(Box::new),
                    )),
                    Command::PrepareLegacy(revision, path) => send(Reply::RestorePrepared(
                        runtime
                            .block_on(controller.prepare_legacy_import(revision, &path))
                            .map(Box::new),
                    )),
                    Command::ApplyRestore(prepared) => send(Reply::Restored(
                        runtime
                            .block_on(controller.restore_prepared(*prepared))
                            .and_then(View::read),
                    )),
                    Command::Preset(id, edit) => {
                        let (receipt, view) = match runtime
                            .block_on(async {
                                match id {
                                    Some(id) => controller.edit_saved_preset(&id, edit).await,
                                    None => controller.edit_demo_preset(edit).await,
                                }
                            })
                            .and_then(View::read)
                        {
                            Ok(view) => (Ok(()), Some(view)),
                            Err(e) => (
                                Err(e),
                                controller.snapshot_since(None).and_then(View::read).ok(),
                            ),
                        };
                        send(Reply::Preset { receipt, view });
                    }
                    Command::Overlay(revision, action) => {
                        let window = matches!(
                            &action,
                            danmakuvoice::preview_obs::OverlayAction::AddWindow(_)
                        );
                        let result = runtime.block_on(controller.overlay_action(revision, action));
                        if window {
                            let receipt = result.as_ref().map_err(Clone::clone).and_then(|data| {
                                data["result"]["scene"]
                                    .as_str()
                                    .map(str::to_owned)
                                    .ok_or_else(|| "[DV-OB20]".to_owned())
                            });
                            let snapshot = result.or_else(|_| controller.snapshot_since(None));
                            send(Reply::WindowSource(snapshot.and_then(View::read), receipt));
                            continue;
                        }
                        let error = result.as_ref().err().cloned();
                        let snapshot = result.or_else(|_| controller.snapshot_since(None));
                        send(Reply::Overlay(snapshot.and_then(View::read), error));
                    }
                    Command::ObsControl(request) => {
                        let revision = request.revision;
                        let result = runtime.block_on(controller.run_obs_control(request));
                        // A read-only probe and a password change both update
                        // OBS state without bumping the configuration revision.
                        let updated = controller.snapshot_since(None).and_then(View::read).ok();
                        send(Reply::ObsControl(
                            crate::obs_settings::Receipt { revision, result },
                            updated,
                        ))
                    }
                    Command::Obs(edit) => send(Reply::View(
                        runtime
                            .block_on(controller.edit_obs_settings(edit))
                            .and_then(View::read),
                    )),
                    Command::ViewerCard(edit) => {
                        let result = runtime
                            .block_on(controller.edit_viewer_card(edit))
                            .and_then(View::read);
                        let receipt = result.as_ref().map(|_| ()).map_err(Clone::clone);
                        let view = result
                            .or_else(|_| controller.snapshot_since(None).and_then(View::read));
                        send(Reply::ViewerCard { receipt, view });
                    }
                    Command::LoadDotsReference(revision, id) => {
                        let result = controller.dots_reference(revision, &id);
                        send(Reply::DotsReference {
                            id,
                            result,
                            view: None,
                        });
                    }
                    Command::SaveDotsReference(source, path, text) => {
                        let id = source.id().to_owned();
                        let saved = runtime
                            .block_on(controller.update_dots_reference(source, path, text))
                            .and_then(View::read);
                        let (result, view) = match saved {
                            Ok(view) => (controller.dots_reference(view.revision, &id), Some(view)),
                            Err(err) => (
                                Err(err),
                                controller.snapshot_since(None).and_then(View::read).ok(),
                            ),
                        };
                        send(Reply::DotsReference { id, result, view });
                    }
                    Command::LoadModelReference(revision, id) => {
                        let result = controller.saved_model_reference(revision, &id);
                        send(Reply::ModelReference(id, revision, result))
                    }
                    Command::SelectModel(revision, id, pair) => {
                        let result = controller.select_model(revision, &id, pair);
                        send(Reply::SelectedModel(id, revision, result))
                    }
                    Command::SaveModel(edit) => send(Reply::SavedModel(
                        runtime
                            .block_on(controller.save_model_voice(*edit))
                            .and_then(View::read),
                    )),
                    Command::Fish(revision, request, cancel, host) => {
                        let result = runtime
                            .block_on(async {
                                tokio::select! {
                                    biased;
                                    _ = cancel => Err("已取消".to_owned()),
                                    result = controller.fish_request(revision, request) => result,
                                }
                            })
                            .and_then(|(view, title)| Ok((View::read(view)?, title)));
                        send(match host {
                            FishHost::Form => Reply::Fish(result),
                            FishHost::Picker => Reply::View(result.map(|(view, _)| view)),
                        });
                    }
                    Command::ScanModels(revision, id) => send(Reply::Models(
                        revision,
                        controller.scan_models(revision, &id),
                    )),
                    Command::AddDots(edit) => send(Reply::AddedDots(
                        runtime
                            .block_on(controller.add_dots_voice(edit))
                            .and_then(View::read),
                    )),
                    Command::Service(rev, kind, id, action) => send(Reply::View(
                        runtime
                            .block_on(controller.control_local_service(rev, kind, &id, action))
                            .and_then(View::read),
                    )),
                    Command::LocalDirectory(revision, kind, path) => send(Reply::View(
                        runtime
                            .block_on(controller.save_local_directory(revision, kind, path))
                            .and_then(View::read),
                    )),
                    Command::AddCatalog(revision, connection, voice) => send(Reply::View(
                        runtime
                            .block_on(controller.add_doubao_catalog_voice(
                                revision,
                                &connection,
                                &voice,
                            ))
                            .and_then(View::read),
                    )),
                    Command::EditConnection(revision, id, name, timeout) => send(Reply::View(
                        runtime
                            .block_on(
                                controller.edit_saved_connection(revision, &id, &name, timeout),
                            )
                            .and_then(View::read),
                    )),
                    Command::AddConnection(revision, kind) => send(Reply::View(
                        runtime
                            .block_on(controller.add_local_connection(revision, kind))
                            .and_then(View::read),
                    )),
                    Command::RemovePreset(revision, id) => send(Reply::View(
                        runtime
                            .block_on(controller.remove_saved_preset(revision, &id))
                            .and_then(View::read),
                    )),
                    Command::DefaultPreset(edit) => send(Reply::View(
                        runtime
                            .block_on(controller.select_default_preset(edit))
                            .and_then(View::read),
                    )),
                    Command::Reading(edit) => send(Reply::View(
                        runtime
                            .block_on(controller.edit_reading(edit))
                            .and_then(View::read),
                    )),
                    Command::RuleSample(request) => send(Reply::RuleSample(
                        runtime.block_on(controller.preview_saved_rule_sample(request)),
                    )),
                    Command::Rules(change) => {
                        let undo = matches!(change, RuleChange::Undo(_));
                        send(Reply::Rules(
                            runtime.block_on(controller.change_rules(change)).and_then(
                                |(s, receipt)| {
                                    let view = View::read(s)?;
                                    let result = match receipt {
                                        Some(receipt) => RuleReceipt::Saved(receipt),
                                        None if undo => RuleReceipt::Undone(view.revision),
                                        None => RuleReceipt::NoChange,
                                    };
                                    Ok((view, result))
                                },
                            ),
                        ));
                    }
                    Command::Setting(a) => send(Reply::View(
                        runtime.block_on(controller.apply(a)).and_then(View::read),
                    )),
                    Command::EnterRoom(entry, cancel, trigger) => {
                        let result = enter(&runtime, &controller, entry, &cancel).map(
                            |(mut updates, failure)| {
                                if let Some(task) = room_task.take() {
                                    task.abort();
                                }
                                let (tx, rx) =
                                    tokio::sync::watch::channel(Arc::new(updates.frame()));
                                let wake = ctx.clone();
                                let audience = runtime.block_on(updates.audience_feed());
                                room_task = Some(runtime.spawn(forward_room_updates(
                                    updates,
                                    tx,
                                    audience.clone(),
                                    visibility.clone(),
                                    wake,
                                )));
                                (
                                    RoomSubscription {
                                        frames: rx,
                                        audience,
                                    },
                                    failure,
                                )
                            },
                        );
                        match entry {
                            danmakuvoice::NativeRoomRequest::Enter(_) => {
                                send(Reply::RoomStarted(result.map(|(sub, _)| sub), trigger))
                            }
                            danmakuvoice::NativeRoomRequest::Edit { session, .. } => {
                                let retired = controller
                                    .current_account_session()
                                    .is_ok_and(|current| current != Some(session));
                                if retired
                                    && result.is_err()
                                    && let Some(task) = room_task.take()
                                {
                                    task.abort();
                                }
                                send(Reply::RoomEdited {
                                    previous: session,
                                    retired,
                                    reception: result,
                                    view: controller.snapshot_since(None).and_then(View::read),
                                });
                            }
                        }
                    }
                    Command::StopRoom(session) => {
                        let result = runtime.block_on(controller.stop_account_session(session));
                        if result.is_ok()
                            && let Some(task) = room_task.take()
                        {
                            task.abort();
                        }
                        send(Reply::RoomStopped(
                            session,
                            result
                                .and_then(|_| controller.snapshot_since(None))
                                .and_then(View::read),
                        ));
                    }
                    Command::RoomNumber { revision, number } => send(Reply::SavedRoomNumber(
                        runtime
                            .block_on(controller.edit_room_number(revision, number))
                            .and_then(View::read),
                    )),
                    Command::Logout(reviewed) => {
                        let result = runtime.block_on(controller.logout_account(reviewed));
                        // Stopping the receiver can succeed before a SQLite write fails.
                        let retired = reviewed.session.filter(|s| {
                            controller
                                .current_account_session()
                                .is_ok_and(|current| current != Some(*s))
                        });
                        if retired.is_some()
                            && let Some(task) = room_task.take()
                        {
                            task.abort();
                        }
                        send(Reply::LoggedOut {
                            retired,
                            signed_out: result.is_ok(),
                            view: result
                                .and_then(|_| controller.snapshot_since(None))
                                .and_then(View::read),
                        });
                    }
                    Command::Chat(scope, action) => {
                        let result = runtime
                            .block_on(controller.account_chat(scope, action))
                            .map(|_| ());
                        send(Reply::Chat(
                            scope,
                            result,
                            controller.snapshot_since(None).and_then(View::read),
                        ));
                    }
                    Command::DoubaoQr(request) => {
                        let profile = controller.clone();
                        let wake = ctx.clone();
                        runtime.spawn(async move {
                            request.run(profile, &wake).await;
                        });
                    }
                    Command::ResumeDoubao(revision) => send(Reply::View(
                        runtime
                            .block_on(controller.resume_doubao(revision))
                            .and_then(View::read),
                    )),
                    Command::Refresh => send(Reply::View(
                        controller.snapshot_since(None).and_then(View::read),
                    )),
                    Command::History(h) => send(Reply::History(h.execute(&controller))),
                };
            }
            update_task.abort();
            if let Some(task) = owner_task {
                task.abort();
            }
            if let Some(task) = overlay_feed {
                task.abort();
                let _ = runtime.block_on(task);
            }
            if let Some(task) = room_task {
                task.abort();
                let _ = runtime.block_on(controller.stop_account_room());
            }
            runtime.block_on(controller.close_native_services());
            if let Some(task) = login_task {
                runtime.block_on(task).expect("saved account worker failed");
            }
        });
        *cleanup.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(worker);
        let mut bridge = Self::connected(version_row, tx, login, account_changed, result, stop);
        bridge.output_source = output_source;
        bridge.root_visible = Some(root_visible);
        bridge.owner.tx = observe_account.then_some(observe);
        bridge
    }

    fn connected(
        version_row: crate::version_row::VersionRow,
        tx: mpsc::Sender<Command>,
        login: Option<crate::native_login_trial_host::NativeLoginTrialHost>,
        account_changed: Arc<std::sync::atomic::AtomicBool>,
        result: Arc<Mutex<Option<Reply>>>,
        stop: Arc<std::sync::atomic::AtomicBool>,
    ) -> Self {
        Self {
            source: None,
            version_row,
            tx: Some(tx),
            login,
            room_cancel: None,
            room_frames: None,
            room_edit: None,
            room_qr: None,
            logout_review: None,
            advanced_review: None,
            rule_receipt: RuleReceipt::NoChange,
            saving_rules: false,
            rejected_rule: None,
            advanced_editor_generation: 0,
            clear_review: None,
            chat: Default::default(),
            audience: None,
            room: None,
            entered: false,
            account_changed,
            result,
            stop,
            service_poll: std::time::Instant::now(),
            pending: true,
            doubao_scan: Default::default(),
            audition_cancel: None,
            lake_reply: None,
            lake_cancel: None,
            viewer_playback: None,
            lake_result: None,
            audition_result: None,
            view: None,
            error: None,
            history_reply: None,
            backup_reply: None,
            forget_console: None,
            lake_editor: None,
            console_pane: Default::default(),
            overlay_pane: Default::default(),
            output_source: Default::default(),
            root_visible: None,
            owner: Default::default(),
            picker_requested: false,
            picker_queue: false,
            obs_reply: None,
            diagnostics: Default::default(),
            restore_reply: None,
            #[cfg(windows)]
            startup: None,
            preset_reply: None,
            model_reference: None,
            selected_model: None,
            saved_model: None,
            fish: None,
            recovery: None,
            models: None,
            dots_reply: None,
            reference_reply: None,
            alias_reply: None,
        }
    }
    pub(crate) fn enter_room(&mut self, entry: danmakuvoice::NativeRoomEntry) {
        self.request_room(entry, RoomTrigger::User);
    }
    pub(crate) fn resume_room(&mut self, entry: danmakuvoice::NativeRoomEntry) {
        self.request_room(entry, RoomTrigger::Startup);
    }
    fn request_room(&mut self, entry: danmakuvoice::NativeRoomEntry, trigger: RoomTrigger) {
        if self.pending || self.login.is_none() || self.room_cancel.is_some() || self.room.is_some()
        {
            return;
        }
        let token = CancellationToken::new();
        self.queue_change(Command::EnterRoom(
            danmakuvoice::NativeRoomRequest::Enter(entry),
            token.clone(),
            trigger,
        ));
        if self.pending {
            self.room_cancel = Some(token);
        }
    }
    fn subscribe_room(&mut self, mut room: RoomSubscription) {
        self.picker_queue = false;
        self.room = Some(room.frames.borrow_and_update().clone());
        self.room_frames = Some(room.frames);
        self.audience = room.audience;
    }

    pub(crate) fn stop_room(&mut self) {
        if let Some(room) = &self.room {
            self.queue_change(Command::StopRoom(room.session));
        }
    }
    pub fn control_local_service(
        &mut self,
        revision: u64,
        kind: danmakuvoice::preview_presets::LocalServiceKind,
        id: String,
        action: danmakuvoice::preview_presets::LocalServiceAction,
    ) {
        self.queue_change(Command::Service(revision, kind, id, action));
    }
    pub fn refresh_services(&mut self, ctx: &eframe::egui::Context) {
        if !self
            .view
            .as_ref()
            .is_some_and(|v| v.voices.service_starting())
        {
            return;
        }
        let interval = std::time::Duration::from_millis(500);
        ctx.request_repaint_after(interval);
        if !self.pending && self.service_poll.elapsed() >= interval {
            self.service_poll = std::time::Instant::now();
            self.queue_change(Command::Refresh);
        }
    }
    pub(crate) fn show_picker_queue(&mut self, open: bool) {
        if self.picker_requested != open {
            self.picker_requested = open;
            if open {
                self.picker_queue = false;
            }
            if let Some(tx) = &self.root_visible {
                tx.send_modify(|display| display.picker = open);
            }
        }
    }

    pub(crate) fn refresh_room(&mut self) {
        if let Some(rx) = &mut self.room_frames
            && rx.borrow().has_changed()
        {
            self.room = Some(rx.borrow_and_update().clone());
        }
        if let (Some(view), Some(room)) = (&mut self.view, &self.room) {
            view.history.update_complete_stats(&room.history);
        }
    }
    pub fn close_console(&mut self) {
        if self.console_pane.is_open() {
            self.forget_console = self
                .view
                .as_ref()
                .map(|v| v.console.scope)
                .filter(|s| s.room.is_some());
            self.console_pane.close();
        }
        self.flush_console_close();
    }
    fn flush_console_close(&mut self) {
        if !self.pending
            && let Some(scope) = self.forget_console.take()
        {
            self.queue_change(Command::Console(
                ConsoleHost::Settings,
                scope,
                danmakuvoice::native_console::ConsoleAction::Forget,
            ));
        }
    }
    pub(crate) fn refresh_account(&mut self) {
        if self
            .account_changed
            .load(std::sync::atomic::Ordering::Acquire)
        {
            self.lake_editor = None;
            self.console_pane.close();
        }
        self.flush_console_close();
        if !self.pending
            && self
                .account_changed
                .swap(false, std::sync::atomic::Ordering::AcqRel)
        {
            self.queue_change(Command::Refresh);
        }
    }

    pub fn receive(&mut self) -> Option<View> {
        let reply = self.take_reply()?;
        self.apply_reply(reply)
    }

    fn take_reply(&self) -> Option<Reply> {
        self.result.lock().unwrap_or_else(|e| e.into_inner()).take()
    }

    /// Classify the exact receipt consumed in this pass, separately from old
    /// notices still displayed by other pages.
    pub(super) fn receive_for_exit(&mut self) -> bool {
        let Some(reply) = self.take_reply() else {
            return false;
        };
        let failed = matches!(
            &reply,
            Reply::View(Err(_))
                | Reply::RoomEdited {
                    reception: Err(_) | Ok((_, Some(_))),
                    ..
                }
                | Reply::RoomEdited { view: Err(_), .. }
                | Reply::SavedRoomNumber(Err(_))
                | Reply::Fish(Err(_))
                | Reply::LoggedOut { view: Err(_), .. }
                | Reply::SavedModel(Err(_))
                | Reply::Rules(Err(_))
                | Reply::Restored(Err(_))
                | Reply::AddedDots(Err(_))
                | Reply::Backup(Err(_))
                | Reply::DotsReference { result: Err(_), .. }
                | Reply::Preset {
                    receipt: Err(_),
                    ..
                }
                | Reply::ViewerCard {
                    receipt: Err(_),
                    ..
                }
        );
        self.apply_reply(reply);
        failed
    }

    fn apply_reply(&mut self, v: Reply) -> Option<View> {
        if let Reply::RoomEdited { previous, .. } = &v
            && self.room.as_ref().map(|r| r.session) != Some(*previous)
        {
            return None;
        }
        self.pending = false;
        self.saving_rules = false;
        let v = match v {
            Reply::Fish(result) => {
                let current = self
                    .fish
                    .as_mut()
                    .and_then(|form| form.request.take())
                    .is_some_and(|(_, scope, connection, revision)| {
                        self.view.as_ref().is_some_and(|view| {
                            view.console.scope == scope
                                && view.voices.fish_connection == connection
                                && view.revision == revision
                        })
                    });
                if !current {
                    if result.is_ok() {
                        self.queue_change(Command::Refresh);
                    }
                    return None;
                }
                match result {
                    Ok((view, title)) => {
                        if let Some(form) = &mut self.fish
                            && form.binding.as_ref().is_none_or(|(scope, connection)| {
                                *scope == view.console.scope
                                    && (connection.is_none()
                                        || *connection == view.voices.fish_connection)
                            })
                        {
                            form.binding =
                                Some((view.console.scope, view.voices.fish_connection.clone()));
                            form.settle(view.revision, title);
                        }
                        Ok(view)
                    }
                    Err(err) => {
                        if let Some(form) = &mut self.fish {
                            form.failed = true;
                            form.saved = false;
                            form.notice = err.clone();
                        }
                        Err(err)
                    }
                }
            }
            #[cfg(windows)]
            Reply::Startup(result) => {
                self.startup = Some(result);
                return None;
            }
            Reply::Chat(scope, result, view) => {
                let current = view
                    .as_ref()
                    .ok()
                    .and_then(|v| v.chat.as_ref())
                    .map(|c| c.scope);
                self.chat.settle(scope, current, result);
                view
            }
            Reply::ViewerModeration => return None,
            Reply::Audition(result) => {
                self.audition_cancel = None;
                self.audition_result = Some(result);
                return None;
            }
            Reply::Console(host, scope, result, view) => {
                let account_changed = self
                    .account_changed
                    .swap(false, std::sync::atomic::Ordering::AcqRel);
                if account_changed {
                    self.console_pane.close();
                    self.lake_editor = None;
                }
                if account_changed || self.view.as_ref().is_none_or(|v| v.console.scope != scope) {
                    // Never install the snapshot bundled with an obsolete receipt.
                    self.queue_change(Command::Refresh);
                    return None;
                }
                match host {
                    ConsoleHost::Settings => {
                        if let Ok(v) = &view {
                            self.console_pane.settle(scope, &v.console, result);
                        }
                    }
                    ConsoleHost::Lake => {
                        let current = view
                            .as_ref()
                            .ok()
                            .map(|v| &v.console)
                            .or_else(|| self.view.as_ref().map(|v| &v.console));
                        if let (Some(editor), Some(current)) = (&mut self.lake_editor, current) {
                            let outcome = result
                                .and_then(|_| view.as_ref().map(|_| ()).map_err(Clone::clone));
                            if editor.settle(scope, current, outcome) {
                                self.lake_editor = None;
                            }
                        }
                    }
                }
                view
            }
            Reply::WindowSource(view, receipt) => {
                self.overlay_pane.window_receipt(receipt);
                view
            }
            Reply::Overlay(view, error) => {
                self.overlay_pane.error = error;
                view
            }
            Reply::ObsControl(receipt, updated) => {
                if let (Some(current), Some(updated)) = (self.view.as_mut(), updated)
                    && current.revision == receipt.revision
                    && updated.revision == receipt.revision
                    && updated.obs_settings == current.obs_settings
                {
                    current.obs_has_password = updated.obs_has_password;
                    current.overlay = updated.overlay;
                }
                self.obs_reply = Some(receipt);
                return None;
            }
            Reply::Diagnostics(report) => {
                self.diagnostics.receive(report);
                return None;
            }
            Reply::RuleSample(outcome) => {
                match outcome {
                    Ok(sample) => {
                        if let Some(view) = self.view.as_mut()
                            && view.revision == sample.request.revision
                        {
                            view.rule_toggles.sample = Some(Arc::new(sample));
                        }
                    }
                    Err(err) => self.error = Some(err),
                }
                return None;
            }
            Reply::ViewerCard { receipt, view } => {
                self.alias_reply = Some(receipt);
                view
            }
            Reply::DotsReference { id, result, view } => {
                self.reference_reply = Some((id, result));
                Ok(view?)
            }
            Reply::ModelReference(id, revision, result) => {
                self.model_reference = Some((id, revision, result));
                return None;
            }
            Reply::SelectedModel(id, revision, result) => {
                self.selected_model = Some((id, revision, result));
                return None;
            }
            Reply::SavedModel(view) => {
                self.saved_model = Some(view.as_ref().map(|_| ()).map_err(Clone::clone));
                view
            }
            Reply::Models(revision, result) => {
                self.models = Some((revision, result));
                return None;
            }
            Reply::AddedDots(view) => {
                self.dots_reply = Some(view.as_ref().map(|_| ()).map_err(Clone::clone));
                view
            }
            Reply::SavedRoomNumber(result) => {
                if let Err(error) = &result
                    && let Some(view) = self.view.clone()
                {
                    self.settle_room_edit(&view, Some(error), false);
                } else {
                    self.room_edit = None;
                }
                result
            }
            Reply::RoomEdited {
                previous: _,
                retired,
                reception,
                view,
            } => {
                let canceled = self.room_cancel.take().is_some_and(|c| c.is_cancelled());

                if retired {
                    self.room = None;
                    self.room_frames = None;
                    self.audience = None;
                }
                let error = match reception {
                    Ok((room, error)) => {
                        self.subscribe_room(room);
                        if canceled {
                            self.stop_room();
                        }
                        error
                    }
                    Err(error) => Some(error),
                };
                let view = match view {
                    Ok(view) => *view,
                    Err(e) => {
                        self.room_edit = None;
                        self.error = Some(e);
                        self.account_changed
                            .store(true, std::sync::atomic::Ordering::Release);
                        return None;
                    }
                };
                self.settle_room_edit(&view, error.as_deref(), canceled);
                self.error = error;
                self.view = Some(view.clone());
                return Some(view);
            }
            Reply::RoomStarted(result, trigger) => {
                let canceled = self.room_cancel.take().is_some_and(|c| c.is_cancelled());
                match result {
                    Ok(room) => {
                        self.subscribe_room(room);
                        if canceled {
                            self.stop_room();
                        } else {
                            // A background connection must not dismiss a drawer opened meanwhile.
                            self.entered = trigger == RoomTrigger::User;
                        }
                        self.error = None;
                    }
                    Err(error) => self.error = Some(error),
                }
                self.account_changed
                    .store(true, std::sync::atomic::Ordering::Release);
                return None;
            }
            Reply::RoomStopped(session, result) => {
                if self
                    .room
                    .as_ref()
                    .is_none_or(|room| room.session != session)
                {
                    return None;
                }
                if result.is_ok() {
                    self.room = None;
                    self.room_frames = None;
                    self.audience = None;
                }
                result
            }
            Reply::LoggedOut {
                signed_out,
                retired,
                view,
            } => {
                if retired.is_some() && self.room.as_ref().map(|r| r.session) == retired {
                    self.room = None;
                    self.room_frames = None;
                    self.audience = None;
                }
                if signed_out {
                    if let Some(login) = &self.login {
                        login.dismiss();
                    }
                    if view.is_err() {
                        self.view = None;
                        self.account_changed
                            .store(true, std::sync::atomic::Ordering::Release);
                    }
                }
                view
            }
            Reply::Rules(result) => result
                .inspect_err(|err| self.rejected_rule = Some((err.clone(), false)))
                .map(|(view, receipt)| {
                    if matches!(&receipt, RuleReceipt::Saved(r) if r.area() == RuleArea::Reset) {
                        self.advanced_editor_generation =
                            self.advanced_editor_generation.wrapping_add(1);
                    }
                    if !matches!(receipt, RuleReceipt::NoChange) {
                        self.rule_receipt = receipt;
                    }
                    view
                }),
            Reply::View(v) => v,
            Reply::Backup(receipt) => {
                self.backup_reply = Some(receipt);
                return None;
            }
            Reply::RestorePrepared(prepared) => {
                self.restore_reply = Some(RestoreReply::Prepared(prepared));
                return None;
            }
            Reply::Restored(Err(error)) => {
                // The restore pane localizes the reason and omits file details.
                // Do not also print a raw database or file error in the header.
                self.restore_reply = Some(RestoreReply::Applied(Err(error)));
                return None;
            }
            Reply::Restored(Ok(view)) => {
                self.restore_reply = Some(RestoreReply::Applied(Ok(())));
                Ok(view)
            }
            Reply::Preset { receipt, view } => {
                self.preset_reply = Some(receipt);
                return view.map(|v| {
                    let v = *v;
                    self.view = Some(v.clone());
                    v
                });
            }
            Reply::History(r) => {
                self.history_reply = Some(r);
                return None;
            }
        };
        match v {
            Ok(v) => {
                let v = *v;
                self.rejected_rule = None;
                if match &self.rule_receipt {
                    RuleReceipt::Saved(receipt) => receipt.revision() != v.revision,
                    RuleReceipt::Undone(revision) => *revision != v.revision,
                    RuleReceipt::NoChange => false,
                } {
                    self.rule_receipt = RuleReceipt::NoChange;
                }
                #[cfg(windows)]
                if self
                    .view
                    .as_ref()
                    .is_some_and(|old| old.revision != v.revision)
                {
                    self.startup = None;
                }
                self.view = Some(v.clone());
                self.error = None;
                Some(v)
            }
            Err(e) => {
                self.error = Some(e);
                None
            }
        }
    }
    #[cfg(test)]
    fn submit_backup(&mut self) -> bool {
        self.queue_backup(Command::Backup)
    }

    pub fn export_backup(&mut self, path: PathBuf) -> bool {
        self.queue_backup(Command::ExportBackup(path))
    }

    fn queue_backup(&mut self, command: Command) -> bool {
        if self.pending || self.view.is_none() || self.backup_reply.is_some() {
            return false;
        }
        if self
            .tx
            .as_ref()
            .is_some_and(|tx| tx.try_send(command).is_ok())
        {
            self.pending = true;
            true
        } else {
            false
        }
    }
    pub fn submit_diagnostics(&mut self) {
        if self.view.is_some() && !self.pending {
            self.queue_change(Command::Diagnostics);
            if self.pending {
                self.diagnostics.requested();
            }
        }
    }

    pub fn rule_failure(&self) -> bool {
        self.rejected_rule
            .as_ref()
            .is_some_and(|(e, _)| self.error.as_ref() == Some(e))
    }

    /// Draw the receipt in the fixed header. Never move the row beneath a
    /// pressed pointer or scroll the user away from the edited control.
    pub fn rule_status(&mut self, ui: &mut eframe::egui::Ui, english: bool) -> bool {
        use eframe::egui::{self, Align2, FontId, Rect, vec2};
        let tr = |zh, en| if english { en } else { zh };
        let ink = crate::settings_ui::Ink::new(ui);
        let end = ui.available_rect_before_wrap().right_top() + vec2(-34., 20.);
        let draft = crate::rule_toggles::first_draft(ui);
        let mut undo = None;
        if let Some((error, was_editing)) = &mut self.rejected_rule {
            if draft.is_some() {
                *was_editing = true;
            } else if *was_editing {
                if self.error.as_ref() == Some(error) {
                    self.error = None;
                }
                self.rejected_rule = None;
            }
        }
        let hidden = draft.and_then(|_| crate::rule_toggles::hidden_draft(ui));
        let label = if self.saving_rules {
            tr("正在保存…", "Saving…")
        } else if hidden.is_some() {
            tr("返回草稿", "Review draft")
        } else if draft.is_some() {
            return false;
        } else {
            match &self.rule_receipt {
                RuleReceipt::Undone(_) => tr("已撤销", "Undone"),
                RuleReceipt::Saved(receipt) => {
                    undo = Some(receipt.clone());
                    tr("已保存", "Saved")
                }
                RuleReceipt::NoChange => return false,
            }
        };
        let active = !self.pending && (draft.is_some() || undo.is_some());
        let undo_label = tr("撤销", "Undo");
        let width = if undo.is_some() { 56. } else { 102. };
        let area = Rect::from_center_size(end - vec2(width * 0.5, 0.), vec2(width, 32.));
        let mut color = ink.secondary;
        if active {
            let response = ui.interact(
                area,
                ui.make_persistent_id(("rules-action", draft.is_some())),
                egui::Sense::click(),
            );
            let action = if undo.is_some() { undo_label } else { label };
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), action)
            });
            let hint = match undo.as_deref().map(RuleUndo::area) {
                Some(RuleArea::Events) => tr("撤销上次消息筛选修改", "Undo the last filter edit"),
                Some(RuleArea::Template) => tr("撤销上次文案修改", "Undo the last template edit"),
                Some(RuleArea::Group) => tr("撤销上次连送修改", "Undo the last gift grouping edit"),
                Some(RuleArea::Sounds) => tr("撤销上次关键词修改", "Undo the last keyword edit"),
                Some(RuleArea::Reset) => tr("撤销恢复默认播报规则", "Undo resetting speech rules"),
                None => tr(
                    "先保存或取消未完成的修改",
                    "Save or discard your draft first",
                ),
            };
            let r = response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(hint);
            if r.hovered() || undo.is_some() {
                ui.painter().rect_filled(area, 16., ink.wash);
            }
            ink.focus(ui, area, &r);
            color = ink.accent;
            if r.clicked() {
                if let Some(field) = hidden {
                    field.show(ui);
                } else if let Some(undo) = &undo {
                    self.queue_change(Command::Rules(RuleChange::Undo(undo.clone())));
                }
            }
        }
        if undo.is_some() {
            ui.painter().text(
                area.left_center() - vec2(9., 0.),
                Align2::RIGHT_CENTER,
                label,
                FontId::proportional(12.),
                ink.live,
            );
        }
        ui.painter().text(
            area.center(),
            Align2::CENTER_CENTER,
            if undo.is_some() { undo_label } else { label },
            FontId::proportional(13.),
            color,
        );
        true
    }

    pub fn advanced_reset_footer(&mut self, ui: &mut eframe::egui::Ui, english: bool) {
        use eframe::egui;
        let tr = |zh, en| if english { en } else { zh };
        let Some(view) = &self.view else { return };
        let label = tr("恢复默认播报规则", "Reset speech rules");
        let dirty = crate::rule_toggles::first_draft(ui).is_some();
        let ink = crate::settings_ui::Ink::new(ui);
        let scope = tr("保留声音和观众读法", "Keep voices and readings");
        let footer = ui
            .horizontal(|ui| {
                let text = egui::RichText::new(label).size(13.).color(ink.secondary);
                let w = if english { 166. } else { 160. };
                ui.add_space(((ui.available_width() - w) * 0.5).max(0.));
                let r = ui
                    .add_enabled_ui(!self.pending && !dirty, |ui| {
                        ui.add_sized(
                            [w, 34.],
                            egui::Button::new(text)
                                .frame_when_inactive(false)
                                .corner_radius(17.),
                        )
                    })
                    .inner;
                r.ctx
                    .accesskit_node_builder(r.id, |n| n.set_description(scope));
                r.on_hover_text(scope)
            })
            .inner;
        if footer.clicked() {
            self.advanced_review = Some(view.revision);
        }
        let Some(revision) = self.advanced_review else {
            return;
        };
        if revision != view.revision || self.pending || dirty {
            self.advanced_review = None;
            return;
        }
        let night = ui.visuals().dark_mode;
        let surface = if night {
            egui::Color32::from_rgb(32, 30, 46)
        } else {
            egui::Color32::from_rgb(250, 248, 252)
        };
        let frame = egui::Frame::popup(ui.style())
            .inner_margin(28)
            .corner_radius(26)
            .fill(surface);
        let modal = egui::Modal::new("advanced-reset".into()).frame(frame).show(ui.ctx(), |ui| {
            crate::settings_ui::apply(ui);
            ui.set_width(352.);
            ui.heading(tr("恢复播报规则的默认值？", "Reset speech rules?"));
            ui.add_space(10.);
            ui.label(tr("播报消息、模板、关键词音效和礼物合并会恢复默认。声音和记住的读法会保留。",
                "Reset message types, templates, keyword sounds and gift merging. Voices and saved readings are kept."));
            ui.add_space(22.);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let primary = crate::settings_ui::Ink::new(ui).primary(label);
                let confirm = ui.add_sized([156., 40.], primary);
                let cancel = ui.add_sized([96., 40.], egui::Button::new(tr("取消", "Cancel")).corner_radius(20));
                if footer.clicked() { cancel.request_focus(); }
                (cancel.clicked(), confirm.clicked())
            }).inner
        });
        let escape = modal.is_top_modal
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        if escape || modal.inner.0 {
            self.advanced_review = None;
            footer.request_focus();
        } else if modal.inner.1 {
            self.advanced_review = None;
            footer.request_focus();
            self.queue_change(Command::Rules(RuleChange::Reset(revision)));
        }
    }

    pub fn profile_clear_control(&mut self, ui: &mut eframe::egui::Ui, english: bool) {
        let tr = |zh, en| if english { en } else { zh };
        let Some(view) = &self.view else { return };
        if self.clear_review.is_some() {
            if let Some(revision) = crate::clear_review::show(
                ui,
                english,
                &mut self.clear_review,
                view.revision,
                self.pending,
            ) {
                self.diagnostics.close();
                self.queue_change(Command::ClearProfile(revision));
            }
        } else if ui
            .add_enabled(
                !self.pending,
                eframe::egui::Button::new(
                    eframe::egui::RichText::new(tr(
                        "清除当前档案数据",
                        "Clear current profile data",
                    ))
                    .color(crate::settings_ui::Ink::new(ui).rose),
                ),
            )
            .clicked()
        {
            ui.data_mut(|d| d.insert_temp("open-profile-clear".into(), true));
            self.clear_review = Some(view.revision);
        }
    }

    pub fn submit_history(&mut self, h: crate::history::HistoryRead) {
        if self.pending || self.view.is_none() {
            self.history_reply = Some(h.fail("请等待当前操作".into()));
            return;
        }
        if let Some(tx) = &self.tx {
            match tx.try_send(Command::History(h)) {
                Ok(()) => self.pending = true,
                Err(
                    mpsc::error::TrySendError::Closed(Command::History(h))
                    | mpsc::error::TrySendError::Full(Command::History(h)),
                ) => self.history_reply = Some(h.fail("历史暂不可用".into())),
                Err(_) => unreachable!(),
            }
        } else {
            self.history_reply = Some(h.fail("控制器已关闭".into()));
        }
    }

    pub fn prepare_restore(&mut self, revision: u64, path: PathBuf) -> bool {
        if self.pending {
            return false;
        }
        self.queue_change(Command::PrepareRestore(revision, path));
        self.pending
    }

    pub fn prepare_legacy(&mut self, revision: u64, path: PathBuf) -> bool {
        if self.pending {
            return false;
        }
        self.queue_change(Command::PrepareLegacy(revision, path));
        self.pending
    }

    pub fn apply_restore(&mut self, prepared: Box<PreparedRestore>) -> bool {
        if self.pending {
            return false;
        }
        self.queue_change(Command::ApplyRestore(prepared));
        self.pending
    }
    #[cfg(feature = "qa-fixtures")]
    pub fn submit_preset(&mut self, edit: danmakuvoice::preview_presets::PresetEdit) -> bool {
        if self.view.as_ref().is_none_or(|v| v.demo_preset.is_none()) {
            return false;
        }
        self.queue_preset(None, edit)
    }

    pub fn edit_saved_preset(
        &mut self,
        id: &str,
        edit: danmakuvoice::preview_presets::PresetEdit,
    ) -> bool {
        if self
            .view
            .as_ref()
            .and_then(|v| v.voices.fields(id))
            .is_none()
        {
            return false;
        }
        self.queue_preset(Some(id.to_owned()), edit)
    }

    fn queue_preset(
        &mut self,
        id: Option<String>,
        edit: danmakuvoice::preview_presets::PresetEdit,
    ) -> bool {
        if self.pending {
            return false;
        }
        if self
            .tx
            .as_ref()
            .is_some_and(|tx| tx.try_send(Command::Preset(id, edit)).is_ok())
        {
            self.pending = true;
            true
        } else {
            false
        }
    }
    pub fn edit_reading(&mut self, edit: danmakuvoice::preview_readings::ReadingEdit) {
        self.queue_change(Command::Reading(edit));
    }
    pub fn toggle_lake_editor(&mut self) {
        if self.lake_editor.take().is_some() || self.pending {
            return;
        }
        let Some(view) = &self.view else { return };
        let scope = view.console.scope;
        self.lake_editor = Some(LakeEditor::new(&view.console));
        if scope.room.is_none() {
            self.queue_change(Command::Console(
                ConsoleHost::Lake,
                scope,
                danmakuvoice::native_console::ConsoleAction::Refresh,
            ));
        }
    }
    pub fn show_lake_editor(&mut self, ui: &mut eframe::egui::Ui) {
        let (Some(editor), Some(view)) = (&mut self.lake_editor, &self.view) else {
            return;
        };
        let (close, action) = editor.show(ui, &view.console, !self.pending, view.english);
        if close {
            self.lake_editor = None;
        } else if let Some(action) = action {
            self.queue_change(Command::Console(
                ConsoleHost::Lake,
                view.console.scope,
                action,
            ));
        }
    }
    pub fn show_console(&mut self, ui: &mut eframe::egui::Ui) -> bool {
        let Some(view) = &self.view else { return false };
        if self.login.is_none() {
            return false;
        }
        let was_open = self.console_pane.is_open();
        let (open, action) = self
            .console_pane
            .show(ui, &view.console, !self.pending, view.english);
        if was_open && !self.console_pane.is_open() {
            self.forget_console = Some(view.console.scope).filter(|s| s.room.is_some());
            self.flush_console_close();
            return true;
        }
        if let Some(action) = action {
            self.queue_change(Command::Console(
                ConsoleHost::Settings,
                view.console.scope,
                action,
            ));
        }
        open
    }
    pub fn show_chat(
        &mut self,
        ui: &mut eframe::egui::Ui,
        english: bool,
        night: bool,
        motion: bool,
    ) {
        let Some(view) = self.view.as_ref().and_then(|v| v.chat.as_ref()) else {
            return;
        };
        if let Some(action) = self
            .chat
            .show(ui, view, english, !self.pending, night, motion)
        {
            let scope = view.scope;
            self.queue_change(Command::Chat(scope, action));
            if !self.pending {
                self.chat
                    .settle(scope, Some(scope), Err("发送请求未送达".into()));
            }
        }
    }

    pub(crate) fn output_window(&self, ctx: &eframe::egui::Context) {
        if let (Some(source), Some(view)) = (self.output_source.get(), &self.view) {
            view.overlay.output_window(ctx, source, view.english);
        }
    }

    pub(crate) fn overlay_open(&self) -> bool {
        self.output_source
            .get()
            .is_some_and(|source| source.is_open())
    }

    pub fn show_overlay(&mut self, ui: &mut eframe::egui::Ui) -> bool {
        let Some(view) = &self.view else { return false };
        let (open, action) =
            self.overlay_pane
                .show(ui, view, !self.pending, self.output_source.get());
        if let Some(action) = action {
            let window = matches!(
                &action,
                danmakuvoice::preview_obs::OverlayAction::AddWindow(_)
            );
            self.queue_change(Command::Overlay(view.revision, action));
            if window && !self.pending {
                self.overlay_pane.window_receipt(Err("[DV-OB20]".into()));
            }
        }
        open
    }
    pub fn show_obs(
        &mut self,
        pane: &mut crate::obs_settings::ObsPane,
        ui: &mut eframe::egui::Ui,
        english: bool,
    ) {
        let Some(view) = &self.view else { return };
        match pane.panel(
            ui,
            view,
            english,
            !self.pending,
            self.login.is_some(),
            self.obs_reply.take(),
        ) {
            Some(crate::obs_settings::PaneAction::Save(edit)) => self.save_obs(edit),
            Some(crate::obs_settings::PaneAction::Control(request)) => {
                self.queue_change(Command::ObsControl(request))
            }
            None => {}
        }
    }
    pub fn save_obs(&mut self, edit: danmakuvoice::preview_obs::ObsSettingsEdit) {
        self.queue_change(Command::Obs(edit));
    }

    pub fn edit_viewer_card(
        &mut self,
        edit: danmakuvoice::preview_bindings::ViewerCardEdit,
    ) -> bool {
        if self.pending {
            return false;
        }
        self.queue_change(Command::ViewerCard(edit));
        self.pending
    }
    pub fn moderate_viewer(&mut self, request: crate::viewer_moderation::Request) {
        self.queue_change(Command::ViewerModeration(request));
    }
    pub fn load_dots_reference(&mut self, revision: u64, id: String) -> bool {
        if self.pending {
            return false;
        }
        self.queue_change(Command::LoadDotsReference(revision, id));
        self.pending
    }
    pub fn save_dots_reference(
        &mut self,
        source: DotsReference,
        path: PathBuf,
        text: String,
    ) -> bool {
        if self.pending {
            return false;
        }
        self.queue_change(Command::SaveDotsReference(source, path, text));
        self.pending
    }

    pub fn add_dots_voice(&mut self, edit: danmakuvoice::preview_presets::NewDotsVoice) -> bool {
        if self.pending {
            return false;
        }
        self.queue_change(Command::AddDots(edit));
        self.pending
    }
    pub fn load_model_reference(&mut self, revision: u64, id: String) {
        self.queue_change(Command::LoadModelReference(revision, id));
    }
    pub fn select_model(&mut self, revision: u64, id: &str, pair: ModelPair) {
        self.queue_change(Command::SelectModel(revision, id.into(), pair));
    }
    pub fn save_model(&mut self, edit: ModelVoice) {
        self.queue_change(Command::SaveModel(Box::new(edit)));
    }
    pub fn scan_models(&mut self, revision: u64, connection: &str) {
        if !self.pending {
            self.models = None;
            self.queue_change(Command::ScanModels(revision, connection.into()));
        }
    }
    pub fn choose_local_directory(
        &mut self,
        revision: u64,
        kind: danmakuvoice::preview_presets::LocalServiceKind,
        choose: impl FnOnce() -> Result<Option<PathBuf>, String>,
    ) {
        if self.pending {
            return;
        }
        match choose() {
            Ok(Some(path)) => {
                self.queue_change(Command::LocalDirectory(revision, kind, Some(path)))
            }
            Ok(None) => {}
            Err(error) => self.error = Some(error),
        }
    }

    pub fn clear_local_directory(
        &mut self,
        revision: u64,
        kind: danmakuvoice::preview_presets::LocalServiceKind,
    ) {
        self.queue_change(Command::LocalDirectory(revision, kind, None));
    }

    pub fn edit_saved_connection(&mut self, revision: u64, id: String, name: String, timeout: u64) {
        self.queue_change(Command::EditConnection(revision, id, name, timeout));
    }

    pub fn add_catalog(&mut self, revision: u64, connection: String, voice: String) {
        self.queue_change(Command::AddCatalog(revision, connection, voice));
    }

    pub fn add_local_connection(
        &mut self,
        revision: u64,
        kind: danmakuvoice::preview_presets::LocalServiceKind,
    ) {
        self.queue_change(Command::AddConnection(revision, kind));
    }

    pub fn remove_saved_preset(&mut self, revision: u64, id: &str) {
        self.queue_change(Command::RemovePreset(revision, id.into()));
    }

    pub fn select_default_preset(
        &mut self,
        edit: danmakuvoice::preview_presets::DefaultPresetEdit,
    ) {
        self.queue_change(Command::DefaultPreset(edit));
    }
    pub fn edit_rule_toggle(
        &mut self,
        edit: impl Into<crate::rule_toggles::RulePaneAction>,
        choose: impl FnOnce() -> Result<Option<PathBuf>, String>,
    ) {
        use crate::rule_toggles::{RulePaneAction, SoundAction};
        use danmakuvoice::preview_sounds::{SoundChange, SoundEdit};
        if self.pending {
            return;
        }
        let edit = edit.into();
        if matches!(edit, RulePaneAction::Sound(_)) {
            self.audition_result = None;
        }
        self.queue_change(match edit {
            RulePaneAction::Edit(e) => Command::Rules(RuleChange::Panel(e)),
            RulePaneAction::Sample(r) => Command::RuleSample(r),
            RulePaneAction::Sound(SoundAction::Audition(request)) => {
                let cancel = CancellationToken::new();
                self.queue_change(Command::Audition(request, cancel.clone()));
                if self.pending {
                    self.audition_cancel = Some(cancel);
                }
                return;
            }
            RulePaneAction::Sound(SoundAction::Edit(e)) => Command::Rules(RuleChange::Sound(e)),
            RulePaneAction::Sound(SoundAction::ChooseFile { revision, replace }) => {
                let source = match choose() {
                    Ok(Some(source)) => source,
                    Ok(None) => return,
                    Err(error) => {
                        self.error = Some(error);
                        return;
                    }
                };
                let change = match replace {
                    Some(id) => SoundChange::Replace { id, source },
                    None => SoundChange::Import(source),
                };
                Command::Rules(RuleChange::Sound(SoundEdit { revision, change }))
            }
        });
    }
    pub(crate) fn poll_doubao(&mut self, ctx: &eframe::egui::Context) {
        if self.doubao_scan.poll(ctx) {
            self.account_changed
                .store(true, std::sync::atomic::Ordering::Release);
        }
    }

    pub(crate) fn begin_doubao(&mut self, revision: u64, web: bool) {
        if self.pending || self.doubao_scan.active() {
            return;
        }
        let request = self.doubao_scan.start(revision, web);
        if let Some(tx) = &self.tx {
            let _ = tx.try_send(Command::DoubaoQr(request));
        }
    }

    pub fn resume_doubao(&mut self, revision: u64) {
        self.queue_change(Command::ResumeDoubao(revision));
    }

    pub fn audition_lake(&mut self, target: LakeAudition, revision: u64) {
        self.audition_lake_with_text(target, revision, None);
    }

    pub fn audition_lake_with_text(
        &mut self,
        target: LakeAudition,
        revision: u64,
        sample: Option<&str>,
    ) {
        if self.lake_cancel.is_some() || self.pending {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let cancel = CancellationToken::new();
        self.viewer_playback = match &target {
            LakeAudition::Viewer { session, origin } => Some((session.clone(), *origin)),
            _ => None,
        };
        self.lake_result = None;
        if self.tx.as_ref().is_some_and(|q| {
            q.try_send(Command::LakeAudition(
                target,
                revision,
                sample.filter(|s| !s.trim().is_empty()).map(str::to_owned),
                cancel.clone(),
                tx,
            ))
            .is_ok()
        }) {
            self.lake_reply = Some(rx);
            self.lake_cancel = Some(cancel);
        } else {
            self.lake_result = Some(Err("试听请求未送达 / Preview request not accepted".into()));
        }
    }

    pub fn poll_lake_audition(&mut self) {
        use std::sync::mpsc::TryRecvError;
        let Some(rx) = &self.lake_reply else { return };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("试听已中断 / Preview interrupted".into()),
        };
        self.lake_reply = None;
        self.lake_cancel = None;
        if result.is_err() {
            // A provider rejection may have changed the runtime pause status.
            self.account_changed
                .store(true, std::sync::atomic::Ordering::Release);
        }
        self.lake_result = Some(result);
    }
    pub fn submit(&mut self, a: PreviewAction) {
        self.queue_change(Command::Setting(a));
    }
    pub fn fish_request(&mut self, revision: u64, request: danmakuvoice::native_fish::Request) {
        if self.pending {
            return;
        }
        let (Some(form), Some(view)) = (&mut self.fish, &self.view) else {
            return;
        };
        let (send, cancel) = tokio::sync::oneshot::channel();
        form.saving_voice = matches!(&request, danmakuvoice::native_fish::Request::Save(..));
        form.request = Some((
            send,
            view.console.scope,
            view.voices.fish_connection.clone(),
            view.revision,
        ));
        self.queue_change(Command::Fish(revision, request, cancel, FishHost::Form));
        if !self.pending
            && let Some(form) = &mut self.fish
        {
            form.request.take();
        }
    }

    #[cfg(windows)]
    pub fn startup_control(&mut self, ui: &mut eframe::egui::Ui, english: bool) {
        let tr = |zh, en| if english { en } else { zh };
        let label = tr("开机时启动", "Start at Windows sign-in");
        if self.login.is_none() {
            crate::settings::startup_switch(ui, label, false, false);
            return;
        }
        let Some(view) = &self.view else { return };
        let revision = view.revision;
        match &self.startup {
            None => {
                ui.weak(format!("{label} …"));
                if !self.pending {
                    self.queue_change(Command::Startup(revision, None));
                }
            }
            Some(Err(reason)) => {
                ui.label(reason);
                if ui
                    .add_enabled(
                        !self.pending,
                        eframe::egui::Button::new(tr("重新读取启动设置", "Retry startup setting")),
                    )
                    .clicked()
                {
                    self.startup = None;
                }
            }
            Some(Ok(receipt)) => {
                if crate::settings::startup_switch(ui, label, receipt.enabled(), !self.pending) {
                    let change = self.startup.take().and_then(Result::ok);
                    self.queue_change(Command::Startup(revision, change));
                }
            }
        }
    }
    fn queue_change(&mut self, a: Command) {
        if self.pending || (self.view.is_none() && !matches!(a, Command::Refresh)) {
            return;
        }
        if matches!(a, Command::Console(..)) {
            self.owner.manual_action();
        }
        let rules = matches!(a, Command::Rules(_));
        if self.tx.as_ref().is_some_and(|tx| tx.try_send(a).is_ok()) {
            self.saving_rules = rules;
            self.pending = true;
        } else {
            self.error = Some("离线控制器已关闭".into());
        }
    }
}
impl Drop for Bridge {
    fn drop(&mut self) {
        if let Some(output) = self.output_source.get() {
            output.set_open(false);
        }
        if let Some(cancel) = &self.lake_cancel {
            cancel.cancel();
        }
        if let Some(cancel) = &self.audition_cancel {
            cancel.cancel();
        }
        self.stop.store(true, std::sync::atomic::Ordering::Release);
        if let Some(token) = self.room_cancel.take() {
            token.cancel();
        }
        drop(self.login.take());
        drop(self.tx.take());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "qa-fixtures")]
    #[test]
    fn c12_fish() {
        use danmakuvoice_engine::{audio::AudioWriter, storage::DataStore};
        use std::io::{Read, Write};
        let profile = tempfile::tempdir().unwrap();
        let path = profile.path().to_owned();
        let server = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = server.local_addr().unwrap().port();
        let model = "0123456789abcdef0123456789abcdef";
        let samples = [-32768i16, -1024, 0, 8192, 32767];
        let (arrived, waiting) = std::sync::mpsc::channel();
        let http = std::thread::spawn(move || {
            for (index, expected) in [
                "GET /wallet/self/api-credit",
                "GET /wallet/self/api-credit",
                "GET /model/",
                "POST /v1/tts",
                "GET /model/",
            ]
            .iter()
            .enumerate()
            {
                let (mut socket, _) = server.accept().unwrap();
                let mut header = Vec::new();
                while !header.ends_with(b"\r\n\r\n") {
                    let mut byte = [0];
                    socket.read_exact(&mut byte).unwrap();
                    header.push(byte[0]);
                }
                let header = String::from_utf8(header).unwrap();
                assert!(header.starts_with(expected));
                let len = header
                    .lines()
                    .find_map(|line| {
                        line.to_lowercase()
                            .strip_prefix("content-length: ")?
                            .parse::<usize>()
                            .ok()
                    })
                    .unwrap_or(0);
                let mut body = vec![0; len];
                socket.read_exact(&mut body).unwrap();
                let key = "synthetic-only-test-key-012345";
                let hits: Vec<_> = header.lines().filter(|line| line.contains(key)).collect();
                assert_eq!(hits.len(), 1);
                assert_eq!(
                    hits[0].to_ascii_lowercase(),
                    format!("authorization: bearer {key}")
                );
                assert!(!body.windows(key.len()).any(|part| part == key.as_bytes()));
                if index == 4 {
                    arrived.send(()).unwrap();
                    socket
                        .set_read_timeout(Some(std::time::Duration::from_secs(3)))
                        .unwrap();
                    match socket.read(&mut [0]) {
                        Ok(0) => (),
                        Err(err) if err.kind() == std::io::ErrorKind::ConnectionReset => (),
                        other => panic!("cancel did not close mock HTTP: {other:?}"),
                    }
                    break;
                }
                let (status, mime, data) = match index {
                    0 => ("401 Unauthorized", "application/json", vec![]),
                    1 => ("200 OK", "application/json", b"{}".to_vec()),
                    2 => {
                        assert!(header.starts_with(&format!("GET /model/{model} ")));
                        (
                            "200 OK",
                            "application/json",
                            br#"{"title":"Server title"}"#.to_vec(),
                        )
                    }
                    _ => {
                        assert_eq!(
                            {
                                let request: serde_json::Value =
                                    serde_json::from_slice(&body).unwrap();
                                assert!(
                                    header
                                        .lines()
                                        .any(|line| line.eq_ignore_ascii_case("model: s2-pro"))
                                );
                                assert_eq!(request["latency"], "low");
                                assert_eq!(request["temperature"], 0.25);
                                assert_eq!(request["top_p"], 0.5);
                                assert_eq!(request["prosody"]["volume"], -4.0);
                                request["reference_id"].clone()
                            },
                            model
                        );
                        (
                            "200 OK",
                            "audio/pcm",
                            samples.iter().flat_map(|v| v.to_le_bytes()).collect(),
                        )
                    }
                };
                write!(socket,"HTTP/1.1 {status}\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",data.len()).unwrap();
                socket.write_all(&data).unwrap();
            }
        });
        let ctx = egui::Context::default();
        let writer = AudioWriter::memory_fixture(44100, 256);
        let mut bridge = Bridge::open_worker(
            ctx.clone(),
            Cleanup::default(),
            false,
            AuditionOutput::Memory(writer.clone()),
            false,
            move || OfflinePreview::open_fish_fixture(profile, port),
        );
        await_reply(&mut bridge);
        let view = bridge.view.as_ref().unwrap();
        assert!(matches!(
            click_voice(&ctx, "Fish Audio · API Key", view),
            Some(crate::voices::VoiceAction::Fish)
        ));
        bridge.fish = Some(crate::fish_form::Form {
            revision: view.revision,
            model: model.into(),
            name: "My draft".into(),
            ..Default::default()
        });
        let submit = |bridge: &mut Bridge, label: &str| {
            let view = bridge.view.as_ref().unwrap();
            let form = bridge.fish.as_mut().unwrap();
            let req = click(&ctx, label, |ui| {
                form.show(
                    ui,
                    view.voices.fish_connection.as_deref(),
                    view.revision,
                    false,
                    true,
                )
            });
            if let Some(req) = req {
                bridge.fish_request(view.revision, req);
                await_reply(bridge);
            }
        };
        for valid in [false, true] {
            bridge.fish.as_mut().unwrap().key = "synthetic-only-test-key-012345".into();
            submit(&mut bridge, "Verify key");
            assert_eq!(bridge.error.is_none(), valid);
            assert_eq!(
                bridge
                    .view
                    .as_ref()
                    .unwrap()
                    .voices
                    .fish_connection
                    .is_some(),
                valid
            );
        }
        submit(&mut bridge, "Look up model");
        assert_eq!(bridge.fish.as_ref().unwrap().notice, "Server title");
        assert_eq!(bridge.fish.as_ref().unwrap().name, "My draft");
        submit(&mut bridge, "Preview draft");
        let (connection, model) = bridge.fish.as_mut().unwrap().preview.take().unwrap();
        let revision = bridge.view.as_ref().unwrap().revision;
        let settings = serde_json::from_value(serde_json::json!({"model":"s2-pro","latency":"low","temperature":0.25,"top_p":0.5,"volume_db":-4.0,"streaming":true})).unwrap();
        DataStore::open(&path)
            .unwrap()
            .save_fish_audio_settings(&connection, &settings)
            .unwrap();
        bridge.audition_lake(
            LakeAudition::FishDraft {
                connection,
                model: model.clone(),
            },
            revision,
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(12);
        let mut actual = Vec::new();
        while bridge.lake_cancel.is_some() {
            let mut chunk = vec![0.; writer.queued_samples()];
            if !chunk.is_empty() {
                writer.fill_fixture_output(&mut chunk);
                actual.extend(chunk);
            }
            bridge.poll_lake_audition();
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert_eq!(bridge.lake_result, Some(Ok(())));
        assert_eq!(actual, samples.map(|sample| f32::from(sample) / 32768.));
        let store = DataStore::open(path).unwrap();
        assert!(!store.presets().unwrap().iter().any(|v| v.voice_id == model));
        submit(&mut bridge, "Save voice");
        assert!(!bridge.fish.as_ref().unwrap().has_draft());
        assert!(
            store
                .presets()
                .unwrap()
                .iter()
                .any(|v| v.name == "My draft" && v.voice_id == model)
        );
        bridge.fish_request(
            revision,
            danmakuvoice::native_fish::Request::Save("missing".into(), model, "stale".into()),
        );
        await_reply(&mut bridge);
        assert!(bridge.error.as_ref().unwrap().contains("更新"));
        let view = bridge.view.as_ref().unwrap();
        let revision = view.revision;
        let connection = view.voices.fish_connection.clone().unwrap();
        let request = danmakuvoice::native_fish::Request::Lookup(
            connection.clone(),
            "0123456789abcdef0123456789abcdef".into(),
        );
        bridge.fish_request(revision, request);
        waiting
            .recv_timeout(std::time::Duration::from_secs(3))
            .unwrap();
        let form = bridge.fish.as_mut().unwrap();
        assert!(
            click(&ctx, "保存声音", |ui| form.show(
                ui,
                Some(&connection),
                revision,
                true,
                false
            ))
            .is_none()
        );
        click(&ctx, "取消请求", |ui| {
            form.show(ui, Some(&connection), revision, true, false)
        });
        assert!(form.request.is_none());
        bridge.fish = Some(crate::fish_form::Form {
            revision,
            name: "new draft".into(),
            ..Default::default()
        });
        await_reply(&mut bridge);
        let form = bridge.fish.as_ref().unwrap();
        assert!(!form.failed && form.notice.is_empty() && form.name == "new draft");
        http.join().unwrap();
        for change_room in [true, false] {
            let original = bridge.view.clone().unwrap();
            let (sender, _cancel) = tokio::sync::oneshot::channel();
            bridge.fish.as_mut().unwrap().request = Some((
                sender,
                original.console.scope,
                original.voices.fish_connection.clone(),
                original.revision,
            ));
            let changed = bridge.view.as_mut().unwrap();
            if change_room {
                changed.console.scope.room = Some(123);
            } else {
                changed.voices.fish_connection = Some("replacement".into());
            }
            bridge.apply_reply(Reply::Fish(Ok((
                Box::new(original),
                change_room.then(|| "late".into()),
            ))));
            assert_eq!(bridge.fish.as_ref().unwrap().notice, "");
            assert_eq!(bridge.fish.as_ref().unwrap().name, "new draft");
            await_reply(&mut bridge);
        }
    }

    fn await_reply(bridge: &mut Bridge) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
        while bridge.pending {
            bridge.receive();
            assert!(
                std::time::Instant::now() < deadline,
                "isolated preview did not respond"
            );
            std::thread::sleep(std::time::Duration::from_millis(3));
        }
    }

    use eframe::egui::{self, Event, Modifiers, PointerButton};
    fn click<T>(
        ctx: &egui::Context,
        label: &str,
        draw: impl FnMut(&mut egui::Ui) -> Option<T>,
    ) -> Option<T> {
        click_at_size(ctx, egui::vec2(305., 270.), label, draw)
    }

    /// Real scroll input and hit tests in the original small editor.
    fn click_voice(
        ctx: &egui::Context,
        label: &str,
        view: &View,
    ) -> Option<crate::voices::VoiceAction> {
        let bounds = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(305., 270.));
        ctx.enable_accesskit();
        let draw = |events| {
            let mut action = None;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    events,
                    screen_rect: Some(bounds),
                    ..Default::default()
                },
                |ui| {
                    ui.push_id(("inventory", label), |ui| {
                        crate::settings_ui::apply(ui);
                        action = crate::voices::sheet_body(ui, |ui| {
                            view.voices.ui(ui, true, true, view.speech, view.revision)
                        });
                    });
                },
            );
            out.textures_delta.clear();
            let nodes = &out.platform_output.accesskit_update.as_ref().unwrap().nodes;
            let find = |name: &str| {
                nodes.iter().find_map(|(_,node)|{
                if node.role()!=egui::accesskit::Role::Button || node.label()!=Some(name) || node.is_disabled(){return None}
                let b=node.bounds()?;
                let r=egui::Rect::from_min_max(egui::pos2(b.x0 as f32,b.y0 as f32),egui::pos2(b.x1 as f32,b.y1 as f32));
                if !bounds.contains_rect(r) || r.height()<18. || r.width()<24. {return None}
                out.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if r.intersect(s.clip_rect).contains(t.pos+t.galley.size()*0.5))).then_some(r)
            })
            };
            (find(label), find("Service settings"), action)
        };
        let mut opened = false;
        // First-run service management is folded beneath the primary choice.
        // Use the rendered hit rectangle for both the disclosure and the action.
        for _ in 0..40 {
            let (hit, fold, action) = draw(vec![]);
            assert!(action.is_none());
            let opening = hit.is_none() && !opened;
            if let Some(rect) = hit.or(fold.filter(|_| opening)) {
                let pos = rect.center();
                let press = |pressed| {
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ]
                };
                let (hit, fold, action) = draw(press(true));
                let pressed = if opening { fold } else { hit };
                assert!(action.is_none() && pressed.is_some_and(|r| r.contains(pos)));
                let action = draw(press(false)).2;
                if !opening {
                    return action;
                }
                assert!(action.is_none());
                opened = true;
                for _ in 0..32 {
                    assert!(draw(vec![]).2.is_none());
                }
                continue;
            }
            let (_, _, action) = draw(vec![
                Event::PointerMoved(bounds.center()),
                Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    phase: egui::TouchPhase::Move,
                    delta: egui::vec2(0., -32.),
                    modifiers: Modifiers::NONE,
                },
            ]);
            assert!(action.is_none());
        }
        panic!("Could not reach {label} by scrolling voice settings");
    }

    fn click_at_size<T>(
        ctx: &egui::Context,
        size: egui::Vec2,
        label: &str,
        mut draw: impl FnMut(&mut egui::Ui) -> Option<T>,
    ) -> Option<T> {
        let mut pos = egui::Pos2::ZERO;
        let mut action = None;
        for pressed in [None, Some(true), Some(false)] {
            let events = pressed.map_or_else(Vec::new, |pressed| {
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ]
            });
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    ..Default::default()
                },
                |ui| {
                    if let Some(result) = draw(ui) {
                        action = Some(result);
                    }
                },
            );
            output.textures_delta.clear();
            if pressed.is_none() {
                pos = output
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Text(t) if t.galley.text() == label => {
                            Some(t.pos + t.galley.size() * 0.5)
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("visible control: {label}"));
            }
        }
        action
    }

    #[test]
    fn general_file_dialogs_export_durably_and_restore_only_the_reviewed_configuration() {
        use crate::{backup::BackupPane, settings};
        use serde_json::{Value, json};

        let parent = tempfile::tempdir().unwrap();
        let export = parent.path().join("选中的备份.json");
        let import = parent.path().join("待恢复.json");
        let cleanup = Cleanup::default();
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        fonts.families.insert(
            egui::FontFamily::Name(crate::fonts::ITALIC.into()),
            fonts.families[&egui::FontFamily::Proportional].clone(),
        );
        ctx.set_fonts(fonts);
        let mut bridge =
            Bridge::open_saved(ctx.clone(), cleanup.clone(), Some(parent.path().into()));
        let mut pane = BackupPane::default();
        await_reply(&mut bridge);
        let click_general = |label, bridge: &mut Bridge, pane: &mut BackupPane| {
            click_at_size::<()>(&ctx, egui::vec2(360., 680.), label, |ui| {
                settings::general(
                    ui,
                    bridge,
                    pane,
                    true,
                    660.,
                    || Ok(Some(export.clone())),
                    || Ok(Some(import.clone())),
                );
                None
            });
            assert!(bridge.pending, "{label} should submit a request");
            await_reply(bridge);
        };
        click_general("Export backup", &mut bridge, &mut pane);
        let reply = bridge.backup_reply.take().unwrap().unwrap();
        assert_eq!(reply.path, export);
        pane.finish(Ok(reply));
        let bytes = std::fs::read(&export).unwrap();
        let mut data: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(data["format_version"], 4);
        for key in [
            "credentials",
            "account",
            "live_history",
            "data_dir",
            "assets",
        ] {
            assert!(data.get(key).is_none(), "{key}");
        }
        click_general("Export again", &mut bridge, &mut pane);
        let reply = bridge.backup_reply.take().unwrap();
        assert!(reply.is_err());
        pane.finish(reply);
        assert_eq!(std::fs::read(&export).unwrap(), bytes);

        data["format_version"] = json!(999);
        std::fs::write(&import, data.to_string()).unwrap();
        click_general("Restore from backup", &mut bridge, &mut pane);
        let reply = bridge.restore_reply.take().unwrap();
        assert!(matches!(reply, RestoreReply::Prepared(Err(_))));
        pane.finish_restore(reply);

        data["format_version"] = json!(4);
        data["app_version"] = json!("untrusted fixture version");
        let words = json!([{"from":"fixture","to":"测试"}]);
        data["rules"]["message_words"] = words.clone();
        std::fs::write(&import, data.to_string()).unwrap();
        let revision = bridge.view.as_ref().unwrap().revision;
        click_general("Restore from backup", &mut bridge, &mut pane);
        assert_eq!(bridge.view.as_ref().unwrap().revision, revision);
        pane.finish_restore(bridge.restore_reply.take().unwrap());
        std::fs::write(&import, b"replaced after review").unwrap();
        click_general("Confirm restore", &mut bridge, &mut pane);
        assert!(matches!(
            bridge.restore_reply.take(),
            Some(RestoreReply::Applied(Ok(())))
        ));
        let previous = bridge.error.clone();
        let failure = "synthetic restore error with a private path";
        assert!(
            bridge
                .apply_reply(Reply::Restored(Err(failure.into())))
                .is_none()
        );
        assert_eq!(bridge.error, previous);
        assert!(matches!(
            bridge.restore_reply.take(),
            Some(RestoreReply::Applied(Err(message))) if message == failure
        ));
        drop(bridge);
        cleanup.finish(std::time::Duration::from_secs(3)).unwrap();
        let reopened = OfflinePreview::open_saved(Some(parent.path())).unwrap();
        let snapshot = reopened.snapshot_since(None).unwrap();
        assert_eq!(snapshot["rules"]["message_words"], words);
        assert_eq!(snapshot["app_version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(std::fs::read(&export).unwrap(), bytes);
    }

    #[cfg(windows)]
    #[test]
    fn native_startup_general_reads_and_toggles_injected_run_value() {
        let ctx = egui::Context::default();
        let parent = tempfile::tempdir().unwrap();
        let path = parent.path().to_owned();
        let cleanup = Cleanup::default();
        let mut bridge = Bridge::open_worker(
            ctx.clone(),
            cleanup.clone(),
            false,
            AuditionOutput::SelectedDevice,
            false,
            move || OfflinePreview::open_account_profile(Some(&path)),
        );
        bridge.login = Some(crate::native_login_trial_host::NativeLoginTrialHost::saved().0);
        await_reply(&mut bridge);
        ctx.run_ui(Default::default(), |ui| bridge.startup_control(ui, true))
            .textures_delta
            .clear();
        await_reply(&mut bridge);
        assert!(!bridge.startup.as_ref().unwrap().as_ref().unwrap().enabled());
        for expected in [true, false] {
            click::<()>(&ctx, "Start at Windows sign-in", |ui| {
                bridge.startup_control(ui, true);
                None
            });
            assert!(bridge.pending);
            await_reply(&mut bridge);
            assert_eq!(
                bridge.startup.as_ref().unwrap().as_ref().unwrap().enabled(),
                expected
            );
        }
        drop(bridge);
        cleanup.finish(std::time::Duration::from_secs(3)).unwrap();
    }

    #[test]
    fn summary_click_binds_room_revision_and_voice_and_rejects_stale_controller_settings() {
        use crate::onboarding::{Guide, OnboardingView};
        let ctx = egui::Context::default();
        let parent = tempfile::tempdir().unwrap();
        let cleanup = Cleanup::default();
        let mut bridge =
            Bridge::open_account(ctx.clone(), cleanup.clone(), Some(parent.path().into()));
        await_reply(&mut bridge);
        for speech in [true, false] {
            let data = serde_json::json!({"network_disabled":true,"onboarding_done":false,
                "account":{"user_id":11},"setup":{"mode":"account","uid":11,"room_id":77,"tts_enabled":speech},
                "rules":{"default_preset_id":"sample"}});
            let view = OnboardingView::read(&data, Some("测试音色")).unwrap();
            let mut guide = Guide::resume(&view);
            let login = bridge.login.as_ref().unwrap();
            let revision = bridge.view.as_ref().unwrap().revision;
            if !speech {
                click(&ctx, "暂时只看弹幕", |ui| {
                    guide.show_account(ui, &view, false, login, revision)
                });
            }
            let entry = click(&ctx, "进入直播间", |ui| {
                guide.show_account(ui, &view, false, login, revision)
            })
            .unwrap();
            assert_eq!(
                entry,
                danmakuvoice::NativeRoomEntry {
                    uid: 11,
                    room: 77,
                    revision,
                    speech
                }
            );
            bridge.enter_room(entry);
            assert!(bridge.room_cancel.is_some());
            await_reply(&mut bridge);
            assert!(bridge.error.as_deref().unwrap().contains("重新确认"));
            assert!(!bridge.entered && bridge.room.is_none() && bridge.room_cancel.is_none());
        }
        drop(bridge);
        cleanup.finish(std::time::Duration::from_secs(3)).unwrap();
    }

    #[test]
    fn ordinary_onboarding_reaches_receive_without_a_voice_in_both_languages() {
        use crate::native_login_trial_host::{NativeLoginTrialHost, Phase};
        use crate::onboarding::Guide;
        for english in [false, true] {
            let tr = |zh, en| if english { en } else { zh };
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            let (host, _worker) = NativeLoginTrialHost::saved();
            let snapshot =
                |uid: Option<u64>, room: Option<u64>| {
                    crate::onboarding::OnboardingView::read(&serde_json::json!({
                    "network_disabled":true, "onboarding_done":false,"account":{"user_id":uid},
                    "setup":{"mode":"account","uid":uid,"room_id":room}
                }), None).unwrap()
                };
            let fresh = snapshot(None, None);
            let ready = snapshot(Some(11), Some(77));
            let mut guide = Guide::resume(&fresh);
            let mut press = |label, view: &_| {
                click(&ctx, label, |ui| {
                    guide.show_account(ui, view, english, &host, 9)
                })
            };
            press(tr("开始", "Start"), &fresh);
            press(tr("返回", "Back"), &fresh);
            press(tr("开始", "Start"), &fresh);
            press(tr("继续", "Continue"), &ready);
            press(tr("暂时只看弹幕", "View messages for now"), &ready);
            press(tr("返回", "Back"), &ready);
            let out = ctx.run_ui(Default::default(), |ui| {
                guide.show_account(ui, &ready, english, &host, 9);
            });
            let nodes = out.platform_output.accesskit_update.unwrap().nodes;
            assert!(
                nodes
                    .iter()
                    .any(|(_, node)| node.role() == egui::accesskit::Role::Button
                        && node.label() == Some(tr("暂时只看弹幕", "View messages for now")))
            );
            assert!(nodes.iter().any(|(_, node)| node.value()
                == Some(tr(
                    "尚未选择默认声音，仍可接收弹幕。",
                    "No default voice selected. You can still receive chat."
                ))));
            click(
                &ctx,
                tr("暂时只看弹幕", "View messages for now"),
                |ui| guide.show_account(ui, &ready, english, &host, 9),
            );
            let entry = click(&ctx, tr("进入直播间", "Enter the room"), |ui| {
                guide.show_account(ui, &ready, english, &host, 9)
            })
            .unwrap();
            assert_eq!(
                (entry.uid, entry.room, entry.revision, entry.speech),
                (11, 77, 9, false)
            );
            let configured = crate::onboarding::OnboardingView::read(
                &serde_json::json!({
                    "network_disabled":true,"onboarding_done":false,"account":{"user_id":11},
                    "setup":{"mode":"account","uid":11,"room_id":77,"tts_enabled":false},
                    "rules":{"default_preset_id":"fixture"}
                }),
                Some("Demo"),
            )
            .unwrap();
            click(&ctx, tr("返回", "Back"), |ui| {
                guide.show_account(ui, &configured, english, &host, 10)
            });
            click(&ctx, tr("使用声音：Demo", "Use voice: Demo"), |ui| {
                guide.show_account(ui, &configured, english, &host, 10)
            });
            let entry = click(&ctx, tr("进入直播间", "Enter the room"), |ui| {
                guide.show_account(ui, &configured, english, &host, 10)
            })
            .unwrap();
            assert!(entry.speech);
            assert!(matches!(host.snapshot().phase, Phase::Idle));
        }
    }

    #[test]
    fn saved_account_guide_requests_login_only_on_the_explicit_button() {
        use crate::native_login_trial_host::{NativeLoginTrialHost, Phase};
        let parent = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let cleanup = Cleanup::default();
        let mut bridge =
            Bridge::open_account(ctx.clone(), cleanup.clone(), Some(parent.path().into()));
        await_reply(&mut bridge);
        assert!(matches!(
            bridge.login.as_ref().unwrap().snapshot().phase,
            Phase::Idle
        ));
        // Keep the command receiver unpolled while exercising actual egui buttons.
        let (host, _worker) = NativeLoginTrialHost::saved();
        let view = &bridge.view.as_ref().unwrap().onboarding;
        let mut guide = crate::onboarding::Guide::default();
        let mut press = |label| {
            click::<()>(&ctx, label, |ui| {
                guide.show_account(ui, view, false, &host, 1);
                None
            });
        };
        press("开始");
        assert!(matches!(host.snapshot().phase, Phase::Idle));
        press("开始哔哩哔哩登录");
        assert!(matches!(host.snapshot().phase, Phase::Opening));
        press("返回");
        assert!(matches!(host.snapshot().phase, Phase::Idle));
        drop(bridge);
        cleanup.finish(std::time::Duration::from_secs(3)).unwrap();
        let reopened = OfflinePreview::open_saved(Some(parent.path())).unwrap();
        assert!(reopened.snapshot_since(None).unwrap()["account"]["user_id"].is_null());
    }

    #[test]
    fn saved_profile_landing_click_reopens_lake_and_temporary_failure_can_retry() {
        use crate::onboarding::{Guide, LakeAction};
        let parent = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        for saved in [false, true] {
            let cleanup = Cleanup::default();
            let mut bridge = if saved {
                Bridge::open_saved(ctx.clone(), cleanup.clone(), Some(parent.path().into()))
            } else {
                Bridge::open(ctx.clone(), cleanup.clone(), false)
            };
            await_reply(&mut bridge);
            let mut guide = Guide::default();
            let view = bridge.view.as_ref().unwrap().onboarding.clone();
            assert!(view.needs_welcome());
            let button = "进入湖面，下次直接打开";
            assert!(matches!(
                click(&ctx, button, |ui| guide
                    .open_lake(ui, &view, true, false, false)),
                Some(LakeAction::SaveLanding)
            ));
            bridge.submit(PreviewAction::DismissNativeWelcome);
            assert!(bridge.pending);
            let _ = ctx.run_ui(Default::default(), |ui| {
                assert!(guide.open_lake(ui, &view, true, true, false).is_none())
            });
            await_reply(&mut bridge);
            let after = &bridge.view.as_ref().unwrap().onboarding;
            assert_eq!(after.needs_welcome(), !saved);
            let _ = ctx.run_ui(Default::default(), |ui| {
                assert_eq!(
                    matches!(
                        guide.open_lake(ui, after, true, false, false),
                        Some(LakeAction::Enter)
                    ),
                    saved
                )
            });
            if !saved {
                assert!(bridge.error.is_some());
                assert!(matches!(
                    click(&ctx, button, |ui| guide
                        .open_lake(ui, after, true, false, false)),
                    Some(LakeAction::SaveLanding)
                ));
                assert!(matches!(
                    click(&ctx, "进入湖面", |ui| Guide::default()
                        .open_lake(ui, after, false, false, false)),
                    Some(LakeAction::Enter)
                ));
            }
            drop(bridge);
            cleanup.finish(std::time::Duration::from_secs(2)).unwrap();
        }
        let reopened = OfflinePreview::open_saved(Some(parent.path())).unwrap();
        let state = reopened.snapshot_since(None).unwrap();
        assert_eq!(state["onboarding_done"], false);
        assert!(!View::read(state).unwrap().onboarding.needs_welcome());
    }

    #[test]
    fn idle_saved_window_drives_its_controller_without_a_gui_command() {
        use std::time::Duration;
        let parent = tempfile::tempdir().unwrap();
        let cleanup = Cleanup::default();
        let mut bridge = Bridge::open_saved(
            egui::Context::default(),
            cleanup.clone(),
            Some(parent.path().into()),
        );
        await_reply(&mut bridge);
        assert!(bridge.view.is_some());
        let (handles, handle) = std::sync::mpsc::channel();
        bridge
            .tx
            .as_ref()
            .unwrap()
            .try_send(Command::RuntimeHandle(handles))
            .unwrap();
        let handle = handle.recv_timeout(Duration::from_secs(3)).unwrap();
        let (ack, received) = std::sync::mpsc::channel();
        handle.spawn(async move {
            let _ = ack.send(());
        });
        let delivered = received.recv_timeout(Duration::from_secs(3));
        drop(bridge);
        cleanup.finish(Duration::from_secs(3)).unwrap();
        delivered.expect("idle controller did not poll a ready task");
    }

    #[test]
    fn saved_profile_accepted_write_survives_close_before_worker_receives_it() {
        let parent = tempfile::tempdir().unwrap();
        let path = parent.path().to_owned();
        let cleanup = Cleanup::default();
        let (release, gate) = std::sync::mpsc::channel();
        let bridge = Bridge::open_worker(
            egui::Context::default(),
            cleanup.clone(),
            false,
            AuditionOutput::SelectedDevice,
            false,
            move || {
                gate.recv().unwrap();
                OfflinePreview::open_saved(Some(&path))
            },
        );
        bridge
            .tx
            .as_ref()
            .unwrap()
            .try_send(Command::Setting(PreviewAction::DismissNativeWelcome))
            .unwrap();
        drop(bridge);
        release.send(()).unwrap();
        cleanup.finish(std::time::Duration::from_secs(5)).unwrap();
        let reopened = OfflinePreview::open_saved(Some(parent.path())).unwrap();
        assert_eq!(
            reopened.snapshot_since(None).unwrap()["preferences"]["native_welcome_dismissed"],
            true
        );
    }

    #[cfg(feature = "qa-fixtures")]
    #[test]
    fn viewer_alias_ime_debounce_stale_retry_and_export() {
        use crate::viewer_alias::Editor;
        use danmakuvoice::preview_bindings::ViewerCardEdit;
        use egui::{Event, ImeEvent};
        let ctx = egui::Context::default();
        let cleanup = Cleanup::default();
        let mut bridge = Bridge::open(ctx.clone(), cleanup.clone(), true);
        await_reply(&mut bridge);
        let mut editor = Editor::default();
        let frame =
            |editor: &mut Editor, view: &View, time, events, open| -> Option<ViewerCardEdit> {
                let mut action = None;
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        time: Some(time),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        if open {
                            editor.show(
                                ui,
                                view,
                                danmakuvoice::ViewerOrigin::History(2),
                                Some(u64::MAX),
                                "同名",
                            );
                        }
                        action = editor.due(&ctx, view, true);
                    },
                );
                out.textures_delta.clear();
                action
            };
        let view = bridge.view.as_ref().unwrap();
        assert!(frame(&mut editor, view, 0., vec![], true).is_none());
        ctx.memory_mut(|m| {
            m.request_focus(egui::Id::new((
                view.history.session(),
                "viewer-alias",
                danmakuvoice::ViewerOrigin::History(2),
            )))
        });
        assert!(
            frame(
                &mut editor,
                view,
                0.1,
                vec![Event::Ime(ImeEvent::Preedit {
                    text: "xing".into(),
                    active_range_chars: None
                })],
                true
            )
            .is_none()
        );
        assert!(frame(&mut editor, view, 1., vec![], true).is_none());
        let enter = Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        assert!(
            frame(
                &mut editor,
                view,
                1.1,
                vec![Event::Ime(ImeEvent::Commit("星".into())), enter],
                true
            )
            .is_none()
        );
        assert!(frame(&mut editor, view, 1.5, vec![], true).is_none());
        let edit = frame(&mut editor, view, 1.8, vec![], true)
            .expect("committed candidate should autosave after the delay");
        assert_eq!(edit.alias.as_deref(), Some("星"));
        // A different settings action wins before the worker receives this edit.
        bridge.submit(danmakuvoice::PreviewAction::Muted(true));
        await_reply(&mut bridge);
        assert!(bridge.edit_viewer_card(edit));
        await_reply(&mut bridge);
        let result = bridge.alias_reply.take().unwrap();
        assert!(result.is_err());
        let view = bridge.view.as_ref().unwrap();
        editor.settle(result, view.revision);
        assert!(frame(&mut editor, view, 2.0, vec![], false).is_none());
        assert_eq!(view.readings.viewer_alias(Some(u64::MAX), "同名"), "");
        let retry = click(&ctx, "重试保存", |ui| {
            editor.show(
                ui,
                view,
                danmakuvoice::ViewerOrigin::History(2),
                Some(u64::MAX),
                "同名",
            );
            editor.due(&ctx, view, true)
        })
        .expect("explicit retry");
        assert_eq!(retry.alias.as_deref(), Some("星"));
        assert!(bridge.edit_viewer_card(retry));
        await_reply(&mut bridge);
        let view = bridge.view.as_ref().unwrap();
        assert_eq!(view.readings.viewer_alias(Some(u64::MAX), "同名"), "星");
        assert_eq!(view.readings.viewer_alias(Some(1), "同名"), "");
        assert_eq!(view.readings.viewer_alias(None, "同名"), "");
        editor.settle(bridge.alias_reply.take().unwrap(), view.revision);
        // Closing the card flushes committed typing before the debounce expires.
        ctx.memory_mut(|m| {
            m.request_focus(egui::Id::new((
                view.history.session(),
                "viewer-alias",
                danmakuvoice::ViewerOrigin::History(2),
            )))
        });
        assert!(frame(&mut editor, view, 3., vec![Event::Text("辰".into())], true).is_none());
        let on_leave = frame(&mut editor, view, 3.05, vec![], false).unwrap();
        assert_eq!(on_leave.alias.as_deref(), Some("星辰"));
        assert!(bridge.edit_viewer_card(on_leave));
        await_reply(&mut bridge);
        bridge.alias_reply.take().unwrap().unwrap();
        assert!(bridge.submit_backup());
        await_reply(&mut bridge);
        let export = bridge.backup_reply.take().unwrap().unwrap();
        let data: serde_json::Value =
            serde_json::from_slice(&std::fs::read(export.path).unwrap()).unwrap();
        assert_eq!(
            data["rules"]["viewer_readings"],
            serde_json::json!({"18446744073709551615":{"from":"同名","to":"星辰"}})
        );
        drop(bridge);
        cleanup.finish(std::time::Duration::from_secs(2)).unwrap();
    }

    #[cfg(feature = "qa-fixtures")]
    #[test]
    fn dictionary_picker_saves_a_named_binding_and_restores_default_without_touching_alias() {
        use danmakuvoice::preview_readings::{ReadingEdit, ReadingGroup, ReadingPair};
        let ctx = crate::readings::dictionary_test_context();
        let cleanup = Cleanup::default();
        let mut bridge = Bridge::open(ctx.clone(), cleanup.clone(), true);
        await_reply(&mut bridge);
        bridge.edit_reading(ReadingEdit {
            viewer_id: None,
            voice: None,
            revision: bridge.view.as_ref().unwrap().revision,
            group: ReadingGroup::Viewer,
            original: None,
            replacement: Some(ReadingPair {
                from: "名字".into(),
                to: "读音".into(),
            }),
        });
        await_reply(&mut bridge);
        let mut pane = crate::readings::ReadingsPane::default();
        for (open, choice, bound) in [
            ("跟随默认", "离线测试音色", true),
            ("离线测试音色", "跟随默认", false),
        ] {
            let view = bridge.view.as_ref().unwrap();
            let mut draw = |ui: &mut egui::Ui| pane.show(ui, &view.readings, false, true);
            assert!(click(&ctx, "名字", &mut draw).is_none());
            assert!(click(&ctx, open, &mut draw).is_none());
            let edit = click(&ctx, choice, draw).expect("dictionary voice choice");
            bridge.edit_reading(edit.clone());
            await_reply(&mut bridge);
            assert!(bridge.error.is_none(), "{:?}", bridge.error);
            bridge.edit_reading(edit);
            await_reply(&mut bridge);
            assert!(bridge.error.as_deref().unwrap().contains("已更新"));
            assert!(bridge.submit_backup());
            await_reply(&mut bridge);
            let backup = bridge.backup_reply.take().unwrap().unwrap();
            let data: serde_json::Value =
                serde_json::from_slice(&std::fs::read(backup.path).unwrap()).unwrap();
            assert_eq!(
                data["rules"]["user_words"],
                serde_json::json!([{"from":"名字", "to":"读音"}])
            );
            let bindings = data["bindings"].as_array().unwrap();
            assert_eq!(bindings.len(), usize::from(bound));
            if bound {
                assert_eq!(bindings[0]["user_name"], "名字");
                assert!(bindings[0]["user_id"].is_null());
            }
        }
        drop(bridge);
        cleanup.finish(std::time::Duration::from_secs(2)).unwrap();
    }

    #[cfg(feature = "qa-fixtures")]
    #[test]
    fn history_viewer_choices_commit_and_remove_the_clicked_viewers_binding() {
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        fonts.families.insert(
            egui::FontFamily::Name(crate::fonts::DISPLAY.into()),
            fonts.families[&egui::FontFamily::Proportional].clone(),
        );
        ctx.set_fonts(fonts);
        let cleanup = Cleanup::default();
        let mut bridge = Bridge::open(ctx.clone(), cleanup.clone(), true);
        await_reply(&mut bridge);
        let mut pane = crate::history::HistoryPane::default();
        let head = &bridge.view.as_ref().unwrap().history;
        assert_eq!(head.total(), 3);
        let mut request = None;
        let mut output = ctx.run_ui(Default::default(), |ui| {
            request = pane.show(ui, head, false, false, true);
        });
        output.textures_delta.clear();
        bridge.submit_history(request.unwrap());
        await_reply(&mut bridge);
        pane.accept(bridge.history_reply.take().unwrap());
        let req = click(&ctx, "绑定样例", |ui| {
            pane.show(
                ui,
                &bridge.view.as_ref().unwrap().history,
                false,
                false,
                true,
            )
        })
        .unwrap();
        bridge.submit_history(req);
        await_reply(&mut bridge);
        pane.accept(bridge.history_reply.take().unwrap());
        assert_eq!(
            pane.alias_target(&bridge.view.as_ref().unwrap().history),
            Some((
                danmakuvoice::ViewerOrigin::History(2),
                Some(u64::MAX),
                "同名"
            ))
        );
        for (open, choice, should_bind) in [
            ("跟随默认", "离线测试音色", true),
            ("离线测试音色", "跟随默认", false),
        ] {
            let view = bridge.view.as_ref().unwrap();
            let mut draw = |ui: &mut egui::Ui| {
                let edit = pane.binding_control(ui, view, true, None);
                assert!(pane.show(ui, &view.history, false, false, true).is_none());
                edit
            };
            assert!(click(&ctx, open, &mut draw).is_none());
            let edit = click(&ctx, choice, draw).unwrap();
            assert_eq!(edit.origin, danmakuvoice::ViewerOrigin::History(2));
            assert_eq!(edit.preset.is_some(), should_bind);
            assert!(bridge.edit_viewer_card(edit.into()));
            await_reply(&mut bridge);
            assert!(bridge.error.is_none(), "{:?}", bridge.error);
            assert!(bridge.submit_backup());
            await_reply(&mut bridge);
            let export = bridge.backup_reply.take().unwrap().unwrap();
            let data: serde_json::Value =
                serde_json::from_slice(&std::fs::read(export.path).unwrap()).unwrap();
            let bindings = data["bindings"].as_array().unwrap();
            assert_eq!(bindings.len(), usize::from(should_bind));
            if should_bind {
                assert_eq!(bindings[0]["user_id"], u64::MAX);
            }
        }
        drop(bridge);
        cleanup.finish(std::time::Duration::from_secs(2)).unwrap();
    }

    #[cfg(feature = "qa-fixtures")]
    #[test]
    fn native_preset_removal_needs_a_fresh_second_click() {
        use danmakuvoice::preview_presets::DEMO_PRESET_ID;
        let ctx = egui::Context::default();
        let cleanup = Cleanup::default();
        let mut bridge = Bridge::open(ctx.clone(), cleanup.clone(), true);
        await_reply(&mut bridge);
        let mut editor = crate::voice_edit::Editor::default();
        let mut press = |bridge: &Bridge, label: &str| {
            let v = bridge.view.as_ref().unwrap();
            let fields = v.voices.fields(DEMO_PRESET_ID).unwrap();
            click(&ctx, label, |ui| {
                if !editor.reviewing_removal(DEMO_PRESET_ID, v.revision) {
                    assert!(
                        editor
                            .show(ui, fields, v.revision, true, !bridge.pending)
                            .is_none()
                    );
                }
                editor
                    .confirm_removal(
                        ui,
                        DEMO_PRESET_ID,
                        &fields.name,
                        v.revision,
                        true,
                        !bridge.pending,
                    )
                    .then_some(v.revision)
            })
        };
        assert!(press(&bridge, "Remove voice").is_none());
        assert!(press(&bridge, "Cancel").is_none());
        assert!(press(&bridge, "Remove voice").is_none());
        bridge.submit(PreviewAction::Speech(!bridge.view.as_ref().unwrap().speech));
        await_reply(&mut bridge);
        assert!(press(&bridge, "Remove voice").is_none());
        let revision = press(&bridge, "Confirm removal").unwrap();
        bridge.remove_saved_preset(revision, DEMO_PRESET_ID);
        await_reply(&mut bridge);
        assert!(bridge.error.is_none());
        assert!(
            bridge
                .view
                .as_ref()
                .unwrap()
                .voices
                .fields(DEMO_PRESET_ID)
                .is_none()
        );
        drop(bridge);
        cleanup.finish(std::time::Duration::from_secs(2)).unwrap();
    }

    #[test]
    fn service_directory_buttons_save_cancel_and_clear_the_chosen_folder() {
        use crate::voices::VoiceAction;
        use danmakuvoice::preview_presets::LocalServiceKind;
        let ctx = egui::Context::default();
        let cleanup = Cleanup::default();
        let mut bridge = Bridge::open(ctx.clone(), cleanup.clone(), false);
        await_reply(&mut bridge);
        bridge.add_local_connection(
            bridge.view.as_ref().unwrap().revision,
            LocalServiceKind::GptSovits,
        );
        await_reply(&mut bridge);
        let view = bridge.view.as_ref().unwrap();
        let Some(VoiceAction::ChooseDirectory(revision, kind)) =
            click_voice(&ctx, "Choose GPT-SoVITS folder", view)
        else {
            panic!("directory button")
        };
        assert_eq!(kind, LocalServiceKind::GptSovits);
        bridge.choose_local_directory(revision, kind, || Ok(None));
        assert!(!bridge.pending);
        let fixture = tempfile::tempdir().unwrap();
        bridge.choose_local_directory(revision, kind, || Ok(Some(fixture.path().into())));
        await_reply(&mut bridge);
        assert!(bridge.error.as_ref().unwrap().contains("缺少"));
        for file in [
            "api_v2.py",
            "runtime/python.exe",
            "GPT_SoVITS/configs/tts_infer.yaml",
        ] {
            let path = fixture.path().join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, b"fixture").unwrap();
        }
        bridge.choose_local_directory(revision, kind, || Ok(Some(fixture.path().into())));
        await_reply(&mut bridge);
        assert!(bridge.error.is_none());
        let view = bridge.view.as_ref().unwrap();
        let Some(VoiceAction::ClearDirectory(ticket, selected)) =
            click_voice(&ctx, "Clear folder", view)
        else {
            panic!("saved folder")
        };
        assert_eq!(selected, kind);
        assert!(ticket > revision);
        bridge.clear_local_directory(ticket, selected);
        await_reply(&mut bridge);
        assert!(bridge.error.is_none());
        assert!(bridge.view.as_ref().unwrap().revision > ticket);
        drop(bridge);
        cleanup.finish(std::time::Duration::from_secs(2)).unwrap();
    }

    #[test]
    fn model_row_opens_reference_form_and_adds_a_saved_voice() {
        use crate::{sovits_catalog, sovits_form};
        use danmakuvoice::preview_presets::LocalServiceKind;
        let temp = tempfile::tempdir().unwrap();
        for file in [
            "api_v2.py",
            "runtime/python.exe",
            "GPT_SoVITS/configs/tts_infer.yaml",
            "GPT_weights/Star.ckpt",
            "SoVITS_weights/Star.pth",
            "角色_晚安.wav",
        ] {
            let path = temp.path().join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, b"fixture").unwrap();
        }
        let ctx = egui::Context::default();
        let cleanup = Cleanup::default();
        let mut bridge = Bridge::open(ctx.clone(), cleanup.clone(), false);
        await_reply(&mut bridge);
        let kind = LocalServiceKind::GptSovits;
        bridge.add_local_connection(bridge.view.as_ref().unwrap().revision, kind);
        await_reply(&mut bridge);
        bridge.choose_local_directory(bridge.view.as_ref().unwrap().revision, kind, || {
            Ok(Some(temp.path().into()))
        });
        await_reply(&mut bridge);
        let view = bridge.view.as_ref().unwrap();
        let revision = view.revision;
        let Some(crate::voices::VoiceAction::ScanModels(id)) =
            click_voice(&ctx, "Browse GPT-SoVITS models", view)
        else {
            panic!()
        };
        bridge.scan_models(revision, &id);
        await_reply(&mut bridge);
        let Some(sovits_catalog::Action::Pick(pair)) = click(&ctx, "Star · v1", |ui| {
            sovits_catalog::show(ui, bridge.models.as_ref(), revision, true, true)
        }) else {
            panic!()
        };
        bridge.select_model(revision, &id, pair);
        await_reply(&mut bridge);
        let (_, _, selection) = bridge.selected_model.take().unwrap();
        let ModelSelection::New(edit) = selection.unwrap() else {
            panic!()
        };
        let mut form = sovits_form::Form::new(*edit);
        let mut pick = |choice: Option<PathBuf>| {
            assert!(
                click(&ctx, "Choose reference audio", |ui| form.show(
                    ui,
                    revision,
                    true,
                    true,
                    || Ok(choice.clone())
                ))
                .is_none()
            );
        };
        pick(None);
        pick(Some(temp.path().join("角色_晚安.wav")));
        ctx.memory_mut(|m| m.request_focus(egui::Id::new("model-voice-name")));
        for events in [
            vec![Event::Ime(egui::ImeEvent::Preedit {
                text: "xing".into(),
                active_range_chars: None,
            })],
            vec![
                Event::Ime(egui::ImeEvent::Commit("星".into())),
                Event::Key {
                    key: egui::Key::Enter,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                },
            ],
        ] {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    assert!(
                        form.show(ui, revision, true, true, || unreachable!())
                            .is_none()
                    );
                },
            );
            output.textures_delta.clear();
        }
        let Some(sovits_form::Action::Save(edit)) = click(&ctx, "Add voice", |ui| {
            form.show(ui, revision, true, true, || unreachable!())
        }) else {
            panic!("unable to submit reference")
        };
        assert_eq!(edit.text, "晚安");
        assert!(edit.name.contains('星'));
        let expected = edit.name.clone();
        bridge.save_model(*edit);
        await_reply(&mut bridge);
        assert_eq!(bridge.saved_model.take(), Some(Ok(())));
        assert_eq!(
            bridge.view.as_ref().unwrap().voices.current_name(),
            Some(expected.as_str())
        );
        let view = bridge.view.as_ref().unwrap();
        let revision = view.revision;
        let Some(crate::voices::VoiceAction::ModelReference(preset_id)) =
            click(&ctx, "Reference audio", |ui| {
                view.voices.ui(ui, true, true, false, revision)
            })
        else {
            panic!("missing saved reference button")
        };
        bridge.load_model_reference(revision, preset_id.clone());
        await_reply(&mut bridge);
        let (owner, ticket, source) = bridge.model_reference.take().unwrap();
        assert_eq!((owner, ticket), (preset_id.clone(), revision));
        let mut saved = sovits_form::Form::new(source.unwrap());
        let replace = |form: &mut sovits_form::Form, path: Option<PathBuf>| {
            click(&ctx, "Replace", |ui| {
                form.show(ui, revision, true, true, || Ok(path.clone()))
            })
        };
        assert!(replace(&mut saved, None).is_none());
        let next = temp.path().join("第二段.wav");
        let Some(sovits_form::Action::Save(change)) = replace(&mut saved, Some(next.clone()))
        else {
            panic!("replace recording")
        };
        bridge.save_model(*change.clone());
        await_reply(&mut bridge);
        assert!(bridge.saved_model.take().unwrap().is_err());
        std::fs::write(&next, b"second").unwrap();
        bridge.save_model(*change);
        await_reply(&mut bridge);
        assert_eq!(bridge.saved_model.take(), Some(Ok(())));
        bridge.load_model_reference(bridge.view.as_ref().unwrap().revision, preset_id);
        await_reply(&mut bridge);
        let current = bridge.model_reference.take().unwrap().2.unwrap();
        assert_eq!(current.audio, next);
        assert_eq!(current.text, "晚安");
        drop(bridge);
        cleanup.finish(std::time::Duration::from_secs(2)).unwrap();
    }

    #[test]
    fn native_model_catalog_reads_only_the_selected_directory_and_refreshes() {
        use crate::voices::VoiceAction;
        use danmakuvoice::{preview_models::ModelIssueKind, preview_presets::LocalServiceKind};
        let ctx = egui::Context::default();
        let cleanup = Cleanup::default();
        let mut bridge = Bridge::open(ctx.clone(), cleanup.clone(), false);
        await_reply(&mut bridge);
        let kind = LocalServiceKind::GptSovits;
        bridge.add_local_connection(bridge.view.as_ref().unwrap().revision, kind);
        await_reply(&mut bridge);
        let temp = tempfile::tempdir().unwrap();
        for file in [
            "api_v2.py",
            "runtime/python.exe",
            "GPT_SoVITS/configs/tts_infer.yaml",
            "GPT_weights/小鱼.ckpt",
            "SoVITS_weights/小鱼.pth",
            "GPT_weights/missing.ckpt",
        ] {
            let path = temp.path().join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, b"fixture").unwrap();
        }
        let before = bridge.view.as_ref().unwrap().revision;
        bridge.choose_local_directory(before, kind, || Ok(Some(temp.path().into())));
        await_reply(&mut bridge);
        let view = bridge.view.as_ref().unwrap();
        let revision = view.revision;
        let Some(VoiceAction::ScanModels(id)) = click_voice(&ctx, "Browse GPT-SoVITS models", view)
        else {
            panic!("missing model scanner")
        };
        bridge.scan_models(revision, &id);
        await_reply(&mut bridge);
        let (ticket, scan) = bridge.models.as_ref().unwrap();
        assert_eq!(*ticket, revision);
        let scan = scan.as_ref().unwrap();
        assert_eq!(scan.pairs.len(), 1);
        assert_eq!(scan.pairs[0].name, "小鱼");
        assert!(
            scan.issues.iter().any(
                |i| i.kind == ModelIssueKind::MissingSovits && i.path.ends_with("missing.ckpt")
            )
        );
        std::fs::remove_file(temp.path().join("SoVITS_weights/小鱼.pth")).unwrap();
        let action = click(&ctx, "Refresh models", |ui| {
            crate::sovits_catalog::show(ui, bridge.models.as_ref(), revision, true, true)
        });
        assert!(matches!(
            action,
            Some(crate::sovits_catalog::Action::Refresh)
        ));
        bridge.scan_models(revision, &id);
        await_reply(&mut bridge);
        assert!(
            bridge
                .models
                .as_ref()
                .unwrap()
                .1
                .as_ref()
                .unwrap()
                .pairs
                .is_empty()
        );
        assert_eq!(bridge.view.as_ref().unwrap().revision, revision);
        bridge.scan_models(before, &id);
        await_reply(&mut bridge);
        assert!(
            bridge
                .models
                .as_ref()
                .unwrap()
                .1
                .as_ref()
                .unwrap_err()
                .contains("已更新")
        );
        bridge.scan_models(revision, "absent");
        await_reply(&mut bridge);
        assert!(
            bridge
                .models
                .as_ref()
                .unwrap()
                .1
                .as_ref()
                .unwrap_err()
                .contains("未找到")
        );
        drop(bridge);
        cleanup.finish(std::time::Duration::from_secs(2)).unwrap();
    }

    #[test]
    fn dots_voice_buttons_save_the_selected_recording_in_an_empty_profile() {
        let ctx = egui::Context::default();
        let cleanup = Cleanup::default();
        let mut bridge = Bridge::open(ctx.clone(), cleanup.clone(), false);
        await_reply(&mut bridge);
        bridge.add_local_connection(
            bridge.view.as_ref().unwrap().revision,
            danmakuvoice::preview_presets::LocalServiceKind::Dots,
        );
        await_reply(&mut bridge);
        assert!(bridge.submit_backup());
        await_reply(&mut bridge);
        let path = bridge
            .backup_reply
            .take()
            .unwrap()
            .unwrap()
            .path
            .with_file_name("角色_你好.wav");
        std::fs::write(&path, b"synthetic recording").unwrap();
        let view = bridge.view.as_ref().unwrap();
        let revision = view.revision;
        let Some(crate::voices::VoiceAction::NewDots(id)) =
            click_voice(&ctx, "Add dots.tts voice", view)
        else {
            panic!("expected dots form")
        };
        let mut form = crate::dots_form::Form::new(id, revision);
        assert!(
            click(&ctx, "Choose reference audio", |ui| form.show(
                ui,
                revision,
                true,
                true,
                || Ok(Some(path.clone()))
            ))
            .is_none()
        );
        assert!(
            click(&ctx, "Replace", |ui| form.show(
                ui,
                revision,
                true,
                true,
                || Ok(None)
            ))
            .is_none()
        );
        assert!(
            click(&ctx, "Add voice", |ui| form.show(
                ui,
                revision + 1,
                true,
                true,
                || unreachable!()
            ))
            .is_none()
        );
        let request = click(&ctx, "Add voice", |ui| {
            form.show(ui, revision, true, true, || unreachable!())
        })
        .expect("form submit");
        assert_eq!(request.audio_path, path);
        assert_eq!(
            (&*request.name, &*request.reference_text),
            ("角色_你好", "你好")
        );
        assert!(bridge.add_dots_voice(request.clone()));
        assert!(!bridge.add_dots_voice(request.clone()));
        await_reply(&mut bridge);
        bridge.dots_reply.take().unwrap().unwrap();
        assert_eq!(
            bridge.view.as_ref().unwrap().voices.current_name(),
            Some("角色_你好")
        );
        assert!(bridge.add_dots_voice(request));
        await_reply(&mut bridge);
        assert!(
            bridge
                .dots_reply
                .take()
                .unwrap()
                .unwrap_err()
                .contains("已更新")
        );
        drop(bridge);
        cleanup.finish(std::time::Duration::from_secs(2)).unwrap();
    }

    #[test]
    fn reference_editor_clicks_replace_only_the_selected_profile_and_keep_failed_edits() {
        use crate::{reference_edit::Editor, voices::VoiceAction};
        use danmakuvoice::preview_presets::{LocalServiceKind, NewDotsVoice};
        let ctx = egui::Context::default();
        let cleanup = Cleanup::default();
        let mut bridge = Bridge::open(ctx.clone(), cleanup.clone(), false);
        await_reply(&mut bridge);
        bridge.add_local_connection(
            bridge.view.as_ref().unwrap().revision,
            LocalServiceKind::Dots,
        );
        await_reply(&mut bridge);
        assert!(bridge.submit_backup());
        await_reply(&mut bridge);
        let export = bridge.backup_reply.take().unwrap().unwrap();
        let data: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&export.path).unwrap()).unwrap();
        let first = export.path.with_file_name("旧.wav");
        let next = export.path.with_file_name("换文件不改文本.flac");
        std::fs::write(&first, b"synthetic reference").unwrap();
        let revision = bridge.view.as_ref().unwrap().revision;
        assert!(bridge.add_dots_voice(NewDotsVoice {
            revision,
            connection_id: data["connections"][0]["id"].as_str().unwrap().into(),
            name: "声音".into(),
            audio_path: first.clone(),
            reference_text: "原句".into()
        }));
        await_reply(&mut bridge);
        bridge.dots_reply.take().unwrap().unwrap();
        let view = bridge.view.as_ref().unwrap();
        let revision = view.revision;
        let Some(VoiceAction::Reference(id)) = click(&ctx, "Reference audio", |ui| {
            view.voices.ui(ui, true, true, false, revision)
        }) else {
            panic!("reference button")
        };
        assert!(bridge.load_dots_reference(revision, id.clone()));
        await_reply(&mut bridge);
        let (owner, loaded) = bridge.reference_reply.take().unwrap();
        assert_eq!(owner, id);
        let mut editor = Editor::new(id.clone());
        editor.settle(loaded);
        let pick = |editor: &mut Editor, rev, path: Option<PathBuf>| {
            click(&ctx, "Replace reference audio", |ui| {
                editor.show(ui, rev, true, true, || Ok(path.clone()))
            })
        };
        assert!(pick(&mut editor, revision, None).is_none());
        assert!(pick(&mut editor, revision + 1, Some(next.clone())).is_none());
        let (source, path, text) = pick(&mut editor, revision, Some(next.clone())).unwrap();
        assert_eq!(source.path(), Some(first.as_path()));
        assert_eq!(text, "原句");
        assert!(bridge.save_dots_reference(source, path, text));
        await_reply(&mut bridge);
        let (_, failed) = bridge.reference_reply.take().unwrap();
        assert!(failed.is_err());
        editor.settle(failed);
        std::fs::write(&next, b"replacement fixture").unwrap();
        let (source, path, text) = click(&ctx, "Save changes", |ui| {
            editor.show(ui, revision, true, true, || unreachable!())
        })
        .unwrap();
        assert_eq!(path, next);
        assert!(bridge.save_dots_reference(source, path, text));
        await_reply(&mut bridge);
        let (_, loaded) = bridge.reference_reply.take().unwrap();
        let source = loaded.unwrap();
        assert_eq!(source.path(), Some(next.as_path()));
        assert_eq!(source.text(), "原句");
        let revision = source.revision();
        editor.settle(Ok(source));
        ctx.memory_mut(|m| m.request_focus(egui::Id::new(("dots-reference-text", &id))));
        let mut frame = |events| {
            let mut req = None;
            let mut result = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| {
                    req = editor.show(ui, revision, true, true, || unreachable!());
                },
            );
            result.textures_delta.clear();
            assert!(req.is_none());
        };
        frame(vec![egui::Event::Ime(egui::ImeEvent::Preedit {
            text: "xing".into(),
            active_range_chars: None,
        })]);
        frame(vec![
            egui::Event::Ime(egui::ImeEvent::Commit("星".into())),
            egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            },
        ]);
        let (source, path, text) = click(&ctx, "Save changes", |ui| {
            editor.show(ui, revision, true, true, || unreachable!())
        })
        .unwrap();
        assert_eq!(text, "原句星");
        assert!(bridge.save_dots_reference(source, path, text));
        await_reply(&mut bridge);
        let (_, loaded) = bridge.reference_reply.take().unwrap();
        assert_eq!(loaded.unwrap().text(), "原句星");
        drop(bridge);
        cleanup.finish(std::time::Duration::from_secs(2)).unwrap();
    }

    #[test]
    fn diagnostics_returns_isolated_report_without_replacing_the_view() {
        let cleanup = Cleanup::default();
        let mut bridge = Bridge::open(eframe::egui::Context::default(), cleanup.clone(), false);
        await_reply(&mut bridge);
        let revision = bridge.view.as_ref().unwrap().revision;
        bridge.error = Some("existing notice".into());
        bridge.submit_diagnostics();
        bridge.diagnostics.close();
        await_reply(&mut bridge);
        assert!(bridge.diagnostics.report().is_none());
        bridge.submit_diagnostics();
        await_reply(&mut bridge);
        assert_eq!(bridge.view.as_ref().unwrap().revision, revision);
        assert_eq!(bridge.error.as_deref(), Some("existing notice"));
        let report = bridge.diagnostics.report().unwrap().as_ref().unwrap();
        assert!(report.contains("Network Disabled: true"));
        assert!(report.contains("Account Signed In: false"));
        assert!(report.contains("Recent Playback: none"));
        assert!(!report.contains("existing notice"));
        drop(bridge);
        cleanup.finish(std::time::Duration::from_secs(2)).unwrap();
    }

    #[test]
    fn advanced_reset_review_expires_and_escape_keeps_the_current_revision() {
        let ctx = egui::Context::default();
        let cleanup = Cleanup::default();
        let mut bridge = Bridge::open(ctx.clone(), cleanup.clone(), false);
        await_reply(&mut bridge);
        let revision = bridge.view.as_ref().unwrap().revision;
        for stale in [true, false] {
            click_at_size(&ctx, egui::vec2(780., 580.), "Reset speech rules", |ui| {
                bridge.advanced_reset_footer(ui, true);
                None::<()>
            });
            assert_eq!(bridge.advanced_review, Some(revision));
            let mut input = egui::RawInput::default();
            if stale {
                bridge.advanced_review = Some(revision.wrapping_sub(1));
            } else {
                input.events.push(Event::Key {
                    key: egui::Key::Escape,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                });
            }
            let mut out = ctx.run_ui(input, |ui| bridge.advanced_reset_footer(ui, true));
            out.textures_delta.clear();
            assert!(bridge.advanced_review.is_none());
            assert!(!bridge.pending);
            assert_eq!(bridge.view.as_ref().unwrap().revision, revision);
        }
        drop(bridge);
        cleanup.finish(std::time::Duration::from_secs(2)).unwrap();
    }

    #[test]
    fn c22_buttons_require_separate_confirmation() {
        let ctx = egui::Context::default();
        let cleanup = Cleanup::default();
        let mut bridge = Bridge::open(ctx.clone(), cleanup.clone(), false);
        await_reply(&mut bridge);
        bridge.submit(PreviewAction::VolumePercent(33));
        await_reply(&mut bridge);
        for label in [
            "Clear current profile data",
            "Cancel",
            "Clear current profile data",
            "Confirm permanent deletion",
        ] {
            click(&ctx, label, |ui| {
                bridge.profile_clear_control(ui, true);
                None::<()>
            });
            if label != "Confirm permanent deletion" {
                assert!(!bridge.pending);
                assert_eq!(bridge.view.as_ref().unwrap().volume, 33);
            }
        }
        assert!(bridge.pending);
        await_reply(&mut bridge);
        assert!(bridge.error.is_none());
        assert_ne!(bridge.view.as_ref().unwrap().volume, 33);
        drop(bridge);
        cleanup.finish(std::time::Duration::from_secs(2)).unwrap();
    }

    #[test]
    fn sound_picker_cancel_keeps_revision_and_import_waits_for_worker() {
        use crate::rule_toggles::{RulePaneAction, SoundAction};
        let cleanup = Cleanup::default();
        let mut bridge = Bridge::open(eframe::egui::Context::default(), cleanup.clone(), false);
        await_reply(&mut bridge);
        let revision = bridge.view.as_ref().unwrap().revision;
        let choose = || {
            RulePaneAction::Sound(SoundAction::ChooseFile {
                revision,
                replace: None,
            })
        };
        bridge.edit_rule_toggle(choose(), || Ok(None));
        assert!(!bridge.pending);
        assert_eq!(bridge.view.as_ref().unwrap().revision, revision);
        bridge.edit_rule_toggle(choose(), || Err("注入对话框错误".into()));
        assert_eq!(bridge.error.as_deref(), Some("注入对话框错误"));
        assert!(!bridge.pending);
        assert_eq!(bridge.view.as_ref().unwrap().revision, revision);
        assert!(bridge.submit_backup());
        await_reply(&mut bridge);
        let backup = bridge.backup_reply.take().unwrap().unwrap();
        // Use the bridge-owned temporary directory as the injected picker source.
        let source = backup.path.with_file_name("掌声 样本.wav");
        std::fs::write(&source, b"temporary fixture bytes").unwrap();
        bridge.edit_rule_toggle(choose(), || Ok(Some(source)));
        assert!(bridge.pending);
        assert_eq!(bridge.view.as_ref().unwrap().revision, revision);
        await_reply(&mut bridge);
        assert!(!bridge.pending);
        assert!(bridge.error.is_none());
        assert_ne!(bridge.view.as_ref().unwrap().revision, revision);
        drop(bridge);
        cleanup.finish(std::time::Duration::from_secs(2)).unwrap();
    }

    #[test]
    fn sample_receipts_do_not_mask_existing_notices_or_survive_a_rules_change() {
        use danmakuvoice::preview_rule_toggles::{
            RulePanelAction, RulePanelEdit, RuleTemplate, sample::RuleSampleRequest,
        };
        let cleanup = Cleanup::default();
        let mut b = Bridge::open(eframe::egui::Context::default(), cleanup.clone(), false);
        await_reply(&mut b);
        let revision = b.view.as_ref().unwrap().revision;
        let request = RuleSampleRequest {
            revision,
            kind: RuleTemplate::Chat,
        };
        b.error = Some("existing offline notice".into());
        b.edit_rule_toggle(
            crate::rule_toggles::RulePaneAction::Sample(request),
            || unreachable!(),
        );
        await_reply(&mut b);
        let v = b.view.as_ref().unwrap();
        assert_eq!(v.revision, revision);
        assert_eq!(v.rule_toggles.sample.as_ref().unwrap().request, request);
        assert_eq!(b.error.as_deref(), Some("existing offline notice"));
        b.edit_rule_toggle(
            RulePanelAction::Events(RulePanelEdit {
                revision,
                danmaku_template: Some("新版：{message}".into()),
                ..Default::default()
            }),
            || unreachable!(),
        );
        await_reply(&mut b);
        assert!(b.view.as_ref().unwrap().rule_toggles.sample.is_none());
        b.edit_rule_toggle(
            crate::rule_toggles::RulePaneAction::Sample(request),
            || unreachable!(),
        );
        await_reply(&mut b);
        assert!(b.error.as_deref().unwrap().contains("已更新"));
        assert!(b.view.as_ref().unwrap().rule_toggles.sample.is_none());
        drop(b);
        cleanup.finish(std::time::Duration::from_secs(2)).unwrap();
    }

    #[test]
    fn gift_group_worker_commits_once_and_exports_only_the_accepted_settings() {
        use danmakuvoice::preview_rule_toggles::{
            GiftGroupEdit, GiftMergeSettings, RulePanelAction,
        };
        let cleanup = Cleanup::default();
        let mut bridge = Bridge::open(eframe::egui::Context::default(), cleanup.clone(), false);
        await_reply(&mut bridge);
        let revision = bridge.view.as_ref().unwrap().revision;
        let settings = GiftMergeSettings {
            enabled: true,
            initial_seconds: 1.8,
            ..Default::default()
        };
        let edit = GiftGroupEdit {
            revision,
            settings: settings.clone(),
        };
        bridge.edit_rule_toggle(RulePanelAction::GiftGroup(edit.clone()), || unreachable!());
        assert!(bridge.pending);
        await_reply(&mut bridge);
        let accepted = bridge.view.as_ref().unwrap().revision;
        assert_ne!(accepted, revision);
        bridge.edit_rule_toggle(RulePanelAction::GiftGroup(edit), || unreachable!());
        await_reply(&mut bridge);
        assert!(bridge.error.as_ref().unwrap().contains("已更新"));
        assert_eq!(bridge.view.as_ref().unwrap().revision, accepted);
        assert!(bridge.submit_backup());
        await_reply(&mut bridge);
        let backup = bridge.backup_reply.take().unwrap().unwrap();
        let data: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&backup.path).unwrap()).unwrap();
        assert_eq!(
            data["live_settings"]["gift_merge"],
            serde_json::json!(settings)
        );
        assert!(data["live_settings"]["room_id"].is_null());
        drop(bridge);
        cleanup.finish(std::time::Duration::from_secs(2)).unwrap();
        assert!(!backup.path.exists());
    }

    #[test]
    fn backup_worker_owns_exactly_one_scoped_lease_without_touching_view() {
        let cleanup = Cleanup::default();
        let mut b = Bridge::open(eframe::egui::Context::default(), cleanup.clone(), false);
        assert!(!b.submit_backup());
        await_reply(&mut b);
        let original_revision = b.view.as_ref().unwrap().revision;
        assert!(b.submit_backup());
        assert!(!b.submit_backup());
        await_reply(&mut b);
        assert!(!b.submit_backup()); // the prior result has not been taken
        let first = b.backup_reply.take().unwrap().unwrap();
        let actual = std::fs::read(&first.path).unwrap();
        assert_eq!(first.size_bytes, actual.len() as u64);
        let contents: serde_json::Value = serde_json::from_slice(&actual).unwrap();
        assert_eq!(contents["format_version"], 4);
        assert_eq!(b.view.as_ref().unwrap().revision, original_revision);

        assert!(b.submit_backup());
        await_reply(&mut b);
        let second = b.backup_reply.take().unwrap().unwrap();
        assert!(first.path != second.path);
        assert!(!first.path.exists());
        assert!(second.path.is_file());
        assert_eq!(b.view.as_ref().unwrap().revision, original_revision);

        drop(b);
        cleanup.finish(std::time::Duration::from_secs(2)).unwrap();
        assert!(!second.path.exists());
    }

    #[test]
    fn a_failed_export_does_not_replace_a_valid_lease() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let preview = OfflinePreview::open().unwrap();
        let mut lease = None;
        let first = retain_backup(
            &mut lease,
            rt.block_on(preview.export_configuration_preview()),
        )
        .unwrap();
        assert!(retain_backup(&mut lease, Err("simulated export error".into())).is_err());
        assert!(lease.as_ref().unwrap().path() == first.path);
        assert!(first.path.is_file());
        drop(lease);
        assert!(!first.path.exists());
    }

    #[test]
    fn slow_worker_cannot_block_window_teardown_and_can_be_reaped() {
        use std::time::{Duration, Instant};
        let c = Cleanup::default();
        let (release, rx) = std::sync::mpsc::channel::<()>();
        *c.0.lock().unwrap() = Some(std::thread::spawn(move || rx.recv().unwrap()));
        let now = Instant::now();
        assert!(c.finish(Duration::from_millis(25)).is_err());
        assert!(now.elapsed() < Duration::from_secs(1));
        assert!(c.0.lock().unwrap().is_some());
        release.send(()).unwrap();
        c.finish(Duration::from_secs(2)).unwrap();
        assert!(c.0.lock().unwrap().is_none());
    }
}

#[cfg(all(test, feature = "qa-fixtures"))]
#[test]
fn voice_fixture_is_opt_in_and_bridge_waits_for_validated_receipt() {
    use danmakuvoice::preview_presets::PresetEdit;
    use std::time::{Duration, Instant};
    fn wait(b: &mut Bridge) {
        let start = Instant::now();
        while b.pending {
            b.receive();
            assert!(
                start.elapsed() < Duration::from_secs(8),
                "offline worker did not reply"
            );
            std::thread::sleep(Duration::from_millis(4));
        }
    }
    let ctx = eframe::egui::Context::default();
    let normal_cleanup = Cleanup::default();
    let mut normal = Bridge::open(ctx.clone(), normal_cleanup.clone(), false);
    wait(&mut normal);
    assert!(normal.view.as_ref().unwrap().demo_preset.is_none());
    let demo_cleanup = Cleanup::default();
    let mut demo = Bridge::open(ctx, demo_cleanup.clone(), true);
    wait(&mut demo);
    let view = demo.view.as_ref().unwrap();
    assert!(view.demo_preset.is_some());
    let edit = PresetEdit {
        revision: view.revision,
        name: "波光预设".into(),
        speed: 1.25,
        volume: 0.75,
    };
    assert!(demo.submit_preset(edit.clone()));
    assert!(!demo.submit_preset(edit.clone()));
    wait(&mut demo);
    assert!(demo.preset_reply.take().unwrap().is_ok());
    let committed = demo.view.as_ref().unwrap();
    let fields = committed.demo_preset.as_ref().unwrap();
    assert!(committed.revision > edit.revision);
    assert_eq!(
        (&*fields.name, fields.speed, fields.volume),
        ("波光预设", 1.25, 0.75)
    );
    let stale = PresetEdit {
        name: "stale".into(),
        ..edit
    };
    assert!(demo.submit_preset(stale));
    wait(&mut demo);
    assert!(demo.preset_reply.take().unwrap().is_err());
    assert_eq!(
        demo.view
            .as_ref()
            .unwrap()
            .demo_preset
            .as_ref()
            .unwrap()
            .name,
        "波光预设"
    );
    assert!(normal.view.as_ref().unwrap().demo_preset.is_none());
    drop(demo);
    drop(normal);
    demo_cleanup.finish(Duration::from_secs(2)).unwrap();
    normal_cleanup.finish(Duration::from_secs(2)).unwrap();
}

#[cfg(all(test, windows, feature = "qa-fixtures"))]
mod lake_audio_tests;

#[cfg(test)]
mod lake_title_tests;
