//! General-page backup actions, restore review, and worker feedback.
use crate::bridge::{BackupReceipt, RestoreReply};
use crate::settings_ui::{self, Ink};
use danmakuvoice::preview_restore::PreparedRestore;
use eframe::egui::{self, Response, Ui, vec2};

mod review;

type Witness<'a> = &'a mut dyn FnMut(&str, &Response);

#[derive(Clone, Copy, Default)]
enum Source {
    #[default]
    Backup,
    Legacy,
}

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
    Done(Source),
    Failed(&'static str, &'static str),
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
    source: Source,
    focus_review: bool,
}

impl BackupPane {
    /// Call only after the bounded worker accepted the export request.
    pub fn submitted(&mut self) {
        self.hide_location();
        self.restore = RestoreStatus::Idle;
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
                self.restore = RestoreStatus::Idle;
                if submit(path) {
                    self.submitted();
                } else {
                    self.status = Status::Failed;
                }
            }
            Ok(None) => {}
            Err(_) => {
                self.restore = RestoreStatus::Idle;
                self.status = Status::Failed;
            }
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
        self.hide_location();
        self.restore = RestoreStatus::Checking;
    }

    pub fn restore_failed(&mut self) {
        self.restore = RestoreStatus::Failed(
            "无法开始操作，请稍后重新选择文件。",
            "Could not start. Select the file again in a moment.",
        );
    }

    pub fn finish_restore(&mut self, reply: RestoreReply) {
        self.restore = match reply {
            RestoreReply::Prepared(result) if matches!(self.restore, RestoreStatus::Checking) => {
                match result {
                    Ok(prepared) => {
                        self.source = if prepared.summary().is_some() {
                            Source::Backup
                        } else {
                            Source::Legacy
                        };
                        self.focus_review = true;
                        RestoreStatus::Ready(prepared)
                    }
                    Err(error) => self.source.failure(&error, false),
                }
            }
            RestoreReply::Applied(result) if matches!(self.restore, RestoreStatus::Applying) => {
                match result {
                    Ok(()) => RestoreStatus::Done(self.source),
                    Err(error) => self.source.failure(&error, true),
                }
            }
            _ => return,
        };
    }

    pub fn controls(
        &mut self,
        ui: &mut Ui,
        english: bool,
        enabled: bool,
    ) -> (bool, Option<RestoreAction>) {
        self.show(ui, english, enabled, &mut |_, _| {})
    }

    fn show(
        &mut self,
        ui: &mut Ui,
        english: bool,
        enabled: bool,
        witness: Witness<'_>,
    ) -> (bool, Option<RestoreAction>) {
        let tr = |zh, en| if english { en } else { zh };
        let ink = Ink::new(ui);
        if self.reviewing() {
            settings_ui::section(
                ui,
                settings_ui::Glyph::Archive,
                tr("核对恢复内容", "Review restore"),
            );
        }
        match &mut self.restore {
            RestoreStatus::Checking => {
                ui.colored_label(
                    ink.secondary,
                    match self.source {
                        Source::Backup => {
                            tr("正在读取配置备份…", "Reading the configuration backup…")
                        }
                        Source::Legacy => tr("正在读取旧版配置…", "Reading legacy settings…"),
                    },
                );
                if review::cancel(ui, english, false, witness) || settings_ui::back_key(ui) {
                    // Reading only prepares a review. Ignore the reply if it arrives later.
                    self.restore = RestoreStatus::Idle;
                }
            }
            RestoreStatus::Ready(prepared) => {
                let decision = review::show(
                    ui,
                    prepared,
                    english,
                    enabled,
                    std::mem::take(&mut self.focus_review),
                    witness,
                );
                if decision.cancel || settings_ui::back_key(ui) {
                    self.restore = RestoreStatus::Idle;
                } else if decision.confirm {
                    let RestoreStatus::Ready(prepared) =
                        std::mem::replace(&mut self.restore, RestoreStatus::Applying)
                    else {
                        unreachable!()
                    };
                    return (false, Some(RestoreAction::Confirm(prepared)));
                }
            }
            RestoreStatus::Applying => {
                ui.colored_label(
                    ink.secondary,
                    match self.source {
                        Source::Backup => tr("正在恢复配置…", "Restoring configuration…"),
                        Source::Legacy => tr("正在导入旧版配置…", "Importing legacy settings…"),
                    },
                );
            }
            _ => {
                let enabled = enabled && !matches!(self.status, Status::Saving);
                let mut export = false;
                let mut restore = None;
                // The legacy importer is separate from the paired backup actions.
                // Keep all three stable when receipts or errors appear below them.
                let legacy = ui
                    .horizontal(|ui| {
                        settings_ui::section(
                            ui,
                            settings_ui::Glyph::Archive,
                            tr("备份与迁移", "Backup and migration"),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let button = secondary(tr("导入旧版配置", "Import legacy"), ink.accent)
                                .frame_when_inactive(false);
                            action(ui, button, enabled, "legacy", witness).clicked()
                        })
                        .inner
                    })
                    .inner;
                ui.label(egui::RichText::new(tr(
                    "含直播设置、播报规则、连接、声音与观众绑定\n不含登录信息、密钥和音效文件",
                    "Live settings, rules, connections, voices and viewer bindings. No logins, keys or sound files.",
                )).size(12.5).color(ink.secondary));
                ui.add_space(2.);
                ui.horizontal(|ui| {
                    let w = ((ui.available_width() - ui.spacing().item_spacing.x) * 0.5).floor();
                    let size = vec2(w, 34.);
                    let caption = match self.status {
                        Status::Available(_) => tr("重新导出", "Export again"),
                        Status::Failed => tr("重试导出", "Retry export"),
                        _ => tr("导出备份", "Export backup"),
                    };
                    export = action(
                        ui,
                        ink.primary(caption).min_size(size),
                        enabled,
                        "export",
                        witness,
                    )
                    .clicked();
                    let choose =
                        secondary(tr("从备份恢复", "Restore from backup"), ink.text).min_size(size);
                    let choose = action(ui, choose, enabled, "choose", witness);
                    if choose.clicked() {
                        self.source = Source::Backup;
                        restore = Some(RestoreAction::Choose);
                    } else if legacy {
                        self.source = Source::Legacy;
                        restore = Some(RestoreAction::ChooseLegacy);
                    }
                });
                if export || restore.is_some() {
                    self.hide_location();
                } else {
                    self.feedback(ui, english, enabled, witness);
                }
                return (export, restore);
            }
        }
        (false, None)
    }

    fn feedback(&mut self, ui: &mut Ui, english: bool, enabled: bool, witness: Witness<'_>) {
        let tr = |zh, en| if english { en } else { zh };
        let ink = Ink::new(ui);
        match self.restore {
            RestoreStatus::Failed(zh, en) => {
                ui.colored_label(ink.rose, tr(zh, en));
                return;
            }
            RestoreStatus::Done(source) => {
                ui.colored_label(
                    ink.live,
                    match source {
                        Source::Backup => tr("配置已恢复。", "Configuration restored."),
                        Source::Legacy => tr("旧版配置导入完成。", "Legacy import complete."),
                    },
                );
                return;
            }
            _ => {}
        }
        match &self.status {
            Status::Idle => {}
            Status::Saving => {
                ui.colored_label(ink.secondary, tr("正在导出备份…", "Exporting backup…"));
            }
            Status::Failed => {
                ui.colored_label(
                    ink.rose,
                    tr(
                        "未生成备份。请选择可写目录和新的文件名。",
                        "No new backup was created. Choose a writable folder and a new filename.",
                    ),
                );
            }
            Status::Available(receipt) => {
                ui.horizontal_wrapped(|ui| {
                    let size = receipt.size_bytes;
                    let saved = if english {
                        format!("Backup saved · {size} bytes")
                    } else {
                        format!("备份已保存 · {size} 字节")
                    };
                    ui.label(egui::RichText::new(saved).size(12.5).color(ink.live));
                    let label = if self.location_visible {
                        tr("隐藏文件位置", "Hide file location")
                    } else {
                        tr("显示文件位置", "Show file location")
                    };
                    let button = secondary(label, ink.accent).frame_when_inactive(false);
                    if action(ui, button, enabled, "location", witness).clicked() {
                        self.location_visible = !self.location_visible;
                    }
                });
                if self.location_visible {
                    // No link, automatic clipboard action or selectable path.
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(receipt.path.to_string_lossy())
                                .size(12.5)
                                .color(ink.secondary),
                        )
                        .wrap()
                        .selectable(false),
                    );
                }
            }
        }
    }
}

