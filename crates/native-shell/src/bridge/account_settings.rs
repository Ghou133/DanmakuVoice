use super::{Bridge, Command};
use danmakuvoice::NativeLogout;
use eframe::egui::{Button, Ui};

impl Bridge {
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
