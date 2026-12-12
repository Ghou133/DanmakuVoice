use super::*;
use danmakuvoice_engine::{
    audio::AudioWriter,
    model::{Provider, VoicePreset},
    storage::{ConnectionSettings, DataStore, ServiceConnection},
};
use eframe::egui::{self, Event, Pos2, Shape, pos2, vec2};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    time::{Duration, Instant},
};

struct Lake {
    ctx: egui::Context,
    viewport: egui::Vec2,
    app: crate::App,
    pcm: AudioWriter,
    cleanup: Cleanup,
}

impl Lake {
    fn new(parent: PathBuf) -> Self {
        Self::profile(parent, false)
    }
    fn profile(parent: PathBuf, viewers: bool) -> Self {
        Self::with_output(parent, viewers, AuditionOutput::Memory)
    }
    fn with_output(
        parent: PathBuf,
        viewers: bool,
        output: impl FnOnce(AudioWriter) -> AuditionOutput,
    ) -> Self {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx, true).unwrap();
        let pcm = AudioWriter::memory_fixture(24_000, 32_768);
        let cleanup = Cleanup::default();
        let mut app = crate::navigation_tests::scene_harness(false);
        app.options.local_profile = Some(crate::ProfileHome::Directory(parent.clone()));
        app.bridge = Some(Bridge::open_worker(
            ctx.clone(),
            cleanup.clone(),
            false,
            output(pcm.clone()),
            false,
            move || {
                let preview = OfflinePreview::open_account_profile(Some(&parent))?;
                if viewers {
                    preview.seed_viewer_fixture()?;
                }
                Ok(preview)
            },
        ));
        let mut lake = Self {
            viewport: vec2(1040., 740.),
            ctx,
            app,
            pcm,
            cleanup,
        };
        lake.until(|lake| lake.app.first_snapshot);
        assert!(!lake.app.drawer);
        lake
    }
    fn frame(&mut self, events: Vec<Event>) -> Vec<(String, Pos2)> {
        let mut out = self.ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, self.viewport)),
                events,
                ..Default::default()
            },
            |ui| eframe::App::ui(&mut self.app, ui, &mut eframe::Frame::_new_kittest()),
        );
        out.textures_delta.clear();
        out.shapes
            .iter()
            .filter_map(|s| {
                if let Shape::Text(t) = &s.shape {
                    let center = t.pos + t.galley.size() * 0.5;
                    s.clip_rect
                        .contains(center)
                        .then(|| (t.galley.text().to_string(), center))
                } else {
                    None
                }
            })
            .collect()
    }
    #[track_caller]
    fn until(&mut self, mut ready: impl FnMut(&Self) -> bool) {
        let end = Instant::now() + Duration::from_secs(8);
        loop {
            self.frame(vec![]);
            if ready(self) {
                return;
            }
            assert!(
                Instant::now() < end,
                "timeout: {:?}",
                self.app.bridge.as_ref().unwrap().lake_result
            );
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    fn click(&mut self, pos: Pos2) {
        for pressed in [true, false] {
            self.frame(vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    pressed,
                    button: egui::PointerButton::Primary,
                    modifiers: Default::default(),
                },
            ]);
        }
    }
    /// Preview now uses the same round play glyph in the list and on the
    /// lake. Match the rendered row by its accessible name and description.
    /// Exercise a press and release inside the actual, visible circle.
    fn preview_voice(&mut self, label: &str, voice: &str, fraction: f32) {
        self.ctx.enable_accesskit();
        let mut out = self.ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, self.viewport)),
                ..Default::default()
            },
            |ui| eframe::App::ui(&mut self.app, ui, &mut eframe::Frame::_new_kittest()),
        );
        out.textures_delta.clear();
        let tree = out.platform_output.accesskit_update.unwrap();
        let hits: Vec<_> = tree
            .nodes
            .iter()
            .filter_map(|(_, n)| {
                if n.role() != egui::accesskit::Role::Button
                    || n.is_disabled()
                    || n.label() != Some(label)
                    || n.description() != Some(voice)
                {
                    return None;
                }
                let b = n.bounds()?;
                Some(egui::Rect::from_min_max(
                    pos2(b.x0 as f32, b.y0 as f32),
                    pos2(b.x1 as f32, b.y1 as f32),
                ))
            })
            .collect();
        let &[button] = hits.as_slice() else {
            panic!("Expected a single preview target for {voice}: {hits:?}")
        };
        assert!(button.width() >= 39. && button.height() >= 43.);
        assert!(egui::Rect::from_min_size(Pos2::ZERO, self.viewport).contains_rect(button));
        assert!(out.shapes.iter().any(|s|matches!(&s.shape, Shape::Circle(c) if (c.center-button.center()).length()<=1. && c.radius>=14. && s.clip_rect.contains(button.center()))));
        self.click(pos2(
            button.left() + fraction * button.width(),
            button.center().y,
        ));
    }

    fn button(&mut self, label: &str, last: bool) {
        let mut labels = self.frame(vec![]);
        if last {
            labels.reverse();
        }
        let pos = labels
            .iter()
            .find(|(s, _)| s == label)
            .unwrap_or_else(|| panic!("missing {label}: {labels:?}"))
            .1;
        self.click(pos);
    }
    fn scroll_to_button(&mut self, label: &str) {
        let panel = danmaku_native_scene::panel_rect(
            self.ctx.content_rect(),
            danmaku_native_scene::Panel::Settings,
        );
        for _ in 0..40 {
            if let Some((_, pos)) = self
                .frame(vec![])
                .into_iter()
                .find(|(s, p)| s == label && p.y < panel.bottom() - 32.)
            {
                self.click(pos);
                return;
            }
            self.frame(vec![
                Event::PointerMoved(panel.center()),
                Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    phase: egui::TouchPhase::Move,
                    delta: vec2(0., -28.),
                    modifiers: Default::default(),
                },
            ]);
        }
        panic!("could not scroll to {label}");
    }
    fn result(&mut self) -> Result<(), String> {
        self.until(|lake| lake.app.bridge.as_ref().unwrap().lake_result.is_some());
        self.app
            .bridge
            .as_ref()
            .unwrap()
            .lake_result
            .clone()
            .unwrap()
    }
    fn audio(&mut self) -> Vec<f32> {
        let mut samples = Vec::new();
        let end = Instant::now() + Duration::from_secs(8);
        loop {
            let count = self.pcm.queued_samples();
            if count > 0 {
                let start = samples.len();
                samples.resize(start + count, 0.);
                self.pcm.fill_fixture_output(&mut samples[start..]);
            }
            self.frame(vec![]);
            if let Some(result) = &self.app.bridge.as_ref().unwrap().lake_result {
                assert!(result.is_ok(), "{result:?}");
                return samples;
            }
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    fn finish(self) {
        drop(self.app);
        self.cleanup.finish(Duration::from_secs(3)).unwrap();
    }
}

fn setup(parent: &std::path::Path) -> PathBuf {
    let preview = OfflinePreview::open_saved(Some(parent)).unwrap();
    let path = PathBuf::from(
        preview.snapshot_since(None).unwrap()["data_dir"]
            .as_str()
            .unwrap(),
    );
    drop(preview);
    let mut db = DataStore::open(&path).unwrap();
    let mut prefs = db.load_desktop_preferences().unwrap();
    prefs.native_welcome_dismissed = true;
    prefs.master_volume = 1.;
    prefs.muted = false;
    db.save_desktop_preferences(&prefs).unwrap();
    path
}

mod catalog_tests;
mod inline_tests;

#[test]
fn viewer_voice_buttons_use_selected_card_and_manage_closes_it() {
    let parent = tempfile::tempdir().unwrap();
    setup(parent.path());
    let mut lake = Lake::profile(parent.path().to_owned(), true);
    lake.app.options.deep = true;
    lake.until(|lake| !lake.app.bridge.as_ref().unwrap().pending);
    for _ in 0..50 {
        lake.frame(vec![]);
        std::thread::sleep(Duration::from_millis(2));
    }
    lake.button("绑定样例", false);
    lake.until(|lake| !lake.app.bridge.as_ref().unwrap().pending);
    lake.frame(vec![]);
    lake.button("试听称呼", false);
    assert!(lake.result().unwrap_err().contains("声音预设"));
    // The background archive also contains this name. Click the card editor.
    let session = lake
        .app
        .bridge
        .as_ref()
        .unwrap()
        .view
        .as_ref()
        .unwrap()
        .history
        .session();
    let alias = lake
        .ctx
        .read_response(egui::Id::new((
            session,
            "viewer-alias",
            danmakuvoice::ViewerOrigin::History(2),
        )))
        .unwrap();
    lake.click(alias.interact_rect.center());
    lake.frame(vec![Event::Text("小星".into())]);
    assert!(lake.app.aliases.has_drafts());
    lake.button("管理声音", false);
    lake.until(|lake| lake.app.voice_open);
    assert!(lake.app.voice_open);
    let view = lake.app.bridge.as_ref().unwrap().view.as_ref().unwrap();
    assert!(lake.app.history.voice_scope(&view.history).is_none());
    assert_eq!(view.readings.viewer_alias(Some(u64::MAX), "同名"), "小星");
    lake.finish();
}

#[test]
fn lake_dock_wheel_mute_and_empty_panel_tone_reach_sqlite_and_pcm() {
    let parent = tempfile::tempdir().unwrap();
    let path = setup(parent.path());
    let mut lake = Lake::new(parent.path().to_owned());
    lake.click(pos2(586., 645.));
    lake.until(|l| l.app.bridge.as_ref().unwrap().view.as_ref().unwrap().muted);
    lake.button("选择声音", false);
    lake.button("播放测试音", false);
    assert!(lake.result().unwrap_err().contains("静音"));
    lake.click(pos2(100., 170.));
    // Middle of the waterline in ff2747b's 1040 x 740 lake footer.
    let pos = pos2(586., 645.);
    let wheel = Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        phase: egui::TouchPhase::Move,
        delta: vec2(0., 1.),
        modifiers: Default::default(),
    };
    lake.frame(vec![Event::PointerMoved(pos), wheel.clone(), wheel]);
    lake.until(|l| l.app.bridge.as_ref().unwrap().view.as_ref().unwrap().volume == 10);
    assert!(!lake.app.options.deep);
    lake.button("选择声音", false);
    lake.button("播放测试音", false);
    assert!(lake.audio().iter().any(|x| x.abs() > 0.001));
    lake.button("播放测试音", false);
    lake.until(|l| l.pcm.queued_samples() > 0);
    lake.button("取消试听", false);
    assert!(lake.result().unwrap_err().contains("取消"));
    assert_eq!(lake.pcm.queued_samples(), 0);
    lake.button("播放测试音", false);
    assert!(lake.audio().iter().any(|sample| sample.abs() > 0.001));
    lake.finish();
    let prefs = DataStore::open(&path)
        .unwrap()
        .load_desktop_preferences()
        .unwrap();
    assert!(!prefs.muted);
    assert!((prefs.master_volume - 0.1).abs() < 0.00001);
}

