# Windows desktop typography

At 1040 × 740 logical pixels, the ordinary readings drawer now selects the same body, title, subtitle and empty-state faces that Edge 158.0.4370.61 used for the legacy app. The browser probe ran the ff2747b HTML, scripts, stylesheets and fonts with intercepted requests and an invented snapshot. The UI asset tree matches ff2747b byte for byte. The native starting point was 868866f.

| Visible text | Browser selection on this Windows installation |
| --- | --- |
| Title bar brand | Segoe UI or Microsoft YaHei UI, 12.5 px, weight 400, 0.5 px tracking |
| Drawer home row and detail | System sans, 14.5 and 12 px, weight 400 |
| Drawer home avatar | Project SC serif, 14 px, weight 700 |
| Readings drawer title | Project SC serif, 22 px, weight 900, 1.76 px tracking, 28.6 px line height |
| “readings” subtitle | Instrument Serif Italic, 16 px, weight 400 |
| Empty dictionary heading | Project SC serif, 23 px, weight 500 |
| Explanatory sentence | Segoe UI for English, Microsoft YaHei UI for Chinese, 12 px, weight 400, 20.4 px line height |
| Lake date | Instrument Serif Regular, 13 px, 4.16 px tracking |

The measured Chinese system face is index 1 of the installed msyh.ttc collection. The English body face resolves to segoeui.ttf on this host. The shell reads each optional face at runtime. A missing Windows face leaves the remaining faces, egui's symbol fallbacks and the project's licensed Chinese coverage available.

In 868866f, the ordinary launcher skipped the bold family that fixtures installed. The welcome title could fall back to the display family, and incoming captions requested a family that ordinary startup could omit. That display family preferred Instrument Serif for Latin, including English drawer titles. The legacy medium, bold and black WOFF2 assets are byte-identical variable fonts. Their weight axis defaults to 200. The installer decodes one shared buffer and registers explicit 500, 700 and 900 instances. The lake date has its own regular numeral family.

## Measurements

The comparison sheets show glyph crops at their original physical pixel sizes. Each row is aligned to its ink bounds for comparing the letterforms. The Edge column uses neutral swatches with the sampled CSS typography. The native columns use masks from the galleys painted by the ordinary chrome, drawer heading and empty dictionary widgets. The separate browser screenshots preserve the original placement and colors. The JSON includes browser text ranges, actual PostScript names and glyph counts, native advances and row counts, ink extents and raster hashes. [96 DPI](1x.png) · [192 DPI](2x.png) · [Measurements](metrics.json)

| Text at 192 DPI | Legacy advance | Native before | Native after |
| --- | ---: | ---: | ---: |
| Saved readings | 196.20 | 134.72 | 194.44 |
| No saved readings yet | 244.77 | 166.81 | 244.75 |
| English explanatory sentence | 271.16 | 274.50 | 271.16 |
| 记住的读法 | 118.81 | 117.03 | 117.03 |
| Chinese explanatory sentence | 240.00 | 240.00 | 240.00 |
| readings (italic) | 50.31 | 50.31 | 50.31 |

Advances are in logical pixels. The English drawer title occupies 386 × 49 ink pixels in both updated renders at 192 DPI. The Chinese body kept its advance while changing from the bundled serif fallback to YaHei UI. The remaining drawer title advance difference is about one tracking interval. The native brand omits the legacy 0.5 px tracking. At 192 DPI the italic subtitle differs by one ink pixel in width. Body line boxes, baselines, theme compositing and full-window placement still require separate comparison. These samples cover the dark readings drawer in two languages on one Windows installation.

## Verification

The offline ordinary build passed. Focused tests exercised both system and bundled-only loading, resolved glyph faces and weight axes, supplemental Ext-B, empty startup argument routing, titlebar hit targets, lake date layout and caption meshes. The ordinary and qa-fixtures builds produced byte-identical PNGs for five native text roles in both languages at both densities. The existing GPU motion harness also rendered twelve 2080 × 1480 frames to an owned EGL pbuffer with ANGLE D3D11 on a GeForce RTX 5090 D. Those frames exercise the scene and caption painter. The drawer comparisons use the widget text atlas.

To repeat from a separate checkout, set CARGO_TARGET_DIR to an independent directory. Set NODE_PATH to the local Playwright installation. Each browser invocation uses a fresh headless context. Set TYPOGRAPHY_CAPTURE to a temporary output directory for native samples.

```powershell
foreach ($lang in 'zh-CN','en') {
    foreach ($scale in 1,2) {
        node crates/native-scene/qa/legacy-app.cjs "$out/$lang-$scale" --typography $lang $scale
    }
}
cargo build --locked --offline -p danmakuvoice-native
cargo test --locked --offline -p danmakuvoice-native fonts:: -- --include-ignored
cargo test --locked --offline -p danmakuvoice-native ordinary_readings_typography
cargo test --locked --offline -p danmakuvoice-native --features qa-fixtures ordinary_readings_typography
cargo test --locked --offline -p danmaku-native-scene --test caption_mesh
```

The ignored Ext-B test requires its installed supplemental font. The original untrimmed PNGs and GPU frames from this run are in the sibling typography-captures evidence directory.
