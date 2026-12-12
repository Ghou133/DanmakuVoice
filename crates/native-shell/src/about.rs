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
        self.feedback = None;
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
            false,
            UpdateChannel::installed,
            OfficialPage::open,
        )
    }

    fn show_with(
        &mut self,
        ui: &mut egui::Ui,
        info: &AboutInfo,
        english: bool,
        inline_navigation: bool,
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
        if inline_navigation
            && (crate::settings_ui::back_link(ui, tr("返回设置", "Back to settings"))
                || crate::settings_ui::back_key(ui))
        {
            *self = Self::default();
            return true;
        }
        let ink = crate::settings_ui::Ink::new(ui);
        ui.add_space(12.);
        ui.vertical_centered(|ui| {
            let logo = crate::version_row::logo_texture(ui);
            let (frame, _) = ui.allocate_exact_size(
                egui::vec2(ui.available_width().min(310.), 70.),
                egui::Sense::hover(),
            );
            let c = frame.center();
            let p = ui.painter();
            for sign in [-1., 1.] {
                for (i, r) in [1.2, 2., 1.6, 0.9, 0.65].into_iter().enumerate() {
                    let x = sign * (51. + i as f32 * 14.);
                    let y = (i as f32 * 1.7).sin() * 4.;
                    p.circle_filled(
                        c + egui::vec2(x, y),
                        r,
                        if i == 1 { ink.rose } else { ink.quiet },
                    );
                }
            }
            p.circle_stroke(c, 34., egui::Stroke::new(1., ink.line));
            let size = egui::vec2(58., 58.);
            egui::Image::new((logo.id(), size))
                .corner_radius(29.)
                .paint_at(ui, egui::Rect::from_center_size(c, size));
            ui.label(
                egui::RichText::new(tr("超绝可爱弹幕姬", "DanmakuVoice"))
                    .font(crate::settings_ui::section_font(ui, 20.))
                    .color(ink.text),
            );
            ui.label(
                egui::RichText::new(format!("{} {}", tr("版本", "Version"), info.version))
                    .size(13.)
                    .color(ink.accent),
            );
        });
        ui.add_space(10.);
        ui.separator();
        ui.add_space(6.);
        crate::settings_ui::section(
            ui,
            crate::settings_ui::Glyph::Folder,
            tr("数据目录", "Data directory"),
        );
        ui.add(
            egui::Label::new(
                egui::RichText::new(&info.data_dir)
                    .size(12.5)
                    .color(ink.secondary),
            )
            .wrap()
            .selectable(true),
        );
        let Ok(channel) = channel else {
            ui.label(tr(
                "无法识别安装渠道，请重新进入关于页。[DV-X15]",
                "Could not identify the installation channel. Reopen About to retry. [DV-X15]",
            ));
            return true;
        };
        ui.add_space(7.);
        ui.separator();
        ui.add_space(7.);
        let mut requested = None;
        match channel {
            UpdateChannel::Store => {
                ui.label(tr(
                    "此版本由 Microsoft Store 安装和更新。",
                    "Microsoft Store installs and updates this version.",
                ));
                if crate::settings_ui::external(
                    ui,
                    tr("打开 Microsoft Store 更新", "Open Microsoft Store updates"),
                ) {
                    requested = Some(channel.updates_page());
                }
            }
            UpdateChannel::GitHub => {
                if !info.checks {
                    ui.add_enabled(
                        false,
                        egui::Button::new(tr("检查更新", "Check for updates")),
                    );
                    ui.label(
                        egui::RichText::new(tr(
                            "离线模式下无法检查更新。",
                            "Update checks are unavailable offline.",
                        ))
                        .size(12.5)
                        .color(ink.secondary),
                    );
                    ui.add_space(6.);
                }
                if crate::settings_ui::external(ui, tr("发布页面", "Releases")) {
                    requested = Some(channel.updates_page());
                }
            }
        }
        if crate::settings_ui::external(ui, tr("GitHub 项目主页", "GitHub project page")) {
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
