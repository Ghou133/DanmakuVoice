//! Only the bound ephemeral listener receives these button-driven WebSocket requests.
use super::*;
use crate::bridge::{Bridge, Cleanup};
use egui::{Context, Event, Key, Modifiers, PointerButton, RawInput};
use serde_json::{Value, json};
use std::{
    net::TcpListener,
    thread,
    time::{Duration, Instant},
};
use tungstenite::Message;

enum Exchange {
    PasswordProbe,
    Simple,
    Advanced,
    IgnoreWrite,
    Disconnect,
}

fn serve(listener: TcpListener, exchanges: Vec<Exchange>) -> Vec<(String, Value)> {
    let mut trace = Vec::new();
    let mut bitrate = String::from("2500");
    for exchange in exchanges {
        let (stream, _) = listener.accept().unwrap();
        if matches!(exchange, Exchange::Disconnect) {
            continue;
        }
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let mut socket = tungstenite::accept(stream).unwrap();
        let mut hello = json!({"rpcVersion":1});
        if matches!(exchange, Exchange::PasswordProbe) {
            hello["authentication"] =
                json!({"salt":"fixture-salt","challenge":"fixture-challenge"});
        }
        socket
            .send(Message::text(json!({"op":0,"d":hello}).to_string()))
            .unwrap();
        let identify: Value =
            serde_json::from_str(socket.read().unwrap().to_text().unwrap()).unwrap();
        if matches!(exchange, Exchange::PasswordProbe) {
            assert_eq!(
                identify["d"]["authentication"],
                "c2JC/0iz1OnAFlxoRN7VPCl01BBUOZN+YaBU0/FEYwM="
            );
        }
        assert_eq!(identify["op"], 1);
        assert_eq!(identify["d"]["eventSubscriptions"], 0);
        socket
            .send(Message::text(json!({"op":2,"d":{}}).to_string()))
            .unwrap();
        while let Message::Text(text) = socket.read().unwrap() {
            let message: Value = serde_json::from_str(&text).unwrap();
            let d = &message["d"];
            let kind = d["requestType"].as_str().unwrap();
            let data = &d["requestData"];
            trace.push((kind.to_owned(), data.clone()));
            let response = match kind {
                "GetVersion" => {
                    json!({"obsVersion":"31.fixture","obsWebSocketVersion":"5.fixture"})
                }
                "GetStreamStatus" => json!({"outputActive":true}),
                "GetVideoSettings" => json!({"baseWidth":1920,"baseHeight":1080}),
                "GetOutputList" => json!({"outputs":[{"outputActive":true}]}),
                "GetProfileList" => json!({"currentProfileName":"C25 fixture"}),
                "GetProfileParameter" => match data["parameterName"].as_str() {
                    Some("Mode") => {
                        json!({"parameterValue": if matches!(exchange, Exchange::Advanced) {"Advanced"} else {"Simple"}})
                    }
                    Some("VBitrate") => json!({"parameterValue":bitrate}),
                    _ => panic!("unexpected parameter {data}"),
                },
                "SetProfileParameter" => {
                    assert_eq!(data["parameterCategory"], "SimpleOutput");
                    assert_eq!(data["parameterName"], "VBitrate");
                    assert!(!matches!(exchange, Exchange::Advanced));
                    if !matches!(exchange, Exchange::IgnoreWrite) {
                        bitrate = data["parameterValue"].as_str().unwrap().to_owned();
                    }
                    Value::Null
                }
                other => panic!("unexpected OBS operation {other}"),
            };
            socket.send(Message::text(json!({"op":7,"d":{
                "requestId":d["requestId"],"requestType":kind,"requestStatus":{"result":true,"code":100},
                "responseData":response,
            }}).to_string())).unwrap();
        }
    }
    trace
}

struct Window {
    console: bool,
    overlay: bool,
    pane: ObsPane,
    bridge: Bridge,
    context: Context,
    cleanup: Cleanup,
    _profile: tempfile::TempDir,
}

impl Window {
    fn open(port: u16) -> Self {
        Self::profile(port, None)
    }
    fn profile(port: u16, platform: Option<u16>) -> Self {
        let profile = tempfile::tempdir().unwrap();
        let cleanup = Cleanup::default();
        let context = Context::default();
        crate::overlay_settings::install_preview_test_fonts(&context);
        #[cfg(feature = "qa-fixtures")]
        let bridge = {
            let parent = profile.path().to_owned();
            Bridge::open_worker(
                context.clone(),
                cleanup.clone(),
                false,
                danmakuvoice::preview_sounds::AuditionOutput::Memory(
                    danmakuvoice_engine::audio::AudioWriter::memory_fixture(24000, 32768),
                ),
                true,
                move || {
                    let profile =
                        danmakuvoice::OfflinePreview::open_account_profile(Some(&parent))?;
                    if let Some(port) = platform {
                        profile.seed_broadcast_fixture(port)?;
                        profile.inject_obs_process(|_| {
                            Err(danmakuvoice_engine::obs::ObsError::NotInstalled)
                        })?;
                    } else {
                        profile.inject_obs_process(|_| {
                            LAUNCH_REQUESTS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                            Ok(true)
                        })?;
                    }
                    Ok(profile)
                },
            )
        };
        #[cfg(not(feature = "qa-fixtures"))]
        let bridge = Bridge::open_account(
            context.clone(),
            cleanup.clone(),
            Some(profile.path().into()),
        );
        let mut window = Self {
            console: false,
            overlay: false,
            pane: ObsPane::default(),
            bridge,
            cleanup,
            context,
            _profile: profile,
        };
        window.wait();
        let view = window.bridge.view.as_ref().unwrap();
        window.bridge.save_obs(ObsSettingsEdit {
            revision: view.revision,
            settings: ObsSettings {
                port,
                enabled: platform.is_some(),
                ..view.obs_settings.clone()
            },
        });
        window.wait();
        assert_eq!(window.bridge.view.as_ref().unwrap().obs_settings.port, port);
        window.click("OBS settings");
        window.click("Advanced");
        window
    }

