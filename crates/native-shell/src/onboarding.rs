//! First-run guide. Only the explicit account path owns a QR transport.
mod account_voice;
pub(crate) mod art;
use eframe::egui;
use serde_json::Value;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

// Preview watchdogs, not assertions about either provider's protocol TTL.
// A challenge can supply an earlier deadline and never extend these bounds.
const GENERATION_LIMIT: Duration = Duration::from_secs(15);
const SCAN_LIMIT: Duration = Duration::from_secs(5 * 60);
const VERIFY_LIMIT: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Provider {
    Bili,
    Doubao,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "no account transport is enabled")
)]
enum Confirmation {
    Bili { uid: u64 },
    Doubao,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "no account transport is enabled")
)]
enum Verification {
    Bili { uid: u64, room: u64 },
    Doubao,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum Qr {
    #[default]
    Idle,
    Generating,
    Waiting,
    Scanned,
    Verifying(Confirmation),
    Offline,
    Canceled,
    Expired,
    Changed,
    Failed,
}

#[derive(Clone, Copy, Debug)]
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "only the Offline response is produced without a transport"
    )
)]
enum QrEvent {
    Issued { valid_until: Instant },
    Scanned,
    Confirmed(Confirmation),
    Verified(Verification),
    Expired,
    ScanFailed,
    VerificationFailed,
    Offline,
}

#[derive(Clone, Debug, Default)]
pub struct OnboardingView {
    pub(crate) account_name: Option<String>,
    uid: Option<u64>,
    room: Option<u64>,
    owner: Option<u64>,
    verified_watch: bool,
    default_voice: Option<(String, String)>,
    speech_enabled: bool,
    doubao: bool,
    doubao_sign_in: bool,
    done: bool,
    dismissed: bool,
}
impl OnboardingView {
    /// Only accepts the isolated offline facade. Do not consume uncorrelated
    /// QR snapshot state, its image/message, or any actual credentials.
    pub fn read(s: &Value, default_voice_name: Option<&str>) -> Result<Self, String> {
        if s["network_disabled"].as_bool() != Some(true) {
            return Err("引导预览需要离线环境".into());
        }
        Ok(Self {
            account_name: s["account"]["name"]
                .as_str()
                .filter(|name| !name.is_empty())
                .map(str::to_owned),
            uid: s["account"]["user_id"].as_u64().filter(|v| *v > 0),
            room: s["setup"]["room_id"].as_u64().filter(|v| *v > 0),
            verified_watch: s["setup"]["verified_watch"].as_bool() == Some(true),
            owner: s["setup"]["uid"]
                .as_u64()
                .filter(|v| *v > 0 && s["setup"]["mode"] == "account"),
            speech_enabled: s["setup"]["tts_enabled"].as_bool().unwrap_or(false),
            default_voice: s["rules"]["default_preset_id"]
                .as_str()
                .zip(default_voice_name)
                .map(|(id, name)| (id.to_owned(), name.to_owned())),
            dismissed: s["preferences"]["native_welcome_dismissed"]
                .as_bool()
                .unwrap_or(false),
            done: s["onboarding_done"].as_bool().ok_or("缺少首次引导状态")?,
            doubao_sign_in: s["native_doubao_sign_in"] == true,
            doubao: s["doubao_login_expired"].as_bool() != Some(true)
                && s["connections"].as_array().is_some_and(|c| {
                    c.iter().any(|x| {
                        x["settings"]["provider"].as_str() == Some("doubao")
                            && x["has_credential"].as_bool() == Some(true)
                    })
                }),
        })
    }
    pub fn needs_welcome(&self) -> bool {
        !self.done && !self.dismissed
    }

    pub fn account_uid(&self) -> Option<u64> {
        self.uid
    }

    pub fn room_number(&self) -> Option<u64> {
        self.room
    }

    pub(crate) fn target(&self) -> Option<(u64, u64)> {
        self.uid
            .filter(|uid| Some(*uid) == self.owner)
            .zip(self.room)
    }
    pub fn reconnect_entry(&self, revision: u64) -> Option<danmakuvoice::NativeRoomEntry> {
        let (uid, room) = self
            .target()
            .or_else(|| self.uid.zip(self.room).filter(|_| self.verified_watch))?;
        self.done.then_some(danmakuvoice::NativeRoomEntry {
            uid,
            room,
            revision,
            speech: self.speech_enabled,
        })
    }

    fn account_scope(&self) -> (Option<u64>, Option<u64>) {
        (self.uid, self.room)
    }
}

#[derive(Clone, Copy, Default, Debug, Eq, Hash, PartialEq)]
pub(super) enum Step {
    #[default]
    Welcome,
    Room,
    Voice,
    Doubao,
    Summary,
}

#[derive(Clone)]
struct Read {
    // Unique across retries, providers and different Guide instances. A stale
    // reply retains its own Arc, so allocator reuse cannot match it.
    token: Arc<AtomicBool>,
    provider: Provider,
}
impl Read {
    fn retired(&self) -> bool {
        self.token.load(Ordering::Acquire)
    }
}

struct Attempt {
    read: Read,
    scope: (Option<u64>, Option<u64>),
    deadline: Instant,
}

#[derive(Default)]
pub struct Guide {
    pub(super) motion: crate::onboarding_presenter::SetupMotion,
    account_view: Option<Box<crate::native_login_trial_view::NativeLoginTrialView>>,
    awaiting_lake: bool,
    reviewed_preset: Option<(String, bool)>,
    voice_choice: account_voice::Choice,
    step: Step,
    pending: Option<Attempt>,
    status: Qr,
    room: Option<(u64, u64)>,
    speech: bool,
}
impl Drop for Guide {
    fn drop(&mut self) {
        self.retire(Qr::Idle);
    }
}
pub enum LakeAction {
    SaveLanding,
    Enter,
}

