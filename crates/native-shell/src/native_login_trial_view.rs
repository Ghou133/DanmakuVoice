//! Render-only surface for the separately mounted native QR trial.
//! The actor owns attempts and is the only caller of the login controller.
//! QR pixels never become selectable text or a clipboard, report, or capture action.
use crate::native_login_trial_host::{AttemptId, Phase, Snapshot};
use danmakuvoice::{
    NativeBiliQrStatus as Stage, NativeBiliRoomFailure as RoomFailure, NativeQrPixels,
};
use eframe::egui;
use std::{
    sync::{Arc, Weak},
    time::Instant,
};

pub(crate) enum LoginTrialAction {
    Begin,
    Cancel(AttemptId),
}

#[derive(Default)]
pub(crate) struct NativeLoginTrialView {
    saved: bool,
    room_settings: bool,
    owner: Option<AttemptId>,
    suppressed: Option<AttemptId>,
    texture: Option<QrTexture>,
}

struct QrTexture {
    raster: RasterId,
    handle: egui::TextureHandle,
}

enum RasterId {
    Native(Weak<NativeQrPixels>),
    #[cfg(test)]
    Fixture(u64),
}

impl RasterId {
    fn same(&self, rhs: &Self) -> bool {
        match (self, rhs) {
            (Self::Native(a), Self::Native(b)) => a.ptr_eq(b),
            #[cfg(test)]
            (Self::Fixture(a), Self::Fixture(b)) => a == b,
            #[cfg(test)]
            _ => false,
        }
    }
}

struct ScanImage<'a> {
    source: RasterId,
    side: usize,
    gray: &'a [u8],
    expires_at: Instant,
}

impl<'a> ScanImage<'a> {
    fn new(pixels: &'a Arc<NativeQrPixels>, expires_at: Instant) -> Self {
        Self {
            source: RasterId::Native(Arc::downgrade(pixels)),
            side: pixels.side(),
            gray: pixels.as_gray8(),
            expires_at,
        }
    }
}

impl NativeLoginTrialView {
    pub(crate) fn saved() -> Self {
        Self {
            saved: true,
            ..Self::default()
        }
    }