fn secondary(label: &str, color: egui::Color32) -> egui::Button<'_> {
    egui::Button::new(egui::RichText::new(label).size(13.5).color(color))
        .corner_radius(17)
        .min_size(vec2(84., 34.))
}

fn action(
    ui: &mut Ui,
    button: egui::Button<'_>,
    enabled: bool,
    id: &str,
    witness: Witness<'_>,
) -> Response {
    let r = ui.add_enabled(enabled, button);
    if r.has_focus() {
        ui.painter().rect_stroke(
            r.rect.expand(1.5),
            18.,
            egui::Stroke::new(1.2, Ink::new(ui).accent),
            egui::StrokeKind::Outside,
        );
    }
    if r.gained_focus() {
        r.scroll_to_me(None);
    }
    witness(id, &r);
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

impl Source {
    // Never display an arbitrary worker error. It may contain a local path.
    fn failure(self, error: &str, applying: bool) -> RestoreStatus {
        let (zh, en) = match error {
            "只能在未接收或播放的隔离预览中恢复配置" => (
                "请先停止接收和播放，再选择文件。",
                "Stop receiving and playing audio before selecting a file.",
            ),
            "配置已更新，请重新选择备份" => (
                "当前配置已变化，请重新选择文件并核对。",
                "Settings changed. Select the file again to review it.",
            ),
            "本版配置请使用备份恢复" => (
                "这是新版备份，请选择「从备份恢复」。",
                "Use Restore from backup for this file.",
            ),
            "配置备份超过 16 MiB 限制" => {
                ("备份超过 16 MiB 上限。", "The backup exceeds 16 MiB.")
            }
            "配置备份版本不受支持" => {
                ("不支持此备份版本。", "Unsupported backup version.")
            }
            _ => match (self, applying) {
                (Source::Backup, false) => (
                    "无法读取备份，请选择有效的备份文件。",
                    "Could not read this backup. Choose a valid backup file.",
                ),
                (Source::Backup, true) => (
                    "恢复失败，请核对备份和所需音效文件。",
                    "Restore failed. Check the backup and required sound files.",
                ),
                (Source::Legacy, false) => (
                    "无法读取旧版配置，请选择本机的旧版 config.json。",
                    "Choose a local legacy config.json file.",
                ),
                (Source::Legacy, true) => (
                    "导入失败，请重新核对旧版文件和勾选项。",
                    "Import failed. Review the legacy file and your selections again.",
                ),
            },
        };
        RestoreStatus::Failed(zh, en)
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
        id: Option<egui::Id>,
        enabled: bool,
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
        input_frame(context, pane, target, enabled, events, true, 360.)
    }

    fn input_frame(
        context: &Context,
        pane: &mut BackupPane,
        target: &str,
        enabled: bool,
        events: Vec<Event>,
        english: bool,
        width: f32,
    ) -> Frame {
        let mut result = Frame::default();
        let mut output = context.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(width, 500.))),
                events,
                ..Default::default()
            },
            |ui| {
                ui.style_mut().visuals = if english {
                    egui::Visuals::dark()
                } else {
                    egui::Visuals::light()
                };
                settings_ui::apply(ui);
                let outer = ui.available_rect_before_wrap().expand(0.5);
                (result.export, result.restore) =
                    pane.show(ui, english, enabled, &mut |id, response| {
                        assert!(
                            response.rect.left() >= outer.left()
                                && response.rect.right() <= outer.right(),
                            "{id} outside drawer: {:?} vs {outer:?}",
                            response.rect
                        );
                        if id == target {
                            result.bounds = Some(response.rect);
                            result.id = Some(response.id);
                            result.enabled = response.enabled();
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
        pane.finish_restore(RestoreReply::Applied(Ok(())));
        assert!(render(&mut pane).text.contains("Legacy import complete"));
        std::fs::write(&path, r#"{"BiliService":{"RoomId":43}}"#).unwrap();
        let next = preview.snapshot_since(None).unwrap()["config_revision"]
            .as_u64()
            .unwrap();
        let review = runtime
            .block_on(preview.prepare_legacy_import(next, &path))
            .unwrap();
        pane.checking_restore();
        pane.finish_restore(RestoreReply::Prepared(Ok(Box::new(review))));
        click(&mut pane, "legacy-live", true);
        assert!(!click(&mut pane, "confirm", true).enabled);
        assert!(!click(&mut pane, "replace-live", false).enabled);
        click(&mut pane, "replace-live", true);
        assert!(frame(&Context::default(), &mut pane, "confirm", true, None).enabled);
        click(&mut pane, "legacy-live", true);
        click(&mut pane, "legacy-live", true);
        assert!(!click(&mut pane, "confirm", true).enabled);
    }

    fn key(key: egui::Key) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    #[test]
    fn review_starts_on_cancel_and_escape_wins_even_if_confirm_is_focused() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let preview = danmakuvoice::OfflinePreview::open().unwrap();
        let before = preview.snapshot_since(None).unwrap();
        let revision = before["config_revision"].as_u64().unwrap();
        let backup = runtime
            .block_on(preview.export_configuration_preview())
            .unwrap();
        for (english, width) in [(false, 320.), (true, 330.)] {
            let ctx = Context::default();
            let mut pane = BackupPane::default();
            let prepared = runtime
                .block_on(preview.prepare_restore(revision, backup.path()))
                .unwrap();
            pane.checking_restore();
            pane.finish_restore(RestoreReply::Prepared(Ok(Box::new(prepared))));
            let mut run = |target: &str, events| {
                input_frame(&ctx, &mut pane, target, true, events, english, width)
            };
            let first = run("cancel", vec![]);
            assert!(first.text.contains(if english {
                "rollback copy"
            } else {
                "回滚备份"
            }));
            assert!(first.id.is_some());
            assert_eq!(ctx.memory(|m| m.focused()), first.id);
            let tab = run("confirm", vec![key(egui::Key::Tab)]);
            assert!(tab.enabled && tab.restore.is_none());
            assert_eq!(ctx.memory(|m| m.focused()), tab.id);
            let cancel = run(
                "confirm",
                vec![key(egui::Key::Enter), key(egui::Key::Escape)],
            );
            assert!(cancel.restore.is_none());
            assert!(!pane.reviewing());
        }
        assert_eq!(
            preview.snapshot_since(None).unwrap()["config_revision"],
            before["config_revision"]
        );
    }

    #[test]
    fn cancelling_a_read_ignores_late_results_and_failed_pickers_replace_old_feedback() {
        let mut pane = BackupPane::default();
        pane.checking_restore();
        let ctx = Context::default();
        input_frame(
            &ctx,
            &mut pane,
            "cancel",
            false,
            vec![
                Event::Ime(egui::ImeEvent::Commit("星".into())),
                key(egui::Key::Escape),
            ],
            true,
            324.,
        );
        assert!(pane.reviewing());
        assert!(click(&mut pane, "cancel", false).restore.is_none());
        pane.finish_restore(RestoreReply::Prepared(Err(FIRST.into())));
        assert!(matches!(pane.restore, RestoreStatus::Idle));
        click(&mut pane, "legacy", true);
        pane.checking_restore();
        pane.finish_restore(RestoreReply::Prepared(Err(FIRST.into())));
        let failed = render(&mut pane);
        assert!(failed.text.contains("config.json"));
        assert!(!failed.text.contains(FIRST));
        pane.select_export(|| Err(SECOND.into()), |_| panic!("unexpected export"));
        let next = render(&mut pane);
        assert!(next.text.contains("No new backup"));
        assert!(!next.text.contains("config.json") && !next.text.contains(SECOND));
    }

    #[test]
    fn legacy_review_disables_busy_controls_and_unavailable_sound_files() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let preview = danmakuvoice::OfflinePreview::open().unwrap();
        let revision = preview.snapshot_since(None).unwrap()["config_revision"]
            .as_u64()
            .unwrap();
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("config.json");
        std::fs::write(&path, r#"{"BiliService":{"RoomId":42,"AudioClipDict":{"fixture":"private-relative-path.wav"}}}"#).unwrap();
        let prepared = runtime
            .block_on(preview.prepare_legacy_import(revision, &path))
            .unwrap();
        let mut pane = BackupPane::default();
        pane.checking_restore();
        pane.finish_restore(RestoreReply::Prepared(Ok(Box::new(prepared))));
        assert!(!click(&mut pane, "legacy-live", false).enabled);
        let ctx = Context::default();
        assert!(!frame(&ctx, &mut pane, "confirm", true, None).enabled);
        assert!(!click(&mut pane, "legacy-bindings", true).enabled);
        click(&mut pane, "legacy-rules", true);
        let sound = click(&mut pane, "legacy-preview-only-sound-0", true);
        assert!(!sound.enabled && !sound.text.contains("private-relative-path"));
        let RestoreStatus::Ready(prepared) = &mut pane.restore else {
            panic!("missing review")
        };
        let (_, options) = prepared.legacy_selection().unwrap();
        assert!(options.import_rules && !options.import_live_settings);
        assert!(options.selected_sound_ids.is_empty());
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
