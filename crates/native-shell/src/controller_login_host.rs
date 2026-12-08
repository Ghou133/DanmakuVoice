//! Explicit native QA pane for the typed controller's synthetic login.
//! All storage and controller commands belong to one background owner. The
//! window has no account/service inputs, original QR raster, URL or provider.
use crate::bridge::Cleanup;
use danmakuvoice::{
    NativeBiliRoomFailure as RoomFailure, NativeLoginFixture, NativeLoginStage as Stage,
};
use eframe::egui;
use std::{
    fmt,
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

/// A capability for one successful simulated sign-in, never for a numeric
/// room or account. Repeated confirmations of the same fixture get new IDs.
#[derive(Clone)]
pub(crate) struct RoomAuthorization(Arc<()>);

impl PartialEq for RoomAuthorization {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
impl Eq for RoomAuthorization {}
impl fmt::Debug for RoomAuthorization {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RoomAuthorization(..)")
    }
}

struct Request {
    command: Command,
    attempt: RoomAuthorization,
}

struct Visible {
    stage: Stage,
    attempt: Option<RoomAuthorization>,
    busy: bool,
    cancel: bool,
    closed: bool,
}

impl Visible {
    fn idle() -> Self {
        Self {
            stage: Stage::Idle,
            attempt: None,
            busy: false,
            cancel: false,
            closed: false,
        }
    }
}

struct Shared {
    status: Mutex<Visible>,
    interrupt: Notify,
}

pub struct ControllerLoginHost {
    shared: Arc<Shared>,
    tx: Option<mpsc::Sender<Request>>,
}

impl ControllerLoginHost {
    /// No profile is created on the GUI thread, or just by opening the pane.
    /// Shutdown ownership is registered before any command can be accepted.
    pub fn open(wake: impl Fn() + Send + Sync + 'static, cleanup: Cleanup) -> Result<Self, String> {
        let shared = Arc::new(Shared {
            status: Mutex::new(Visible::idle()),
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
                    Err(_) => publish_worker_failure(&state, &wake),
                }
            })
            .map_err(|_| "无法启动模拟登录后台".to_owned())?;
        cleanup.register(worker)?;
        Ok(Self {
            shared,
            tx: Some(tx),
        })
    }

    /// The consuming screen compares this exact capability, not account or
    /// room IDs, with the current value before rendering queued results.
    pub(crate) fn authorized_room(&self) -> Option<RoomAuthorization> {
        let state = lock(&self.shared.status);
        if state.closed
            || state.cancel
            || state.busy
            || !matches!(state.stage, Stage::OwnRoomReady { .. })
        {
            return None;
        }
        state.attempt.clone()
    }

    pub fn show(&mut self, ui: &mut egui::Ui, english: bool) {
        let t = |zh, en| if english { en } else { zh };
        ui.label(t(
            "仅限本机 QA 模拟。不连接平台，也不保存真实账号。",
            "Local QA simulation. No platform connection or real account saved.",
        ));
        ui.separator();
        let (stage, busy, cancel, closed, ready_attempt) = {
            let view = lock(&self.shared.status);
            let ready_attempt = if matches!(view.stage, Stage::OwnRoomReady { .. }) {
                view.attempt.clone()
            } else {
                None
            };
            (
                view.stage,
                view.busy,
                view.cancel,
                view.closed,
                ready_attempt,
            )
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
            // Defer this until after actions may withdraw the room.
            Stage::OwnRoomReady { .. } => {}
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
                ui.weak(t(
                    "取消或撤销授权不会移除此前保存的测试账号。",
                    "Canceling or withdrawing access does not remove any previously saved test account.",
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
        if can_cancel(stage, busy) {
            let cancel_label = match stage {
                Stage::OwnRoomReady { .. } => {
                    t("撤销测试房间授权", "Withdraw test room authorization")
                }
                Stage::AccountSavedResolvingRoom { .. } => t("取消查找房间", "Cancel room lookup"),
                _ => t("取消测试扫码", "Cancel test scan"),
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
        // Draw verified details only for the exact authority that was
        // current at the beginning of this frame and survived its actions.
        if let (Stage::OwnRoomReady { uid, room }, Some(attempt)) = (stage, ready_attempt)
            && self.authorized_room().as_ref() == Some(&attempt)
        {
            ui.strong(t(
                "已核验本次测试账号的房间。",
                "This test account’s room is verified.",
            ));
            ui.label(format!("{}: {uid}", t("测试 UID", "Test UID")));
            ui.label(format!("{}: {room}", t("测试房间", "Test room")));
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
        let attempt = if matches!(cmd, Command::Begin) {
            RoomAuthorization(Arc::new(()))
        } else if let Some(attempt) = &state.attempt {
            attempt.clone()
        } else {
            return false;
        };
        match tx.try_send(Request {
            command: cmd,
            attempt: attempt.clone(),
        }) {
            Ok(()) => {}
            Err(mpsc::error::TrySendError::Full(_)) => return false,
            Err(mpsc::error::TrySendError::Closed(_)) => {
                state.attempt = None;
                state.stage = Stage::Failed;
                return false;
            }
        }
        state.busy = true;
        // An accepted Begin retires the old authorization in the same lock
        // as queuing the new request, even before the actor can read it.
        if matches!(cmd, Command::Begin) {
            state.attempt = Some(attempt);
            state.stage = Stage::Preparing;
        }
        true
    }

    fn cancel(&self) {
        {
            let mut state = lock(&self.shared.status);
            if state.closed || state.cancel || !can_cancel(state.stage, state.busy) {
                return;
            }
            state.attempt = None;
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
            state.attempt = None;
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

fn can_cancel(stage: Stage, busy: bool) -> bool {
    busy || is_active(&stage) || matches!(stage, Stage::OwnRoomReady { .. })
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

fn publish_worker_failure(shared: &Shared, wake: &impl Fn()) {
    let mut state = lock(&shared.status);
    if state.closed || state.cancel {
        return;
    }
    state.attempt = None;
    state.stage = Stage::Failed;
    state.busy = false;
    drop(state);
    wake();
}

fn publish(shared: &Shared, request: &Request, stage: Stage, wake: &impl Fn()) {
    let mut state = lock(&shared.status);
    if state.closed
        || state.cancel
        || !state.busy
        || state.attempt.as_ref() != Some(&request.attempt)
    {
        return;
    }
    // A previously configured room is not proof. Only the actual confirm
    // operation for this attempt may publish a verified room.
    let stage = if matches!(stage, Stage::OwnRoomReady { .. })
        && !matches!(request.command, Command::Confirm)
    {
        Stage::Failed
    } else {
        stage
    };
    if !is_active(&stage) && !matches!(stage, Stage::OwnRoomReady { .. }) {
        state.attempt = None;
    }
    state.stage = stage;
    state.busy = false;
    drop(state);
    wake();
}

async fn run(
    mut rx: mpsc::Receiver<Request>,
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
            let discarded_begin = std::mem::take(&mut skipped_begin)
                || queued.is_some_and(|request| matches!(request.command, Command::Begin));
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
        let request = tokio::select! {
            biased;
            _=shared.interrupt.notified()=>continue,
            _=wait_for_deadline(deadline)=>{
                if let Some(fixture)=&fixture {
                    publish_expiry(shared,&mut rx,fixture.snapshot(),wake);
                }
                continue;
            }
            request=rx.recv()=>match request {Some(request)=>request,None=>break},
        };
        {
            let state = lock(&shared.status);
            if state.closed {
                break;
            }
            if state.cancel {
                skipped_begin = matches!(request.command, Command::Begin);
                continue;
            }
            if state.attempt.as_ref() != Some(&request.attempt) {
                continue;
            }
        }
        // This lock check is the command's ownership boundary. If cancel
        // arrives afterward, settle the finite mock mutation then cancel
        // the same ticket. Never abandon a controller commit future.
        let outcome = execute(&mut fixture, request.command).await;
        publish(shared, &request, outcome, wake);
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
    rx: &mut mpsc::Receiver<Request>,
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
    state.attempt = None;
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
    match fixture.snapshot() {
        // The controller intentionally does not log out a completed mock
        // account. Withdrawing its shell authorization must still hide room.
        Stage::OwnRoomReady { .. } | Stage::Idle => Stage::Canceled,
        stage => stage,
    }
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

    fn press(host: &mut ControllerLoginHost, ctx: &egui::Context, label: &str) -> egui::FullOutput {
        let pos = find_label(&frame(host, ctx, vec![]), label)
            .unwrap_or_else(|| panic!("QA control not displayed: {label}"));
        let mut click = |pressed| {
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
            )
        };
        click(true);
        click(false)
    }

    fn assert_room_details_hidden(out: &egui::FullOutput, uid: u64, room: u64) {
        assert!(find_label(out, "This test account’s room is verified.").is_none());
        assert!(find_label(out, &format!("Test UID: {uid}")).is_none());
        assert!(find_label(out, &format!("Test room: {room}")).is_none());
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
        assert!(host.authorized_room().is_some());
        let Stage::OwnRoomReady { uid, room } = valid else {
            unreachable!();
        };
        assert!(uid > 0 && room > 0);
        let rendered = frame(&mut host, &ctx, vec![]);
        assert!(find_label(&rendered, "This test account’s room is verified.").is_some());
        assert!(find_label(&rendered, &format!("Test room: {room}")).is_some());

        let withdrawn = press(&mut host, &ctx, "Withdraw test room authorization");
        assert_room_details_hidden(&withdrawn, uid, room);
        assert!(host.authorized_room().is_none());
        await_stage(&host, |s| s == Stage::Canceled);
        let canceled = frame(&mut host, &ctx, vec![]);
        assert!(find_label(&canceled, "This simulated sign-in was canceled.").is_some());
        assert!(find_label(
            &canceled,
            "Canceling or withdrawing access does not remove any previously saved test account.",
        ).is_some());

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
        assert!(host.authorized_room().is_none());
        let rendered = frame(&mut host, &ctx, vec![]);
        assert!(find_label(&rendered, "Test account retained; room not verified.").is_some());
        assert!(find_label(&rendered, &format!("Test room: {room}")).is_none());

        reach_confirmation(&mut host, &ctx);
        press(&mut host, &ctx, "Cancel test scan");
        await_stage(&host, |s| s == Stage::Canceled);
        assert!(!host.submit(Command::Confirm));
        reach_confirmation(&mut host, &ctx);
        press(&mut host, &ctx, "Confirm test account");
        await_stage(&host, |s| matches!(s, Stage::OwnRoomReady { .. }));
        assert!(host.authorized_room().is_some());

        let restarted = press(&mut host, &ctx, "Start simulated sign-in");
        assert_room_details_hidden(&restarted, uid, room);
        assert!(host.authorized_room().is_none());
        await_stage(&host, |s| s == Stage::WaitingForScan);
        press(&mut host, &ctx, "Simulate scan");
        await_stage(&host, |s| s == Stage::WaitingForConfirmation);
        press(&mut host, &ctx, "Confirm test account");
        await_stage(&host, |s| matches!(s, Stage::OwnRoomReady { .. }));
        assert!(host.authorized_room().is_some());
        host.request_close();
        assert!(host.authorized_room().is_none());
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
    fn exact_room_authorization_is_withdrawn_before_replacement_and_late_publication() {
        // Drive the GUI/actor state boundary explicitly so the publication
        // ordering is deterministic; the separate pane test uses the actual
        // offline controller. Both attempts deliberately get the same room.
        let (tx, mut rx) = mpsc::channel(1);
        let mut host = ControllerLoginHost {
            shared: Arc::new(Shared {
                status: Mutex::new(Visible::idle()),
                interrupt: Notify::new(),
            }),
            tx: Some(tx),
        };
        let ready = Stage::OwnRoomReady {
            uid: 1,
            room: u64::MAX,
        };
        let mut submit = |host: &ControllerLoginHost, command| {
            assert!(host.submit(command));
            rx.try_recv()
                .expect("accepted command is in the actor slot")
        };
        let begin = submit(&host, Command::Begin);
        publish(&host.shared, &begin, Stage::WaitingForScan, &|| {});
        let scan = submit(&host, Command::Scan);
        publish(&host.shared, &scan, Stage::WaitingForConfirmation, &|| {});
        let first_confirm = submit(&host, Command::Confirm);
        assert!(host.authorized_room().is_none());
        publish(&host.shared, &first_confirm, ready, &|| {});
        let first = host.authorized_room().unwrap();
        assert_eq!(first, first.clone());

        let second_begin = submit(&host, Command::Begin);
        assert!(host.authorized_room().is_none());
        publish(&host.shared, &first_confirm, ready, &|| {}); // late A
        assert!(host.authorized_room().is_none());
        assert_eq!(lock(&host.shared.status).stage, Stage::Preparing);
        publish(&host.shared, &second_begin, Stage::WaitingForScan, &|| {});
        let scan = submit(&host, Command::Scan);
        publish(&host.shared, &scan, Stage::WaitingForConfirmation, &|| {});
        let second_confirm = submit(&host, Command::Confirm);
        publish(&host.shared, &second_confirm, ready, &|| {});
        let second = host.authorized_room().unwrap();
        assert_ne!(first, second);

        host.cancel();
        assert!(host.authorized_room().is_none());
        publish(&host.shared, &second_confirm, ready, &|| {});
        assert!(host.authorized_room().is_none());
        host.request_close();
        publish(&host.shared, &second_confirm, ready, &|| {});
        assert!(host.authorized_room().is_none());
    }

    #[test]
    fn publishing_expiry_discards_already_queued_scan_before_enabling_retry() {
        let shared = Shared {
            status: Mutex::new(Visible {
                stage: Stage::WaitingForScan,
                attempt: Some(RoomAuthorization(Arc::new(()))),
                busy: true,
                cancel: false,
                closed: false,
            }),
            interrupt: Notify::new(),
        };
        let (tx, mut rx) = mpsc::channel(1);
        let attempt = lock(&shared.status).attempt.clone().unwrap();
        tx.try_send(Request {
            command: Command::Scan,
            attempt,
        })
        .ok()
        .unwrap();
        publish_expiry(&shared, &mut rx, Stage::Expired, &|| {});
        assert!(rx.try_recv().is_err());
        assert_eq!(lock(&shared.status).stage, Stage::Expired);
        assert!(!lock(&shared.status).busy);
    }
}
