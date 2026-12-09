use super::{Bridge, Command};
use danmakuvoice::NativeLogout;
use eframe::egui::{self, Button, RichText, Ui};

pub(crate) struct RoomNumberEdit {
    revision: u64,
    value: String,
    focus: bool,
    original: Option<u64>,
    uid: Option<u64>,
    session: Option<danmakuvoice::NativeRoomSession>,
    submitted: bool,
}

fn room_identity(ui: &mut Ui, uid: Option<u64>, name: Option<&str>, expired: bool, english: bool) {
    let tr = |zh, en| if english { en } else { zh };
    ui.add_space(24.);
    ui.horizontal(|ui| {
        let (avatar, _) = ui.allocate_exact_size(egui::Vec2::splat(64.), egui::Sense::hover());
        ui.painter()
            .circle_filled(avatar.center(), 32., ui.visuals().faint_bg_color);
        let center = avatar.center();
        let stroke = ui.visuals().weak_text_color();
        if let Some(initial) = uid.and(name).and_then(|n| n.chars().next()) {
            ui.painter().text(
                center,
                egui::Align2::CENTER_CENTER,
                initial,
                egui::FontId::proportional(22.),
                stroke,
            );
        } else {
            ui.painter()
                .circle_stroke(center - egui::vec2(0., 5.), 5., (1.5, stroke));
            ui.painter().add(egui::Shape::line(
                [(-8., 8.), (-6., 2.), (6., 2.), (8., 8.)]
                    .map(|(x, y)| center + egui::vec2(x, y))
                    .to_vec(),
                (1.5, stroke),
            ));
        }
        ui.add_space(6.);
        ui.vertical(|ui| {
            let fallback = uid.map_or_else(
                || tr("未登录", "Signed out").to_owned(),
                |uid| format!("UID {uid}"),
            );
            ui.label(RichText::new(name.unwrap_or(&fallback)).strong().size(19.));
            ui.weak(if expired {
                tr(
                    "哔哩哔哩账号 · 登录已失效",
                    "Bilibili account · Sign-in expired",
                )
            } else if uid.is_some() {
                tr("哔哩哔哩账号 · 已登录", "Bilibili account · Signed in")
            } else {
                tr("哔哩哔哩账号 · 未登录", "Bilibili account · Signed out")
            });
            if uid.is_none() {
                ui.weak(tr(
                    "用哔哩哔哩 App 扫码，自动找到自己的直播间。",
                    "Scan with the Bilibili app to find your live room.",
                ));
            }
        });
    });
}

impl Bridge {
    pub(crate) fn dismiss_room_qr(&mut self) {
        if let Some(host) = &self.login {
            host.dismiss();
        }
        self.room_qr = None;
    }

