//! Placement is an explicit action with a short receipt, independent of
//! the local window's lifetime and the browser source's health.
use super::{NativeOverlaySource, OverlayAction};
use eframe::egui;

#[derive(Default)]
pub(super) enum Placement {
    #[default]
    Idle,
    Adding,
    Confirmed(String, std::time::Instant),
    Failed(String),
}

impl Placement {
    pub(super) fn begin(
        &mut self,
        ui: &egui::Ui,
        output: Option<&NativeOverlaySource>,
    ) -> Option<OverlayAction> {
        if matches!(self, Self::Adding) || ui.ctx().embed_viewports() {
            return None;
        }
        let action = output.and_then(NativeOverlaySource::add_window_to_obs);
        *self = if action.is_some() {
            Self::Adding
        } else {
            Self::Failed("[DV-OB21]".into())
        };
        ui.ctx()
            .data_mut(|data| data.remove::<bool>(egui::Id::new("native-output-error")));
        ui.ctx().request_repaint();
        action
    }

    pub(super) fn finish(&mut self, result: Result<String, String>) {
        *self = match result {
            Ok(scene) => Self::Confirmed(scene, std::time::Instant::now()),
            Err(error) => Self::Failed(error),
        }
    }

    pub(super) fn message(
        &mut self,
        ui: &egui::Ui,
        english: bool,
        open: bool,
        connected: bool,
    ) -> Option<Note> {
        let tr = |zh, en| if english { en } else { zh };
        match self {
            Self::Idle => None,
            Self::Adding => Some(Note {
                brief: tr("正在添加到当前场景…", "Adding to the current scene…").into(),
                error: None,
            }),
            Self::Confirmed(scene, at) => {
                let duration = std::time::Duration::from_secs(6);
                let elapsed = at.elapsed();
                if !open || !connected || elapsed >= duration {
                    *self = Self::Idle;
                    return None;
                }
                crate::pacing::deadline(ui.ctx(), duration - elapsed);
                let brief = if english {
                    format!("Added to “{scene}”")
                } else {
                    format!("已在场景「{scene}」中")
                };
                Some(Note { brief, error: None })
            }
            Self::Failed(error) => {
                let (zh, en) = [
                    (
                        "DV-OB01",
                        "未连接，请检查 OBS 设置",
                        "Check your OBS connection",
                    ),
                    (
                        "DV-OB02",
                        "请在 OBS 设置中保存密码",
                        "Save the password in OBS settings",
                    ),
                    (
                        "DV-OB03",
                        "请在 OBS 设置中更新密码",
                        "Update the password in OBS settings",
                    ),
                    (
                        "DV-OB06",
                        "等待超时，请核对场景后重试",
                        "Timed out. Check the scene before retrying.",
                    ),
                    (
                        "DV-OB13",
                        "窗口采集仅支持本机 OBS",
                        "Window Capture requires OBS on this PC",
                    ),
                    (
                        "DV-OB14",
                        "设置已更改，请重新添加",
                        "Settings changed. Try again.",
                    ),
                    (
                        "DV-OB16",
                        "来源冲突，请检查已有的窗口采集",
                        "Check existing Window Capture sources",
                    ),
                    (
                        "DV-OB17",
                        "请先隐藏场景中的旧网页叠加层",
                        "Hide the web overlay in this scene first",
                    ),
                    (
                        "DV-OB18",
                        "OBS 不支持 Windows 图形捕获",
                        "Windows Graphics Capture is unavailable",
                    ),
                    (
                        "DV-OB19",
                        "场景已切换，请核对后再添加",
                        "Scene changed. Check before retrying.",
                    ),
                    (
                        "DV-OB20",
                        "OBS 未确认，请先检查当前场景",
                        "Not confirmed. Check the scene first.",
                    ),
                    (
                        "DV-OB21",
                        "请重新打开透明窗后重试",
                        "Reopen the overlay and try again",
                    ),
                ]
                .into_iter()
                .find_map(|(code, zh, en)| error.contains(code).then_some((zh, en)))
                .unwrap_or((
                    "添加未确认，请检查 OBS 设置和场景",
                    "Check OBS settings and the active scene",
                ));
                Some(Note {
                    brief: tr(zh, en).into(),
                    error: Some(error.clone()),
                })
            }
        }
    }
}

pub(super) struct Note {
    pub(super) brief: String,
    pub(super) error: Option<String>,
}
