//! The prepared snapshot remains the only source of a confirmation.
//! Drawing a review never opens the selected file or any referenced sound.
use super::{Ink, PreparedRestore, Response, Ui, Witness, action, secondary, settings_ui};
use danmakuvoice::preview_restore::RestoreSummary;
use eframe::egui::{self, Align2, FontId, Sense, Stroke, vec2};

pub(super) struct Decision {
    pub confirm: bool,
    pub cancel: bool,
}

pub(super) fn show(
    ui: &mut Ui,
    prepared: &mut PreparedRestore,
    english: bool,
    enabled: bool,
    initial: bool,
    witness: Witness<'_>,
) -> Decision {
    let tr = |zh, en| if english { en } else { zh };
    let ink = Ink::new(ui);
    let backup = prepared.summary();
    let ready = if let Some(summary) = backup {
        totals(ui, summary, english);
        ui.label(tr(
            "恢复会替换本档案的播报规则和直播设置，更新匹配的连接、声音与绑定。其他声音会保留。",
            "Restoring replaces speech rules and live settings. Matching connections, voices and bindings are updated. Other voices stay.",
        ));
        true
    } else {
        legacy(ui, prepared, english, enabled, initial, witness)
    };
    ui.add_space(2.);
    settings_ui::hint(
        ui,
        tr(
            "确认后先创建回滚备份，不导入登录信息或密钥。取消不会更改当前配置。",
            "A rollback copy is saved first. Sign-in data and keys are never imported. Cancel to keep your settings.",
        ),
    );
    ui.add_space(4.);
    ui.horizontal_wrapped(|ui| {
        // Tab can advance from the safe default to the explicit confirmation.
        let cancel = cancel(ui, english, initial && backup.is_some(), witness);
        let confirm = action(
            ui,
            ink.primary(tr("确认恢复", "Confirm restore")),
            enabled && ready,
            "confirm",
            witness,
        )
        .clicked();
        Decision { cancel, confirm }
    })
    .inner
}

pub(super) fn cancel(ui: &mut Ui, english: bool, initial: bool, witness: Witness<'_>) -> bool {
    let label = if english {
        "Cancel restore"
    } else {
        "取消恢复"
    };
    let r = action(
        ui,
        secondary(label, Ink::new(ui).text),
        true,
        "cancel",
        witness,
    );
    if initial {
        r.request_focus();
    }
    r.clicked()
}

fn totals(ui: &mut Ui, summary: RestoreSummary, english: bool) {
    let tr = |zh, en| if english { en } else { zh };
    let ink = Ink::new(ui);
    let items = [
        (format!("v{}", summary.format), tr("备份", "Backup")),
        (summary.connections.to_string(), tr("连接", "Connections")),
        (summary.presets.to_string(), tr("声音", "Voices")),
        (summary.bindings.to_string(), tr("绑定", "Bindings")),
    ];
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 66.), Sense::hover());
    response.widget_info(|| {
        let label = items
            .iter()
            .map(|(value, name)| format!("{name} {value}"))
            .collect::<Vec<_>>()
            .join(" · ");
        egui::WidgetInfo::labeled(egui::WidgetType::Label, ui.is_enabled(), label)
    });
    let p = ui.painter();
    let col = rect.width() / 4.;
    for (i, (value, name)) in items.into_iter().enumerate() {
        let c = rect.left_top() + vec2(col * (i as f32 + 0.5), 21.);
        if i != 0 {
            let x = c.x - col * 0.5;
            p.line_segment(
                [egui::pos2(x, c.y - 7.), egui::pos2(x, c.y + 25.)],
                Stroke::new(1., ink.line),
            );
        }
        p.text(
            c,
            Align2::CENTER_CENTER,
            value,
            FontId::proportional(20.),
            ink.accent,
        );
        p.text(
            c + vec2(0., 22.),
            Align2::CENTER_CENTER,
            name,
            FontId::proportional(12.),
            ink.secondary,
        );
    }
    p.line_segment(
        [rect.left_bottom(), rect.right_bottom()],
        Stroke::new(1., ink.line),
    );
}

