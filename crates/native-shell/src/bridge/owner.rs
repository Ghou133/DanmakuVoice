//! Read-only owner status runs independently of the UI command queue.
use super::{Bridge, OfflinePreview, RoomDisplay};
use crate::broadcast_console::ConsoleView;
use danmakuvoice::native_console::ConsoleScope;
use eframe::egui;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::{mpsc, oneshot, watch};

const INTERVAL: Duration = Duration::from_secs(60);

struct Report {
    next: ConsoleView,
    error: Option<String>,
}

pub(super) struct Request {
    scope: ConsoleScope,
    revision: u64,
    reply: oneshot::Sender<Report>,
}

pub(super) async fn run(
    mut requests: mpsc::Receiver<Request>,
    profile: Arc<OfflinePreview>,
    ctx: egui::Context,
    visibility: watch::Receiver<RoomDisplay>,
) {
    while let Some(req) = requests.recv().await {
        if req.reply.is_closed() || !visibility.borrow().visible {
            continue;
        }
        let error = match profile.observe_own_room(req.scope).await {
            Ok(false) => continue,
            Ok(true) => None,
            Err(message) => Some(message),
        };
        if req.reply.is_closed() {
            continue;
        }
        // Never replace the complete view from a background task. A slower
        // read must not restore stale settings, history, playback or drafts.
        let Ok(snapshot) = profile.snapshot_since(Some(req.revision)) else {
            continue;
        };
        let Ok(next) = ConsoleView::read(&snapshot) else {
            continue;
        };
        if req.reply.send(Report { next, error }).is_ok() && visibility.borrow().visible {
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        }
    }
}

#[derive(Default)]
pub(super) struct Monitor {
    pub(super) tx: Option<mpsc::Sender<Request>>,
    last: Option<(ConsoleScope, Instant)>,
    pending: Option<(ConsoleScope, oneshot::Receiver<Report>)>,
    expired: Option<ConsoleScope>,
}

impl Monitor {
    pub(super) fn manual_action(&mut self) {
        self.pending = None;
        self.expired = None;
    }
    fn due(&self, scope: ConsoleScope, now: Instant) -> Option<Duration> {
        if self.pending.is_some() || self.expired == Some(scope) {
            return None;
        }
        Some(match self.last {
            Some((last, at)) if last.same_login_and_selection(scope) => {
                INTERVAL.saturating_sub(now.saturating_duration_since(at))
            }
            _ => Duration::ZERO,
        })
    }
    fn take_report(&mut self, current: ConsoleScope) -> Option<Report> {
        let (old, mut rx) = self.pending.take()?;
        if current != old {
            return None;
        }
        let report = match rx.try_recv() {
            Ok(r) => r,
            Err(oneshot::error::TryRecvError::Empty) => {
                self.pending = Some((old, rx));
                return None;
            }
            Err(oneshot::error::TryRecvError::Closed) => return None,
        };
        let next = report.next.scope;
        if old.same_login_and_selection(next)
            && next.room.is_none()
            && report
                .error
                .as_ref()
                .is_some_and(|e| e.contains("[DV-B09]"))
        {
            self.expired = Some(next);
        } else if !old.same_account_room(next) || old.room.is_some() && next.room != old.room {
            return None;
        }
        Some(report)
    }
}

impl Bridge {
    pub(crate) fn poll_owner(&mut self, ctx: &egui::Context, foreground_lake: bool, now: Instant) {
        if self.owner.tx.is_none()
            || self.login.is_none()
            || self.pending
            || self.room_cancel.is_some()
        {
            return;
        }
        let Some(view) = &mut self.view else { return };
        let monitor = &mut self.owner;
        // Do not disturb an in-progress title or category edit.
        if self.lake_editor.is_some() || self.console_pane.is_open() {
            return;
        }
        if let Some(report) = monitor.take_report(view.console.scope) {
            let scope = view.console.scope;
            view.console = report.next;
            if let Some(error) = report.error {
                self.console_pane.settle(scope, &view.console, Err(error));
            }
        }
        if !foreground_lake || !view.console.auto_refresh_allowed() {
            return;
        }
        let scope = view.console.scope;
        let Some(wait) = monitor.due(scope, now) else {
            return;
        };
        if wait.is_zero() {
            let (reply, rx) = oneshot::channel();
            if let Some(tx) = &monitor.tx
                && tx
                    .try_send(Request {
                        scope,
                        revision: view.revision,
                        reply,
                    })
                    .is_ok()
            {
                monitor.pending = Some((scope, rx));
                monitor.last = Some((scope, now));
            }
            crate::pacing::deadline(ctx, INTERVAL);
        } else {
            crate::pacing::deadline(ctx, wait);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn room(live: bool, epoch: u64) -> ConsoleView {
        ConsoleView::read(&json!({
            "preferences":{"broadcast_console":true},
            "account":{"user_id":42},
            "live": {"running":live},
            "broadcast":{"busy":false,"scope":{"uid":42,"account_epoch":epoch,"selected":77,
                "room":null,"epoch":5},"room":null}
        }))
        .unwrap()
    }

    #[test]
    fn owner_discovery_requires_active_chat_and_rechecks_after_one_minute_without_backlog() {
        assert!(!room(false, 5).auto_refresh_allowed());
        let first = room(true, 5);
        assert!(first.auto_refresh_allowed());
        let scope = first.scope;
        let now = Instant::now();
        let mut monitor = Monitor::default();
        assert_eq!(monitor.due(scope, now), Some(Duration::ZERO));
        monitor.last = Some((scope, now));
        assert_eq!(
            monitor.due(scope, now + Duration::from_secs(59)),
            Some(Duration::from_secs(1))
        );
        assert_eq!(monitor.due(scope, now + INTERVAL), Some(Duration::ZERO));
        assert_eq!(monitor.due(scope, now + INTERVAL * 5), Some(Duration::ZERO));
        let replacement = room(true, 6).scope;
        assert_eq!(monitor.due(replacement, now), Some(Duration::ZERO));
        let (_tx, rx) = oneshot::channel();
        monitor.pending = Some((scope, rx));
        assert_eq!(monitor.due(scope, now + INTERVAL), None);
        monitor.manual_action();
        assert_eq!(monitor.due(scope, now + INTERVAL), Some(Duration::ZERO));
    }

    #[test]
    fn late_observations_do_not_replace_a_newer_login_selection_or_explicit_action() {
        let first = room(true, 5).scope;
        let second = room(true, 6).scope;
        let mut other = first;
        other.selected = Some(78);
        let mut monitor = Monitor::default();
        for current in [second, other, first] {
            let (tx, rx) = oneshot::channel();
            monitor.pending = Some((first, rx));
            assert!(
                tx.send(Report {
                    next: room(true, 5),
                    error: None
                })
                .is_ok()
            );
            if first == current {
                monitor.manual_action();
            }
            assert!(monitor.take_report(current).is_none());
        }
        let (tx, rx) = oneshot::channel();
        monitor.pending = Some((first, rx));
        assert!(
            tx.send(Report {
                next: room(true, 5),
                error: Some("[DV-B09]".into())
            })
            .is_ok()
        );
        assert!(monitor.take_report(first).is_some());
        assert!(monitor.due(first, Instant::now()).is_none());
        assert_eq!(monitor.due(second, Instant::now()), Some(Duration::ZERO));
    }
}
