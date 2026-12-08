//! Side-effect-free first-run preview. Nothing here calls login, polls a
//! provider, starts receiving, writes onboarding_done or stores a QR image.
use eframe::egui;
use serde_json::Value;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Provider {
    Bili,
    Doubao,
}
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum Qr {
    #[default]
    Idle,
    Offline,
    Waiting,
    Scanned,
    Expired,
    Complete,
}
#[derive(Clone, Debug, Default)]
pub struct OnboardingView {
    uid: Option<u64>,
    room: Option<u64>,
    doubao: bool,
    done: bool,
    qr: Option<(Provider, Qr)>,
}
impl OnboardingView {
    /// Only accepts the isolated offline facade. Do NOT materialize image_data_url,
    /// transient QR message, credential, or any service connection settings here.
    pub fn read(s: &Value) -> Result<Self, String> {
        if s["network_disabled"].as_bool() != Some(true) {
            return Err("引导预览需要离线环境".into());
        }
        let provider = match s["qr"]["provider"].as_str() {
            Some("bilibili") => Some(Provider::Bili),
            Some("doubao") => Some(Provider::Doubao),
            _ => None,
        };
        let phase = match s["qr"]["status"].as_str() {
            Some("waiting") => Qr::Waiting,
            Some("scanned") => Qr::Scanned,
            Some("expired") => Qr::Expired,
            Some("complete") => Qr::Complete,
            _ => Qr::Idle,
        };
        Ok(Self {
            uid: s["account"]["user_id"].as_u64().filter(|v| *v > 0),
            room: s["setup"]["room_id"].as_u64().filter(|v| *v > 0),
            done: s["onboarding_done"].as_bool().ok_or("缺少首次引导状态")?,
            doubao: s["doubao_login_expired"].as_bool() != Some(true)
                && s["connections"].as_array().is_some_and(|c| {
                    c.iter().any(|x| {
                        x["settings"]["provider"].as_str() == Some("doubao")
                            && x["has_credential"].as_bool() == Some(true)
                    })
                }),
            qr: provider.map(|p| (p, phase)),
        })
    }
    fn target(&self) -> Option<(u64, u64)> {
        self.uid.zip(self.room)
    }
}

