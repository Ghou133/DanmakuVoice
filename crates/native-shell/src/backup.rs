//! General-page backup actions, restore review, and worker feedback.
use crate::bridge::{BackupReceipt, RestoreReply};
use danmakuvoice::preview_restore::PreparedRestore;
use eframe::egui;

#[derive(Default)]
enum Status {
    #[default]
    Idle,
    Saving,
    Available(BackupReceipt),
    Failed,
}

#[derive(Default)]
enum RestoreStatus {
    #[default]
    Idle,
    Checking,
    Ready(Box<PreparedRestore>),
    Applying,
    Done,
    Failed,
}

pub enum RestoreAction {
    Choose,
    ChooseLegacy,
    Confirm(Box<PreparedRestore>),
}

#[derive(Default)]
pub struct BackupPane {
    status: Status,
    location_visible: bool,
    restore: RestoreStatus,
}

impl BackupPane {
    /// Call only after the bounded worker accepted the export request.
    pub fn submitted(&mut self) {
        self.hide_location();
        self.status = Status::Saving;
    }

    /// Use only the current in-flight worker reply. A previous successful
    /// receipt may still exist after failure; do not present it as a new one.
    pub fn finish(&mut self, reply: Result<BackupReceipt, String>) {
        if !matches!(self.status, Status::Saving) {
            return;
        }
        self.hide_location();
        self.status = match reply {
            Ok(receipt) => Status::Available(receipt),
            Err(_) => Status::Failed,
        };
    }

    pub fn select_export(
        &mut self,
        choose: impl FnOnce() -> Result<Option<std::path::PathBuf>, String>,
        submit: impl FnOnce(std::path::PathBuf) -> bool,
    ) {
        match choose() {
            Ok(Some(path)) => {
                if submit(path) {
                    self.submitted();
                } else {
                    self.status = Status::Failed;
                }
            }
            Ok(None) => {}
            Err(_) => self.status = Status::Failed,
        }
    }

    pub fn hide_location(&mut self) {
        self.location_visible = false;
    }

    pub fn close(&mut self) {
        self.hide_location();
        self.restore = RestoreStatus::Idle;
    }

    pub fn reviewing(&self) -> bool {
        matches!(
            self.restore,
            RestoreStatus::Ready(_) | RestoreStatus::Applying | RestoreStatus::Checking
        )
    }

    pub fn checking_restore(&mut self) {
        self.restore = RestoreStatus::Checking;
    }

    pub fn restore_failed(&mut self) {
        self.restore = RestoreStatus::Failed;
    }

    pub fn finish_restore(&mut self, reply: RestoreReply) {
        self.restore = match reply {
            RestoreReply::Prepared(result) if matches!(self.restore, RestoreStatus::Checking) => {
                result.map_or(RestoreStatus::Failed, RestoreStatus::Ready)
            }
            RestoreReply::Applied(result) if matches!(self.restore, RestoreStatus::Applying) => {
                result.map_or(RestoreStatus::Failed, |()| RestoreStatus::Done)
            }
            _ => return,
        };
    }

    pub fn controls(
        &mut self,
        ui: &mut egui::Ui,
        english: bool,
        enabled: bool,
    ) -> (bool, Option<RestoreAction>) {
        if self.reviewing() {
            return (false, self.draw_restore(ui, english, enabled, |_, _| {}));
        }
        ui.horizontal_wrapped(|ui| {
            let export = self.draw(ui, english, enabled, |_, _| {});
            (export, self.draw_restore(ui, english, enabled, |_, _| {}))
        })
        .inner
    }

