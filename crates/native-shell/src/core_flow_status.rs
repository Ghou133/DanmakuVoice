//! Status copy for the opt-in QA flow, with the standalone feed's original
//! no-audio labels. The host supplies the current session's observation;
//! this module never retains receipts, starts work or shows raw IDs.
use eframe::egui;
use std::num::NonZeroUsize;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Stage {
    AwaitSignIn,
    Receiving,
    Received,
    AnnouncementPending,
    MemoryPcm(NonZeroUsize),
    AnnouncementFailed,
    FeedFailed,
    Closed,
}

impl Stage {
    /// Use only with the frame count from a matched terminal engine receipt,
    /// not an enqueue tag, submitted event, or a memory buffer's capacity.
    pub(crate) fn from_verified_frames(frames: usize) -> Self {
        match NonZeroUsize::new(frames) {
            Some(frames) => Self::MemoryPcm(frames),
            None => Self::AnnouncementFailed,
        }
    }

    pub(crate) fn label(self, english: bool) -> &'static str {
        let (zh, en) = match self {
            Self::AwaitSignIn => ("QA · 等待模拟登录", "QA · Waiting for simulated sign-in"),
            Self::Receiving => ("QA · 正在加载合成数据", "QA · Loading synthetic data"),
            Self::Received => (
                "QA · 引擎合成弹幕 · 无音频",
                "QA · Synthetic engine feed · No audio",
            ),
            Self::AnnouncementPending => (
                "QA · 等待验证测试播报",
                "QA · Waiting for test announcement verification",
            ),
            Self::MemoryPcm(_) => ("QA · 已验证内存 PCM", "QA · In-memory PCM verified"),
            Self::AnnouncementFailed => (
                "QA · 未能验证测试播报",
                "QA · Test announcement not verified",
            ),
            Self::FeedFailed => (
                "QA · 合成数据加载失败",
                "QA · Could not load synthetic data",
            ),
            Self::Closed => ("QA · 合成数据已关闭", "QA · Synthetic feed closed"),
        };
        if english { en } else { zh }
    }

    pub(crate) fn show(self, ui: &mut egui::Ui, english: bool) {
        let tr = |zh, en| if english { en } else { zh };
        ui.label(self.label(english));
        match self {
            Self::Received => {
                ui.label(tr(
                    "这一步仅确认收到弹幕，不代表已验证播报。",
                    "This confirms message receipt only, not an announcement.",
                ));
            }
            Self::AnnouncementPending | Self::AnnouncementFailed => {
                ui.label(tr("尚无已验证的 PCM。", "No verified PCM result."));
            }
            Self::MemoryPcm(frames) => {
                if english {
                    ui.label(format!("{frames} PCM frames captured in memory."));
                } else {
                    ui.label(format!("已在内存中捕获 {frames} 帧 PCM。"));
                }
            }
            _ => {}
        }
        ui.weak(tr(
            "仅本地 QA：不登录实际账号，也不向扬声器输出。",
            "Local QA only. No real account sign-in or speaker output.",
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Context, RawInput, Rect, Shape, pos2, vec2};

    fn collect(shape: &Shape, text: &mut String, max_line_width: &mut f32) {
        match shape {
            Shape::Text(shape) => {
                *max_line_width = max_line_width.max(shape.visual_bounding_rect().width());
                text.push_str(shape.galley.text());
                text.push('\n');
            }
            Shape::Vec(children) => {
                for child in children {
                    collect(child, text, max_line_width);
                }
            }
            _ => {}
        }
    }

    fn mounted_context() -> Context {
        let context = Context::default();
        #[cfg(windows)]
        crate::fonts::install(&context, true).expect("load the bundled QA window fonts");
        context
    }

    fn rendered(context: &Context, stage: Stage, english: bool) -> String {
        // Match the QA panel's 286-pt width, including ordinary egui
        // padding. Long English status and qualification must not clip.
        const WIDTH: f32 = 286.;
        let mut output = context.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(WIDTH, 320.))),
                ..Default::default()
            },
            |ui| stage.show(ui, english),
        );
        let mut text = String::new();
        let mut max_line_width = 0.;
        for shape in &output.shapes {
            collect(&shape.shape, &mut text, &mut max_line_width);
        }
        assert!(
            max_line_width <= WIDTH,
            "status exceeds QA panel width: {max_line_width}"
        );
        assert!(output.platform_output.commands.is_empty());
        output.textures_delta.clear();
        text
    }

    #[test]
    fn pending_and_received_are_not_pcm_evidence() {
        let context = mounted_context();
        assert_ne!(Stage::AwaitSignIn.label(true), Stage::Receiving.label(true));
        for stage in [
            Stage::AwaitSignIn,
            Stage::Receiving,
            Stage::Received,
            Stage::AnnouncementPending,
            Stage::AnnouncementFailed,
            Stage::FeedFailed,
            Stage::Closed,
        ] {
            let text = rendered(&context, stage, true);
            assert!(text.contains(stage.label(true)));
            assert!(text.contains("No real account sign-in or speaker output."));
            assert!(!text.contains("PCM frames captured"));
            assert!(!text.contains("PCM verified"));
            assert!(!text.contains("queued"));
        }
        assert_eq!(Stage::from_verified_frames(0), Stage::AnnouncementFailed);
        // The separate fixture remains display-only, including its masthead.
        assert_eq!(
            Stage::Received.label(true),
            "QA · Synthetic engine feed · No audio"
        );
        assert_eq!(Stage::Received.label(false), "QA · 引擎合成弹幕 · 无音频");
    }

    #[test]
    fn only_verified_nonempty_receipts_display_pcm_count_in_either_language() {
        let context = mounted_context();
        let stage = Stage::from_verified_frames(1234);
        let en = rendered(&context, stage, true);
        assert!(en.contains("In-memory PCM verified"));
        assert!(en.contains("1234 PCM frames captured in memory"));
        let zh = rendered(&context, stage, false);
        assert!(zh.contains("已验证内存 PCM"));
        assert!(zh.contains("1234 帧 PCM"));
        assert!(zh.contains("不向扬声器输出"));
    }
}
