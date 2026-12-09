//! Single-owner worker for explicitly opted-in OBS page previews.
//! Nothing opens a window, browser, production profile or listener by default.

use danmakuvoice::PreviewOverlay;
use std::{
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use tokio::sync::mpsc;

#[derive(Clone, Copy)]
pub enum Command {
    Start,
    Stop,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SubmitError {
    Busy,
    Closed,
}

/// Opaque identity for one local listener. A stale control can retain this
/// value without keeping the capability or making identities reusable.
#[derive(Clone)]
pub struct Generation(Arc<()>);

impl Generation {
    fn fresh() -> Self {
        Self(Arc::new(()))
    }
}

/// Safe to retain in a drawn frame: there is no URL in a status snapshot.
#[derive(Clone)]
pub enum Status {
    Idle,
    Starting,
    Running { generation: Generation, port: u16 },
    Stopping,
    Failed(String),
    Closed,
}

enum State {
    Display(Status),
    Active {
        generation: Generation,
        port: u16,
        url: Arc<str>,
        expires_at: Instant,
    },
}

impl State {
    fn visible(&self, now: Instant) -> Status {
        match self {
            Self::Display(s) => s.clone(),
            Self::Active {
                generation,
                port,
                expires_at,
                ..
            } if now < *expires_at => Status::Running {
                generation: generation.clone(),
                port: *port,
            },
            Self::Active { .. } => Status::Stopping,
        }
    }

    fn copyable(&self, expected: &Generation, now: Instant) -> Option<Arc<str>> {
        match self {
            Self::Active {
                generation,
                url,
                expires_at,
                ..
            } if now < *expires_at && Arc::ptr_eq(&generation.0, &expected.0) => Some(url.clone()),
            _ => None,
        }
    }
}

struct Shared {
    state: Mutex<State>,
    closing: AtomicBool,
    wake: Box<dyn Fn() + Send + Sync>,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|err| err.into_inner())
    }

    fn publish(&self, status: Status) {
        *self.state() = State::Display(if self.closing.load(Ordering::Acquire) {
            Status::Closed
        } else {
            status
        });
        (self.wake)();
    }
}

pub struct OverlayPreview {
    tx: Option<mpsc::Sender<Command>>,
    shared: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
}

impl OverlayPreview {
    /// Call only when showing the designated QA fixture, not from normal app
    /// startup. Even here the worker remains inert until an explicit Start.
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Result<Self, String> {
        let (tx, rx) = mpsc::channel(1);
        let shared = Arc::new(Shared {
            state: Mutex::new(State::Display(Status::Idle)),
            closing: AtomicBool::new(false),
            wake: Box::new(wake),
        });
        let state = shared.clone();
        let worker = thread::Builder::new()
            .name("offline-overlay-preview".into())
            .spawn(move || {
                let rt = match tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    Ok(rt) => rt,
                    Err(_) => {
                        state.publish(Status::Failed("本地预览后台无法启动".into()));
                        return;
                    }
                };
                // One long-lived block_on, even while the app sends no
                // commands. The local listener and expiry timer stay driven.
                rt.block_on(drive(rx, &state));
            })
            .map_err(|_| "无法启动本地叠加层预览后台".to_string())?;
        Ok(Self {
            tx: Some(tx),
            shared,
            worker: Some(worker),
        })
    }

    pub fn status(&self) -> Status {
        self.shared.state().visible(Instant::now())
    }

    /// Resolve the link only for a click on the current generation, while
    /// the worker's source deadline has not elapsed. The eventual OS
    /// clipboard write can still lag this check; stop/expiry does not clear
    /// the clipboard because other applications own its subsequent contents.
    pub fn copyable_url(&self, expected: &Generation) -> Option<Arc<str>> {
        let inner = self.shared.state();
        if self.shared.closing.load(Ordering::Acquire) {
            return None;
        }
        inner.copyable(expected, Instant::now())
    }

    /// None means the displayed generation was revoked before the click.
    pub fn copy_with(
        &self,
        expected: &Generation,
        write: impl FnOnce(&str) -> Result<(), ()>,
    ) -> Option<Result<(), ()>> {
        self.copyable_url(expected).map(|url| write(&url))
    }

    pub fn submit(&self, command: Command) -> Result<(), SubmitError> {
        let tx = self.tx.as_ref().ok_or(SubmitError::Closed)?;
        let mut state = self.shared.state();
        let visible = state.visible(Instant::now());
        if matches!(visible, Status::Starting | Status::Stopping) {
            return Err(SubmitError::Busy);
        }
        if matches!(visible, Status::Closed) || tx.is_closed() {
            return Err(SubmitError::Closed);
        }
        let action_status = match (visible, command) {
            (Status::Running { .. }, Command::Start) | (Status::Idle, Command::Stop) => {
                return Ok(());
            }
            (_, Command::Start) => Status::Starting,
            (_, Command::Stop) => Status::Stopping,
        };
        tx.try_send(command).map_err(|error| match error {
            mpsc::error::TrySendError::Full(_) => SubmitError::Busy,
            mpsc::error::TrySendError::Closed(_) => SubmitError::Closed,
        })?;
        *state = State::Display(action_status);
        Ok(())
    }

    /// Withdraw the address immediately and ask the worker to drain owned
    /// connections. This never waits on the GUI thread.
    pub fn close(&mut self) {
        self.shared.closing.store(true, Ordering::Release);
        *self.shared.state() = State::Display(Status::Closed);
        self.tx.take();
    }

    /// Optional bounded join after the host's window loop has already exited.
    pub fn wait_closed(&mut self, budget: Duration) -> Result<(), String> {
        self.close();
        let start = Instant::now();
        while let Some(worker) = &self.worker {
            if worker.is_finished() {
                return self
                    .worker
                    .take()
                    .unwrap()
                    .join()
                    .map_err(|_| "本地叠加层预览后台异常退出".into());
            }
            let remaining = budget.saturating_sub(start.elapsed());
            if remaining.is_zero() {
                return Err("本地叠加层预览后台关闭超时".into());
            }
            thread::sleep(remaining.min(Duration::from_millis(10)));
        }
        Ok(())
    }
}

