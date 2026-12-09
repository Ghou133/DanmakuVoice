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

struct Pending {
    action: Action,
    reply: Receiver<Result<Value, String>>,
}

#[derive(Default)]
pub struct Controls {
    target: Option<ViewerTarget>,
    pending: Option<Pending>,
    receipt: Option<(Action, f64)>,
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
        let now = ui.input(|i| i.time);
        if let Some(pending) = &self.pending {
            let action = pending.action;
            let result = match pending.reply.try_recv() {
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
                    Ok(view) => {
                        let acknowledged = match action {
                            Action::MuteHour | Action::MuteDay => view["muted"] == true,
                            Action::Unmute => view["muted"] == false,
                            _ => false,
                        };
                        if acknowledged {
                            self.receipt = Some((action, now + 3.6));
                            ui.ctx()
                                .request_repaint_after(std::time::Duration::from_millis(3600));
                        }
                        self.view = Some(view);
                    }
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
        ui.strong(tr("直播间管理", "Room moderation"));
        if self.pending.is_none()
            && self.error.is_none()
            && v["message"].as_str().is_none()
            && !["can_moderate", "can_blacklist", "can_manage_admins"]
                .iter()
                .any(|field| v[field] == true)
        {
            ui.weak(tr(
                "仅主播或获授权的房管可操作",
                "Only the broadcaster or an authorized moderator can act",
            ));
        }
        if let Some(message) = v["message"].as_str() {
            ui.weak(message);
        }
        let mut next = None;
        if let Some((action, until)) = self.receipt {
            if now < until {
                ui.horizontal(|ui| {
                    ui.label(match action {
                        Action::MuteHour => tr("已禁言 1 小时", "Muted for 1 hour"),
                        Action::MuteDay => tr("已禁言 1 天", "Muted for 1 day"),
                        _ => tr("已解除禁言", "Mute removed"),
                    });
                    if action != Action::Unmute
                        && v["muted"] == true
                        && v["can_moderate"] == true
                        && ui
                            .add_enabled(ready, egui::Button::new(tr("撤销", "Undo")))
                            .clicked()
                    {
                        next = Some(Action::Unmute);
                    }
                });
            } else {
                self.receipt = None;
            }
        }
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
            for (action, label, applicable, permitted) in [
                (
                    Action::MuteHour,
                    tr("禁言 1 小时", "Mute 1 hour"),
                    v["muted"] == false,
                    v["can_moderate"] == true,
                ),
                (
                    Action::MuteDay,
                    tr("禁言 1 天", "Mute 1 day"),
                    v["muted"] == false,
                    v["can_moderate"] == true,
                ),
                (
                    Action::Unmute,
                    tr("解除禁言", "Unmute"),
                    v["muted"] == true,
                    v["can_moderate"] == true,
                ),
                (
                    Action::Blacklist,
                    tr("拉黑", "Blacklist"),
                    v["blacklisted"] == false,
                    v["can_blacklist"] == true,
                ),
                (
                    Action::Unblacklist,
                    tr("解除拉黑", "Remove blacklist"),
                    v["blacklisted"] == true,
                    v["can_blacklist"] == true,
                ),
                (
                    Action::Appoint,
                    tr("设为房管", "Appoint moderator"),
                    v["is_admin"] == false,
                    v["can_manage_admins"] == true,
                ),
                (
                    Action::Dismiss,
                    tr("撤销房管", "Dismiss moderator"),
                    v["is_admin"] == true,
                    v["can_manage_admins"] == true,
                ),
            ] {
                if !applicable {
                    continue;
                }
                let armed = self.armed == Some(action);
                let caption = if armed {
                    format!("{} · {label}", tr("确认", "Confirm"))
                } else {
                    label.to_owned()
                };
                if ui
                    .add_enabled(ready && permitted, egui::Button::new(caption))
                    .clicked()
                {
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
        self.receipt = None;
        self.pending = Some(Pending { action, reply: rx });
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
