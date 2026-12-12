//! Win32 notifies the root even when eframe no longer runs a UI pass.
//! The output viewport has an independent lifetime and is never observed here.
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use tokio::sync::watch::Sender;
use windows_sys::Win32::{
    Foundation::*,
    UI::{Shell::*, WindowsAndMessaging::*},
};

fn publish(root: &Sender<bool>, shown: bool, iconic: bool) {
    let visible = shown && !iconic;
    root.send_if_modified(|current| std::mem::replace(current, visible) != visible);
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
        let sender = data as *mut Sender<bool>;
        match msg {
            WM_SHOWWINDOW => publish(&*sender, w != 0, IsIconic(hwnd) != 0),
            WM_SIZE | WM_WINDOWPOSCHANGED => {
                publish(&*sender, IsWindowVisible(hwnd) != 0, IsIconic(hwnd) != 0);
            }
            WM_NCDESTROY => {
                RemoveWindowSubclass(hwnd, Some(changed), id);
                drop(Box::from_raw(sender));
            }
            _ => {}
        }
        DefSubclassProc(hwnd, msg, w, l)
    }
}

pub(crate) fn attach(cc: &eframe::CreationContext<'_>, visible: Sender<bool>) {
    let Ok(handle) = cc.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(window) = handle.as_raw() else {
        return;
    };
    let sender = Box::into_raw(Box::new(visible));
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
        }
    }
}

#[test]
fn keep_painting_on_blur_and_publish_only_edges_across_tray_and_minimize() {
    let (tx, mut rx) = tokio::sync::watch::channel(true);
    publish(&tx, true, false);
    assert!(!rx.has_changed().unwrap());
    publish(&tx, true, true);
    assert!(rx.has_changed().unwrap() && !*rx.borrow_and_update());
    publish(&tx, false, true);
    publish(&tx, false, false);
    assert!(!rx.has_changed().unwrap());
    publish(&tx, true, false);
    assert!(rx.has_changed().unwrap() && *rx.borrow_and_update());
    publish(&tx, false, false);
    publish(&tx, true, false);
    assert!(rx.has_changed().unwrap() && *rx.borrow_and_update());
}