    fn draw_restore(
        &mut self,
        ui: &mut egui::Ui,
        english: bool,
        enabled: bool,
        mut witness: impl FnMut(&str, &egui::Response),
    ) -> Option<RestoreAction> {
        let tr = |zh, en| if english { en } else { zh };
        match &mut self.restore {
            RestoreStatus::Checking => {
                ui.label(tr("正在读取配置备份…", "Reading the configuration backup…"));
            }
            RestoreStatus::Ready(prepared) => {
                let mut selected = true;
                let (rules, live) = prepared.existing_settings();
                let rules_conflict = !rules.is_empty();
                let live_conflict = live.is_some();
                if rules_conflict {
                    ui.label(format!(
                        "{}: {}",
                        tr("现有规则差异", "Existing rule differences"),
                        rules.join(", ")
                    ));
                }
                if let Some(diff) = live {
                    ui.label(format!(
                        "{}: {}",
                        tr("直播设置差异", "Live settings differences"),
                        diff
                    ));
                }
                if let Some(summary) = prepared.summary() {
                    ui.label(format!(
                        "{} v{} · {} {} · {} {} · {} {}",
                        tr("备份", "Backup"),
                        summary.format,
                        summary.connections,
                        tr("连接", "connections"),
                        summary.presets,
                        tr("声音", "voices"),
                        summary.bindings,
                        tr("绑定", "bindings")
                    ));
                    ui.label(tr(
                    "恢复会覆盖当前档案的规则及匹配设置。应用会先创建回滚备份。",
                    "Restoring replaces the rules and matching settings in this profile. A rollback backup is made first.",
                ));
                } else if let Some((review, options)) = prepared.legacy_selection() {
                    ui.label(tr(
                        "仅导入勾选的旧版项目；不会导入登录信息。",
                        "Only checked legacy items are imported. Sign-in data is excluded.",
                    ));
                    if let Some(room) = review.room_id {
                        ui.label(format!("{}: {room}", tr("房间", "Room")));
                    }
                    let live = crate::settings_ui::check(
                        ui,
                        &mut options.import_live_settings,
                        tr("直播设置", "Live settings"),
                    );
                    witness("legacy-live", &live);
                    crate::settings_ui::check(
                        ui,
                        &mut options.import_rules,
                        tr("播报规则", "Rules"),
                    );
                    crate::settings_ui::check(
                        ui,
                        &mut options.import_connections,
                        tr("服务连接", "Connections"),
                    );
                    crate::settings_ui::check(
                        ui,
                        &mut options.import_pending_bindings,
                        tr("待确认绑定", "Pending bindings"),
                    );
                    if options.import_rules {
                        egui::ScrollArea::vertical()
                            .max_height(100.)
                            .show(ui, |ui| {
                                for sound in &review.sounds {
                                    let mut checked = options
                                        .selected_sound_ids
                                        .contains(&sound.preview_asset_id);
                                    if crate::settings_ui::check(ui, &mut checked, &sound.trigger)
                                        .changed()
                                    {
                                        if checked {
                                            options
                                                .selected_sound_ids
                                                .push(sound.preview_asset_id.clone());
                                        } else {
                                            options
                                                .selected_sound_ids
                                                .retain(|id| id != &sound.preview_asset_id);
                                        }
                                    }
                                }
                            });
                    } else {
                        options.selected_sound_ids.clear();
                    }
                    selected = options.import_live_settings
                        || options.import_rules
                        || options.import_connections
                        || options.import_pending_bindings;
                    if options.import_rules && rules_conflict {
                        crate::settings_ui::check(
                            ui,
                            &mut options.replace_existing_rules,
                            tr("覆盖现有规则", "Replace existing rules"),
                        );
                        selected &= options.replace_existing_rules;
                    } else {
                        options.replace_existing_rules = false;
                    }
                    if options.import_live_settings && live_conflict {
                        crate::settings_ui::check(
                            ui,
                            &mut options.replace_existing_live_settings,
                            tr("覆盖现有直播设置", "Replace existing live settings"),
                        );
                        selected &= options.replace_existing_live_settings;
                    } else {
                        options.replace_existing_live_settings = false;
                    }
                }
                let confirm = ui.add_enabled(
                    enabled && selected,
                    egui::Button::new(tr("确认恢复", "Confirm restore")),
                );
                witness("confirm", &confirm);
                if confirm.clicked() {
                    let RestoreStatus::Ready(prepared) =
                        std::mem::replace(&mut self.restore, RestoreStatus::Applying)
                    else {
                        unreachable!()
                    };
                    return Some(RestoreAction::Confirm(prepared));
                }
                let cancel = ui.button(tr("取消恢复", "Cancel restore"));
                witness("cancel", &cancel);
                if cancel.clicked()
                    || ui.input_mut(|i| {
                        i.focused && i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
                    })
                {
                    self.restore = RestoreStatus::Idle;
                }
            }
            RestoreStatus::Applying => {
                ui.label(tr("正在恢复配置…", "Restoring configuration…"));
            }
            RestoreStatus::Idle | RestoreStatus::Failed | RestoreStatus::Done => {
                if matches!(self.restore, RestoreStatus::Failed) {
                    ui.label(tr(
                        "无法恢复配置，请重新选择有效备份。",
                        "Restore failed. Select a valid backup to try again.",
                    ));
                }
                if matches!(self.restore, RestoreStatus::Done) {
                    ui.label(tr("配置已恢复。", "Configuration restored."));
                }
                let choose = ui.add_enabled(
                    enabled,
                    egui::Button::new(tr("从备份恢复", "Restore from backup"))
                        .corner_radius(16)
                        .min_size(egui::vec2(84., 34.)),
                );
                witness("choose", &choose);
                if choose.clicked() {
                    return Some(RestoreAction::Choose);
                }
                let legacy = ui.add_enabled(
                    enabled,
                    egui::Button::new(
                        egui::RichText::new(tr("导入旧版配置", "Import legacy")).weak(),
                    )
                    .frame(false),
                );
                witness("legacy", &legacy);
                if legacy.clicked() {
                    return Some(RestoreAction::ChooseLegacy);
                }
            }
        }
        None
    }

