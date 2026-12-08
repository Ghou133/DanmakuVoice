//! Explicit native QA pane for the typed controller's synthetic login.
//! All storage and controller commands belong to one background owner. The
//! window has no account/service inputs, original QR raster, URL or provider.
use crate::bridge::Cleanup;
use danmakuvoice::{
    NativeBiliRoomFailure as RoomFailure, NativeLoginFixture, NativeLoginStage as Stage,
};
use eframe::egui;
use std::{
    sync::{Arc, Mutex, MutexGuard},
    thread,
};
use tokio::sync::{Notify, mpsc};

#[derive(Clone, Copy)]
enum Command {
    Begin,
    Scan,
    Confirm,
    ConfirmWithoutRoom,
}

struct Visible {
    stage: Stage,
    busy: bool,
    cancel: bool,
    closed: bool,
}

struct Shared {
    status: Mutex<Visible>,
    interrupt: Notify,
}

pub struct ControllerLoginHost {
    shared: Arc<Shared>,
    tx: Option<mpsc::Sender<Command>>,
}

impl ControllerLoginHost {
    /// No profile is created on the GUI thread, or just by opening the pane.
    /// Shutdown ownership is registered before any command can be accepted.
    pub fn open(wake: impl Fn() + Send + Sync + 'static, cleanup: Cleanup) -> Result<Self, String> {
        let shared = Arc::new(Shared {
            status: Mutex::new(Visible {
                stage: Stage::Idle,
                busy: false,
                cancel: false,
                closed: false,
            }),
            interrupt: Notify::new(),
        });
        let (tx, rx) = mpsc::channel(1);
        let state = shared.clone();
        let cleanup_reporter = cleanup.clone();
        let worker = thread::Builder::new()
            .name("danmakuvoice-qa-controller-login".into())
            .spawn(move || {
                match tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    Ok(rt) => {
                        if rt.block_on(run(rx, &state, &wake)).is_err() {
                            cleanup_reporter.report_failure(
                                "Could not remove the temporary simulated sign-in profile",
                            );
                        }
                    }
                    Err(_) => publish(&state, Stage::Failed, &wake),
                }
            })
            .map_err(|_| "无法启动模拟登录后台".to_owned())?;
        cleanup.register(worker)?;
        Ok(Self {
            shared,
            tx: Some(tx),
        })
    }

    pub fn show(&mut self, ui: &mut egui::Ui, english: bool) {
        let t = |zh, en| if english { en } else { zh };
        ui.label(t(
            "仅限本机 QA 模拟。不连接平台，也不保存真实账号。",
            "Local QA simulation. No platform connection or real account saved.",
        ));
        ui.separator();
        let (stage, busy, cancel, closed) = {
            let view = lock(&self.shared.status);
            (view.stage, view.busy, view.cancel, view.closed)
        };
        if closed {
            ui.label(t("模拟登录已关闭。", "Simulated sign-in closed."));
            return;
        }
        if cancel {
            ui.label(t(
                "正在撤销本次模拟操作…",
                "Canceling this simulated attempt…",
            ));
            return;
        }

        let mut action = None;
        let button = |ui: &mut egui::Ui, id, label| {
            ui.push_id(id, |ui| ui.add_enabled(!busy, egui::Button::new(label)))
                .inner
                .clicked()
        };
        match stage {
            Stage::Idle => {
                ui.label(t(
                    "在临时档案中测试扫码与本人房间核验。",
                    "Test sign-in and room verification in a temporary profile.",
                ));
            }
            Stage::Preparing => {
                ui.label(t("正在准备模拟登录。", "Preparing simulated sign-in."));
            }
            Stage::WaitingForScan => {
                ui.label(t(
                    "不显示二维码。点击按钮模拟扫码。",
                    "No QR code is shown. Use the button to simulate a scan.",
                ));
                if button(ui, "mock-scan", t("模拟扫码", "Simulate scan")) {
                    action = Some(Command::Scan);
                }
            }
            Stage::WaitingForConfirmation => {
                ui.label(t(
                    "已模拟扫码，请确认测试账号。",
                    "Simulated scan complete. Confirm the test account.",
                ));
                if button(
                    ui,
                    "mock-confirm",
                    t("确认测试账号", "Confirm test account"),
                ) {
                    action = Some(Command::Confirm);
                }
                if button(
                    ui,
                    "mock-confirm-no-room",
                    t(
                        "确认账号并模拟未找到房间",
                        "Confirm account and simulate no room",
                    ),
                ) {
                    action = Some(Command::ConfirmWithoutRoom);
                }
            }
            Stage::AccountSavedResolvingRoom { uid } => {
                ui.label(t(
                    "测试账号已保存，尚未核验本人房间。",
                    "Test account saved; its own room has not been verified.",
                ));
                ui.label(format!("{}: {uid}", t("测试 UID", "Test UID")));
            }
            Stage::OwnRoomReady { uid, room } => {
                ui.strong(t(
                    "已核验本次测试账号的房间。",
                    "This test account’s room is verified.",
                ));
                ui.label(format!("{}: {uid}", t("测试 UID", "Test UID")));
                ui.label(format!("{}: {room}", t("测试房间", "Test room")));
            }
            Stage::AccountSavedWithoutRoom { uid, reason } => {
                ui.strong(t(
                    "测试账号保留；房间未核验。",
                    "Test account retained; room not verified.",
                ));
                ui.label(format!("{}: {uid}", t("测试 UID", "Test UID")));
                ui.label(match reason {
                    RoomFailure::Missing => t("未找到本人房间。", "No own room found."),
                    RoomFailure::LookupFailed => t("房间查找失败。", "Room lookup failed."),
                    RoomFailure::TimedOut => t("房间查找超时。", "Room lookup timed out."),
                    RoomFailure::Cancelled => t("已取消房间查找。", "Room lookup canceled."),
                });
            }
            Stage::Expired => {
                ui.label(t("本次模拟扫码已过期。", "This simulated scan expired."));
            }
            Stage::Canceled => {
                ui.label(t(
                    "本次模拟登录已取消。",
                    "This simulated sign-in was canceled.",
                ));
            }
            Stage::Failed => {
                ui.label(t(
                    "模拟步骤未完成，请重试。",
                    "The simulated step did not complete. Try again.",
                ));
            }
        }
        if can_begin(&stage)
            && button(
                ui,
                "mock-start",
                t("开始模拟登录", "Start simulated sign-in"),
            )
        {
            action = Some(Command::Begin);
        }
        if is_active(&stage) || busy {
            let cancel_label = if matches!(stage, Stage::AccountSavedResolvingRoom { .. }) {
                t("取消查找房间", "Cancel room lookup")
            } else {
                t("取消测试扫码", "Cancel test scan")
            };
            if ui
                .push_id("mock-cancel", |ui| ui.button(cancel_label))
                .inner
                .clicked()
            {
                self.cancel();
                ui.ctx().request_repaint();
                return;
            }
        }
        if busy {
            ui.weak(t("正在处理模拟步骤…", "Processing this simulated step…"));
        }
        if let Some(action) = action {
            self.submit(action);
            ui.ctx().request_repaint();
        }
    }

    fn submit(&self, cmd: Command) -> bool {
        let Some(tx) = &self.tx else {
            return false;
        };
        let mut state = lock(&self.shared.status);
        if state.closed || state.cancel || state.busy || !valid_command(&state.stage, cmd) {
            return false;
        }
        if tx.try_send(cmd).is_err() {
            state.stage = Stage::Failed;
            return false;
        }
        state.busy = true;
        // Immediately distinguish queued Begin from a usable scan stage.
        if matches!(cmd, Command::Begin) {
            state.stage = Stage::Preparing;
        }
        true
    }

    fn cancel(&self) {
        {
            let mut state = lock(&self.shared.status);
            if state.closed || state.cancel || (!state.busy && !is_active(&state.stage)) {
                return;
            }
            state.cancel = true;
        }
        self.shared.interrupt.notify_one();
    }

    /// Clear visible state and request worker cleanup immediately. The
    /// caller's post-window Cleanup is solely responsible for the join.
    pub fn request_close(&mut self) {
        {
            let mut state = lock(&self.shared.status);
            state.closed = true;
            state.busy = false;
            state.stage = Stage::Idle;
        }
        drop(self.tx.take());
        self.shared.interrupt.notify_one();
    }
}