fn guide_text(ui: &egui::Ui, text: &str, face: &'static str, size: f32) -> egui::RichText {
    let family = egui::FontFamily::Name(face.into());
    let mut text = egui::RichText::new(text).size(size);
    let display = egui::FontFamily::Name(crate::fonts::DISPLAY.into());
    if let Some(available) = ui.fonts(|fonts| {
        [family, display]
            .into_iter()
            .find(|face| fonts.definitions().families.contains_key(face))
    }) {
        text = text.family(available);
    }
    text
}

pub(super) fn brand(ui: &mut egui::Ui, english: bool, compact: bool) {
    let t = |zh, en| if english { en } else { zh };
    ui.label(guide_text(ui, "welcome", crate::fonts::ITALIC, 22.).weak());
    ui.add_space(6.);
    let size = (ui.ctx().content_rect().width() * 0.044).clamp(28., 46.);
    let size = size.min((ui.available_width() / 8.3).max(26.));
    ui.heading(
        guide_text(
            ui,
            t("超绝可爱弹幕姬", "DanmakuVoice"),
            crate::fonts::BOLD,
            size,
        )
        .variation("wght", 900.)
        .extra_letter_spacing(size * 0.06),
    );
    ui.add_space(6.);
    ui.label(
        egui::RichText::new(t(
            "把直播间的弹幕，用你喜欢的声音读出来。",
            "Give your live chat a voice you love.",
        ))
        .size(if compact { 13.5 } else { 15. })
        .weak(),
    );
    ui.add_space(if ui.ctx().content_rect().height() <= 620. {
        23.
    } else {
        30.
    });
}

pub(crate) fn footer_glass(ui: &egui::Ui) -> egui::Color32 {
    if ui.visuals().dark_mode {
        crate::settings_ui::Ink::new(ui).wash
    } else {
        egui::Color32::from_rgba_unmultiplied(252, 248, 255, 166)
    }
}

fn back_button(ui: &mut egui::Ui, label: &str) -> bool {
    use egui::{Shape, Stroke, vec2};
    let ink = crate::settings_ui::Ink::new(ui);
    let r = ui.add(
        egui::Button::new((
            egui::Atom::grow(),
            egui::RichText::new(label).size(13.).color(ink.secondary),
        ))
        .frame_when_inactive(false)
        .min_size(vec2(62., 32.)),
    );
    let c = r.rect.left_center() + vec2(7., 0.);
    ui.painter().add(Shape::line(
        vec![c + vec2(2., -4.), c - vec2(2., 0.), c + vec2(2., 4.)],
        Stroke::new(
            1.3,
            if r.hovered() {
                ink.accent
            } else {
                ink.secondary
            },
        ),
    ));
    r.clicked()
}

fn primary_button(ui: &mut egui::Ui, label: &str, width: f32) -> egui::Response {
    let ink = egui::Color32::from_rgb(35, 30, 44);
    let paper = egui::Color32::from_rgb(244, 240, 247);
    let (text, fill) = if ui.visuals().dark_mode {
        (ink, paper)
    } else {
        (paper, ink)
    };
    ui.add(
        egui::Button::new((
            egui::Atom::grow(),
            egui::RichText::new(label).color(text).strong(),
            egui::Atom::grow(),
        ))
        .fill(fill)
        .corner_radius(21)
        .min_size(egui::vec2(width, 42.)),
    )
}

fn start_button(ui: &mut egui::Ui, english: bool) -> egui::Response {
    ui.horizontal_wrapped(|ui| {
        let start = primary_button(ui, if english { "Start" } else { "开始" }, 98.);
        ui.add_space(6.);
        ui.label(
            egui::RichText::new(if english {
                "About a minute"
            } else {
                "大约一分钟"
            })
            .size(13.)
            .color(crate::settings_ui::Ink::new(ui).secondary),
        );
        start
    })
    .inner
}

// Embedded account views also host this guide. Leave their primary controls
// reachable when there is little vertical space for the full-window spacing.
fn card_gap(ui: &mut egui::Ui, points: f32) {
    let scale = ((ui.ctx().content_rect().height() - 340.) / 240.).clamp(0., 1.);
    ui.add_space(points * scale);
}

pub(super) fn step_rail(ui: &mut egui::Ui, step: Step, english: bool) {
    let current = match step {
        Step::Room => 0,
        Step::Voice | Step::Doubao => 1,
        Step::Summary => 2,
        Step::Welcome => return,
    };
    art::rail(ui, current, english);
    ui.add_space(if ui.ctx().content_rect().height() <= 620. {
        4.
    } else {
        12.
    });
    ui.separator();
    ui.add_space(4.);
}

fn empty_scan(ui: &mut egui::Ui, english: bool) {
    let height = ui.ctx().content_rect().height();
    if height < 420. {
        return;
    }
    let compact = height <= 660.;
    ui.add_space(if compact { 4. } else { 20. });
    let label = if english {
        "No QR code yet"
    } else {
        "尚未生成二维码"
    };
    let size = egui::vec2(ui.available_width(), if compact { 139. } else { 185. });
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
    art::ready(ui, rect, label);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, label));
    ui.add_space(if compact { 5. } else { 17. });
}

fn card_heading(ui: &mut egui::Ui, eyebrow: &str, title: &str) {
    let compact = ui.ctx().content_rect().height() <= 720.;
    ui.add_space(if compact { 0. } else { 8. });
    ui.label(
        guide_text(
            ui,
            eyebrow,
            crate::fonts::ITALIC,
            if compact { 16. } else { 18. },
        )
        .weak(),
    );
    ui.heading(
        guide_text(
            ui,
            title,
            crate::fonts::BOLD,
            if compact { 24. } else { 26. },
        )
        .variation("wght", 700.)
        .extra_letter_spacing(2.),
    );
    ui.add_space(6.);
}

impl Guide {
    pub(super) fn step(&self) -> Step {
        self.step
    }

