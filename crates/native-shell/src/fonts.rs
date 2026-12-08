//! Decode only our compiled-in OFL font resources. No fonts are downloaded,
//! runtime machine-font enumeration is unnecessary and Windows system fonts are not redistributed.
use eframe::egui::{self, FontData, FontDefinitions, FontFamily};

pub const DISPLAY: &str = "Lake Serif";
pub const BOLD: &str = "Lake Bold";
pub const ITALIC: &str = "Lake Italic";
const BOLD_WOFF2: &[u8] = include_bytes!("../../desktop/ui/fonts/DanmakuVoiceSerifSC-Bold.woff2");
const ITALIC_WOFF2: &[u8] = include_bytes!("../../desktop/ui/fonts/InstrumentSerif-Italic.woff2");
const MEDIUM: &[u8] = include_bytes!("../../desktop/ui/fonts/DanmakuVoiceSerifSC-Medium.woff2");
const INSTRUMENT: &[u8] = include_bytes!("../../desktop/ui/fonts/InstrumentSerif-Regular.woff2");

#[cfg(windows)]
fn unpack(bytes: &'static [u8]) -> Result<Vec<u8>, String> {
    use std::ptr;
    use windows::Win32::Graphics::DirectWrite::{
        DWRITE_CONTAINER_TYPE_WOFF2, DWRITE_FACTORY_TYPE_SHARED, DWriteCreateFactory,
        IDWriteFactory5,
    };
    let count = u32::try_from(bytes.len()).map_err(|_| "invalid font resource")?;
    // SAFETY: read-only static input, immutable for the entire stream lifetime.
    let stream = unsafe {
        let f: IDWriteFactory5 =
            DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).map_err(|e| e.to_string())?;
        f.UnpackFontFile(DWRITE_CONTAINER_TYPE_WOFF2, bytes.as_ptr().cast(), count)
            .map_err(|e| e.to_string())?
    };
    // SAFETY: a single fragment from the validated DirectWrite stream is copied
    // before releasing it. No borrowed pointer survives or escapes the call.
    unsafe {
        let size = stream.GetFileSize().map_err(|e| e.to_string())?;
        if !(1..=64 * 1024 * 1024).contains(&size) {
            return Err("invalid font extent".into());
        }
        let mut data = ptr::null_mut();
        let mut cookie = ptr::null_mut();
        stream
            .ReadFileFragment(&mut data, 0, size, &mut cookie)
            .map_err(|e| e.to_string())?;
        let result = if data.is_null() {
            Err("empty font fragment".into())
        } else {
            Ok(std::slice::from_raw_parts(data.cast::<u8>(), size as usize).to_vec())
        };
        stream.ReleaseFileFragment(cookie);
        result
    }
}

#[cfg(not(windows))]
fn unpack(_: &'static [u8]) -> Result<Vec<u8>, String> {
    Err("This native probe targets Windows 10 2004+.".into())
}

pub fn install(ctx: &egui::Context, include_caption_face: bool) -> Result<(), String> {
    let mut defs = FontDefinitions::default();
    for (label, bytes) in [
        ("instrument", INSTRUMENT),
        ("lake-medium", MEDIUM),
        ("instrument-italic", ITALIC_WOFF2),
    ] {
        defs.font_data
            .insert(label.into(), FontData::from_owned(unpack(bytes)?).into());
    }
    // The original project font covers Chinese and Latin for the display family.
    // Keep egui's existing symbol/emoji fallbacks at the end of the chain.
    let mut display = vec!["instrument".to_owned(), "lake-medium".to_owned()];
    display.extend(defs.families[&FontFamily::Proportional].iter().cloned());
    defs.families
        .insert(FontFamily::Name(DISPLAY.into()), display);
    defs.families
        .entry(FontFamily::Proportional)
        .or_default()
        .push("lake-medium".to_owned());
    let rest = defs.families[&FontFamily::Name(DISPLAY.into())].clone();
    if include_caption_face {
        defs.font_data.insert(
            "lake-bold".into(),
            FontData::from_owned(unpack(BOLD_WOFF2)?).into(),
        );
        let v = std::iter::once("lake-bold".into())
            .chain(rest.iter().cloned())
            .collect();
        defs.families.insert(FontFamily::Name(BOLD.into()), v);
    }
    defs.families.insert(
        FontFamily::Name(ITALIC.into()),
        std::iter::once("instrument-italic".into())
            .chain(rest)
            .collect(),
    );
    ctx.set_fonts(defs);
    Ok(())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    #[test]
    fn windows_unpacks_project_fonts_without_optional_language_pack() {
        for bytes in [MEDIUM, INSTRUMENT, BOLD_WOFF2, ITALIC_WOFF2] {
            let sfnt = unpack(bytes).unwrap();
            assert!(sfnt.starts_with(b"OTTO") || sfnt.starts_with(&[0, 1, 0, 0]));
        }
    }
}

