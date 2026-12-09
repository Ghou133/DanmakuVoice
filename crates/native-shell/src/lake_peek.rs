use danmakuvoice::{HistoryItem, LiveEvent, NativeRoomFrame};
use eframe::egui;

fn same_event(left: &LiveEvent, right: &LiveEvent) -> bool {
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

pub(crate) fn show<'a>(
    ui: &mut egui::Ui,
    water: egui::Rect,
    first: egui::Rect,
    dock: egui::Rect,
    room: &'a NativeRoomFrame,
    english: bool,
    ink: egui::Color32,
) -> Option<Option<&'a HistoryItem>> {
    render(
        ui,
        water,
        first,
        dock,
        &room.history.session_id,
        rows(&room.recent_history, room.featured()),
        english,
        ink,
    )
}

fn render<'a>(
    ui: &mut egui::Ui,
    water: egui::Rect,
    first: egui::Rect,
    dock: egui::Rect,
    session: &str,
    entries: impl Iterator<Item = &'a HistoryItem>,
    english: bool,
    ink: egui::Color32,
) -> Option<Option<&'a HistoryItem>> {
    let focused = ui.memory(|memory| memory.focused());
    if focused.is_some_and(|id| egui::TextEdit::load_state(ui.ctx(), id).is_some())
        || ui.input(|input| input.events.iter().any(|event| matches!(event, egui::Event::Ime(_))))
    {
        return None;
    }
    let hovered = ui
        .ctx()
        .pointer_hover_pos()
        .is_some_and(|pos| water.contains(pos) && !dock.contains(pos));
    let mut buttons = Vec::new();
    for (index, item) in entries.enumerate() {
        let bounds = first.translate(egui::vec2(index as f32 * 8., first.height() * index as f32));
        let id = ui.id().with(("lake-peek", session, item.sequence));
        let response = ui.interact(bounds, id, egui::Sense::click());
        let label = format!(
            "{} · {}",
            item.event.user_name,
            crate::history::lake_event_text(&item.event, english)
        );
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &label));
        buttons.push((response, label, item));
    }
    if buttons.is_empty()
        || !(hovered || buttons.iter().any(|(response, _, _)| response.has_focus()))
    {
        return None;
    }
    for (response, label, item) in buttons {
        let bounds = response.rect;
        let avatar = bounds.left_center() + egui::vec2(10., 0.);
        ui.painter().circle_filled(
            avatar,
            9.,
            crate::history::avatar_fallback_color(item.event.user_id, &item.event.user_name),
        );
        ui.painter().with_clip_rect(bounds).text(
            bounds.left_center() + egui::vec2(25., 0.),
            egui::Align2::LEFT_CENTER,
            label,
            egui::FontId::proportional(16.),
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
        let water = egui::Rect::from_min_max(egui::pos2(0., 100.), egui::pos2(400., 300.));
        let first = egui::Rect::from_min_size(egui::pos2(20., 150.), egui::vec2(220., 24.));
        let frame = |events| {
            let mut state = None;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    screen_rect: Some(egui::Rect::from_min_max(egui::Pos2::ZERO, water.max)),
                    ..Default::default()
                },
                |ui| {
                    state = render(
                        ui,
                        water,
                        first,
                        egui::Rect::NOTHING,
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
        let pos = egui::pos2(70., 184.);
        assert_eq!(frame(vec![]), None);
        assert_eq!(frame(vec![egui::Event::PointerMoved(pos)]), Some(None));
        assert_eq!(frame(vec![]), Some(None));
        assert_eq!(frame(vec![egui::Event::Ime(egui::ImeEvent::Commit("星".into()))]), None);
        assert_eq!(frame(vec![egui::Event::PointerGone]), None);
        frame(vec![egui::Event::PointerMoved(pos)]);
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
