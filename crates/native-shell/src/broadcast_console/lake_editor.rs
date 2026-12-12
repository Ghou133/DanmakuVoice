use super::{ConsoleAction, ConsoleScope, ConsoleView, egui};

#[derive(Clone, Copy)]
pub(crate) enum ConsoleHost {
    Settings,
    Lake,
}

pub(crate) struct LakeEditor {
    scope: ConsoleScope,
    title: String,
    area: u64,
    focus_title: bool,
    composing: bool,
    submitted: Option<(String, u64)>,
    error: String,
}

impl LakeEditor {
    pub(crate) fn new(view: &ConsoleView) -> Self {
        Self {
            scope: view.scope,
            title: view.title.clone(),
            area: view.area,
            focus_title: true,
            composing: false,
            submitted: None,
            error: String::new(),
        }
    }

    pub(crate) fn matches(&self, view: &ConsoleView) -> bool {
        self.scope == view.scope
    }

    /// Return true only when this particular editor should be dismissed.
    pub(crate) fn settle(
        &mut self,
        scope: ConsoleScope,
        view: &ConsoleView,
        result: Result<(), String>,
    ) -> bool {
        if self.scope != scope {
            return false;
        }
        if !scope.same_account_room(view.scope)
            || scope.room.is_some() && scope.room != view.scope.room
        {
            return true;
        }
        match result {
            Err(error) => self.error = error,
            Ok(()) if scope.room.is_none() => *self = Self::new(view),
            Ok(()) => {
                return self
                    .submitted
                    .take()
                    .is_some_and(|(title, area)| title == self.title && area == self.area);
            }
        }
        self.submitted = None;
        false
    }

    fn valid(&self, view: &ConsoleView) -> bool {
        !self.title.trim().is_empty()
            && self.title.chars().count() <= 40
            && !self.title.chars().any(char::is_control)
            && self.area > 0
            && view.group(self.area).is_some()
    }

    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        view: &ConsoleView,
        enabled: bool,
        english: bool,
    ) -> (bool, Option<ConsoleAction>) {
        let tr = |zh, en| if english { en } else { zh };
        let popup = egui::Popup::is_any_open(ui.ctx());
        let mut close = false;
        let mut action = None;
        if self.scope.room.is_none() {
            ui.horizontal(|ui| {
                ui.label(if self.error.is_empty() {
                    tr("正在读取本人直播间…", "Loading your room…")
                } else {
                    &self.error
                });
                if enabled && ui.button(tr("重试", "Retry")).clicked() {
                    self.error.clear();
                    action = Some(ConsoleAction::Refresh);
                }
                close = ui.button(tr("取消", "Cancel")).clicked();
            });
        } else {
            let field_width = (ui.available_width() - 135.).max(90.);
            let top = ui.cursor().min;
            ui.horizontal(|ui| {
                view.categories(ui, &mut self.area, english, true);
            });
            ui.add_space(8.);
            ui.horizontal(|ui| {
                let title_id = ui.id().with("title");
                if self.focus_title {
                    ui.data_mut(|d| d.remove::<egui::text_edit::TextEditState>(title_id));
                }
                let size = if ui.ctx().content_rect().width() <= 820. {
                    36.
                } else {
                    48.
                };
                let font =
                    egui::FontId::new(size, egui::FontFamily::Name(crate::fonts::BOLD.into()));
                let field = ui.add(crate::pacing::text(
                    egui::TextEdit::singleline(&mut self.title)
                        .id(title_id)
                        .font(font)
                        .frame(egui::Frame::NONE)
                        .char_limit(40)
                        .desired_width(field_width)
                        .hint_text(tr("直播标题", "Broadcast title"))
                        .return_key(None),
                ));
                ui.painter().text(
                    top + egui::vec2(field_width, 10.),
                    egui::Align2::RIGHT_CENTER,
                    format!("{} / 40", self.title.chars().count()),
                    egui::FontId::new(16., egui::FontFamily::Name(crate::fonts::NUMERAL.into())),
                    ui.visuals().weak_text_color(),
                );
                let opening = std::mem::take(&mut self.focus_title);
                if opening {
                    field.request_focus();
                }
                ui.painter().hline(
                    field.rect.x_range(),
                    field.rect.bottom(),
                    (1., ui.visuals().selection.stroke.color),
                );
                let ime = crate::rule_toggles::ime_state(ui, &field, &mut self.composing);
                if !field.has_focus() {
                    self.composing = false;
                }
                let ready = enabled && !ime && !self.composing && self.valid(view);
                let enter = !opening && field.has_focus() && !popup && enter_pressed(ui);
                close = ui
                    .add(egui::Button::new(tr("取消", "Cancel")).frame(false))
                    .clicked();
                let ink = ui.visuals().text_color();
                let on_ink = if ui.visuals().dark_mode {
                    egui::Color32::from_rgb(42, 35, 64)
                } else {
                    egui::Color32::WHITE
                };
                let done = egui::Button::new(egui::RichText::new(tr("好了", "Done")).color(on_ink))
                    .min_size(egui::vec2(64., 32.))
                    .corner_radius(16)
                    .fill(ink);
                if ui.add_enabled(ready, done).clicked() || ready && enter {
                    if self.title.trim() == view.title && self.area == view.area {
                        close = true;
                    } else {
                        self.error.clear();
                        self.submitted = Some((self.title.clone(), self.area));
                        action = Some(ConsoleAction::Update {
                            title: self.title.trim().to_owned(),
                            area: self.area,
                        });
                    }
                }
            });
            if !self.valid(view) && !self.composing {
                ui.label(tr(
                    "请填写 1 到 40 字的标题，并选择直播子分区。",
                    "Enter a title of 1–40 characters and select a subcategory.",
                ));
            } else if !self.error.is_empty() {
                ui.label(&self.error);
            }
        }
        if !popup
            && !self.composing
            && !ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Ime(_))))
        {
            close |= ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        }
        (close, action)
    }
}

fn enter_pressed(ui: &egui::Ui) -> bool {
    ui.input(|input| {
        input.events.iter().any(|event| {
            matches!(event, egui::Event::Key {
                key: egui::Key::Enter,
                pressed: true,
                repeat: false,
                modifiers,
                ..
            } if modifiers.is_none())
        })
    })
}

pub(crate) fn edit_gesture(ui: &mut egui::Ui, bounds: egui::Rect, id: &str, english: bool) -> bool {
    let label = if english {
        "Edit stream title and category"
    } else {
        "修改直播标题和分区"
    };
    let response = ui
        .interact(bounds, ui.id().with(id), egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(label);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    if response.hovered() || response.has_focus() {
        ui.painter().hline(
            bounds.x_range(),
            bounds.bottom(),
            (1., ui.visuals().weak_text_color()),
        );
    }
    response.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_pasted_text_and_current_category_membership() {
        let mut view = ConsoleView {
            title: "Lake".into(),
            area: 7,
            areas: vec![super::super::AreaGroup {
                name: "Music".into(),
                children: vec![(7, "Piano".into())],
            }],
            ..Default::default()
        };
        let mut editor = LakeEditor::new(&view);
        for title in [
            "  ".to_owned(),
            "line\u{7}break".to_owned(),
            "星".repeat(41),
        ] {
            editor.title = title;
            assert!(!editor.valid(&view));
        }
        editor.title = "星".repeat(40);
        assert!(editor.valid(&view));
        view.areas.clear();
        assert!(!editor.valid(&view));
    }
}
