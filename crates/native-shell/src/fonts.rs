//! Bundled OFL display faces and optional Windows body faces.
use eframe::egui::{self, FontData, FontDefinitions, FontFamily};

#[cfg(windows)]
mod installed;

pub const DISPLAY: &str = "Lake Serif";
pub const NUMERAL: &str = "Lake Numeral";
pub const BLACK: &str = "Lake Black";
pub const BOLD: &str = "Lake Bold";
pub const ITALIC: &str = "Lake Italic";
#[cfg(all(test, windows))]
const BLACK_WOFF2: &[u8] = include_bytes!("../../desktop/ui/fonts/DanmakuVoiceSerifSC-Black.woff2");
#[cfg(all(test, windows))]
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

// Headless Linux tests still lay out the bundled WOFF2 artwork rather than
// dropping the CJK and serif faces. This is not the Windows DirectWrite gate.
#[cfg(all(test, target_os = "linux"))]
fn unpack(bytes: &'static [u8]) -> Result<Vec<u8>, String> {
    let scratch = tempfile::tempdir().map_err(|err| err.to_string())?;
    let input = scratch.path().join("fixture.woff2");
    std::fs::write(&input, bytes).map_err(|err| err.to_string())?;
    let process = std::process::Command::new("woff2_decompress")
        .arg(&input)
        .output()
        .map_err(|err| format!("Linux tests require woff2_decompress: {err}"))?;
    if !process.status.success() {
        return Err("Cannot decompress bundled WOFF2 fixture".into());
    }
    let sfnt = std::fs::read(input.with_extension("ttf")).map_err(|err| err.to_string())?;
    if !(1..=64 * 1024 * 1024).contains(&sfnt.len()) {
        return Err("invalid font extent".into());
    }
    Ok(sfnt)
}

#[cfg(not(any(windows, all(test, target_os = "linux"))))]
fn unpack(_: &'static [u8]) -> Result<Vec<u8>, String> {
    Err("This native probe targets Windows 10 2004+.".into())
}

