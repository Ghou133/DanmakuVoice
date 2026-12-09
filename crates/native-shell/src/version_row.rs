//! Shared ordinary Home/General release row. The request belongs to the window,
//! so leaving the drawer during a check does not cancel it or block saves.
use crate::about::AboutInfo;
use danmakuvoice::updates::{UpdateAction, UpdateInfo};
use eframe::egui::{self, Color32, FontId, Rect, Sense, Ui, pos2, vec2};
use tokio::sync::{mpsc, oneshot};

type ResultInfo = Result<UpdateInfo, String>;
type Request = (UpdateAction, oneshot::Sender<ResultInfo>);

pub struct VersionRow {
    requests: mpsc::Sender<Request>,
    pending: Option<oneshot::Receiver<ResultInfo>>,
    result: Option<ResultInfo>,
}

impl VersionRow {
    pub(super) fn new() -> (Self, mpsc::Receiver<Request>) {
        let (requests, worker) = mpsc::channel(1);
        (
            Self {
                requests,
                pending: None,
                result: None,
            },
            worker,
        )
    }

    fn receive(&mut self) {
        if let Some(rx) = &mut self.pending {
            self.result = Some(match rx.try_recv() {
                Ok(result) => result,
                Err(oneshot::error::TryRecvError::Empty) => return,
                Err(oneshot::error::TryRecvError::Closed) => Err("DV-U01".into()),
            });
            self.pending = None;
        }
    }

