//! Compilation-gated, deterministic QA scene. No account, IPC or engine calls.
use eframe::egui::{Color32, FontFamily, Rect, Ui, UiBuilder};
const ROWS: [(&str, &str, &str); 4] = [
    ("预览甲", "湖面映着一轮月亮。", "20:00:03"),
    ("预览乙", "晨雾就要升起来了。", "20:00:02"),
    ("预览丙", "Testing the lake reflection.", "20:00:01"),
    ("预览丁", "你好，水月。", "20:00:00"),
];
pub fn count() -> u64 {
    ROWS.len() as u64
}
pub fn line(sec: f64) -> (&'static str, f32) {
    let t = sec.max(0.);
    (
        ROWS[(t as usize / 4) % ROWS.len()].1,
        ((t % 4.) / 4.) as f32,
    )
}
pub fn history(ui: &mut Ui, window: Rect, night: bool) {
    let mut list = ui.new_child(
        UiBuilder::new()
            .id_salt("qa-history")
            .max_rect(danmaku_native_scene::history_list_rect(window)),
    );
    for (i, (name, body, time)) in ROWS.iter().enumerate() {
        let row = danmaku_native_scene::HistoryEntry {
            viewer: name,
            body,
            timestamp: time,
            avatar: None,
            fallback_color: Color32::from_rgb(195, 177, 214),
            gold: false,
        };
        danmaku_native_scene::history_entry(
            &mut list,
            &row,
            i,
            night,
            FontFamily::Name(crate::fonts::DISPLAY.into()),
        );
    }
}
