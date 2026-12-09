//! Non-wired presentation for a future explicit, receive-only native trial.
//! The caller owns the authorization and lifecycle. No phase or displayed
//! count constitutes authority, and the view cannot connect or access a profile.
use eframe::egui;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum Phase {
    #[default]
    NotVerified,
    /// The caller has the current verified room authorization.
    Ready,
    Connecting,
    Connected,
    Reconnecting,
    /// Compare the original opaque authorization, not just the numeric room
    /// ID. A replaced or revoked authorization cannot enable Start.
    Stopped {
        same_authority: bool,
    },
    Unavailable,
    SignInExpired,
    /// The current authorization exhausted its receive budget.
    LimitReached,
    Failed,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Action {
    Start,
    Stop,
}

type CopyPair = (&'static str, &'static str);
const START: CopyPair = ("开始接收弹幕", "Start receiving chat");
const STOP: CopyPair = ("停止接收弹幕", "Stop receiving chat");
const DISCLOSURE: CopyPair = (
    "点击开始后，会连接哔哩哔哩，只接收本次核验房间的弹幕。不会发送弹幕、语音播报或连接 OBS。",
    "Choosing Start connects to Bilibili to receive chat only from the room verified for this sign-in. It does not send chat, speak, or connect to OBS.",
);

const LIMIT_REACHED: CopyPair = (
    "已达接收上限并停止接收。先前归档仍保留；重新开始需要新的房间授权。",
    "Receive limit reached. Receiving has stopped; archived messages are retained. Starting again requires a new room authorization.",
);

/// Show a consent choice and a current-session count, if verified by the
/// caller. No lifecycle transition happens here; the caller must recheck its
/// current authorization before acting on a returned intent.
pub(crate) fn show(
    ui: &mut egui::Ui,
    phase: Phase,
    current_count: Option<u64>,
    english: bool,
) -> Option<Action> {
    fn label(ui: &mut egui::Ui, text: impl Into<egui::WidgetText>) -> egui::Response {
        ui.add(egui::Label::new(text.into()).selectable(false).wrap())
    }

    let t = |pair: CopyPair| if english { pair.1 } else { pair.0 };
    label(
        ui,
        egui::RichText::new(t(("接收弹幕试用", "Live chat receive trial"))).heading(),
    );
    label(ui, t(DISCLOSURE));
    let status = match phase {
        Phase::NotVerified => (
            "请先核验本人房间。尚未连接。",
            "Verify your own room first. Not connected.",
        ),
        Phase::Ready => (
            "本人房间已核验。尚未开始接收。",
            "Own room verified. Receiving has not started.",
        ),
        Phase::Connecting => ("正在连接并准备接收。", "Connecting to receive chat."),
        Phase::Connected => ("已连接，正在接收弹幕。", "Connected and receiving chat."),
        Phase::Reconnecting => (
            "接收暂时中断，正在重连。",
            "Chat interrupted. Reconnecting.",
        ),
        Phase::Stopped {
            same_authority: true,
        } => (
            "已停止接收。可重新选择开始。",
            "Chat stopped. You can choose Start again.",
        ),
        Phase::Stopped {
            same_authority: false,
        } => (
            "已停止接收。再次接收前需核验房间。",
            "Chat stopped. Verify the room before starting again.",
        ),
        Phase::Unavailable => ("接收试用暂不可用。", "The receive trial is unavailable."),
        Phase::SignInExpired => (
            "登录已失效。请重新登录并核验房间。",
            "Sign-in expired. Sign in and verify the room again.",
        ),
        Phase::LimitReached => LIMIT_REACHED,
        Phase::Failed => ("本次接收未成功。", "The receive attempt failed."),
    };
    let response = label(ui, egui::RichText::new(t(status)).strong());
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_live(egui::accesskit::Live::Polite);
    });

    // Only active reception or this exact exhausted authorization may show a count.
    if let Some(count) = current_count {
        match phase {
            Phase::Connected => {
                let text = if english {
                    format!("Messages archived this session: {count}.")
                } else {
                    format!("本次已归档 {count} 条弹幕。")
                };
                label(ui, text);
            }
            Phase::Reconnecting | Phase::LimitReached => {
                let text = if english {
                    format!("Keeping the messages already archived this session: {count}.")
                } else {
                    format!("本次已保留 {count} 条归档弹幕。")
                };
                label(ui, text);
            }
            _ => {}
        }
    }

    let (id, caption, action) = match phase {
        Phase::Ready
        | Phase::Stopped {
            same_authority: true,
        } => ("native-receive-trial-start", START, Action::Start),
        Phase::Connecting | Phase::Connected | Phase::Reconnecting => {
            ("native-receive-trial-stop", STOP, Action::Stop)
        }
        Phase::NotVerified
        | Phase::Stopped {
            same_authority: false,
        }
        | Phase::Unavailable
        | Phase::SignInExpired
        | Phase::LimitReached
        | Phase::Failed => {
            return None;
        }
    };
    ui.push_id(id, |ui| ui.button(t(caption)))
        .inner
        .clicked()
        .then_some(action)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Frame {
        action: Option<Action>,
        labels: Vec<(String, egui::Pos2)>,
    }

    impl Frame {
        fn find(&self, text: &str) -> Option<egui::Pos2> {
            self.labels
                .iter()
                .find_map(|(label, at)| (label == text).then_some(*at))
        }
    }

    fn frame(
        ctx: &egui::Context,
        phase: Phase,
        count: Option<u64>,
        english: bool,
        events: Vec<egui::Event>,
    ) -> Frame {
        fn collect(shape: &egui::Shape, labels: &mut Vec<(String, egui::Pos2)>) {
            match shape {
                egui::Shape::Text(text) => {
                    labels.push((
                        text.galley.text().to_owned(),
                        text.pos + text.galley.size() * 0.5,
                    ));
                }
                egui::Shape::Vec(children) => {
                    for child in children {
                        collect(child, labels);
                    }
                }
                _ => {}
            }
        }

        let mut action = None;
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(420.0, 360.0),
                )),
                events,
                ..Default::default()
            },
            |ui| action = show(ui, phase, count, english),
        );
        out.textures_delta.clear();
        assert!(out.platform_output.commands.is_empty());
        assert!(
            out.viewport_output
                .values()
                .flat_map(|viewport| &viewport.commands)
                .all(|command| matches!(command, egui::ViewportCommand::SetTheme(_)))
        );
        let mut labels = Vec::new();
        for shape in &out.shapes {
            collect(&shape.shape, &mut labels);
        }
        Frame { action, labels }
    }

    fn click(
        ctx: &egui::Context,
        phase: Phase,
        at: egui::Pos2,
        count: Option<u64>,
    ) -> Option<Action> {
        let one = |pressed| {
            frame(
                ctx,
                phase,
                count,
                false,
                vec![
                    egui::Event::PointerMoved(at),
                    egui::Event::PointerButton {
                        pos: at,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            )
            .action
        };
        assert_eq!(one(true), None);
        one(false)
    }

    #[test]
    fn fresh_render_never_starts_and_buttons_follow_only_current_authority() {
        let cases = [
            (Phase::default(), None),
            (Phase::Ready, Some(START)),
            (Phase::Connecting, Some(STOP)),
            (Phase::Connected, Some(STOP)),
            (Phase::Reconnecting, Some(STOP)),
            (
                Phase::Stopped {
                    same_authority: true,
                },
                Some(START),
            ),
            (
                Phase::Stopped {
                    same_authority: false,
                },
                None,
            ),
            (Phase::Unavailable, None),
            (Phase::SignInExpired, None),
            (Phase::LimitReached, None),
            (Phase::Failed, None),
        ];
        for english in [false, true] {
            let t = |pair: CopyPair| if english { pair.1 } else { pair.0 };
            for (phase, control) in cases {
                let out = frame(&egui::Context::default(), phase, Some(999), english, vec![]);
                assert_eq!(out.action, None, "{phase:?}");
                assert!(
                    out.find(t(DISCLOSURE)).is_some(),
                    "missing receive-only consent"
                );
                assert_eq!(
                    out.find(t(START)).is_some(),
                    control == Some(START),
                    "{phase:?}"
                );
                assert_eq!(
                    out.find(t(STOP)).is_some(),
                    control == Some(STOP),
                    "{phase:?}"
                );
                assert_eq!(
                    out.labels.iter().any(|(label, _)| label.contains("999")),
                    matches!(
                        phase,
                        Phase::Connected | Phase::Reconnecting | Phase::LimitReached
                    ),
                    "{phase:?}: noncurrent count"
                );
                if phase == Phase::LimitReached {
                    assert!(out.find(t(LIMIT_REACHED)).is_some());
                }
            }
        }
    }

    #[test]
    fn actual_buttons_only_emit_intent_and_revoked_scope_cannot_restart() {
        let ctx = egui::Context::default();
        let ready = frame(&ctx, Phase::Ready, None, false, vec![]);
        let start = ready.find(START.0).expect("explicit Start");
        assert_eq!(click(&ctx, Phase::Ready, start, None), Some(Action::Start));

        let active = frame(&ctx, Phase::Connected, Some(0), false, vec![]);
        assert!(active.find("本次已归档 0 条弹幕。").is_some());
        assert!(active.find(START.0).is_none());
        let stop = active.find(STOP.0).expect("explicit Stop");
        assert_eq!(
            click(&ctx, Phase::Connected, stop, Some(0)),
            Some(Action::Stop)
        );

        let revoked = Phase::Stopped {
            same_authority: false,
        };
        let out = frame(&ctx, revoked, Some(999), false, vec![]);
        assert!(out.find(START.0).is_none());
        assert_eq!(click(&ctx, revoked, start, Some(999)), None);

        let authorized_stop = Phase::Stopped {
            same_authority: true,
        };
        let next = frame(&ctx, authorized_stop, None, false, vec![]);
        assert_eq!(next.action, None);
        let start = next
            .find(START.0)
            .expect("fresh Start for the same authorization");
        assert_eq!(
            click(&ctx, authorized_stop, start, None),
            Some(Action::Start)
        );
    }
}