    pub fn show(&mut self, ui: &mut Ui, info: &AboutInfo, english: bool, logo: bool) {
        self.receive();
        let tr = |zh, en| if english { en } else { zh };
        let name = tr("超绝可爱弹幕姬", "DanmakuVoice");
        let checked = self.result.as_ref().and_then(|r| r.as_ref().ok());
        let status = checked.map_or("", |r| r.status);
        let available = checked.filter(|r| r.status == "available" && r.download_url.is_some());
        let error = self.result.as_ref().and_then(|r| r.as_ref().err());
        let store = info.store || status == "store_managed";
        let checking = self.pending.is_some();
        let mut idle = false;
        let hint = if store {
            tr(
                "由 Microsoft Store 自动更新",
                "Updated automatically by Microsoft Store",
            )
            .into()
        } else if checking {
            tr("正在检查…", "Checking…").into()
        } else if let Some(release) = available {
            format!(
                "{} {} · {}",
                tr("发现新版本", "New version available:"),
                release.latest_version.as_deref().unwrap_or("—"),
                tr("下载新版", "Download update")
            )
        } else if error.is_some() {
            tr("没查到，再试一次", "Couldn't check — try again").into()
        } else if status == "up_to_date" {
            tr("已是最新版本", "You're up to date").into()
        } else if status == "no_release" {
            tr("暂无正式发布版本", "No stable release available").into()
        } else {
            idle = true;
            tr("检查更新", "Check for updates").into()
        };

        let enabled = info.checks && !checking && !store;
        let label = if idle && !enabled {
            format!("{name} {}", info.version)
        } else {
            format!("{name} {} {hint}", info.version)
        };
        // Store has a static status, while offline and checking retain the
        // disabled button role exposed by the original settings dialog.
        let (rect, response) = ui
            .add_enabled_ui(store || enabled, |ui| {
                let (rect, response) = ui.allocate_exact_size(
                    vec2(ui.available_width(), 40.),
                    if store {
                        Sense::hover()
                    } else {
                        Sense::click()
                    },
                );
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        if store {
                            egui::WidgetType::Label
                        } else {
                            egui::WidgetType::Button
                        },
                        ui.is_enabled(),
                        &label,
                    )
                });
                (rect, response)
            })
            .inner;
        let active = response.hovered() || response.has_focus();
        let ink = ui.visuals().text_color();
        let muted = ink.gamma_multiply(0.62);
        let dim = ink.gamma_multiply(if !enabled && !store { 0.22 } else { 0.40 });
        let center = rect.center().y + 4.;
        let mut x = rect.left();
        if logo {
            let id = egui::Id::new("version-row-logo");
            let cached = ui.data(|d| d.get_temp::<egui::TextureHandle>(id));
            let texture = cached.unwrap_or_else(|| {
                let logo = image::load_from_memory(include_bytes!("../../desktop/ui/logo.png"))
                    .expect("bundled logo");
                let image = logo.thumbnail(112, 112).into_rgba8();
                let size = [image.width() as usize, image.height() as usize];
                let texture = ui.ctx().load_texture(
                    "version-logo",
                    egui::ColorImage::from_rgba_unmultiplied(size, &image),
                    Default::default(),
                );
                ui.data_mut(|d| d.insert_temp(id, texture.clone()));
                texture
            });
            let size = vec2(28., 28.);
            egui::Image::new((texture.id(), size))
                .corner_radius(7.)
                .tint(Color32::from_white_alpha(if enabled || store {
                    191
                } else {
                    105
                }))
                .paint_at(ui, Rect::from_center_size(pos2(x + 14., center), size));
            x += 40.;
        }
        let p = ui.painter_at(rect);
        let name = p.layout_no_wrap(
            name.into(),
            FontId::proportional(if logo { 12. } else { 11. }),
            dim,
        );
        let number = p.layout_no_wrap(
            info.version.clone(),
            FontId::new(
                if logo { 16. } else { 15. },
                egui::FontFamily::Name(crate::fonts::ITALIC.into()),
            ),
            if active && enabled { ink } else { dim },
        );
        let y = center - number.size().y * 0.5;
        let baseline = |g: &egui::Galley| g.rows[0].glyphs.first().map_or(0., |glyph| glyph.pos.y);
        let name_y = y + baseline(&number) - baseline(&name);
        let number_x = x + name.size().x + 10.;
        let hint_left = number_x + number.size().x + 12.;
        p.galley(pos2(x, name_y), name, dim);
        p.galley(pos2(number_x, y), number, dim);
        let visible = (!idle && !store) || (active && (enabled || store));
        let alpha = ui
            .ctx()
            .animate_bool_with_time(response.id.with("hint"), visible, 0.30);
        if alpha > 0. {
            let accent = if ui.visuals().dark_mode {
                Color32::from_rgb(200, 182, 240)
            } else {
                Color32::from_rgb(106, 88, 176)
            };
            let color = if error.is_some() {
                if ui.visuals().dark_mode {
                    Color32::from_rgb(221, 188, 141)
                } else {
                    Color32::from_rgb(130, 85, 37)
                }
            } else if available.is_some() {
                accent
            } else {
                muted
            };
            let marker = checking || available.is_some();
            let width = (rect.right() - hint_left - if marker { 14. } else { 0. }).max(1.);
            let text = p.layout(
                hint,
                FontId::proportional(11.5),
                color.gamma_multiply(alpha),
                width,
            );
            let left = rect.right() - text.size().x + 6. * (1. - alpha);
            if marker {
                let point = pos2(left - 9., center);
                if checking {
                    p.circle_stroke(point, 3.5, egui::Stroke::new(1., accent));
                } else {
                    p.circle_filled(point, 3., accent);
                }
            }
            p.galley(pos2(left, center - text.size().y * 0.5), text, muted);
        }
        if enabled {
            let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
            let response = if let Some(message) = error {
                response.on_hover_text(message)
            } else if available.is_some() {
                response.on_hover_text(tr("下载后解压 ZIP，退出程序，再用新版 EXE 替换原文件，设置会保留。", "Extract the downloaded ZIP, close the app, and replace the old EXE. Your settings will be kept."))
            } else {
                response
            };
            if response.clicked() {
                let action = if available.is_some() {
                    UpdateAction::Download
                } else {
                    UpdateAction::Check
                };
                let (tx, rx) = oneshot::channel();
                self.result = None;
                let _ = self.requests.try_send((action, tx));
                self.pending = Some(rx);
                ui.ctx().request_repaint();
            }
        }
    }
}