    pub(crate) fn room_settings() -> Self {
        Self {
            room_settings: true,
            ..Self::saved()
        }
    }

    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        snapshot: &Snapshot,
        english: bool,
    ) -> Option<LoginTrialAction> {
        if self.saved
            && !self.room_settings
            && snapshot.owner.is_none()
            && matches!(snapshot.phase, Phase::Idle)
        {
            self.texture = None;
            self.owner = None;
            self.suppressed = None;
            let label = localized(("开始哔哩哔哩登录", "Start Bilibili sign-in"), english);
            let clicked = ui
                .vertical_centered(|ui| {
                    let ink = crate::settings_ui::Ink::new(ui);
                    let b = ui.add(
                        ink.primary(label)
                            .min_size(egui::vec2(ui.available_width().min(244.), 40.))
                            .corner_radius(20),
                    );
                    ui.add_space(4.);
                    crate::settings_ui::hint(
                        ui,
                        localized(
                            (
                                "确认后，账号会保存在这台电脑上。",
                                "Once confirmed, the account is saved on this computer.",
                            ),
                            english,
                        ),
                    );
                    b.clicked()
                })
                .inner;
            return clicked.then_some(LoginTrialAction::Begin);
        }
        let scan = match (&snapshot.owner, &snapshot.phase) {
            (
                Some(_),
                Phase::Active(
                    Stage::WaitingForScan { pixels, expires_at }
                    | Stage::WaitingForConfirmation { pixels, expires_at },
                ),
            ) => Some(ScanImage::new(pixels, *expires_at)),
            _ => None,
        };
        self.show_frame(
            ui,
            snapshot.owner.as_ref(),
            phase_text(&snapshot.phase),
            scan,
            english,
            Instant::now,
        )
    }

    /// Call on dismissal/close, before queuing the owner cancellation. A snapshot
    /// already borrowed by this view cannot bring that attempt's QR back.
    pub(crate) fn retire(&mut self) {
        self.texture = None;
        self.suppressed = self.owner.clone();
    }

    /// A minimized or inactive viewport need not retain its QR texture. Do not
    /// change cancellation state: a still-current ticket can redraw on restore
    /// only after passing the usual same-owner and deadline checks.
    pub(crate) fn suspend_texture(&mut self) {
        self.texture = None;
    }

    fn show_frame(
        &mut self,
        ui: &mut egui::Ui,
        owner: Option<&AttemptId>,
        mut text: PhaseText,
        mut scan: Option<ScanImage<'_>>,
        english: bool,
        clock: impl Fn() -> Instant,
    ) -> Option<LoginTrialAction> {
        let t = |pair| localized(pair, english);
        if self.owner.as_ref() != owner {
            self.texture = None;
            self.owner = owner.cloned();
            self.suppressed = None;
        }
        if owner.is_some() && owner == self.suppressed.as_ref() && text.cancel.is_some() {
            scan = None;
            text = PhaseText::new(CANCELING);
        }
        // Do not display any attempt-specific material if an actor programming
        // error ever publishes it without an exact owner.
        if owner.is_none()
            && (scan.is_some()
                || text.cancel.is_some()
                || text.uid.is_some()
                || text.room.is_some())
        {
            scan = None;
            text = PhaseText::new((
                "当前登录尝试不可用。",
                "This sign-in attempt is unavailable.",
            ));
        }
        if scan
            .as_ref()
            .is_some_and(|image| clock() >= image.expires_at)
        {
            scan = None;
            text.heading = QR_DEADLINE;
        }
        if scan.is_none() {
            // This precedes emitting any shapes for terminal, hidden, or expired states.
            self.texture = None;
        }

        // Reserve the settings card first, then paint any current pixels only
        // after processing cancellation and rechecking the owner's deadline.
        let scan_slot = if self.room_settings {
            ui.add_space(if ui.ctx().content_rect().height() > 600. {
                30.
            } else {
                20.
            });
            let side = ui.available_width().min(210.);
            let slot = ui
                .vertical_centered(|ui| {
                    ui.allocate_exact_size(egui::Vec2::splat(side), egui::Sense::hover())
                        .0
                })
                .inner;
            if scan.is_some() {
                ui.painter().rect_filled(slot, 21., egui::Color32::WHITE);
            } else {
                crate::onboarding::art::ready(ui, slot, t(("尚无二维码", "No QR code")));
            }
            ui.add_space(16.);
            Some(slot)
        } else {
            fixed(
                ui,
                if self.saved {
                    t((
                        "扫码确认后，账号会保存在这台电脑上。",
                        "Once confirmed, the account is saved on this computer.",
                    ))
                } else {
                    t((
                        "登录试用仅使用本次独立档案。开始后才会连接哔哩哔哩，不会接入直播弹幕。",
                        "This trial uses a separate temporary profile. It contacts Bilibili only after you start and does not connect to live chat.",
                    ))
                },
            );
            ui.separator();
            None
        };
        fixed(ui, egui::RichText::new(t(text.heading)).strong());
        if let Some(note) = text.note {
            fixed(ui, t(note));
        }
        if let Some(uid) = text.uid {
            fixed(ui, format!("{}: {uid}", t(("账号 UID", "Account UID"))));
        }
        if let Some(room) = text.room {
            fixed(ui, format!("{}: {room}", t(("本人房间", "Own room"))));
        }

        if self.room_settings && text.cancel == Some(CANCEL) {
            ui.add_space(12.);
            fixed(
                ui,
                t(("用哔哩哔哩 App 扫一扫", "Scan with the Bilibili app")),
            );
            fixed(ui, t(("在手机上确认登录", "Confirm sign-in on your phone")));
            ui.add_space(12.);
        }
        let can_replace = self.room_settings && scan.is_some();
        let start_label = if self.room_settings {
            t(("换一张", "Get a new code"))
        } else {
            t(("开始哔哩哔哩登录", "Start Bilibili sign-in"))
        };
        if (text.can_start || can_replace)
            && ui
                .push_id("native-login-trial-start", |ui| ui.button(start_label))
                .inner
                .clicked()
        {
            self.retire();
            return Some(LoginTrialAction::Begin);
        }

        if let (Some(label), Some(owner)) = (text.cancel, owner)
            && ui
                .push_id("native-login-trial-cancel", |ui| ui.button(t(label)))
                .inner
                .clicked()
        {
            // Process the button before QR layout/paint: the clicked frame itself
            // emits no QR shape, even before the actor consumes this command.
            self.retire();
            return Some(LoginTrialAction::Cancel(owner.clone()));
        }

        if let Some(image) = scan {
            let mut slot_ui =
                scan_slot.map(|rect| ui.new_child(egui::UiBuilder::new().max_rect(rect)));
            let warning = match self.paint_scan(slot_ui.as_mut().unwrap_or(ui), image, &clock) {
                ScanPaint::Drawn => None,
                ScanPaint::TooSmall => Some((
                    "请扩大窗口以显示完整的二维码。",
                    "Enlarge the window to display the complete QR code.",
                )),
                ScanPaint::Invalid => Some((
                    "无法显示二维码。请取消后重试。",
                    "The QR code cannot be shown. Cancel and try again.",
                )),
                ScanPaint::Expired => Some(QR_DEADLINE),
            };
            if let Some(warning) = warning {
                fixed(ui, t(warning));
            }
        }
        None
    }

    fn paint_scan(
        &mut self,
        ui: &mut egui::Ui,
        image: ScanImage<'_>,
        clock: impl Fn() -> Instant,
    ) -> ScanPaint {
        let ScanImage {
            source,
            side,
            gray,
            expires_at,
        } = image;
        // One remaining-time wake, no ticking animation or recurring polling.
        let now = clock();
        if now >= expires_at {
            self.texture = None;
            return ScanPaint::Expired;
        }
        ui.ctx()
            .request_repaint_after(expires_at.saturating_duration_since(now));
        if !(29..=185).contains(&side) || gray.len() != side * side {
            self.texture = None;
            return ScanPaint::Invalid;
        }
        let area = ui.available_rect_before_wrap().intersect(ui.clip_rect());
        let Some(rect) = qr_rect(area, ui.pixels_per_point(), side) else {
            self.texture = None;
            return ScanPaint::TooSmall;
        };
        let texture = match self.texture.take().filter(|t| t.raster.same(&source)) {
            Some(texture) => texture,
            None => {
                let color = egui::ColorImage::from_gray([side, side], gray);
                if clock() >= expires_at {
                    return ScanPaint::Expired;
                }
                QrTexture {
                    raster: source,
                    handle: ui.ctx().load_texture(
                        "native-login-trial-gray8",
                        color,
                        egui::TextureOptions::NEAREST,
                    ),
                }
            }
        };
        ui.allocate_rect(rect, egui::Sense::hover());
        if clock() >= expires_at {
            return ScanPaint::Expired;
        }
        ui.painter().image(
            texture.handle.id(),
            rect,
            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );
        self.texture = Some(texture);
        ScanPaint::Drawn
    }
}

