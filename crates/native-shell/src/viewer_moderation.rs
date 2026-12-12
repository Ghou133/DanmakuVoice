//! The card owns its inspection. A mute receipt can outlive the card.
use danmakuvoice::app::{ViewerAction as Action, ViewerTarget};
use eframe::egui;
use serde_json::Value;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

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

impl Pending {
    fn start(target: &ViewerTarget, action: Action, room: Option<u64>) -> (Self, Request) {
        let (tx, reply) = mpsc::channel();
        (
            Self { action, reply },
            Request {
                target: target.clone(),
                action,
                room,
                reply: tx,
            },
        )
    }

    fn result(&self, english: bool) -> Option<Result<Value, String>> {
        match self.reply.try_recv() {
            Ok(result) => Some(result),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Err(if english {
                "Request ended. Check permissions again."
            } else {
                "管理请求已结束，请重新检查权限"
            }
            .into())),
        }
    }
}

#[derive(Default)]
pub struct Controls {
    target: Option<ViewerTarget>,
    pending: Option<Pending>,
    view: Option<Value>,
    block_armed: bool,
    error: Option<String>,
}

fn acknowledgement(action: Action, view: &Value, name: &str, english: bool) -> Option<String> {
    let tr = |zh, en| if english { en } else { zh };
    match action {
        Action::MuteHour | Action::MuteDay if view["muted"] == true => {
            let duration = if action == Action::MuteHour {
                tr("1 小时", "1 hour")
            } else {
                tr("1 天", "1 day")
            };
            Some(format!(
                "{} {name} · {duration}",
                tr("已禁言", "User muted")
            ))
        }
        Action::Unmute if view["muted"] == false => Some(tr("已解除禁言", "User unmuted").into()),
        Action::Blacklist if view["blacklisted"] == true => {
            Some(tr("已加入直播间黑名单", "User blocked in the room").into())
        }
        Action::Unblacklist if view["blacklisted"] == false => {
            Some(tr("已解除直播间拉黑", "User unblocked in the room").into())
        }
        Action::Appoint if view["is_admin"] == true => Some(if english {
            format!("Appointed {name} as a moderator")
        } else {
            format!("已任命 {name} 为房管")
        }),
        Action::Dismiss if view["is_admin"] == false => {
            Some(tr("已撤销房管", "Moderator removed").into())
        }
        _ => None,
    }
}

impl Controls {
    pub fn folded(
        &mut self,
        ctx: &egui::Context,
        target: &ViewerTarget,
        name: &str,
        english: bool,
        toast: &mut Option<Toast>,
    ) {
        self.block_armed = false;
        if self.pending.is_some() {
            self.receive(ctx, target, name, english, toast);
        }
        if self.pending.is_none() {
            self.view = None;
            self.error = None;
        }
    }

