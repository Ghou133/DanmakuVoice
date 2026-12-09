use super::*;
use danmakuvoice::about::{RELEASES, STORE_UPDATES};
use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape, pos2, vec2};

struct Surface(Vec<(String, Pos2)>);

impl Surface {
    fn pos(&self, label: &str) -> Option<Pos2> {
        self.0.iter().find(|(s, _)| s == label).map(|(_, p)| *p)
    }

    fn button(&self, label: &str) -> Pos2 {
        self.pos(label)
            .unwrap_or_else(|| panic!("missing {label} in {:?}", self.0))
    }
}

fn frame(ctx: &Context, events: Vec<Event>, draw: impl FnMut(&mut egui::Ui)) -> Surface {
    scaled_frame(ctx, events, vec2(1040., 740.), 1., draw)
}

fn scaled_frame(
    ctx: &Context,
    events: Vec<Event>,
    size: egui::Vec2,
    scale: f32,
    draw: impl FnMut(&mut egui::Ui),
) -> Surface {
    fn collect(shape: &Shape, labels: &mut Vec<(String, Pos2)>) {
        match shape {
            Shape::Text(t) => {
                labels.push((t.galley.text().to_owned(), t.pos + t.galley.size() * 0.5))
            }
            Shape::Vec(shapes) => shapes.iter().for_each(|s| collect(s, labels)),
            _ => {}
        }
    }
    let mut input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
        events,
        ..Default::default()
    };
    input
        .viewports
        .get_mut(&egui::ViewportId::ROOT)
        .unwrap()
        .native_pixels_per_point = Some(scale);
    let mut output = ctx.run_ui(input, draw);
    output.textures_delta.clear();
    let mut labels = Vec::new();
    for s in output.shapes {
        collect(&s.shape, &mut labels);
    }
    Surface(labels)
}

fn click(pos: Pos2, mut render: impl FnMut(Vec<Event>) -> Surface) -> Surface {
    for pressed in [true, false] {
        render(vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::default(),
            },
        ]);
    }
    render(vec![])
}

#[test]
fn about_clicks_dispatch_only_channel_destinations_and_report_open_results() {
    for en in [false, true] {
        let tr = |zh, eng| if en { eng } else { zh };
        for channel in [UpdateChannel::Store, UpdateChannel::GitHub] {
            let ctx = Context::default();
            let mut pane = AboutPane::default();
            let mut requests = Vec::new();
            let info = AboutInfo {
                version: env!("CARGO_PKG_VERSION").into(),
                data_dir: "temp-profile".into(),
            };
            let mut render = |events| {
                frame(&ctx, events, |ui| {
                    pane.show_with(
                        ui,
                        &info,
                        en,
                        || Ok(channel),
                        |page| {
                            requests.push(page.url());
                            if page.url() == REPOSITORY {
                                Err("injected".into())
                            } else {
                                Ok(())
                            }
                        },
                    );
                })
            };
            let home = render(vec![]);
            let view = click(home.button(tr("关于", "About")), &mut render);
            view.button(&format!(
                "{} {}",
                tr("版本", "Version"),
                env!("CARGO_PKG_VERSION")
            ));
            view.button("temp-profile");
            let check = tr("检查更新", "Check for updates");
            let releases = tr("发布页面", "Releases");
            let store = tr("打开 Microsoft Store 更新", "Open Microsoft Store updates");
            let next = match channel {
                UpdateChannel::Store => {
                    view.button(tr(
                        "此版本由 Microsoft Store 安装和更新。",
                        "Microsoft Store installs and updates this version.",
                    ));
                    assert!(view.pos(check).is_none() && view.pos(releases).is_none());
                    view.button(store)
                }
                UpdateChannel::GitHub => {
                    assert!(view.pos(store).is_none());
                    let view = click(view.button(check), &mut render);
                    view.button(tr(
                        "离线模式下无法检查更新。",
                        "Update checks are unavailable offline.",
                    ));
                    view.button(releases)
                }
            };
            let view = click(next, &mut render);
            view.button(tr("已发送打开请求。", "Open request sent."));
            let view = click(
                view.button(tr("GitHub 项目主页", "GitHub project page")),
                &mut render,
            );
            view.button(tr(
                "无法打开页面，请检查默认浏览器或 Microsoft Store。[DV-X11]",
                "Could not open the page. Check your default browser or Microsoft Store. [DV-X11]",
            ));
            let home = click(view.button(tr("返回设置", "Back to settings")), &mut render);
            home.button(tr("关于", "About"));
            let expected = match channel {
                UpdateChannel::Store => "ms-windows-store://downloadsandupdates",
                UpdateChannel::GitHub => "https://github.com/Ghou133/DanmakuVoice/releases/latest",
            };
            assert_eq!(
                requests,
                [expected, "https://github.com/Ghou133/DanmakuVoice"]
            );
        }
    }
}

