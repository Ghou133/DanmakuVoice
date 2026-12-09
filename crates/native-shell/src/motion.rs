use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[derive(Default)]
pub struct Preference {
    dirty: Arc<AtomicBool>,
    active: bool,
    system: bool,
    widget_durations: Option<[f32; 2]>,
    pub simulate: bool,
}

impl Preference {
    #[cfg(test)]
    pub fn simulated() -> Self {
        Self {
            simulate: true,
            ..Self::default()
        }
    }

    pub fn refresh(&mut self, active: bool, read: impl FnOnce() -> Option<i32>) -> bool {
        if (self.dirty.swap(false, Ordering::Relaxed) || active && !self.active)
            && let Some(enabled) = read()
        {
            self.system = enabled == 0;
        }
        self.active = active;
        self.simulate || self.system
    }

    pub fn apply_to_widgets(&mut self, ctx: &eframe::egui::Context, reduced: bool) {
        use eframe::egui::Theme;
        let themes = [Theme::Light, Theme::Dark];
        if reduced && self.widget_durations.is_none() {
            self.widget_durations = Some(themes.map(|theme| ctx.style_of(theme).animation_time));
            ctx.all_styles_mut(|style| style.animation_time = 0.);
        } else if !reduced && let Some(durations) = self.widget_durations.take() {
            for (theme, duration) in themes.into_iter().zip(durations) {
                ctx.style_mut_of(theme, |style| style.animation_time = duration);
            }
        }
    }

    pub fn attach(_cc: &eframe::CreationContext<'_>) -> Self {
        let pref = Self::default();
        #[cfg(windows)]
        if let Err(error) = watch(_cc, pref.dirty.clone()) {
            // Startup and reactivation still sample the preference if Windows
            // cannot deliver change notifications for this particular window.
            eprintln!("Windows animation preference notifications unavailable: {error}");
        }
        pref.dirty.store(true, Ordering::Relaxed);
        pref
    }
}

#[cfg(not(windows))]
pub fn read() -> Option<i32> {
    None
}

#[cfg(windows)]
pub fn read() -> Option<i32> {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let mut enabled = 0i32;
    let ok = unsafe {
        SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut enabled).cast(), 0)
    };
    (ok != 0).then_some(enabled)
}

#[cfg(windows)]
fn watch(cc: &eframe::CreationContext<'_>, dirty: Arc<AtomicBool>) -> Result<(), String> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::{
        Foundation::*,
        UI::{Shell::*, WindowsAndMessaging::*},
    };
    type Listener = (Arc<AtomicBool>, eframe::egui::Context);
    unsafe extern "system" fn notify(
        hwnd: HWND,
        msg: u32,
        word: WPARAM,
        long: LPARAM,
        id: usize,
        data: usize,
    ) -> LRESULT {
        unsafe {
            let listener = data as *mut Listener;
            if msg == WM_SETTINGCHANGE {
                (*listener).0.store(true, Ordering::Relaxed);
                (*listener).1.request_repaint();
            } else if msg == WM_NCDESTROY {
                RemoveWindowSubclass(hwnd, Some(notify), id);
                drop(Box::from_raw(listener));
            }
            DefSubclassProc(hwnd, msg, word, long)
        }
    }
    let RawWindowHandle::Win32(window) =
        cc.window_handle().map_err(|err| err.to_string())?.as_raw()
    else {
        return Err("Expected Win32 window".into());
    };
    let listener = Box::into_raw(Box::new((dirty, cc.egui_ctx.clone())));
    unsafe {
        if SetWindowSubclass(
            window.hwnd.get() as _,
            Some(notify),
            listener as usize,
            listener as usize,
        ) == 0
        {
            drop(Box::from_raw(listener));
            return Err("Cannot subscribe to Windows motion preferences".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn widget_motion_restores_each_themes_original_duration() {
        use eframe::egui::{Context, Theme};
        let ctx = Context::default();
        let mut pref = Preference::default();
        ctx.style_mut_of(Theme::Light, |s| s.animation_time = 0.2);
        ctx.style_mut_of(Theme::Dark, |s| s.animation_time = 0.4);
        pref.apply_to_widgets(&ctx, true);
        pref.apply_to_widgets(&ctx, true);
        assert_eq!(ctx.style_of(Theme::Light).animation_time, 0.);
        assert_eq!(ctx.style_of(Theme::Dark).animation_time, 0.);
        pref.apply_to_widgets(&ctx, false);
        assert_eq!(ctx.style_of(Theme::Light).animation_time, 0.2);
        assert_eq!(ctx.style_of(Theme::Dark).animation_time, 0.4);
    }

    #[test]
    fn startup_reactivate_notify_and_simulate() {
        let mut pref = Preference::default();
        pref.dirty.store(true, Ordering::Relaxed);
        assert!(pref.refresh(false, || Some(0)));
        assert!(!pref.refresh(true, || Some(-1)));
        assert!(!pref.refresh(true, || panic!("ordinary frame queried Windows")));
        pref.dirty.store(true, Ordering::Relaxed);
        assert!(pref.refresh(true, || Some(0)));
        pref.dirty.store(true, Ordering::Relaxed);
        assert!(pref.refresh(true, || None));
        pref.simulate = true;
        pref.dirty.store(true, Ordering::Relaxed);
        assert!(pref.refresh(true, || Some(1)));
        pref.simulate = false;
        assert!(!pref.refresh(true, || unreachable!()));
    }
}
