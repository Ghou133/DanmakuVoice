//! Coalesce internal redraws on the root HWND. winit requests these with
//! RDW_INTERNALPAINT. A real invalid region (resize, exposure, recovery)
//! must still go through immediately. Input, worker messages and painting
//! the separate capture window never wait for this timer.
use std::{
    cell::Cell,
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*, Graphics::Gdi::*, System::Threading::*, UI::WindowsAndMessaging::*,
};

pub(super) const DUE: u32 = WM_APP + 207;
const FRAME: Duration = Duration::from_nanos(16_666_667);

// Never rearm a timer just to wait a fraction of a millisecond. Do not
// accumulate "missed" frames during inactivity or while minimized.
fn remaining(last: Option<Instant>, now: Instant) -> Option<Duration> {
    let delay = FRAME.saturating_sub(now.saturating_duration_since(last?));
    (delay > Duration::from_micros(350)).then_some(delay)
}

pub(super) struct Gate {
    timer: PTP_TIMER,
    last: Cell<Option<Instant>>,
    queued: Cell<bool>,
}

unsafe extern "system" fn ready(_: PTP_CALLBACK_INSTANCE, hwnd: HWND, timer: PTP_TIMER) {
    // SAFETY: Drop cancels/drains callbacks during WM_NCDESTROY. No Rust
    // state is shared with this worker and PostMessage never awaits the UI.
    unsafe {
        PostMessageW(hwnd, DUE, timer as usize, 0);
    }
}

impl Gate {
    pub(super) fn new(hwnd: HWND) -> Self {
        // SAFETY: the listener owns this timer for at most the HWND lifetime.
        let timer = unsafe { CreateThreadpoolTimer(Some(ready), hwnd, null()) };
        Self {
            timer,
            last: Cell::new(None),
            queued: Cell::new(false),
        }
    }

    pub(super) fn resume(&self) {
        self.queued.set(false);
        self.last.set(None);
    }

    pub(super) fn wake(&self, hwnd: HWND, id: usize) {
        if id == self.timer as usize && self.queued.replace(false) {
            // SAFETY: only enqueue one winit redraw on our own GUI thread.
            unsafe {
                RedrawWindow(hwnd, null(), null_mut(), RDW_INTERNALPAINT);
            }
        }
    }

    pub(super) fn defer(&self, hwnd: HWND) -> bool {
        if self.timer == 0 {
            return false;
        }
        let now = Instant::now();
        // SAFETY: WM_PAINT on the attached HWND. Do not validate, erase
        // or discard Windows damage. An internal paint has no region.
        if let Some(delay) = remaining(self.last.get(), now)
            && unsafe {
                GetUpdateRect(hwnd, null_mut(), 0) == 0
                    && IsWindowVisible(hwnd) != 0
                    && IsIconic(hwnd) == 0
            }
        {
            if !self.queued.replace(true) {
                // A negative FILETIME is relative to now in units of 100 ns.
                let ticks = (-(delay.as_nanos() as i64 / 100)) as u64;
                let deadline = FILETIME {
                    dwLowDateTime: ticks as u32,
                    dwHighDateTime: (ticks >> 32) as u32,
                };
                // SAFETY: live timer. Neither a periodic wake nor a change
                // to the machine's timer resolution is needed.
                unsafe { SetThreadpoolTimer(self.timer, &deadline, 0, 0) };
            }
            return true;
        }
        self.queued.set(false);
        self.last.set(Some(now));
        false
    }
}

impl Drop for Gate {
    fn drop(&mut self) {
        if self.timer != 0 {
            // SAFETY: exclusive final owner. The only callback just posts
            // an asynchronous message, so it cannot deadlock this thread.
            unsafe {
                SetThreadpoolTimer(self.timer, null(), 0, 0);
                WaitForThreadpoolTimerCallbacks(self.timer, 1);
                CloseThreadpoolTimer(self.timer);
            }
        }
    }
}

#[test]
fn wake_once_without_debt_after_idle() {
    let now = Instant::now();
    assert_eq!(remaining(None, now), None);
    assert_eq!(remaining(Some(now), now), Some(FRAME));
    let elapsed = Duration::from_micros(8333);
    assert_eq!(remaining(Some(now), now + elapsed), Some(FRAME - elapsed));
    assert_eq!(
        remaining(Some(now), now + FRAME - Duration::from_micros(100)),
        None
    );
    assert_eq!(remaining(Some(now), now + FRAME), None);
    assert_eq!(remaining(Some(now), now + Duration::from_secs(60)), None);
}
