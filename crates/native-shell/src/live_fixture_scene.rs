//! Projection of one authoritative archive page for the opt-in QA lake.
//! The scene cannot create an event, track a reading job, fetch an avatar, or
//! mutate the engine. Initially it previews the newest bounded page only.
use danmaku_native_scene::{HistoryEntry, Layout, Scene, history_entry, history_list_rect};
use danmakuvoice::{EventKind, HistoryItem, HistoryPage};
use eframe::egui::{self, Color32, FontFamily, Painter, Rect, Ui};

const MAX_DRAW_ROWS: usize = 64;

#[derive(Clone, Copy)]
pub struct Caption<'a> {
    /// Archive identity for this presentation, never a playback job ID.
    pub key: (&'a str, u64),
    pub text: &'a str,
}

pub struct Projection<'a> {
    session: &'a str,
    pub total: u64,
    pub caption: Option<Caption<'a>>,
    pub rows: &'a [HistoryItem],
}

impl<'a> Projection<'a> {
    /// Trust the order and statistics of this single engine archive page.
    /// Do not derive a count from its length or sort by wall-clock timestamp.
    pub fn from_page(page: &'a HistoryPage) -> Self {
        let session = page.stats.session_id.as_str();
        let rows = &page.items[..page.items.len().min(MAX_DRAW_ROWS)];
        let caption = rows.first().and_then(|item| {
            (!item.event.message.trim().is_empty()).then_some(Caption {
                key: (session, item.sequence),
                text: &item.event.message,
            })
        });
        Self {
            caption,
            session,
            total: page.stats.messages,
            rows,
        }
    }
}

pub fn paint_caption(
    painter: &Painter,
    layout: &Layout,
    scene: Scene,
    window_width: f32,
    caption: Caption<'_>,
) {
    debug_assert!(
        !caption.key.0.is_empty() && caption.key.1 > 0,
        "caption must come from a real archive row"
    );
    let galley = danmaku_native_scene::layout_caption(
        painter,
        caption.text,
        window_width,
        layout.caption_width,
        FontFamily::Name(crate::fonts::BOLD.into()),
    );
    // An archive sequence is not a job and a display-only fixture has no
    // audio clock. Render the complete phrase and do not restart an entrance
    // animation when a previously observed page gets painted again.
    danmaku_native_scene::paint_caption(painter, layout, scene, &galley, None, None);
}