impl Drop for OverlayPreview {
    fn drop(&mut self) {
        self.close();
    }
}

async fn drive(mut rx: mpsc::Receiver<Command>, state: &Shared) {
    let mut overlay = PreviewOverlay::default();
    let mut active = false;
    loop {
        let event = tokio::select! {
            biased;
            command = rx.recv() => command.map(DriverEvent::Command),
            _ = overlay.wait_until_stopped(), if active => Some(DriverEvent::Expired),
        };
        if state.closing.load(Ordering::Acquire) {
            break;
        }
        let next = match event {
            Some(DriverEvent::Command(Command::Start)) => match overlay.start().await {
                Ok(()) => match (overlay.url(), overlay.port(), overlay.expiry_at()) {
                    (Some(url), Some(port), Some(expires_at)) => {
                        active = true;
                        State::Active {
                            generation: Generation::fresh(),
                            url: url.into(),
                            port,
                            expires_at,
                        }
                    }
                    _ => {
                        overlay.stop().await;
                        active = false;
                        State::Display(Status::Failed("本地叠加层预览没有有效的监听地址".into()))
                    }
                },
                Err(error) => State::Display(Status::Failed(error)),
            },
            Some(DriverEvent::Command(Command::Stop) | DriverEvent::Expired) => {
                overlay.stop().await;
                active = false;
                State::Display(Status::Idle)
            }
            None => break,
        };
        {
            let mut current = state.state();
            if state.closing.load(Ordering::Acquire) {
                break;
            }
            // A pending user command wins over a stale expiry notification.
            if !matches!(
                (&*current, &next),
                (State::Display(Status::Starting | Status::Stopping), State::Display(Status::Idle))
                if matches!(event, Some(DriverEvent::Expired))
            ) {
                *current = next;
            }
        }
        (state.wake)();
    }
    overlay.stop().await;
    state.publish(Status::Closed);
}

