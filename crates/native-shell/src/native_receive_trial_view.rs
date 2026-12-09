//! Read-only presentation for the explicit, receive-only native trial.
//! The caller owns the authorization and lifecycle. No phase or displayed
//! count constitutes authority, and the view cannot connect or access a profile.
use danmakuvoice::{EventKind, NativeReceivePhase, NativeReceiveRow, NativeReceiveView};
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
    Stopping,
    /// Compare the original opaque authorization, not just the numeric room
    /// ID. A replaced or revoked authorization cannot enable Start.
    Stopped {
        same_authority: bool,
    },
    Unavailable,
    RoomUnavailable,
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
    "点击开始后，会连接哔哩哔哩，只接收本次核验房间的直播消息。记录暂存在内存，不会发送弹幕、语音播报或连接 OBS。",
    "Start connects to Bilibili to receive live messages only from the room verified for this sign-in. Records stay in memory. This trial does not send chat, speak, or connect to OBS.",
);

const LIMIT_REACHED: CopyPair = (
    "已达接收上限并停止接收。先前归档仍保留；重新开始需要新的房间授权。",
    "Receive limit reached. Receiving has stopped; archived messages are retained. Starting again requires a new room authorization.",
);

fn label(ui: &mut egui::Ui, text: impl Into<egui::WidgetText>) -> egui::Response {
    ui.add(egui::Label::new(text.into()).selectable(false).wrap())
}

