//! Bounded single-owner actor; the egui thread never opens the DB, joins an
//! async runtime or polls it. At most one command is in flight. Only the typed,
//! explicitly offline facade can be invoked from this window.
use danmakuvoice::{OfflinePreview, PreviewAction};
use std::sync::{
    Arc, Mutex,
    mpsc::{self, SyncSender},
};

#[derive(Clone, Debug)]
pub struct View {
    pub day: Option<bool>,
    pub english: bool,
    pub volume: u8,
    pub muted: bool,
    pub speech: bool,
    pub revision: u64,
    pub voices: crate::voices::VoicePanel,
    #[cfg(feature = "qa-fixtures")]
    pub demo_preset: Option<crate::voice_edit::Fields>,
    pub onboarding: crate::onboarding::OnboardingView,
    pub history: crate::history::HistoryHead,
    pub readings: crate::readings::ReadingsView,
}

impl View {
    fn read(v: serde_json::Value) -> Result<Self, String> {
        if v["network_disabled"].as_bool() != Some(true) {
            return Err("离线隔离校验不通过".into());
        }
        let p = &v["preferences"];
        Ok(Self {
            day: match p["appearance"].as_str() {
                Some("dark") => Some(false),
                Some("light") => Some(true),
                _ => None,
            },
            english: p["language"].as_str() == Some("en"),
            volume: (p["master_volume"]
                .as_f64()
                .ok_or("无音量字段")?
                .clamp(0., 1.)
                * 100.)
                .round() as u8,
            muted: p["muted"].as_bool().ok_or("无静音字段")?,
            speech: p["tts_enabled"]
                .as_bool()
                .or_else(|| v["setup"]["tts_enabled"].as_bool())
                .ok_or("无播报字段")?,
            voices: crate::voices::VoicePanel::read(&v)?,
            #[cfg(feature = "qa-fixtures")]
            demo_preset: crate::voice_edit::Fields::read(&v)?,
            onboarding: crate::onboarding::OnboardingView::read(&v)?,
            history: crate::history::HistoryHead::read(&v)?,
            readings: crate::readings::ReadingsView::read(&v)?,
            revision: v["config_revision"].as_u64().ok_or("无配置修订字段")?,
        })
    }
}

