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
    pane: ObsPane,
    bridge: Bridge,
    context: Context,
    cleanup: Cleanup,
    _profile: tempfile::TempDir,
}

impl Window {
    fn open(port: u16) -> Self {
        let profile = tempfile::tempdir().unwrap();
        let cleanup = Cleanup::default();
        let context = Context::default();
        let bridge = Bridge::open_account(
            context.clone(),
            cleanup.clone(),
            Some(profile.path().into()),
        );
        let mut window = Self {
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
                ..view.obs_settings.clone()
            },
        });
        window.wait();
        assert_eq!(window.bridge.view.as_ref().unwrap().obs_settings.port, port);
        window.click("OBS settings");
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
            |ui| self.bridge.show_obs(&mut self.pane, ui, true),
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

    fn click(&mut self, label: &str) {
        let pos = self
            .locate(label)
            .unwrap_or_else(|| panic!("missing control {label}"));
        for pressed in [true, false] {
            self.frame(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]);
        }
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