#[derive(Clone, Copy, Default, Debug, Eq, PartialEq)]
enum Step {
    #[default]
    Welcome,
    Room,
    Voice,
    Doubao,
    Summary,
}
struct Read {
    token: Arc<()>,
    provider: Provider,
}
#[derive(Default)]
pub struct Guide {
    step: Step,
    pending: Option<Arc<()>>,
    status: Qr,
    room: Option<(u64, u64)>,
    speech: bool,
}
impl Guide {
    fn page(&mut self, s: Step) {
        self.step = s;
        self.pending = None;
        self.status = Qr::Idle;
    }
    fn begin(&mut self, p: Provider) -> Read {
        let token = Arc::new(());
        self.pending = Some(token.clone());
        self.status = Qr::Waiting;
        Read { token, provider: p }
    }
    fn accept(&mut self, read: &Read, status: Qr, view: &OnboardingView) {
        let expected = match self.step {
            Step::Room => Some(Provider::Bili),
            Step::Doubao => Some(Provider::Doubao),
            _ => None,
        };
        if expected != Some(read.provider)
            || !self
                .pending
                .as_ref()
                .is_some_and(|x| Arc::ptr_eq(&read.token, x))
        {
            return;
        }
        self.status = status;
        match status {
            Qr::Expired | Qr::Offline => self.pending = None,
            Qr::Complete => {
                self.pending = None;
                if read.provider == Provider::Bili {
                    if let Some(room) = view.target() {
                        self.room = Some(room);
                        self.page(Step::Voice);
                    }
                } else if self.room.is_some() && self.room == view.target() && view.doubao {
                    self.speech = true;
                    self.page(Step::Summary);
                }
            }
            _ => {}
        }
    }
    fn guard_room(&mut self, v: &OnboardingView) {
        if matches!(self.step, Step::Voice | Step::Doubao | Step::Summary)
            && (self.room.is_none() || self.room != v.target())
        {
            self.room = None;
            self.speech = false;
            self.page(Step::Room);
        }
        if self.step == Step::Summary && self.speech && !v.doubao {
            self.speech = false;
            self.page(Step::Voice);
        }
    }
    /// The live adapter is intentionally NOT installed here. Only the local
    /// offline snapshot is observed. Unit tests can supply timed synthetic replies.
    pub fn show(&mut self, ui: &mut egui::Ui, v: &OnboardingView, english: bool) {
        if let Some(read) = self.draw(ui, v, english, |_, _| {}) {
            // The snapshot may already describe an expired local QR but this
            // offline click never generates one, logs anyone in or connects.
            let prior_expired = v.qr == Some((read.provider, Qr::Expired));
            self.accept(
                &read,
                if prior_expired {
                    Qr::Expired
                } else {
                    Qr::Offline
                },
                v,
            );
        }
    }
    fn draw(
        &mut self,
        ui: &mut egui::Ui,
        v: &OnboardingView,
        english: bool,
        mut widget: impl FnMut(&str, &egui::Response),
    ) -> Option<Read> {
        self.guard_room(v);
        let t = |zh, en| if english { en } else { zh };
        let mut hit = |id: &str, ui: &mut egui::Ui, label: &str, enabled: bool| {
            let r = ui.add_enabled(enabled, egui::Button::new(label));
            widget(id, &r);
            r.clicked()
        };
        if self.step != Step::Welcome && hit("back", ui, t("返回", "Back"), true) {
            self.page(match self.step {
                Step::Room => Step::Welcome,
                Step::Doubao | Step::Summary => Step::Voice,
                _ => Step::Room,
            });
            return None;
        }
        match self.step {
            Step::Welcome => {
                ui.heading(t("超绝可爱弹幕姬", "DanmakuVoice"));
                ui.label(t(
                    "把直播间的弹幕，读成你喜欢的声音。",
                    "Hear live chat in the voice you like.",
                ));
                if v.done {
                    ui.weak(t(
                        "这个配置已完成过引导。",
                        "Setup has already been completed in this profile.",
                    ));
                }
                if hit("start", ui, t("开始", "Start"), true) {
                    self.page(Step::Room);
                    if v.target().is_none() {
                        return Some(self.begin(Provider::Bili));
                    }
                }
            }
            Step::Room => {
                ui.weak("01 / 03");
                ui.heading(t("连接直播间", "Connect a room"));
                if let Some(target) = v.target() {
                    ui.label(format!("{}: {}", t("直播间", "Room"), target.1));
                    if hit("continue", ui, t("继续", "Continue"), true) {
                        self.room = Some(target);
                        self.page(Step::Voice);
                    }
                } else {
                    if v.uid.is_some() {
                        ui.label(t(
                            "已登录，但没有找到直播间。",
                            "Signed in, but a room was not found.",
                        ));
                    }
                    self.qr_status(ui, english);
                    if hit(
                        "retry",
                        ui,
                        t("重新检查", "Check again"),
                        self.pending.is_none(),
                    ) {
                        return Some(self.begin(Provider::Bili));
                    }
                }
            }
            Step::Voice => {
                ui.weak("02 / 03");
                ui.heading(t("选择声音", "Choose a voice"));
                if hit(
                    "speech",
                    ui,
                    t("使用豆包播报", "Read aloud with Doubao"),
                    true,
                ) {
                    if v.doubao {
                        self.speech = true;
                        self.page(Step::Summary);
                    } else {
                        self.page(Step::Doubao);
                        return Some(self.begin(Provider::Doubao));
                    }
                }
                if hit("silent", ui, t("暂时只看弹幕", "Just show messages"), true) {
                    self.speech = false;
                    self.page(Step::Summary);
                }
            }
            Step::Doubao => {
                ui.weak("02 / 03");
                ui.heading(t("连接豆包", "Connect Doubao"));
                self.qr_status(ui, english);
                if hit(
                    "retry",
                    ui,
                    t("重新检查", "Check again"),
                    self.pending.is_none(),
                ) {
                    return Some(self.begin(Provider::Doubao));
                }
                if hit("silent", ui, t("暂时只看弹幕", "Just show messages"), true) {
                    self.speech = false;
                    self.page(Step::Summary);
                }
            }
            Step::Summary => {
                ui.weak("03 / 03");
                ui.heading(t("准备好了", "Ready"));
                if let Some((_, room)) = self.room {
                    ui.label(format!("{}: {room}", t("直播间", "Room")));
                }
                ui.label(if self.speech {
                    t("声音：豆包", "Voice: Doubao")
                } else {
                    t("暂时只看弹幕", "Just show messages")
                });
                ui.add_enabled(false, egui::Button::new(t("进入直播间", "Enter room")));
            }
        }
        ui.weak(t(
            "离线引导预览，不登录、不开始接收。",
            "Offline setup preview. No sign-in or room connection.",
        ));
        None
    }
    fn qr_status(&self, ui: &mut egui::Ui, english: bool) {
        let (zh, en) = match self.status {
            Qr::Idle | Qr::Offline => (
                "离线模式无法生成二维码。",
                "A QR code cannot be generated offline.",
            ),
            Qr::Expired => ("二维码已过期。", "The QR code has expired."),
            Qr::Waiting => ("等待扫码。", "Waiting for scan."),
            Qr::Scanned => ("已扫码，请在手机确认。", "Scanned. Confirm on your phone."),
            Qr::Complete => (
                "已完成扫码，等待确认账户与房间。",
                "Scan completed. Waiting for the account and room.",
            ),
        };
        ui.label(if english { en } else { zh });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2};
    use serde_json::json;

