# Native host spike: selection record (not a shipping decision)

This package is a separately named Windows executable, not the Store entry point. It does not replace old `danmakuvoice.exe`. It uses an OS window, AccessKit UI automation support, egui-winit input and egui_glow GPU rendering. No Tauri or WebView2 enters the candidate's normal dependency graph. Rendering is OpenGL, **not** wgpu / D3D12. Do not treat a UI prototype with offline preview controls as migration of live, account, voice or OBS features.

## Alternatives and decision gates

| Option | Why it is being considered | What has actually been tested | Gate before selecting it for release |
|---|---|---|---|
| egui 0.36.2 / eframe / Glow | Custom meshes and text shaping in the same draw list as standard widgets. Event-driven idle loop, existing Windows crate cache. eframe/egui/egui_glow: MIT OR Apache-2.0 (source package metadata). | Concrete Windows host in this directory, actual B lake geometry, DirectWrite decompression of both licensed project fonts, same-session isolated controller/typed updates on a separate thread. | Verify native windows and remote / virtual displays where GL may not be available; verify IME, screen reader, shaped CJK+emoji, mixed DPI, texture atlas limits and resume. |
| Iced + renderer | Retained application state and typed messages, GPU rendering, canvas + shader widget and structured forms could suit the drawers. MIT. | Documentation and API comparison only; no timings or build claim. | Exercise the exact lake scene, editable title, accessibility and compositing with the same content. A built-in canvas does not prove text reflection fidelity. |
| Slint | Declarative controls, localization and animations reduce custom form code. Runtime provides multiple Windows rendering options. | Documentation and license options reviewed only; no timings or distribution clearance. | Verify chosen backend and shader/text interop, CJK IME, clipping, GPU budget. Select and document one applicable license; GPLv3 and royalty-free terms are distinct. Do not assume royalty-free means no attribution or that new terms automatically permit Store distribution. |
| winit + wgpu / D3D12 | Fine control of passes and reduced-resolution blur, explicit GPU adapter selection. Compatible native backend, not a browser. | No integrated Windows D3D candidate or measured result yet. | Must supply/shim text shaping, keyboard/IME/accessibility, layout and dialogs. Compare fallback GPU behavior and driver footprint with the Glow path; use a real second prototype before final selection. |