enum ScanPaint {
    Drawn,
    TooSmall,
    Invalid,
    Expired,
}

fn qr_rect(area: egui::Rect, ppp: f32, side: usize) -> Option<egui::Rect> {
    const MAX_POINT_SIDE: f32 = 224.0;
    if side == 0 || !ppp.is_finite() || ppp <= 0.0 || !area.min.is_finite() {
        return None;
    }
    // Position and every module boundary align to physical pixel edges. Starting
    // at ceil and ending at floor ensure the white quiet zone is never clipped.
    let x = (area.min.x * ppp).ceil();
    let y = (area.min.y * ppp).ceil();
    let available = ((area.max.x * ppp).floor() - x)
        .min((area.max.y * ppp).floor() - y)
        .min((MAX_POINT_SIDE * ppp).floor());
    let module = (available / side as f32).floor();
    if !module.is_finite() || module < 1.0 {
        return None;
    }
    let span = module * side as f32;
    Some(egui::Rect::from_min_max(
        egui::pos2(x / ppp, y / ppp),
        egui::pos2((x + span) / ppp, (y + span) / ppp),
    ))
}

fn fixed(ui: &mut egui::Ui, text: impl Into<egui::WidgetText>) {
    ui.add(egui::Label::new(text.into()).selectable(false));
}