/// Show a consent choice and a current-session count, if verified by the
/// caller. No lifecycle transition happens here; the caller must recheck its
/// current authorization before acting on a returned intent.
pub(crate) fn show(
    ui: &mut egui::Ui,
    phase: Phase,
    current_count: Option<u64>,
    english: bool,
) -> Option<Action> {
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
        Phase::Stopping => ("正在停止接收。", "Stopping chat reception."),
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
        Phase::RoomUnavailable => (
            "无法连接已核验的房间。请重新登录并核验房间。",
            "The verified room is unavailable. Sign in and verify the room again.",
        ),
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
                    format!("Live events archived this session: {count}.")
                } else {
                    format!("本次已归档 {count} 条直播消息。")
                };
                label(ui, text);
            }
            Phase::Reconnecting | Phase::LimitReached => {
                let text = if english {
                    format!("Keeping the live events already archived this session: {count}.")
                } else {
                    format!("本次保留已归档的 {count} 条直播消息。")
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
        | Phase::Stopping
        | Phase::Stopped {
            same_authority: false,
        }
        | Phase::Unavailable
        | Phase::RoomUnavailable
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

const LATEST_ROWS: usize = 64;
const HISTORY_SCROLL: &str = "native-receive-trial-history";
const HISTORY_TITLE: CopyPair = ("本次接收记录", "This session’s receive history");
const HISTORY_EMPTY: CopyPair = ("尚未归档直播消息。", "No live events archived yet.");
const HISTORY_UNNAMED: CopyPair = ("未提供昵称", "No display name");

fn history_rows(view: Option<&NativeReceiveView>) -> Option<&[NativeReceiveRow]> {
    let view = view?;
    if !matches!(
        view.phase,
        NativeReceivePhase::Connected
            | NativeReceivePhase::Reconnecting
            | NativeReceivePhase::LimitReached
    ) {
        return None;
    }
    let page = view.page.as_ref()?;
    // Desktop supplies newest first. Do not sort by displayed data, fill
    // missing rows from a previous frame, or derive the count from this slice.
    Some(&page.rows[..page.rows.len().min(LATEST_ROWS)])
}

/// Render only the current authorization's bounded desktop projection.
/// Pass None before authorization or immediately upon hiding/revoking it.
/// Even an unexpected page on a non-displayable phase cannot render.
pub(crate) fn show_history(ui: &mut egui::Ui, view: Option<&NativeReceiveView>, english: bool) {
    let rows = history_rows(view);
    let id = ui.make_persistent_id(egui::IdSalt::new(HISTORY_SCROLL));
    let focus = id.with("keyboard");
    let anchor_id = id.with("page");
    let anchor = view.and_then(|v| v.page.as_ref()).and_then(|p| {
        p.latest_while_paging
            .as_ref()
            .and_then(|_| p.rows.first().map(|row| row.sequence))
    });
    let empty = rows.is_none_or(<[_]>::is_empty);
    ui.data_mut(|data| {
        if empty || data.get_temp::<Option<u64>>(anchor_id) != Some(anchor) {
            data.remove::<egui::scroll_area::State>(id);
        }
        if empty {
            data.remove::<Option<u64>>(anchor_id);
        } else {
            data.insert_temp(anchor_id, anchor);
        }
    });
    if empty {
        ui.memory_mut(|memory| memory.surrender_focus(focus));
    }
    let Some(rows) = rows else {
        return;
    };
    let t = |pair: CopyPair| if english { pair.1 } else { pair.0 };
    label(ui, egui::RichText::new(t(HISTORY_TITLE)).strong());
    if rows.is_empty() {
        label(ui, t(HISTORY_EMPTY));
        return;
    }

    let scroll = egui::ScrollArea::vertical()
        .animated(false)
        .id_salt(HISTORY_SCROLL)
        .max_height(256.0)
        .auto_shrink([false, true]);

    crate::history::keyboard_scroll_area(
        ui,
        scroll,
        focus,
        t((
            "本次接收记录。可用 Page Up、Page Down、Home 或 End 键滚动。",
            "Receive history. Scroll with Page Up, Page Down, Home or End.",
        )),
        |ui| {
            for row in rows {
                ui.push_id(row.sequence, |ui| {
                    let kind = match row.kind {
                        EventKind::Danmaku => ("弹幕", "Chat"),
                        EventKind::Gift => ("礼物", "Gift"),
                        EventKind::SuperChat => ("醒目留言", "Super Chat"),
                        EventKind::Guard => ("上舰", "Membership"),
                        EventKind::Entry => ("进入房间", "Room entry"),
                    };
                    label(ui, t(kind));
                    let name = if row.user_name.trim().is_empty() {
                        t(HISTORY_UNNAMED)
                    } else {
                        row.user_name.as_str()
                    };
                    label(ui, name);
                    if !row.text.trim().is_empty() {
                        // Label is inert even for URL-looking or markup-like
                        // text: no links, media, or text selection.
                        label(ui, row.text.as_str());
                    }
                    ui.separator();
                });
            }
        },
    );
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
        render_frame(ctx, events, |ui| show(ui, phase, count, english))
    }

    fn render_frame(
        ctx: &egui::Context,
        events: Vec<egui::Event>,
        mut paint: impl FnMut(&mut egui::Ui) -> Option<Action>,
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
            |ui| action = paint(ui),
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

    fn page(phase: NativeReceivePhase, rows: Vec<NativeReceiveRow>) -> NativeReceiveView {
        NativeReceiveView {
            phase,
            page: Some(danmakuvoice::NativeReceivePage {
                latest_while_paging: None,
                messages: rows.len() as u64,
                rows,
            }),
        }
    }

    fn item(sequence: u64, kind: EventKind, name: &str, text: &str) -> NativeReceiveRow {
        NativeReceiveRow {
            sequence,
            kind,
            user_name: name.into(),
            text: text.into(),
        }
    }

    fn history_frame(
        ctx: &egui::Context,
        view: Option<&NativeReceiveView>,
        english: bool,
    ) -> Frame {
        render_frame(ctx, vec![], |ui| {
            show_history(ui, view, english);
            None
        })
    }

    #[test]
    fn retained_history_is_plain_text_with_readable_event_fields() {
        let inert = "<img>[example](https://example.invalid/asset.png)";
        for (kind, labels, name, body) in [
            (EventKind::Danmaku, ("弹幕", "Chat"), "Test viewer", inert),
            (EventKind::Gift, ("礼物", "Gift"), "Test giver", "星 ×2"),
            (
                EventKind::SuperChat,
                ("醒目留言", "Super Chat"),
                "Highlighted viewer",
                "留言",
            ),
            (
                EventKind::Guard,
                ("上舰", "Membership"),
                "Test member",
                "合成舰长",
            ),
            (EventKind::Entry, ("进入房间", "Room entry"), "", ""),
        ] {
            for english in [false, true] {
                let view = page(
                    NativeReceivePhase::Connected,
                    vec![item(5, kind, name, body)],
                );
                let out = history_frame(&egui::Context::default(), Some(&view), english);
                assert!(
                    out.find(if english { labels.1 } else { labels.0 })
                        .is_some()
                );
                let expected_name = if name.is_empty() {
                    if english {
                        HISTORY_UNNAMED.1
                    } else {
                        HISTORY_UNNAMED.0
                    }
                } else {
                    name
                };
                assert!(out.find(expected_name).is_some());
                if body.is_empty() {
                    assert_eq!(out.labels.len(), 3);
                } else {
                    assert!(out.find(body).is_some(), "body was not rendered literally");
                }
            }
        }
    }

    #[test]
    fn masked_or_missing_page_never_reuses_last_visible_row() {
        let ctx = egui::Context::default();
        let prior_name = "Test previous session";
        let prior_message = "Previous sample message must disappear";
        for phase in [
            NativeReceivePhase::Connected,
            NativeReceivePhase::Reconnecting,
            NativeReceivePhase::LimitReached,
        ] {
            let view = page(
                phase,
                vec![item(9, EventKind::Danmaku, prior_name, prior_message)],
            );
            let active = history_frame(&ctx, Some(&view), true);
            assert!(active.find(prior_name).is_some());
            assert!(active.find(prior_message).is_some());
        }

        for phase in [
            NativeReceivePhase::Ready,
            NativeReceivePhase::Connecting,
            NativeReceivePhase::RoomUnavailable,
            NativeReceivePhase::SignInExpired,
            NativeReceivePhase::Stopped,
            NativeReceivePhase::Failed,
        ] {
            // An unexpected stale page still isn't rendered after the phase changes.
            let hidden = page(
                phase,
                vec![item(9, EventKind::Danmaku, prior_name, prior_message)],
            );
            assert!(
                history_frame(&ctx, Some(&hidden), true).labels.is_empty(),
                "{phase:?}"
            );
        }

        let missing = NativeReceiveView {
            phase: NativeReceivePhase::Connected,
            page: None,
        };
        assert!(history_frame(&ctx, Some(&missing), true).labels.is_empty());
        assert!(history_frame(&ctx, None, true).labels.is_empty());
        let live_but_empty = page(NativeReceivePhase::Connected, vec![]);
        let empty = history_frame(&ctx, Some(&live_but_empty), true);
        assert!(empty.find(HISTORY_EMPTY.1).is_some());
        assert!(empty.find(prior_name).is_none());
    }

    #[test]
    fn keyboard_pages_only_the_focused_receive_list_and_revocation_clears_focus() {
        let ctx = egui::Context::default();
        let messages = page(
            NativeReceivePhase::Connected,
            (1..=64)
                .rev()
                .map(|n| item(n, EventKind::Danmaku, "Test", &format!("line {n}")))
                .collect(),
        );
        let press = |key, pressed| {
            render_frame(
                &ctx,
                vec![egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                |ui| {
                    show_history(ui, Some(&messages), true);
                    None
                },
            );
        };
        let first_y = history_frame(&ctx, Some(&messages), true)
            .find("line 64")
            .unwrap()
            .y;
        press(egui::Key::End, true);
        press(egui::Key::End, false);
        assert_eq!(
            history_frame(&ctx, Some(&messages), true)
                .find("line 64")
                .unwrap()
                .y,
            first_y
        );
        press(egui::Key::Tab, true);
        press(egui::Key::Tab, false);
        assert!(ctx.memory(|m| m.focused().is_some()));
        press(egui::Key::End, true);
        press(egui::Key::End, false);
        assert!(
            history_frame(&ctx, Some(&messages), true)
                .find("line 64")
                .is_none_or(|p| p.y < first_y - 32.)
        );
        press(egui::Key::Home, true);
        press(egui::Key::Home, false);
        assert_eq!(
            history_frame(&ctx, Some(&messages), true)
                .find("line 64")
                .unwrap()
                .y,
            first_y
        );
        history_frame(&ctx, None, true);
        assert!(ctx.memory(|m| m.focused().is_none()));
    }

    #[test]
    fn replacement_history_opens_at_newest_after_scrolling_previous_session() {
        let messages = |prefix: &str| {
            page(
                NativeReceivePhase::Connected,
                (1..=64)
                    .rev()
                    .map(|n| {
                        item(
                            n,
                            EventKind::Danmaku,
                            "Test viewer",
                            &format!("{prefix} {n}"),
                        )
                    })
                    .collect(),
            )
        };
        let a = messages("Earlier");
        let b = messages("New");
        let empty = page(NativeReceivePhase::Connected, vec![]);
        for masked in [None, Some(&empty)] {
            let ctx = egui::Context::default();
            let first_y = history_frame(&ctx, Some(&a), true)
                .find("Earlier 64")
                .unwrap()
                .y;
            let _ = render_frame(
                &ctx,
                vec![
                    egui::Event::PointerMoved(egui::pos2(75.0, 120.0)),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: egui::vec2(0.0, -210.0),
                        phase: egui::TouchPhase::Move,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                |ui| {
                    show_history(ui, Some(&a), true);
                    None
                },
            );
            for _ in 0..40 {
                let _ = history_frame(&ctx, Some(&a), true);
            }
            let scrolled = history_frame(&ctx, Some(&a), true);
            assert!(
                scrolled
                    .find("Earlier 64")
                    .is_none_or(|p| p.y < first_y - 8.0)
            );
            let _ = history_frame(&ctx, masked, true);
            let next = history_frame(&ctx, Some(&b), true);
            let y = next
                .find("New 64")
                .expect("the newest row must be on screen")
                .y;
            assert!(
                (y - first_y).abs() < 1.0,
                "replacement inherited scroll offset: {y} vs {first_y}"
            );
        }
    }

    #[test]
    fn history_never_exceeds_newest_sixty_four_from_desktop() {
        let view = page(
            NativeReceivePhase::Connected,
            (1..=70)
                .rev()
                .map(|n| item(n, EventKind::Danmaku, "Test viewer", "Sample message"))
                .collect(),
        );
        let rows = history_rows(Some(&view)).expect("current desktop projection");
        assert_eq!(
            (rows.len(), rows[0].sequence, rows[63].sequence),
            (64, 70, 7)
        );
        assert_eq!(view.page.as_ref().unwrap().messages, 70);
    }

    #[test]
    fn fresh_render_never_starts_and_buttons_follow_only_current_authority() {
        let cases = [
            (Phase::default(), None),
            (Phase::Ready, Some(START)),
            (Phase::Connecting, Some(STOP)),
            (Phase::Connected, Some(STOP)),
            (Phase::Reconnecting, Some(STOP)),
            (Phase::Stopping, None),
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
            (Phase::RoomUnavailable, None),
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
    fn keyboard_focus_cannot_cross_from_start_to_stop_or_restart_replaced_scope() {
        let ctx = egui::Context::default();
        let key = |phase, key, pressed, repeat| {
            let event = egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat,
                modifiers: egui::Modifiers::NONE,
            };
            frame(&ctx, phase, None, false, vec![event]).action
        };
        let tab = |phase| {
            assert_eq!(key(phase, egui::Key::Tab, true, false), None);
            assert_eq!(key(phase, egui::Key::Tab, false, false), None);
            ctx.memory(|memory| memory.focused())
                .expect("receive control reachable without a pointer")
        };
        let _ = frame(&ctx, Phase::Ready, None, false, vec![]);
        assert_eq!(key(Phase::Ready, egui::Key::Enter, true, false), None);
        assert_eq!(key(Phase::Ready, egui::Key::Enter, false, false), None);
        let start_id = tab(Phase::Ready);
        assert_eq!(
            key(Phase::Ready, egui::Key::Enter, true, false),
            Some(Action::Start)
        );
        assert_eq!(key(Phase::Connecting, egui::Key::Enter, true, true), None);
        assert_eq!(
            key(Phase::Reconnecting, egui::Key::Enter, false, false),
            None
        );
        let stop_id = tab(Phase::Reconnecting);
        assert_ne!(start_id, stop_id);
        assert_eq!(
            key(Phase::Reconnecting, egui::Key::Space, true, false),
            Some(Action::Stop)
        );
        let revoked = Phase::Stopped {
            same_authority: false,
        };
        assert_eq!(key(revoked, egui::Key::Space, true, true), None);
        assert_eq!(key(revoked, egui::Key::Space, false, false), None);
        assert_eq!(key(Phase::Ready, egui::Key::Space, true, false), None);
    }

    #[test]
    fn actual_buttons_only_emit_intent_and_revoked_scope_cannot_restart() {
        let ctx = egui::Context::default();
        let ready = frame(&ctx, Phase::Ready, None, false, vec![]);
        let start = ready.find(START.0).expect("explicit Start");
        assert_eq!(click(&ctx, Phase::Ready, start, None), Some(Action::Start));

        let active = frame(&ctx, Phase::Connected, Some(0), false, vec![]);
        assert!(active.find("本次已归档 0 条直播消息。").is_some());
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
