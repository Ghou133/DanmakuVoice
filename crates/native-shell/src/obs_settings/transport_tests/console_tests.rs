use super::*;
use std::{
    io::{Read, Write},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

struct Platform {
    port: u16,
    done: Arc<AtomicBool>,
    server: thread::JoinHandle<Vec<String>>,
}

impl Platform {
    fn open(mut reply: impl FnMut(&str, &str) -> Value + Send + 'static) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();
        let done = Arc::new(AtomicBool::new(false));
        let stop = done.clone();
        let server = thread::spawn(move || {
            let mut writes = vec![];
            while !stop.load(Ordering::Acquire) {
                let Ok((mut socket, _)) = listener.accept() else {
                    thread::sleep(Duration::from_millis(2));
                    continue;
                };
                socket.set_nonblocking(false).unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut bytes = vec![];
                let (path, body) = loop {
                    let mut buf = [0; 4096];
                    let n = socket.read(&mut buf).unwrap();
                    assert!(n > 0);
                    bytes.extend_from_slice(&buf[..n]);
                    if let Some(pos) = bytes.windows(4).position(|v| v == b"\r\n\r\n") {
                        let headers = String::from_utf8_lossy(&bytes[..pos]);
                        let length = headers
                            .to_ascii_lowercase()
                            .lines()
                            .find_map(|v| {
                                v.strip_prefix("content-length: ")
                                    .and_then(|n| n.parse::<usize>().ok())
                            })
                            .unwrap_or(0);
                        if bytes.len() >= pos + 4 + length {
                            let path = headers
                                .split_whitespace()
                                .nth(1)
                                .unwrap()
                                .split('?')
                                .next()
                                .unwrap()
                                .to_owned();
                            if headers.starts_with("POST ") {
                                writes.push(path.clone());
                            }
                            break (path, String::from_utf8(bytes[pos + 4..].to_vec()).unwrap());
                        }
                    }
                };
                let data = reply(&path, &body).to_string();
                let _ = write!(
                    socket,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    data.len(),
                    data
                );
            }
            writes
        });
        Self { port, done, server }
    }
    fn finish(self) -> Vec<String> {
        self.done.store(true, Ordering::Release);
        self.server.join().unwrap()
    }
}

fn common(path: &str, live: bool) -> Value {
    match path {
        "/room/v2/Room/room_id_by_uid" => json!({"code":0,"data":{"room_id":123}}),
        "/room/v1/Room/get_info" => {
            json!({"code":0,"data":{"uid":42,"room_id":123,"title":"Fixture title","parent_area_id":2,"area_id":86,"live_status":u8::from(live)}})
        }
        "/room/v1/Area/getList" => {
            json!({"code":0,"data":[{"id":"2","name":"Fixtures","list":[{"id":"86","name":"First","lock_status":"0"},{"id":"87","name":"Second","lock_status":"0"}]}]})
        }
        p if p.ends_with("getHomePageLiveVersion") => {
            json!({"code":0,"data":{"build":9999,"curr_version":"9.9.9"}})
        }
        _ => panic!("unexpected platform request {path}"),
    }
}

fn ready() -> Value {
    json!({"code":0,"data":{"rtmp":{"addr":"rtmp://live-push.bilivideo.com/fixture/","code":"?streamname=fixture-only&key=placeholder"}}})
}

fn enter_console(port: u16, obs: u16) -> Window {
    let mut w = Window::profile(obs, Some(port));
    w.console = true;
    w.click("开播台");
    w.click("读取本人直播间");
    w.wait();
    assert!(w.locate("本人直播间 123 · 未开播").is_some());
    w
}

#[test]
fn ordinary_console_keeps_failed_draft_and_platform_results_on_obs_failure() {
    let mut attempts = 0;
    let mut live = false;
    let platform = Platform::open(move |path, body| match path {
        "/room/v1/Room/update" => {
            assert!(
                body.contains("room_id=123")
                    && body.contains("area_id=87")
                    && body.contains("title=Edited")
            );
            attempts += 1;
            json!({"code":if attempts==1{-400}else{0}})
        }
        "/room/v1/Room/startLive" => {
            assert!(body.contains("room_id=123"));
            live = true;
            ready()
        }
        "/room/v1/Room/stopLive" => {
            assert!(body.contains("room_id=123"));
            live = false;
            json!({"code":0})
        }
        p => common(p, live),
    });
    let obs = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = obs.local_addr().unwrap().port();
    let disconnect = thread::spawn(move || drop(obs.accept().unwrap()));
    let mut w = enter_console(platform.port, port);
    w.click("Fixture title");
    w.frame(vec![
        Event::Key {
            key: Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        },
        Event::Text("Edited".into()),
    ]);
    w.click("Fixtures / First");
    w.click("Fixtures / Second");
    w.click("保存标题与分区");
    w.wait();
    assert!(w.locate("Edited").is_some());
    assert!(!w.bridge.console_pane.message.is_empty());
    w.click("开播");
    w.wait();
    assert!(w.locate("本人直播间 123 · 直播中").is_some());
    assert!(
        w.bridge
            .console_pane
            .message
            .contains("平台已开播，OBS 联动失败")
    );
    w.click("下播");
    w.wait();
    assert!(w.locate("本人直播间 123 · 未开播").is_some());
    assert!(
        w.bridge
            .console_pane
            .message
            .contains("平台已下播，OBS 联动失败")
    );
    disconnect.join().unwrap();
    w.finish();
    let writes = platform.finish();
    assert_eq!(
        writes,
        [
            "/room/v1/Room/update",
            "/room/v1/Room/update",
            "/room/v1/Room/startLive",
            "/room/v1/Room/stopLive"
        ]
    );
}

fn face_response(code: u64, voucher: bool) -> Value {
    match (code, voucher) {
        (60024, _) => json!({"code":60024,"data":{"qr":"https://live.bilibili.com/fixture-qr"}}),
        (60043, true) => {
            json!({"code":60043,"data":{"risk_extra":{"v_voucher":"prefix00ABCDEFGHIJKLMNOPQRSTUVWXYZ"}}})
        }
        _ => json!({"code":60043,"data":{}}),
    }
}

#[test]
fn native_face_poll_resumes_once_and_only_explicit_reveal_paints_the_key() {
    for code in [60024, 60043] {
        let mut starts = 0;
        let platform = Platform::open(move |path, _| match path {
            "/room/v1/Room/startLive" => {
                starts += 1;
                if starts == 1 {
                    face_response(code, true)
                } else {
                    ready()
                }
            }
            "/x/gaia-vgate/v2/register" => {
                json!({"code":0,"data":{"content":"MTc5MzgwMDAwMHxmaXh0dXJlfDEwNTA2MzJ8dXRidFRCUlF3VUJidXo1NytkNk4xS1RXdFJjUVdvZ2ZGK3RoT1BQWmxNMjBodndZQzF1UEExdTA="}})
            }
            "/x/gaia-vgate/v2/validatePreCheck" => json!({"code":0,"data":{"status":1}}),
            "/xlive/app-blink/v1/preLive/IsUserIdentifiedByFaceAuth" => {
                json!({"code":0,"data":{"is_identified":true}})
            }
            p => common(p, false),
        });
        let mut w = enter_console(platform.port, 1);
        w.click("开播");
        w.wait();
        assert!(w.locate("请使用哔哩哔哩完成本人验证").is_some());
        thread::sleep(Duration::from_millis(5050));
        w.frame(vec![]);
        assert!(w.bridge.pending);
        w.wait();
        w.frame(vec![]);
        assert!(w.bridge.pending);
        w.wait();
        let key = "?streamname=fixture-only&key=placeholder";
        assert!(w.locate(key).is_none());
        w.click("临时显示推流信息");
        w.wait();
        assert!(w.locate(key).is_some());
        w.click("关闭开播台");
        w.wait();
        w.click("开播台");
        assert!(w.locate(key).is_none() && w.locate("临时显示推流信息").is_none());
        w.finish();
        let writes = platform.finish();
        assert_eq!(
            writes.iter().filter(|p| p.ends_with("startLive")).count(),
            2
        );
        assert_eq!(
            writes
                .iter()
                .filter(|p| p.ends_with("validatePreCheck")
                    || p.ends_with("IsUserIdentifiedByFaceAuth"))
                .count(),
            1
        );
    }
}

#[test]
fn manual_challenge_and_cancel_never_schedule_a_check_or_restart() {
    let platform = Platform::open(|path, _| match path {
        "/room/v1/Room/startLive" => face_response(60043, false),
        p => common(p, false),
    });
    let mut w = enter_console(platform.port, 1);
    w.click("开播");
    w.wait();
    assert!(w.locate("已完成验证，手动重试开播").is_some());
    thread::sleep(Duration::from_millis(5050));
    w.frame(vec![]);
    assert!(!w.bridge.pending);
    w.click("取消验证");
    w.wait();
    assert!(w.locate("请使用哔哩哔哩完成本人验证").is_none());
    w.finish();
    assert_eq!(platform.finish(), ["/room/v1/Room/startLive"]);
}

#[test]
fn repeated_face_challenge_after_verified_resume_waits_for_manual_action() {
    let platform = Platform::open(|path, _| match path {
        "/room/v1/Room/startLive" => face_response(60024, false),
        "/xlive/app-blink/v1/preLive/IsUserIdentifiedByFaceAuth" => {
            json!({"code":0,"data":{"is_identified":true}})
        }
        p => common(p, false),
    });
    let mut w = enter_console(platform.port, 1);
    w.click("开播");
    w.wait();
    thread::sleep(Duration::from_millis(5050));
    w.frame(vec![]);
    w.wait();
    w.frame(vec![]);
    w.wait();
    assert!(w.locate("已完成验证，手动重试开播").is_some());
    thread::sleep(Duration::from_millis(5050));
    w.frame(vec![]);
    assert!(!w.bridge.pending);
    w.finish();
    let writes = platform.finish();
    assert_eq!(
        writes.iter().filter(|p| p.ends_with("startLive")).count(),
        2
    );
    assert_eq!(
        writes
            .iter()
            .filter(|p| p.ends_with("IsUserIdentifiedByFaceAuth"))
            .count(),
        1
    );
}

#[test]
fn native_start_preserves_an_active_obs_output_and_its_destination() {
    let platform = Platform::open(|path, _| match path {
        "/room/v1/Room/startLive" => ready(),
        p => common(p, false),
    });
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let obs = listener.local_addr().unwrap().port();
    let requests = thread::spawn(move || serve(listener, vec![Exchange::Simple, Exchange::Simple]));
    let mut w = enter_console(platform.port, obs);
    let view = w.bridge.view.as_ref().unwrap();
    w.bridge.save_obs(ObsSettingsEdit {
        revision: view.revision,
        settings: ObsSettings {
            auto_launch: false,
            ..view.obs_settings.clone()
        },
    });
    w.wait();
    w.click("开播");
    w.wait();
    assert!(
        w.locate("已开播。OBS 正在推流，已保留原推流设置。")
            .is_some()
    );
    let calls = requests.join().unwrap();
    assert_eq!(
        calls
            .iter()
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>(),
        ["GetStreamStatus", "GetStreamStatus"]
    );
    w.finish();
    assert_eq!(platform.finish(), ["/room/v1/Room/startLive"]);
}
