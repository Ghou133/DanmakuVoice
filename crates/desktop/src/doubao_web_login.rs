//! Isolated official Doubao web sign-in window.
//!
//! Opens `https://www.doubao.com/chat/` in a separate, incognito WebView2
//! window with no Tauri IPC permissions (`capabilities/main.json` grants IPC
//! only to `main`). Users complete official sign-in, CAPTCHA or secondary
//! verification directly on Doubao's own page, after which the session Cookie
//! is validated, saved to the local DPAPI store, and the temporary window is
//! cleared and closed.

use std::time::Duration;

use danmakuvoice_engine::diagnostics::{DiagnosticCode, record};
use tauri::{Emitter, Manager};
use url::Url;
use zeroize::Zeroizing;

use danmakuvoice_desktop_core::app::Application;

pub const WINDOW_LABEL: &str = "doubao-login";
pub const EVENT_CHANGED: &str = "doubao-web-login-changed";
const POLL_INTERVAL: Duration = Duration::from_millis(1200);
const SETTLE_DELAY: Duration = Duration::from_millis(600);

#[path = "doubao_web_policy.rs"]
mod policy;
use policy::{COOKIE_URL, LOGIN_URL, extract_doubao_cookie_header, is_allowed_login_navigation};

pub fn close_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window(WINDOW_LABEL) {
        let _ = window.clear_all_browsing_data();
        let _ = window.close();
    }
}

fn emit_changed(app: &tauri::AppHandle) {
    if let Some(main) = app.get_webview_window("main") {
        let _ = main.emit(EVENT_CHANGED, ());
    }
}

async fn read_doubao_cookie(
    window: tauri::WebviewWindow,
) -> Result<Option<Zeroizing<String>>, String> {
    let url = Url::parse(COOKIE_URL).expect("fixed Doubao cookie URL is valid");
    let cookies = tauri::async_runtime::spawn_blocking(move || window.cookies_for_url(url))
        .await
        .map_err(|_| "读取官方登录窗口状态失败 [DV-X14]".to_owned())?
        .map_err(|_| "无法读取官方登录窗口 Cookie [DV-X14]".to_owned())?;
    extract_doubao_cookie_header(cookies.iter().map(|cookie| (cookie.name(), cookie.value())))
}

pub async fn open_and_watch(
    app: &tauri::AppHandle,
    state: &Application,
    requested_id: Option<&str>,
) -> Result<(), String> {
    let (generation, cancel, english) = state.begin_doubao_web_login(requested_id)?;
    let shutdown = state.shutdown_token()?;
    let webview_data = state.data_dir()?.join("webview");

    // Start from a clean incognito window whenever the user opens web sign-in.
    if let Some(existing) = app.get_webview_window(WINDOW_LABEL) {
        let _ = existing.clear_all_browsing_data();
        let _ = existing.destroy();
    }

    let title = if english {
        "Doubao official web sign-in"
    } else {
        "豆包官方网页登录"
    };
    let login_url = Url::parse(LOGIN_URL).expect("fixed Doubao login URL is valid");
    let builder =
        tauri::WebviewWindowBuilder::new(app, WINDOW_LABEL, tauri::WebviewUrl::External(login_url))
            .title(title)
            .inner_size(1040.0, 760.0)
            .min_inner_size(720.0, 560.0)
            .decorations(true)
            .center()
            .incognito(true)
            .data_directory(webview_data)
            .additional_browser_args(crate::WEBVIEW_BROWSER_ARGS)
            .on_navigation(is_allowed_login_navigation);

    let window = match builder.build() {
        Ok(window) => window,
        Err(error) => {
            let message = format!("无法打开豆包官方登录窗口：{error} [DV-X14]");
            state.fail_doubao_web_login(generation, message.clone());
            emit_changed(app);
            return Err(message);
        }
    };
    #[cfg(windows)]
    crate::apply_window_icons(&window);

    record(DiagnosticCode::DoubaoWebLoginStarted, None);

    let event_app = app.clone();
    let event_state = state.clone();
    window.on_window_event(move |event| {
        if matches!(event, tauri::WindowEvent::Destroyed)
            && event_state.cancel_doubao_web_login(Some(generation))
        {
            emit_changed(&event_app);
        }
    });

    let poll_app = app.clone();
    let poll_state = state.clone();
    tauri::async_runtime::spawn(async move {
        let mut interval = tokio::time::interval(POLL_INTERVAL);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        interval.tick().await;
        loop {
            tokio::select! {
                biased;
                _ = cancel.cancelled() => break,
                _ = shutdown.cancelled() => {
                    close_window(&poll_app);
                    break;
                }
                _ = interval.tick() => {}
            }
            let Some(login_window) = poll_app.get_webview_window(WINDOW_LABEL) else {
                if poll_state.cancel_doubao_web_login(Some(generation)) {
                    emit_changed(&poll_app);
                }
                break;
            };
            let first = match read_doubao_cookie(login_window.clone()).await {
                Ok(Some(cookie)) => cookie,
                Ok(None) => continue,
                Err(_) => continue,
            };
            // Let post-login redirects finish setting companion cookies.
            tokio::select! {
                biased;
                _ = cancel.cancelled() => break,
                _ = shutdown.cancelled() => {
                    close_window(&poll_app);
                    break;
                }
                _ = tokio::time::sleep(SETTLE_DELAY) => {}
            }
            let cookie = if let Some(current) = poll_app.get_webview_window(WINDOW_LABEL) {
                match read_doubao_cookie(current).await {
                    Ok(Some(settled)) => settled,
                    _ => first,
                }
            } else {
                first
            };
            match poll_state.complete_doubao_web_login(generation, cookie.as_bytes()) {
                Ok(true) => {
                    close_window(&poll_app);
                    crate::show_window(&poll_app);
                    emit_changed(&poll_app);
                    break;
                }
                Ok(false) => break,
                Err(error) => {
                    poll_state.fail_doubao_web_login(generation, error);
                    close_window(&poll_app);
                    emit_changed(&poll_app);
                    break;
                }
            }
        }
    });

    Ok(())
}