pub fn install(ctx: &egui::Context, use_installed_body_faces: bool) -> Result<(), String> {
    let mut defs = FontDefinitions::default();
    for (label, bytes) in [
        ("instrument", INSTRUMENT),
        ("instrument-italic", ITALIC_WOFF2),
    ] {
        defs.font_data
            .insert(label.into(), FontData::from_owned(unpack(bytes)?).into());
    }
    // The three licensed SC WOFF2 files are byte-identical. Share one sfnt
    // buffer but select the CSS instance for each role (axis default is 200).
    static SERIF: std::sync::OnceLock<Result<Vec<u8>, String>> = std::sync::OnceLock::new();
    let sfnt = SERIF
        .get_or_init(|| unpack(MEDIUM))
        .as_ref()
        .map_err(Clone::clone)?;
    for (label, weight) in [
        ("lake-medium", 500.),
        ("lake-bold", 700.),
        ("lake-black", 900.),
    ] {
        let mut data = FontData::from_static(sfnt);
        data.tweak.coords = egui::epaint::text::VariationCoords::new([("wght", weight)]);
        defs.font_data.insert(label.into(), data.into());
    }

    let body = defs.families.get_mut(&FontFamily::Proportional).unwrap();
    if use_installed_body_faces && let Some(root) = std::env::var_os("WINDIR") {
        let dir = std::path::PathBuf::from(root).join("Fonts");
        // The browser resolves SegoeUI and MicrosoftYaHeiUI. Face 0 of
        // msyh.ttc is Microsoft YaHei; UI metrics belong to face 1.
        for (name, file, index) in [
            ("Microsoft YaHei UI", "msyh.ttc", 1),
            ("Segoe UI", "segoeui.ttf", 0),
        ] {
            #[cfg(windows)]
            let data = installed::font(&dir, file);
            #[cfg(not(windows))]
            let data = std::fs::read(dir.join(file)).ok().map(FontData::from_owned);
            if let Some(mut data) = data {
                data.index = index;
                defs.font_data.insert(name.into(), data.into());
                body.insert(0, name.into());
            }
        }
    }
    body.push("lake-medium".into());
    let fallback = body.clone();
    for (family, primary) in [
        (DISPLAY, "lake-medium"),
        (BOLD, "lake-bold"),
        (BLACK, "lake-black"),
        (NUMERAL, "instrument"),
        (ITALIC, "instrument-italic"),
    ] {
        let mut chain = vec![primary.to_owned()];
        chain.extend(
            fallback
                .iter()
                .filter(|name| name.as_str() != primary)
                .cloned(),
        );
        defs.families.insert(FontFamily::Name(family.into()), chain);
    }
    ctx.set_fonts(defs);
    Ok(())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    #[test]
    fn windows_unpacks_project_fonts_without_optional_language_pack() {
        assert!(
            MEDIUM == BOLD_WOFF2 && MEDIUM == BLACK_WOFF2,
            "SC assets require separate decoding if they diverge"
        );
        for bytes in [MEDIUM, INSTRUMENT, ITALIC_WOFF2] {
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
    /// Lazily attach installed Windows CJK fallback faces after the configured faces
    /// when a viewer name or chat draft contains a missing glyph.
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
                let dir = std::path::PathBuf::from(root).join("Fonts");
                let ctx = ctx.clone();
                std::thread::spawn(move || {
                    // The paths are fixed OS assets, never derived from user text.
                    let Some(data) = installed::font(&dir, name) else {
                        return;
                    };
                    let families = std::iter::once(FontFamily::Proportional)
                        .chain(
                            [DISPLAY, BOLD, BLACK, NUMERAL, ITALIC]
                                .map(|role| FontFamily::Name(role.into())),
                        )
                        .map(|family| InsertFontFamily {
                            family,
                            priority: FontPriority::Lowest,
                        })
                        .collect();
                    ctx.add_font(FontInsert::new(name, data, families));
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
    fn empty_configuration_has_every_project_role_with_or_without_windows_body_fonts() {
        for installed in [false, true] {
            let ctx = egui::Context::default();
            install(&ctx, installed).unwrap();
            pass(&ctx, |ctx| {
                ctx.fonts_mut(|view| {
                    for (role, initial, face) in [
                        (DISPLAY, '设', "lake-medium"),
                        (BOLD, '设', "lake-bold"),
                        (BLACK, 'S', "lake-black"),
                        (NUMERAL, '8', "instrument"),
                        (ITALIC, 'r', "instrument-italic"),
                    ] {
                        let family = FontFamily::Name(role.into());
                        assert_eq!(view.fonts.font(&family).characters()[&initial][0], face);
                    }
                    for (face, weight) in [
                        ("lake-medium", 500.),
                        ("lake-bold", 700.),
                        ("lake-black", 900.),
                    ] {
                        assert_eq!(
                            view.definitions().font_data[face].tweak.coords,
                            egui::epaint::text::VariationCoords::new([("wght", weight)])
                        );
                    }
                    let family = FontFamily::Proportional;
                    let names = &view.definitions().families[&family];
                    if !installed {
                        assert!(
                            !names
                                .iter()
                                .any(|name| name == "Microsoft YaHei UI" || name == "Segoe UI")
                        );
                    } else if let Some(dir) = std::env::var_os("WINDIR") {
                        let dir = std::path::PathBuf::from(dir).join("Fonts");
                        for (file, character, name) in [
                            ("segoeui.ttf", 'A', "Segoe UI"),
                            ("msyh.ttc", '设', "Microsoft YaHei UI"),
                        ] {
                            if dir.join(file).is_file() {
                                assert_eq!(
                                    view.fonts.font(&family).characters()[&character][0],
                                    name
                                );
                            }
                        }
                    }
                });
            });
        }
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