#[test]
fn ordinary_picker_interruptions_disable_the_exiting_menu() {
    let parent = tempfile::tempdir().unwrap();
    setup(parent.path());
    let mut lake = Lake::new(parent.path().into());
    lake.app.reduced = false;
    let switch = lake
        .frame(vec![])
        .into_iter()
        .find(|(s, _)| s == "选择声音")
        .unwrap()
        .1;
    lake.click(switch);
    for _ in 0..5 {
        lake.frame(vec![]);
    }
    let speech = lake
        .app
        .bridge
        .as_ref()
        .unwrap()
        .view
        .as_ref()
        .unwrap()
        .speech;
    lake.button("播报", false);
    lake.until(|l| l.app.bridge.as_ref().unwrap().view.as_ref().unwrap().speech != speech);
    lake.click(switch);
    assert!(!lake.app.voice_open);
    assert!(lake.frame(vec![]).iter().any(|(s, _)| s == "NOW READING"));
    lake.click(switch);
    assert!(lake.app.voice_open);
    lake.click(pos2(100., 170.));
    assert!(!lake.app.voice_open);
    lake.app.reduced = true;
    assert!(!lake.frame(vec![]).iter().any(|(s, _)| s == "NOW READING"));
    lake.finish();
}

// The only endpoint in this temporary profile belongs to this test. Consume
// one bounded POST, verify the selected voice, and return known mono samples.
fn provider(listener: TcpListener, expected_text: &'static str) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        listener.set_nonblocking(true).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut socket = loop {
            match listener.accept() {
                Ok((s, _)) => break s,
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < deadline =>
                {
                    std::thread::sleep(Duration::from_millis(2))
                }
                Err(e) => panic!("{e}"),
            }
        };
        socket.set_nonblocking(false).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut reader = BufReader::new(&socket);
        let mut first = String::new();
        reader.read_line(&mut first).unwrap();
        assert!(first.starts_with("POST /tts/stream "));
        let mut length = None;
        loop {
            let mut line = String::new();
            assert!(reader.read_line(&mut line).unwrap() > 0);
            if line.trim().is_empty() {
                break;
            }
            if let Some((k, v)) = line.split_once(':')
                && k.eq_ignore_ascii_case("Content-Length")
            {
                length = Some(v.trim().parse::<usize>().unwrap())
            }
        }
        let len = length.unwrap();
        assert!(len < 8192);
        let mut data = vec![0; len];
        reader.read_exact(&mut data).unwrap();
        let body: serde_json::Value = serde_json::from_slice(&data).unwrap();
        assert_eq!(body["voice"], "second");
        assert_eq!(body["text"], expected_text);
        let pcm = [1024i16; 480];
        let mut wav = b"RIFF".to_vec();
        wav.extend_from_slice(&(36 + 960u32).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes()); // PCM format chunk length
        wav.extend_from_slice(&1u16.to_le_bytes()); // signed PCM
        wav.extend_from_slice(&1u16.to_le_bytes()); // mono
        wav.extend_from_slice(&24_000u32.to_le_bytes());
        wav.extend_from_slice(&48_000u32.to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes()); // block alignment
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&960u32.to_le_bytes());
        for sample in pcm {
            wav.extend_from_slice(&sample.to_le_bytes());
        }
        write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",wav.len()).unwrap();
        socket.write_all(&wav).unwrap();
    })
}