enum Command {
    #[cfg(feature = "qa-fixtures")]
    Preset(danmakuvoice::preview_presets::PresetEdit),
    Reading(danmakuvoice::preview_readings::ReadingEdit),
    Setting(PreviewAction),
    History(crate::history::HistoryRead),
}
enum Reply {
    #[cfg(feature = "qa-fixtures")]
    Preset {
        receipt: Result<(), String>,
        view: Option<Box<View>>,
    },
    View(Result<View, String>),
    History(crate::history::HistoryReply),
}
pub struct Bridge {
    tx: Option<SyncSender<Command>>,
    result: Arc<Mutex<Option<Reply>>>,
    stop: Arc<std::sync::atomic::AtomicBool>,
    pub pending: bool,
    pub view: Option<View>,
    pub error: Option<String>,
    pub history_reply: Option<crate::history::HistoryReply>,
    #[cfg(feature = "qa-fixtures")]
    pub preset_reply: Option<Result<(), String>>,
}
#[derive(Clone, Default)]
pub struct Cleanup(Arc<Mutex<Option<std::thread::JoinHandle<()>>>>);
impl Cleanup {
    pub fn finish(&self, budget: std::time::Duration) -> Result<(), String> {
        let start = std::time::Instant::now();
        loop {
            let mut slot = self.0.lock().unwrap_or_else(|e| e.into_inner());
            match slot.as_ref() {
                None => return Ok(()),
                Some(h) if h.is_finished() => {
                    return slot
                        .take()
                        .unwrap()
                        .join()
                        .map_err(|_| "offline worker panicked".into());
                }
                _ => {}
            }
            drop(slot);
            if start.elapsed() >= budget {
                return Err("offline profile cleanup timed out; closing the process".into());
            }
            std::thread::sleep(
                (budget - start.elapsed().min(budget)).min(std::time::Duration::from_millis(10)),
            );
        }
    }
}
impl Bridge {
    pub fn open(ctx: eframe::egui::Context, cleanup: Cleanup, demo_voice: bool) -> Self {
        #[cfg(not(feature = "qa-fixtures"))]
        debug_assert!(!demo_voice);
        let (tx, rx) = mpsc::sync_channel(1);
        let result = Arc::new(Mutex::new(None));
        let out = result.clone();
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let closing = stop.clone();
        let worker = std::thread::spawn(move || {
            let send = |v| {
                *out.lock().unwrap_or_else(|e| e.into_inner()) = Some(v);
                ctx.request_repaint();
            };
            let runtime = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(v) => v,
                Err(e) => {
                    send(Reply::View(Err(e.to_string())));
                    return;
                }
            };
            let controller = match OfflinePreview::open() {
                Ok(v) => v,
                Err(e) => {
                    send(Reply::View(Err(e)));
                    return;
                }
            };
            let initial = || {
                #[cfg(feature = "qa-fixtures")]
                if demo_voice {
                    return runtime.block_on(controller.ensure_demo_preset());
                }
                controller.snapshot_since(None)
            };
            match initial().and_then(View::read) {
                Ok(v) => send(Reply::View(Ok(v))),
                Err(e) => {
                    send(Reply::View(Err(e)));
                    return;
                }
            }
            while let Ok(action) = rx.recv() {
                if closing.load(std::sync::atomic::Ordering::Acquire) {
                    break;
                }
                match action {
                    #[cfg(feature = "qa-fixtures")]
                    Command::Preset(edit) => {
                        let (receipt, view) = match runtime
                            .block_on(controller.edit_demo_preset(edit))
                            .and_then(View::read)
                        {
                            Ok(view) => (Ok(()), Some(Box::new(view))),
                            Err(e) => (
                                Err(e),
                                controller
                                    .snapshot_since(None)
                                    .and_then(View::read)
                                    .ok()
                                    .map(Box::new),
                            ),
                        };
                        send(Reply::Preset { receipt, view });
                    }
                    Command::Reading(edit) => send(Reply::View(
                        runtime
                            .block_on(controller.edit_reading(edit))
                            .and_then(View::read),
                    )),
                    Command::Setting(a) => send(Reply::View(
                        runtime.block_on(controller.apply(a)).and_then(View::read),
                    )),
                    Command::History(h) => send(Reply::History(h.execute(&controller))),
                };
            }
        });
        *cleanup.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(worker);
        Self {
            tx: Some(tx),
            result,
            stop,
            pending: true,
            view: None,
            error: None,
            history_reply: None,
            #[cfg(feature = "qa-fixtures")]
            preset_reply: None,
        }
    }
    pub fn receive(&mut self) -> Option<View> {
        let v = self
            .result
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()?;
        self.pending = false;
        let v = match v {
            Reply::View(v) => v,
            #[cfg(feature = "qa-fixtures")]
            Reply::Preset { receipt, view } => {
                self.preset_reply = Some(receipt);
                return view.map(|v| {
                    let v = *v;
                    self.view = Some(v.clone());
                    v
                });
            }
            Reply::History(r) => {
                self.history_reply = Some(r);
                return None;
            }
        };
        match v {
            Ok(v) => {
                self.view = Some(v.clone());
                self.error = None;
                Some(v)
            }
            Err(e) => {
                self.error = Some(e);
                None
            }
        }
    }
    pub fn submit_history(&mut self, h: crate::history::HistoryRead) {
        if self.pending || self.view.is_none() {
            self.history_reply = Some(h.fail("请等待当前操作".into()));
            return;
        }
        if let Some(tx) = &self.tx {
            match tx.try_send(Command::History(h)) {
                Ok(()) => self.pending = true,
                Err(
                    mpsc::TrySendError::Disconnected(Command::History(h))
                    | mpsc::TrySendError::Full(Command::History(h)),
                ) => self.history_reply = Some(h.fail("历史暂不可用".into())),
                Err(_) => unreachable!(),
            }
        } else {
            self.history_reply = Some(h.fail("控制器已关闭".into()));
        }
    }
    #[cfg(feature = "qa-fixtures")]
    pub fn submit_preset(&mut self, edit: danmakuvoice::preview_presets::PresetEdit) -> bool {
        if self.pending || self.view.as_ref().is_none_or(|v| v.demo_preset.is_none()) {
            return false;
        }
        if self
            .tx
            .as_ref()
            .is_some_and(|tx| tx.try_send(Command::Preset(edit)).is_ok())
        {
            self.pending = true;
            true
        } else {
            false
        }
    }
    pub fn edit_reading(&mut self, edit: danmakuvoice::preview_readings::ReadingEdit) {
        self.queue_change(Command::Reading(edit));
    }
    pub fn submit(&mut self, a: PreviewAction) {
        self.queue_change(Command::Setting(a));
    }
    fn queue_change(&mut self, a: Command) {
        if self.pending || self.view.is_none() {
            return;
        }
        if self.tx.as_ref().is_some_and(|tx| tx.try_send(a).is_ok()) {
            self.pending = true;
        } else {
            self.error = Some("离线控制器已关闭".into());
        }
    }
}
impl Drop for Bridge {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Release);
        drop(self.tx.take());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn slow_worker_cannot_block_window_teardown_and_can_be_reaped() {
        use std::time::{Duration, Instant};
        let c = Cleanup::default();
        let (release, rx) = mpsc::channel::<()>();
        *c.0.lock().unwrap() = Some(std::thread::spawn(move || rx.recv().unwrap()));
        let now = Instant::now();
        assert!(c.finish(Duration::from_millis(25)).is_err());
        assert!(now.elapsed() < Duration::from_secs(1));
        assert!(c.0.lock().unwrap().is_some());
        release.send(()).unwrap();
        c.finish(Duration::from_secs(2)).unwrap();
        assert!(c.0.lock().unwrap().is_none());
    }
}

