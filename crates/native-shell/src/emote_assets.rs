use danmakuvoice::{LiveEvent, NativeRoomSession};
use eframe::egui::{ColorImage, Context, TextureHandle, TextureId};
use std::{collections::VecDeque, io::Cursor, sync::mpsc, time::Duration};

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
    let reader = || {
        image::ImageReader::new(Cursor::new(&bytes))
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
    session: Option<NativeRoomSession>,
    entries: VecDeque<(String, Slot)>,
    runtime: Option<tokio::runtime::Runtime>,
}
impl Assets {
    pub fn scope(&mut self, session: Option<NativeRoomSession>) {
        if self.session != session {
            self.entries.clear();
            self.session = session;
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
        self.texture_with(ctx, raw, self.session.is_some(), download)
    }
    fn texture_with<F: std::future::Future<Output = Option<ColorImage>> + Send + 'static>(
        &mut self,
        ctx: &Context,
        raw: &str,
        enabled: bool,
        fetch: impl FnOnce(reqwest::Url) -> F + Send + 'static,
    ) -> Option<TextureId> {
        if !enabled {
            return None;
        }
        let url = allowed(raw)?;
        let index = if let Some(i) = self.entries.iter().position(|(key, _)| key == url.as_str()) {
            i
        } else {
            if self
                .entries
                .iter()
                .filter(|(_, s)| matches!(s, Slot::Pending(..)))
                .count()
                >= 4
            {
                return None;
            }
            if self.entries.len() == 32 {
                let i = self
                    .entries
                    .iter()
                    .position(|(_, s)| !matches!(s, Slot::Pending(..)))?;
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
            self.entries.push_back((key, Slot::Pending(task, rx)));
            self.entries.len() - 1
        };
        let slot = &mut self.entries[index].1;
        if let Slot::Pending(_, rx) = slot {
            *slot = match rx.try_recv() {
                Ok(Some(image)) => {
                    Slot::Ready(ctx.load_texture("received emote", image, Default::default()))
                }
                Err(mpsc::TryRecvError::Empty) => return None,
                _ => Slot::Failed,
            };
        }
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
    use eframe::egui::{self, Color32, FontFamily, Shape};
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
        let render = |id| {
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
                    &[(event.emotes[0].text.as_str(), id)],
                );
            });
            out.textures_delta.clear();
            out
        };
        assert!(
            render(None)
                .shapes
                .iter()
                .any(|s| matches!(&s.shape,Shape::Text(t) if t.galley.job.text==event.message))
        );
        let end = std::time::Instant::now() + Duration::from_secs(3);
        let id = loop {
            if let Some(id) = assets.texture_with(&ctx, raw, true, |_| async {
                Some(egui::ColorImage::filled([4, 4], Color32::RED))
            }) {
                break id;
            }
            assert!(std::time::Instant::now() < end);
            std::thread::yield_now();
        };
        let frame = render(Some(id));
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
    }
}
