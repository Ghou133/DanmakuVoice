//! A failed first read has no active command loop. A user-initiated retry
//! opens exactly the same profile, after the previous worker has terminated.
use super::{AuditionOutput, Bridge, Cleanup, OfflinePreview, PathBuf};
use crate::settings_ui::{self, Ink};
use danmakuvoice::LegacySettings;
use eframe::egui;
use std::{
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    Installed,
    Portable(LegacySettings),
    Account,
    Offline,
}

pub(super) struct Source {
    mode: Mode,
    retries: u32,
    migrated: Arc<OnceLock<Instant>>,
    parent: Option<PathBuf>,
    cleanup: Cleanup,
}

impl Source {
    pub(super) fn new(mode: Mode, parent: Option<PathBuf>, cleanup: Cleanup) -> Self {
        Self {
            mode,
            retries: 0,
            migrated: Default::default(),
            parent,
            cleanup,
        }
    }
    pub(super) fn start(self, ctx: egui::Context) -> Bridge {
        let parent = self.parent.clone();
        let mode = self.mode;
        let migrated = self.migrated.clone();
        let mut bridge = Bridge::open_worker(
            ctx,
            self.cleanup.clone(),
            false,
            AuditionOutput::SelectedDevice,
            mode != Mode::Offline,
            move || match mode {
                Mode::Installed => OfflinePreview::open_installation(),
                Mode::Portable(origin) => {
                    let (profile, changed) = OfflinePreview::open_portable_profile(
                        parent.as_deref().ok_or("没有便携档案目录 [DV-S01]")?,
                        origin,
                    )?;
                    if changed {
                        let _ = migrated.set(Instant::now());
                    }
                    Ok(profile)
                }
                Mode::Account => OfflinePreview::open_account_profile(parent.as_deref()),
                Mode::Offline => OfflinePreview::open_saved(parent.as_deref()),
            },
        );
        bridge.source = Some(self);
        bridge
    }
}

/// Database errors can include local paths and fragments of the saved JSON.
/// Show a known, stable code with recovery guidance, never those fragments.
fn reason(error: &str, english: bool) -> (&'static str, &'static str, &'static str) {
    let tr = |zh, en| if english { en } else { zh };
    let open = tr("无法打开档案", "Cannot open profile");
    let suffix = error
        .rsplit_once('[')
        .and_then(|(_, tail)| tail.strip_suffix(']'));
    match suffix {
        Some("DV-N01") => (
            "DV-N01",
            tr("读不到旧版档案", "Profile unavailable"),
            tr(
                "请确认旧版设置仍在原处，\n并检查文件夹的读取权限。",
                "Check that the old profile is still in place\nand that you can read its folder.",
            ),
        ),
        Some("DV-N02") => (
            "DV-N02",
            tr("没能保存新档案", "Could not save profile"),
            tr(
                "请检查便携目录的空间和写入权限。\n旧版档案仍在原处。",
                "Check free space and write access.\nThe previous profile is unchanged.",
            ),
        ),
        Some("DV-N03") => (
            "DV-N03",
            tr("想沿用哪一份设置？", "Choose a profile"),
            tr(
                "两份旧档案都会保留。\n账号和密钥需要重新填写。",
                "Both originals stay in place.\nSign in again and re-enter any keys.",
            ),
        ),
        Some("DV-N04") => (
            "DV-N04",
            tr("旧版档案正被使用", "Profile in use"),
            tr(
                "请退出正在使用这份档案的程序，\n再点「重新读取」。",
                "Close the app using this profile,\nthen select Retry.",
            ),
        ),
        Some("DV-N05") => (
            "DV-N05",
            tr("旧版日志需要恢复", "Log needs recovery"),
            tr(
                "请保留数据库和日志文件。\n可用旧版打开档案，正常退出后重试。",
                "Keep the database and its log together.\nOpen and close the old app, then retry.",
            ),
        ),
        Some("DV-N06") => (
            "DV-N06",
            tr("暂不支持这份档案的版本", "Unsupported profile version"),
            tr(
                "请先保留旧版档案。\n换用兼容版本后再试。",
                "Keep the original profile.\nTry again with a compatible version.",
            ),
        ),
        Some("DV-N07") => (
            "DV-N07",
            tr("部分音效无法读取", "Sound file unavailable"),
            tr(
                "请在旧版检查关键词音效，\n恢复缺失的文件或重新选择音效。",
                "Check keyword sounds in the old app.\nRestore or replace missing files.",
            ),
        ),
        Some("DV-N08") => (
            "DV-N08",
            tr("旧版设置未通过检查", "Settings could not be verified"),
            tr(
                "请先保留旧档案。\n可在旧版中用备份恢复设置后重试。",
                "Keep the original profile. Restore a backup\nin the old app before retrying.",
            ),
        ),
        Some("DV-N09") => (
            "DV-N09",
            tr("请检查旧版服务地址", "Check service addresses"),
            tr(
                "服务地址不能含有账号、密钥或查询参数。\n请在旧版中修改后重试。",
                "Remove credentials and query strings\nfrom service URLs in the old app.",
            ),
        ),
        Some("DV-S03") => (
            "DV-S03",
            open,
            tr(
                "配置格式有误。\n请保留原档案，再用备份修复。",
                "Invalid settings. Keep the original profile\nbefore restoring from a backup.",
            ),
        ),
        Some("DV-S04") => (
            "DV-S04",
            open,
            tr(
                "请使用与这份档案兼容的版本打开。",
                "Use a version that supports this profile.",
            ),
        ),
        Some("DV-S01") => (
            "DV-S01",
            open,
            tr(
                "请确认档案目录可用，并且有读写权限。",
                "Check that the profile folder is available and writable.",
            ),
        ),
        Some("DV-S02") => (
            "DV-S02",
            open,
            tr(
                "请检查档案是否正被占用，稍后再试。",
                "Check whether another app is using this profile, then try again.",
            ),
        ),
        _ => (
            "",
            open,
            tr(
                "请先检查档案目录和可用空间。",
                "Check the profile folder and available space.",
            ),
        ),
    }
}