#[derive(Clone, Copy)]
enum DriverEvent {
    Command(Command),
    Expired,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{Read, Write},
        net::{TcpListener, TcpStream},
    };

    fn wait_status(worker: &OverlayPreview, matches: impl Fn(&Status) -> bool) -> Status {
        let end = Instant::now() + Duration::from_secs(5);
        loop {
            let current = worker.status();
            if matches(&current) {
                return current;
            }
            if let Status::Failed(error) = &current {
                panic!("local preview returned an error: {error}");
            }
            assert!(
                Instant::now() < end,
                "preview worker never reached the expected state"
            );
            thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn request_mailbox_cannot_grow_or_accept_requests_after_close() {
        let (tx, mut rx) = mpsc::channel(1);
        let mut worker = OverlayPreview {
            tx: Some(tx),
            shared: Arc::new(Shared {
                state: Mutex::new(State::Display(Status::Idle)),
                closing: AtomicBool::new(false),
                wake: Box::new(|| {}),
            }),
            worker: None,
        };
        assert!(worker.submit(Command::Start).is_ok());
        assert!(matches!(worker.status(), Status::Starting));
        assert_eq!(worker.submit(Command::Stop), Err(SubmitError::Busy));
        assert!(matches!(rx.try_recv(), Ok(Command::Start)));
        assert!(matches!(
            rx.try_recv(),
            Err(mpsc::error::TryRecvError::Empty)
        ));
        worker.close();
        assert!(matches!(worker.status(), Status::Closed));
        assert_eq!(worker.submit(Command::Start), Err(SubmitError::Closed));
        assert!(matches!(
            rx.try_recv(),
            Err(mpsc::error::TryRecvError::Disconnected)
        ));
    }

    // Model expiry and replacement without opening a real listener or putting
    // anything on an OS clipboard. No UI repaint is required for revocation.
    #[test]
    fn copied_generation_is_rechecked_at_stop_expiry_and_replacement() {
        let old = Generation::fresh();
        let replacement = Generation::fresh();
        let now = Instant::now();
        let past = now.checked_sub(Duration::from_secs(1)).unwrap();
        let future = now + Duration::from_secs(60);
        let make = |generation, expires_at| State::Active {
            generation,
            expires_at,
            port: 1234,
            url: Arc::from("only-local-test-capability"),
        };
        let (tx, _rx) = mpsc::channel(1);
        let worker = OverlayPreview {
            tx: Some(tx),
            shared: Arc::new(Shared {
                state: Mutex::new(make(old.clone(), future)),
                closing: AtomicBool::new(false),
                wake: Box::new(|| {}),
            }),
            worker: None,
        };
        assert!(matches!(worker.status(), Status::Running { .. }));
        let mut writes = Vec::new();
        let mut write = |s: &str| {
            writes.push(s.to_string());
            Ok(())
        };
        assert_eq!(worker.copy_with(&old, &mut write), Some(Ok(())));
        *worker.shared.state() = make(old.clone(), past);
        assert!(matches!(worker.status(), Status::Stopping));
        assert_eq!(worker.copy_with(&old, &mut write), None);
        *worker.shared.state() = make(replacement.clone(), future);
        assert_eq!(worker.copy_with(&old, &mut write), None);
        assert_eq!(worker.copy_with(&replacement, |_| Err(())), Some(Err(())));
        worker.submit(Command::Stop).unwrap();
        assert_eq!(worker.copy_with(&replacement, &mut write), None);
        assert_eq!(writes, ["only-local-test-capability"]);
    }

    fn page(port: u16, path: &str) -> String {
        let mut socket =
            TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_secs(3))
                .unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        write!(
            socket,
            "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n"
        )
        .unwrap();
        let mut body = String::new();
        socket.read_to_string(&mut body).unwrap();
        body
    }

    #[test]
    fn native_fixture_overlay_lifecycle_without_a_window() {
        let mut worker = OverlayPreview::new(|| {}).unwrap();
        assert!(matches!(worker.status(), Status::Idle));
        worker.submit(Command::Start).unwrap();
        let Status::Running { port, generation } =
            wait_status(&worker, |status| matches!(status, Status::Running { .. }))
        else {
            unreachable!()
        };
        let url = worker.copyable_url(&generation).unwrap();
        let prefix = format!("http://127.0.0.1:{port}");
        let path = url.strip_prefix(&prefix).unwrap();
        // No follow-up command drives this request. The worker is already
        // serving the listener, even while the caller remains idle.
        assert!(page(port, path).starts_with("HTTP/1.1 200"));
        assert!(page(port, "/overlay").starts_with("HTTP/1.1 403"));
        worker.submit(Command::Stop).unwrap();
        wait_status(&worker, |status| matches!(status, Status::Idle));
        assert!(worker.copyable_url(&generation).is_none());
        assert!(TcpListener::bind(("127.0.0.1", port)).is_ok());

        worker.submit(Command::Start).unwrap();
        let Status::Running { port, .. } =
            wait_status(&worker, |status| matches!(status, Status::Running { .. }))
        else {
            unreachable!()
        };
        assert!(worker.copyable_url(&generation).is_none());
        assert!(page(port, path).starts_with("HTTP/1.1 403"));
        worker.wait_closed(Duration::from_secs(5)).unwrap();
        assert!(matches!(worker.status(), Status::Closed));
        assert_eq!(worker.submit(Command::Start), Err(SubmitError::Closed));
        assert!(TcpListener::bind(("127.0.0.1", port)).is_ok());
    }
}