    fn receive(
        &mut self,
        ctx: &egui::Context,
        target: &ViewerTarget,
        name: &str,
        english: bool,
        toast: &mut Option<Toast>,
    ) {
        if self.target.as_ref() != Some(target) {
            *self = Self {
                target: Some(target.clone()),
                ..Default::default()
            };
        }
        if let Some(pending) = &self.pending
            && let Some(result) = pending.result(english)
        {
            let action = pending.action;
            self.pending = None;
            match result {
                Ok(view) => {
                    if let Some(message) = acknowledgement(action, &view, name, english) {
                        let mut receipt = Toast::new(ctx, target, message, false);
                        if matches!(action, Action::MuteHour | Action::MuteDay)
                            && view["can_moderate"] == true
                        {
                            receipt.undo_room = view["room_id"].as_u64();
                        }
                        *toast = Some(receipt);
                    }
                    self.view = Some(view);
                }
                Err(message) => {
                    if action != Action::Inspect {
                        *toast = Some(Toast::new(ctx, target, message.clone(), true));
                    }
                    self.view = None;
                    self.error = Some(message);
                }
            }
        }
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        target: ViewerTarget,
        name: &str,
        english: bool,
        ready: bool,
        toast: &mut Option<Toast>,
    ) -> Option<Request> {
        self.receive(ui.ctx(), &target, name, english, toast);
        let tr = |zh, en| if english { en } else { zh };
        let ready =
            ready && ui.is_enabled() && !toast.as_ref().is_some_and(|t| t.pending.is_some());
        let public = target.uid != 0 && target.account != 0 && target.uid != target.account;
        let v = self.view.as_ref().unwrap_or(&Value::Null);
        let auto = public
            && ready
            && self.pending.is_none()
            && self.view.is_none()
            && self.error.is_none();
        let enabled = public && ready && self.pending.is_none() && v["room_id"].as_u64().is_some();
        let mut next = auto.then_some(Action::Inspect);
        let mut retry = false;
        if let Some(error) = &self.error {
            ui.colored_label(
                crate::settings_ui::Ink::new(ui).rose,
                tr("管理请求失败", "Moderation request failed"),
            );
            ui.label(error);
            retry = true;
        } else if !public {
            ui.weak(if target.uid == 0 {
                tr(
                    "该用户没有公开 UID，无法管理。",
                    "This user has no public UID and cannot be moderated.",
                )
            } else if target.account == 0 {
                tr(
                    "扫码登录后可管理直播间用户",
                    "Sign in by QR code to moderate room users",
                )
            } else {
                tr("不能禁言或拉黑自己", "You cannot mute or block yourself")
            });
        } else if auto || self.pending.is_some() {
            ui.weak(tr("正在读取管理权限…", "Reading moderation permissions…"));
        } else if self.view.is_none() {
            ui.weak(tr("等待检查管理权限…", "Waiting to check permissions…"));
        } else {
            let checks = [
                ("can_moderate", "muted"),
                ("can_blacklist", "blacklisted"),
                ("can_manage_admins", "is_admin"),
            ];
            if v["room_id"].as_u64().is_none()
                || checks.iter().any(|&(grant, _)| !v[grant].is_boolean())
            {
                ui.weak(tr(
                    "未能核实管理权限。",
                    "Could not verify moderation access.",
                ));
                retry = true;
            } else if !checks.iter().any(|&(grant, _)| v[grant] == true) {
                // The service also reports all false when the permission list is
                // unavailable. Describe the usable controls, not the account's role.
                ui.weak(tr(
                    "当前账号在本房间没有可用的管理权限。",
                    "No moderation actions are available for this account in this room.",
                ));
            } else if checks
                .iter()
                .any(|&(grant, status)| v[grant] == true && !v[status].is_boolean())
            {
                ui.weak(tr(
                    "未能读取该观众的部分管理状态，相关操作暂不可用。",
                    "Could not read all moderation details. Some actions are unavailable.",
                ));
                retry = true;
            }
        }
        if retry
            && ui
                .add_enabled(
                    public && ready,
                    egui::Button::new(tr("重新检查权限", "Retry permission check")),
                )
                .clicked()
        {
            next = Some(Action::Inspect);
        }
        let permitted = enabled && v["can_moderate"] == true;
        let muted = v["muted"] == true;
        ui.horizontal(|ui| {
            ui.strong(tr("禁言", "Mute"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // Reserve the scrollbar edge even for the longer English durations.
                ui.add_space(6.);
                ui.spacing_mut().button_padding.x = 8.;
                ui.spacing_mut().item_spacing.x = 6.;
                if muted {
                    if ui
                        .add_enabled(permitted, egui::Button::new(tr("解除禁言", "Unmute")))
                        .clicked()
                    {
                        next = Some(Action::Unmute);
                    }
                } else {
                    for (action, label) in [
                        (Action::MuteDay, tr("1 天", "1 day")),
                        (Action::MuteHour, tr("1 小时", "1 hour")),
                    ] {
                        if ui
                            .add_enabled(
                                permitted && v["muted"] == false,
                                egui::Button::new(label).corner_radius(12.),
                            )
                            .clicked()
                        {
                            next = Some(action);
                        }
                    }
                    ui.add_enabled(
                        false,
                        egui::Button::new(tr("10 分钟", "10 minutes")).corner_radius(12.),
                    )
                    .on_disabled_hover_text(tr(
                        "B站目前只能按小时禁言",
                        "Bilibili only supports whole-hour mutes",
                    ));
                }
            });
        });
        if muted {
            ui.small(tr("已禁言", "User muted"));
        }
        ui.separator();
        let blocked = v["blacklisted"] == true;
        ui.horizontal(|ui| {
            ui.strong(tr("直播间拉黑", "Block in room"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(6.);
                let label = if blocked {
                    tr("解除拉黑", "Unblock")
                } else if self.block_armed {
                    tr("确认拉黑", "Confirm block")
                } else {
                    tr("拉黑", "Block")
                };
                if ui
                    .add_enabled(
                        enabled && v["can_blacklist"] == true && v["blacklisted"].is_boolean(),
                        egui::Button::new(label).corner_radius(12.),
                    )
                    .clicked()
                {
                    if blocked {
                        next = Some(Action::Unblacklist);
                    } else if self.block_armed {
                        next = Some(Action::Blacklist);
                    } else {
                        self.block_armed = true;
                    }
                }
            });
        });
        ui.small(if blocked {
            tr("已在直播间黑名单", "Blocked from this live room")
        } else if self.block_armed {
            tr("再点一次确认", "Select again to confirm")
        } else {
            tr(
                "拉黑后将无法再进入直播间",
                "Blocking prevents re-entry to this room.",
            )
        });
        ui.separator();
        let admin = v["is_admin"] == true;
        if crate::settings::startup_switch(
            ui,
            tr("房管", "Moderator"),
            admin,
            enabled && v["can_manage_admins"] == true && v["is_admin"].is_boolean(),
        ) {
            next = Some(if admin {
                Action::Dismiss
            } else {
                Action::Appoint
            });
        }
        ui.small(if admin {
            tr("可以帮你禁言", "Can help mute viewers")
        } else {
            tr("让 TA 帮你管理弹幕", "Let them help moderate chat")
        });
        let action = next?;
        self.block_armed = false;
        self.error = None;
        let (pending, req) = Pending::start(&target, action, v["room_id"].as_u64());
        self.pending = Some(pending);
        Some(req)
    }
}

mod toast;
pub(crate) use toast::{Toast, show_toast};

#[cfg(all(test, feature = "qa-fixtures"))]
mod tests;