fn feedback(code: &str, retries: u32, english: bool) -> String {
    if retries == 0 {
        return code.to_owned();
    }
    let label = if english {
        format!("Retry {retries} failed")
    } else {
        format!("已重试 {retries} 次，仍未成功")
    };
    if code.is_empty() {
        label
    } else {
        format!("{label}  ·  {code}")
    }
}

impl Bridge {
    pub(crate) fn migrated_at(&self) -> Option<Instant> {
        self.source.as_ref()?.migrated.get().copied()
    }

    pub(crate) fn first_read(&mut self, ui: &mut egui::Ui, english: bool) {
        let tr = |zh, en| if english { en } else { zh };
        let ink = Ink::new(ui);
        if self.pending {
            ui.add_space(28.);
            ui.horizontal(|ui| {
                ui.spinner();
                settings_ui::hint(ui, tr("正在读取档案", "Opening profile"));
            });
            return;
        }
        let (code, title, detail) = reason(self.error.as_deref().unwrap_or_default(), english);
        let finished = self.source.as_ref().is_some_and(|s| {
            s.cleanup
                .0
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref()
                .is_none_or(std::thread::JoinHandle::is_finished)
        });
        if self.source.is_some() && !finished {
            ui.ctx().request_repaint_after(Duration::from_millis(55));
        }
        let retries = self.source.as_ref().map_or(0, |s| s.retries);
        ui.add_space(((ui.available_height() - 342.) * 0.5).clamp(4., 124.));
        let portable = self
            .source
            .as_ref()
            .is_some_and(|s| matches!(s.mode, Mode::Portable(_)));
        let choose = portable && code == "DV-N03";
        let can_skip = portable && code.starts_with("DV-N") && code != "DV-N02";
        let can_reselect = can_skip
            && self.source.as_ref().is_some_and(|s| {
                matches!(
                    s.mode,
                    Mode::Portable(LegacySettings::Store | LegacySettings::Desktop)
                )
            });
        let mut choice = None;
        let mut skip = false;
        let retry = ui
            .vertical_centered(|ui| {
                let (r, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), 65.),
                    egui::Sense::hover(),
                );
                let c = r.center();
                let p = ui.painter();
                let at = |x, y| c + egui::vec2(x, y);
                p.circle_filled(at(4., -4.), 16., ink.accent.gamma_multiply(0.25));
                p.circle_filled(at(16., -11.), 3., ink.rose);
                for (y, half) in [(5., 54.), (11., 26.), (17., 12.)] {
                    p.hline(
                        c.x - half..=c.x + half,
                        c.y + y,
                        egui::Stroke::new(1.3, ink.accent.gamma_multiply(0.68)),
                    );
                }
                ui.add_space(10.);
                ui.heading(title);
                if !choose && (!code.is_empty() || retries > 0) {
                    ui.label(
                        egui::RichText::new(feedback(code, retries, english))
                            .size(12.)
                            .color(ink.rose),
                    );
                }
                ui.add_space(7.);
                let w = ui.available_width();
                ui.add_sized(
                    [(w - 32.).max(1.), 22.],
                    egui::Label::new(egui::RichText::new(detail).size(13.5).color(ink.secondary))
                        .wrap(),
                );
                ui.add_space(17.);
                if self.source.is_none() {
                    settings_ui::hint(ui, tr("请关闭后重新打开。", "Close the app and reopen it."));
                    return false;
                }
                ui.add_enabled_ui(finished, |ui| {
                    let retry = if choose {
                        for (which, label) in [
                            (
                                LegacySettings::Desktop,
                                tr("沿用桌面版", "Use desktop settings"),
                            ),
                            (
                                LegacySettings::Store,
                                tr("沿用商店版", "Use Store settings"),
                            ),
                        ] {
                            if ui
                                .add_sized([192., 36.], egui::Button::new(label).corner_radius(18))
                                .clicked()
                            {
                                choice = Some(which);
                            }
                        }
                        false
                    } else {
                        let pressed = ui
                            .add_sized([146., 36.], ink.primary(tr("重新读取", "Retry")))
                            .clicked();
                        if can_reselect
                            && ui
                                .add_sized(
                                    [146., 34.],
                                    egui::Button::new(tr("重新选择", "Choose again"))
                                        .corner_radius(17),
                                )
                                .clicked()
                        {
                            choice = Some(LegacySettings::Auto);
                        }
                        pressed
                    };
                    if can_skip {
                        ui.add_space(4.);
                        skip = ui
                            .add_sized(
                                [166., 34.],
                                egui::Button::new(tr("使用空白档案", "Start fresh")).frame(false),
                            )
                            .clicked();
                        ui.label(
                            egui::RichText::new(tr(
                                "使用空白档案后，此目录不再自动迁移。旧档案会保留。",
                                "Starting fresh keeps the original and skips future imports here.",
                            ))
                            .size(11.5)
                            .color(ink.secondary),
                        );
                    }
                    retry
                })
                .inner
            })
            .inner;
        if (retry || skip || choice.is_some())
            && let Some(mut source) = self.source.take()
        {
            // Do not replace a running worker or silently switch the account
            // boundary. A terminated worker is the only one we can retire.
            if source.cleanup.finish(Duration::ZERO).is_ok() {
                source.retries = if retry {
                    source.retries.saturating_add(1)
                } else {
                    0
                };
                if skip {
                    // Same locked native destination, with discovery explicitly
                    // declined. Subsequent opens see an existing native database.
                    source.mode = Mode::Account;
                } else if let Some(origin) = choice {
                    source.mode = Mode::Portable(origin);
                }
                *self = source.start(ui.ctx().clone());
            } else {
                self.error = Some(String::new());
            }
            ui.ctx().request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn storage_guidance_does_not_echo_input_values() {
        for en in [false, true] {
            for suffix in [
                "DV-S01",
                "DV-S02",
                "DV-S03",
                "DV-S04",
                "DV-N01",
                "DV-N02",
                "DV-N03",
                "DV-N04",
                "DV-N05",
                "DV-N06",
                "DV-N07",
                "DV-N08",
                "DV-N09",
                "unclassified",
            ] {
                let (code, title, hint) = reason(&format!("fixture only [{suffix}]"), en);
                assert!(!hint.is_empty() && !hint.contains("fixture"));
                assert!(!title.is_empty() && !title.contains("fixture"));
                assert_eq!(feedback(code, 0, en), code);
                assert!(feedback(code, 2, en).contains('2'));
                assert_ne!(feedback(code, 1, en), feedback(code, 2, en));
                assert_eq!(
                    code,
                    if suffix.starts_with("DV-") {
                        suffix
                    } else {
                        ""
                    }
                );
            }
        }
    }
}