#[derive(Default)]
pub struct SystemFallback {
    requested: [bool; 3],
}
impl SystemFallback {
    /// Lazily attach installed Windows CJK fallback faces at the end of both
    /// families. Don't load a 20 MiB OS font just to show an empty lake.
    pub fn ensure(&mut self, ctx: &egui::Context, text: &str) {
        #[cfg(windows)]
        {
            use egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily};
            let candidates = [
                ("simsun.ttc", 0x3400, 0xffff),
                ("simsunb.ttf", 0x20000, 0x2ffff),
                ("SimsunExtG.ttf", 0x30000, 0x323af),
            ];
            for (i, (name, lo, hi)) in candidates.into_iter().enumerate() {
                if self.requested[i] {
                    continue;
                }
                let needs = text.chars().any(|c| {
                    (lo..=hi).contains(&(c as u32))
                        && !ctx.fonts_mut(|v| v.has_glyph(&egui::FontId::proportional(14.), c))
                });
                if !needs {
                    continue;
                }
                self.requested[i] = true;
                let Some(root) = std::env::var_os("WINDIR") else {
                    continue;
                };
                let path = std::path::PathBuf::from(root).join("Fonts").join(name);
                let ctx = ctx.clone();
                std::thread::spawn(move || {
                    // The paths are fixed OS assets, never derived from user text.
                    let Ok(bytes) = std::fs::read(path) else {
                        return;
                    };
                    let families = [FontFamily::Proportional, FontFamily::Name(DISPLAY.into())]
                        .into_iter()
                        .map(|family| InsertFontFamily {
                            family,
                            priority: FontPriority::Lowest,
                        })
                        .collect();
                    ctx.add_font(FontInsert::new(name, FontData::from_owned(bytes), families));
                    ctx.request_repaint();
                });
            }
        }
        #[cfg(not(windows))]
        {
            let _ = (ctx, text);
        }
    }
}

#[cfg(all(test, windows))]
mod fallback_checks {
    use super::*;
    fn pass(ctx: &egui::Context, mut f: impl FnMut(&egui::Context)) {
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| f(ui.ctx()));
        out.textures_delta.clear(); // no backing GPU in this font coverage probe
    }
    #[test]
    fn bundled_chinese_renders_without_loading_system_fonts() {
        let ctx = egui::Context::default();
        install(&ctx, false).unwrap();
        let mut extra = SystemFallback::default();
        pass(&ctx, |ctx| {
            for c in "弹幕夜".chars() {
                assert!(ctx.fonts_mut(|p| p.has_glyph(&egui::FontId::proportional(14.), c)));
            }
            extra.ensure(ctx, "弹幕夜");
        });
        assert!(!extra.requested.into_iter().any(|x| x));
    }
    #[test]
    #[ignore = "requires installed Windows SimSun-ExtB supplemental font"]
    fn installed_extb_renders_rare_viewer_name() {
        let ctx = egui::Context::default();
        install(&ctx, false).unwrap();
        let mut extra = SystemFallback::default();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let mut ok = false;
            pass(&ctx, |ctx| {
                extra.ensure(ctx, "𠮷");
                ok = ctx.fonts_mut(|p| p.has_glyph(&egui::FontId::proportional(14.), '𠮷'));
            });
            if ok {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "no glyph available through Windows fallback"
            );
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
    }
}
