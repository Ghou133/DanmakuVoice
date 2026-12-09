use danmakuvoice::{HistoryItem, LiveEvent, NativeRoomFrame};
use eframe::egui;

pub(crate) fn same_event(left: &LiveEvent, right: &LiveEvent) -> bool {
    left.room_id == right.room_id
        && if left.platform_event_id.is_some() || right.platform_event_id.is_some() {
            left.platform_event_id == right.platform_event_id
        } else {
            left.observed_at_ms == right.observed_at_ms
                && left.user_id == right.user_id
                && left.kind == right.kind
                && left.user_name == right.user_name
                && left.message == right.message
                && left.gift_name == right.gift_name
                && left.quantity == right.quantity
                && left.price_yuan == right.price_yuan
                && left.guard_name == right.guard_name
        }
}

fn rows<'a>(
    items: &'a [HistoryItem],
    featured: Option<&LiveEvent>,
) -> impl Iterator<Item = &'a HistoryItem> {
    let skip =
        featured.and_then(|event| items.iter().position(|item| same_event(&item.event, event)));
    items
        .iter()
        .enumerate()
        .filter(move |(index, _)| Some(*index) != skip)
        .take(3)
        .map(|(_, item)| item)
}

pub(crate) struct Layout {
    water: egui::Rect,
    first: egui::Rect,
    dock: egui::Rect,
}

pub(crate) fn footer_width(width: f32) -> f32 {
    if width <= 780. { width * 0.42 } else { 400. }
}

impl Layout {
    pub(crate) fn new(surface: egui::Rect, horizon: f32, dock: egui::Rect) -> Self {
        let width = surface.width();
        let left = width * 96. / 1040.;
        let foot = footer_width(width);
        Self {
            water: egui::Rect::from_min_max(egui::pos2(surface.left(), horizon), surface.max),
            first: egui::Rect::from_min_size(
                egui::pos2(
                    surface.left() + left,
                    horizon + surface.height() * 124. / 740.,
                ),
                egui::vec2((width - 2. * left - foot - 44.).clamp(0., 400.), 25.5),
            ),
            dock,
        }
    }
}

pub(crate) fn show<'a>(
    ui: &mut egui::Ui,
    layout: Layout,
    room: &'a NativeRoomFrame,
    english: bool,
    ink: egui::Color32,
) -> Option<Option<&'a HistoryItem>> {
    render(
        ui,
        layout,
        &room.history.session_id,
        rows(&room.recent_history, room.featured()),
        english,
        ink,
    )
}

