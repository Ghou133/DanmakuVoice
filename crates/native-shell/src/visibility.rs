//! Win32 notifies the root even when eframe no longer runs a UI pass.
//! The output viewport has an independent lifetime and is never observed here.
use crate::bridge::RoomDisplay;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::{
    Arc,
    atomic::{AtomicIsize, Ordering},
};
use tokio::sync::watch::Sender;
use windows_sys::Win32::{
    Foundation::*,
    UI::{Shell::*, WindowsAndMessaging::*},
};

mod ime_escape;

const RESUME_FROM_TRAY: u32 = WM_APP + 204;

/// eframe throttles repaint requests from hidden windows to 100 ms. Give
/// an explicit user restore one normal turn on the window's own thread.
/// The intent still goes through the same logic mailbox, never a second
/// visibility control path. No timers are running while the tray is idle.
#[derive(Clone, Default)]
pub(crate) struct Resume(Arc<AtomicIsize>);

impl Resume {
    /// Only used on the GUI thread if a previously registered tray icon
    /// vanished. Keep the game in front and restore a taskbar entry.
    pub(crate) fn recover_taskbar(&self) {
        let hwnd = self.0.load(Ordering::Acquire) as HWND;
        if !hwnd.is_null() {
            unsafe {
                let mut pid = 0;
                if GetWindowThreadProcessId(hwnd, &mut pid) != 0
                    && pid == std::process::id()
                    && IsWindowVisible(hwnd) == 0
                {
                    ShowWindow(hwnd, SW_SHOWMINNOACTIVE);
                }
            }
        }
    }

    pub(crate) fn notify(&self) {
        let hwnd = self.0.load(Ordering::Acquire) as HWND;
        if hwnd.is_null() {
            return;
        }
        unsafe {
            let mut pid = 0;
            if GetWindowThreadProcessId(hwnd, &mut pid) != 0
                && pid == std::process::id()
                && IsWindowVisible(hwnd) == 0
            {
                PostMessageW(hwnd, RESUME_FROM_TRAY, 0, 0);
            }
        }
    }
}

struct Listener {
    visible: Sender<RoomDisplay>,
    resume: Resume,
}

fn publish(root: &Sender<RoomDisplay>, shown: bool, iconic: bool) {
    let visible = shown && !iconic;
    root.send_if_modified(|current| std::mem::replace(&mut current.visible, visible) != visible);
}

unsafe extern "system" fn changed(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    data: usize,
) -> LRESULT {
    // The subclass owns this sender until WM_NCDESTROY. Do not carry a
    // reference across DefSubclassProc, which may re-enter this callback.
    unsafe {
        let listener = data as *mut Listener;
        #[cfg(feature = "qa-resident")]
        if msg == WM_APP + 347 {
            return crate::resident::ime::probe(hwnd, w);
        }
        if ime_escape::consumed(hwnd, msg, w, l) {
            return 0;
        }
        match msg {
            RESUME_FROM_TRAY => {
                if IsWindowVisible(hwnd) == 0 {
                    return DefSubclassProc(hwnd, WM_PAINT, 0, 0);
                }
                return 0;
            }
            WM_SHOWWINDOW => publish(&(*listener).visible, w != 0, IsIconic(hwnd) != 0),
            WM_SIZE | WM_WINDOWPOSCHANGED => {
                publish(
                    &(*listener).visible,
                    IsWindowVisible(hwnd) != 0,
                    IsIconic(hwnd) != 0,
                );
            }
            WM_NCDESTROY => {
                RemoveWindowSubclass(hwnd, Some(changed), id);
                let listener = Box::from_raw(listener);
                listener.resume.0.store(0, Ordering::Release);
            }
            _ => {}
        }
        DefSubclassProc(hwnd, msg, w, l)
    }
}

pub(crate) fn attach(
    cc: &eframe::CreationContext<'_>,
    visible: Sender<RoomDisplay>,
    resume: Resume,
) {
    let Ok(handle) = cc.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(window) = handle.as_raw() else {
        return;
    };
    let sender = Box::into_raw(Box::new(Listener {
        visible,
        resume: resume.clone(),
    }));
    unsafe {
        if SetWindowSubclass(
            window.hwnd.get() as _,
            Some(changed),
            sender as _,
            sender as _,
        ) == 0
        {
            // Continue delivering every update if visibility cannot be observed.
            drop(Box::from_raw(sender));
        } else {
            resume.0.store(window.hwnd.get(), Ordering::Release);
        }
    }
}

#[test]
fn keep_painting_on_blur_and_publish_only_edges_across_tray_and_minimize() {
    let (tx, mut rx) = tokio::sync::watch::channel(RoomDisplay {
        visible: true,
        picker: true,
    });
    publish(&tx, true, false);
    assert!(!rx.has_changed().unwrap());
    publish(&tx, true, true);
    assert!(rx.has_changed().unwrap() && !rx.borrow_and_update().visible);
    publish(&tx, false, true);
    publish(&tx, false, false);
    assert!(!rx.has_changed().unwrap());
    publish(&tx, true, false);
    assert!(rx.has_changed().unwrap() && rx.borrow_and_update().visible);
    publish(&tx, false, false);
    publish(&tx, true, false);
    assert!(rx.has_changed().unwrap() && rx.borrow_and_update().visible);
    assert!(rx.borrow().picker);
}
