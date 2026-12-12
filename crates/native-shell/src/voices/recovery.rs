//! Repair the exact service behind a lake row without changing the default
//! during a preview or redirecting a sign-in to another connection.
use super::{Row, Service, Status, VoicePanel, egui};
use crate::settings_ui::{self, Ink};
use danmakuvoice::{
    NativeRoomSession,
    native_console::ConsoleScope,
    native_fish::Request,
    preview_presets::{LocalServiceAction, LocalServiceKind},
};
use tokio::sync::oneshot;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Goal {
    Select,
    Wake,
    Preview,
}

pub(crate) enum Action {
    Back,
    Directory(LocalServiceKind),
    Local(LocalServiceKind, LocalServiceAction),
    Login(bool),
    Resume,
    Verify(Request),
    Finish,
}

pub(crate) struct Recovery {
    pub(crate) id: String,
    pub(crate) connection: String,
    pub(crate) goal: Goal,
    service: Service,
    original: Option<String>,
    scope: ConsoleScope,
    session: Option<NativeRoomSession>,
    waiting: bool,
    failed: bool,
    form: crate::fish_form::Form,
    pub(crate) cancel: Option<oneshot::Sender<()>>,
}

impl Row {
    pub(super) fn recoverable(&self) -> bool {
        self.connection.is_some()
            && matches!(
                (self.service, self.status),
                (
                    Service::Doubao,
                    Status::LoginExpired | Status::Unconfigured | Status::Paused
                ) | (Service::Fish, Status::Unconfigured)
                    | (
                        Service::Dots | Service::Sovits,
                        Status::Unknown | Status::Unavailable
                    )
            )
    }

    pub(super) fn recovery_label(&self, english: bool) -> &'static str {
        let (zh, en) = match self.status {
            Status::Paused => ("恢复播报", "Resume"),
            Status::LoginExpired | Status::Unconfigured if self.service == Service::Doubao => {
                ("重新登录", "Sign in")
            }
            Status::Unconfigured => ("配置密钥", "Add key"),
            Status::Unknown if self.selected => ("默认 · 未检查", "Default · unchecked"),
            Status::Unknown => ("尚未检查", "Not checked"),
            _ => ("服务未就绪", "Not ready"),
        };
        if english { en } else { zh }
    }

    fn local(&self) -> Option<(LocalServiceKind, usize)> {
        match self.service {
            Service::Dots => Some((LocalServiceKind::Dots, 0)),
            Service::Sovits => Some((LocalServiceKind::GptSovits, 1)),
            _ => None,
        }
    }
}

impl VoicePanel {
    fn selected_id(&self) -> Option<&str> {
        self.rows.iter().find(|r| r.selected).map(|r| r.id.as_str())
    }
}

impl Recovery {
    pub(crate) fn new(
        voices: &VoicePanel,
        id: String,
        goal: Goal,
        scope: ConsoleScope,
        session: Option<NativeRoomSession>,
    ) -> Option<Self> {
        let row = voices.rows.iter().find(|r| r.id == id && r.recoverable())?;
        Some(Self {
            id,
            connection: row.connection.clone()?,
            goal,
            service: row.service,
            original: voices.selected_id().map(str::to_owned),
            scope,
            session,
            waiting: false,
            failed: false,
            form: Default::default(),
            cancel: None,
        })
    }

    pub(crate) fn rows(&self, voices: &VoicePanel, signing_in: bool, has_error: bool) -> usize {
        if signing_in {
            5
        } else if self.service == Service::Fish {
            4
        } else if has_error
            || voices
                .rows
                .iter()
                .find(|r| r.id == self.id)
                .and_then(Row::local)
                .is_some_and(|(_, i)| {
                    voices.local_directories[i]
                        .as_ref()
                        .is_some_and(|p| !p.is_empty())
                })
        {
            3
        } else {
            2
        }
    }

    pub(crate) fn begin(&mut self) {
        self.waiting = true;
        self.failed = false;
    }

