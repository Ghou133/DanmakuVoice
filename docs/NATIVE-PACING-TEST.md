# Native lake pacing: headless regression

This test exercises the existing decorative animation policy without starting DanmakuVoice, winit, a graphics context, a browser or a user profile. It uses a synthetic millisecond timeline, no sleeping, and no measured frame rates.

From the Windows checkout:

```powershell
$dir = 'target/native-qa/pacing'
New-Item -ItemType Directory -Force $dir | Out-Null
rustc --edition=2024 --test crates/native-shell/src/pacing.rs -o "$dir/pacing-test.exe"
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
& "$dir/pacing-test.exe"
```

The same tests also run under `cargo test --offline --locked -p danmakuvoice-native pacing::tests`. The standalone command needs only Rust's standard library and is independent of changes elsewhere in the workspace.

## Scenario and acceptance

- Static foreground and inactive frames request no periodic decoration frame.
- A visible, focused animation with motion allowed requests another frame after **33 ms** (the existing configured wait, not a measured refresh rate).
- Focus loss, minimizing even if focus remains set, and reduced-motion each suppress new periodic requests. A previously requested wake may still occur once, but must not rearm.
- Refocusing/restoring and turning reduced-motion off rearm only if an animation is still active. Ending an animation returns to on-demand frames even if the app stays focused.
- The replay checks both the four-flag policy and the host's current projection `active = focused && !minimized`.

This verifies the scheduler decision, not Windows delivery or cancellation of pending events, inactivity/foreground detection, UI thread work, accessibility setting wiring, or a guarantee of no repaints. OS, IPC, QA capture and other explicit invalidations are outside the decoration timer model. The ordinary native lake still intentionally stops requesting frames without a qualifying animation; reproducing the legacy lake's continuous idle decoration and meeting an idle GPU target are separate product acceptance checks. No GPU/CPU, battery, wake-frequency or actual application frame measurements are implied.