    fn frame(&mut self, events: Vec<Event>) -> egui::FullOutput {
        let mut output = self.context.run_ui(
            RawInput {
                events,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(360., 860.),
                )),
                ..Default::default()
            },
            |ui| {
                if self.console {
                    self.bridge.show_console(ui);
                } else if self.overlay {
                    self.bridge.show_overlay(ui);
                } else {
                    self.bridge.show_obs(&mut self.pane, ui, true);
                }
            },
        );
        output.textures_delta.clear();
        output
    }

    fn locate(&mut self, label: &str) -> Option<egui::Pos2> {
        self.frame(vec![])
            .shapes
            .iter()
            .find_map(|s| super::tests::position(&s.shape, label))
    }

    // Scroll the visible editor itself. A label in a clipped shape must never
    // count as a successful hit after the controls are grouped into sections.
    fn overlay_edge(&mut self, bottom: bool) {
        let center = egui::pos2(167., 473.);
        self.frame(vec![Event::PointerMoved(center)]);
        self.frame(vec![Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            phase: egui::TouchPhase::Move,
            delta: egui::vec2(0., if bottom { -1120. } else { 1120. }),
            modifiers: Modifiers::NONE,
        }]);
        for _ in 0..45 {
            self.frame(vec![]);
        }
    }

    fn visible_overlay(&mut self, label: &str) -> egui::Pos2 {
        let hit = self
            .frame(vec![])
            .shapes
            .iter()
            .find_map(|s| {
                let pos = super::tests::position(&s.shape, label)?;
                s.clip_rect.contains(pos).then_some(pos)
            })
            .unwrap_or_else(|| panic!("no visible label for {label}"));
        assert!(egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(360., 860.)).contains(hit));
        hit
    }

    fn click(&mut self, label: &str) {
        let pos = self
            .locate(label)
            .unwrap_or_else(|| panic!("missing control {label}"));
        self.click_at(pos);
    }

    fn pointer(&mut self, pos: egui::Pos2, pressed: bool) -> egui::FullOutput {
        self.frame(vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            },
        ])
    }

    fn click_at(&mut self, pos: egui::Pos2) -> egui::FullOutput {
        self.pointer(pos, true);
        self.pointer(pos, false)
    }

    fn drag(&mut self, from: egui::Pos2, delta: egui::Vec2) {
        self.pointer(from, true);
        self.frame(vec![Event::PointerMoved(from + delta)]);
        self.pointer(from + delta, false);
    }

    fn target(&mut self, old: &str, new: &str) {
        self.click(old);
        self.frame(vec![
            Event::Key {
                key: Key::A,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::COMMAND,
            },
            Event::Text(new.into()),
        ]);
        assert_eq!(self.pane.draft.as_ref().unwrap().target, new);
    }

    fn wait(&mut self) {
        let until = Instant::now() + Duration::from_secs(8);
        while self.bridge.pending {
            self.bridge.receive();
            assert!(Instant::now() < until, "controller reply timed out");
            thread::sleep(Duration::from_millis(2));
        }
        assert!(self.bridge.error.is_none(), "{:?}", self.bridge.error);
    }

    fn run(&mut self, label: &str) {
        self.click(label);
        assert!(self.bridge.pending, "button did not dispatch {label}");
        self.wait();
        self.frame(vec![]);
        let feedback = self.pane.draft.as_ref().unwrap().feedback.clone();
        assert!(
            self.locate(&feedback).is_some(),
            "receipt must be painted: {feedback}"
        );
    }

    fn finish(self) {
        drop(self.bridge);
        self.cleanup.finish(Duration::from_secs(5)).unwrap();
    }
}

#[test]
fn connect_opens_the_preview_without_adding_a_source_or_enabling_the_feed() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || serve(listener, vec![Exchange::Simple]));
    let mut w = Window::open(port);
    w.click("Advanced");
    w.click("Connect");
    w.wait();
    w.frame(vec![]);
    assert!(!w.pane.is_open());
    w.overlay = true;
    w.frame(vec![]);
    assert!(w.bridge.overlay_pane.is_open());
    assert!(w.locate("waiting for the first word…").is_some());
    assert!(w.bridge.view.as_ref().unwrap().overlay.obs_connected);
    w.visible_overlay("已连接 OBS");
    w.visible_overlay("＋  添加到 OBS");
    assert!(!w.bridge.pending && !w.bridge.view.as_ref().unwrap().overlay.running);
    assert!(
        server
            .join()
            .unwrap()
            .iter()
            .all(|(kind, _)| kind.starts_with("Get"))
    );
    w.finish();
}

