# Lake and caption motion captures

The legacy HTML, JS, CSS and bundled fonts in this checkout were verified against DanmakuVoice commit `ff2747b5bf40dc2666fde36343b77f6155193dc6`. Native before frames used `31ff4d8d5e83862a1f87841684226b36376c153e`. Edge 158.0.4370.61 rendered the actual legacy app with intercepted asset requests, fictional IPC and the bundled 700-weight face. The motion storyboard seeks animations in a script-free copy of that rendered DOM. This keeps the app's snapshot polling from changing the theme while screenshots are taken.

Both sides use 1040 × 740 logical pixels and 2080 × 1480 framebuffer pixels. The native harness calls the scene crate's production painters and uses the shell's bundled fonts with egui_glow in an EGL pbuffer. The measured renderer was ANGLE D3D11 on an NVIDIA GeForce RTX 5090 D. These GPU frames contain scenery and caption content. The legacy frames also contain surrounding controls.

[Storyboard](storyboard.png) shows original-pixel crops in legacy, native before and native after order. [Metrics and hashes](metrics.json) records mean absolute error across 8-bit RGB channels in fixed, unaligned regions for every frame. Hashes refer to the complete local PNGs. [Browser phases](browser-phases.json) records per-letter opacity, translation and blur, bird bounds, and view-transition pseudo-element transforms. [Fixture measurements](legacy-fixture.json) were taken in the running legacy app before making the script-free copy.

At 100 ms the first legacy letter has opacity 0.436448 and 5.63552 px of translation and blur. Its reflected letter fades without translation or blur on the letter itself. At 475 ms the outgoing orb has dropped 58.56 px with 0.230 opacity, while the incoming orb has 54.12 px left to rise and 0.248 opacity. At 100 ms and 2400 ms in reduced motion, both native full frames have identical pixel bytes. The browser shows all letters at full opacity without an entrance transform in reduced motion.

## Reproduce

Use PowerShell in a detached checkout with the same legacy UI. Supply the directory containing a compatible locally installed 64-bit ANGLE EGL/GLES pair through `ANGLE_DIR`. The capture executable loads the two DLLs, creates a pbuffer and exits. The capture crate has its own lockfile. Its Rust package is outside the product workspace.

```powershell
$env:CARGO_TARGET_DIR = Join-Path $pwd 'target/cargo-lake'
$env:NODE_PATH = (npm root -g)
$qa = 'crates/native-scene/qa'
$out = 'target/lake-motion-evidence'
node "$qa/legacy-app.cjs" "$out/legacy" --motion
cargo run --locked --offline --manifest-path "$qa/offscreen/Cargo.toml" -- "$out/after"
cargo test --locked --offline -p danmaku-native-scene
cargo clippy --locked --offline -p danmaku-native-scene --all-targets -- -D warnings
python "$qa/score-storyboard.py" $out "$out/scored"
```

The scorer also needs `before` in the same output directory. To regenerate it, use a separate detached copy of the native parent with only the QA offscreen harness added. Run the same capture command with its own cargo target and `before` output directory. The original local capture set and the legacy app screenshot are under `target/lake-motion-evidence`.

## Remaining differences

The shell currently supplies no entrance age on its caption paths. A controller with message identity and presentation age is needed to show the measured entrance on new messages without replaying restored phrases. The shell also retires theme transitions at 950 ms, before the CSS orb finishes rising at 1220 ms. The scene identifies a named orb transition by the supplied orb-center origin. Shell controls and dive/surface UI transitions were outside the capture.

The native entrance uses a bounded 5×5 atlas blur. Reflected glyphs use a first-order inverse displacement sampled at mesh vertices. Settled upper text still differs in rasterization, vertical placement and glow. The native orb fades mesh components individually, and the CSS transition composites snapshots. The measurements cover fixed phases and regions, without a frame-time or continuous desktop playback measurement.