    pub fn resume(view: &OnboardingView) -> Self {
        let mut guide = Self::default();
        if let Some(target) = view.target() {
            guide.room = Some(target);
            guide.step = Step::Voice;
            if view.speech_enabled
                && let Some((id, _)) = &view.default_voice
            {
                guide.step = Step::Summary;
                guide.speech = true;
                guide.reviewed_preset = Some((id.clone(), view.speech_enabled));
            }
        } else if view.uid.is_some() || view.room.is_some() {
            guide.step = Step::Room;
        }
        guide
    }

    pub fn open_lake(
        &mut self,
        ui: &mut egui::Ui,
        view: &OnboardingView,
        saved: bool,
        pending: bool,
        english: bool,
    ) -> Option<LakeAction> {
        if self.awaiting_lake && !pending {
            self.awaiting_lake = false;
            if view.dismissed {
                return Some(LakeAction::Enter);
            }
        }
        let remember = saved && !view.dismissed;
        let label = match (english, remember) {
            (false, true) => "进入湖面，下次直接打开",
            (true, true) => "Open lake and start here next time",
            (false, false) => "进入湖面",
            (true, false) => "Open lake",
        };
        let ink = crate::settings_ui::Ink::new(ui);
        let skip = egui::Button::new(egui::RichText::new(label).size(13.).color(ink.text))
            .fill(footer_glass(ui))
            .stroke(egui::Stroke::new(1., ink.line))
            .corner_radius(18)
            .min_size(egui::vec2(96., 35.));
        if !ui.add_enabled(!pending, skip).clicked() {
            return None;
        }
        if remember {
            self.awaiting_lake = true;
            Some(LakeAction::SaveLanding)
        } else {
            Some(LakeAction::Enter)
        }
    }

    fn retire(&mut self, status: Qr) {
        if let Some(a) = self.pending.take() {
            a.read.token.store(true, Ordering::Release);
        }
        self.status = status;
    }

    fn page(&mut self, s: Step) {
        self.retire(Qr::Idle);
        self.reviewed_preset = None;
        self.voice_choice = Default::default();
        self.step = s;
    }

    fn begin(&mut self, provider: Provider, v: &OnboardingView, now: Instant) -> Read {
        self.retire(Qr::Generating);
        let read = Read {
            token: Arc::new(AtomicBool::new(false)),
            provider,
        };
        self.pending = Some(Attempt {
            read: read.clone(),
            scope: v.account_scope(),
            deadline: now + GENERATION_LIMIT,
        });
        read
    }

    fn check_attempt(&mut self, now: Instant, v: &OnboardingView, confirming_uid: Option<u64>) {
        let Some(a) = &mut self.pending else { return };
        if now >= a.deadline {
            self.retire(Qr::Expired);
            return;
        }
        let current = v.account_scope();
        if a.scope == current {
            return;
        }
        let confirmed_uid = match self.status {
            Qr::Verifying(Confirmation::Bili { uid }) => Some(uid),
            _ => confirming_uid,
        };
        // Bili can publish the confirmed account before its room resolves.
        // Allow that handoff or the first resolved room, never a subsequent
        // account/room change. Doubao stays bound to the original room.
        if confirmed_uid.is_some()
            && current.0 == confirmed_uid
            && (a.scope.0 != current.0 || a.scope.1.is_none())
        {
            a.scope = current;
        } else {
            self.retire(Qr::Changed);
        }
    }

    /// The view is the host's current readback, not data carried by the reply.
    /// Ignore unrelated replies before even looking at their timing or status.
    /// A future transport must deliver a Bili Confirmed reply and the newly
    /// published account view together, before drawing that view. An account
    /// change rendered on its own has no authorization for this attempt.
    fn accept(&mut self, read: &Read, event: QrEvent, now: Instant, v: &OnboardingView) -> bool {
        if read.retired()
            || !self.pending.as_ref().is_some_and(|a| {
                a.read.provider == read.provider && Arc::ptr_eq(&read.token, &a.read.token)
            })
        {
            return false;
        }
        let confirming_uid = match (self.status, read.provider, event) {
            (
                Qr::Waiting | Qr::Scanned,
                Provider::Bili,
                QrEvent::Confirmed(Confirmation::Bili { uid }),
            ) if uid != 0 => Some(uid),
            _ => None,
        };
        self.check_attempt(now, v, confirming_uid);
        let Some(a) = &mut self.pending else {
            return false;
        };
        match (self.status, event) {
            (Qr::Generating, QrEvent::Issued { valid_until }) => {
                if valid_until <= now {
                    self.retire(Qr::Expired);
                } else {
                    a.deadline = valid_until.min(now + SCAN_LIMIT);
                    self.status = Qr::Waiting;
                }
            }
            (Qr::Waiting, QrEvent::Scanned) => self.status = Qr::Scanned,
            (Qr::Waiting | Qr::Scanned, QrEvent::Confirmed(c))
                if matches!(
                    (read.provider, c),
                    (Provider::Bili, Confirmation::Bili { uid: 1.. })
                        | (Provider::Doubao, Confirmation::Doubao)
                ) =>
            {
                self.status = Qr::Verifying(c);
                a.deadline = now + VERIFY_LIMIT;
            }
            (
                Qr::Verifying(Confirmation::Bili { uid }),
                QrEvent::Verified(Verification::Bili {
                    uid: verified_uid,
                    room,
                }),
            ) if uid == verified_uid && v.target() == Some((uid, room)) => {
                self.room = v.target();
                self.page(Step::Voice);
            }
            (Qr::Verifying(Confirmation::Doubao), QrEvent::Verified(Verification::Doubao))
                if self.room.is_some() && self.room == v.target() && v.doubao =>
            {
                self.speech = true;
                self.page(Step::Summary);
            }
            (Qr::Generating | Qr::Waiting | Qr::Scanned, QrEvent::Expired) => {
                self.retire(Qr::Expired)
            }
            (Qr::Generating | Qr::Waiting | Qr::Scanned, QrEvent::ScanFailed)
            | (Qr::Verifying(_), QrEvent::VerificationFailed) => self.retire(Qr::Failed),
            (Qr::Generating, QrEvent::Offline) => self.retire(Qr::Offline),
            _ => return false,
        }
        true
    }
    fn guard_room(&mut self, v: &OnboardingView) {
        if matches!(self.step, Step::Voice | Step::Doubao | Step::Summary)
            && (self.room.is_none() || self.room != v.target())
        {
            self.room = None;
            self.speech = false;
            self.page(Step::Room);
        }
        let voice_current = match &self.reviewed_preset {
            Some((id, enabled)) => {
                v.speech_enabled == *enabled
                    && v.default_voice
                        .as_ref()
                        .is_some_and(|(selected, _)| selected == id)
            }
            None => v.doubao,
        };
        if self.step == Step::Summary && self.speech && !voice_current {
            self.speech = false;
            self.page(Step::Voice);
        }
    }
    pub(crate) fn suspend_account(&mut self) {
        if let Some(view) = self.account_view.as_mut() {
            view.suspend_texture();
        }
    }