    pub(crate) fn valid(
        &self,
        voices: &VoicePanel,
        scope: ConsoleScope,
        session: Option<NativeRoomSession>,
    ) -> bool {
        self.scope.same_login_and_selection(scope)
            && self.session == session
            && voices.rows.iter().any(|r| {
                r.id == self.id
                    && r.service == self.service
                    && r.connection.as_deref() == Some(&self.connection)
            })
            && voices.selected_id() == self.original.as_deref()
    }

    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        voices: &VoicePanel,
        scan: &mut crate::doubao_scan::Scan,
        pending: bool,
        error: Option<&str>,
        english: bool,
    ) -> Option<Action> {
        let row = voices.rows.iter().find(|r| r.id == self.id)?;
        let tr = |zh, en| if english { en } else { zh };
        let ink = Ink::new(ui);
        let loading = row
            .local()
            .is_some_and(|(_, i)| voices.service_status[i].busy());
        let busy = pending || loading || scan.active();
        if settings_ui::back_link(ui, tr("返回声音列表", "Back to voices")) {
            return Some(Action::Back);
        }
        if self.waiting && !busy {
            self.cancel = None;
            self.waiting = false;
            if error.is_none() && matches!(row.status, Status::Configured | Status::LocalReady) {
                return Some(Action::Finish);
            }
            self.failed = true;
        }
        ui.add_space(5.);
        let (header, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 54.), egui::Sense::hover());
        let badge = header.left_center() + egui::vec2(22., 0.);
        ui.painter()
            .circle_filled(badge, 21., ink.accent.gamma_multiply(0.11));
        super::picker::equalizer(
            ui,
            badge,
            ink.accent,
            true,
            busy && ui.style().animation_time > 0.,
        );
        let x = header.left() + 55.;
        let width = header.right() - x;
        settings_ui::line(
            ui.painter(),
            egui::pos2(x, header.center().y - 11.),
            width,
            &row.name,
            egui::FontId::new(21., egui::FontFamily::Name(crate::fonts::DISPLAY.into())),
            ink.text,
        );
        let goal = match self.goal {
            Goal::Select => tr("就绪后设为默认", "Use as default when ready"),
            Goal::Preview => tr(
                "仅试听，保留当前默认",
                "Preview only · keep current default",
            ),
            Goal::Wake => tr("恢复当前声音", "Reconnect current voice"),
        };
        let note = format!("{}  ·  {goal}", row.service.label(english));
        settings_ui::line(
            ui.painter(),
            egui::pos2(x, header.center().y + 13.),
            width,
            &note,
            egui::FontId::proportional(12.5),
            ink.secondary,
        );
        ui.interact(header, ui.id().with("service-label"), egui::Sense::hover())
            .on_hover_text(format!("{} · {note}", row.name));
        ui.add_space(4.);
        ui.separator();
        ui.add_space(7.);
        if let Some(error) = error {
            ui.colored_label(ink.rose, error);
        }
        if self.service == Service::Doubao {
            scan.show(ui, english);
            if scan.active() {
                return None;
            }
        }
        if busy {
            settings_ui::hint(
                ui,
                if loading {
                    tr("正等待本地服务就绪…", "Waiting for the local service…")
                } else {
                    tr("正在确认…", "Checking…")
                },
            );
            return None;
        }
        if matches!(row.status, Status::Configured | Status::LocalReady) {
            return ui
                .add(ink.primary(goal))
                .clicked()
                .then_some(Action::Finish);
        }
        if let Some((kind, i)) = row.local() {
            let has_folder = voices.local_directories[i]
                .as_ref()
                .is_some_and(|p| !p.is_empty());
            if self.failed && error.is_none() {
                ui.colored_label(
                    ink.rose,
                    tr(
                        "服务还没就绪，默认声音未变。",
                        "Not ready yet. Your default is unchanged.",
                    ),
                );
            } else if error.is_none() {
                settings_ui::hint(
                    ui,
                    if has_folder {
                        tr(
                            "检查已运行的服务，或从本机启动。",
                            "Check a running service or start it here.",
                        )
                    } else {
                        tr(
                            "可以检查已运行的服务，或选择本机服务目录。",
                            "Check a running service or choose its folder.",
                        )
                    },
                );
            }
            ui.add_space(8.);
            let check = if self.failed {
                tr("重新检查", "Check again")
            } else {
                tr("检查服务", "Check service")
            };
            let action = ui
                .horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.;
                    let size = egui::vec2((ui.available_width() - 8.) / 2., 36.);
                    if ui.add_sized(size, ink.primary(check)).clicked() {
                        return Some(Action::Local(kind, LocalServiceAction::Check));
                    }
                    let label = if has_folder {
                        tr("启动本地服务", "Start locally")
                    } else {
                        tr("选择服务目录", "Choose folder")
                    };
                    if ui
                        .add_sized(size, egui::Button::new(label).corner_radius(18.))
                        .clicked()
                    {
                        return Some(if has_folder {
                            Action::Local(kind, LocalServiceAction::Start)
                        } else {
                            Action::Directory(kind)
                        });
                    }
                    None
                })
                .inner;
            if action.is_some() {
                return action;
            }
            if let Some(path) = &voices.local_directories[i]
                && has_folder
            {
                ui.add_space(4.);
                return ui
                    .horizontal(|ui| {
                        let width = (ui.available_width() - 110.).max(32.);
                        ui.add_sized(
                            [width, 30.],
                            egui::Label::new(
                                egui::RichText::new(path).color(ink.secondary).size(12.),
                            )
                            .truncate(),
                        )
                        .on_hover_text(path);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add_sized(
                                [102., 30.],
                                egui::Button::new(tr("更换服务目录", "Change folder"))
                                    .frame_when_inactive(false),
                            )
                            .clicked()
                        })
                        .inner
                    })
                    .inner
                    .then_some(Action::Directory(kind));
            }
        } else if self.service == Service::Fish {
            return self
                .form
                .key_field(ui, english, |key| {
                    Request::Reauthorize(self.connection.clone(), key.into())
                })
                .map(Action::Verify);
        } else if row.status == Status::Paused && voices.doubao_resume {
            if ui
                .add(ink.primary(tr("恢复播报", "Resume speech")))
                .clicked()
            {
                return Some(Action::Resume);
            }
        } else if self.service == Service::Doubao {
            if ui
                .add(ink.primary(tr("扫码登录", "Scan to sign in")))
                .clicked()
            {
                return Some(Action::Login(false));
            }
            if ui
                .button(tr("使用官方授权窗口", "Use official sign-in window"))
                .clicked()
            {
                return Some(Action::Login(true));
            }
        }
        None
    }
}