#[test]
fn lake_preview_selected_voice_reaches_memory_without_changing_default() {
    let parent = tempfile::tempdir().unwrap();
    let path = setup(parent.path());
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let mut db = DataStore::open(&path).unwrap();
    db.save_connection(&ServiceConnection {
        id: "loopback".into(),
        name: "Synthetic".into(),
        settings: ConnectionSettings::Dots {
            endpoint: format!("http://{}", listener.local_addr().unwrap()),
            timeout_secs: 5,
        },
        has_credential: false,
    })
    .unwrap();
    for id in ["first", "second"] {
        db.save_preset(&VoicePreset {
            id: id.into(),
            name: id.into(),
            connection_id: "loopback".into(),
            provider: Provider::Dots,
            voice_id: id.into(),
            speed: 1.,
            volume: 1.,
            sovits: None,
        })
        .unwrap();
    }
    let mut rules = db.load_rules().unwrap();
    rules.default_preset_id = Some("first".into());
    db.save_rules(&rules).unwrap();
    drop(db);
    let server = provider(listener.try_clone().unwrap(), "你好，欢迎来到直播间。");
    let mut lake = Lake::new(parent.path().into());
    lake.button("first", false);
    // Pick the Preview button on the same row as the nondefault voice.
    let labels = lake.frame(vec![]);
    let y = labels.iter().find(|(s, _)| s == "second").unwrap().1.y;
    let panel = crate::voices::picker_rect(lake.ctx.content_rect(), 2, false, false);
    let pos = pos2(panel.right() - 40., y);
    lake.frame(vec![Event::PointerMoved(pos)]);
    lake.click(pos);
    let samples = lake.audio();
    assert!(samples.iter().any(|s| s.abs() > 0.01), "silent PCM");
    server.join().unwrap();
    lake.button("管理声音", false);
    lake.button("second", true);
    assert_eq!(lake.app.editing_preset.as_deref(), Some("second"));
    lake.button("你好，欢迎来到直播间。", false);
    lake.frame(vec![
        Event::Key {
            key: egui::Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::CTRL | egui::Modifiers::COMMAND,
        },
        Event::Text("Selected voice sample".into()),
    ]);
    let server = provider(listener.try_clone().unwrap(), "Selected voice sample");
    lake.preview_voice("试听", "second", 0.94);
    assert!(lake.audio().iter().any(|s| s.abs() > 0.01));
    server.join().unwrap();

    lake.frame(vec![Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }]);
    assert!(lake.app.editing_preset.is_none() && lake.app.voice_open);
    let drawer = danmaku_native_scene::panel_rect(
        lake.ctx.content_rect(),
        danmaku_native_scene::Panel::Settings,
    );
    let close = drawer.right_top() + egui::vec2(-39., 41.);
    lake.frame(vec![Event::PointerMoved(close)]);
    lake.click(close);
    lake.until(|lake| !lake.app.drawer && !lake.app.voice_open);
    lake.button("first", false);
    let labels = lake.frame(vec![]);
    let y = labels.iter().find(|(s, _)| s == "second").unwrap().1.y;
    let pos = pos2(panel.right() - 40., y);
    let server = provider(listener, "Selected voice sample");
    lake.frame(vec![Event::PointerMoved(pos)]);
    lake.click(pos);
    assert!(lake.audio().iter().any(|s| s.abs() > 0.01));
    server.join().unwrap();
    lake.button("管理声音", false);
    lake.button("恢复示例", false);
    assert!(lake.app.audition_text.is_none());
    assert!(
        lake.frame(vec![])
            .iter()
            .any(|(s, _)| s == "你好，欢迎来到直播间。")
    );
    lake.finish();
    assert_eq!(
        DataStore::open(&path)
            .unwrap()
            .load_rules()
            .unwrap()
            .default_preset_id
            .as_deref(),
        Some("first")
    );
}