#[cfg(all(test, feature = "qa-fixtures"))]
#[test]
fn voice_fixture_is_opt_in_and_bridge_waits_for_validated_receipt() {
    use danmakuvoice::preview_presets::PresetEdit;
    use std::time::{Duration, Instant};
    fn wait(b: &mut Bridge) {
        let start = Instant::now();
        while b.pending {
            b.receive();
            assert!(
                start.elapsed() < Duration::from_secs(8),
                "offline worker did not reply"
            );
            std::thread::sleep(Duration::from_millis(4));
        }
    }
    let ctx = eframe::egui::Context::default();
    let normal_cleanup = Cleanup::default();
    let mut normal = Bridge::open(ctx.clone(), normal_cleanup.clone(), false);
    wait(&mut normal);
    assert!(normal.view.as_ref().unwrap().demo_preset.is_none());
    let demo_cleanup = Cleanup::default();
    let mut demo = Bridge::open(ctx, demo_cleanup.clone(), true);
    wait(&mut demo);
    let view = demo.view.as_ref().unwrap();
    assert!(view.demo_preset.is_some());
    let edit = PresetEdit {
        revision: view.revision,
        name: "波光预设".into(),
        speed: 1.25,
        volume: 0.75,
    };
    assert!(demo.submit_preset(edit.clone()));
    assert!(!demo.submit_preset(edit.clone()));
    wait(&mut demo);
    assert!(demo.preset_reply.take().unwrap().is_ok());
    let committed = demo.view.as_ref().unwrap();
    let fields = committed.demo_preset.as_ref().unwrap();
    assert!(committed.revision > edit.revision);
    assert_eq!(
        (&*fields.name, fields.speed, fields.volume),
        ("波光预设", 1.25, 0.75)
    );
    let stale = PresetEdit {
        name: "stale".into(),
        ..edit
    };
    assert!(demo.submit_preset(stale));
    wait(&mut demo);
    assert!(demo.preset_reply.take().unwrap().is_err());
    assert_eq!(
        demo.view
            .as_ref()
            .unwrap()
            .demo_preset
            .as_ref()
            .unwrap()
            .name,
        "波光预设"
    );
    assert!(normal.view.as_ref().unwrap().demo_preset.is_none());
    drop(demo);
    drop(normal);
    demo_cleanup.finish(Duration::from_secs(2)).unwrap();
    normal_cleanup.finish(Duration::from_secs(2)).unwrap();
}