impl Drop for ControllerLoginHost {
    fn drop(&mut self) {
        self.request_close();
    }
}

fn can_begin(stage: &Stage) -> bool {
    matches!(
        stage,
        Stage::Idle
            | Stage::OwnRoomReady { .. }
            | Stage::AccountSavedWithoutRoom { .. }
            | Stage::Expired
            | Stage::Canceled
            | Stage::Failed
    )
}

fn is_active(stage: &Stage) -> bool {
    matches!(
        stage,
        Stage::Preparing
            | Stage::WaitingForScan
            | Stage::WaitingForConfirmation
            | Stage::AccountSavedResolvingRoom { .. }
    )
}

fn valid_command(stage: &Stage, cmd: Command) -> bool {
    match cmd {
        Command::Begin => can_begin(stage),
        Command::Scan => matches!(stage, Stage::WaitingForScan),
        Command::Confirm | Command::ConfirmWithoutRoom => {
            matches!(stage, Stage::WaitingForConfirmation)
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|err| err.into_inner())
}

fn publish(shared: &Shared, stage: Stage, wake: &impl Fn()) {
    let mut state = lock(&shared.status);
    if state.closed || state.cancel {
        return;
    }
    state.stage = stage;
    state.busy = false;
    drop(state);
    wake();
}

async fn run(
    mut rx: mpsc::Receiver<Command>,
    shared: &Shared,
    wake: &impl Fn(),
) -> Result<(), String> {
    let mut fixture: Option<NativeLoginFixture> = None;
    let mut skipped_begin = false;
    loop {
        let (closed, cancelling) = {
            let state = lock(&shared.status);
            (state.closed, state.cancel)
        };
        if closed {
            break;
        }
        if cancelling {
            // The canceled command can be a queued Begin while the same
            // actor still owns its previous completed ticket. In that case
            // never show that previous ticket as the outcome of the new one.
            let queued = rx.try_recv().ok(); // capacity 1, no new submits while cancel is pending
            let discarded_begin =
                std::mem::take(&mut skipped_begin) || matches!(queued, Some(Command::Begin));
            let stage = retire_attempt(fixture.as_mut(), discarded_begin);
            let mut state = lock(&shared.status);
            if state.closed {
                break;
            }
            state.cancel = false;
            state.stage = stage;
            state.busy = false;
            drop(state);
            wake();
            continue;
        }

        // One deadline wake from the actual current ticket, never polling and
        // never deriving a second time-to-live in the shell.
        let deadline = fixture.as_ref().and_then(NativeLoginFixture::deadline);
        if deadline.is_none()
            && let Some(fixture) = &fixture
        {
            // Asking the controller for its deadline can itself retire a
            // just-expired ticket. Reflect that before parking indefinitely.
            publish_expiry(shared, &mut rx, fixture.snapshot(), wake);
        }
        let cmd = tokio::select! {
            biased;
            _=shared.interrupt.notified()=>continue,
            _=wait_for_deadline(deadline)=>{
                if let Some(fixture)=&fixture {
                    publish_expiry(shared,&mut rx,fixture.snapshot(),wake);
                }
                continue;
            }
            cmd=rx.recv()=>match cmd {Some(cmd)=>cmd,None=>break},
        };
        {
            let state = lock(&shared.status);
            if state.closed {
                break;
            }
            if state.cancel {
                skipped_begin = matches!(cmd, Command::Begin);
                continue;
            }
        }
        // This lock check is the command's ownership boundary. If cancel
        // arrives afterward, settle the finite mock mutation then cancel
        // the same ticket. Never abandon a controller commit future.
        let outcome = execute(&mut fixture, cmd).await;
        publish(shared, outcome, wake);
    }
    if let Some(fixture) = fixture {
        fixture
            .close()
            .map_err(|_| "无法清理模拟登录临时档案".to_owned())?;
    }
    Ok(())
}

fn publish_expiry(
    shared: &Shared,
    rx: &mut mpsc::Receiver<Command>,
    stage: Stage,
    wake: &impl Fn(),
) {
    if stage != Stage::Expired {
        return;
    }
    let mut state = lock(&shared.status);
    if state.closed
        || state.cancel
        || !matches!(
            state.stage,
            Stage::WaitingForScan | Stage::WaitingForConfirmation
        )
    {
        return;
    }
    // Retire the sole queued scan/confirmation before enabling Begin.
    // The status lock prevents replacing it with a new valid command here.
    let _ = rx.try_recv();
    state.stage = Stage::Expired;
    state.busy = false;
    drop(state);
    wake();
}

fn retire_attempt(fixture: Option<&mut NativeLoginFixture>, discarded_begin: bool) -> Stage {
    if discarded_begin {
        return Stage::Canceled;
    }
    let Some(fixture) = fixture else {
        return Stage::Canceled;
    };
    fixture.cancel();
    fixture.snapshot()
}

async fn wait_for_deadline(deadline: Option<std::time::Instant>) {
    match deadline {
        Some(deadline) => tokio::time::sleep_until(deadline.into()).await,
        None => std::future::pending().await,
    }
}

async fn execute(slot: &mut Option<NativeLoginFixture>, cmd: Command) -> Stage {
    if matches!(cmd, Command::Begin) && slot.is_none() {
        match NativeLoginFixture::open() {
            Ok(fixture) => *slot = Some(fixture),
            Err(_) => return Stage::Failed,
        }
    }
    let Some(fixture) = slot.as_mut() else {
        return Stage::Failed;
    };
    let result = match cmd {
        Command::Begin => fixture.begin(),
        Command::Scan => fixture.simulate_scan().await,
        Command::Confirm => fixture.simulate_confirm().await,
        Command::ConfirmWithoutRoom => fixture.simulate_confirm_without_room().await,
    };
    let stage = fixture.snapshot();
    // A typed retained-account outcome is substantive even when lookup fails.
    if result.is_ok()
        || matches!(
            stage,
            Stage::Expired | Stage::Canceled | Stage::AccountSavedWithoutRoom { .. }
        )
    {
        stage
    } else {
        Stage::Failed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn await_stage(host: &ControllerLoginHost, want: impl Fn(Stage) -> bool) -> Stage {
        let deadline = Instant::now() + Duration::from_secs(6);
        loop {
            let state = lock(&host.shared.status);
            if !state.busy && !state.cancel && want(state.stage) {
                return state.stage;
            }
            assert!(
                Instant::now() < deadline,
                "simulated controller stage was not acknowledged"
            );
            drop(state);
            thread::sleep(Duration::from_millis(3));
        }
    }

    fn frame(
        host: &mut ControllerLoginHost,
        ctx: &egui::Context,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(310., 480.),
                )),
                events,
                ..Default::default()
            },
            |ui| host.show(ui, true),
        );
        assert!(
            out.platform_output.commands.is_empty(),
            "simulated login must not request clipboard or browser actions"
        );
        out.textures_delta.clear();
        out
    }

    fn label_center(shape: &egui::Shape, label: &str) -> Option<egui::Pos2> {
        match shape {
            egui::Shape::Text(text) if text.galley.text() == label => {
                Some(text.pos + text.galley.size() * 0.5)
            }
            egui::Shape::Vec(children) => {
                children.iter().find_map(|shape| label_center(shape, label))
            }
            _ => None,
        }
    }

    fn find_label(out: &egui::FullOutput, label: &str) -> Option<egui::Pos2> {
        out.shapes
            .iter()
            .find_map(|shape| label_center(&shape.shape, label))
    }

    fn press(host: &mut ControllerLoginHost, ctx: &egui::Context, label: &str) {
        let pos = find_label(&frame(host, ctx, vec![]), label)
            .unwrap_or_else(|| panic!("QA control not displayed: {label}"));
        for pressed in [true, false] {
            frame(
                host,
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

    fn reach_confirmation(host: &mut ControllerLoginHost, ctx: &egui::Context) {
        press(host, ctx, "Start simulated sign-in");
        await_stage(host, |s| s == Stage::WaitingForScan);
        let out = frame(host, ctx, vec![]);
        assert!(find_label(&out, "Confirm test account").is_none());
        assert!(
            find_label(
                &out,
                "No QR code is shown. Use the button to simulate a scan."
            )
            .is_some()
        );
        assert!(
            !out.shapes
                .iter()
                .any(|shape| matches!(shape.shape, egui::Shape::Mesh(_)))
        );
        press(host, ctx, "Simulate scan");
        await_stage(host, |s| s == Stage::WaitingForConfirmation);
    }

    #[test]
    fn real_headless_pane_exercises_room_no_room_and_cancellation() {
        let cleanup = Cleanup::default();
        let mut host = ControllerLoginHost::open(|| {}, cleanup.clone()).unwrap();
        let ctx = egui::Context::default();
        assert!(!host.submit(Command::Confirm));
        reach_confirmation(&mut host, &ctx);
        press(&mut host, &ctx, "Confirm test account");
        let valid = await_stage(&host, |s| matches!(s, Stage::OwnRoomReady { .. }));
        let Stage::OwnRoomReady { uid, room } = valid else {
            unreachable!();
        };
        assert!(uid > 0 && room > 0);
        let rendered = frame(&mut host, &ctx, vec![]);
        assert!(find_label(&rendered, "This test account’s room is verified.").is_some());

        // Same worker/profile continues to hold the former room; a new
        // no-room result must not present it as the new ticket's room.
        reach_confirmation(&mut host, &ctx);
        press(&mut host, &ctx, "Confirm account and simulate no room");
        let without_room = await_stage(&host, |s| {
            matches!(s, Stage::AccountSavedWithoutRoom { .. })
        });
        assert_eq!(
            without_room,
            Stage::AccountSavedWithoutRoom {
                uid,
                reason: RoomFailure::Missing
            }
        );
        let rendered = frame(&mut host, &ctx, vec![]);
        assert!(find_label(&rendered, "Test account retained; room not verified.").is_some());
        assert!(find_label(&rendered, &format!("Test room: {room}")).is_none());

        reach_confirmation(&mut host, &ctx);
        press(&mut host, &ctx, "Cancel test scan");
        await_stage(&host, |s| s == Stage::Canceled);
        assert!(!host.submit(Command::Confirm));
        host.request_close();
        assert!(!host.submit(Command::Begin));
        cleanup.finish(Duration::from_secs(2)).unwrap();
    }

    #[test]
    fn canceled_unstarted_begin_does_not_resurface_the_previous_room() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let mut fixture = NativeLoginFixture::open().unwrap();
        fixture.begin().unwrap();
        rt.block_on(fixture.simulate_scan()).unwrap();
        rt.block_on(fixture.simulate_confirm()).unwrap();
        assert!(matches!(fixture.snapshot(), Stage::OwnRoomReady { .. }));
        assert_eq!(retire_attempt(Some(&mut fixture), true), Stage::Canceled);
        fixture.close().unwrap();
    }

    #[test]
    fn publishing_expiry_discards_already_queued_scan_before_enabling_retry() {
        let shared = Shared {
            status: Mutex::new(Visible {
                stage: Stage::WaitingForScan,
                busy: true,
                cancel: false,
                closed: false,
            }),
            interrupt: Notify::new(),
        };
        let (tx, mut rx) = mpsc::channel(1);
        tx.try_send(Command::Scan).ok().unwrap();
        publish_expiry(&shared, &mut rx, Stage::Expired, &|| {});
        assert!(rx.try_recv().is_err());
        assert_eq!(lock(&shared.status).stage, Stage::Expired);
        assert!(!lock(&shared.status).busy);
    }
}
