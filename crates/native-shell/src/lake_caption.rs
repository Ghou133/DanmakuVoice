use danmakuvoice::{LiveEvent, NativeRoomFrame};
use eframe::egui::{self, Align2, Color32, FontFamily, FontId, Id};
use std::collections::VecDeque;

/// Keep only identities for this window. Enriching an emote or republishing
/// the playback clock for a previously shown event must not replay its letters.
#[derive(Default)]
pub struct Presentation {
    seen: VecDeque<Id>,
    current: Option<Id>,
    started: Option<f64>,
}

impl Presentation {
    pub fn settle(&mut self) {
        self.started = None;
    }
    pub fn observe(&mut self, identity: Option<Id>, animate: bool, now: f64) -> Option<f32> {
        if self.current != identity {
            self.current = identity;
            self.started = None;
            if let Some(key) = identity
                && !self.seen.contains(&key)
            {
                if self.seen.len() == 512 {
                    self.seen.pop_front();
                }
                self.seen.push_back(key);
                self.started = animate.then_some(now);
            }
        }
        if !animate {
            self.settle();
        }
        self.started.map(|at| (now - at).max(0.) as f32)
    }
}

pub fn identity(room: &NativeRoomFrame, e: &LiveEvent) -> Id {
    let scope = Id::new((&room.history.session_id, e.observed_at_ms));
    if let Some(id) = &e.platform_event_id {
        scope.with(id)
    } else {
        scope.with((
            std::mem::discriminant(&e.kind),
            e.user_id,
            &e.user_name,
            &e.message,
            &e.gift_name,
            e.quantity,
            e.price_yuan.to_bits(),
            &e.guard_name,
        ))
    }
}

pub fn byline(
    ui: &egui::Ui,
    layout: &danmaku_native_scene::Layout,
    galley: &egui::Galley,
    event: &LiveEvent,
    english: bool,
    muted: Color32,
) -> egui::Rect {
    let p = ui.painter();
    let top = layout.horizon_y - 16. - galley.size().y - 39.;
    let left = layout.caption_left + 2.;
    let avatar = egui::pos2(left + 13., top + 13.);
    let bg = crate::history::avatar_fallback_color(event.user_id, &event.user_name);
    danmaku_native_scene::lake_avatar(ui, avatar, 13., None, bg, 1.);
    let name = if event.user_name.is_empty() {
        if english { "Visitor" } else { "访客" }
    } else {
        &event.user_name
    };
    let compact = ui.max_rect().width() <= 780.;
    let gap = if compact { 7. } else { 10. };
    let mut job = egui::text::LayoutJob::simple_singleline(
        name.into(),
        FontId::proportional(if compact { 11. } else { 13. }),
        muted,
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(layout.caption_width * 0.55);
    let name = p.layout_job(job);
    let at = egui::pos2(left + 26. + gap, top + 15.5 - name.size().y / 2.);
    let end = at.x + name.size().x;
    p.galley(at, name, muted);
    let now = chrono::Utc::now().timestamp_millis();
    let recent = event.observed_at_ms != 0
        && u64::try_from(now)
            .ok()
            .and_then(|ms| ms.checked_sub(event.observed_at_ms))
            .is_some_and(|age| age < 60_000);
    let timestamp = if recent {
        Some("just now".to_owned())
    } else {
        crate::history::event_clock(ui, event.observed_at_ms)
    };
    let metadata = [crate::history::archive_price(event.price_yuan), timestamp]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("   ");
    p.text(
        egui::pos2(end + gap, top + 15.5),
        Align2::LEFT_CENTER,
        metadata,
        FontId::new(
            if compact { 13. } else { 15. },
            FontFamily::Name(crate::fonts::ITALIC.into()),
        ),
        muted,
    );
    egui::Rect::from_min_max(egui::pos2(left, top), egui::pos2(end, top + 31.))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repeated_and_restored_events_do_not_restart() {
        let mut p = Presentation::default();
        let a = Some(Id::new("a"));
        let b = Some(Id::new("b"));
        assert_eq!(p.observe(a, true, 0.), Some(0.));
        assert_eq!(p.observe(a, true, 1.), Some(1.));
        assert_eq!(p.observe(b, true, 2.), Some(0.));
        assert_eq!(p.observe(a, true, 3.), None);
        assert_eq!(p.observe(b, false, 4.), None);
        assert_eq!(p.observe(b, true, 5.), None);
    }
}
