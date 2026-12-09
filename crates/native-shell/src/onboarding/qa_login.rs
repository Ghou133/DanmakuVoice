//! Explicit QA-only sign-in simulation. This has no scanner, QR payload,
//! socket, profile, account client or persistence. It drives the real Guide
//! ticket checks before handing the host an immutable synthetic capability.
use super::{Confirmation, Guide, OnboardingView, Provider, Qr, QrEvent, Read, Step, Verification};
use eframe::egui;
use std::{
    fmt,
    sync::{Arc, atomic::AtomicBool},
    time::{Duration, Instant},
};

const SYNTHETIC_UID: u64 = 1;
// Reserved sentinel used by the engine's independent synthetic feed.
const SYNTHETIC_ROOM: u64 = u64::MAX;

#[derive(Clone)]
pub(crate) struct SignInGeneration(Arc<AtomicBool>);

impl PartialEq for SignInGeneration {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
impl Eq for SignInGeneration {}
impl fmt::Debug for SignInGeneration {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SignInGeneration(..)")
    }
}

/// Only a successful synthetic Guide verification constructs this value.
/// The reserved IDs are routing state, not user-facing account data.
#[derive(Clone, Debug)]
pub(crate) struct VerifiedSignIn {
    generation: SignInGeneration,
    scope: (u64, u64),
}
impl VerifiedSignIn {
    pub(crate) fn generation(&self) -> &SignInGeneration {
        &self.generation
    }

    /// Returns the immutable (synthetic user ID, reserved room) pair.
    pub(crate) fn scope(&self) -> (u64, u64) {
        self.scope
    }
}

#[derive(Clone, Copy)]
enum Phase {
    Issue,
    Scan,
    Confirm,
    Verify,
}

pub(crate) struct SyntheticSignIn {
    guide: Guide,
    view: OnboardingView,
    verified: Option<SignInGeneration>,
}

impl SyntheticSignIn {
    pub(crate) fn new() -> Self {
        Self {
            guide: Guide::default(),
            view: OnboardingView::default(),
            verified: None,
        }
    }

    /// Returns a capability only on the exact frame verification succeeds.
    /// Drawing an idle, canceled, verified, or merely confirmed state cannot
    /// start the caller's independent synthetic feed.
    pub(crate) fn show(&mut self, ui: &mut egui::Ui, english: bool) -> Option<VerifiedSignIn> {
        self.draw(ui, english, Instant::now(), |_, _| {})
    }

    /// Does this receipt authorize this particular local fixture? A receipt
    /// from an earlier sign-in is invalid after replacing the fixture.
    pub(crate) fn owns_verified(&self, receipt: &VerifiedSignIn) -> bool {
        self.verified.as_ref() == Some(receipt.generation())
            && receipt.scope() == (SYNTHETIC_UID, SYNTHETIC_ROOM)
    }

    #[cfg(test)]
    pub(crate) fn verify_for_host_test(&mut self) -> VerifiedSignIn {
        let now = Instant::now();
        tests::start_and_confirm(self, now);
        tests::press(self, "verify", now).unwrap()
    }

    fn respond(&mut self, read: &Read, phase: Phase, now: Instant) -> Option<VerifiedSignIn> {
        let (event, proposed) = match phase {
            Phase::Issue => (
                QrEvent::Issued {
                    valid_until: now + Duration::from_secs(60),
                },
                None,
            ),
            Phase::Scan => (QrEvent::Scanned, None),
            Phase::Confirm => (
                QrEvent::Confirmed(Confirmation::Bili { uid: SYNTHETIC_UID }),
                Some(OnboardingView {
                    uid: Some(SYNTHETIC_UID),
                    ..OnboardingView::default()
                }),
            ),
            Phase::Verify => (
                QrEvent::Verified(Verification::Bili {
                    uid: SYNTHETIC_UID,
                    room: SYNTHETIC_ROOM,
                }),
                Some(OnboardingView {
                    uid: Some(SYNTHETIC_UID),
                    room: Some(SYNTHETIC_ROOM),
                    owner: Some(SYNTHETIC_UID),
                    ..OnboardingView::default()
                }),
            ),
        };
        // Treat phase and proposed view as one local delivery. In particular,
        // guide.accept observes the confirmed account together with its ticket,
        // before any frame or future action can observe the changed view.
        if !self
            .guide
            .accept(read, event, now, proposed.as_ref().unwrap_or(&self.view))
        {
            return None;
        }
        if let Some(proposed) = proposed {
            self.view = proposed;
        }
        if matches!(phase, Phase::Verify) {
            let scope = self
                .view
                .target()
                .expect("accepted verification has a nonzero scope");
            let generation = SignInGeneration(read.token.clone());
            self.verified = Some(generation.clone());
            Some(VerifiedSignIn { generation, scope })
        } else {
            None
        }
    }

