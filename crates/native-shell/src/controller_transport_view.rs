//! Status for the injected, display-only QA receive route. The owner binds
//! the transport and its archive to one verified room capability. This view
//! infers neither a connection nor permission from a historical message.
use danmakuvoice_engine::live::synthetic::MAX_FIXTURE_EVENTS;
use eframe::egui::{self, RichText};

// trial_transport reserves a whole batch (five events) or reconnect (one).
const BATCH_EVENTS: u64 = 5;
const RECONNECT_EVENTS: u64 = 1;
const NEAR_CAP: u64 = MAX_FIXTURE_EVENTS - (BATCH_EVENTS - 1);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Phase {
    Unauthorized,
    /// The room was verified, but the test receiver was not started.
    Ready,
    Connecting,
    Connected,
    Reconnecting,
    Failed,
    /// The receive session has ended, not just lost its transport temporarily.
    Closed,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct View {
    phase: Phase,
    archive_total: Option<u64>,
}

impl View {
    /// The count must come from the same authorization's accepted archive,
    /// never an enqueue attempt, recent-buffer length, or transport statistic.
    /// `None` means unknown, rather than a known empty session.
    pub(crate) fn new(phase: Phase, archive_total: Option<u64>) -> Self {
        let archive_total = match phase {
            Phase::Connecting | Phase::Connected | Phase::Reconnecting | Phase::Failed => {
                archive_total
            }
            Phase::Unauthorized | Phase::Ready | Phase::Closed => None,
        };
        Self {
            phase,
            archive_total,
        }
    }

    pub(crate) fn label(self, english: bool) -> &'static str {
        let (zh, en) = match self.phase {
            Phase::Unauthorized => ("QA · 等待房间核验", "QA · Awaiting room verification"),
            Phase::Ready => (
                "QA · 房间已核验，尚未接收",
                "QA · Room verified; test feed not started",
            ),
            Phase::Connecting => ("QA · 正在连接测试接收", "QA · Connecting test feed"),
            Phase::Connected => ("QA · 测试接收已连接", "QA · Test feed connected"),
            Phase::Reconnecting => (
                "QA · 测试接收中断，等待重连",
                "QA · Test feed interrupted; awaiting reconnect",
            ),
            Phase::Failed => ("QA · 测试接收失败", "QA · Test feed failed"),
            Phase::Closed => ("QA · 测试接收已关闭", "QA · Test feed closed"),
        };
        if english { en } else { zh }
    }

    fn detail(self, english: bool) -> Option<String> {
        let t = |zh, en| if english { en } else { zh };
        match (self.phase, self.archive_total) {
            (Phase::Connected, None) => {
                Some(t("正在读取本会话归档。", "Reading this session’s archive.").into())
            }
            (Phase::Connected, Some(0)) => Some(
                t(
                    "已连接，但还没有归档弹幕。",
                    "Connected; no messages archived yet.",
                )
                .into(),
            ),
            (_, None | Some(0)) => None,
            (Phase::Connected, Some(n)) => Some(if english {
                format!("Test messages archived: {n}.")
            } else {
                format!("本会话已归档 {n} 条测试弹幕。")
            }),
            (_, Some(n)) => Some(if english {
                format!("Keeping {n} previously archived test messages.")
            } else {
                format!("保留此前已归档的 {n} 条测试弹幕。")
            }),
        }
    }

    fn capacity_note(self, english: bool) -> Option<String> {
        let count = self.archive_total?;
        (count >= NEAR_CAP).then(|| {
            if english {
                format!("Limit: {MAX_FIXTURE_EVENTS} events. A batch needs {BATCH_EVENTS} free slots; reconnect needs {RECONNECT_EVENTS}. Verify the room again for a fresh session.")
            } else {
                format!("本轮上限 {MAX_FIXTURE_EVENTS} 条。每批需 {BATCH_EVENTS} 个空位，重连需 {RECONNECT_EVENTS} 个。重新核验房间可开始新会话。")
            }
        })
    }

    pub(crate) fn show(self, ui: &mut egui::Ui, english: bool) {
        let primary = ui.add(egui::Label::new(RichText::new(self.label(english)).strong()).wrap());
        // Announce connection-state changes, not every individual count update.
        ui.ctx().accesskit_node_builder(primary.id, |node| {
            node.set_live(egui::accesskit::Live::Polite);
        });
        if let Some(detail) = self.detail(english) {
            ui.add(egui::Label::new(detail).wrap());
        }
        if let Some(note) = self.capacity_note(english) {
            ui.add(egui::Label::new(note).wrap());
        }
        let scope = if english {
            "Local synthetic data. No live-room connection or audio-device output."
        } else {
            "仅本机合成数据，不连接实际直播间，也不向音频设备输出。"
        };
        ui.add(egui::Label::new(RichText::new(scope).weak()).wrap());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, RawInput, Rect, Shape, ViewportId, pos2, vec2};

    fn draw(view: View, english: bool, dpr: f32) -> String {
        let ctx = Context::default();
        ctx.enable_accesskit();
        #[cfg(windows)]
        crate::fonts::install(&ctx, true).expect("bundled native QA fonts");
        let rect = Rect::from_min_size(pos2(0., 0.), vec2(286., 200.));
        let mut input = RawInput {
            screen_rect: Some(rect),
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(dpr);
        let mut out = ctx.run_ui(input, |ui| view.show(ui, english));
        out.textures_delta.clear(); // Headless: no GPU sink, also on assertion failure.
        assert_eq!(out.pixels_per_point, dpr);
        assert!(out.platform_output.commands.is_empty());
        for command in out
            .viewport_output
            .values()
            .flat_map(|viewport| &viewport.commands)
        {
            // egui itself synchronizes the native titlebar theme on the first
            // frame. Focus, capture, visibility and other commands stay absent.
            assert!(
                matches!(command, egui::ViewportCommand::SetTheme(_)),
                "unexpected viewport command: {command:?}"
            );
        }
        let a11y = out.platform_output.accesskit_update.as_ref().unwrap();
        assert!(a11y.nodes.iter().any(|(_, node)| {
            node.role() == egui::accesskit::Role::Label
                && node.value() == Some(view.label(english))
                && node.live() == Some(egui::accesskit::Live::Polite)
        }));

        fn collect(shape: &Shape, clip: Rect, text: &mut String) {
            match shape {
                Shape::Text(shape) => {
                    let bounds = shape.visual_bounding_rect();
                    assert!(
                        clip.expand(1.).contains_rect(bounds),
                        "out-of-clip label: {:?}",
                        shape.galley.text()
                    );
                    text.push_str(shape.galley.text());
                    text.push('\n');
                }
                Shape::Vec(children) => {
                    for child in children {
                        collect(child, clip, text);
                    }
                }
                _ => {}
            }
        }
        let mut text = String::new();
        for clipped in &out.shapes {
            collect(&clipped.shape, rect.intersect(clipped.clip_rect), &mut text);
        }
        assert!(text.contains(view.label(english)));
        assert!(text.contains(if english {
            "No live-room connection or audio-device output."
        } else {
            "不连接实际直播间，也不向音频设备输出。"
        }));
        text
    }

    #[test]
    fn authorization_and_final_close_hide_previous_archive() {
        for (english, dpr) in [(false, 2.), (true, 1.5)] {
            for phase in [Phase::Unauthorized, Phase::Ready, Phase::Closed] {
                assert_eq!(View::new(phase, Some(851)), View::new(phase, None));
                let text = draw(View::new(phase, Some(851)), english, dpr);
                assert!(!text.contains("851"));
                assert!(!text.contains("Test feed connected") && !text.contains("测试接收已连接"));
            }
        }
    }

    #[test]
    fn verified_reconnect_keeps_prior_archive_without_a_fresh_receipt_claim() {
        for (english, dpr) in [(false, 1.), (true, 1.5)] {
            for phase in [Phase::Connecting, Phase::Reconnecting, Phase::Failed] {
                let text = draw(View::new(phase, Some(851)), english, dpr);
                assert!(text.contains(if english {
                    "Keeping 851 previously archived test messages."
                } else {
                    "保留此前已归档的 851 条测试弹幕。"
                }));
                assert!(!text.contains("Test feed connected") && !text.contains("测试接收已连接"));
            }
        }
    }

    #[test]
    fn capacity_hint_only_appears_when_a_full_batch_no_longer_fits() {
        assert!(
            View::new(Phase::Connected, Some(1019))
                .capacity_note(true)
                .is_none()
        );
        let near = View::new(Phase::Connected, Some(1020))
            .capacity_note(true)
            .unwrap();
        assert!(near.contains("1024") && near.contains("5 free slots") && near.contains("needs 1"));
        assert!(near.contains("Verify the room again"));
        let full = View::new(Phase::Reconnecting, Some(1024))
            .capacity_note(false)
            .unwrap();
        assert!(full.contains("重连需 1 个") && full.contains("重新核验房间"));
        assert!(
            View::new(Phase::Unauthorized, Some(1024))
                .capacity_note(true)
                .is_none()
        );
    }

    #[test]
    fn connected_distinguishes_unknown_empty_and_existing_history() {
        for (english, dpr) in [(false, 2.), (true, 1.)] {
            let unknown = draw(View::new(Phase::Connected, None), english, dpr);
            let empty = draw(View::new(Phase::Connected, Some(0)), english, dpr);
            let archived = draw(View::new(Phase::Connected, Some(851)), english, dpr);
            let empty_marker = if english {
                "no messages archived yet"
            } else {
                "还没有归档弹幕"
            };
            assert!(empty.contains(empty_marker));
            assert!(!unknown.contains(empty_marker) && !archived.contains(empty_marker));
            assert!(archived.contains("851"));
            assert!(!archived.contains("PCM") && !archived.contains("已播报"));
        }
    }
}
