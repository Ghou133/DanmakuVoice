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

/// Not Debug: the address is an ephemeral capability and belongs only in the
/// deliberately disclosed preview-link control, never diagnostic output.
#[derive(Clone)]
pub enum Status {
    Idle,
    Starting,
    Running { url: Arc<str>, port: u16 },
    Stopping,
    Failed(String),
    Closed,
}

struct Shared {
    status: Mutex<Status>,
    closing: AtomicBool,
    wake: Box<dyn Fn() + Send + Sync>,
}

impl Shared {
    fn status(&self) -> MutexGuard<'_, Status> {
        self.status.lock().unwrap_or_else(|err| err.into_inner())
    }

    fn publish(&self, status: Status) {
        *self.status() = if self.closing.load(Ordering::Acquire) {
            Status::Closed
        } else {
            status
        };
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
            status: Mutex::new(Status::Idle),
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
        self.shared.status().clone()
    }

    pub fn submit(&self, command: Command) -> Result<(), SubmitError> {
        let tx = self.tx.as_ref().ok_or(SubmitError::Closed)?;
        let mut status = self.shared.status();
        if matches!(*status, Status::Starting | Status::Stopping) {
            return Err(SubmitError::Busy);
        }
        if matches!(*status, Status::Closed) || tx.is_closed() {
            return Err(SubmitError::Closed);
        }
        let action_status = match (&*status, command) {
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
        *status = action_status;
        Ok(())
    }

    /// Withdraw the address immediately and ask the worker to drain owned
    /// connections. This never waits on the GUI thread.
    pub fn close(&mut self) {
        self.shared.closing.store(true, Ordering::Release);
        *self.shared.status() = Status::Closed;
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
                Ok(()) => match overlay.url().zip(overlay.port()) {
                    Some((url, port)) => {
                        active = true;
                        Status::Running {
                            url: url.into(),
                            port,
                        }
                    }
                    None => Status::Failed("本地叠加层预览没有监听地址".into()),
                },
                Err(error) => Status::Failed(error),
            },
            Some(DriverEvent::Command(Command::Stop) | DriverEvent::Expired) => {
                overlay.stop().await;
                active = false;
                Status::Idle
            }
            None => break,
        };
        {
            let mut current = state.status();
            if state.closing.load(Ordering::Acquire) {
                break;
            }
            // A pending user command wins over a stale expiry notification.
            if !matches!(
                (&*current, &next),
                (Status::Starting | Status::Stopping, Status::Idle) if matches!(event, Some(DriverEvent::Expired))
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
                status: Mutex::new(Status::Idle),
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
        let Status::Running { port, url } =
            wait_status(&worker, |status| matches!(status, Status::Running { .. }))
        else {
            unreachable!()
        };
        let prefix = format!("http://127.0.0.1:{port}");
        let path = url.strip_prefix(&prefix).unwrap();
        // No follow-up command drives this request. The worker is already
        // serving the listener, even while the caller remains idle.
        assert!(page(port, path).starts_with("HTTP/1.1 200"));
        assert!(page(port, "/overlay").starts_with("HTTP/1.1 403"));
        worker.submit(Command::Stop).unwrap();
        wait_status(&worker, |status| matches!(status, Status::Idle));
        assert!(TcpListener::bind(("127.0.0.1", port)).is_ok());

        worker.submit(Command::Start).unwrap();
        let Status::Running { port, .. } =
            wait_status(&worker, |status| matches!(status, Status::Running { .. }))
        else {
            unreachable!()
        };
        assert!(page(port, path).starts_with("HTTP/1.1 403"));
        worker.wait_closed(Duration::from_secs(5)).unwrap();
        assert!(matches!(worker.status(), Status::Closed));
        assert_eq!(worker.submit(Command::Start), Err(SubmitError::Closed));
        assert!(TcpListener::bind(("127.0.0.1", port)).is_ok());
    }
}