#[test]
fn one_time_password_requires_explicit_storage_before_the_preview_can_link() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        serve(
            listener,
            vec![Exchange::PasswordProbe, Exchange::PasswordProbe],
        )
    });
    let mut w = Window::open(port);
    assert!(!w.bridge.view.as_ref().unwrap().obs_has_password);
    assert!(w.locate("Remove saved OBS password").is_none());
    w.click("Advanced");
    w.frame(vec![]);
    let field = w
        .context
        .read_response(egui::Id::new("obs-websocket-password"))
        .unwrap();
    w.click_at(field.rect.center());
    w.frame(vec![Event::Text("fixture-password".into())]);
    assert!(!w.pane.draft.as_ref().unwrap().password.is_empty());
    w.run("Connect");
    assert!(w.pane.is_open());
    assert!(
        w.locate("Test passed. Save this password and reconnect to link OBS.")
            .is_some()
    );
    let v = w.bridge.view.as_ref().unwrap();
    assert!(!v.obs_has_password && !v.overlay.obs_connected);
    w.run("Save password for OBS link");
    assert!(w.bridge.view.as_ref().unwrap().obs_has_password);
    assert!(w.pane.draft.as_ref().unwrap().password.is_empty());
    w.click("Connect");
    w.wait();
    w.frame(vec![]);
    assert!(!w.pane.is_open());
    assert!(w.bridge.view.as_ref().unwrap().overlay.obs_connected);
    assert!(
        server
            .join()
            .unwrap()
            .iter()
            .all(|(kind, _)| kind.starts_with("Get"))
    );
    w.click("OBS settings");
    w.click("Advanced");
    w.click("Remove saved OBS password");
    w.click("Cancel");
    assert!(w.bridge.view.as_ref().unwrap().obs_has_password);
    assert!(w.locate("Remove password").is_none());
    w.click("Remove saved OBS password");
    w.run("Remove password");
    let v = w.bridge.view.as_ref().unwrap();
    assert!(!v.obs_has_password && !v.overlay.obs_connected);
    assert!(w.locate("Remove saved OBS password").is_none());
    w.finish();
}

#[test]
fn buttons_probe_read_and_save_next_stream_with_verified_readback() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        serve(
            listener,
            vec![Exchange::PasswordProbe, Exchange::Simple, Exchange::Simple],
        )
    });
    let mut window = Window::open(port);
    *window.pane.draft.as_mut().unwrap().password = "fixture-password".into();
    window.run("Test connection");
    assert!(
        window
            .locate("OBS 31.fixture · WebSocket 5.fixture · Streaming")
            .is_some()
    );
    assert!(window.locate("Save bitrate and verify").is_none());
    window.run("Read bitrate");
    window.target("2500", "99");
    assert!(
        window
            .locate("Enter an integer from 100 to 100000.")
            .is_some()
    );
    window.target("99", "6000");
    window.run("Save bitrate and verify");
    assert!(window.locate("Simple · Saved and verified 6000 Kbps · Output active. Changes apply to the next stream.").is_some());
    let trace = server.join().unwrap();
    let writes: Vec<_> = trace
        .iter()
        .enumerate()
        .filter(|(_, (kind, _))| kind == "SetProfileParameter")
        .collect();
    assert_eq!(writes.len(), 1);
    let (index, (_, data)) = writes[0];
    assert_eq!(data["parameterValue"], "6000");
    assert!(
        trace[index + 1..].iter().any(
            |(kind, data)| kind == "GetProfileParameter" && data["parameterName"] == "VBitrate"
        )
    );
    window.finish();
}

#[test]
fn buttons_remove_write_controls_on_advanced_failed_readback_and_disconnect() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        serve(
            listener,
            vec![
                Exchange::Advanced,
                Exchange::Simple,
                Exchange::IgnoreWrite,
                Exchange::Disconnect,
            ],
        )
    });
    let mut window = Window::open(port);
    window.run("Read bitrate");
    assert!(
        window
            .locate("Advanced mode. Set the bitrate in OBS Settings → Output → Streaming.")
            .is_some()
    );
    assert!(window.locate("Save bitrate and verify").is_none());
    window.run("Read bitrate");
    window.target("2500", "7000");
    window.run("Save bitrate and verify");
    assert!(
        window
            .pane
            .draft
            .as_ref()
            .unwrap()
            .feedback
            .contains("读取的码率与保存值不一致")
    );
    assert!(window.locate("Save bitrate and verify").is_none());
    window.run("Test connection");
    assert!(
        window
            .pane
            .draft
            .as_ref()
            .unwrap()
            .feedback
            .contains("DV-OB01")
    );
    assert!(window.locate("Save bitrate and verify").is_none());
    assert_eq!(
        server
            .join()
            .unwrap()
            .iter()
            .filter(|(kind, _)| kind == "SetProfileParameter")
            .count(),
        1
    );
    window.finish();
}