type CopyPair = (&'static str, &'static str);

const CANCELING: CopyPair = ("正在取消本次尝试。", "Canceling this attempt.");
const CANCEL: CopyPair = ("取消本次登录", "Cancel sign-in");
const QR_DEADLINE: CopyPair = (
    "二维码已隐藏：请等待本次结果，或取消后重试。",
    "The QR code is hidden. Wait for this attempt’s result or cancel and try again.",
);

fn localized(pair: CopyPair, english: bool) -> &'static str {
    if english { pair.1 } else { pair.0 }
}

struct PhaseText {
    heading: CopyPair,
    note: Option<CopyPair>,
    can_start: bool,
    cancel: Option<CopyPair>,
    uid: Option<u64>,
    room: Option<u64>,
}

impl PhaseText {
    fn new(heading: CopyPair) -> Self {
        Self {
            heading,
            note: None,
            can_start: false,
            cancel: None,
            uid: None,
            room: None,
        }
    }

    fn start(mut self) -> Self {
        self.can_start = true;
        self
    }

    fn cancel(mut self, label: CopyPair) -> Self {
        self.cancel = Some(label);
        self
    }

    fn uid(mut self, id: u64) -> Self {
        self.uid = Some(id);
        self
    }

    fn note(mut self, pair: CopyPair) -> Self {
        self.note = Some(pair);
        self
    }
}

