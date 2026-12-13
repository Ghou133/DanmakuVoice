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
    Portable(LegacySettings),
    Account,
    Offline,
}

pub(super) struct Source {
    mode: Mode,
    migrated: Arc<OnceLock<Instant>>,
    parent: Option<PathBuf>,
    cleanup: Cleanup,
}

impl Source {
    pub(super) fn new(mode: Mode, parent: Option<PathBuf>, cleanup: Cleanup) -> Self {
        Self {
            mode,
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
fn reason(error: &str, english: bool) -> (&'static str, &'static str) {
    let tr = |zh, en| if english { en } else { zh };
    if error.ends_with("[DV-M03]") {
        (
            "DV-M03",
            tr(
                "两份设置都会留在原处。\n账号和密钥不会迁移。",
                "Both profiles stay in place. Accounts and keys stay with the original apps.",
            ),
        )
    } else if error.ends_with("[DV-M01]") {
        (
            "DV-M01",
            tr(
                "请先关闭旧版，再试一次。\n使用空白档案也会保留原来的数据。",
                "Close the previous app and retry. Starting fresh keeps your original data.",
            ),
        )
    } else if error.ends_with("[DV-M02]") {
        (
            "DV-M02",
            tr(
                "请检查便携目录的空间和写入权限。\n旧版数据仍在原处。",
                "Check free space and write access. The previous profile is unchanged.",
            ),
        )
    } else if error.ends_with("[DV-S03]") {
        (
            "DV-S03",
            tr(
                "配置格式有误。\n请保留原档案，再用备份修复。",
                "Invalid settings. Keep the original profile\nbefore restoring from a backup.",
            ),
        )
    } else if error.ends_with("[DV-S04]") {
        (
            "DV-S04",
            tr(
                "请使用与这份档案兼容的版本打开。",
                "Use a version that supports this profile.",
            ),
        )
    } else if error.ends_with("[DV-S01]") {
        (
            "DV-S01",
            tr(
                "请确认档案目录可用，并且有读写权限。",
                "Check that the profile folder is available and writable.",
            ),
        )
    } else if error.ends_with("[DV-S02]") {
        (
            "DV-S02",
            tr(
                "请检查档案是否正被占用，稍后再试。",
                "Check whether another app is using this profile, then try again.",
            ),
        )
    } else {
        (
            "",
            tr(
                "请先检查档案目录和可用空间。",
                "Check the profile folder and available space.",
            ),
        )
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
        let (code, detail) = reason(self.error.as_deref().unwrap_or_default(), english);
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
        ui.add_space((ui.available_height() * 0.18).clamp(24., 95.));
        let portable = self
            .source
            .as_ref()
            .is_some_and(|s| matches!(s.mode, Mode::Portable(_)));
        let choose = portable && code == "DV-M03";
        let can_skip = portable && matches!(code, "DV-M01" | "DV-M03");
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
                ui.heading(if choose {
                    tr("想沿用哪一份设置？", "Choose a profile")
                } else if can_skip {
                    tr("还没能沿用旧版设置", "Unable to transfer settings")
                } else {
                    tr("无法打开档案", "Cannot open profile")
                });
                if !choose && !code.is_empty() {
                    ui.label(egui::RichText::new(code).size(12.).color(ink.rose));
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
                        ui.add_space(6.);
                        skip = ui
                            .add_sized(
                                [166., 34.],
                                egui::Button::new(tr("使用空白档案", "Start fresh")).frame(false),
                            )
                            .clicked();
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
                "DV-M01",
                "DV-M02",
                "unclassified",
            ] {
                let (code, hint) = reason(&format!("fixture only [{suffix}]"), en);
                assert!(!hint.is_empty() && !hint.contains("fixture"));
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