    pub(crate) fn show_account(
        &mut self,
        ui: &mut egui::Ui,
        v: &OnboardingView,
        english: bool,
        login: &crate::native_login_trial_host::NativeLoginTrialHost,
        revision: u64,
    ) -> Option<danmakuvoice::NativeRoomEntry> {
        use crate::native_login_trial_view::{LoginTrialAction, NativeLoginTrialView};
        self.guard_room(v);
        let t = |zh, en| if english { en } else { zh };
        if self.step == Step::Room {
            if back_button(ui, t("返回", "Back")) {
                login.dismiss();
                self.account_view = None;
                self.page(Step::Welcome);
                return None;
            }
            card_heading(ui, "sign in", t("连接直播间", "Connect to a live room"));
            let snapshot = login.snapshot();
            if v.target().is_none() {
                crate::settings_ui::hint(
                    ui,
                    t(
                        "用哔哩哔哩 App 扫码，自动找到你的直播间。",
                        "Scan with the Bilibili app to find your room.",
                    ),
                );
                ui.add_space(if ui.ctx().content_rect().height() <= 720. {
                    6.
                } else {
                    12.
                });
            }
            if let Some(target) = v.target()
                && (matches!(snapshot.phase, crate::native_login_trial_host::Phase::Idle)
                    || matches!(snapshot.phase, crate::native_login_trial_host::Phase::Active(
                        danmakuvoice::NativeBiliQrStatus::OwnRoomReady { uid, room }) if (uid, room) == target))
            {
                ui.label(format!("{}: {}", t("直播间", "Room"), target.1));
                if ui
                    .add(crate::settings_ui::Ink::new(ui).primary(t("继续", "Continue")))
                    .clicked()
                {
                    login.dismiss();
                    self.account_view = None;
                    self.room = Some(target);
                    self.page(Step::Voice);
                    return None;
                }
            }
            if v.target().is_none()
                && matches!(snapshot.phase, crate::native_login_trial_host::Phase::Idle)
            {
                empty_scan(ui, english);
            }
            let view = self
                .account_view
                .get_or_insert_with(|| Box::new(NativeLoginTrialView::saved()));
            match view.show(ui, &snapshot, english) {
                Some(LoginTrialAction::Begin) => {
                    login.begin();
                }
                Some(LoginTrialAction::Cancel(owner)) => {
                    login.cancel(&owner);
                }
                None => {}
            }
        } else if self.step == Step::Summary {
            if back_button(ui, t("返回", "Back")) {
                self.page(if self.voice_choice.reviewed {
                    Step::Doubao
                } else {
                    Step::Voice
                });
                return None;
            }
            self.summary(ui, v, english);
            if let Some((uid, room)) = self.room
                && v.target() == self.room
                && primary_button(ui, t("进入直播间", "Enter the room"), ui.available_width())
                    .clicked()
            {
                return Some(danmakuvoice::NativeRoomEntry {
                    uid,
                    room,
                    revision,
                    speech: self.speech,
                });
            }
            ui.weak(t(
                "OBS 可以稍后在设置里连接。",
                "You can connect OBS later in Settings.",
            ));
        } else if self.step == Step::Welcome {
            brand(ui, english, false);
            if start_button(ui, english).clicked() {
                self.page(Step::Room);
            }
        } else if self.step == Step::Doubao {
            self.doubao_header(ui, english);
        } else {
            if back_button(ui, t("返回", "Back")) {
                self.page(Step::Room);
                return None;
            }
            card_heading(ui, "voices", t("要读出弹幕吗？", "Read messages aloud?"));
            ui.weak(t(
                "其他语音服务可以稍后在设置中添加。",
                "You can add other speech services later in settings.",
            ));
            let offer_doubao = v.default_voice.is_none() && (v.doubao_sign_in || v.doubao);
            card_gap(ui, if offer_doubao { 12. } else { 40. });
            ui.strong(t("选择声音", "Choose a voice"));
            if let Some((id, name)) = &v.default_voice {
                if ui
                    .add(
                        egui::Button::new(format!("{}{name}", t("使用声音：", "Use voice: ")))
                            .min_size(egui::vec2(ui.available_width(), 42.)),
                    )
                    .clicked()
                {
                    self.speech = true;
                    self.page(Step::Summary);
                    self.reviewed_preset = Some((id.clone(), v.speech_enabled));
                }
            } else {
                if offer_doubao
                    && ui
                        .add(
                            crate::settings_ui::Ink::new(ui)
                                .primary(t("用豆包播报", "Read aloud with Doubao"))
                                .min_size(egui::vec2(ui.available_width(), 40.)),
                        )
                        .clicked()
                {
                    self.page(Step::Doubao);
                    return None;
                }
                ui.label(t(
                    "尚未选择默认声音，仍可接收弹幕。",
                    "No default voice selected. You can still receive chat.",
                ));
            }
            card_gap(ui, 12.);
            ui.separator();
            if ui
                .add(
                    egui::Button::new(guide_text(
                        ui,
                        t("暂时只看弹幕", "View messages for now"),
                        crate::fonts::BOLD,
                        19.,
                    ))
                    .frame(false)
                    .min_size(egui::vec2(ui.available_width(), 42.)),
                )
                .clicked()
            {
                self.speech = false;
                self.page(Step::Summary);
            }
            ui.weak(t(
                "不需要音频设备，随时可以在设置中开启。",
                "No audio device needed. Turn it on any time in settings.",
            ));
        }
        None
    }