#[test]
fn ordinary_doubao_scan_click_reaches_confirmed_sqlite_after_retry() {
    let parent = tempfile::tempdir().unwrap();
    let path = setup(parent.path());
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        listener.set_nonblocking(true).unwrap();
        let deadline = Instant::now() + Duration::from_secs(16);
        for poll in [false, false, true] {
            let mut socket = loop {
                match listener.accept() {
                    Ok((s, _)) => break s,
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            && Instant::now() < deadline =>
                    {
                        std::thread::sleep(Duration::from_millis(2))
                    }
                    Err(e) => panic!("{e}"),
                }
            };
            socket.set_nonblocking(false).unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut reader = BufReader::new(&socket);
            let mut first = String::new();
            reader.read_line(&mut first).unwrap();
            let (path, body, header) = if poll {
                (
                    "check_qrconnect",
                    r#"{"data":{"status":"confirmed"}}"#,
                    "Set-Cookie: sessionid=synthetic-for-native; Path=/\r\n",
                )
            } else {
                (
                    "get_qrcode",
                    r#"{"data":{"token":"synthetic","qrcode_index_url":"https://example.invalid/fixture"}}"#,
                    "",
                )
            };
            assert!(first.starts_with(&format!("GET /passport/web/{path}/?")));
            loop {
                let mut line = String::new();
                assert!(reader.read_line(&mut line).unwrap() > 0);
                if line.trim().is_empty() {
                    break;
                }
            }
            write!(
                socket,
                "HTTP/1.1 200 OK\r\n{header}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        }
    });
    let mut lake = Lake::new(parent.path().into());
    lake.app.bridge.as_mut().unwrap().doubao_scan.fixture_port = Some(port);
    lake.button("选择声音", false);
    lake.button("添加声音", false);
    for retry in [false, true] {
        lake.button("豆包扫码登录", false);
        let deadline = Instant::now() + Duration::from_secs(5);
        while !lake.frame(vec![]).iter().any(|(s, _)| s == "使用豆包扫码") {
            assert!(Instant::now() < deadline, "QR did not render");
            std::thread::sleep(Duration::from_millis(2));
        }
        if !retry {
            lake.button("取消扫码", false);
            assert!(lake.frame(vec![]).iter().any(|(s, _)| s == "扫码已取消"));
        }
    }
    lake.until(|l| {
        l.app
            .bridge
            .as_ref()
            .unwrap()
            .view
            .as_ref()
            .unwrap()
            .voices
            .current_name()
            .is_some()
    });
    assert!(lake.frame(vec![]).iter().any(|(s, _)| s == "豆包已连接"));
    lake.finish();
    server.join().unwrap();
    let db = DataStore::open(&path).unwrap();
    assert!(
        db.connections()
            .unwrap()
            .iter()
            .any(|c| c.settings.provider() == Provider::Doubao && c.has_credential)
    );
    let preferred = db.load_rules().unwrap().default_preset_id.unwrap();
    assert!(
        db.presets()
            .unwrap()
            .iter()
            .any(|p| p.id == preferred && p.provider == Provider::Doubao)
    );
}

