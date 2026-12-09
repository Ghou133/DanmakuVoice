//! Loopback HTTP replies for offscreen tests of authenticated native controls.
use serde_json::Value;
use std::{
    io::{Read, Write},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use std::{net::TcpListener, thread, time::Duration};

pub(crate) struct Platform {
    pub(crate) port: u16,
    done: Arc<AtomicBool>,
    server: thread::JoinHandle<Vec<String>>,
}

impl Platform {
    pub(crate) fn open(mut reply: impl FnMut(&str, &str) -> Value + Send + 'static) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let address = listener.local_addr().unwrap();
        assert!(address.ip().is_loopback());
        let port = address.port();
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
    pub(crate) fn finish(self) -> Vec<String> {
        self.done.store(true, Ordering::Release);
        self.server.join().unwrap()
    }
}