fn render<'a>(
    ui: &mut egui::Ui,
    layout: Layout,
    session: &str,
    entries: impl Iterator<Item = &'a HistoryItem>,
    english: bool,
    ink: egui::Color32,
) -> Option<Option<&'a HistoryItem>> {
    let focused = ui.memory(|memory| memory.focused());
    if focused.is_some_and(|id| egui::TextEdit::load_state(ui.ctx(), id).is_some())
        || ui.input(|input| {
            input
                .events
                .iter()
                .any(|event| matches!(event, egui::Event::Ime(_)))
        })
    {
        return None;
    }
    let hovered = ui
        .ctx()
        .pointer_hover_pos()
        .is_some_and(|pos| layout.water.contains(pos) && !layout.dock.contains(pos));
    let mut buttons = Vec::new();
    let mut origin = layout.first.min;
    for (item, size) in entries.zip([17., 15.5, 14.]) {
        let bounds =
            egui::Rect::from_min_size(origin, egui::vec2(layout.first.width(), size * 1.5));
        origin += egui::vec2(10., bounds.height() + 9.);
        let id = ui.id().with(("lake-peek", session, item.sequence));
        let response = ui.interact(
            bounds.intersect(layout.water),
            id,
            if hovered || ui.memory(|m| m.has_focus(id)) {
                egui::Sense::click()
            } else {
                egui::Sense::focusable_noninteractive()
            },
        );
        let body = crate::history::lake_event_text(&item.event, english);
        let label = format!("{} · {}", item.event.user_name, body);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label));
        buttons.push((response, body, size, item));
    }
    if buttons.is_empty() || !(hovered || buttons.iter().any(|(response, ..)| response.has_focus()))
    {
        return None;
    }
    for (response, body, size, item) in buttons {
        let bounds = response.rect;
        let avatar = bounds.left_center() + egui::vec2(10., 0.);
        ui.painter().circle_filled(
            avatar,
            10.,
            crate::history::avatar_fallback_color(item.event.user_id, &item.event.user_name),
        );
        ui.painter().with_clip_rect(bounds).text(
            bounds.left_center() + egui::vec2(30., 0.),
            egui::Align2::LEFT_CENTER,
            body,
            egui::FontId::proportional(size),
            ink,
        );
        if response.clicked() {
            return Some(Some(item));
        }
    }
    Some(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn water_hover_leave_and_select_second_row() {
        let items: Vec<_> = (1..=4)
            .rev()
            .map(|sequence| HistoryItem {
                sequence,
                event: LiveEvent::danmaku(1, Some(sequence), "same", "same"),
            })
            .collect();
        let ctx = egui::Context::default();
        let surface = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1040., 740.));
        let dock = egui::Rect::from_min_size(egui::pos2(700., 600.), egui::vec2(200., 60.));
        let frame = |events| {
            let mut state = None;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    screen_rect: Some(surface),
                    ..Default::default()
                },
                |ui| {
                    state = render(
                        ui,
                        Layout::new(surface, 476., dock),
                        "memory",
                        rows(&items, Some(&items[0].event)),
                        false,
                        egui::Color32::WHITE,
                    )
                    .map(|row| row.map(|item| item.sequence));
                },
            );
            output.textures_delta.clear();
            state
        };
        let pos = egui::pos2(107., 645.);
        assert_eq!(frame(vec![]), None);
        for (point, result) in [
            (egui::pos2(2., 475.), None),
            (egui::pos2(2., 477.), Some(None)),
            (dock.center(), None),
        ] {
            assert_eq!(frame(vec![egui::Event::PointerMoved(point)]), result);
        }
        assert_eq!(frame(vec![egui::Event::PointerMoved(pos)]), Some(None));
        for _ in 0..120 {
            assert_eq!(frame(vec![]), Some(None));
        }
        assert_eq!(
            frame(vec![egui::Event::Ime(egui::ImeEvent::Commit("星".into()))]),
            None
        );
        assert_eq!(frame(vec![egui::Event::PointerGone]), None);
        frame(vec![egui::Event::PointerMoved(pos)]);
        for _ in 0..120 {
            assert_eq!(frame(vec![]), Some(None));
        }
        let click = |pressed| egui::Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: egui::Modifiers::NONE,
        };
        assert_eq!(frame(vec![click(true)]), Some(None));
        assert_eq!(frame(vec![click(false)]), Some(Some(2)));
    }

    #[test]
    fn focused_editor_leaves_overlapping_control_clickable() {
        let ctx = egui::Context::default();
        let surface = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1040., 740.));
        let item = HistoryItem {
            sequence: 7,
            event: LiveEvent::danmaku(1, Some(1), "viewer", "message"),
        };
        let point = egui::pos2(126., 611.);
        let mut draft = String::new();
        let mut clicked = false;
        for pressed in [None, None, Some(true), None, Some(false)] {
            let mut events = vec![egui::Event::PointerMoved(point)];
            if let Some(pressed) = pressed {
                events.push(egui::Event::PointerButton {
                    pos: point,
                    pressed,
                    button: egui::PointerButton::Primary,
                    modifiers: egui::Modifiers::NONE,
                });
            }
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    screen_rect: Some(surface),
                    ..Default::default()
                },
                |ui| {
                    let layout = Layout::new(surface, 476., egui::Rect::NOTHING);
                    let response =
                        ui.interact(layout.first, ui.id().with("underlay"), egui::Sense::click());
                    clicked |= response.clicked();
                    ui.text_edit_singleline(&mut draft).request_focus();
                    assert!(
                        render(
                            ui,
                            layout,
                            "memory",
                            std::iter::once(&item),
                            false,
                            egui::Color32::WHITE
                        )
                        .is_none()
                    );
                },
            );
            output.textures_delta.clear();
        }
        assert!(clicked);
    }
    #[test]
    fn excludes_featured_not_necessarily_latest() {
        let items: Vec<_> = (1..=5)
            .rev()
            .map(|sequence| HistoryItem {
                sequence,
                event: LiveEvent::danmaku(1, Some(sequence), "same", "same"),
            })
            .collect();
        let result: Vec<_> = rows(&items, Some(&items[1].event))
            .map(|item| item.sequence)
            .collect();
        assert_eq!(result, [5, 3, 2]);
    }
}
