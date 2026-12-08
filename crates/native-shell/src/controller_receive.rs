//! Binds one synthetic announcement session to the current, verified mock room.
//! The numeric fixture room may repeat; authorization identity never does.
//! This module has no way to obtain platform credentials or start live capture.

#[cfg(test)]
use crate::live_fixture::Status;
use crate::{
    controller_login_host::RoomAuthorization, core_flow_host::CoreFlowHost, core_flow_status::Stage,
};
use danmakuvoice::HistoryPage;
use eframe::egui;
use std::{sync::Arc, time::Duration};

#[derive(Default)]
pub(crate) struct ControllerReceive {
    authority: Option<RoomAuthorization>,
    flow: CoreFlowHost,
    closed: bool,
}

impl ControllerReceive {
    /// Run after applying login/withdraw actions, before reading display state.
    /// Replacement hides both old display outputs before starting any new work.
    pub(crate) fn sync(&mut self, ctx: &egui::Context, authority: Option<RoomAuthorization>) {
        if self.closed {
            return;
        }
        if self.authority != authority {
            self.flow.sign_out();
            self.authority = authority;
            if self.authority.is_some() {
                self.flow.begin_confirmed_room();
            }
        }
        if self.authority.is_some() {
            self.flow.start_current(ctx);
        }
    }

    pub(crate) fn has_authorization(&self) -> bool {
        self.authority.is_some()
    }

    /// Sample the proof and its matching page together, once per paint.
    pub(crate) fn presentation(&self) -> (Stage, Option<Arc<HistoryPage>>) {
        if self.closed {
            (Stage::Closed, None)
        } else if self.has_authorization() {
            self.flow.presentation()
        } else {
            (Stage::AwaitSignIn, None)
        }
    }

    #[cfg(test)]
    pub(crate) fn page(&self) -> Option<Arc<HistoryPage>> {
        self.presentation().1
    }

    #[cfg(test)]
    pub(crate) fn stage(&self) -> Stage {
        self.presentation().0
    }
    #[cfg(test)]
    pub(crate) fn status(&self) -> Option<Status> {
        if self.closed {
            Some(Status::Closed)
        } else {
            self.authority.as_ref()?;
            self.flow.status()
        }
    }

    pub(crate) fn request_close(&mut self) {
        self.closed = true;
        self.authority = None;
        self.flow.sign_out();
    }

    pub(crate) fn try_close(&mut self, budget: Duration) -> Result<(), String> {
        self.request_close();
        self.flow.try_close(budget)
    }
}

#[cfg(test)]
#[path = "controller_receive_tests.rs"]
mod tests;
