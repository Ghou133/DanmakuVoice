# DanmakuVoice · Windows x64 内部试用

## 开始使用

1. 将便携 ZIP 完整解压到一个新的可写目录，保留 EXE 和同级的授权 DLL。不要在 ZIP 内双击，不要覆盖旧版目录。
2. 双击 `DanmakuVoice-native-preview.exe`。可跳过登录进入湖面。设置在右上角的齿轮里。首次使用没有声音预设时，先到「声音」添加。试听和设为默认分开操作。
3. 普通档案保存在程序旁的 `DanmakuVoice-native-internal`。若旧版正在运行，请先退出。保留原目录里的数据库和日志文件。首次建档会尝试沿用旧版的房间、播报规则、声音预设、词典、音效、外观及叠加层设置。两份旧档案同时存在时，可选桌面版或商店版。账号要重新登录，密钥和密码要重新填写。原来的档案不会更动。
4. 此前遇到 `DV-M01` 时，直接从修复版的新解压目录启动即可。正常遗留的 SQLite 日志会一起读取，无需手动处理。若仍有提示，请按[错误码](ERROR-CODES.md)处理后点「重新读取」。只有确定放弃本目录的自动迁移时才点「使用空白档案」。已有新档案或主动清空后不会再次迁移。如需一份全新的独立测试档案，可在程序目录用 PowerShell 运行 `& .\DanmakuVoice-native-preview.exe --account-profile (New-Item -ItemType Directory -Path ".\独立测试" -ErrorAction Stop).FullName`，使用新目录名。
5. 主窗、设置和原生透明窗都由桌面程序绘制。部分官方网页登录按需使用单独的 WebView2 授权窗口。关闭窗口不会把已经打开的官方网页当作登录成功。

## 只给观众看弹幕

打开「设置 → OBS 叠加层」。上方的画面是预览。透明窗、本机 OBS 连接、网页来源有各自的状态。

- 先不连接 OBS 时，点「透明窗」这一行或右侧开关。它移到桌面范围外，主播可以在设置里看预览。关掉设置不会停止输出。每次重启应用后都需要重新开启。
- 初次使用一键添加时，在本机 OBS 启用 WebSocket 服务。回到应用的「OBS 设置」，填写本机端口和密码并保存，确认已连接。只做连接测试和保存配置是两件事。
- 在 OBS 核对当前节目场景。点「一键添加到 OBS」，确认回执中的场景名和 OBS 画面。若已有同名来源，先核对类型和目标。重复添加相同来源可能重新显示原来隐藏的图层。工作室模式请留意节目和预览场景的区别。
- 也可以不配置连接，只开启透明窗，在 OBS 添加「窗口采集」，选择 `DanmakuVoice · Overlay`，采集方式选 Windows 10（1903 及以上）。只按标题匹配，关闭光标与音频采集。如果找不到目标，先确认本次已经开启、窗口采集可用。
- 透明窗开启后，在「画面与网页来源」底部点「预览弹幕」或「预览醒目留言」，核对透明边缘、文字、阴影和昵称。最小化主窗和收入托盘后分别看一次。关闭透明窗不会删除 OBS 场景中的来源。
- 已用网页来源的场景，可在「OBS 叠加层 → 画面与网页来源」继续管理地址和开关。新档案默认关闭。原生一键添加不会启动网页服务。更换来源时，先在 OBS 隐藏旧图层，以免看见两份弹幕。

实际 OBS 采集、真实账号、线上语音、声卡和游戏需要在获授权的机器上单独确认。无须登录即可查看引导、设置与透明窗。不要把包含本机配置的试用目录回传或转发。

## 离线重建

源代码 ZIP 包含锁定的依赖归档、资源、解码器及其对应材料。操作系统、开发工具和 WebView2 运行时不在 ZIP 内。准备 Windows x64、PowerShell 7.4 或更高、Visual Studio C++ Build Tools、Windows SDK 和 `rust-toolchain.toml` 对应的 x64 MSVC 工具链。归档复核脚本还需要 Python 3.11 或以上。

1. 先对照交付清单核对两份 ZIP 的 SHA-256。选择新的短路径，完整解压源码，在含 `Cargo.toml`、`SOURCE-COMMIT.txt` 的目录打开 PowerShell。
2. 以下命令只使用新的临时目录和随包依赖。每次运行会输出不同的路径，编译需要足够的临时空间。构建期间不需要联网。

```powershell
$work = Join-Path ([IO.Path]::GetTempPath()) ("dv-" + [guid]::NewGuid().ToString("N").Substring(0,8))
New-Item -ItemType Directory -Path $work | Out-Null
$env:CARGO_HOME = Join-Path $work "cargo"
$env:CARGO_TARGET_DIR = Join-Path $work "target"
$env:CARGO_NET_OFFLINE = "true"
$env:RUSTUP_AUTO_INSTALL = "0"
$env:TEMP = $env:TMP = $work
$package = Join-Path $work "preview"
pwsh -NoProfile -File .\scripts\build-from-source.ps1 -NativePreview -OutputDirectory $package
if ($LASTEXITCODE) { throw "Build failed" }
Get-FileHash -Algorithm SHA256 "$package\*.exe","$package\*.dll"
$package
```

3. 在新输出目录运行普通 EXE。启动后跳过登录，入口应与便携版相同。更换编译器、链接器或 SDK 可能导致文件散列变化。独立复核用 `scripts/native-window/test-offline-rebuild.ps1`，它接收源码 ZIP、完整提交号、新的输出目录和可选的便携 ZIP，并独立报告重建和逐文件比较结果。

更详细的说明可查阅[采集窗](NATIVE-CAPTURE-WINDOW.md)、[设置任务](NATIVE-SETTINGS-TASKS.md)、[性能记录](NATIVE-PERFORMANCE.md)和[本地验收](NATIVE-RELEASE-GATES.md)。内部包未签名，不会更新已安装版本。
