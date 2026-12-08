//! Read-only presentation for the isolated QA controller receive route.
//! Authorization, archive freshness and explicit command handling belong to
//! the owner. This layer never connects to a room, plays audio or starts work.
use crate::core_flow_status::Stage;
use eframe::egui::{self, RichText};
use std::num::{NonZeroU64, NonZeroUsize};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct View(State);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum State {
    AwaitVerification,
    Ready,
    Receiving,
    AwaitReceipt,
    Received {
        messages: NonZeroU64,
        announcement: Announcement,
    },
    Failed,
    Closed,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Announcement {
    NotVerified,
    Pending,
    Verified(NonZeroUsize),
    Failed,
}

impl View {
    /// `current_total` comes only from a read-only page of the *current*
    /// authorized synthetic archive. An enqueue/worker flag alone is never
    /// evidence of receipt; a page is not evidence of verified PCM either.
    pub(crate) fn from_stage(
        room_verified: bool,
        stage: Option<Stage>,
        current_total: Option<u64>,
    ) -> Self {
        if !room_verified {
            return Self(State::AwaitVerification);
        }
        let messages = current_total.and_then(NonZeroU64::new);
        let received = |announcement| match (messages, announcement) {
            (Some(messages), announcement) => State::Received {
                messages,
                announcement,
            },
            (None, Announcement::Failed) => State::Failed,
            (None, _) => State::AwaitReceipt,
        };
        let state = match stage {
            None | Some(Stage::AwaitSignIn) => State::Ready,
            Some(Stage::Receiving) => State::Receiving,
            Some(Stage::FeedFailed) => State::Failed,
            Some(Stage::Closed) => State::Closed,
            Some(Stage::Received) => received(Announcement::NotVerified),
            Some(Stage::AnnouncementPending) => received(Announcement::Pending),
            Some(Stage::MemoryPcm(frames)) => received(Announcement::Verified(frames)),
            Some(Stage::AnnouncementFailed) => received(Announcement::Failed),
        };
        Self(state)
    }

    /// A compact visual masthead. The accessible detail still belongs in
    /// `show`, not only in a Painter caption or color-coded indicator.
    pub(crate) fn label(self, english: bool) -> &'static str {
        let (zh, en) = match self.0 {
            State::AwaitVerification => ("QA · 等待房间核验", "QA · Awaiting room verification"),
            State::Ready => ("QA · 未开始测试接收", "QA · Test feed not started"),
            State::Receiving => ("QA · 正在接收测试弹幕", "QA · Receiving test chat"),
            State::AwaitReceipt => ("QA · 尚无归档回执", "QA · Awaiting archive receipt"),
            State::Received { .. } => ("QA · 已收到测试弹幕", "QA · Test chat received"),
            State::Failed => ("QA · 测试接收失败", "QA · Test feed failed"),
            State::Closed => ("QA · 测试接收已结束", "QA · Test feed closed"),
        };
        if english { en } else { zh }
    }

    pub(crate) fn show(self, ui: &mut egui::Ui, english: bool) {
        let t = |zh, en| if english { en } else { zh };
        let primary = ui.add(egui::Label::new(RichText::new(self.label(english)).strong()).wrap());
        ui.ctx().accesskit_node_builder(primary.id, |node| {
            node.set_live(egui::accesskit::Live::Polite)
        });
        if let State::Received {
            messages,
            announcement,
        } = self.0
        {
            let history = if english {
                format!("Test messages archived: {messages}.")
            } else {
                format!("已归档 {messages} 条测试弹幕。")
            };
            ui.add(egui::Label::new(history).wrap());
            let detail = match announcement {
                Announcement::NotVerified => t(
                    "仅确认收到弹幕，未验证内存音频。",
                    "Receipt only. Memory audio is not verified.",
                )
                .to_owned(),
                Announcement::Pending => t(
                    "等待验证内存音频。",
                    "Awaiting verification of memory audio.",
                )
                .to_owned(),
                Announcement::Failed => {
                    t("内存音频未通过验证。", "Memory audio was not verified.").to_owned()
                }
                Announcement::Verified(frames) => {
                    if english {
                        format!("Verified in memory: {frames} PCM frames. Not played.")
                    } else {
                        format!("已验证内存 PCM：{frames} 帧。未播放。")
                    }
                }
            };
            ui.add(egui::Label::new(detail).wrap());
        }
        ui.add(
            egui::Label::new(
                RichText::new(t(
                    "仅本机 QA：不连接真实直播间，也不向扬声器输出。",
                    "Local QA only. No connection to a real room or speaker output.",
                ))
                .weak(),
            )
            .wrap(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, RawInput, Rect, Shape, ViewportId, pos2, vec2};

    fn draw(view: View, english: bool, dpr: f32) -> Vec<String> {
        let ctx = Context::default();
        ctx.enable_accesskit();
        #[cfg(windows)]
        crate::fonts::install(&ctx, true).expect("bundled native QA fonts");
        let rect = Rect::from_min_size(pos2(0., 0.), vec2(286., 260.));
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
        assert_eq!(out.pixels_per_point, dpr);
        assert!(out.platform_output.commands.is_empty());
        assert!(
            out.platform_output
                .accesskit_update
                .as_ref()
                .unwrap()
                .nodes
                .iter()
                .any(|(_, node)| {
                    node.role() == egui::accesskit::Role::Label
                        && node.value() == Some(view.label(english))
                        && node.live() == Some(egui::accesskit::Live::Polite)
                })
        );

        fn inspect(shape: &Shape, clip: Rect, text: &mut Vec<String>) {
            match shape {
                Shape::Text(shape) => {
                    let bounds = shape.visual_bounding_rect();
                    assert!(
                        clip.expand(1.).contains_rect(bounds),
                        "label out of clip: {bounds:?} {:?}",
                        shape.galley.text()
                    );
                    text.push(shape.galley.text().to_owned());
                }
                Shape::Vec(children) => {
                    for child in children {
                        inspect(child, clip, text);
                    }
                }
                _ => {}
            }
        }
        let mut text = Vec::new();
        for clipped in &out.shapes {
            inspect(&clipped.shape, rect.intersect(clipped.clip_rect), &mut text);
        }
        out.textures_delta.clear();
        assert!(text.iter().any(|part| part == view.label(english)));
        text
    }

    #[test]
    fn unauthorized_hides_previous_receipt_even_with_stale_input() {
        let pcm = Stage::from_verified_frames(719);
        let inactive = View::from_stage(false, Some(pcm), Some(913));
        assert_eq!(inactive, View::from_stage(false, None, None));
        for english in [false, true] {
            let text = draw(inactive, english, 2.).join("\n");
            for forbidden in ["913", "719", "PCM", "已收到", "chat received"] {
                assert!(!text.contains(forbidden));
            }
        }
    }

    #[test]
    fn receipt_and_pcm_need_an_authorized_nonempty_archive() {
        for stage in [
            Stage::Received,
            Stage::AnnouncementPending,
            Stage::from_verified_frames(719),
        ] {
            for total in [None, Some(0)] {
                assert_eq!(
                    View::from_stage(true, Some(stage), total),
                    View(State::AwaitReceipt)
                );
            }
        }
        for (english, dpr) in [(false, 1.), (true, 1.5)] {
            let no_receipt = View::from_stage(true, Some(Stage::from_verified_frames(719)), None);
            let text = draw(no_receipt, english, dpr).join("\n");
            for forbidden in ["719", "PCM", "已收到", "chat received"] {
                assert!(!text.contains(forbidden));
            }
        }
        assert_eq!(View::from_stage(true, None, Some(9)), View(State::Ready));
        assert_eq!(
            View::from_stage(true, Some(Stage::FeedFailed), Some(9)),
            View(State::Failed)
        );
        assert_eq!(
            View::from_stage(true, Some(Stage::Closed), Some(9)),
            View(State::Closed)
        );
    }

    #[test]
    fn bilingual_receipt_distinguishes_verified_pcm_from_speakers() {
        let received = View::from_stage(true, Some(Stage::Received), Some(913));
        let pending = View::from_stage(true, Some(Stage::AnnouncementPending), Some(913));
        let pcm = View::from_stage(true, Some(Stage::from_verified_frames(719)), Some(913));
        for (english, dpr) in [(false, 1.), (true, 1.5)] {
            for view in [received, pending] {
                let text = draw(view, english, dpr).join("\n");
                assert!(text.contains("913"));
                assert!(!text.contains("719"));
            }
            let text = draw(pcm, english, dpr).join("\n");
            assert!(text.contains("913") && text.contains("719"));
            assert!(text.contains(if english {
                "Not played."
            } else {
                "未播放。"
            }));
        }
    }
}