fn phase_text(phase: &Phase) -> PhaseText {
    let plain = PhaseText::new;
    match phase {
        Phase::Idle => plain(("准备就绪，尚未开始。", "Ready. Sign-in has not started.")).start(),
        Phase::Opening => plain(("正在准备二维码。", "Preparing the QR code.")).cancel(CANCEL),
        Phase::Canceling => plain(CANCELING),
        Phase::Unavailable => plain((
            "无法开始本次登录。请重试。",
            "This sign-in attempt could not start. Try again.",
        ))
        .start(),
        Phase::Closed => plain(("登录试用已关闭。", "The sign-in trial is closed.")),
        Phase::Active(stage) => match stage {
            Stage::Preparing => {
                plain(("正在准备二维码。", "Preparing the QR code.")).cancel(CANCEL)
            }
            Stage::WaitingForScan { .. } => plain((
                "请使用哔哩哔哩手机应用扫描二维码。",
                "Scan this QR code with the Bilibili mobile app.",
            ))
            .cancel(CANCEL),
            Stage::WaitingForConfirmation { .. } => plain((
                "二维码已扫描。请在手机上确认登录。",
                "QR code scanned. Confirm sign-in on your phone.",
            ))
            .cancel(CANCEL),
            Stage::AwaitingConfirmationResult => plain((
                "二维码已隐藏，正在等待本次确认结果。",
                "The QR code is hidden. Waiting for this attempt’s confirmation result.",
            ))
            .cancel(CANCEL),
            Stage::AccountSavedResolvingRoom { uid } => plain((
                "账号已保存，正在核验本人房间。",
                "Account saved. Verifying its own room.",
            ))
            .uid(*uid)
            .cancel(("取消房间核验", "Cancel room verification")),
            Stage::OwnRoomReady { uid, room } => PhaseText {
                room: Some(*room),
                ..plain((
                    "已核验本人房间，尚未接入直播弹幕。",
                    "Own room verified. Live chat is not connected.",
                ))
                .uid(*uid)
                .start()
            },
            Stage::AccountSavedWithoutRoom { uid, reason } => plain((
                "账号已保存，房间未核验。",
                "Account saved. Its room was not verified.",
            ))
            .uid(*uid)
            .note(match reason {
                RoomFailure::Missing => ("未找到本人房间。", "No own room found."),
                RoomFailure::LookupFailed => ("房间查找失败。", "Room lookup failed."),
                RoomFailure::TimedOut => ("房间查找超时。", "Room lookup timed out."),
                RoomFailure::Cancelled => ("房间核验已取消。", "Room verification canceled."),
            })
            .start(),
            Stage::Expired => plain(("本次二维码已过期。", "This QR code expired.")).start(),
            Stage::Canceled => plain(("本次登录已取消。", "This sign-in was canceled.")).start(),
            Stage::Failed => plain((
                "本次登录未完成。请重试。",
                "This sign-in attempt did not finish. Try again.",
            ))
            .start(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const SIDE: usize = 29;

    struct Fixture {
        id: u64,
        gray: [u8; SIDE * SIDE],
        expires_at: Instant,
    }

    impl Fixture {
        fn new(id: u64, expires_at: Instant) -> Self {
            // A non-QR checkerboard with no scan symbol or payload.
            let gray = std::array::from_fn(|i| {
                if (i / SIDE + i % SIDE).is_multiple_of(2) {
                    0
                } else {
                    255
                }
            });
            Self {
                id,
                gray,
                expires_at,
            }
        }
        fn image(&self) -> ScanImage<'_> {
            ScanImage {
                source: RasterId::Fixture(self.id),
                side: SIDE,
                gray: &self.gray,
                expires_at: self.expires_at,
            }
        }
    }

    /// Emulates consuming the renderer delta without writing a real GPU image.
    struct HeadlessOutput(egui::FullOutput);

    impl std::ops::Deref for HeadlessOutput {
        type Target = egui::FullOutput;

        fn deref(&self) -> &Self::Target {
            &self.0
        }
    }

    impl Drop for HeadlessOutput {
        fn drop(&mut self) {
            self.0.textures_delta.clear();
        }
    }

    fn frame(
        ctx: &egui::Context,
        size: egui::Vec2,
        ppp: f32,
        events: Vec<egui::Event>,
        f: impl FnMut(&mut egui::Ui),
    ) -> HeadlessOutput {
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            events,
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .native_pixels_per_point = Some(ppp);
        let out = HeadlessOutput(ctx.run_ui(input, f));
        assert!(out.platform_output.commands.is_empty());
        out
    }

    fn normal_frame(ctx: &egui::Context, f: impl FnMut(&mut egui::Ui)) -> HeadlessOutput {
        frame(ctx, egui::vec2(470.0, 420.0), 1.0, Vec::new(), f)
    }

    fn scan_frame(
        view: &mut NativeLoginTrialView,
        ui: &mut egui::Ui,
        owner: &AttemptId,
        fixture: &Fixture,
        now: Instant,
    ) -> Option<LoginTrialAction> {
        view.show_frame(
            ui,
            Some(owner),
            PhaseText::new(("扫描", "Scan")).cancel(CANCEL),
            Some(fixture.image()),
            true,
            || now,
        )
    }

    fn locate(shape: &egui::Shape, label: &str) -> Option<egui::Pos2> {
        match shape {
            egui::Shape::Text(text) if text.galley.text() == label => {
                Some(text.pos + text.galley.size() * 0.5)
            }
            egui::Shape::Vec(children) => children.iter().find_map(|s| locate(s, label)),
            _ => None,
        }
    }

    fn label(out: &egui::FullOutput, title: &str) -> Option<egui::Pos2> {
        out.shapes.iter().find_map(|s| locate(&s.shape, title))
    }

    fn image_rect(out: &egui::FullOutput, id: egui::TextureId) -> Option<(egui::Rect, egui::Rect)> {
        out.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Mesh(mesh) if mesh.texture_id == id => {
                assert!(
                    mesh.vertices
                        .iter()
                        .all(|v| v.color == egui::Color32::WHITE)
                );
                Some((mesh.calc_bounds(), s.clip_rect))
            }
            _ => None,
        })
    }

    fn cached_id(view: &NativeLoginTrialView) -> egui::TextureId {
        view.texture
            .as_ref()
            .expect("expected QR texture")
            .handle
            .id()
    }

    #[test]
    fn qr_upload_is_opaque_nearest_unclipped_and_aligned_at_three_dpis() {
        let now = Instant::now();
        let fixture = Fixture::new(1, now + Duration::from_secs(3));
        for ppp in [1.0, 1.5, 2.0] {
            let ctx = egui::Context::default();
            let mut view = NativeLoginTrialView::default();
            let owner = AttemptId::new();
            let out = frame(&ctx, egui::vec2(470.0, 420.0), ppp, vec![], |ui| {
                assert!(scan_frame(&mut view, ui, &owner, &fixture, now).is_none());
            });
            let id = cached_id(&view);
            let upload = &out.textures_delta.set.get(&id).unwrap()[0];
            assert_eq!(upload.options, egui::TextureOptions::NEAREST);
            let egui::ImageData::Color(color) = &upload.image;
            assert_eq!(color.size, [SIDE, SIDE]);
            assert!(color.pixels.iter().zip(fixture.gray).all(|(color, gray)| {
                *color == egui::Color32::from_gray(gray) && color.a() == 255
            }));
            let (rect, clip) = image_rect(&out, id).expect("no QR mesh");
            assert!(clip.contains_rect(rect));
            let integer = |value: f32| (value.round() - value).abs() < 0.001;
            assert!(integer(rect.min.x * ppp) && integer(rect.min.y * ppp));
            let scale = rect.width() * ppp / SIDE as f32;
            assert!(integer(scale) && scale >= 1.0);
            assert!((rect.width() - rect.height()).abs() < 0.001);

            let same = normal_frame(&ctx, |ui| {
                assert!(scan_frame(&mut view, ui, &owner, &fixture, now).is_none());
            });
            assert_eq!(
                cached_id(&view),
                id,
                "DPI/layout change must not upload again"
            );
            assert!(!same.textures_delta.set.iter().any(|(key, _)| *key == id));
        }
    }

    #[test]
    fn owner_replacement_deadline_terminal_and_close_retire_old_textures() {
        let now = Instant::now();
        let deadline = now + Duration::from_secs(3);
        let fixture = Fixture::new(1, deadline);
        let mut view = NativeLoginTrialView::default();
        let ctx = egui::Context::default();
        let first = AttemptId::new();
        let second = AttemptId::new();
        normal_frame(&ctx, |ui| {
            scan_frame(&mut view, ui, &first, &fixture, now);
        });
        let old = cached_id(&view);
        let stale = normal_frame(&ctx, |ui| {
            scan_frame(&mut view, ui, &second, &fixture, now);
        });
        assert!(stale.textures_delta.free.contains(&old));
        assert!(image_rect(&stale, old).is_none());
        let fresh = cached_id(&view);
        assert_ne!(old, fresh);

        let expired = normal_frame(&ctx, |ui| {
            scan_frame(&mut view, ui, &second, &fixture, deadline);
        });
        assert!(expired.textures_delta.free.contains(&fresh));
        assert!(image_rect(&expired, fresh).is_none());
        assert!(label(&expired, QR_DEADLINE.1).is_some());

        let fixture = Fixture::new(3, deadline + Duration::from_secs(5));
        normal_frame(&ctx, |ui| {
            scan_frame(&mut view, ui, &second, &fixture, deadline);
        });
        let before_close = cached_id(&view);
        view.retire();
        let dismissed = normal_frame(&ctx, |ui| {
            scan_frame(&mut view, ui, &second, &fixture, deadline);
        });
        assert!(dismissed.textures_delta.free.contains(&before_close));
        assert!(image_rect(&dismissed, before_close).is_none());
        assert!(view.texture.is_none());

        let done = Snapshot {
            owner: Some(second.clone()),
            phase: Phase::Active(Stage::OwnRoomReady { uid: 10, room: 20 }),
        };
        let terminal = normal_frame(&ctx, |ui| {
            assert!(view.show(ui, &done, true).is_none());
        });
        assert!(label(&terminal, "Own room: 20").is_some());
        assert!(view.texture.is_none());

        let third = AttemptId::new();
        normal_frame(&ctx, |ui| {
            scan_frame(&mut view, ui, &third, &fixture, deadline);
        });
        let third_texture = cached_id(&view);
        let no_room = Snapshot {
            owner: Some(third),
            phase: Phase::Active(Stage::AccountSavedWithoutRoom {
                uid: 30,
                reason: RoomFailure::Cancelled,
            }),
        };
        let no_room = normal_frame(&ctx, |ui| {
            assert!(view.show(ui, &no_room, true).is_none());
        });
        assert!(no_room.textures_delta.free.contains(&third_texture));
        assert!(image_rect(&no_room, third_texture).is_none());
        assert!(label(&no_room, "Account UID: 30").is_some());
        assert!(label(&no_room, "Own room: 20").is_none());
        assert!(label(&no_room, "Room verification canceled.").is_some());
    }

    #[test]
    fn mock_clicks_require_explicit_start_and_cancel_hides_same_frame() {
        let ctx = egui::Context::default();
        let mut view = NativeLoginTrialView::default();
        let mut action = None;
        let idle = Snapshot {
            owner: None,
            phase: Phase::Idle,
        };
        let out = normal_frame(&ctx, |ui| action = view.show(ui, &idle, true));
        assert!(action.is_none());
        let start = label(&out, "Start Bilibili sign-in").expect("no explicit Start");
        let click_at = |pos, pressed| {
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]
        };
        for pressed in [true, false] {
            frame(
                &ctx,
                egui::vec2(470.0, 420.0),
                1.0,
                click_at(start, pressed),
                |ui| action = view.show(ui, &idle, true),
            );
        }
        assert!(matches!(action, Some(LoginTrialAction::Begin)));

        let now = Instant::now();
        let fixture = Fixture::new(1, now + Duration::from_secs(3));
        let owner = AttemptId::new();
        let out = normal_frame(&ctx, |ui| {
            action = scan_frame(&mut view, ui, &owner, &fixture, now)
        });
        assert!(action.is_none());
        let id = cached_id(&view);
        let cancel = label(&out, "Cancel sign-in").expect("no exact-owner Cancel");
        for pressed in [true, false] {
            let out = frame(
                &ctx,
                egui::vec2(470.0, 420.0),
                1.0,
                click_at(cancel, pressed),
                |ui| action = scan_frame(&mut view, ui, &owner, &fixture, now),
            );
            if !pressed {
                assert!(out.textures_delta.free.contains(&id));
                assert!(
                    image_rect(&out, id).is_none(),
                    "cancel release frame exposed QR"
                );
            }
        }
        assert!(matches!(action, Some(LoginTrialAction::Cancel(id)) if id == owner));
        normal_frame(&ctx, |ui| {
            scan_frame(&mut view, ui, &owner, &fixture, now);
        });
        assert!(
            view.texture.is_none(),
            "same-owner late snapshot restored canceled QR"
        );
    }

    #[test]
    fn keyboard_activation_is_explicit_and_does_not_follow_replaced_actions() {
        fn key(key: egui::Key, pressed: bool, repeat: bool) -> egui::Event {
            egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat,
                modifiers: egui::Modifiers::NONE,
            }
        }

        fn with_key(
            ctx: &egui::Context,
            event: egui::Event,
            mut draw: impl FnMut(&mut egui::Ui) -> Option<LoginTrialAction>,
        ) -> (HeadlessOutput, Option<LoginTrialAction>) {
            let mut action = None;
            let out = frame(ctx, egui::vec2(470.0, 420.0), 1.0, vec![event], |ui| {
                action = draw(ui);
            });
            (out, action)
        }

        let ctx = egui::Context::default();
        let mut view = NativeLoginTrialView::default();
        let idle = Snapshot {
            owner: None,
            phase: Phase::Idle,
        };
        let out = normal_frame(&ctx, |ui| assert!(view.show(ui, &idle, true).is_none()));
        assert!(label(&out, "Start Bilibili sign-in").is_some());
        assert!(ctx.memory(|m| m.focused()).is_none());
        let mut idle_frame = |event| with_key(&ctx, event, |ui| view.show(ui, &idle, true));

        for activation in [egui::Key::Enter, egui::Key::Space] {
            for pressed in [true, false] {
                assert!(idle_frame(key(activation, pressed, false)).1.is_none());
            }
        }
        assert!(idle_frame(key(egui::Key::Tab, true, false)).1.is_none());
        assert!(idle_frame(key(egui::Key::Tab, false, false)).1.is_none());
        let start_focus = ctx.memory(|m| m.focused()).expect("Tab can reach Start");
        assert!(matches!(
            idle_frame(key(egui::Key::Enter, true, false)).1,
            Some(LoginTrialAction::Begin)
        ));

        let owner = AttemptId::new();
        let now = Instant::now();
        let fixture = Fixture::new(1, now + Duration::from_secs(3));
        let mut scanning_frame = |event| {
            with_key(&ctx, event, |ui| {
                scan_frame(&mut view, ui, &owner, &fixture, now)
            })
        };
        let (first_scan, action) = scanning_frame(key(egui::Key::Enter, true, true));
        assert!(action.is_none(), "a Start key repeat reached Cancel");
        assert!(label(&first_scan, "Cancel sign-in").is_some());
        assert!(
            scanning_frame(key(egui::Key::Enter, false, false))
                .1
                .is_none()
        );
        assert!(scanning_frame(key(egui::Key::Tab, true, false)).1.is_none());
        assert!(
            scanning_frame(key(egui::Key::Tab, false, false))
                .1
                .is_none()
        );
        let cancel_focus = ctx.memory(|m| m.focused()).expect("Tab can reach Cancel");
        assert_ne!(start_focus, cancel_focus);
        let (canceled, action) = scanning_frame(key(egui::Key::Enter, true, false));
        assert!(matches!(action, Some(LoginTrialAction::Cancel(id)) if id == owner));
        let (late, action) = scanning_frame(key(egui::Key::Enter, true, true));
        assert!(
            action.is_none(),
            "a Cancel repeat escaped the retired attempt"
        );

        let id = first_scan
            .textures_delta
            .set
            .keys()
            .copied()
            .find(|id| image_rect(&first_scan, *id).is_some())
            .expect("mock QR mesh was never visible");
        assert!(canceled.textures_delta.free.contains(&id));
        assert!(image_rect(&canceled, id).is_none());
        assert!(image_rect(&late, id).is_none());
        assert!(view.texture.is_none());

        let terminal = Snapshot {
            owner: Some(owner),
            phase: Phase::Active(Stage::Canceled),
        };
        let (out, action) = with_key(&ctx, key(egui::Key::Enter, true, true), |ui| {
            view.show(ui, &terminal, true)
        });
        assert!(label(&out, "Start Bilibili sign-in").is_some());
        assert!(action.is_none(), "a Cancel key repeat restarted the trial");
        assert!(image_rect(&out, id).is_none());
        let (_, action) = with_key(&ctx, key(egui::Key::Enter, false, false), |ui| {
            view.show(ui, &terminal, true)
        });
        assert!(action.is_none());
    }

    #[test]
    fn suspend_discards_pixels_but_does_not_cancel_the_current_attempt() {
        let now = Instant::now();
        let deadline = now + Duration::from_secs(3);
        let fixture = Fixture::new(1, deadline);
        let mut view = NativeLoginTrialView::default();
        let ctx = egui::Context::default();
        let owner = AttemptId::new();
        normal_frame(&ctx, |ui| {
            scan_frame(&mut view, ui, &owner, &fixture, now);
        });
        let previous = cached_id(&view);
        view.suspend_texture();
        assert!(view.texture.is_none());
        let restored = normal_frame(&ctx, |ui| {
            scan_frame(&mut view, ui, &owner, &fixture, now);
        });
        assert!(restored.textures_delta.free.contains(&previous));
        let restored_id = cached_id(&view);
        assert!(image_rect(&restored, restored_id).is_some());
        view.suspend_texture();
        let expired = normal_frame(&ctx, |ui| {
            scan_frame(&mut view, ui, &owner, &fixture, deadline);
        });
        assert!(expired.textures_delta.free.contains(&restored_id));
        assert!(view.texture.is_none());
    }

    #[test]
    fn small_or_missing_exact_owner_never_uploads_raster() {
        let now = Instant::now();
        let fixture = Fixture::new(1, now + Duration::from_secs(3));
        let ctx = egui::Context::default();
        let mut view = NativeLoginTrialView::default();
        let owner = AttemptId::new();
        frame(&ctx, egui::vec2(24.0, 420.0), 1.0, vec![], |ui| {
            scan_frame(&mut view, ui, &owner, &fixture, now);
        });
        assert!(view.texture.is_none());

        normal_frame(&ctx, |ui| {
            view.show_frame(
                ui,
                None,
                PhaseText::new(("扫描", "Scan")).cancel(CANCEL),
                Some(fixture.image()),
                true,
                || now,
            );
        });
        assert!(view.texture.is_none());
    }
}
