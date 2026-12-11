//! Optional official sign-in window. Loaded only on an explicit web sign-in.
//! No IPC handlers, script injection, persistent browser data or external opener.
#![cfg(windows)]
#[path = "../../desktop/src/doubao_web_policy.rs"]
mod policy;
use std::{
    ffi::c_void,
    time::{Duration, Instant},
};
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoop, EventLoopBuilder},
    platform::{run_return::EventLoopExtRunReturn, windows::EventLoopBuilderExtWindows},
    window::{Window, WindowBuilder},
};

type Cancelled = extern "system" fn(*mut c_void) -> bool;
type Confirmed = extern "system" fn(*mut c_void, *const u8, usize) -> bool;

/// Called on a dedicated thread. Return 0 after a confirmed save, 1 on
/// dismissal, or 2 on a window error. Callbacks are synchronous and never
/// retained. Their context belongs to the caller for the duration of this call.
#[unsafe(no_mangle)]
pub extern "system" fn dv_doubao_window_v1(
    context: *mut c_void,
    english: bool,
    cancelled: Cancelled,
    confirmed: Confirmed,
) -> i32 {
    std::panic::catch_unwind(|| show(context, english, cancelled, confirmed))
        .ok()
        .and_then(Result::ok)
        .unwrap_or(2)
}

fn show(
    context: *mut c_void,
    english: bool,
    cancelled: Cancelled,
    confirmed: Confirmed,
) -> Result<i32, Box<dyn std::error::Error>> {
    if cancelled(context) {
        return Ok(1);
    }
    let directory = tempfile::Builder::new()
        .prefix("danmakuvoice-auth-")
        .tempdir()?;
    let mut browser = wry::WebContext::new(Some(directory.path().to_owned()));
    let mut events = EventLoopBuilder::new().with_any_thread(true).build();
    let window = WindowBuilder::new()
        .with_title(if english {
            "Doubao official sign-in"
        } else {
            "豆包官方网页登录"
        })
        .with_inner_size(LogicalSize::new(1040., 760.))
        .with_min_inner_size(LogicalSize::new(720., 560.))
        .build(&events)?;
    let result = run_dialog(
        &window,
        &mut browser,
        &mut events,
        context,
        cancelled,
        confirmed,
    );
    // On Windows Tao's Window::drop posts a message to the creating thread.
    // Returning that thread to the blocking pool without dispatching it leaves
    // a visible window with no event loop, even after the UI reports cancel.
    // Also run this path if WebView creation failed.
    window.set_visible(false);
    let id = window.id();
    drop(window);
    let deadline = Instant::now() + Duration::from_secs(1);
    events.run_return(|event, _, flow| {
        *flow = if matches!(
            event,
            Event::WindowEvent {
                window_id,
                event: WindowEvent::Destroyed,
                ..
            } if window_id == id
        ) || Instant::now() >= deadline
        {
            ControlFlow::Exit
        } else {
            ControlFlow::WaitUntil(deadline)
        };
    });
    drop(browser);
    result
}

fn run_dialog(
    window: &Window,
    browser: &mut wry::WebContext,
    events: &mut EventLoop<()>,
    context: *mut c_void,
    cancelled: Cancelled,
    confirmed: Confirmed,
) -> Result<i32, Box<dyn std::error::Error>> {
    let web = wry::WebViewBuilder::new_with_web_context(browser)
        .with_url(policy::LOGIN_URL)
        .with_incognito(true)
        .with_devtools(false)
        .with_navigation_handler(|url| {
            url::Url::parse(&url).is_ok_and(|u| policy::is_allowed_login_navigation(&u))
        })
        .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
        .with_download_started_handler(|_, _| false)
        .build(window)?;
    let mut next = Instant::now() + Duration::from_millis(1200);
    let mut settling = false;
    let mut exit = 1;
    events.run_return(|event, _, flow| {
        let now = Instant::now();
        *flow = ControlFlow::WaitUntil(now + Duration::from_millis(100));
        if cancelled(context)
            || matches!(
                event,
                Event::WindowEvent {
                    event: WindowEvent::CloseRequested,
                    ..
                }
            )
        {
            *flow = ControlFlow::Exit;
            return;
        }
        if !matches!(event, Event::MainEventsCleared) || now < next {
            return;
        }
        next = now + Duration::from_millis(1200);
        let Ok(cookies) = web.cookies_for_url(policy::COOKIE_URL) else {
            return;
        };
        let header =
            policy::extract_doubao_cookie_header(cookies.iter().map(|c| (c.name(), c.value())));
        match header {
            Ok(Some(value)) if settling => {
                if !cancelled(context) && confirmed(context, value.as_ptr(), value.len()) {
                    exit = 0;
                }
                *flow = ControlFlow::Exit;
            }
            Ok(Some(_)) => {
                settling = true;
                next = now + Duration::from_millis(600);
            }
            Ok(None) => settling = false,
            Err(_) => {
                exit = 2;
                *flow = ControlFlow::Exit;
            }
        }
    });
    let _ = web.clear_all_browsing_data();
    drop(web);
    Ok(exit)
}
