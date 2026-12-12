//! Decode the licensed fonts once on the Windows build host. The ordinary
//! EXE can then borrow read-only section data without a private heap copy.
#[cfg(windows)]
#[path = "src/fonts/directwrite.rs"]
mod directwrite;

fn main() {
    println!("cargo:rustc-check-cfg=cfg(embedded_sfnt)");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/fonts/directwrite.rs");
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let out =
            std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("Cargo build directory"));
        for (file, bytes) in [
            (
                "DanmakuVoiceSerifSC-Medium",
                include_bytes!("../desktop/ui/fonts/DanmakuVoiceSerifSC-Medium.woff2").as_slice(),
            ),
            (
                "InstrumentSerif-Italic",
                include_bytes!("../desktop/ui/fonts/InstrumentSerif-Italic.woff2").as_slice(),
            ),
            (
                "InstrumentSerif-Regular",
                include_bytes!("../desktop/ui/fonts/InstrumentSerif-Regular.woff2").as_slice(),
            ),
        ] {
            println!("cargo:rerun-if-changed=../desktop/ui/fonts/{file}.woff2");
            let sfnt =
                directwrite::unpack(bytes).unwrap_or_else(|e| panic!("Cannot unpack {file}: {e}"));
            assert!(
                sfnt.starts_with(b"OTTO") || sfnt.starts_with(&[0, 1, 0, 0]),
                "Invalid font {file}"
            );
            std::fs::write(out.join(format!("{file}.sfnt")), sfnt).expect("write bundled font");
        }
        println!("cargo:rustc-cfg=embedded_sfnt");
    }
}