    fn draw(
        &mut self,
        ui: &mut egui::Ui,
        english: bool,
        enabled: bool,
        mut witness: impl FnMut(&str, &egui::Response),
    ) -> bool {
        let tr = |zh, en| if english { en } else { zh };
        let export = ui.add_enabled(
            enabled && !matches!(self.status, Status::Saving),
            crate::settings_ui::Ink::new(ui).primary(match self.status {
                Status::Available(_) => tr("重新导出", "Export again"),
                Status::Failed => tr("重试导出", "Retry export"),
                _ => tr("导出备份", "Export backup"),
            }),
        );
        witness("export", &export);
        let export = export.clicked();
        if export {
            self.hide_location();
        }

        match &self.status {
            Status::Idle => {}
            Status::Saving => {
                ui.label(tr("正在导出备份…", "Exporting backup…"));
            }
            Status::Failed => {
                ui.label(tr(
                    "未生成备份。请选择可写目录和新的文件名。",
                    "No new backup was created. Choose a writable folder and a new filename.",
                ));
            }
            Status::Available(receipt) => {
                if english {
                    ui.label(format!("Backup saved: {} bytes", receipt.size_bytes));
                } else {
                    ui.label(format!("备份已保存：{} 字节", receipt.size_bytes));
                }
                if !export {
                    let location = ui.button(if self.location_visible {
                        tr("隐藏文件位置", "Hide file location")
                    } else {
                        tr("显示文件位置", "Show file location")
                    });
                    witness("location", &location);
                    if location.clicked() {
                        self.location_visible = !self.location_visible;
                    }
                    if self.location_visible {
                        // Plain, unselectable text, not an actionable link.
                        ui.add(egui::Label::new(receipt.path.to_string_lossy()).selectable(false));
                    }
                }
            }
        }
        export
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape, pos2, vec2};
    use std::path::PathBuf;