    fn summary(&self, ui: &mut egui::Ui, v: &OnboardingView, english: bool) {
        let t = |zh, en| if english { en } else { zh };
        card_heading(ui, "ready", t("准备好了", "You're ready"));
        ui.weak(t(
            "接下来，就让弹幕落在湖面上。",
            "Let your chat settle onto the lake.",
        ));
        card_gap(
            ui,
            if ui.ctx().content_rect().height() <= 720. {
                24.
            } else {
                74.
            },
        );
        ui.horizontal_top(|ui| {
            let width = ui.available_width();
            let room_width = (width * 0.34).max(80.).min(width);
            ui.allocate_ui_with_layout(
                egui::vec2(room_width, 0.),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    if let Some((_, room)) = self.room {
                        ui.weak(t("直播间", "Live room"));
                        card_gap(ui, 8.);
                        let name = v
                            .account_name
                            .as_deref()
                            .unwrap_or(t("我的直播间", "My live room"));
                        ui.horizontal_wrapped(|ui| {
                            ui.label(guide_text(ui, name, crate::fonts::DISPLAY, 20.));
                            ui.label(
                                guide_text(ui, &room.to_string(), crate::fonts::ITALIC, 17.).weak(),
                            );
                        });
                    }
                },
            );
            ui.vertical(|ui| {
                let voice = if self.speech {
                    v.default_voice
                        .as_ref()
                        .map_or(t("豆包", "Doubao"), |(_, name)| name.as_str())
                } else {
                    t("暂时只看弹幕", "View messages for now")
                };
                ui.weak(t("声音", "Voices"));
                card_gap(ui, 8.);
                ui.label(guide_text(ui, voice, crate::fonts::DISPLAY, 20.));
            });
        });
        card_gap(ui, 12.);
        ui.separator();
        card_gap(
            ui,
            if ui.ctx().content_rect().height() <= 720. {
                8.
            } else {
                39.
            },
        );
    }

    /// The normal native entry point never dispatches a login request. Tests
    /// drive the same controls and inject scoped, synthetic replies directly.
    pub fn show(&mut self, ui: &mut egui::Ui, v: &OnboardingView, english: bool) {
        let now = Instant::now();
        if let Some(read) = self.draw(ui, v, english, now, |_, _| {}) {
            self.accept(&read, QrEvent::Offline, now, v);
            ui.ctx().request_repaint();
        }
        if let Some(a) = &self.pending {
            ui.ctx()
                .request_repaint_after(a.deadline.saturating_duration_since(now));
        }
    }

    fn draw(
        &mut self,
        ui: &mut egui::Ui,
        v: &OnboardingView,
        english: bool,
        now: Instant,
        mut widget: impl FnMut(&str, &egui::Response),
    ) -> Option<Read> {
        self.check_attempt(now, v, None);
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
                brand(ui, english, false);
                if v.done {
                    ui.weak(t(
                        "这个配置已完成过引导。",
                        "Setup has already been completed in this profile.",
                    ));
                }
                let start = start_button(ui, english);
                widget("start", &start);
                if start.clicked() {
                    self.page(Step::Room);
                    if v.target().is_none() {
                        return Some(self.begin(Provider::Bili, v, now));
                    }
                }
            }
            Step::Room => {
                card_heading(ui, "sign in", t("连接直播间", "Connect to a live room"));
                if let Some(target) = v.target().filter(|_| self.pending.is_none()) {
                    ui.label(format!("{}: {}", t("直播间", "Room"), target.1));
                    if hit("continue", ui, t("继续", "Continue"), true) {
                        self.room = Some(target);
                        self.page(Step::Voice);
                    }
                } else {
                    if self.pending.is_none() && v.uid.is_some() {
                        ui.label(t(
                            "已登录，尚未核验当前账号的直播间。",
                            "Signed in. The room for this account has not been verified.",
                        ));
                    }
                    if matches!(self.status, Qr::Idle | Qr::Offline) {
                        empty_scan(ui, english);
                    }
                    if self.qr_controls(ui, english, &mut hit) {
                        return Some(self.begin(Provider::Bili, v, now));
                    }
                }
            }
            Step::Voice => {
                card_heading(ui, "voices", t("要读出弹幕吗？", "Read messages aloud?"));
                ui.weak(t(
                    "其他语音服务可以稍后在设置中添加。",
                    "You can add other speech services later in settings.",
                ));
                ui.add_space(16.);
                ui.strong(t("选择声音", "Choose a voice"));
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
                        return Some(self.begin(Provider::Doubao, v, now));
                    }
                }
                if hit(
                    "silent",
                    ui,
                    t("暂时只看弹幕", "View messages for now"),
                    true,
                ) {
                    self.speech = false;
                    self.page(Step::Summary);
                }
            }
            Step::Doubao => {
                card_heading(ui, "voices", t("连接豆包", "Connect Doubao"));
                if self.qr_controls(ui, english, &mut hit) {
                    return Some(self.begin(Provider::Doubao, v, now));
                }
                if hit(
                    "silent",
                    ui,
                    t("暂时只看弹幕", "View messages for now"),
                    true,
                ) {
                    self.speech = false;
                    self.page(Step::Summary);
                }
            }
            Step::Summary => {
                self.summary(ui, v, english);
                ui.add_enabled(false, egui::Button::new(t("进入直播间", "Enter the room")));
            }
        }
        ui.weak(t(
            "离线引导预览，不登录、不开始接收。",
            "Offline setup preview. No sign-in or room connection.",
        ));
        None
    }
    fn qr_controls(
        &mut self,
        ui: &mut egui::Ui,
        english: bool,
        hit: &mut impl FnMut(&str, &mut egui::Ui, &str, bool) -> bool,
    ) -> bool {
        let t = |zh, en| if english { en } else { zh };
        let label = match self.status {
            Qr::Idle | Qr::Offline => t(
                "离线模式无法生成二维码。",
                "A QR code cannot be generated offline.",
            ),
            Qr::Generating => t("正在准备二维码。", "Preparing a QR code."),
            Qr::Waiting => t("等待扫码。", "Waiting for scan."),
            Qr::Scanned => t("已扫码，请在手机确认。", "Scanned. Confirm on your phone."),
            Qr::Verifying(Confirmation::Bili { .. }) => t(
                "已确认扫码，等待核验账号与直播间。",
                "Scan confirmed. Verifying the account and room.",
            ),
            Qr::Verifying(Confirmation::Doubao) => t(
                "已确认扫码，等待核验豆包授权。",
                "Scan confirmed. Verifying Doubao authorization.",
            ),
            Qr::Canceled => t("已取消扫码。", "Scan canceled."),
            Qr::Expired => t("扫码请求已过期。", "The scan request has expired."),
            Qr::Changed => t("账号或直播间已变化。", "The account or room changed."),
            Qr::Failed => t(
                "未完成登录，可重新检查。",
                "Sign-in did not complete. Try again.",
            ),
        };
        ui.label(label);
        if self.pending.is_some() {
            if hit("cancel", ui, t("取消扫码", "Cancel scan"), true) {
                self.retire(Qr::Canceled);
            }
            false
        } else {
            hit("retry", ui, t("重新检查", "Check again"), true)
        }
    }
}
#[cfg(any(test, feature = "qa-fixtures"))]
pub(crate) mod qa_login;