#[test]
fn about_rejects_unlisted_urls_before_the_open_action() {
    for channel in [UpdateChannel::GitHub, UpdateChannel::Store] {
        for raw in [
            "https://github.com/Ghou133/other",
            "https://github.com.example.org/Ghou133/DanmakuVoice",
            "ms-windows-store://pdp/?productid=other",
            "file:///C:/tmp/test",
            "https://github.com/Ghou133/DanmakuVoice/releases/latest?redirect=x",
            "https://github.com/Ghou133/DanmakuVoice/releases/download/v0.3.9/DanmakuVoice.exe",
            if channel == UpdateChannel::Store {
                RELEASES
            } else {
                STORE_UPDATES
            },
        ] {
            assert!(channel.resolve(raw).is_none(), "accepted {raw}");
        }
    }
}

#[cfg(windows)]
#[tokio::test]
async fn about_from_saved_lake_uses_controller_build_version_and_profile() {
    use crate::{
        ProfileHome,
        bridge::{Bridge, Cleanup},
        navigation_tests::scene_harness,
    };
    use danmakuvoice::{LanguagePreference, OfflinePreview, PreviewAction};
    use std::time::{Duration, Instant};
    for english in [false, true] {
        let parent = tempfile::tempdir().unwrap();
        let controller = OfflinePreview::open_saved(Some(parent.path())).unwrap();
        controller
            .apply(PreviewAction::DismissNativeWelcome)
            .await
            .unwrap();
        controller
            .apply(PreviewAction::Language(if english {
                LanguagePreference::English
            } else {
                LanguagePreference::Chinese
            }))
            .await
            .unwrap();
        let snapshot = controller.snapshot_since(None).unwrap();
        assert_eq!(snapshot["app_version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(snapshot["network_disabled"], true);
        assert_eq!(snapshot["update_channel"], "offline_preview");
        drop(controller);

        let ctx = Context::default();
        crate::fonts::install(&ctx, true).unwrap();
        let mut app = scene_harness(false);
        app.options.local_profile = Some(ProfileHome::Directory(parent.path().into()));
        let cleanup = Cleanup::default();
        app.bridge = Some(Bridge::open_saved(
            ctx.clone(),
            cleanup.clone(),
            Some(parent.path().into()),
        ));
        let deadline = Instant::now() + Duration::from_secs(10);
        let scale = std::cell::Cell::new(1.);
        let size = vec2(780., 580.);
        let draw = |app: &mut crate::App, events| {
            scaled_frame(&ctx, events, size, scale.get(), |ui| {
                eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
            })
        };
        while !app.first_snapshot {
            draw(&mut app, vec![]);
            assert!(Instant::now() < deadline, "{}", app.controller_status);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!app.drawer && app.guide.is_none());
        let mut render = |events| draw(&mut app, events);
        // First open settings at 100%, then move the open drawer to a second display.
        click(pos2(size.x - 159., 20.), &mut render);
        scale.set(if english { 2. } else { 1.5 });
        render(vec![]);
        // At the minimum height the version footer scrolls into view.
        render(vec![
            Event::PointerMoved(pos2(size.x - 100., size.y - 70.)),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(0., -240.),
                modifiers: Modifiers::NONE,
                phase: egui::TouchPhase::Move,
            },
        ]);
        for _ in 0..20 {
            render(vec![]);
        }
        let home = render(vec![]);
        let view = click(home.button(env!("CARGO_PKG_VERSION")), &mut render);
        view.button(&format!(
            "{} {}",
            if english { "Version" } else { "版本" },
            snapshot["app_version"].as_str().unwrap()
        ));
        view.button(snapshot["data_dir"].as_str().unwrap());
        let back = view.button(if english {
            "Back to settings"
        } else {
            "返回设置"
        });
        assert!(Rect::from_min_size(Pos2::ZERO, size).contains(back));
        let home = click(back, &mut render);
        home.button(if english { "Advanced" } else { "高级" });
        assert_eq!(ctx.pixels_per_point(), scale.get());
        drop(app);
        cleanup.finish(Duration::from_secs(3)).unwrap();
    }
}
