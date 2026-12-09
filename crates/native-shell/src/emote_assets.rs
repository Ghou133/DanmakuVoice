use danmakuvoice::{LiveEvent, NativeRoomSession};
use eframe::egui::{ColorImage, Context, TextureHandle, TextureId};
use std::{collections::VecDeque, sync::mpsc, time::Duration};

fn allowed(raw: &str) -> Option<reqwest::Url> {
    if raw.len() > 2048 {
        return None;
    }
    let normalized = raw.strip_prefix("//").map(|s| format!("https://{s}"));
    let url = reqwest::Url::parse(normalized.as_deref().unwrap_or(raw)).ok()?;
    let digits = url
        .host_str()?
        .strip_prefix('i')?
        .strip_suffix(".hdslb.com")?;
    let path = url.path().to_ascii_lowercase();
    (url.scheme() == "https"
        && !digits.is_empty()
        && digits.bytes().all(|b| b.is_ascii_digit())
        && url.username().is_empty()
        && url.password().is_none()
        && url.port().is_none()
        && url.path().starts_with("/bfs/")
        && !path.contains(".svg")
        && [".png", ".gif", ".webp", ".jpg", ".jpeg", ".avif"]
            .iter()
            .any(|ext| path.ends_with(ext) || path.contains(&format!("{ext}@"))))
    .then_some(url)
}

async fn download(url: reqwest::Url) -> Option<ColorImage> {
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(4))
        .build()
        .ok()?;
    let mut response = client.get(url).send().await.ok()?;
    if !response.status().is_success() {
        return None;
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if bytes.len() + chunk.len() > 512 * 1024 {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    decode(&bytes)
}

#[cfg(windows)]
fn decode(bytes: &[u8]) -> Option<ColorImage> {
    use windows::Win32::{Graphics::Imaging::*, System::Com::*, UI::Shell::SHCreateMemStream};
    if !matches!(
        image::guess_format(bytes).ok()?,
        image::ImageFormat::Png
            | image::ImageFormat::Jpeg
            | image::ImageFormat::Gif
            | image::ImageFormat::WebP
            | image::ImageFormat::Avif
    ) {
        return None;
    }
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { CoUninitialize() }
        }
    }
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok().ok()?;
        let _apartment = Apartment;
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let stream = SHCreateMemStream(Some(bytes))?;
        let decoder = factory
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let (mut width, mut height) = (0, 0);
        frame.GetSize(&mut width, &mut height).ok()?;
        if width.min(height) == 0 || width.max(height) > 512 {
            return None;
        }
        let source = WICConvertBitmapSource(&GUID_WICPixelFormat32bppRGBA, &frame).ok()?;
        let mut pixels = vec![0; (width * height * 4) as usize];
        source
            .CopyPixels(std::ptr::null(), width * 4, &mut pixels)
            .ok()?;
        Some(ColorImage::from_rgba_unmultiplied(
            [width as usize, height as usize],
            &pixels,
        ))
    }
}

#[cfg(not(windows))]
fn decode(bytes: &[u8]) -> Option<ColorImage> {
    let reader = || {
        image::ImageReader::new(std::io::Cursor::new(bytes))
            .with_guessed_format()
            .ok()
    };
    let (width, height) = reader()?.into_dimensions().ok()?;
    if width.max(height) > 512 {
        return None;
    }
    let pixels = reader()?.decode().ok()?.into_rgba8();
    Some(ColorImage::from_rgba_unmultiplied(
        [width as usize, height as usize],
        &pixels,
    ))
}