    const FIRST: &str = "synthetic-preview-export-location/first-backup.json";
    const SECOND: &str = "synthetic-preview-export-location/second-backup.json";

    fn receipt(path: &str) -> BackupReceipt {
        BackupReceipt {
            path: PathBuf::from(path),
            size_bytes: 245,
        }
    }

    #[derive(Default)]
    struct Frame {
        bounds: Option<Rect>,
        export: bool,
        restore: Option<RestoreAction>,
        text: String,
    }

    fn collect_text(shape: &Shape, output: &mut String) {
        match shape {
            Shape::Text(text) => {
                output.push_str(text.galley.text());
                output.push('\n');
            }
            Shape::Vec(shapes) => {
                for child in shapes {
                    collect_text(child, output);
                }
            }
            _ => {}
        }
    }

    fn frame(
        context: &Context,
        pane: &mut BackupPane,
        target: &str,
        enabled: bool,
        pointer: Option<(Pos2, bool)>,
    ) -> Frame {
        let mut result = Frame::default();
        let events = pointer.map_or_else(Vec::new, |(pos, pressed)| {
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::default(),
                },
            ]
        });
        let mut output = context.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(360., 500.))),
                events,
                ..Default::default()
            },
            |ui| {
                result.export = pane.draw(ui, true, enabled, |id, response| {
                    if id == target {
                        result.bounds = Some(response.rect);
                    }
                });
                result.restore = pane.draw_restore(ui, true, enabled, |id, response| {
                    if id == target {
                        result.bounds = Some(response.rect);
                    }
                });
            },
        );
        for shape in &output.shapes {
            collect_text(&shape.shape, &mut result.text);
        }
        assert!(output.platform_output.commands.is_empty());
        output.textures_delta.clear();
        result
    }

    fn click(pane: &mut BackupPane, target: &str, enabled: bool) -> Frame {
        let context = Context::default();
        let pos = frame(&context, pane, target, enabled, None)
            .bounds
            .expect("target control is absent")
            .center();
        let down = frame(&context, pane, target, enabled, Some((pos, true)));
        assert!(!down.export);
        frame(&context, pane, target, enabled, Some((pos, false)))
    }

    fn render(pane: &mut BackupPane) -> Frame {
        frame(&Context::default(), pane, "", true, None)
    }

    #[test]
    fn restore_requires_separate_choose_and_confirm_and_discards_closed_reviews() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let preview = danmakuvoice::OfflinePreview::open().unwrap();
        let revision = preview.snapshot_since(None).unwrap()["config_revision"]
            .as_u64()
            .unwrap();
        let backup = runtime
            .block_on(preview.export_configuration_preview())
            .unwrap();
        let prepare = || {
            Box::new(
                runtime
                    .block_on(preview.prepare_restore(revision, backup.path()))
                    .unwrap(),
            )
        };
        let mut pane = BackupPane::default();
        assert!(matches!(
            click(&mut pane, "choose", true).restore,
            Some(RestoreAction::Choose)
        ));
        pane.checking_restore();
        pane.close();
        pane.finish_restore(RestoreReply::Prepared(Ok(prepare())));
        assert!(render(&mut pane).text.contains("Restore from backup"));
        pane.checking_restore();
        pane.finish_restore(RestoreReply::Prepared(Ok(prepare())));
        assert!(click(&mut pane, "cancel", true).restore.is_none());
        assert!(!render(&mut pane).text.contains("Confirm restore"));
        pane.checking_restore();
        pane.finish_restore(RestoreReply::Prepared(Ok(prepare())));
        assert!(click(&mut pane, "confirm", false).restore.is_none());
        let Some(RestoreAction::Confirm(prepared)) = click(&mut pane, "confirm", true).restore
        else {
            panic!("expected explicit confirmation")
        };
        runtime
            .block_on(preview.restore_prepared(*prepared))
            .unwrap();
        pane.finish_restore(RestoreReply::Applied(Ok(())));
        assert!(render(&mut pane).text.contains("Configuration restored"));
    }

    #[test]
    fn legacy_picker_requires_review_selection_and_confirmation() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let preview = danmakuvoice::OfflinePreview::open().unwrap();
        let revision = preview.snapshot_since(None).unwrap()["config_revision"]
            .as_u64()
            .unwrap();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("config.json");
        std::fs::write(&path, r#"{"BiliService":{"RoomId":42}}"#).unwrap();
        let mut pane = BackupPane::default();
        assert!(matches!(
            click(&mut pane, "legacy", true).restore,
            Some(RestoreAction::ChooseLegacy)
        ));
        let prepare = || {
            Box::new(
                runtime
                    .block_on(preview.prepare_legacy_import(revision, &path))
                    .unwrap(),
            )
        };
        pane.checking_restore();
        pane.finish_restore(RestoreReply::Prepared(Ok(prepare())));
        assert!(click(&mut pane, "confirm", true).restore.is_none());
        assert!(click(&mut pane, "legacy-live", true).restore.is_none());
        assert!(click(&mut pane, "cancel", true).restore.is_none());
        pane.checking_restore();
        pane.finish_restore(RestoreReply::Prepared(Ok(prepare())));
        assert!(click(&mut pane, "confirm", true).restore.is_none());
        click(&mut pane, "legacy-live", true);
        let Some(RestoreAction::Confirm(prepared)) = click(&mut pane, "confirm", true).restore
        else {
            panic!("missing explicit confirmation")
        };
        runtime
            .block_on(preview.restore_prepared(*prepared))
            .unwrap();
    }

    #[test]
    fn cancelled_or_failed_save_picker_never_submits() {
        let mut pane = BackupPane::default();
        pane.select_export(|| Ok(None), |_| panic!("cancelled"));
        assert!(matches!(pane.status, Status::Idle));
        pane.select_export(|| Err("injected dialog error".into()), |_| panic!("failed"));
        assert!(matches!(pane.status, Status::Failed));
    }

    #[test]
    fn export_click_is_opt_in_and_busy_state_cannot_send_twice() {
        let mut pane = BackupPane::default();
        assert!(!render(&mut pane).export);
        assert!(!click(&mut pane, "export", false).export);
        assert!(click(&mut pane, "export", true).export);
        pane.submitted();
        assert!(!click(&mut pane, "export", true).export);
        assert!(render(&mut pane).text.contains("Exporting backup"));
        pane.finish(Err(format!("synthetic failure containing {FIRST}")));
        let failed = render(&mut pane);
        assert!(failed.text.contains("No new backup"));
        assert!(!failed.text.contains(FIRST));
        assert!(click(&mut pane, "export", true).export);
    }

    #[test]
    fn location_requires_an_explicit_click_and_hides_on_close_or_replacement() {
        let mut pane = BackupPane::default();
        // An unsolicited reply does not update the visible state.
        pane.finish(Ok(receipt(FIRST)));
        assert!(!render(&mut pane).text.contains("Backup saved"));
        pane.submitted();
        pane.finish(Ok(receipt(FIRST)));
        let available = render(&mut pane);
        assert!(available.text.contains("245 bytes"));
        assert!(!available.text.contains(FIRST));
        let revealed = click(&mut pane, "location", true);
        assert!(revealed.text.contains(FIRST));
        assert!(!revealed.export);
        pane.hide_location();
        assert!(!render(&mut pane).text.contains(FIRST));

        click(&mut pane, "location", true);
        let reexport = click(&mut pane, "export", true);
        assert!(reexport.export);
        assert!(!reexport.text.contains(FIRST));
        pane.submitted();
        pane.finish(Ok(receipt(SECOND)));
        let replaced = render(&mut pane);
        assert!(!replaced.text.contains(FIRST));
        assert!(!replaced.text.contains(SECOND));
    }
}