#[test]
fn late_bitrate_receipt_is_discarded_when_the_saved_view_changes_before_paint() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || serve(listener, vec![Exchange::Simple]));
    let mut window = Window::open(port);
    window.click("Read bitrate");
    window.wait();
    // Delay painting the delivered receipt until after the new revision arrives.
    let before = window.bridge.view.as_ref().unwrap();
    window.bridge.save_obs(ObsSettingsEdit {
        revision: before.revision,
        settings: ObsSettings {
            auto_launch: false,
            ..before.obs_settings.clone()
        },
    });
    window.wait();
    assert!(window.locate("Save bitrate and verify").is_none());
    assert!(window.pane.draft.as_ref().unwrap().feedback.is_empty());
    assert_eq!(window.bridge.view.as_ref().unwrap().obs_settings.port, port);
    server.join().unwrap();
    window.finish();
}

#[test]
fn overlay_buttons_keep_disabled_port_closed_then_preview_and_manage_sources() {
    use std::io::{Read, Write};
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    listener.set_nonblocking(true).unwrap();
    let done = Arc::new(AtomicBool::new(false));
    let finish = done.clone();
    let server = thread::spawn(move || {
        let mut source = Value::Null;
        let mut created = 0;
        while !finish.load(Ordering::Acquire) {
            let Ok((stream, _)) = listener.accept() else {
                thread::sleep(Duration::from_millis(2));
                continue;
            };
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(4)))
                .unwrap();
            let mut socket = tungstenite::accept(stream).unwrap();
            socket
                .send(Message::text(r#"{"op":0,"d":{"rpcVersion":1}}"#))
                .unwrap();
            socket.read().unwrap();
            socket.send(Message::text(r#"{"op":2,"d":{}}"#)).unwrap();
            while let Ok(Message::Text(text)) = socket.read() {
                let v: Value = serde_json::from_str(&text).unwrap();
                let d = &v["d"];
                let mut code = 100;
                let data = match d["requestType"].as_str().unwrap() {
                    "GetVersion" => json!({"obsVersion":"fixture","obsWebSocketVersion":"5"}),
                    "GetStreamStatus" => json!({"outputActive":false}),
                    "GetVideoSettings" => json!({"baseWidth":1920,"baseHeight":1080}),
                    "GetCurrentProgramScene" => json!({"currentProgramSceneName":"fixture"}),
                    "GetInputSettings" if source.is_null() => {
                        code = 600;
                        Value::Null
                    }
                    "GetInputSettings" => {
                        json!({"inputKind":"browser_source","inputSettings":source})
                    }
                    "SetInputSettings" => {
                        assert!(!source.is_null());
                        assert_eq!(d["requestData"]["overlay"], true);
                        source = d["requestData"]["inputSettings"].clone();
                        Value::Null
                    }
                    "CreateInput" => {
                        source = d["requestData"]["inputSettings"].clone();
                        created += 1;
                        Value::Null
                    }
                    "GetSceneItemId" => json!({"sceneItemId":7}),
                    "GetSceneItemEnabled" => json!({"sceneItemEnabled":true}),
                    "GetSourceActive" => json!({"videoActive":false,"videoShowing":false}),
                    other => panic!("unexpected source mutation or request {other}"),
                };
                if socket.send(Message::text(json!({"op":7,"d":{"requestType":d["requestType"],"requestId":d["requestId"],"requestStatus":{"result":code==100,"code":code},"responseData":data}}).to_string())).is_err(){break;}
            }
        }
        created
    });
    let mut w = Window::open(port);
    w.overlay = true;
    w.click("画面与网页来源");
    assert!(w.locate("大预览").is_some());
    let view = || "启用网页叠加层";
    assert!(!w.bridge.view.as_ref().unwrap().overlay.running);
    w.overlay_edge(true);
    let toggle = w.visible_overlay(view());
    w.click_at(toggle);
    let save = w.visible_overlay("保存叠加层设置");
    w.click_at(save);
    w.wait();
    assert!(w.bridge.view.as_ref().unwrap().overlay.running);
    w.overlay_edge(false);
    // Both the canvas and the advanced text field display the current title.
    let field = w
        .frame(vec![])
        .shapes
        .iter()
        .rev()
        .find_map(|s| super::tests::position(&s.shape, "今晚的弹幕"))
        .unwrap();
    w.click_at(field);
    w.frame(vec![
        Event::Key {
            key: Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        },
        Event::Text("C26 fixture".into()),
    ]);
    w.overlay_edge(true);
    w.click("仅保存主标题");
    w.wait();
    assert_eq!(
        w.bridge.view.as_ref().unwrap().overlay.settings.title,
        "C26 fixture"
    );
    let url = w.bridge.view.as_ref().unwrap().overlay.url.clone();
    let preview = w.locate("打开网页预览").unwrap();
    let output = w.click_at(preview);
    assert!(output.platform_output.commands.iter().any(|cmd|
        matches!(cmd, egui::OutputCommand::OpenUrl(target) if target.url == url && target.new_tab)
    ));
    let address = url.strip_prefix("http://").unwrap();
    let (host, path) = address.split_once('/').unwrap();
    let mut page = std::net::TcpStream::connect(host).unwrap();
    page.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    write!(
        page,
        "GET /{path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut body = String::new();
    page.read_to_string(&mut body).unwrap();
    assert!(body.contains("200 OK") && body.contains("<html"));
    for button in [
        "预览弹幕",
        "预览醒目留言",
        "同步已有来源",
        "添加网页来源",
        "同步已有来源",
        "重置来源地址",
    ] {
        w.overlay_edge(true);
        let hit = w.visible_overlay(button);
        w.click_at(hit);
        if button == "重置来源地址" {
            assert!(!w.bridge.pending);
            let old = w.bridge.view.as_ref().unwrap().overlay.url.clone();
            w.overlay_edge(true);
            let cancel = w.visible_overlay("取消");
            w.click_at(cancel);
            assert!(!w.bridge.pending);
            assert_eq!(w.bridge.view.as_ref().unwrap().overlay.url, old);
            w.click("重置来源地址");
            w.overlay_edge(true);
            let confirm = w.visible_overlay("确认重置地址");
            w.click_at(confirm);
        }
        assert!(w.bridge.pending, "{button}");
        w.wait();
        if button == "预览弹幕" {
            w.overlay_edge(false);
            assert!(
                w.locate("这是一条测试弹幕，OBS 里看到它就说明已经连好了")
                    .is_some()
            );
        }
        assert!(
            w.bridge.overlay_pane.error.is_none(),
            "{:?}",
            w.bridge.overlay_pane.error
        );
    }
    assert_ne!(w.bridge.view.as_ref().unwrap().overlay.url, url);
    w.overlay_edge(true);
    let toggle = w.visible_overlay(view());
    w.click_at(toggle);
    let save = w.visible_overlay("保存叠加层设置");
    w.click_at(save);
    w.wait();
    assert!(!w.bridge.view.as_ref().unwrap().overlay.running);
    assert!(std::net::TcpStream::connect(host).is_err());
    w.overlay_edge(true);
    w.click("添加网页来源");
    w.wait();
    assert!(w.bridge.view.as_ref().unwrap().overlay.running);
    assert!(w.bridge.overlay_pane.error.is_none());
    done.store(true, Ordering::Release);
    assert_eq!(server.join().unwrap(), 1);
    w.overlay_edge(true);
    w.click("同步已有来源");
    w.wait();
    w.overlay_edge(false);
    let error = w
        .bridge
        .overlay_pane
        .error
        .clone()
        .expect("disconnected source sync failed");
    assert!(w.locate(&error).is_some(), "sync failure is visible");
    w.overlay_edge(true);
    assert!(
        w.locate("同步已有来源").is_some(),
        "manual retry remains available"
    );
    w.finish();
}

#[test]
fn c19_overlay_saves_from_both_language_routes_without_starting_services() {
    use danmakuvoice::{LanguagePreference, PreviewAction};
    let mut window = Window::open(1);
    window.overlay = true;
    for (language, entry, back, control, save, corner) in [
        (
            LanguagePreference::English,
            "Layout & web source",
            "Back to settings",
            "Top right",
            "Save overlay settings",
            "top_right",
        ),
        (
            LanguagePreference::Chinese,
            "画面与网页来源",
            "返回设置",
            "左下",
            "保存叠加层设置",
            "bottom_left",
        ),
    ] {
        window.bridge.submit(PreviewAction::Language(language));
        window.wait();
        window.click(entry);
        let preview = if language == LanguagePreference::English {
            "Larger preview"
        } else {
            "大预览"
        };
        assert!(window.locate(preview).is_some());
        window.click(control);
        window.click(save);
        assert!(window.bridge.pending);
        let was_english = window.bridge.view.as_ref().unwrap().english;
        window.bridge.view.as_mut().unwrap().english = !was_english;
        assert!(
            window
                .locate(if was_english {
                    "返回设置"
                } else {
                    "Back to settings"
                })
                .is_some()
        );
        window.wait();
        let saved = &window.bridge.view.as_ref().unwrap().overlay;
        assert!(!saved.running);
        assert_eq!(serde_json::to_value(saved.settings.corner).unwrap(), corner);
        let settings = saved.settings.clone();
        for (state, message, expected) in [
            (
                "ready",
                None,
                if was_english {
                    "OBS source synchronized"
                } else {
                    "OBS 来源已同步"
                },
            ),
            (
                "paused",
                None,
                if was_english {
                    "Please sync again"
                } else {
                    "请重新同步"
                },
            ),
            ("error", Some("OBS 来源已同步"), "OBS 来源已同步"),
        ] {
            window.bridge.view.as_mut().unwrap().overlay =
                crate::overlay_settings::OverlayView::read(&json!({
                    "overlay":{"settings":settings},
                    "obs":{"status":{"overlay_sync":{"state":state,"message":message}}}
                }))
                .unwrap();
            assert!(window.locate(expected).is_some(), "missing {expected}");
        }
        window.bridge.overlay_pane.error = Some("fixture: 中文 #17".into());
        assert!(window.locate("fixture: 中文 #17").is_some());
        window.click(back);
    }
    window.finish();
}

#[test]
fn overlay_placement_and_appearance_controls_save_without_opening_a_listener() {
    let mut w = Window::open(1);
    w.overlay = true;
    w.click("画面与网页来源");
    assert!(w.locate("大预览").is_some());
    fn block(w: &mut Window) -> egui::Rect {
        w.frame(vec![])
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Rect(rect)
                    if rect.stroke.width == 1.
                        && [
                            egui::Color32::from_white_alpha(115),
                            egui::Color32::from_rgb(200, 182, 240),
                        ]
                        .contains(&rect.stroke.color) =>
                {
                    Some(rect.rect)
                }
                _ => None,
            })
            .expect("painted title block")
    }
    let initial = w.bridge.view.as_ref().unwrap().overlay.settings.clone();
    let first = block(&mut w);
    let from = first.center();
    let delta = egui::vec2(35., -38.);
    w.pointer(from, true);
    w.frame(vec![Event::PointerMoved(from + delta)]);
    assert!(!w.bridge.pending);
    for _ in 0..12 {
        w.frame(vec![]);
    }
    assert!(w.bridge.pending, "autosave before release");
    let end = from + delta + egui::vec2(20., 0.);
    w.frame(vec![Event::PointerMoved(end)]);
    w.pointer(end, false);
    w.wait();
    let older = w.bridge.view.as_ref().unwrap().overlay.settings.offset_x;
    w.frame(vec![]);
    assert!(w.bridge.pending, "release flush after older receipt");
    w.wait();
    assert_ne!(
        older,
        w.bridge.view.as_ref().unwrap().overlay.settings.offset_x
    );
    let moved = block(&mut w);
    assert_ne!(moved.min, first.min);
    w.drag(moved.max - egui::vec2(4., 4.), egui::vec2(22., 7.));
    w.wait();
    let scale = w.bridge.view.as_ref().unwrap().overlay.settings.scale;
    assert_eq!(scale, (scale * 100.).round() / 100.);
    let scaled = block(&mut w);
    assert!(scaled.width() > first.width());
    // Leave the preceding drag outside egui's multi-click interval.
    for _ in 0..40 {
        w.frame(vec![]);
    }
    let title = w.locate("今晚的弹幕").unwrap();
    w.click_at(title);
    w.click_at(title);
    w.frame(vec![
        Event::Key {
            key: Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        },
        Event::Text("Placement fixture".into()),
    ]);
    fn key(key: Key) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }
    w.frame(vec![key(Key::Escape)]);
    assert!(!w.bridge.pending);
    for _ in 0..40 {
        w.frame(vec![]);
    }
    w.click_at(title);
    w.click_at(title);
    w.frame(vec![
        Event::Key {
            key: Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        },
        Event::Ime(egui::ImeEvent::Preedit {
            text: "xing".into(),
            active_range_chars: None,
        }),
    ]);
    w.frame(vec![
        Event::Ime(egui::ImeEvent::Commit("星".into())),
        key(Key::Enter),
    ]);
    assert!(!w.bridge.pending);
    w.frame(vec![Event::Text("光".into())]);
    w.frame(vec![key(Key::Enter)]);
    assert!(w.bridge.pending);
    w.wait();
    for label in ["暗角", "历史清晰度"] {
        let pos = w.visible_overlay(label);
        let rail = w
            .frame(vec![])
            .shapes
            .iter()
            .find_map(|s| {
                if let egui::Shape::LineSegment { points, stroke } = &s.shape
                    && stroke.width == 3.
                    && (points[0].y - pos.y).abs() < 1.
                    && points[1].x - points[0].x > 80.
                    && s.clip_rect.contains(points[0])
                    && s.clip_rect.contains(points[1])
                {
                    Some(*points)
                } else {
                    None
                }
            })
            .expect("visible slider on the label row");
        let touch = rail[0].lerp(rail[1], 0.22);
        w.pointer(touch, true);
        assert!(!w.bridge.pending, "no write while dragging");
        w.pointer(touch, false);
        assert!(w.bridge.pending, "appearance saves on release");
        w.wait();
    }
    let overlay = &w.bridge.view.as_ref().unwrap().overlay;
    assert!(!overlay.running);
    assert_eq!(overlay.settings.title, "星光");
    assert!(overlay.settings.scale > initial.scale);
    assert_ne!(overlay.settings.offset_x, initial.offset_x);
    assert_ne!(overlay.settings.vignette, initial.vignette);
    assert_ne!(overlay.settings.history_opacity, initial.history_opacity);
    let grown = block(&mut w);
    w.drag(grown.max - egui::vec2(4., 4.), egui::vec2(-15., -5.));
    w.wait();
    let smaller = block(&mut w);
    assert!(smaller.width() < grown.width());
    let mut expected = w.bridge.view.as_ref().unwrap().overlay.settings.clone();
    w.click("礼物");
    for _ in 0..40 {
        w.frame(vec![]);
    }
    let subtitle = w.locate("say a word — it'll be read aloud.").unwrap();
    w.click_at(subtitle);
    w.click_at(subtitle);
    w.frame(vec![
        Event::Key {
            key: Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        },
        Event::Text("Subtitle fixture".into()),
    ]);
    w.click_at(smaller.max + egui::vec2(30., 10.));
    assert!(w.bridge.pending);
    w.wait();
    expected.tagline = "Subtitle fixture".into();
    assert_eq!(w.bridge.view.as_ref().unwrap().overlay.settings, expected);
    let stage = w
        .frame(vec![])
        .shapes
        .iter()
        .find_map(|shape| match &shape.shape {
            egui::Shape::Rect(rect) if rect.brush.is_some() => Some(rect.rect),
            _ => None,
        })
        .unwrap();
    w.drag(smaller.center(), egui::vec2(-500., -500.));
    w.wait();
    let clipped = block(&mut w);
    let ratio = stage.width() / 1920.;
    let snapped = |margin: f32| {
        if (margin - 18.).abs() <= 12. {
            margin
        } else {
            18.
        }
    };
    assert!(
        (clipped.left() + 8. - stage.left() - snapped(72. * expected.scale * ratio)).abs() < ratio
    );
    assert!(
        (clipped.top() + 8. - stage.top() - snapped(48. * expected.scale * ratio)).abs() < ratio
    );
    expected = w.bridge.view.as_ref().unwrap().overlay.settings.clone();
    let Window {
        bridge,
        cleanup,
        _profile: profile,
        ..
    } = w;
    drop(bridge);
    cleanup.finish(Duration::from_secs(5)).unwrap();
    let reopened =
        danmakuvoice::OfflinePreview::open_account_profile(Some(profile.path())).unwrap();
    let snapshot = reopened.snapshot_since(None).unwrap();
    let saved = crate::overlay_settings::OverlayView::read(&snapshot).unwrap();
    assert_eq!(saved.settings, expected);
    assert!(!saved.running);
}