enum Slot {
    Pending(
        tokio::task::JoinHandle<()>,
        mpsc::Receiver<Option<ColorImage>>,
    ),
    Ready(TextureHandle),
    Failed,
}
impl Drop for Slot {
    fn drop(&mut self) {
        if let Self::Pending(task, _) = self {
            task.abort();
        }
    }
}
#[derive(Default)]
pub(crate) struct Assets {
    pub(crate) archive: String,
    session: Option<NativeRoomSession>,
    entries: VecDeque<(String, Slot, u64)>,
    runtime: Option<tokio::runtime::Runtime>,
}
impl Assets {
    #[cfg(test)]
    pub(crate) fn inject(&mut self, url: &str, texture: TextureHandle) {
        self.entries
            .push_back((url.into(), Slot::Ready(texture), 0));
    }
    pub fn scope(&mut self, session: Option<NativeRoomSession>, archive: &str) {
        if self.session != session || self.archive != archive {
            self.entries.clear();
            self.session = session;
            self.archive = archive.to_owned();
        }
    }
    pub fn runs<'a>(
        &mut self,
        ctx: &Context,
        event: &'a LiveEvent,
    ) -> Vec<(&'a str, Option<TextureId>)> {
        event
            .emotes
            .iter()
            .take(32)
            .filter(|em| !em.text.is_empty() && event.message.contains(&em.text))
            .map(|em| (em.text.as_str(), self.texture(ctx, &em.url)))
            .collect()
    }
    fn texture(&mut self, ctx: &Context, raw: &str) -> Option<TextureId> {
        // Synthetic account sessions exercise the same painter with injected images.
        let allow_download = self.session.is_some() && !cfg!(any(test, feature = "qa-fixtures"));
        self.texture_with(ctx, raw, allow_download, download)
    }
    fn texture_with<F: std::future::Future<Output = Option<ColorImage>> + Send + 'static>(
        &mut self,
        ctx: &Context,
        raw: &str,
        enabled: bool,
        fetch: impl FnOnce(reqwest::Url) -> F + Send + 'static,
    ) -> Option<TextureId> {
        let url = allowed(raw)?;
        let pass = ctx.cumulative_pass_nr();
        for (_, slot, _) in &mut self.entries {
            if let Slot::Pending(_, rx) = slot {
                *slot = match rx.try_recv() {
                    Ok(Some(image)) => {
                        Slot::Ready(ctx.load_texture("received emote", image, Default::default()))
                    }
                    Err(mpsc::TryRecvError::Empty) => continue,
                    _ => Slot::Failed,
                };
            }
        }
        let index = if let Some(i) = self
            .entries
            .iter()
            .position(|(key, _, _)| key == url.as_str())
        {
            i
        } else {
            if !enabled {
                return None;
            }
            if self
                .entries
                .iter()
                .filter(|(_, s, _)| matches!(s, Slot::Pending(..)))
                .count()
                >= 4
            {
                return None;
            }
            if self.entries.len() == 32 {
                let i = self.entries.iter().position(|(_, s, seen)| {
                    !matches!(s, Slot::Pending(..)) && pass.saturating_sub(*seen) > 1
                })?;
                self.entries.remove(i);
            }
            if self.runtime.is_none() {
                self.runtime = tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(1)
                    .enable_all()
                    .build()
                    .ok();
            }
            let (tx, rx) = mpsc::sync_channel(1);
            let key = url.to_string();
            let ctx = ctx.clone();
            let task = self.runtime.as_ref()?.spawn(async move {
                let _ = tx.send(fetch(url).await);
                ctx.request_repaint();
            });
            self.entries.push_back((key, Slot::Pending(task, rx), pass));
            self.entries.len() - 1
        };
        self.entries[index].2 = pass;
        let slot = &mut self.entries[index].1;
        if let Slot::Ready(tex) = slot {
            Some(tex.id())
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Color32, FontFamily, Shape};
    #[test]
    fn received_emote_history_paints_memory_texture_between_fallback_runs() {
        let ctx = Context::default();
        let mut assets = Assets::default();
        let raw = "https://i0.hdslb.com/bfs/emote/a.png";
        let mut event = LiveEvent::danmaku(1, None, "viewer", "A[x][missing][x]B");
        event.emotes =
            serde_json::from_value(serde_json::json!([{"text":"[x]","url":raw}])).unwrap();
        assert!(
            assets
                .texture_with(&ctx, raw, false, |_| async { panic!("offline fetch") })
                .is_none()
        );
        for bad in [
            "http://i0.hdslb.com/bfs/a.png",
            "https://i0.hdslb.com.evil/bfs/a.png",
            "https://i0.hdslb.com/not/a.png",
            "https://i0.hdslb.com/bfs/a.svg@x.png",
            "https://u@i0.hdslb.com/bfs/a.png",
        ] {
            assert!(allowed(bad).is_none());
        }
        let render = |assets: &mut Assets| {
            let mut out = ctx.run_ui(Default::default(), |ui| {
                danmaku_native_scene::compact_history_entry(
                    ui,
                    &danmaku_native_scene::HistoryEntry {
                        viewer: &event.user_name,
                        body: &event.message,
                        timestamp: "",
                        avatar: None,
                        fallback_color: Color32::WHITE,
                        gold: false,
                    },
                    0,
                    false,
                    FontFamily::Proportional,
                    None,
                    &assets.runs(ui.ctx(), &event),
                );
            });
            out.textures_delta.clear();
            out
        };
        assert!(
            render(&mut assets)
                .shapes
                .iter()
                .any(|s| matches!(&s.shape,Shape::Text(t) if t.galley.job.text==event.message))
        );
        let end = std::time::Instant::now() + Duration::from_secs(3);
        let id = loop {
            if let Some(id) = assets.texture_with(&ctx, raw, true, |_| async {
                let mut bytes = Vec::new();
                {
                    let mut encoder = png::Encoder::new(&mut bytes, 4, 4);
                    encoder.set_color(png::ColorType::Rgba);
                    encoder
                        .write_header()
                        .unwrap()
                        .write_image_data(&[255; 64])
                        .unwrap();
                }
                decode(&bytes)
            }) {
                break id;
            }
            assert!(std::time::Instant::now() < end);
            std::thread::yield_now();
        };
        let frame = render(&mut assets);
        let text = frame
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Text(t) if t.galley.job.text == "A　[missing]　B" => Some(t),
                _ => None,
            })
            .unwrap();
        let expected = text.galley.rows[0]
            .glyphs
            .iter()
            .filter(|g| g.chr == '　')
            .map(|g| text.pos.x + g.pos.x)
            .collect::<Vec<_>>();
        let actual = frame
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Mesh(m) if m.texture_id == id => Some(m.calc_bounds().left()),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(actual, expected);
        assert!(actual[0] < actual[1]);
        assets.scope(None, "next archive");
        assert!(
            render(&mut assets)
                .shapes
                .iter()
                .any(|s| matches!(&s.shape,Shape::Text(t) if t.galley.job.text==event.message))
        );
    }

    #[test]
    fn received_emote_pending_is_bounded_and_cancelled_on_archive_change() {
        let mut assets = Assets::default();
        let ctx = Context::default();
        let mut senders = Vec::new();
        for index in 0..8 {
            let (tx, rx) = tokio::sync::oneshot::channel::<ColorImage>();
            assets.texture_with(
                &ctx,
                &format!("https://i0.hdslb.com/bfs/{index}.png"),
                true,
                move |_| async move { rx.await.ok() },
            );
            senders.push(tx);
        }
        assert_eq!(assets.entries.len(), 4);
        assets.scope(None, "replacement");
        let end = std::time::Instant::now() + Duration::from_secs(2);
        while senders.iter().any(|tx| !tx.is_closed()) {
            assert!(std::time::Instant::now() < end);
            std::thread::yield_now();
        }
        assert!(assets.entries.is_empty());
    }
}
