use danmakuvoice::preview_models::{ModelIssueKind, ModelScan};
use eframe::egui;

pub enum Action {
    Pick(danmakuvoice::preview_models::ModelPair),
    Refresh,
    Back,
}

pub fn show(
    ui: &mut egui::Ui,
    result: Option<&(u64, Result<ModelScan, String>)>,
    revision: u64,
    english: bool,
    enabled: bool,
) -> Option<Action> {
    let tr = |zh, en| if english { en } else { zh };
    let mut action = None;
    ui.horizontal_wrapped(|ui| {
        if ui.button(tr("返回声音列表", "Back to voices")).clicked() {
            action = Some(Action::Back);
        }
        if ui
            .add_enabled(enabled, egui::Button::new(tr("重新查找", "Refresh models")))
            .clicked()
        {
            action = Some(Action::Refresh);
        }
    });
    match result {
        None => {
            ui.spinner();
        }
        Some((ticket, _)) if *ticket != revision => {
            ui.label(tr(
                "服务设置已更新，请重新查找",
                "Service settings changed. Refresh the list.",
            ));
        }
        Some((_, Err(error))) => {
            ui.label(error);
        }
        Some((_, Ok(scan))) => {
            if scan.pairs.is_empty() {
                ui.label(tr(
                    "安装目录里还没找到成对的模型。",
                    "No paired models found in the selected folder.",
                ));
            }
            let h = ui.spacing().interact_size.y;
            egui::ScrollArea::vertical()
                .max_height(
                    (ui.available_height()
                        - ui.spacing().interact_size.y
                        - ui.spacing().item_spacing.y)
                        .max(0.),
                )
                .show_rows(ui, h, scan.pairs.len() + scan.issues.len(), |ui, range| {
                    for i in range {
                        if let Some(pair) = scan.pairs.get(i) {
                            if ui
                                .push_id((&pair.gpt_path, &pair.sovits_path), |ui| {
                                    ui.add_enabled(
                                        enabled,
                                        egui::Button::new(pair.label()).truncate(),
                                    )
                                    .on_hover_text(format!(
                                        "{}\n{}",
                                        pair.gpt_path.display(),
                                        pair.sovits_path.display()
                                    ))
                                })
                                .inner
                                .clicked()
                            {
                                action = Some(Action::Pick(pair.clone()));
                            }
                        } else {
                            let issue = &scan.issues[i - scan.pairs.len()];
                            let reason = match issue.kind {
                                ModelIssueKind::MissingSovits => {
                                    tr("缺少配对模型", "Missing SoVITS weights")
                                }
                                ModelIssueKind::AmbiguousSovits => {
                                    tr("多个候选模型", "Ambiguous SoVITS weights")
                                }
                                ModelIssueKind::UnpairedSovits => {
                                    tr("未配对", "Unpaired SoVITS weights")
                                }
                            };
                            let name = issue.path.file_name().unwrap_or_default().to_string_lossy();
                            ui.add(
                                egui::Label::new(format!("{reason} · {name} · {}", issue.version))
                                    .truncate(),
                            )
                            .on_hover_ui(|ui| {
                                ui.label(issue.path.display().to_string());
                                for path in &issue.candidates {
                                    ui.label(path.display().to_string());
                                }
                            });
                        }
                    }
                });
        }
    }
    action
}