    pub(crate) fn show_room_account(&mut self, ui: &mut Ui, english: bool) -> bool {
        use crate::native_login_trial_view::{LoginTrialAction, NativeLoginTrialView};
        let tr = |zh, en| if english { en } else { zh };
        if let (Some(qr), Some(host)) = (&mut self.room_qr, &self.login) {
            let snapshot = host.snapshot();
            if let crate::native_login_trial_host::Phase::Active(
                danmakuvoice::NativeBiliQrStatus::OwnRoomReady { uid, room },
            ) = snapshot.phase
                && self.view.as_ref().and_then(|v| v.onboarding.target()) == Some((uid, room))
            {
                self.dismiss_room_qr();
                ui.ctx().request_repaint();
                return true;
            }
            let action = ui
                .vertical_centered(|ui| qr.show(ui, &snapshot, english))
                .inner;
            match action {
                Some(LoginTrialAction::Cancel(_)) => self.dismiss_room_qr(),
                Some(LoginTrialAction::Begin) => {
                    host.dismiss();
                    host.begin();
                }
                None => {}
            }
            return true;
        }
        let Some(view) = &self.view else {
            return false;
        };
        let uid = view.onboarding.account_uid();
        let editing = self.room_edit.as_ref().is_some_and(|e| !e.submitted);
        ui.scope(|ui| {
            if editing {
                ui.multiply_opacity(0.2);
            }
            room_identity(
                ui,
                uid,
                view.onboarding.account_name.as_deref(),
                self.room
                    .as_ref()
                    .is_some_and(|room| room.status == "session_expired"),
                english,
            );
        });
        if let Some(host) = &self.login
            && self.room.is_none()
            && self.room_cancel.is_none()
        {
            let label = if uid.is_some() {
                tr("换一个账号", "Change account")
            } else {
                tr("扫码登录", "Scan to sign in")
            };
            ui.add_space(6.);
            if ui
                .horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let button = if uid.is_some() {
                            Button::new(label)
                                .frame(false)
                                .min_size(egui::vec2(90., 32.))
                        } else {
                            let ink = ui.visuals().text_color();
                            let paper = ui.visuals().panel_fill;
                            Button::new(RichText::new(label).color(paper))
                                .fill(ink)
                                .corner_radius(17)
                                .min_size(egui::vec2(100., 32.))
                        };
                        ui.add_enabled(!self.pending && !editing, button)
                    })
                    .inner
                })
                .inner
                .clicked()
            {
                host.begin();
                self.room_qr = Some(NativeLoginTrialView::room_settings());
                return true;
            }
        }
        ui.add_space(34.);
        ui.separator();
        ui.add_space(25.);
        ui.weak(tr("直播间号", "Room number"));
        let number = view.onboarding.room_number();
        let number_font =
            egui::FontId::new(42., egui::FontFamily::Name(crate::fonts::ITALIC.into()));
        let can_edit = self.login.is_some()
            && self.room.as_ref().is_none_or(|r| r.running)
            && self.room_cancel.is_none()
            && !self.pending;
        if let Some(edit) = &mut self.room_edit
            && !edit.submitted
        {
            if view.revision != edit.revision
                || edit.session != self.room.as_ref().map(|r| r.session)
            {
                self.room_edit = None;
                return true;
            }
            let input = ui.add(
                egui::TextEdit::singleline(&mut edit.value)
                    .char_limit(16)
                    .desired_width(ui.available_width())
                    .frame(egui::Frame::NONE)
                    .font(number_font),
            );
            ui.painter().hline(
                input.rect.x_range(),
                input.rect.bottom(),
                (1., ui.visuals().weak_text_color()),
            );
            if let Some(error) = &self.error {
                let message = match error.as_str() {
                    "保存直播间号失败" => {
                        tr("保存直播间号失败", "Couldn’t save the room number")
                    }
                    "无法核验直播间号" => {
                        tr("无法核验直播间号", "Couldn’t verify the room number")
                    }
                    other => other,
                };
                ui.colored_label(ui.visuals().error_fg_color, message);
            }
            if edit.focus {
                input.request_focus();
                edit.focus = false;
            }
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.room_edit = None;
            } else if input.lost_focus() {
                self.commit_room_edit();
            }
            return true;
        }
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(number.map_or_else(|| "—".into(), |n| n.to_string()))
                    .font(number_font),
            );
            if can_edit
                && ui
                    .with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.button(tr("换一个", "Change"))
                    })
                    .inner
                    .clicked()
            {
                self.room_edit = Some(RoomNumberEdit {
                    revision: view.revision,
                    value: number.map_or_else(String::new, |n| n.to_string()),
                    focus: true,
                    session: self.room.as_ref().map(|r| r.session),
                    uid,
                    submitted: false,
                    original: number,
                });
            }
        });
        if number.is_some()
            && uid.is_some()
            && view.onboarding.target().is_none()
            && view.onboarding.reconnect_entry(view.revision).is_none()
        {
            ui.weak(tr(
                "请扫码核验本账号的直播间。",
                "Scan to verify this account’s live room.",
            ));
        }
        if let Some(cancel) = &self.room_cancel {
            ui.label(tr("正在连接直播间", "Connecting"));
            if ui.button(tr("取消连接", "Cancel connection")).clicked() {
                cancel.cancel();
            }
            return true;
        } else if let Some(room) = &self.room {
            ui.label(crate::room_status(room, english));
            if ui
                .add_enabled(!self.pending, Button::new(tr("停止接收", "Stop receiving")))
                .clicked()
            {
                self.stop_room();
                return true;
            }
        } else if let Some(entry) = view.onboarding.reconnect_entry(view.revision)
            && self.login.is_some()
            && ui
                .add_enabled(
                    !self.pending,
                    Button::new(format!(
                        "{} {}",
                        tr("连接直播间", "Connect to room"),
                        entry.room
                    )),
                )
                .clicked()
        {
            self.enter_room(entry);
            return true;
        }
        ui.add_space(12.);
        self.show_logout(ui, english)
    }

    pub(crate) fn commit_room_edit(&mut self) {
        let Some(mut edit) = self.room_edit.take() else {
            return;
        };
        if edit.submitted || self.pending {
            self.room_edit = Some(edit);
            return;
        }
        let text = edit.value.trim();
        let Some(number) = text.parse::<u64>().ok().filter(|number| {
            text.bytes().all(|b| b.is_ascii_digit())
                && (1..=9_007_199_254_740_991).contains(number)
                && Some(*number) != edit.original
        }) else {
            return;
        };
        if let Some(session) = edit.session {
            let cancel = super::CancellationToken::new();
            self.queue_change(Command::EnterRoom(
                danmakuvoice::NativeRoomRequest::Edit {
                    revision: edit.revision,
                    session,
                    number,
                },
                cancel.clone(),
            ));
            if self.pending {
                edit.submitted = true;
                self.room_edit = Some(edit);
                self.room_cancel = Some(cancel);
            }
        } else {
            self.queue_change(Command::RoomNumber {
                revision: edit.revision,
                number,
            });
            if self.pending {
                edit.submitted = true;
                self.room_edit = Some(edit);
            }
        }
    }

    pub(crate) fn editing_receipt_pending(&self) -> bool {
        self.room_edit.as_ref().is_some_and(|edit| edit.submitted)
    }

    pub(super) fn settle_room_edit(
        &mut self,
        view: &super::View,
        error: Option<&str>,
        canceled: bool,
    ) {
        if let Some(edit) = &mut self.room_edit
            && error.is_some()
            && !canceled
            && (edit.session.is_none() || self.room.is_some())
            && edit.original == view.onboarding.room_number()
            && edit.uid == view.onboarding.account_uid()
            && edit.revision == view.revision
        {
            edit.submitted = false;
            edit.focus = true;
            edit.session = self.room.as_ref().map(|r| r.session);
        } else {
            self.room_edit = None;
        }
    }

    pub(crate) fn show_logout(&mut self, ui: &mut Ui, english: bool) -> bool {
        let tr = |zh, en| if english { en } else { zh };
        let target = self.login.as_ref().and(self.view.as_ref()).and_then(|v| {
            Some(NativeLogout {
                uid: v.onboarding.account_uid()?,
                revision: v.revision,
                session: self.room.as_ref().map(|r| r.session),
            })
        });
        if let Some(reviewed) = self.logout_review {
            if Some(reviewed) != target {
                self.logout_review = None;
                self.error = Some(
                    tr(
                        "账号或设置已变化，请重新确认",
                        "The account or settings changed. Please confirm again.",
                    )
                    .into(),
                );
                return false;
            }
            ui.heading(tr("退出哔哩哔哩账号？", "Sign out of Bilibili?"));
            ui.label(format!("UID {}", reviewed.uid));
            ui.label(tr(
                "将清除本机保存的账号凭据。",
                "This removes the account credentials saved on this computer.",
            ));
            if ui
                .add_enabled(
                    !self.pending,
                    Button::new(tr("确认退出账号", "Confirm sign-out")),
                )
                .clicked()
            {
                self.logout_review = None;
                self.queue_change(Command::Logout(reviewed));
            } else if ui.button(tr("取消", "Cancel")).clicked() {
                self.logout_review = None;
            }
            return true;
        }
        if let Some(target) = target
            && ui
                .add_enabled(
                    !self.pending,
                    Button::new(tr("退出这个账号", "Sign out of this account")),
                )
                .clicked()
        {
            self.logout_review = Some(target);
            return true;
        }
        false
    }
}
