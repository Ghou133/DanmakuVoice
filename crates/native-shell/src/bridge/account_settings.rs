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
    composing: bool,
}

impl RoomNumberEdit {
    fn number(&self) -> Option<u64> {
        let text = self.value.trim();
        text.parse::<u64>().ok().filter(|n| {
            text.bytes().all(|b| b.is_ascii_digit()) && (1..=9_007_199_254_740_991).contains(n)
        })
    }
}

fn room_identity(ui: &mut Ui, uid: Option<u64>, name: Option<&str>, expired: bool, english: bool) {
    use egui::{Align2, FontId, Shape, Stroke, vec2};
    let tr = |zh, en| if english { en } else { zh };
    let compact = ui.ctx().content_rect().height() <= 600.;
    let ink = crate::settings_ui::Ink::new(ui);
    let (r, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), if compact { 120. } else { 166. }),
        egui::Sense::hover(),
    );
    let p = ui.painter();
    let c = r.center() - vec2(0., 22.);
    let radius = if compact { 27. } else { 35. };
    let tone = if expired {
        ink.rose
    } else if uid.is_some() {
        ink.live
    } else {
        ink.accent
    };
    let spot = c - vec2(0., 1.);
    // Small radio arcs line up with the signed-in viewer's monogram.
    for side in [-1., 1.] {
        for i in 1..=3 {
            let a = radius + i as f32 * 7.;
            let arc = (0..=22)
                .map(|j| {
                    let t = (j as f32 / 22. - 0.5) * (1.4 - i as f32 * 0.15);
                    spot + vec2(t.cos() * side, t.sin()) * a
                })
                .collect();
            p.add(Shape::line(
                arc,
                Stroke::new(1.35, tone.gamma_multiply(0.8 - 0.19 * i as f32)),
            ));
        }
        for (x, y, r) in [
            (68., 0., 1.9),
            (76., 0., 1.25),
            (95., 7., 1.),
            (86., -16., 0.9),
            (108., 0., 0.8),
        ] {
            p.circle_filled(
                spot + vec2(side * x, y * side),
                r,
                if x == 68. {
                    ink.rose
                } else {
                    tone.gamma_multiply(0.6)
                },
            );
        }
    }
    p.circle_filled(spot, radius, tone.gamma_multiply(0.12));
    p.circle_stroke(
        spot,
        radius - 0.5,
        Stroke::new(1., tone.gamma_multiply(0.46)),
    );
    if let Some(initial) = uid.and(name).and_then(|s| s.chars().next()) {
        p.text(
            spot,
            Align2::CENTER_CENTER,
            initial,
            FontId::proportional(23.),
            tone,
        );
    } else {
        let at = |x, y| spot + vec2(x, y);
        p.circle_stroke(at(0., -5.5), 6., Stroke::new(1.7, tone));
        p.add(Shape::line(
            (0..=26)
                .map(|j| {
                    let t = std::f32::consts::PI * j as f32 / 26.;
                    at(11. * t.cos(), 11. - 7.5 * t.sin())
                })
                .collect(),
            Stroke::new(1.7, tone),
        ));
    }
    let title = if let Some(uid) = uid {
        name.filter(|n| !n.trim().is_empty())
            .map_or_else(|| format!("UID {uid}"), str::to_owned)
    } else {
        tr("未登录", "Signed out").to_owned()
    };
    let label_y = c.y + radius + 19.;
    let mut job = egui::text::LayoutJob::simple_singleline(
        title.clone(),
        crate::settings_ui::section_font(ui, 20.),
        ink.text,
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(r.width() - 6.);
    let galley = p.layout_job(job);
    let title_rect = Align2::CENTER_CENTER.anchor_size(egui::pos2(c.x, label_y), galley.size());
    if galley.elided {
        ui.interact(title_rect, ui.id().with("room-name"), egui::Sense::hover())
            .on_hover_text(&title);
    }
    p.galley(title_rect.min, galley, ink.text);
    let detail = if expired {
        tr(
            "哔哩哔哩账号 · 登录已失效",
            "Bilibili account · Sign-in expired",
        )
        .to_owned()
    } else if let Some(id) = uid {
        format!(
            "{} · UID {id}",
            tr("哔哩哔哩已登录", "Signed in to Bilibili")
        )
    } else {
        tr(
            "用哔哩哔哩 App 扫码，自动找到自己的直播间",
            "Scan with the Bilibili app to find your live room.",
        )
        .to_owned()
    };
    p.text(
        egui::pos2(c.x, label_y + 24.),
        Align2::CENTER_CENTER,
        detail,
        FontId::proportional(12.5),
        if expired { ink.rose } else { ink.secondary },
    );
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
                ui.multiply_opacity(0.66);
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
            let ink = crate::settings_ui::Ink::new(ui);
            let button = if uid.is_some() {
                Button::new(label)
                    .min_size(egui::vec2(112., 32.))
                    .corner_radius(17)
            } else {
                ink.primary(label).min_size(egui::vec2(144., 34.))
            };
            let action = ui
                .vertical_centered(|ui| ui.add_enabled(!self.pending && !editing, button))
                .inner;
            if action.clicked() {
                host.begin();
                self.room_qr = Some(NativeLoginTrialView::room_settings());
                return true;
            }
        }
        let compact = ui.ctx().content_rect().height() <= 600.;
        let ink = crate::settings_ui::Ink::new(ui);
        ui.add_space(if compact { 8. } else { 23. });
        ui.separator();
        ui.add_space(if compact { 4. } else { 14. });
        let number = view.onboarding.room_number();
        // Show the previous number only once the new text differs. It must
        // remain visible on refusal, without duplicating a selected value.
        let show_original = self
            .room_edit
            .as_ref()
            .is_some_and(|edit| !edit.submitted && edit.number() != edit.original);
        // A blank profile has a single invitation to choose a room. Show the
        // status line once there is an actual room, an edit or a pending join.
        if number.is_some() || editing || self.room.is_some() || self.room_cancel.is_some() {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(tr("直播间号", "Room number"))
                        .size(13.)
                        .color(ink.secondary),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (text, color) = if self.room_cancel.is_some() {
                        (tr("正在连接直播间", "Connecting").to_owned(), ink.accent)
                    } else if let Some(room) = &self.room {
                        let state = crate::room_status(room, english);
                        let text = match number {
                            Some(n) if show_original => format!("{n}  ·  {state}"),
                            _ => state.to_owned(),
                        };
                        (
                            text,
                            if room.status == "connected" {
                                ink.live
                            } else {
                                ink.rose
                            },
                        )
                    } else {
                        let state = tr("未连接", "Disconnected");
                        let text = match number {
                            Some(n) if show_original => {
                                format!("{} {n}  ·  {state}", tr("已存", "Saved"))
                            }
                            _ => state.to_owned(),
                        };
                        (text, ink.quiet)
                    };
                    ui.label(RichText::new(text).size(12.5).color(color));
                });
            });
        }
        let number_font = egui::FontId::new(
            if editing {
                28.
            } else if number.is_some_and(|n| n > 999_999_999) {
                23.
            } else {
                34.
            },
            egui::FontFamily::Name(crate::fonts::NUMERAL.into()),
        );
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
            let input = ui.add(crate::pacing::text(
                egui::TextEdit::singleline(&mut edit.value)
                    .id(ui.make_persistent_id("room-draft"))
                    .char_limit(16)
                    .return_key(None)
                    .hint_text(RichText::new(tr("填写房间号", "Enter a room number")).size(16.))
                    .desired_width(ui.available_width())
                    .frame(egui::Frame::NONE)
                    .font(number_font),
            ));
            ui.ctx()
                .accesskit_node_builder(input.id, |n| n.set_label(tr("直播间号", "Room number")));
            ui.painter().hline(
                input.rect.x_range(),
                input.rect.bottom(),
                (
                    1.2,
                    if input.has_focus() {
                        ink.accent
                    } else {
                        ink.line
                    },
                ),
            );
            let opening = std::mem::take(&mut edit.focus);
            if opening {
                input.request_focus();
            }
            let was_composing = edit.composing;
            let ime = crate::rule_toggles::ime_state(ui, &input, &mut edit.composing);
            let busy = ime || was_composing || edit.composing;
            let number = edit.number();
            if opening && !busy && number == edit.original {
                crate::settings_ui::select_number(&input, &edit.value);
            }
            let valid = number.is_some_and(|n| Some(n) != edit.original);
            // Keep the actions in place while the draft changes or a retry
            // fails. The existing room and connection stay above the editor.
            ui.add_space(9.);
            let (cancel, submit) = ui
                .horizontal(|ui| {
                    let label = if edit.session.is_some() {
                        tr("切换房间", "Switch room")
                    } else {
                        tr("保存房间号", "Save room")
                    };
                    let submit = ui
                        .add_enabled(valid && !busy && !self.pending, ink.primary(label))
                        .clicked();
                    let cancel = ui
                        .add(
                            Button::new(tr("取消", "Cancel"))
                                .min_size(egui::vec2(72., 34.))
                                .corner_radius(17.),
                        )
                        .clicked();
                    if valid && !busy {
                        let hint = if self.error.is_some() {
                            tr("返回时会重试", "Back retries")
                        } else if edit.session.is_some() {
                            tr("返回也会切换", "Back switches too")
                        } else {
                            tr("返回也会保存", "Back also saves")
                        };
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(RichText::new(hint).size(12.5).color(ink.secondary));
                        });
                    }
                    (cancel, submit)
                })
                .inner;
            if !busy && !edit.value.trim().is_empty() && number.is_none() {
                ui.colored_label(
                    ink.rose,
                    tr(
                        "请填写有效的数字房间号",
                        "Enter a valid numeric room number.",
                    ),
                );
            } else if let Some(error) = &self.error {
                let message = match error.as_str() {
                    "保存直播间号失败" => {
                        tr("保存直播间号失败", "Couldn’t save the room number")
                    }
                    "无法核验直播间号" => {
                        tr("无法核验直播间号", "Couldn’t verify the room number")
                    }
                    other => other,
                };
                ui.colored_label(ink.rose, message);
            }
            if cancel || (!busy && ui.input(|i| i.key_pressed(egui::Key::Escape))) {
                self.room_edit = None;
                self.error = None;
            } else if submit
                || (valid
                    && !busy
                    && input.has_focus()
                    && ui.input(|i| i.key_pressed(egui::Key::Enter)))
            {
                self.commit_room_edit();
            }
            return true;
        }
        ui.horizontal(|ui| {
            if let Some(n) = number {
                ui.label(RichText::new(n.to_string()).font(number_font));
            } else {
                ui.label(
                    RichText::new(tr("还没选择直播间", "No room selected"))
                        .size(14.)
                        .color(ink.secondary),
                );
            }
            if can_edit
                && ui
                    .with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.button(if number.is_some() {
                            tr("换一个", "Change")
                        } else {
                            tr("填写房间号", "Set room")
                        })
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
                    composing: false,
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
            if ui.button(tr("取消连接", "Cancel connection")).clicked() {
                cancel.cancel();
            }
            return true;
        } else if self.room.is_some() {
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
        ui.add_space(if compact { 5. } else { 12. });
        if self.show_logout(ui, english) {
            return true;
        }
        ui.separator();
        ui.add_space(if compact { 2. } else { 6. });
        false
    }

    pub(crate) fn commit_room_edit(&mut self) {
        let Some(mut edit) = self.room_edit.take() else {
            return;
        };
        if edit.submitted || self.pending {
            self.room_edit = Some(edit);
            return;
        }
        let Some(number) = edit
            .number()
            .filter(|number| !edit.composing && Some(*number) != edit.original)
        else {
            self.room_edit = Some(edit);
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
                super::RoomTrigger::User,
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
