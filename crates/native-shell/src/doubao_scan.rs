//! The native window renders only a current challenge returned by its worker.
use danmakuvoice::{
    OfflinePreview, app::native_doubao::ScanUpdate, preview_sounds::CancellationToken,
};
use eframe::egui;
use std::{io::Cursor, sync::mpsc, time::Instant};

pub(crate) type WebHost = fn(&danmakuvoice::app::native_doubao::WebLogin) -> Result<bool, String>;

enum Reply {
    Progress(ScanUpdate),
    Finished(Result<(), String>),
}

pub(crate) struct Request {
    #[cfg(all(test, feature = "qa-fixtures"))]
    fixture_port: Option<u16>,
    host: WebHost,
    web: bool,
    revision: u64,
    connection: Option<String>,
    cancel: CancellationToken,
    reply: mpsc::Sender<Reply>,
}

impl Request {
    pub(crate) async fn run(self, profile: std::sync::Arc<OfflinePreview>, ctx: &egui::Context) {
        if self.web {
            let cancel = self.cancel;
            let result = tokio::task::spawn_blocking(move || {
                let login = profile.doubao_web_login_for(
                    self.revision,
                    self.connection.as_deref(),
                    &cancel,
                )?;
                match (self.host)(&login) {
                    Ok(true) => Ok(()),
                    Ok(false) => Err("官方授权已取消 / Official sign-in cancelled".into()),
                    Err(error) => {
                        if !login.cancelled() {
                            login.fail(error.clone());
                        }
                        Err(error)
                    }
                }
            })
            .await
            .unwrap_or_else(|_| Err("官方授权窗口异常 / Official sign-in interrupted".into()));
            let _ = self.reply.send(Reply::Finished(result));
            ctx.request_repaint();
            return;
        }
        let update = |progress| {
            self.reply
                .send(Reply::Progress(progress))
                .map_err(|_| "扫码窗口已关闭".to_owned())?;
            ctx.request_repaint();
            Ok(())
        };
        #[cfg(not(all(test, feature = "qa-fixtures")))]
        let result = profile
            .scan_doubao_for(
                self.revision,
                self.connection.as_deref(),
                self.cancel,
                update,
            )
            .await;
        #[cfg(all(test, feature = "qa-fixtures"))]
        let result = match self.fixture_port {
            Some(port) => {
                let auth =
                    danmakuvoice_engine::tts::dobao_auth::DoubaoQrAuth::loopback_fixture(port)
                        .unwrap();
                profile
                    .scan_doubao_fixture_for(
                        &auth,
                        self.revision,
                        self.connection.as_deref(),
                        self.cancel,
                        update,
                    )
                    .await
            }
            None => Err("No synthetic QR transport".into()),
        };
        let _ = self.reply.send(Reply::Finished(result));
        ctx.request_repaint();
    }
}

#[derive(Default)]
pub(crate) struct Scan {
    #[cfg(test)]
    pub(crate) fixture_host: Option<WebHost>,
    #[cfg(all(test, feature = "qa-fixtures"))]
    pub(crate) fixture_port: Option<u16>,
    receiver: Option<mpsc::Receiver<Reply>>,
    cancel: Option<CancellationToken>,
    image: Option<(egui::TextureHandle, Instant)>,
    scanned: bool,
    web: bool,
    result: Option<Result<(), String>>,
}

impl Scan {
    pub(crate) fn start(&mut self, revision: u64, web: bool) -> Request {
        self.start_for(revision, web, None)
    }

    pub(crate) fn start_for(
        &mut self,
        revision: u64,
        web: bool,
        connection: Option<String>,
    ) -> Request {
        self.retire();
        self.web = web;
        let (reply, receiver) = mpsc::channel();
        let cancel = CancellationToken::new();
        self.cancel = Some(cancel.clone());
        self.receiver = Some(receiver);
        let host: WebHost = crate::doubao_web::run;
        #[cfg(test)]
        let host = self.fixture_host.unwrap_or(host);
        Request {
            host,
            web,
            #[cfg(all(test, feature = "qa-fixtures"))]
            fixture_port: self.fixture_port,
            revision,
            connection,
            cancel,
            reply,
        }
    }

    pub(crate) fn retire(&mut self) {
        if let Some(cancel) = self.cancel.take() {
            cancel.cancel();
        }
        self.receiver = None;
        self.image = None;
        self.scanned = false;
        self.result = None;
    }

    pub(crate) fn active(&self) -> bool {
        self.receiver.is_some()
    }

    fn finish(&mut self, result: Result<(), String>) {
        self.retire();
        self.result = Some(result);
    }