#[cfg(test)]
mod qr_fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2};
    use serde_json::json;

    // All identity data in these tests is synthetic; no login/HTTP agent exists.
    pub(super) fn snapshot(uid: Option<u64>, room: Option<u64>, doubao: bool) -> OnboardingView {
        OnboardingView::read(&json!({"network_disabled":true,"onboarding_done":false,"account":{"user_id":uid},"setup":{"mode":"account","uid":uid,"room_id":room},
            "connections":[{"settings":{"provider":"doubao"},"has_credential":doubao}],"qr":{"status":"idle"}}),None).unwrap()
    }

    #[test]
    fn saved_room_requires_completed_setup_and_current_account_binding() {
        let mut v = snapshot(Some(42), Some(77), false);
        v.dismissed = true;
        assert!(v.reconnect_entry(8).is_none());
        v.done = true;
        let entry = v.reconnect_entry(8).unwrap();
        assert_eq!((entry.uid, entry.room, entry.revision), (42, 77, 8));
        assert!(!entry.speech);
        v.owner = Some(10);
        assert!(v.reconnect_entry(8).is_none());
        v.owner = None;
        assert!(v.reconnect_entry(8).is_none());
        v.verified_watch = true;
        v.speech_enabled = true;
        assert!(v.reconnect_entry(9).unwrap().speech);
        v.uid = None;
        assert!(v.reconnect_entry(9).is_none());
        v.uid = Some(42);
        v.room = None;
        assert!(v.reconnect_entry(9).is_none());
    }

    // Use the previous frame's widget bounds instead of hard-coded OS coordinates.
    pub(super) fn press(
        g: &mut Guide,
        v: &OnboardingView,
        target: &str,
        now: Instant,
    ) -> Option<Read> {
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
                    let next = g.draw(ui, v, false, now, |id, r| {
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

    fn issued(g: &mut Guide, r: &Read, t: Instant, v: &OnboardingView) {
        assert!(g.accept(
            r,
            QrEvent::Issued {
                valid_until: t + Duration::from_secs(60)
            },
            t,
            v,
        ));
    }

    const BILI_CONFIRMED: QrEvent = QrEvent::Confirmed(Confirmation::Bili { uid: 11 });
    const BILI_VERIFIED: QrEvent = QrEvent::Verified(Verification::Bili { uid: 11, room: 77 });
    const DOUBAO_CONFIRMED: QrEvent = QrEvent::Confirmed(Confirmation::Doubao);
    const DOUBAO_VERIFIED: QrEvent = QrEvent::Verified(Verification::Doubao);

    #[test]
    fn resumed_summary_rechecks_default_voice_and_room_before_each_draw() {
        let data = json!({"network_disabled":true, "onboarding_done":false,
            "account":{"user_id":11}, "setup":{"mode":"account","uid":11,"room_id":77,"tts_enabled":true},
            "rules":{"default_preset_id":"local"}});
        let view = OnboardingView::read(&data, Some("本地音色")).unwrap();
        for (path, change, step) in [
            (
                "/rules/default_preset_id",
                json!("replacement"),
                Step::Voice,
            ),
            ("/setup/tts_enabled", json!(false), Step::Voice),
            ("/setup/uid", json!(99), Step::Room),
            ("/setup/room_id", json!(123), Step::Room),
        ] {
            let mut changed = data.clone();
            *changed.pointer_mut(path).unwrap() = change;
            let mut guide = Guide::resume(&view);
            assert_eq!(guide.step, Step::Summary);
            let ctx = egui::Context::default();
            let changed = OnboardingView::read(&changed, Some("同名或新音色")).unwrap();
            ctx.run_ui(Default::default(), |ui| guide.show(ui, &changed, false))
                .textures_delta
                .clear();
            assert_eq!(guide.step, step);
        }
    }

    #[test]
    fn room_page_does_not_offer_a_previous_accounts_saved_room() {
        let data = json!({"network_disabled":true,"onboarding_done":false,"account":{"user_id":11},
            "setup":{"mode":"account","uid":22,"room_id":77}});
        let view = OnboardingView::read(&data, None).unwrap();
        let mut guide = Guide::default();
        assert!(press(&mut guide, &view, "start", Instant::now()).is_some());
        assert_eq!(guide.step, Step::Room);
        assert!(view.target().is_none());
    }

    #[test]
    fn creating_and_cancelling_uses_real_controls_and_rejects_old_replies() {
        let t = Instant::now();
        let empty = snapshot(None, None, false);
        let mut g = Guide::default();
        let old = press(&mut g, &empty, "start", t).unwrap();
        assert_eq!((g.step, g.status), (Step::Room, Qr::Generating));
        assert!(!old.retired());
        issued(&mut g, &old, t, &empty);
        assert_eq!(g.status, Qr::Waiting);
        assert!(g.accept(&old, QrEvent::Scanned, t, &empty));
        assert_eq!(g.status, Qr::Scanned);
        press(&mut g, &empty, "cancel", t);
        assert_eq!((g.step, g.status), (Step::Room, Qr::Canceled));
        assert!(old.retired());
        let retry = press(&mut g, &empty, "retry", t).unwrap();
        issued(&mut g, &retry, t, &empty);
        assert!(!g.accept(&old, QrEvent::Expired, t, &empty));
        assert!(!g.accept(&old, BILI_VERIFIED, t, &snapshot(Some(11), Some(77), false)));
        assert_eq!((g.step, g.status), (Step::Room, Qr::Waiting));

        // Going Back and discarding the whole guide both retire the request.
        press(&mut g, &empty, "back", t);
        assert_eq!((g.step, g.status), (Step::Welcome, Qr::Idle));
        assert!(retry.retired());
        let discarded = press(&mut g, &empty, "start", t).unwrap();
        drop(g);
        assert!(discarded.retired());
        let mut opened = Guide::default();
        let fresh = press(&mut opened, &empty, "start", t).unwrap();
        assert!(!opened.accept(&discarded, QrEvent::Scanned, t, &empty));
        assert!(!fresh.retired());
    }

    #[test]
    fn qr_and_verification_deadlines_are_inclusive_and_do_not_reuse_generation() {
        let t = Instant::now();
        let empty = snapshot(None, None, false);
        let mut g = Guide::default();
        let stuck = press(&mut g, &empty, "start", t).unwrap();
        // This time only the render clock moves; the old request produces
        // no events. "Retry" becomes available at its deadline anyway.
        let t = t + GENERATION_LIMIT;
        let stale = press(&mut g, &empty, "retry", t).unwrap();
        assert!(stuck.retired());
        assert!(!g.accept(&stuck, QrEvent::Scanned, t, &empty));
        assert!(g.accept(&stale, QrEvent::Issued { valid_until: t }, t, &empty));
        assert_eq!(g.status, Qr::Expired);
        let timed_out = press(&mut g, &empty, "retry", t).unwrap();
        let scan_deadline = t + Duration::from_secs(2);
        assert!(g.accept(
            &timed_out,
            QrEvent::Issued {
                valid_until: scan_deadline
            },
            t,
            &empty,
        ));
        assert!(!g.accept(
            &timed_out,
            QrEvent::Issued {
                valid_until: t + SCAN_LIMIT
            },
            t + Duration::from_secs(1),
            &empty,
        ));
        assert!(!g.accept(&timed_out, BILI_CONFIRMED, scan_deadline, &empty));
        assert_eq!(g.status, Qr::Expired);
        assert!(timed_out.retired());

        let newer = press(&mut g, &empty, "retry", scan_deadline).unwrap();
        issued(&mut g, &newer, scan_deadline, &empty);
        assert!(!g.accept(&timed_out, QrEvent::Scanned, scan_deadline, &empty));
        assert!(g.accept(&newer, BILI_CONFIRMED, scan_deadline, &empty));
        let room = snapshot(Some(11), Some(77), false);
        assert!(!g.accept(
            &newer,
            BILI_CONFIRMED,
            scan_deadline + Duration::from_secs(1),
            &empty
        ));
        assert!(!g.accept(&newer, BILI_VERIFIED, scan_deadline + VERIFY_LIMIT, &room));
        assert_eq!((g.step, g.status), (Step::Room, Qr::Expired));
        assert!(g.room.is_none());
    }

    #[test]
    fn verified_bili_room_needs_matching_readback_and_blocks_stale_phase_updates() {
        let t = Instant::now();
        let empty = snapshot(None, None, false);
        let auth_only = snapshot(Some(11), None, false);
        let verified = snapshot(Some(11), Some(77), false);
        let mut g = Guide::default();
        let read = press(&mut g, &empty, "start", t).unwrap();
        issued(&mut g, &read, t, &empty);
        assert!(!g.accept(&read, DOUBAO_CONFIRMED, t, &empty));
        assert!(!g.accept(&read, BILI_VERIFIED, t, &empty));
        assert!(g.accept(&read, BILI_CONFIRMED, t, &auth_only));
        assert!(!g.accept(&read, QrEvent::Expired, t, &auth_only));
        assert!(!g.accept(&read, QrEvent::ScanFailed, t, &auth_only));
        assert!(!g.accept(&read, QrEvent::Scanned, t, &auth_only));
        assert!(!g.accept(&read, BILI_VERIFIED, t, &auth_only));
        assert_eq!(g.step, Step::Room);
        assert!(g.room.is_none());

        let wrong_room = QrEvent::Verified(Verification::Bili { uid: 11, room: 78 });
        assert!(!g.accept(&read, wrong_room, t, &verified));
        assert!(g.accept(&read, BILI_VERIFIED, t, &verified));
        assert_eq!((g.step, g.room), (Step::Voice, Some((11, 77))));
        assert!(read.retired());
        press(&mut g, &verified, "silent", t);
        assert_eq!(g.step, Step::Summary);
        assert!(!g.speech);
        g.guard_room(&snapshot(Some(11), Some(88), false));
        assert_eq!(g.step, Step::Room);
    }

    #[test]
    fn uncorrelated_account_snapshot_before_confirmation_retires_attempt() {
        let t = Instant::now();
        let original = snapshot(None, None, false);
        let auth_only = snapshot(Some(11), None, false);
        let mut guide = Guide::default();
        let read = press(&mut guide, &original, "start", t).unwrap();
        issued(&mut guide, &read, t, &original);
        assert!(guide.accept(&read, QrEvent::Scanned, t, &original));

        // The host published the account one frame too early. This is
        // indistinguishable from a different account operation. The real
        // controls keep a new retry separate, so original replies fail closed.
        let retry = press(&mut guide, &auth_only, "retry", t).unwrap();
        assert!(read.retired());
        assert!(!guide.accept(&read, BILI_CONFIRMED, t, &auth_only));
        assert!(!retry.retired());
        assert_eq!((guide.step, guide.status), (Step::Room, Qr::Generating));
        assert!(guide.room.is_none());
    }

    #[test]
    fn room_change_during_verification_retires_attempt_even_if_room_changes_back() {
        let t = Instant::now();
        let empty = snapshot(None, None, false);
        let room = snapshot(Some(11), Some(77), false);
        let mut g = Guide::default();
        let read = press(&mut g, &empty, "start", t).unwrap();
        issued(&mut g, &read, t, &empty);
        assert!(g.accept(&read, BILI_CONFIRMED, t, &room));
        g.check_attempt(t, &snapshot(Some(11), Some(88), false), None);
        assert_eq!(g.status, Qr::Changed);
        assert!(!g.accept(&read, BILI_VERIFIED, t, &room));
        assert_eq!(g.step, Step::Room);
        assert!(g.room.is_none());
    }

    #[test]
    fn doubao_requires_current_provider_ticket_current_room_and_current_authorization() {
        let t = Instant::now();
        let target = snapshot(Some(11), Some(77), false);
        let authorized = snapshot(Some(11), Some(77), true);
        let mut g = Guide::default();
        assert!(press(&mut g, &target, "start", t).is_none());
        press(&mut g, &target, "continue", t);
        let first = press(&mut g, &target, "speech", t).unwrap();
        issued(&mut g, &first, t, &target);
        assert!(!g.accept(&first, BILI_CONFIRMED, t, &target));
        assert!(g.accept(&first, DOUBAO_CONFIRMED, t, &target));
        assert!(!g.accept(&first, DOUBAO_VERIFIED, t, &target));
        assert!(g.accept(&first, QrEvent::VerificationFailed, t, &target));
        assert_eq!(g.status, Qr::Failed);
        let retry = press(&mut g, &target, "retry", t).unwrap();
        issued(&mut g, &retry, t, &target);
        assert!(g.accept(&retry, DOUBAO_CONFIRMED, t, &target));
        assert!(!g.accept(&first, DOUBAO_VERIFIED, t, &authorized));
        assert!(g.accept(&retry, DOUBAO_VERIFIED, t, &authorized));
        assert_eq!(g.step, Step::Summary);
        assert!(g.speech);
        g.guard_room(&target);
        assert_eq!(g.step, Step::Voice);

        let invalidated = press(&mut g, &target, "speech", t).unwrap();
        issued(&mut g, &invalidated, t, &target);
        let switched = snapshot(Some(21), Some(77), true);
        assert!(!g.accept(&invalidated, DOUBAO_CONFIRMED, t, &switched));
        assert!(invalidated.retired());
        assert!(!g.accept(&invalidated, DOUBAO_CONFIRMED, t, &target));
        assert_ne!(g.step, Step::Summary);
    }

    #[test]
    fn real_preview_show_never_uses_qr_snapshot_or_dispatches_a_provider() {
        let c = danmakuvoice::OfflinePreview::open().unwrap();
        let mut local = c.snapshot_since(None).unwrap();
        // Aggregate QR fields have no native request token. Even injected
        // compatibility metadata must not satisfy or expire this attempt.
        local["qr"] =
            json!({"provider": "bilibili", "status": "expired", "image_data_url": "not-a-qr"});
        let v = OnboardingView::read(&local, None).unwrap();
        assert!(v.target().is_none());
        assert!(!v.done);
        assert!(!v.doubao);
        assert!(OnboardingView::read(&json!({"network_disabled":false}), None).is_err());
        // The native UI entry point handles a click exactly as the running app
        // does, without bypassing it by injecting the Offline response.
        let mut g = Guide::default();
        let ctx = Context::default();
        let mut bounds = None;
        let mut out = ctx.run_ui(RawInput::default(), |ui| {
            g.draw(ui, &v, true, Instant::now(), |id, r| {
                if id == "start" {
                    bounds = Some(r.rect);
                }
            });
        });
        out.textures_delta.clear();
        let pos = bounds.unwrap().center();
        for pressed in [true, false] {
            let mut out = ctx.run_ui(
                RawInput {
                    events: vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::default(),
                        },
                    ],
                    ..Default::default()
                },
                |ui| g.show(ui, &v, true),
            );
            out.textures_delta.clear();
        }
        assert_eq!((g.step, g.status), (Step::Room, Qr::Offline));
        assert!(g.pending.is_none());
        assert!(g.room.is_none());
        assert!(
            !c.snapshot_since(None).unwrap()["onboarding_done"]
                .as_bool()
                .unwrap()
        );
    }
}