#[cfg(windows)]
mod local_service_tests;

#[test]
fn ordinary_official_doubao_window_handles_refusal_close_and_confirmed_retry() {
    let parent = tempfile::tempdir().unwrap();
    let path = setup(parent.path());
    let mut lake = Lake::new(parent.path().into());
    lake.button("选择声音", false);
    lake.button("添加声音", false);
    for (host, success) in [
        (
            (|_| Err("合成授权窗打开失败".into())) as crate::doubao_scan::WebHost,
            false,
        ),
        (|_| Ok(false), false),
        (
            |login| login.confirm(b"sessionid=official-window-fixture"),
            true,
        ),
    ] {
        lake.app.bridge.as_mut().unwrap().doubao_scan.fixture_host = Some(host);
        lake.button("官方网页登录", false);
        lake.until(|l| !l.app.bridge.as_ref().unwrap().doubao_scan.active());
        let db = DataStore::open(&path).unwrap();
        assert_eq!(
            db.connections()
                .unwrap()
                .iter()
                .any(|c| c.settings.provider() == Provider::Doubao && c.has_credential),
            success
        );
    }
    lake.until(|l| {
        l.app
            .bridge
            .as_ref()
            .unwrap()
            .view
            .as_ref()
            .unwrap()
            .voices
            .current_name()
            .is_some()
    });
    static OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    lake.app.bridge.as_mut().unwrap().doubao_scan.fixture_host = Some(|login| {
        OPEN.store(true, std::sync::atomic::Ordering::Release);
        let deadline = Instant::now() + Duration::from_secs(4);
        while !login.cancelled() {
            assert!(
                Instant::now() < deadline,
                "close failed to cancel authorization"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!login.confirm(b"sessionid=late-fixture")?);
        Ok(false)
    });
    lake.button("官方网页登录", false);
    lake.until(|_| OPEN.load(std::sync::atomic::Ordering::Acquire));
    lake.finish();
    let db = DataStore::open(&path).unwrap();
    let id = db
        .connections()
        .unwrap()
        .into_iter()
        .find(|c| c.settings.provider() == Provider::Doubao)
        .unwrap()
        .id;
    assert_eq!(
        db.connection_credential(&id).unwrap().unwrap().as_bytes(),
        b"sessionid=official-window-fixture"
    );
}