#[test]
fn retry_after_sqlite_failure_only_writes_the_failed_placement() {
    let mut w = Window::open(1);
    w.overlay = true;
    w.click("画面与网页来源");
    assert!(w.locate("大预览").is_some());
    w.click("礼物");
    let db = rusqlite::Connection::open_with_flags(
        w._profile
            .path()
            .join("DanmakuVoice-native-internal/danmakuvoice.sqlite3"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE,
    )
    .unwrap();
    db.execute_batch("CREATE TRIGGER fail_placement BEFORE INSERT ON settings WHEN new.key='overlay' BEGIN SELECT RAISE(ABORT,'injected save failure'); END;").unwrap();
    let block = w
        .frame(vec![])
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Rect(r) if r.stroke.color == egui::Color32::from_white_alpha(115) => {
                Some(r.rect)
            }
            _ => None,
        })
        .unwrap();
    let initial = w.bridge.view.as_ref().unwrap().overlay.settings.clone();
    w.drag(block.center(), egui::vec2(31., 13.));
    w.wait();
    assert!(w.bridge.overlay_pane.error.is_some());
    assert_eq!(w.bridge.view.as_ref().unwrap().overlay.settings, initial);
    let failed_block = w
        .frame(vec![])
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Rect(r)
                if [
                    egui::Color32::from_white_alpha(115),
                    egui::Color32::from_rgb(200, 182, 240),
                ]
                .contains(&r.stroke.color) =>
            {
                Some(r.rect)
            }
            _ => None,
        })
        .unwrap();
    assert!(
        failed_block.left() > block.left() + 20.,
        "keep the failed position visible"
    );
    db.execute_batch("DROP TRIGGER fail_placement").unwrap();
    w.click("重试保存");
    assert!(w.bridge.pending);
    w.wait();
    let raw: String = db
        .query_row("SELECT json FROM settings WHERE key='overlay'", [], |r| {
            r.get(0)
        })
        .unwrap();
    let saved: serde_json::Value = serde_json::from_str(&raw).unwrap();
    assert_ne!(saved["offset_x"], initial.offset_x);
    assert_eq!(saved["show_gift"], initial.show_gift);
    assert!(w.bridge.overlay_pane.error.is_none());
    assert!(!w.bridge.view.as_ref().unwrap().overlay.running);
    drop(db);
    w.finish();
}

