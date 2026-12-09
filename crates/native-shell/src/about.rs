//! About metadata comes from the same controller snapshot as settings.
//! The native controller currently only admits network-disabled snapshots.
use danmakuvoice::about::{OfficialPage, REPOSITORY, UpdateChannel};
use eframe::egui;

#[derive(Clone, Debug)]
pub struct AboutInfo {
    pub version: String,
    pub checks: bool,
    pub store: bool,
    pub data_dir: String,
}

impl AboutInfo {
    pub fn read(snapshot: &serde_json::Value) -> Result<Self, String> {
        Ok(Self {
            checks: snapshot["native_update_checks"] == true,
            store: snapshot["update_channel"] == "store",
            version: snapshot["app_version"]
                .as_str()
                .ok_or("缺少版本号")?
                .to_owned(),
            data_dir: snapshot["data_dir"]
                .as_str()
                .ok_or("缺少数据目录")?
                .to_owned(),
        })
    }
}

#[derive(Default)]
pub struct AboutPane {
    // Resolve package identity on entry. A failed lookup must not present an
    // installed Store package as a GitHub build.
    channel: Option<Result<UpdateChannel, String>>,
    feedback: Option<bool>,
}

impl AboutPane {
    pub fn open(&mut self) {
        self.channel = Some(UpdateChannel::installed());
    }
    pub fn is_open(&self) -> bool {
        self.channel.is_some()
    }
    /// Return true while this page owns the settings drawer.
    pub fn show(&mut self, ui: &mut egui::Ui, info: &AboutInfo, english: bool) -> bool {
        self.show_with(
            ui,
            info,
            english,
            UpdateChannel::installed,
            OfficialPage::open,
        )
    }

    fn show_with(
        &mut self,
        ui: &mut egui::Ui,
        info: &AboutInfo,
        english: bool,
        detect: impl FnOnce() -> Result<UpdateChannel, String>,
        mut open: impl FnMut(OfficialPage) -> Result<(), String>,
    ) -> bool {
        let tr = |zh, en| if english { en } else { zh };
        let Some(channel) = &self.channel else {
            if ui.button(tr("关于", "About")).clicked() {
                self.channel = Some(detect());
                return true;
            }
            return false;
        };
        if ui.button(tr("返回设置", "Back to settings")).clicked() {
            *self = Self::default();
            return true;
        }
        ui.heading(tr("关于", "About"));
        ui.label(tr("超绝可爱弹幕姬", "DanmakuVoice"));
        ui.label(format!("{} {}", tr("版本", "Version"), info.version));
        ui.label(tr("数据目录", "Data directory"));
        ui.add(egui::Label::new(&info.data_dir).wrap());
        let Ok(channel) = channel else {
            ui.label(tr(
                "无法识别安装渠道，请重新进入关于页。[DV-X15]",
                "Could not identify the installation channel. Reopen About to retry. [DV-X15]",
            ));
            return true;
        };
        ui.separator();
        let mut requested = None;
        match channel {
            UpdateChannel::Store => {
                ui.label(tr(
                    "此版本由 Microsoft Store 安装和更新。",
                    "Microsoft Store installs and updates this version.",
                ));
                if ui
                    .button(tr(
                        "打开 Microsoft Store 更新",
                        "Open Microsoft Store updates",
                    ))
                    .clicked()
                {
                    requested = Some(channel.updates_page());
                }
            }
            UpdateChannel::GitHub => {
                if !info.checks {
                    ui.add_enabled(
                        false,
                        egui::Button::new(tr("检查更新", "Check for updates")),
                    );
                    ui.label(tr(
                        "离线模式下无法检查更新。",
                        "Update checks are unavailable offline.",
                    ));
                }
                if ui.button(tr("发布页面", "Releases")).clicked() {
                    requested = Some(channel.updates_page());
                }
            }
        }
        if ui
            .button(tr("GitHub 项目主页", "GitHub project page"))
            .clicked()
        {
            requested = Some(REPOSITORY);
        }
        if let Some(url) = requested {
            self.feedback = Some(channel.resolve(url).is_some_and(|page| open(page).is_ok()));
        }
        if let Some(ok) = self.feedback {
            ui.label(if ok {
                tr("已发送打开请求。", "Open request sent.")
            } else {
                tr("无法打开页面，请检查默认浏览器或 Microsoft Store。[DV-X11]",
                   "Could not open the page. Check your default browser or Microsoft Store. [DV-X11]")
            });
        }
        true
    }
}

#[cfg(test)]
mod tests;