pub fn paint_history(ui: &mut Ui, window: Rect, night: bool, projection: &Projection<'_>) {
    let rect = history_list_rect(window);
    let mut list = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(("worker-fixture-history", projection.session))
            .max_rect(rect),
    );
    list.set_clip_rect(list.clip_rect().intersect(rect));
    egui::ScrollArea::vertical()
        .id_salt("typed-archive-page")
        .max_height(rect.height())
        .show(&mut list, |ui| {
            for (index, item) in projection.rows.iter().enumerate() {
                ui.push_id((projection.session, item.sequence), |ui| {
                    let event = &item.event;
                    let label;
                    let body = match event.kind {
                        EventKind::Gift => {
                            label = format!("{} ×{}", event.gift_name, event.quantity);
                            &label
                        }
                        EventKind::Guard => &event.guard_name,
                        _ => &event.message,
                    };
                    let utc = event.observed_at_ms / 1_000 % 86_400;
                    let timestamp =
                        format!("{:02}:{:02}:{:02}", utc / 3_600, utc / 60 % 60, utc % 60);
                    let row = HistoryEntry {
                        viewer: &event.user_name,
                        body,
                        timestamp: &timestamp,
                        // No media fetch for synthetic data, even if an event
                        // contains image metadata in another host.
                        avatar: None,
                        fallback_color: Color32::from_rgb(195, 177, 214),
                        gold: matches!(
                            event.kind,
                            EventKind::Gift | EventKind::SuperChat | EventKind::Guard
                        ),
                    };
                    history_entry(
                        ui,
                        &row,
                        index,
                        night,
                        FontFamily::Name(crate::fonts::DISPLAY.into()),
                    );
                });
            }
        });
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use danmakuvoice_engine::live::{
        LiveEventOutcome, LiveSnapshot,
        synthetic::{SyntheticFeed, SyntheticKind, SyntheticViewer},
    };
    use egui::{Context, Pos2, RawInput, Shape, vec2};
    use std::time::Duration;
    use tokio::{sync::watch, time::timeout};

    async fn wait_for_worker(updates: &mut watch::Receiver<LiveSnapshot>, sequence: u64) {
        let expected = format!("synthetic-{sequence}");
        timeout(Duration::from_secs(3), async {
            loop {
                let matched = {
                    let state = updates.borrow_and_update();
                    state.received == sequence
                        && state.recent_results.last().is_some_and(|entry| {
                            entry.outcome == LiveEventOutcome::DisplayOnly
                                && entry.event.platform_event_id.as_deref()
                                    == Some(expected.as_str())
                        })
                };
                if matched {
                    break;
                }
                updates.changed().await.expect("fixture worker closed");
            }
        })
        .await
        .expect("fixture worker did not finish displayed event");
    }

    fn render_surface(ctx: &Context, window: Rect, caption: Caption<'_>, expected: &str) {
        let layout = Layout::new(window, false);
        let mut out = ctx.run_ui(
            RawInput {
                screen_rect: Some(window),
                ..Default::default()
            },
            |ui| {
                paint_caption(
                    ui.painter(),
                    &layout,
                    Scene {
                        night: true,
                        reduced_motion: true,
                        ..Default::default()
                    },
                    window.width(),
                    caption,
                );
            },
        );
        out.textures_delta.clear(); // In-memory egui atlas only, never a GPU upload.
        let shapes: Vec<_> = out
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                Shape::Text(text) => Some(text),
                _ => None,
            })
            .collect();
        assert_eq!(
            shapes.len(),
            3,
            "glow, surface and reflection, no waiting text"
        );
        for (i, shape) in shapes.iter().enumerate() {
            assert_eq!(shape.galley.job.text, expected);
            for row in &shape.galley.rows {
                let mesh = &row.visuals.mesh;
                assert!(!mesh.vertices.is_empty() && mesh.is_valid());
                assert!(mesh.vertices.iter().all(|vertex| {
                    let y = vertex.pos.y + shape.pos.y;
                    if i == 0 {
                        vertex.color.a() < 255
                    } else if i == 1 {
                        // Every visible glyph is fully colored: no fabricated playback clock.
                        y < layout.horizon_y && vertex.color.a() == 255
                    } else {
                        y > layout.horizon_y
                    }
                }));
            }
        }
    }

    #[tokio::test]
    async fn archive_page_drives_headless_caption_reflection_count_and_highlight() {
        let mut feed = SyntheticFeed::start().unwrap();
        let mut changes = feed.subscribe();
        let session = feed.history_stats().session_id;

        let first = feed
            .submit(SyntheticViewer::A, SyntheticKind::Chat)
            .await
            .unwrap();
        wait_for_worker(&mut changes, first).await;
        let first_page = feed.history_page(&session, None, 1, None).unwrap();
        let before = Projection::from_page(&first_page);
        assert_eq!(before.total, 1);

        let second = feed
            .submit(SyntheticViewer::B, SyntheticKind::Highlight)
            .await
            .unwrap();
        wait_for_worker(&mut changes, second).await;
        let latest_page = feed.history_page(&session, None, 1, None).unwrap();
        let latest = Projection::from_page(&latest_page);
        assert_eq!(latest.total, 2);
        assert_eq!(
            latest.rows.len(),
            1,
            "bounded page length differs from the footer total"
        );
        let first = before.caption.unwrap();
        let caption = latest.caption.unwrap();
        assert_eq!(first.key, (session.as_str(), 1));
        assert_eq!(caption.key, (session.as_str(), 2));
        assert_eq!(
            Projection::from_page(&latest_page).caption.unwrap().key,
            caption.key
        );

        let ctx = Context::default();
        crate::fonts::install(&ctx, true).expect("bundled native Chinese fonts");
        let window = Rect::from_min_size(Pos2::ZERO, vec2(1040., 740.));
        render_surface(&ctx, window, first, "合成样例 1");
        render_surface(&ctx, window, caption, "合成样例 2");

        let full_page = feed.history_page(&session, None, 2, None).unwrap();
        let complete = Projection::from_page(&full_page);
        assert_eq!(
            complete
                .rows
                .iter()
                .map(|item| item.sequence)
                .collect::<Vec<_>>(),
            vec![2, 1]
        );
        let mut out = ctx.run_ui(
            RawInput {
                screen_rect: Some(window),
                ..Default::default()
            },
            |ui| paint_history(ui, window, true, &complete),
        );
        out.textures_delta.clear();
        let ink = |body| {
            out.shapes.iter().find_map(|clipped| match &clipped.shape {
                Shape::Text(text) if text.galley.job.text == body => Some(text.fallback_color),
                _ => None,
            })
        };
        assert_eq!(ink("合成样例 2"), Some(Color32::from_rgb(235, 203, 147)));
        assert_eq!(ink("合成样例 1"), Some(Color32::from_rgb(245, 242, 248)));
        feed.stop().await.unwrap();
    }
}
