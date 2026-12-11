use super::*;
use danmakuvoice::preview_presets::LocalServiceKind;

fn configure(parent: &std::path::Path, listener: &TcpListener) {
    let mut db = DataStore::open(setup(parent)).unwrap();
    db.save_connection(&ServiceConnection {
        id: "test-gpt".into(),
        name: "Fixture".into(),
        settings: ConnectionSettings::GptSovits {
            endpoint: format!("http://{}", listener.local_addr().unwrap()),
            timeout_secs: 5,
        },
        has_credential: false,
    })
    .unwrap();
}

fn wait_label(lake: &mut Lake, label: &str) {
    let end = Instant::now() + Duration::from_secs(12);
    loop {
        let labels = lake.frame(vec![]);
        if labels.iter().any(|(s, _)| s.contains(label))
            && !lake.app.bridge.as_ref().unwrap().pending
        {
            return;
        }
        assert!(
            Instant::now() < end,
            "missing {label}: {labels:?}, error {:?}",
            lake.app.bridge.as_ref().unwrap().error
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn native_local_service_check_start_external_stop_and_timeout() {
    let parent = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    configure(parent.path(), &listener);
    listener.set_nonblocking(true).unwrap();
    let worker = std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(15);
        let mut reads = 0;
        while reads < 3 {
            let (mut socket, _) = match listener.accept() {
                Ok(pair) => pair,
                Err(err)
                    if err.kind() == std::io::ErrorKind::WouldBlock
                        && Instant::now() < deadline =>
                {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                }
                Err(err) => panic!("probe: {err}"),
            };
            socket.set_nonblocking(false).unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut request = String::new();
            BufReader::new(&socket).read_line(&mut request).unwrap();
            if request.is_empty() {
                continue;
            }
            assert!(request.starts_with("GET /kinoko/status "));
            reads += 1;
            if reads == 3 {
                std::thread::sleep(Duration::from_secs(2));
                continue;
            }
            let body =
                r#"{"protocol":1,"atomic_model_selection":true,"resident_model_reuse":true}"#;
            write!(
                socket,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        }
    });
    let mut lake = Lake::new(parent.path().into());
    lake.button("选择声音", false);
    lake.button("管理声音", false);
    lake.scroll_to_button("检查");
    wait_label(&mut lake, "健康检查已就绪");
    lake.scroll_to_button("停止");
    assert!(!lake.app.bridge.as_ref().unwrap().pending);
    lake.scroll_to_button("启动");
    wait_label(&mut lake, "本地服务已就绪");
    lake.scroll_to_button("检查");
    wait_label(&mut lake, "超时");
    lake.finish();
    worker.join().unwrap();
}

#[test]
fn native_local_service_owned_stop_and_close_release_process() {
    use std::os::windows::fs::OpenOptionsExt;
    let parent = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    configure(parent.path(), &listener);
    let root = parent.path().join("synthetic-service");
    std::fs::create_dir_all(root.join("runtime")).unwrap();
    std::fs::create_dir_all(root.join("GPT_SoVITS/configs")).unwrap();
    std::fs::write(root.join("api_v2.py"), b"fixture").unwrap();
    std::fs::write(root.join("GPT_SoVITS/configs/tts_infer.yaml"), b"fixture").unwrap();
    // This process only holds a marker file, allowing the test to observe reaping.
    let src = root.join("fixture.rs");
    std::fs::write(&src,r#"use std::os::windows::fs::OpenOptionsExt;
fn main() {
    let _marker=std::fs::OpenOptions::new().create(true).truncate(true).write(true).share_mode(0).open("owned.marker").unwrap();
    std::thread::sleep(std::time::Duration::from_secs(40));
}"#).unwrap();
    assert!(
        std::process::Command::new("rustc")
            .arg(src)
            .arg("-o")
            .arg(root.join("runtime/python.exe"))
            .status()
            .unwrap()
            .success()
    );
    let profile = OfflinePreview::open_saved(Some(parent.path())).unwrap();
    let rev = profile.snapshot_since(None).unwrap()["config_revision"]
        .as_u64()
        .unwrap();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(profile.save_local_directory(
            rev,
            LocalServiceKind::GptSovits,
            Some(root.clone()),
        ))
        .unwrap();
    drop(profile);
    drop(listener);
    let marker = root.join("owned.marker");
    let mut lake = Lake::new(parent.path().into());
    lake.button("选择声音", false);
    lake.button("管理声音", false);
    for stop in [true, false] {
        lake.scroll_to_button("启动");
        let end = Instant::now() + Duration::from_secs(10);
        while !marker.exists() {
            lake.frame(vec![]);
            assert!(Instant::now() < end, "child did not start");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(
            std::fs::File::open(&marker).unwrap_err().raw_os_error(),
            Some(32)
        );
        if stop {
            wait_label(&mut lake, "服务正在加载模型");
            lake.scroll_to_button("停止");
            wait_label(&mut lake, "本次会话已暂停");
            std::fs::remove_file(&marker).unwrap();
        }
    }
    lake.finish();
    std::fs::OpenOptions::new()
        .write(true)
        .share_mode(0)
        .open(marker)
        .unwrap();
}