fn legacy(
    ui: &mut Ui,
    prepared: &mut PreparedRestore,
    english: bool,
    enabled: bool,
    initial: bool,
    witness: Witness<'_>,
) -> bool {
    let tr = |zh, en| if english { en } else { zh };
    let ink = Ink::new(ui);
    let (rules, live) = prepared.existing_settings();
    let mut changes = rules
        .iter()
        .map(|key| match key.as_str() {
            "events" => tr("消息筛选", "Message filters"),
            "templates" => tr("播报文案", "Speech templates"),
            "user_words" => tr("昵称读法", "Name readings"),
            "viewer_readings" => tr("观众读法", "Viewer readings"),
            "message_words" => tr("词语读法", "Word readings"),
            "emote_words" => tr("表情读法", "Emote readings"),
            "sounds" => tr("关键词音效", "Keyword sounds"),
            "preferred_presets" => tr("常用声音", "Preferred voices"),
            "default_preset_id" | "default_preset_explicitly_cleared" => {
                tr("默认声音", "Default voice")
            }
            _ => tr("播报规则", "Speech rules"),
        })
        .collect::<Vec<_>>();
    changes.dedup();
    let live = live.map(|s| {
        s.replace("true", tr("开", "on"))
            .replace("false", tr("关", "off"))
    });
    let Some((review, options)) = prepared.legacy_selection() else {
        return false;
    };
    let room = review
        .room_id
        .map_or_else(|| "—".to_owned(), |v| v.to_string());
    let connections = review.provider_settings.len();
    let bindings = review.voice_bindings.len();
    ui.label(
        egui::RichText::new(tr(
            "旧版配置 · 只导入勾选项",
            "Legacy settings · Only checked items will be imported",
        ))
        .color(ink.accent),
    );
    settings_ui::hint(
        ui,
        &format!(
            "{} {room} · {} {connections} · {} {bindings}",
            tr("房间", "Room"),
            tr("连接", "Connections"),
            tr("绑定", "Bindings")
        ),
    );

    let width = (ui.available_width() - ui.spacing().item_spacing.x) * 0.5;
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            vec2(width, 32.),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                ui.set_min_width(width);
                let live = choice(
                    ui,
                    &mut options.import_live_settings,
                    tr("直播设置", "Live settings"),
                    enabled,
                    "legacy-live",
                    witness,
                );
                if initial && enabled {
                    live.request_focus();
                }
            },
        );
        choice(
            ui,
            &mut options.import_rules,
            tr("播报规则", "Rules"),
            enabled,
            "legacy-rules",
            witness,
        );
    });
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            vec2(width, 32.),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                ui.set_min_width(width);
                choice(
                    ui,
                    &mut options.import_connections,
                    tr("服务连接", "Connections"),
                    enabled && connections > 0,
                    "legacy-connections",
                    witness,
                );
            },
        );
        if !options.import_connections {
            options.import_pending_bindings = false;
        }
        choice(
            ui,
            &mut options.import_pending_bindings,
            tr("待确认绑定", "Pending bindings"),
            enabled && bindings > 0 && options.import_connections,
            "legacy-bindings",
            witness,
        );
    });
    if bindings > 0 {
        settings_ui::hint(
            ui,
            tr(
                "绑定需同时导入对应连接，之后还需核对观众身份。",
                "Bindings need matching connections and a later viewer ID check.",
            ),
        );
    }
    if options.import_rules && !review.sounds.is_empty() {
        settings_ui::hint(
            ui,
            tr(
                "只复制勾选的音效，灰色项不可用。",
                "Only checked sounds are copied. Dimmed sounds are unavailable.",
            ),
        );
        egui::ScrollArea::vertical()
            .id_salt("legacy-sounds")
            .max_height(106.)
            .show(ui, |ui| {
                for sound in &review.sounds {
                    let id = &sound.preview_asset_id;
                    let mut checked = options.selected_sound_ids.contains(id);
                    let available = sound.source_sha256.is_some() && sound.source_bytes.is_some();
                    if choice(
                        ui,
                        &mut checked,
                        &sound.trigger,
                        enabled && available,
                        id,
                        witness,
                    )
                    .changed()
                    {
                        if checked {
                            options.selected_sound_ids.push(id.clone());
                        } else {
                            options.selected_sound_ids.retain(|other| other != id);
                        }
                    }
                }
            });
    } else {
        options.selected_sound_ids.clear();
    }
    let selected = options.import_live_settings
        || options.import_rules
        || options.import_connections
        || options.import_pending_bindings;
    let rules_conflict = options.import_rules && !changes.is_empty();
    if rules_conflict {
        let fields = changes.join(tr("、", ", "));
        settings_ui::hint(
            ui,
            &format!(
                "{} · {fields}",
                tr("现有规则差异", "Existing rule differences")
            ),
        );
        choice(
            ui,
            &mut options.replace_existing_rules,
            tr("覆盖现有规则", "Replace existing rules"),
            enabled,
            "replace-rules",
            witness,
        );
    } else {
        options.replace_existing_rules = false;
    }
    let live_conflict = options.import_live_settings && live.is_some();
    if let Some(diff) = live.filter(|_| options.import_live_settings) {
        settings_ui::hint(
            ui,
            &format!(
                "{} · {diff}",
                tr("房间与礼物连送", "Room and gift grouping")
            ),
        );
        choice(
            ui,
            &mut options.replace_existing_live_settings,
            tr("覆盖现有直播设置", "Replace existing live settings"),
            enabled,
            "replace-live",
            witness,
        );
    } else {
        options.replace_existing_live_settings = false;
        if options.import_live_settings {
            let gift = &review.gift_merge;
            let state = if gift.enabled {
                tr("开", "On")
            } else {
                tr("关", "Off")
            };
            settings_ui::hint(
                ui,
                &format!(
                    "{} · {state} ({}/{}/{} s)",
                    tr("礼物连送", "Gift grouping"),
                    gift.initial_seconds,
                    gift.increment_seconds,
                    gift.maximum_seconds
                ),
            );
        }
    }
    let accepted = (!rules_conflict || options.replace_existing_rules)
        && (!live_conflict || options.replace_existing_live_settings);
    if !selected {
        settings_ui::hint(
            ui,
            tr(
                "请先选择要导入的项目。",
                "Select at least one item to continue.",
            ),
        );
    } else if !accepted {
        ui.colored_label(
            ink.rose,
            tr(
                "请确认覆盖，或取消勾选对应项目。",
                "Confirm replacement or uncheck the affected items.",
            ),
        );
    }
    selected && accepted
}

fn choice(
    ui: &mut Ui,
    checked: &mut bool,
    label: &str,
    enabled: bool,
    id: &str,
    witness: Witness<'_>,
) -> Response {
    let r = ui
        .push_id(id, |ui| {
            ui.add_enabled_ui(enabled, |ui| settings_ui::check(ui, checked, label))
                .inner
        })
        .inner;
    if r.gained_focus() {
        r.scroll_to_me(None);
    }
    witness(id, &r);
    r
}
