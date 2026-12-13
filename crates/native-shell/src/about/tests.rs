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
    ctx.enable_accesskit();
    let mut output = ctx.run_ui(input, draw);
    output.textures_delta.clear();
    let mut labels = Vec::new();
    for s in output.shapes {
        collect(&s.shape, &mut labels);
    }
    for (_, n) in output.platform_output.accesskit_update.unwrap().nodes {
        if n.role() == egui::accesskit::Role::Button
            && !n.is_disabled()
            && let Some(label @ ("返回设置" | "Back to settings")) = n.label()
            && let Some(b) = n.bounds()
            && (b.width() - 28.).abs() < 0.1
            && (b.height() - 28.).abs() < 0.1
        {
            let rect = Rect::from_min_max(
                pos2(b.x0 as f32, b.y0 as f32),
                pos2(b.x1 as f32, b.y1 as f32),
            );
            if Rect::from_min_size(Pos2::ZERO, size).contains_rect(rect) {
                labels.push((format!("header:{label}"), rect.center()));
            }
        }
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
                checks: false,
                store: false,
                data_dir: "temp-profile".into(),
            };
            let mut render = |events| {
                frame(&ctx, events, |ui| {
                    pane.show_with(
                        ui,
                        &info,
                        en,
                        true,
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
        let general_label = if english { "General" } else { "通用" };
        let home = click(home.button(env!("CARGO_PKG_VERSION")), &mut render);
        click(home.button(general_label), &mut render);
        for _ in 0..30 {
            render(vec![]);
        }
        let general = render(vec![]);
        let view = click(
            general.button(if english { "About" } else { "关于" }),
            &mut render,
        );
        view.button(&format!(
            "{} {}",
            if english { "Version" } else { "版本" },
            snapshot["app_version"].as_str().unwrap()
        ));
        view.button(snapshot["data_dir"].as_str().unwrap());
        let label = if english {
            "Back to settings"
        } else {
            "返回设置"
        };
        let mut about = view;
        for offset in [-10., 10.] {
            assert!(about.pos(label).is_none(), "duplicate inline navigation");
            let back = about.button(&format!("header:{label}")) + vec2(offset, 0.);
            assert!(Rect::from_min_size(Pos2::ZERO, size).contains(back));
            click(back, &mut render);
            for _ in 0..25 {
                render(vec![]);
            }
            let general = render(vec![]);
            general.button(general_label);
            let open = general.button(if english { "About" } else { "关于" });
            if offset < 0. {
                click(open, &mut render);
                for _ in 0..25 {
                    render(vec![]);
                }
                about = render(vec![]);
                about.button(snapshot["data_dir"].as_str().unwrap());
            }
        }
        assert_eq!(ctx.pixels_per_point(), scale.get());
        drop(app);
        cleanup.finish(Duration::from_secs(3)).unwrap();
    }
}

#[cfg(windows)]
#[test]
fn ordinary_version_rows_share_injected_check_results_across_pages() {
    use danmakuvoice::updates::{UpdateAction, UpdateInfo};
    let ctx = Context::default();
    crate::fonts::install(&ctx, true).unwrap();
    let (mut row, mut requests) = crate::version_row::VersionRow::new();
    let logo = std::cell::Cell::new(false);
    let store = std::cell::Cell::new(false);
    let online = std::cell::Cell::new(false);
    let mut render = |events| {
        frame(&ctx, events, |ui| {
            ui.set_width(340.);
            row.show(
                ui,
                &AboutInfo {
                    version: "0.3.8".into(),
                    data_dir: String::new(),
                    store: store.get(),
                    checks: online.get(),
                },
                true,
                logo.get(),
            );
        })
    };
    let pos = render(vec![]).button("0.3.8");
    click(pos, &mut render);
    assert!(requests.try_recv().is_err());
    online.set(true);
    render(vec![Event::PointerGone]);
    for _ in 0..30 {
        render(vec![]);
    }
    assert!(render(vec![]).pos("Check for updates").is_none());
    render(vec![Event::PointerMoved(pos)]);
    render(vec![]).button("Check for updates");
    assert!(requests.try_recv().is_err());
    let release = |status, download: bool| {
        Ok(UpdateInfo {
            status,
            current_version: "0.3.8",
            latest_version: Some("1.2.3".into()),
            release_url: String::new(),
            download_url: download.then(|| "injected asset".to_owned()),
        })
    };
    for (result, hint) in [
        (Err("injected".into()), "Couldn't check — try again"),
        (release("up_to_date", false), "You're up to date"),
        (release("no_release", false), "No portable update available"),
        (release("available", false), "Check for updates"),
        (
            release("available", true),
            "New version available: 1.2.3 · Download update",
        ),
    ] {
        render(vec![]);
        let pos = render(vec![]).button("0.3.8");
        click(pos, &mut render);
        let (action, reply) = requests.try_recv().unwrap();
        assert_eq!(action, UpdateAction::Check);
        let checking = click(pos, &mut render);
        checking.button("Checking…");
        assert!(requests.try_recv().is_err());
        reply.send(result).unwrap();
        logo.set(!logo.get());
        let pos = render(vec![]).button("0.3.8");
        render(vec![Event::PointerMoved(pos)]).button(hint);
    }
    let pos = render(vec![]).button("0.3.8");
    click(pos, &mut render);
    let (action, reply) = requests.try_recv().unwrap();
    assert_eq!(action, UpdateAction::Download);
    reply.send(release("store_managed", false)).unwrap();
    store.set(true);
    let view = click(pos, &mut render);
    view.button("Updated automatically by Microsoft Store");
    assert!(requests.try_recv().is_err());
}