#[test]
fn wide_readability_slider_saves_after_release_and_reopens() {
    let mut w = Window::open(1);
    w.overlay = true;
    w.click("调整画面");
    let initial = w.bridge.view.as_ref().unwrap().overlay.settings.clone();
    let row = w.locate("暗角深浅").expect("wide readability label");
    let position = egui::pos2(230., row.y);
    w.pointer(position, true);
    assert!(!w.bridge.pending);
    w.pointer(position, false);
    assert!(w.bridge.pending);
    // A busy frame before the SQLite receipt must not drop slider focus.
    // The click is one point below the default, so step away from it.
    w.frame(vec![]);
    w.frame(vec![Event::Key {
        key: Key::ArrowLeft,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }]);
    w.wait();
    let clicked = w.bridge.view.as_ref().unwrap().overlay.settings.vignette;
    assert_ne!(clicked, initial.vignette);
    w.frame(vec![]);
    assert!(w.bridge.pending, "one queued keyboard step");
    w.wait();
    let saved = w.bridge.view.as_ref().unwrap().overlay.settings.clone();
    assert_eq!(
        (saved.vignette * 100.).round(),
        (clicked * 100.).round() - 1.
    );
    assert_ne!(saved.vignette, initial.vignette);
    assert_eq!(saved.history_opacity, initial.history_opacity);
    // The former tiny chevron is now a full back link. Use both edges
    // of its visible hit area, and verify the saved value after each return.
    w.context.enable_accesskit();
    for side in [0.08, 0.92] {
        w.locate("返回设置").expect("painted back link");
        let tree = w.frame(vec![]).platform_output.accesskit_update.unwrap();
        let mut targets = tree.nodes.iter().filter_map(|(_, n)| {
            (n.role() == egui::accesskit::Role::Button
                && n.label() == Some("返回设置")
                && !n.is_disabled())
            .then(|| n.bounds())
            .flatten()
        });
        let b = targets.next().expect("overlay back button");
        assert!(targets.next().is_none());
        assert!(b.x0 >= 0. && b.x1 <= 360. && b.y0 >= 0. && b.y1 <= 860.);
        assert!(b.width() >= 65. && b.height() >= 31.);
        w.click_at(egui::pos2(
            (b.x0 + b.width() * side) as f32,
            ((b.y0 + b.y1) / 2.) as f32,
        ));
        w.click("调整画面");
        assert!(
            w.locate(&format!("{:.0}%", saved.vignette * 100.))
                .is_some()
        );
    }
    w.finish();
}