    pub(crate) fn poll(&mut self, ctx: &egui::Context) -> bool {
        while let Some(rx) = &self.receiver {
            match rx.try_recv() {
                Ok(Reply::Progress(ScanUpdate::Issued { png, expires_at })) => match decode(&png) {
                    Ok(image) => {
                        self.image = Some((
                            ctx.load_texture("doubao-qr", image, egui::TextureOptions::NEAREST),
                            expires_at,
                        ))
                    }
                    Err(error) => self.finish(Err(error)),
                },
                Ok(Reply::Progress(ScanUpdate::Scanned)) => self.scanned = true,
                Ok(Reply::Finished(result)) => {
                    let success = result.is_ok();
                    self.finish(result);
                    return success;
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.finish(Err("扫码请求已中断 / Sign-in interrupted".into()))
                }
            }
        }
        false
    }

    pub(crate) fn show(&mut self, ui: &mut egui::Ui, english: bool) {
        let tr = |zh, en| if english { en } else { zh };
        if let Some((texture, deadline)) = &self.image {
            if let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
                let size = texture.size_vec2();
                let side = ui.available_width().min(150.);
                ui.image((texture.id(), size * (side / size.max_elem())));
                ui.ctx().request_repaint_after(remaining);
            } else {
                self.finish(Err(tr("二维码已过期", "QR code expired").into()));
            }
        }
        if self.active() {
            ui.label(if self.web {
                tr(
                    "请在独立官方窗口中完成授权",
                    "Complete sign-in in the official window",
                )
            } else if self.scanned {
                tr("请在手机上确认登录", "Confirm sign-in on your phone")
            } else if self.image.is_some() {
                tr("使用豆包扫码", "Scan with Doubao")
            } else {
                tr("正在准备二维码", "Preparing QR code")
            });
            if ui
                .button(if self.web {
                    tr("取消授权", "Cancel sign-in")
                } else {
                    tr("取消扫码", "Cancel scan")
                })
                .clicked()
            {
                self.finish(Err(if self.web {
                    tr("官方授权已取消", "Official sign-in cancelled")
                } else {
                    tr("扫码已取消", "Sign-in cancelled")
                }
                .into()));
            }
        } else if let Some(result) = &self.result {
            ui.label(match result {
                Ok(()) => tr("豆包已连接", "Doubao connected"),
                Err(error) => error.as_str(),
            });
        }
    }
}

impl Drop for Scan {
    fn drop(&mut self) {
        self.retire();
    }
}

#[test]
fn starting_a_targeted_request_retires_only_the_previous_attempt() {
    let mut scan = Scan::default();
    let ordinary = scan.start(5, false);
    assert!(ordinary.connection.is_none());
    let qr = scan.start_for(5, false, Some("a".into()));
    assert!(ordinary.cancel.is_cancelled());
    assert_eq!(qr.connection.as_deref(), Some("a"));
    let web = scan.start_for(6, true, Some("b".into()));
    assert!(qr.cancel.is_cancelled());
    assert_eq!(web.connection.as_deref(), Some("b"));
    assert!(web.web && web.revision == 6 && !web.cancel.is_cancelled());
    assert!(qr.reply.send(Reply::Finished(Ok(()))).is_err());
    assert!(scan.active());
    scan.retire();
    assert!(web.cancel.is_cancelled());
}

fn decode(bytes: &[u8]) -> Result<egui::ColorImage, String> {
    let invalid = "二维码图像无效 / Invalid QR image";
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(|_| invalid)?;
    let size = [reader.info().width as usize, reader.info().height as usize];
    if !size.iter().all(|d| (1..=1024).contains(d)) {
        return Err(invalid.into());
    }
    let mut pixels = vec![
        0;
        reader
            .output_buffer_size()
            .filter(|n| *n <= 4 * 1024 * 1024)
            .ok_or(invalid)?
    ];
    let frame = reader.next_frame(&mut pixels).map_err(|_| invalid)?;
    if [frame.width as usize, frame.height as usize] != size {
        return Err(invalid.into());
    }
    let pixels = &pixels[..frame.buffer_size()];
    Ok(match frame.color_type {
        png::ColorType::Grayscale => egui::ColorImage::from_gray(size, pixels),
        png::ColorType::Rgb => egui::ColorImage::from_rgb(size, pixels),
        png::ColorType::Rgba => egui::ColorImage::from_rgba_unmultiplied(size, pixels),
        png::ColorType::GrayscaleAlpha => {
            let rgba = pixels
                .as_chunks::<2>()
                .0
                .iter()
                .flat_map(|&[gray, alpha]| [gray, gray, gray, alpha])
                .collect::<Vec<_>>();
            egui::ColorImage::from_rgba_unmultiplied(size, &rgba)
        }
        _ => return Err(invalid.into()),
    })
}