    fn draw(
        &mut self,
        ui: &mut egui::Ui,
        english: bool,
        now: Instant,
        mut witness: impl FnMut(&'static str, &egui::Response),
    ) -> Option<VerifiedSignIn> {
        let tr = |zh, en| if english { en } else { zh };
        ui.heading(tr("QA · 模拟登录", "QA · Simulated sign-in"));
        ui.label(tr(
            "仅使用本机合成数据。不生成二维码、不连接平台，也不保存账号。",
            "Local synthetic data only. No QR code, platform connection, or saved account.",
        ));

        if self.verified.is_some() {
            ui.label(tr("合成房间已核验。", "Synthetic room verified."));
            return None;
        }
        self.guide.check_attempt(now, &self.view, None);
        let mut button = |id: &'static str, ui: &mut egui::Ui, label: &str| {
            // A different action can occupy this slot on the next frame.
            // Never carry keyboard focus (or an Enter repeat) into that action.
            let response = ui.push_id(id, |ui| ui.button(label)).inner;
            witness(id, &response);
            response.clicked()
        };
        if self.guide.pending.is_none() {
            self.view = OnboardingView::default();
            match self.guide.status {
                Qr::Canceled => {
                    ui.label(tr("已取消模拟登录。", "Simulated sign-in canceled."));
                }
                Qr::Expired => {
                    ui.label(tr("模拟登录已过期。", "Simulated sign-in expired."));
                }
                _ => {}
            }
            if button("start", ui, tr("开始模拟登录", "Start simulated sign-in")) {
                self.guide.page(Step::Room);
                let read = self.guide.begin(Provider::Bili, &self.view, now);
                self.respond(&read, Phase::Issue, now);
                ui.ctx().request_repaint();
            }
        } else if button("cancel", ui, tr("取消模拟登录", "Cancel simulated sign-in")) {
            self.guide.retire(Qr::Canceled);
            self.view = OnboardingView::default();
            ui.ctx().request_repaint();
        } else {
            let next = match self.guide.status {
                Qr::Waiting => {
                    button("scan", ui, tr("模拟扫码", "Simulate scan")).then_some(Phase::Scan)
                }
                Qr::Scanned => button(
                    "confirm",
                    ui,
                    tr("确认合成账号", "Confirm synthetic account"),
                )
                .then_some(Phase::Confirm),
                Qr::Verifying(Confirmation::Bili { .. }) => {
                    button("verify", ui, tr("核验合成房间", "Verify synthetic room"))
                        .then_some(Phase::Verify)
                }
                _ => None,
            };
            if let Some(next) = next
                && let Some(read) = self.guide.pending.as_ref().map(|a| a.read.clone())
            {
                let verified = self.respond(&read, next, now);
                ui.ctx().request_repaint();
                if verified.is_some() {
                    return verified;
                }
            }
        }
        if let Some(attempt) = &self.guide.pending {
            ui.ctx()
                .request_repaint_after(attempt.deadline.saturating_duration_since(now));
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{
        Context, Event, Id, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2,
    };

    pub(super) fn press(
        fixture: &mut SyntheticSignIn,
        target: &str,
        now: Instant,
    ) -> Option<VerifiedSignIn> {
        let context = Context::default();
        let mut position = Pos2::ZERO;
        let mut result = None;
        for frame in 0..3 {
            let events = if frame == 0 {
                vec![]
            } else {
                vec![
                    Event::PointerMoved(position),
                    Event::PointerButton {
                        pos: position,
                        button: PointerButton::Primary,
                        pressed: frame == 1,
                        modifiers: Modifiers::default(),
                    },
                ]
            };
            let mut bounds = None;
            let mut output = context.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(400., 500.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let next = fixture.draw(ui, true, now, |id, response| {
                        if id == target {
                            bounds = Some(response.rect);
                        }
                    });
                    if next.is_some() {
                        result = next;
                    }
                },
            );
            assert!(output.platform_output.commands.is_empty());
            output.textures_delta.clear();
            if frame == 0 {
                position = bounds
                    .unwrap_or_else(|| panic!("missing QA control {target}"))
                    .center();
            }
        }
        result
    }

    pub(super) fn start_and_confirm(fixture: &mut SyntheticSignIn, now: Instant) -> Read {
        assert!(press(fixture, "start", now).is_none());
        let read = fixture.guide.pending.as_ref().unwrap().read.clone();
        assert!(press(fixture, "scan", now).is_none());
        assert!(press(fixture, "confirm", now).is_none());
        assert_eq!(fixture.view.account_scope(), (Some(SYNTHETIC_UID), None));
        read
    }

    #[test]
    fn canceled_same_scope_ticket_cannot_start_feed_and_verified_callback_is_once() {
        let now = Instant::now();
        let mut fixture = SyntheticSignIn::new();
        assert_eq!(fixture.view.account_scope(), (None, None));
        let old = start_and_confirm(&mut fixture, now);
        assert!(press(&mut fixture, "cancel", now).is_none());
        assert!(old.retired());
        assert!(fixture.view.target().is_none());

        let current = start_and_confirm(&mut fixture, now);
        assert!(fixture.respond(&old, Phase::Verify, now).is_none());
        assert!(fixture.verified.is_none());
        assert!(fixture.view.target().is_none());
        let verified = press(&mut fixture, "verify", now).unwrap();
        assert_eq!(verified.scope(), (SYNTHETIC_UID, SYNTHETIC_ROOM));
        assert_eq!(
            verified.generation(),
            &SignInGeneration(current.token.clone())
        );
        assert_ne!(verified.generation(), &SignInGeneration(old.token.clone()));
        assert!(fixture.respond(&current, Phase::Verify, now).is_none());
        let mut output = Context::default().run_ui(RawInput::default(), |ui| {
            assert!(fixture.show(ui, true).is_none());
        });
        output.textures_delta.clear();
    }

    #[test]
    fn persistent_keyboard_focus_does_not_cross_qa_actions() {
        type Action = (&'static str, Id, bool);
        fn key(key: Key, pressed: bool, repeat: bool) -> Event {
            Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat,
                modifiers: Modifiers::NONE,
            }
        }
        fn frame(
            fixture: &mut SyntheticSignIn,
            context: &Context,
            now: Instant,
            event: Option<Event>,
        ) -> (Vec<Action>, Option<VerifiedSignIn>) {
            let mut actions = Vec::new();
            let mut verified = None;
            let mut output = context.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400., 500.))),
                    events: event.into_iter().collect(),
                    ..Default::default()
                },
                |ui| {
                    verified = fixture.draw(ui, true, now, |name, response| {
                        actions.push((name, response.id, response.has_focus()));
                    });
                },
            );
            assert!(output.platform_output.commands.is_empty());
            output.textures_delta.clear();
            (actions, verified)
        }
        fn tab_to(fixture: &mut SyntheticSignIn, ctx: &Context, now: Instant, action: &str) -> Id {
            for _ in 0..4 {
                frame(fixture, ctx, now, Some(key(Key::Tab, true, false)));
                let (visible, _) = frame(fixture, ctx, now, Some(key(Key::Tab, false, false)));
                if let Some(&(_, id, _)) = visible.iter().find(|entry| entry.0 == action && entry.2)
                {
                    return id;
                }
            }
            panic!("{action} was unreachable by Tab")
        }
        let mut fixture = SyntheticSignIn::new();
        let ctx = Context::default();
        let now = Instant::now();
        frame(&mut fixture, &ctx, now, None);
        let start = tab_to(&mut fixture, &ctx, now, "start");
        let (_, receipt) = frame(&mut fixture, &ctx, now, Some(key(Key::Enter, true, false)));
        assert!(receipt.is_none());
        assert!(matches!(fixture.guide.status, Qr::Waiting));
        // Deliver the next held-key repeat before release. The replaced Start
        // button must not pass its focus/activation to the new Cancel button.
        let (visible, receipt) = frame(&mut fixture, &ctx, now, Some(key(Key::Enter, true, true)));
        assert!(receipt.is_none());
        assert!(
            matches!(fixture.guide.status, Qr::Waiting),
            "held Enter on Start canceled the newly issued login"
        );
        let &(_, cancel, cancel_focused) = visible.iter().find(|row| row.0 == "cancel").unwrap();
        assert_ne!(cancel, start);
        assert!(!cancel_focused);
        frame(&mut fixture, &ctx, now, Some(key(Key::Enter, false, false)));

        let mut ids = vec![start, cancel];
        for action in ["scan", "confirm", "verify"] {
            let id = tab_to(&mut fixture, &ctx, now, action);
            assert!(
                !ids.contains(&id),
                "{action} reused another action's widget id"
            );
            ids.push(id);
            let (_, receipt) = frame(&mut fixture, &ctx, now, Some(key(Key::Enter, true, false)));
            if action == "verify" {
                assert_eq!(receipt.unwrap().scope(), (SYNTHETIC_UID, SYNTHETIC_ROOM));
            } else {
                assert!(receipt.is_none());
            }
            let (_, repeated) = frame(&mut fixture, &ctx, now, Some(key(Key::Enter, false, false)));
            assert!(repeated.is_none());
        }
    }

    #[test]
    fn replacing_fixture_revokes_prior_receipt_even_with_the_same_reserved_scope() {
        let mut first = SyntheticSignIn::new();
        let old = first.verify_for_host_test();
        assert!(first.owns_verified(&old));

        let mut second = SyntheticSignIn::new();
        assert!(!second.owns_verified(&old));
        let current = second.verify_for_host_test();
        assert_eq!(old.scope(), current.scope());
        assert_ne!(old.generation(), current.generation());
        assert!(!second.owns_verified(&old));
        assert!(second.owns_verified(&current));
    }

    #[test]
    fn pending_verification_at_deadline_cannot_emit_capability() {
        let now = Instant::now();
        let mut fixture = SyntheticSignIn::new();
        let old = start_and_confirm(&mut fixture, now);
        let deadline = fixture.guide.pending.as_ref().unwrap().deadline;
        assert!(fixture.respond(&old, Phase::Verify, deadline).is_none());
        assert!(old.retired());
        assert!(fixture.verified.is_none());
        assert!(fixture.view.target().is_none());
        assert!(press(&mut fixture, "start", deadline).is_none());
    }
}