    // All identity data in these tests is synthetic; no login/HTTP agent exists.
    fn snapshot(uid: Option<u64>, room: Option<u64>, doubao: bool) -> OnboardingView {
        OnboardingView::read(&json!({"network_disabled":true,"onboarding_done":false,"account":{"user_id":uid},"setup":{"room_id":room},
            "connections":[{"settings":{"provider":"doubao"},"has_credential":doubao}],"qr":{"status":"idle"}})).unwrap()
    }

    // Use the previous frame's widget bounds instead of hard-coded OS coordinates.
    fn press(g: &mut Guide, v: &OnboardingView, target: &str) -> Option<Read> {
        let ctx = Context::default();
        let mut pos = Pos2::ZERO;
        let mut action = None;
        for i in 0..3 {
            let events = if i == 0 {
                vec![]
            } else {
                vec![
                    Event::PointerMoved(pos),
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed: i == 1,
                        modifiers: Modifiers::default(),
                    },
                ]
            };
            let mut bounds = None;
            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0., 0.), vec2(380., 580.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let next = g.draw(ui, v, false, |id, r| {
                        if id == target {
                            bounds = Some(r.rect)
                        }
                    });
                    if next.is_some() {
                        action = next;
                    }
                },
            );
            out.textures_delta.clear();
            if i == 0 {
                pos = bounds
                    .unwrap_or_else(|| panic!("missing control {target}"))
                    .center();
            }
        }
        action
    }
    #[test]
    fn missing_room_cannot_continue_and_cancel_drops_late_login() {
        let v = snapshot(None, None, false);
        let mut g = Guide::default();
        let old = press(&mut g, &v, "start").unwrap();
        assert_eq!(g.step, Step::Room);
        press(&mut g, &v, "back");
        assert_eq!(g.step, Step::Welcome);
        let next = press(&mut g, &v, "start").unwrap();
        g.accept(&old, Qr::Complete, &snapshot(Some(11), Some(77), false));
        assert_eq!(g.step, Step::Room);
        assert!(g.pending.is_some());
        g.accept(&next, Qr::Complete, &snapshot(Some(11), None, false));
        assert_eq!(g.step, Step::Room);
        assert!(g.pending.is_none());
    }
    #[test]
    fn qr_expiry_retries_have_unique_generation_and_silent_path_needs_verified_room() {
        let mut g = Guide::default();
        let empty = snapshot(None, None, false);
        let old = press(&mut g, &empty, "start").unwrap();
        g.accept(&old, Qr::Expired, &empty);
        let fresh = press(&mut g, &empty, "retry").unwrap();
        g.accept(&old, Qr::Scanned, &empty);
        assert_eq!(g.status, Qr::Waiting);
        let verified = snapshot(Some(11), Some(77), false);
        g.accept(&fresh, Qr::Complete, &verified);
        assert_eq!(g.step, Step::Voice);
        press(&mut g, &verified, "silent");
        assert_eq!(g.step, Step::Summary);
        assert!(!g.speech);
        g.guard_room(&snapshot(Some(11), Some(88), false));
        assert_eq!(g.step, Step::Room);
    }
    #[test]
    fn doubao_completion_requires_current_token_and_a_credential_snapshot() {
        let mut g = Guide::default();
        let v = snapshot(Some(11), Some(77), false);
        assert!(press(&mut g, &v, "start").is_none());
        press(&mut g, &v, "continue");
        let r = press(&mut g, &v, "speech").unwrap();
        g.accept(&r, Qr::Complete, &v);
        assert_eq!(g.step, Step::Doubao);
        let new = press(&mut g, &v, "retry").unwrap();
        let authorized = snapshot(Some(11), Some(77), true);
        g.accept(&new, Qr::Complete, &authorized);
        assert_eq!(g.step, Step::Summary);
        assert!(g.speech);
        g.guard_room(&v);
        assert_eq!(g.step, Step::Voice);
    }
    #[test]
    fn real_isolated_snapshot_has_no_synthetic_login_or_online_path() {
        let c = danmakuvoice::OfflinePreview::open().unwrap();
        let v = OnboardingView::read(&c.snapshot_since(None).unwrap()).unwrap();
        assert!(v.target().is_none());
        assert!(!v.done);
        assert!(!v.doubao);
        assert!(OnboardingView::read(&json!({"network_disabled":false})).is_err());
        let mut g = Guide::default();
        let r = press(&mut g, &v, "start").unwrap();
        g.accept(&r, Qr::Offline, &v);
        assert_eq!(g.status, Qr::Offline);
        assert_eq!(g.step, Step::Room);
    }
}
