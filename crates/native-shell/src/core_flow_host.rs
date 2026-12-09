//! QA-only composition: a verified simulated sign-in owns one announcement
//! session. Its on-screen page and proof are read from the SAME engine fixture.
//! No general controller, platform account, real provider, or audio output.
use crate::{
    core_flow_status::Stage,
    live_fixture::Status,
    onboarding::qa_login::{SyntheticSignIn, VerifiedSignIn},
};
use danmakuvoice::HistoryPage;
use danmakuvoice_engine::live::synthetic::{
    SyntheticAnnouncementPreview, SyntheticAnnouncementReceipt,
};
use eframe::egui;
use std::{
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use tokio::{sync::oneshot, time::timeout};

const FLOW_BUDGET: Duration = Duration::from_secs(12);
const STOP_BUDGET: Duration = Duration::from_secs(2);

enum Phase {
    SignIn(Box<SyntheticSignIn>),
    Flow(Result<AnnouncementWorker, String>),
    Closed,
}

enum StartProof {
    // The self-contained --qa-core-flow must still verify its own attempt.
    Simulated(VerifiedSignIn),
    // The controller-driven QA flow validates its own attempt first and
    // explicitly opens the same isolated memory worker.
    ConfirmedRoom,
}

pub struct CoreFlowHost {
    phase: Phase,
    waiting: Option<StartProof>,
    retiring: Option<AnnouncementWorker>,
    control: RunControl,
}

impl Default for CoreFlowHost {
    fn default() -> Self {
        Self {
            phase: Phase::SignIn(Box::new(SyntheticSignIn::new())),
            waiting: None,
            retiring: None,
            control: Default::default(),
        }
    }
}

impl CoreFlowHost {
    pub fn show(&mut self, ui: &mut egui::Ui, english: bool) {
        self.start_current(ui.ctx());
        if let Phase::SignIn(login) = &mut self.phase
            && self.waiting.is_none()
        {
            if let Some(verified) = login.show(ui, english) {
                self.accept(verified, ui.ctx());
            }
            return;
        }
        if matches!(self.phase, Phase::Closed) {
            return;
        }
        self.stage().show(ui, english);
        if ui
            .button(if english {
                "Sign out and reset QA session"
            } else {
                "退出模拟账号并重置"
            })
            .clicked()
        {
            self.sign_out();
            ui.ctx().request_repaint();
        }
    }

    fn accept(&mut self, receipt: VerifiedSignIn, ctx: &egui::Context) {
        let Phase::SignIn(login) = &self.phase else {
            return;
        };
        // Old attempts cannot cross a restart even with the same fake IDs.
        if self.waiting.is_some() || !login.owns_verified(&receipt) {
            return;
        }
        self.waiting = Some(StartProof::Simulated(receipt));
        self.start_current(ctx);
    }

    /// Queue one isolated memory announcement after the caller verifies its
    /// current controller attempt and room. Does not log in or receive from
    /// the network: the actor receives only fixed synthetic fixture events.
    /// Call start_current from the update loop to install the repaint wake.
    pub(crate) fn begin_confirmed_room(&mut self) {
        if matches!(self.phase, Phase::SignIn(_)) && self.waiting.is_none() {
            self.waiting = Some(StartProof::ConfirmedRoom);
        }
    }

    pub(crate) fn start_current(&mut self, ctx: &egui::Context) {
        // The retiring actor publishes its shutdown acknowledgment after
        // stopping the preview and dropping the runtime. It wakes egui once;
        // randomized delays, repaint polling and GUI-thread joins aren't needed.
        if let Some(worker) = &self.retiring {
            if !worker.workload_ended() {
                return;
            }
            self.retiring = None;
        }
        let Some(proof) = self.waiting.take() else {
            return;
        };
        let Phase::SignIn(login) = &self.phase else {
            return;
        };
        if let StartProof::Simulated(receipt) = proof
            && !login.owns_verified(&receipt)
        {
            return;
        }
        let ctx = ctx.clone();
        self.phase = Phase::Flow(AnnouncementWorker::open(
            std::mem::take(&mut self.control),
            move || ctx.request_repaint(),
        ));
    }

    pub fn page(&self) -> Option<Arc<HistoryPage>> {
        match &self.phase {
            Phase::Flow(Ok(worker)) => worker.page(),
            _ => None,
        }
    }

    /// Read a controller frame as one publication: a completed stage and
    /// its history page can never come from different worker states.
    pub(crate) fn presentation(&self) -> (Stage, Option<Arc<HistoryPage>>) {
        match &self.phase {
            Phase::Flow(Ok(worker)) => worker.presentation(),
            _ => (self.stage(), None),
        }
    }

    /// Preserves the shell's separate display-only synthetic feed status API.
    pub fn status(&self) -> Option<Status> {
        match &self.phase {
            Phase::SignIn(_) if self.waiting.is_some() => Some(Status::Starting),
            Phase::SignIn(_) => None,
            Phase::Flow(Ok(worker)) => Some(worker.status()),
            Phase::Flow(Err(error)) => Some(Status::Failed(error.clone())),
            Phase::Closed => Some(Status::Closed),
        }
    }

    pub fn stage(&self) -> Stage {
        if let Phase::Flow(Ok(worker)) = &self.phase {
            return worker.stage();
        }
        match self.status() {
            None => Stage::AwaitSignIn,
            Some(Status::Starting) => Stage::AnnouncementPending,
            Some(Status::Failed(_)) => Stage::AnnouncementFailed,
            Some(Status::Closed) => Stage::Closed,
            Some(Status::Ready) => Stage::AnnouncementFailed, // No proof in this branch.
        }
    }

    pub fn sign_out(&mut self) {
        if matches!(self.phase, Phase::Closed) {
            return;
        }
        self.waiting = None;
        let previous = std::mem::replace(
            &mut self.phase,
            Phase::SignIn(Box::new(SyntheticSignIn::new())),
        );
        if let Phase::Flow(Ok(mut worker)) = previous {
            worker.close_now();
            // A fresh workload cannot start until this one retires. The
            // sign-in panel itself remains responsive while cleanup runs.
            debug_assert!(self.retiring.is_none());
            self.retiring = Some(worker);
        }
    }

    pub fn try_close(&mut self, budget: Duration) -> Result<(), String> {
        self.waiting = None;
        let start = Instant::now();
        let active = match std::mem::replace(&mut self.phase, Phase::Closed) {
            Phase::Flow(Ok(mut worker)) => worker.try_close(budget),
            _ => Ok(()),
        };
        let retired = self.retiring.take().map_or(Ok(()), |mut worker| {
            worker.try_close(budget.saturating_sub(start.elapsed()))
        });
        active.and(retired)
    }
}

#[derive(Default)]
struct RunControl {
    #[cfg(test)]
    hold: Option<TestHold>,
}

#[cfg(test)]
struct TestHold {
    parked: std::sync::mpsc::Sender<()>,
    release: oneshot::Receiver<()>,
}

impl RunControl {
    async fn before_receipt(&mut self) {
        #[cfg(test)]
        if let Some(hold) = self.hold.take() {
            let _ = hold.parked.send(());
            let _ = hold.release.await;
        }
    }
}

struct Completion {
    page: Arc<HistoryPage>,
    proof: SyntheticAnnouncementReceipt,
}

enum Published {
    Starting,
    Ready(Completion),
    Failed(String),
    Closed,
}

struct AnnouncementWorker {
    published: Arc<Mutex<Published>>,
    stop: Option<oneshot::Sender<()>>,
    ended: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl AnnouncementWorker {
    fn open(control: RunControl, wake: impl Fn() + Send + Sync + 'static) -> Result<Self, String> {
        let published = Arc::new(Mutex::new(Published::Starting));
        let out = published.clone();
        let ended = Arc::new(AtomicBool::new(false));
        let ready = ended.clone();
        let (stop, cancelled) = oneshot::channel();
        let worker = thread::Builder::new()
            .name("danmakuvoice-qa-core-announcement".into())
            .spawn(move || {
                // Device-free engine uses a single bounded fake loopback service.
                // Runtime is destroyed before the host's shutdown acknowledgment.
                let result = match tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    Ok(rt) => rt.block_on(produce(cancelled, control)),
                    Err(_) => Err("无法启动内存播报后台".into()),
                };
                {
                    let mut current = lock(&out);
                    if !matches!(*current, Published::Closed) {
                        *current = match result {
                            Ok(Some(done)) => Published::Ready(done),
                            Ok(None) => Published::Closed,
                            Err(error) => Published::Failed(error),
                        };
                    }
                }
                ready.store(true, Ordering::Release);
                wake();
            })
            .map_err(|_| "无法创建内存播报后台".to_owned())?;
        Ok(Self {
            published,
            stop: Some(stop),
            ended,
            worker: Some(worker),
        })
    }

    fn page(&self) -> Option<Arc<HistoryPage>> {
        match &*lock(&self.published) {
            Published::Ready(done) => Some(done.page.clone()),
            _ => None,
        }
    }

    fn presentation(&self) -> (Stage, Option<Arc<HistoryPage>>) {
        match &*lock(&self.published) {
            Published::Starting if self.workload_ended() => (Stage::AnnouncementFailed, None),
            Published::Starting => (Stage::AnnouncementPending, None),
            Published::Ready(done) => {
                let stage = Stage::from_verified_frames(done.proof.frames);
                let page = matches!(stage, Stage::MemoryPcm(_)).then(|| done.page.clone());
                (stage, page)
            }
            Published::Failed(_) => (Stage::AnnouncementFailed, None),
            Published::Closed => (Stage::Closed, None),
        }
    }

    fn status(&self) -> Status {
        match &*lock(&self.published) {
            Published::Starting if self.workload_ended() => {
                Status::Failed("内存播报后台已退出".into())
            }
            Published::Starting => Status::Starting,
            Published::Ready(_) => Status::Ready,
            Published::Failed(error) => Status::Failed(error.clone()),
            Published::Closed => Status::Closed,
        }
    }

    fn stage(&self) -> Stage {
        match &*lock(&self.published) {
            Published::Starting if self.workload_ended() => Stage::AnnouncementFailed,
            Published::Starting => Stage::AnnouncementPending,
            Published::Ready(done) => Stage::from_verified_frames(done.proof.frames),
            Published::Failed(_) => Stage::AnnouncementFailed,
            Published::Closed => Stage::Closed,
        }
    }

    fn workload_ended(&self) -> bool {
        self.ended.load(Ordering::Acquire)
            || self.worker.as_ref().is_none_or(JoinHandle::is_finished)
    }

    fn close_now(&mut self) {
        *lock(&self.published) = Published::Closed;
        drop(self.stop.take());
    }

    fn try_close(&mut self, budget: Duration) -> Result<(), String> {
        self.close_now();
        let start = Instant::now();
        while let Some(worker) = &self.worker {
            if worker.is_finished() {
                return self
                    .worker
                    .take()
                    .unwrap()
                    .join()
                    .map_err(|_| "内存播报后台异常退出".into());
            }
            let remaining = budget.saturating_sub(start.elapsed());
            if remaining.is_zero() {
                return Err("内存播报后台关闭超时".into());
            }
            thread::sleep(remaining.min(Duration::from_millis(8)));
        }
        Ok(())
    }
}

impl Drop for AnnouncementWorker {
    fn drop(&mut self) {
        self.close_now();
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

async fn produce(
    mut cancelled: oneshot::Receiver<()>,
    mut control: RunControl,
) -> Result<Option<Completion>, String> {
    let mut preview = tokio::select! {
        biased;
        _=&mut cancelled=>return Ok(None),
        result=timeout(FLOW_BUDGET,SyntheticAnnouncementPreview::start())=>
            result.map_err(|_|"内存播报初始化超时".to_string())?.map_err(|error|error.to_string())?,
    };
    let completed = tokio::select! {
        biased;
        _=&mut cancelled=>Ok(None),
        result=timeout(FLOW_BUDGET,receive_completion(&mut preview,&mut control))=>
            result.map_err(|_|"合成弹幕播报确认超时".to_string()).and_then(|r|r.map(Some)),
    };
    // Complete cleanup before allowing another verified session to start.
    timeout(STOP_BUDGET, preview.stop())
        .await
        .map_err(|_| "内存播报关闭超时".to_string())?
        .map_err(|error| error.to_string())?;
    completed
}

async fn receive_completion(
    preview: &mut SyntheticAnnouncementPreview,
    control: &mut RunControl,
) -> Result<Completion, String> {
    let tag = preview
        .enqueue_sample()
        .await
        .map_err(|error| error.to_string())?;
    control.before_receipt().await;
    let proof = preview
        .wait_receipt(&tag)
        .await
        .map_err(|error| error.to_string())?;
    let page = preview
        .history_page(&tag, None, 64)
        .map_err(|error| error.to_string())?;
    // No memory status until the exact completed event can be identified on
    // this real page. A different session/event/job cannot be substituted.
    if proof.frames == 0
        || proof.job_id == 0
        || proof.tag.session_id() != tag.session_id()
        || proof.tag.event_id() != tag.event_id()
        || page.stats.session_id != tag.session_id()
        || !page
            .items
            .iter()
            .any(|row| row.event.platform_event_id.as_deref() == Some(tag.event_id()))
    {
        return Err("内存播报回执与当前归档不匹配".into());
    }
    Ok(Completion {
        page: Arc::new(page),
        proof,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn verified_receipt(host: &mut CoreFlowHost) -> VerifiedSignIn {
        let Phase::SignIn(login) = &mut host.phase else {
            panic!("host must await sign-in");
        };
        login.verify_for_host_test()
    }

    fn await_session(host: &mut CoreFlowHost, ctx: &egui::Context) -> Arc<HistoryPage> {
        let deadline = Instant::now() + Duration::from_secs(16);
        loop {
            host.start_current(ctx);
            if let Some(page) = host.page() {
                return page;
            }
            assert!(matches!(
                host.status(),
                Some(Status::Starting | Status::Ready)
            ));
            assert!(
                Instant::now() < deadline,
                "verified host never published its archive"
            );
            thread::sleep(Duration::from_millis(3));
        }
    }

    fn headless_frame(
        host: &mut CoreFlowHost,
        ctx: &egui::Context,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(480., 520.),
                )),
                events,
                ..Default::default()
            },
            |ui| host.show(ui, true),
        );
        assert!(out.platform_output.commands.is_empty());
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

    fn click(host: &mut CoreFlowHost, ctx: &egui::Context, label: &str) {
        let pos = headless_frame(host, ctx, Vec::new())
            .shapes
            .iter()
            .find_map(|shape| label_center(&shape.shape, label))
            .unwrap_or_else(|| panic!("missing QA control {label}"));
        for pressed in [true, false] {
            headless_frame(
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

    #[test]
    fn complete_guide_controls_publish_matching_memory_status_in_headless_egui() {
        let mut host = CoreFlowHost::default();
        let ctx = egui::Context::default();
        click(&mut host, &ctx, "Start simulated sign-in");
        click(&mut host, &ctx, "Simulate scan");
        click(&mut host, &ctx, "Confirm synthetic account");
        assert!(host.page().is_none());
        click(&mut host, &ctx, "Verify synthetic room");
        let page = await_session(&mut host, &ctx);
        assert_eq!(page.stats.messages, 1);
        assert_eq!(page.items.len(), 1);
        assert_eq!(
            page.items[0].event.platform_event_id.as_deref(),
            Some("synthetic-1")
        );
        let Stage::MemoryPcm(frames) = host.stage() else {
            panic!("expected verified memory PCM");
        };
        assert_eq!(frames.get(), 480);
        {
            let Phase::Flow(Ok(worker)) = &host.phase else {
                panic!("missing current QA worker");
            };
            let state = lock(&worker.published);
            let Published::Ready(done) = &*state else {
                panic!("missing complete proof");
            };
            assert!(done.proof.tag.session_id() == page.stats.session_id);
            assert_eq!(done.proof.tag.event_id(), "synthetic-1");
            assert!(done.proof.job_id > 0);
        }
        let out = headless_frame(&mut host, &ctx, Vec::new());
        let labels = [
            "QA · In-memory PCM verified".to_owned(),
            format!("{frames} PCM frames captured in memory."),
        ];
        for label in labels {
            assert!(
                out.shapes
                    .iter()
                    .any(|shape| label_center(&shape.shape, &label).is_some())
            );
        }
        click(&mut host, &ctx, "Sign out and reset QA session");
        assert!(host.page().is_none());
        assert_eq!(host.stage(), Stage::AwaitSignIn);
        host.try_close(Duration::from_secs(3)).unwrap();
    }

    #[test]
    fn verification_opens_once_and_sign_out_rejects_same_scope_replays() {
        let mut host = CoreFlowHost::default();
        let ctx = egui::Context::default();
        let old = verified_receipt(&mut host);
        assert!(host.page().is_none());
        host.accept(old.clone(), &ctx);
        let first = await_session(&mut host, &ctx);
        assert!(first.stats.messages > 0);
        host.accept(old.clone(), &ctx);
        assert!(Arc::ptr_eq(&first, &await_session(&mut host, &ctx)));
        host.sign_out();
        assert!(host.page().is_none());
        assert!(host.status().is_none());

        let fresh = verified_receipt(&mut host);
        assert!(old.generation() != fresh.generation());
        assert!(old.scope() == fresh.scope());
        host.accept(old, &ctx);
        assert!(host.page().is_none());
        assert!(host.status().is_none());
        host.accept(fresh.clone(), &ctx);
        let second = await_session(&mut host, &ctx);
        assert!(first.stats.session_id != second.stats.session_id);
        assert_eq!(
            host.stage(),
            Stage::from_verified_frames(match &host.phase {
                Phase::Flow(Ok(worker)) => {
                    let guard = lock(&worker.published);
                    let Published::Ready(done) = &*guard else {
                        panic!("expected a memory receipt");
                    };
                    assert!(done.proof.tag.session_id() == second.stats.session_id);
                    done.proof.frames
                }
                _ => unreachable!(),
            })
        );
        host.try_close(Duration::from_secs(3)).unwrap();
        host.sign_out();
        host.accept(fresh, &ctx);
        assert!(host.page().is_none());
        assert_eq!(host.status(), Some(Status::Closed));
    }

    #[test]
    fn controller_opens_only_after_explicit_begin_and_start_is_idempotent() {
        let mut host = CoreFlowHost::default();
        let ctx = egui::Context::default();
        for _ in 0..2 {
            host.start_current(&ctx);
            assert_eq!(host.stage(), Stage::AwaitSignIn);
            assert!(host.page().is_none());
        }
        host.begin_confirmed_room();
        host.begin_confirmed_room();
        assert!(matches!(host.phase, Phase::SignIn(_)));
        assert_eq!(host.status(), Some(Status::Starting));
        let (stage, page) = host.presentation();
        assert_eq!(stage, Stage::AnnouncementPending);
        assert!(page.is_none());
        let started = await_session(&mut host, &ctx);
        assert_eq!(started.stats.messages, 1);
        let (stage, page) = host.presentation();
        assert_eq!(stage, Stage::from_verified_frames(480));
        assert!(Arc::ptr_eq(&started, &page.unwrap()));
        host.begin_confirmed_room();
        let same = await_session(&mut host, &ctx);
        assert!(Arc::ptr_eq(&started, &same));
        host.try_close(Duration::from_secs(3)).unwrap();
        host.begin_confirmed_room();
        host.start_current(&ctx);
        let (stage, page) = host.presentation();
        assert_eq!(stage, Stage::Closed);
        assert!(page.is_none());
    }

    #[test]
    fn controller_reset_abandons_queued_start_and_never_publishes_a_retired_receipt() {
        let (parked, arrived) = std::sync::mpsc::channel();
        let (_keep_held, release) = oneshot::channel();
        let mut host = CoreFlowHost {
            control: RunControl {
                hold: Some(TestHold { parked, release }),
            },
            ..Default::default()
        };
        let ctx = egui::Context::default();
        host.begin_confirmed_room();
        host.sign_out(); // erase a begin that has not reached the update loop
        host.start_current(&ctx);
        assert_eq!(host.stage(), Stage::AwaitSignIn);
        host.begin_confirmed_room(); // only this newly confirmed room starts
        host.start_current(&ctx);
        arrived.recv_timeout(Duration::from_secs(9)).unwrap();
        let Phase::Flow(Ok(worker)) = &host.phase else {
            panic!("expected active controller-driven worker");
        };
        let old_publication = worker.published.clone();
        host.sign_out();
        assert!(host.retiring.is_some());
        assert!(matches!(*lock(&old_publication), Published::Closed));
        host.begin_confirmed_room();
        let page = await_session(&mut host, &ctx);
        assert_eq!(page.stats.messages, 1);
        assert!(host.retiring.is_none());
        assert!(matches!(*lock(&old_publication), Published::Closed));
        host.try_close(Duration::from_secs(3)).unwrap();
    }

    #[test]
    fn interrupted_real_announcement_never_reappears_after_verified_restart() {
        let (parked, arrived) = std::sync::mpsc::channel();
        let (_keep_held, release) = oneshot::channel();
        let mut host = CoreFlowHost {
            control: RunControl {
                hold: Some(TestHold { parked, release }),
            },
            ..Default::default()
        };
        let ctx = egui::Context::default();
        let old = verified_receipt(&mut host);
        host.accept(old.clone(), &ctx);
        arrived.recv_timeout(Duration::from_secs(9)).unwrap(); // real engine accepted the fixed event
        let Phase::Flow(Ok(worker)) = &host.phase else {
            panic!("expected active worker");
        };
        let old_publication = worker.published.clone();
        assert!(host.page().is_none());

        host.sign_out(); // cancels the parked receipt wait, never releases it
        assert!(matches!(*lock(&old_publication), Published::Closed));
        let new = verified_receipt(&mut host);
        host.accept(old, &ctx); // exact same fake credentials do not reauthorize old worker
        assert!(host.page().is_none());
        host.accept(new, &ctx);
        let new_page = await_session(&mut host, &ctx);
        assert!(new_page.stats.messages > 0);
        assert!(matches!(*lock(&old_publication), Published::Closed));
        assert!(host.retiring.is_none());
        host.try_close(Duration::from_secs(3)).unwrap();
    }
}