#[test]
fn canvas_keyboard_nudges_and_resize_persist_in_source_units() {
    let mut w = Window::open(1);
    w.overlay = true;
    w.click("调整画面");
    let block = w
        .frame(vec![])
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Rect(r) if r.stroke.color == egui::Color32::from_white_alpha(115) => {
                Some(r.rect)
            }
            _ => None,
        })
        .unwrap();
    w.click_at(block.left_center() + egui::vec2(3., -2.));
    let initial = w.bridge.view.as_ref().unwrap().overlay.settings.clone();
    for (key, modifiers) in [
        (Key::ArrowLeft, Modifiers::NONE),
        (Key::ArrowUp, Modifiers::SHIFT),
        (Key::Equals, Modifiers::NONE),
    ] {
        w.frame(vec![Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }]);
        assert!(w.bridge.pending, "{key:?} should save a placement");
        w.wait();
        let settings = &w.bridge.view.as_ref().unwrap().overlay.settings;
        if key == Key::ArrowLeft {
            assert_eq!(settings.offset_x, initial.offset_x - 1);
        }
        if key == Key::ArrowUp {
            assert_eq!(settings.offset_y, initial.offset_y - 10);
        }
        if key == Key::Equals {
            assert_eq!(settings.scale, initial.scale + 0.05);
        }
        w.frame(vec![Event::Key {
            key,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers,
        }]);
    }
    let expected = w.bridge.view.as_ref().unwrap().overlay.settings.clone();
    let Window {
        bridge,
        cleanup,
        _profile,
        ..
    } = w;
    drop(bridge);
    cleanup.finish(Duration::from_secs(5)).unwrap();
    let reopened =
        danmakuvoice::OfflinePreview::open_account_profile(Some(_profile.path())).unwrap();
    let snapshot = reopened.snapshot_since(None).unwrap();
    let overlay = crate::overlay_settings::OverlayView::read(&snapshot).unwrap();
    assert_eq!(overlay.settings, expected);
    assert!(!overlay.running);
}

