//! Loopback-only QA responses. No catalog request or generated asset leaves
//! the process. The probe records only how many synthetic sends arrived.
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::{
    Mutex,
    atomic::{AtomicU64, Ordering},
};
use tokio::io::{AsyncBufReadExt, AsyncReadExt};

pub(crate) const PREFIX: &str = "https://i0.hdslb.com/bfs/dmv-resident-only/";

#[derive(Deserialize, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Mode {
    Empty,
    Catalog,
    Blocked,
    Slow,
    Broken,
    Partial,
}
static MODE: Mutex<Mode> = Mutex::new(Mode::Empty);
static POSTS: AtomicU64 = AtomicU64::new(0);

pub(crate) fn set(mode: Mode) {
    *MODE.lock().unwrap() = mode;
}

pub(crate) fn sent() -> u64 {
    POSTS.load(Ordering::Acquire)
}

pub(crate) fn account() -> Value {
    if matches!(*MODE.lock().unwrap(), Mode::Broken | Mode::Partial) {
        json!({"code":-400})
    } else {
        json!({"code":0,"data":{"packages":[]}})
    }
}

pub(crate) async fn catalog() -> Value {
    let mode = *MODE.lock().unwrap();
    match mode {
        Mode::Empty => return json!({"code":0,"data":{"data":[]}}),
        Mode::Broken => return json!({"code":-400}),
        Mode::Slow => tokio::time::sleep(std::time::Duration::from_millis(1450)).await,
        _ => {}
    }
    let pack = |name: &str, offset: usize, count| {
        let items = (0..count)
            .map(|index| {
                let n = offset + index;
                let label = [
                    "开心", "害羞", "星星", "晚安", "悄悄", "收到", "好耶", "眨眼", "午后", "谢谢",
                ][n % 10];
                json!({"emoji":format!("{label} {n}"),"emoticon_unique":format!("resident-{n}"),
                   "url":format!("{PREFIX}{n}.png"),"perm":u8::from(n!=1),
                   "unlock_show_text":if n==1 {"仅限本房间粉丝"} else {""}})
            })
            .collect::<Vec<_>>();
        json!({"pkg_name":name,"pkg_type":1,"emoticons":items})
    };
    json!({"code":0,"data":{"data":[pack("湖畔",0,12),pack("晚安电台",20,6),pack("小小的月亮和一串很长很长的名字",40,38)]}})
}

pub(crate) async fn post(mut stream: impl tokio::io::AsyncBufRead + Unpin) -> Value {
    // Consume a bounded local POST before replying. Never log its contents.
    let mut length = None;
    let mut header = String::new();
    while let Ok(n) = stream.read_line(&mut header).await {
        if n == 0 || header == "\r\n" {
            break;
        }
        if let Some((key, value)) = header.split_once(':')
            && key.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse::<usize>().ok();
        }
        header.clear();
    }
    let Some(size @ 1..=8192) = length else {
        return json!({"code":-400});
    };
    if stream.read_exact(&mut vec![0; size]).await.is_err() {
        return json!({"code":-400});
    }
    POSTS.fetch_add(1, Ordering::Release);
    match *MODE.lock().unwrap() {
        Mode::Blocked => json!({"code":0,"msg":"f"}),
        Mode::Empty | Mode::Broken => json!({"code":-400}),
        _ => json!({"code":0}),
    }
}

pub(crate) fn image(url: &reqwest::Url) -> Option<Vec<u8>> {
    let i = url
        .as_str()
        .strip_prefix(PREFIX)?
        .strip_suffix(".png")?
        .parse::<usize>()
        .ok()?;
    if i == 9 || i >= 80 {
        return None;
    }
    let colors = [
        [255, 204, 214],
        [187, 210, 252],
        [251, 222, 161],
        [199, 190, 255],
        [152, 228, 221],
    ];
    let [a, b, c] = colors[i % colors.len()];
    let face = image::RgbaImage::from_fn(96, 96, |x, y| {
        let (x, y) = (x as f32 - 47.5, y as f32 - 49.);
        let dx = x.abs();
        let ink = [61, 50, 96, 255];
        let color =
            if x * x + y * y > 40. * 40. && (dx - 24.).powi(2) + (y + 26.).powi(2) > 16. * 16. {
                [0, 0, 0, 0]
            } else if ((dx - 15.).abs() < 3.2
                && (y + 2.).abs()
                    < if (i + usize::from(x < 0.)).is_multiple_of(3) {
                        1.6
                    } else {
                        5.
                    })
                || (dx < 8. && (y - (13. + 0.03 * (i % 3) as f32 * (64. - x * x))).abs() < 1.6)
            {
                ink
            } else if (dx - 23.).powi(2) / 50. + (y - 9.).powi(2) / 18. < 1. {
                [238, 144, 172, 255]
            } else {
                [a, b, c, 255]
            };
        image::Rgba(color)
    });
    let mut encoded = std::io::Cursor::new(Vec::new());
    face.write_to(&mut encoded, image::ImageFormat::Png).ok()?;
    Some(encoded.into_inner())
}
