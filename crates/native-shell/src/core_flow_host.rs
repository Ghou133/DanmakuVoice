//! Composition boundary for the explicit QA core flow. The Guide owns its
//! simulated identity, and the live fixture publishes only its in-memory archive.
//! No regular controller, scanner, URL or production session is available here.
use crate::{
    live_fixture::{LiveFixture, Status},
    onboarding::qa_login::{SyntheticSignIn, VerifiedSignIn},
};
use danmakuvoice::HistoryPage;
use eframe::egui;
use std::{sync::Arc, time::Duration};

enum Phase {
    SignIn(SyntheticSignIn),
    Verified(Result<LiveFixture, String>),
    Closed,
}

pub struct CoreFlowHost {
    phase: Phase,
}

impl Default for CoreFlowHost {
    fn default() -> Self {
        Self {
            phase: Phase::SignIn(SyntheticSignIn::new()),
        }
    }
}

impl CoreFlowHost {
    pub fn show(&mut self, ui: &mut egui::Ui, english: bool) {
        if let Phase::SignIn(login) = &mut self.phase {
            if let Some(verified) = login.show(ui, english) {
                self.accept(verified, ui.ctx());
            }
            return;
        }
        let tr = |zh, en| if english { en } else { zh };
        match self.status() {
            Some(Status::Starting) => {
                ui.label(tr(
                    "正在接收本地合成弹幕…",
                    "Receiving local synthetic messages…",
                ));
            }
            Some(Status::Ready) => {
                ui.label(tr(
                    "已收到本地合成弹幕。此流程不播放语音。",
                    "Local synthetic messages received. This flow does not play audio.",
                ));
            }
            Some(Status::Failed(_)) => {
                // A future backend error could carry a private path or token.
                ui.label(tr(
                    "合成弹幕加载失败，请退出模拟账号后重试。",
                    "Synthetic messages failed to load. Sign out of the simulated account and retry.",
                ));
            }
            Some(Status::Closed) | None => return,
        }
        if ui
            .button(tr("退出模拟账号并重置", "Sign out and reset QA session"))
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
        // An earlier verified attempt with the same (synthetic user, room)
        // cannot open a worker in the current sign-in instance.
        if !login.owns_verified(&receipt) {
            return;
        }
        let ctx = ctx.clone();
        self.phase = Phase::Verified(LiveFixture::open(move || ctx.request_repaint()));
    }

    pub fn page(&self) -> Option<Arc<HistoryPage>> {
        match &self.phase {
            Phase::Verified(Ok(feed)) => feed.page(),
            _ => None,
        }
    }

    /// None means sign-in has not furnished an accepted receipt.
    pub fn status(&self) -> Option<Status> {
        match &self.phase {
            Phase::SignIn(_) => None,
            Phase::Verified(Ok(feed)) => Some(feed.status()),
            Phase::Verified(Err(error)) => Some(Status::Failed(error.clone())),
            Phase::Closed => Some(Status::Closed),
        }
    }

    pub fn sign_out(&mut self) {
        if !matches!(self.phase, Phase::Closed) {
            // Dropping the old worker withdraws its page and signals
            // cancellation without waiting on the GUI thread.
            self.phase = Phase::SignIn(SyntheticSignIn::new());
        }
    }

    pub fn try_close(&mut self, budget: Duration) -> Result<(), String> {
        match std::mem::replace(&mut self.phase, Phase::Closed) {
            Phase::Verified(Ok(mut feed)) => feed.try_close(budget),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn verified_receipt(host: &mut CoreFlowHost) -> VerifiedSignIn {
        let Phase::SignIn(login) = &mut host.phase else {
            panic!("host should await sign-in");
        };
        login.verify_for_host_test()
    }

    fn await_session(host: &CoreFlowHost) -> Arc<HistoryPage> {
        let end = Instant::now() + Duration::from_secs(9);
        loop {
            if let Some(page) = host.page() {
                return page;
            }
            assert!(matches!(
                host.status(),
                Some(Status::Starting | Status::Ready)
            ));
            assert!(
                Instant::now() < end,
                "verified flow never published its archive"
            );
            std::thread::sleep(Duration::from_millis(3));
        }
    }

    #[test]
    fn verification_opens_once_and_sign_out_rejects_same_scope_replays() {
        let mut host = CoreFlowHost::default();
        let ctx = egui::Context::default();
        assert!(host.page().is_none());
        assert!(host.status().is_none());
        let old = verified_receipt(&mut host);
        assert!(host.page().is_none()); // C verified, but host hasn't accepted
        host.accept(old.clone(), &ctx);
        let first = await_session(&host);
        assert!(first.stats.messages > first.items.len() as u64);

        host.accept(old.clone(), &ctx);
        assert!(Arc::ptr_eq(&first, &await_session(&host)));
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
        let second = await_session(&host);
        assert!(first.stats.session_id != second.stats.session_id);

        host.try_close(Duration::from_secs(2)).unwrap();
        host.sign_out();
        host.accept(fresh, &ctx);
        assert!(host.page().is_none());
        assert_eq!(host.status(), Some(Status::Closed));
    }
}