Official documentation: [egui/eframe 0.36.2](https://docs.rs/eframe/0.36.2/eframe/), [Iced](https://docs.rs/iced/0.14.0/iced/), [Slint licenses](https://slint.dev/pricing.html), [wgpu](https://docs.rs/wgpu/latest/wgpu/).

## Local execution

```powershell
cargo tree --locked -p danmakuvoice-native --target x86_64-pc-windows-msvc --edges normal
cargo test --locked --offline -p danmakuvoice-native
cargo build --locked --offline --release -p danmakuvoice-native
.\target\release\danmakuvoice-native.exe --offline-engine
.\target\release\danmakuvoice-native.exe --offline-engine --smoke
.\target\release\danmakuvoice-native.exe --night --scene-only --capture comparison-night.png
.\target\release\danmakuvoice-native.exe --day --capture comparison-day.png
```

Captures are from the application's own renderer only; never capture the user's desktop. Use fresh filenames; existing captures are not overwritten. `--scene-only` is a deterministic scenery-only reference without normal controls. Native physical pixel dimensions follow Windows DPI. The application logs elapsed time to first UI invocation and (when requested) first verified offline-engine snapshot, not first presentation or wall-clock cold boot. Capture and smoke modes deliberately request a limited repaint loop; do not benchmark them for idle load.

### Isolation and control bridge

Normal visual mode has no database / account, received messages or provider. `--offline-engine` uses `OfflinePreview::open`, which owns its new temporary directory and prohibits network. The UI cannot supply a data directory, open a live session or send arbitrary IPC. The dedicated worker owns the runtime, serializes the typed actions, returns authoritative preference data and wakes egui. History pages/viewer reads share the very same session and bounded actor. Only one command can be outstanding. GUI teardown just closes the queue; the process waits up to two seconds outside the UI loop for worker and temporary-profile cleanup, reporting a timeout rather than blocking the window forever. No active/idle frame polls SQLite. Native text entry is explicitly local-only in this milestone.

The original host also contains `external.open` (allowlist), native account web-login session lifecycle and explicit data-clear preflight, tray/owned process cleanup, app package identity and overlay resources. These must not be replaced with raw `Application::dispatch` forwarding. Real provider/OBS actions and all real credentials are out of scope for automated acceptance.

### Fonts, DPI, and remaining fidelity work

The original WOFF2 sources are embedded, then unpacked via Windows DirectWrite on Windows 10 2004+. No separately distributed system font, no remote font download. The prototype uses the project's medium CJK face, the actual CJK bold for QA speech, and regular/italic Instrument Serif, retaining the egui symbol fallback; missing CJK glyphs in visible voice names and IME drafts request supplemental Windows faces lazily, including Ext-B/G when installed. The actual installed SimSun-ExtB path was tested separately. Additional weights, italic face, platform emoji/color fallback, layout metrics and composition window placement require separate validation. The custom 40dp native title bar implements keyboard-accessible system controls, dragging and eight-edge resize. The opt-in tray is a native Explorer icon; multi-DPI/maximize/snap, artwork/window icon sizes, and real Explorer restart/recovery are distinct acceptance gates. Panel sizing/transitions, launch/startup timing, and text/material textures are not release-accepted.

### Release and rollback

Build the default old desktop binary without changing its launcher or Store identity for rollback; do not promote this side-by-side executable until all gates pass. Normal Windows resource/COM APIs do not establish Microsoft certification or a signature; unsigned local acceptance differs from actual Store behavior. No signer, production profile, browser cookie, license key or provider credentials are requested by this probe.

## Reproducible Windows evidence (side-by-side probe, not a shipping benchmark)

- At the first drawable-frame milestone, x64 Windows Release + Glow produced real app-only framebuffers at 2080×1480 (1040×740 logical points, Windows scale 2). The renderer's screenshot is not a browser image or a CPU-raster substitute.
- QA feature build, isolated real engine, one smoke launch: first UI **212 ms**, first verified snapshot **384 ms**. Another launch with settings visible: **217 ms** and **452 ms**. Both logged by the in-process monotonic timer. Cache state was not controlled: these are individual observations, **not** cold starts or a statistically valid new/old comparison.
- At the v2 visual checkpoint, same-frame snapshots under `target/native-shell-frames/` had SHA-256 prefixes: night-v2.png `2057E35EE45D`, day-v2.png `6E863AEFF0A6`, settings-v2.png `9D1298AB1F0E`. The default binary deliberately excludes the synthetic speaking/history fixtures.
- The first deep QA fixture exposed overlap between the heading and archive rows. The surface masthead now hides underwater. The heading/return row are above the list and reserve their own distinct horizontal spans.
- Run the supplemental-font probe explicitly on Windows with SimSun-ExtB installed: `cargo test --locked -p danmakuvoice-native fonts:: -- --include-ignored`. The Windows machine used here passed DirectWrite unpacking, exact Chinese glyph coverage and the separate U+20BB7 fallback test; this says nothing about an installation lacking those supplemental fonts.
- Isolated IME entry, eight-way resizing, regular/Maximize/Restore/Snap, Explorer restart, remote desktop/driver fallback, color emoji, reader focus and multi-monitor DPI remain separate real/manual checks. The sparse custom surface still does not match the older application's complete controls.

For test-only speaking/history capture, build `cargo build --locked --release -p danmakuvoice-native --features qa-fixtures` then use `--fixture --capture new.png` or `--fixture --deep --capture new-history.png`. `--fixture --fixture-seconds 30` drives a four-line loop for thirty seconds without opening the engine. Fixture and real-engine flags cannot be combined. `--settings --offline-engine --capture new-settings.png` exercises the genuine isolated session. Do not use a synthetic run as evidence of live playback latency or throughput.
