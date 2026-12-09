//! Moderation receipts and confirmations belong to the exact opened viewer card.
use danmakuvoice::app::{ViewerAction as Action, ViewerTarget};
use eframe::egui;
use serde_json::Value;
use std::sync::mpsc::{self, Receiver, Sender};

pub struct Request {
    pub target: ViewerTarget,
    pub action: Action,
    pub room: Option<u64>,
    pub reply: Sender<Result<Value, String>>,
}

#[derive(Default)]
pub struct Controls {
    target: Option<ViewerTarget>,
    pending: Option<Receiver<Result<Value, String>>>,
    view: Option<Value>,
    armed: Option<Action>,
    error: Option<String>,
}

impl Controls {
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        target: ViewerTarget,
        english: bool,
        ready: bool,
    ) -> Option<Request> {
        if self.target.as_ref() != Some(&target) {
            *self = Self {
                target: Some(target.clone()),
                ..Default::default()
            };
        }
        let tr = |zh, en| if english { en } else { zh };
        if let Some(rx) = &self.pending {
            let result = match rx.try_recv() {
                Ok(result) => Some(result),
                Err(mpsc::TryRecvError::Disconnected) => Some(Err(tr(
                    "管理请求已结束，请重新检查权限",
                    "Request ended. Check permissions again.",
                )
                .to_owned())),
                Err(mpsc::TryRecvError::Empty) => None,
            };
            if let Some(result) = result {
                self.pending = None;
                match result {
                    Ok(view) => self.view = Some(view),
                    Err(message) => {
                        self.view = None;
                        self.error = Some(message);
                    }
                }
            }
        }
        if target.account == target.uid || target.uid == 0 {
            ui.weak(tr(
                "仅能管理具有公开 UID 的其他观众",
                "Only other viewers with a public UID can be managed",
            ));
            return None;
        }
        if let Some(error) = &self.error {
            ui.label(error);
        }
        if self.pending.is_some() {
            ui.weak(tr("正在核对直播间管理状态…", "Checking moderation status…"));
        }
        let ready = ready && self.pending.is_none();
        let v = self.view.as_ref().unwrap_or(&Value::Null);
        if let Some(message) = v["message"].as_str() {
            ui.weak(message);
        }
        let mut next = None;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    ready,
                    egui::Button::new(tr("检查管理权限", "Check permissions")),
                )
                .clicked()
            {
                next = Some(Action::Inspect);
            }
            ui.add_enabled(false, egui::Button::new(tr("10 分钟", "10 minutes")))
                .on_disabled_hover_text(tr(
                    "平台仅支持按小时禁言",
                    "The platform only supports whole hours",
                ));
            for (action, label, permitted) in [
                (
                    Action::MuteHour,
                    tr("禁言 1 小时", "Mute 1 hour"),
                    v["can_moderate"] == true && v["muted"] == false,
                ),
                (
                    Action::MuteDay,
                    tr("禁言 1 天", "Mute 1 day"),
                    v["can_moderate"] == true && v["muted"] == false,
                ),
                (
                    Action::Unmute,
                    tr("解除禁言", "Unmute"),
                    v["can_moderate"] == true && v["muted"] == true,
                ),
                (
                    Action::Blacklist,
                    tr("拉黑", "Blacklist"),
                    v["can_blacklist"] == true && v["blacklisted"] == false,
                ),
                (
                    Action::Unblacklist,
                    tr("解除拉黑", "Remove blacklist"),
                    v["can_blacklist"] == true && v["blacklisted"] == true,
                ),
                (
                    Action::Appoint,
                    tr("设为房管", "Appoint moderator"),
                    v["can_manage_admins"] == true && v["is_admin"] == false,
                ),
                (
                    Action::Dismiss,
                    tr("撤销房管", "Dismiss moderator"),
                    v["can_manage_admins"] == true && v["is_admin"] == true,
                ),
            ] {
                if !permitted {
                    continue;
                }
                let armed = self.armed == Some(action);
                let caption = if armed {
                    format!("{} · {label}", tr("确认", "Confirm"))
                } else {
                    label.to_owned()
                };
                if ui.add_enabled(ready, egui::Button::new(caption)).clicked() {
                    if armed {
                        next = Some(action);
                    } else {
                        self.armed = Some(action);
                    }
                }
            }
            if self.armed.is_some() && ui.button(tr("取消", "Cancel")).clicked() {
                self.armed = None;
            }
        });
        let action = next?;
        self.armed = None;
        self.error = None;
        let (reply, rx) = mpsc::channel();
        self.pending = Some(rx);
        Some(Request {
            target,
            action,
            room: v["room_id"].as_u64(),
            reply,
        })
    }
}

#[cfg(all(test, feature = "qa-fixtures"))]
mod tests;