#[cfg(feature = "qa-fixtures")]
static LAUNCH_REQUESTS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[cfg(feature = "qa-fixtures")]
#[test]
fn explicit_local_launch_and_password_are_separate_from_read_only_probe() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        serve(
            listener,
            vec![
                Exchange::PasswordProbe,
                Exchange::PasswordProbe,
                Exchange::PasswordProbe,
            ],
        )
    });
    let mut window = Window::open(port);
    *window.pane.draft.as_mut().unwrap().password = "fixture-password".into();
    window.run("Save password for OBS link");
    let before = LAUNCH_REQUESTS.load(std::sync::atomic::Ordering::SeqCst);
    window.run("Test connection");
    assert_eq!(
        LAUNCH_REQUESTS.load(std::sync::atomic::Ordering::SeqCst),
        before
    );
    window.run("Launch local OBS");
    assert!(
        window
            .locate("OBS launched and connected · 31.fixture")
            .is_some()
    );
    assert_eq!(
        LAUNCH_REQUESTS.load(std::sync::atomic::Ordering::SeqCst),
        before + 1
    );
    server.join().unwrap();
    let v = window.bridge.view.as_ref().unwrap();
    window.bridge.save_obs(ObsSettingsEdit {
        revision: v.revision,
        settings: ObsSettings {
            host: "fixture.invalid".into(),
            ..v.obs_settings.clone()
        },
    });
    window.wait();
    window.click("Launch local OBS");
    assert!(!window.bridge.pending);
    assert_eq!(
        LAUNCH_REQUESTS.load(std::sync::atomic::Ordering::SeqCst),
        before + 1
    );
    window.finish();
}

#[cfg(feature = "qa-fixtures")]
mod console_tests;
