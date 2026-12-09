# C23/C24 lake editor verification

Detached worktree parent `95950ed5c3d4ed30a7161bfbb75a6634ff95fe50`. The legacy source reference was `ff2747b`. The reference images in the comparison come from the earlier headless legacy inspection and its native pane capture at `196c5d3`. The reference and candidate have different synthetic room titles.

[Visual comparison](comparison.jpg) · [Full-size frame dimensions and SHA-256 hashes](frames.json)

| Run | Observed result |
| --- | --- |
| [Ordinary window entry](verified-ordinary.log) | One default-feature test drove the production `App::ui` with pointer, keyboard, focus and IME events. Both the preparation title and the room header opened the lake form. The room header focused the title. An inert command channel captured saves and delivered controlled receipts. |
| [Validation and existing console tests](verified-console.log) | Four passed. These include Unicode length, control characters, a removed category, IME Enter, localization and old-room receipts. |
| [Worker and face challenge](animated-close-final.log) | One passed. A fresh temporary profile, memory audio and an injected loopback platform exercised the ordinary controls and actual worker. Starting from an unloaded owner room, the header read room 123. The server rejected the first title update, accepted the explicit retry, and returned the saved title on reopening. |
| [Ordinary Windows build](verified-build.log) | The default-feature native binary built with Cargo locked and offline. Window interaction was tested offscreen. |

The ordinary test also checked the disabled broadcast preference, whitespace rejection, parent and child selection, popup Escape, Cancel, title selection across focus loss, the 40-character limit, and a same-room edit made while a save was pending. The new edit survived its predecessor's successful receipt. After an account/room switch, the stale receipt preserved the new editor and requested a fresh local snapshot.

In the worker test the synthetic platform received five POSTs, in order: two title updates, a start, a held face check, and a second explicitly clicked start. Escape dismissed the challenge before the positive check returned. The stream key appeared only after an explicit reveal. Closing the drawer with motion enabled removed the key from the exit frames. Reopening the console confirmed the temporary details were cleared. OBS linkage was disabled and the injected process handler would panic on any launch.

## Captures and retained attempts

Eight full-size PNGs show the preparation title, header-open form, category popup, failed save, compact English/light form, synthetic QR challenge in the settings console, dismissal, and animated drawer exit. The CPU renderer used the actual egui meshes and font atlas with nearest-neighbor sampling. The three drawer frames omit the GPU glass-backdrop callback. Physical IME, OS window compositing, real broadcasts and a full workspace test run were outside this verification.

The first layout and intermediate logs are retained here. `build-editor.log` built the starting tree after a local source-edit script encountered a text-encoding error. `build-editor-2.log` and `ordinary-1.log` record compilation failures. `ordinary-3.log` exposed held simulated key events. `ordinary-5.log` exposed lost first input after an attempted one-frame delay in mounting the editor. `loopback-1.log` records the CPU renderer encountering the drawer callback. `animated-close-probe.log` records the reproduced disclosure of a synthetic stream key during the exit animation before the repair.

## Reproduce in this worktree

```powershell
$env:CARGO_TARGET_DIR = "$PWD/target/inline"
$env:LAKE_EDITOR_CAPTURES = "$PWD/evidence/c23-c24"
cargo build --locked --offline -p danmakuvoice-native
cargo test --locked --offline -p danmakuvoice-native ordinary_header_edits -- --nocapture
cargo test --locked --offline -p danmakuvoice-native broadcast_console:: -- --nocapture
cargo test --locked --offline -p danmakuvoice-native --features qa-fixtures,native-receive-trial loopback_owner_save -- --nocapture
```
