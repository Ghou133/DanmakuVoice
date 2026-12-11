# Windows x64 GNU 内部预览，非发行版

该步骤只在 Linux 云端从已验证的干净 Git 快照交叉链接和生成材料。Windows 10/11 x64 及系统图形驱动是运行条件。Windows 原生 Rust 主程序不加载 WebView 来显示界面；按需网页登录才加载同目录的独立授权 DLL。GNU 授权组件随附 [微软官方 SDK](https://www.nuget.org/packages/Microsoft.Web.WebView2/1.0.3800.47) 对应的 x64 WebView2Loader.dll 和原始许可证，不把浏览器运行时打进 ZIP。Windows 自身需已装 [Microsoft Edge WebView2 Evergreen Runtime](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/distribution) 才能使用授权窗。包不自动安装它。

## Linux 生成私有试用文件

准备 Rust 1.98.1 的 x86_64-pc-windows-gnu 目标、MinGW-w64 GCC/binutils、Python 3.11+、与 Cargo.lock 对应的本地依赖缓存。另备原始 .crate 文件的目录、FFmpeg 9.0.2 官方 tar.xz、Microsoft.Web.WebView2 1.0.3800.47 官方 NuGet 包及本提交经过校验的 Git 快照 ZIP。只使用新目录，不覆盖现有项目。FFmpeg 核签用 [本仓文档](FFMPEG.md) 固定的官方发布公钥、签名和摘要；NuGet SDK 与锁文件中的 Rust 绑定 DLL 比对。

```bash
cargo +1.98.1 build --offline --locked --target x86_64-pc-windows-gnu --release \
  -p danmakuvoice-native -p danmakuvoice-doubao-auth-window
python3 scripts/package-gnu-native-preview.py \
  --bin-dir target/x86_64-pc-windows-gnu/release --crate-archives /path/to/original-crates \
  --ffmpeg-source /path/to/ffmpeg-9.0.2.tar.xz --webview2-sdk /path/to/microsoft.web.webview2.1.0.3800.47.nupkg \
  --source-checkpoint /path/to/source-checkpoint.zip --commit "$(git rev-parse HEAD)" \
  --output /path/to/new-preview
(cd /path/to/new-preview && sha256sum --check SHA256SUMS.txt)
```

预览 ZIP：Windows GUI 主程序、独立授权 DLL、x64 微软加载器、离线启动器、许可原文和逐个 PE 导入摘要。唯一启动器只开临时离线档案。没有云端或本机配置、凭据、私有字体／非提交内容、运行环境或编译缓存。保留库及字体许可，不自动启动、不签名、不发布。配套源码 ZIP 提供同提交源码、Cargo.lock 全部原始锁定 .crate、FFmpeg 官方源码及微软 NuGet SDK。它不含 Windows、MSVC/MinGW 工具链或移动版组件，也不声称本轮使用该大包做了空缓存重建。

## 仍需 Windows 验收

在一台另行允许的 Windows 上解压，不安装或覆盖原程序。先用 `Start-offline.cmd`（临时档案）观察主窗打开及关闭。用 PowerShell 7 从干净 Git 工作树运行 `scripts/test-native-safe-local.ps1` 的 `native-mixed,desktop-receive,desktop-settings,desktop-sounds,engine-ffmpeg` 五套；确认成功后，用 `scripts/build-native-preview.ps1` 生成普通 Windows MSVC 预览并检查日志和二进制。不要把 GNU PE 或现有运行时当作 MSVC、干净系统、正式或签名发行证据。中文系统输入法、DPI、真实 OBS 透明采集、真实设备以及空缓存重建另行验证；本轮没有真实账号、设备、OBS 或 TTS 连接。

### 空缓存 Linux 重建

把配套源码 ZIP 解压到新目录。本节仅针对 GNU 预览，不替代 MSVC。先安装上列系统工具，随后使用新的独立 Cargo 用户目录和目标目录：

```bash
mkdir ../dmv-empty-cargo
python3 scripts/restore-gnu-registry.py --vendor ../dmv-empty-cargo/vendor
cat > ../dmv-empty-cargo/config.toml <<TOML
[source.crates-io]
replace-with = "preview-archives"
[source.preview-archives]
directory = "$(realpath ../dmv-empty-cargo/vendor)"
[net]
offline = true
TOML
CARGO_HOME="$(realpath ../dmv-empty-cargo)" CARGO_TARGET_DIR="$(realpath ../dmv-empty-cargo)/target" \
  cargo +1.98.1 build --offline --locked --target x86_64-pc-windows-gnu --release \
  -p danmakuvoice-native -p danmakuvoice-doubao-auth-window
```

应从任一已安装 Rustup 的 PATH 启动，工具链已提前装好。目录如已存在，请另选空目录。已知不同工具链、路径和时间可能产生不同最终哈希；检查 PE、依赖和素材，不假定逐字节可复现。
