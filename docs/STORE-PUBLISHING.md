# Microsoft Store 发布

## 已保留的产品标识

- Store ID：`9P4DFD8HGN03`
- Package Name：`CurePirsm.334999D231AD4`
- Publisher：`CN=1049AC53-C23A-44DB-89F9-D37EC0C2B00A`
- PublisherDisplayName：`CurePrism`
- PFN：`CurePirsm.334999D231AD4_srm51y1gxbpqm`

以上值于 2026-10-07 重新核对 Partner Center Product Identity。显示名称 `CurePrism` 与固定包名中的 `CurePirsm` 拼写不同，不能据此修改包名、PFN 或 Publisher CN。

这些是公开包标识，不包含证件、私钥或登录凭据。源配置为 `packaging/store-identity.json`。应用版本 `M.m.p` 映射为 MSIX `(M+1).m.p.0`，例如 `0.2.2 → 1.2.2.0`；第四段留给商店，主版本始终非零且跨 `1.0.0` 仍保持递增。

## 构建与分发

`.github/workflows/windows-portable.yml` 保留原工作流文件名。原生提交由 `scripts/package-native-msix.ps1` 生成。流水线不签名、不安装、不自行推送版本或提交商店。

1. 在 `next/native-rust` 单独提交修复，保留 `main` 作为原版本。先等修复提交的 Windows 验证通过，再提交应用版本及中英文商店说明。
2. 使用干净提交、固定的 Windows x64 MSVC Rust 工具链和 Windows SDK。运行 fmt、严格 Clippy、Rust 回归、脚本和界面测试。预备完整 Cargo 锁定归档、经 SHA-256 核验的 FFmpeg 9.0.2 源码与两份许可、Microsoft.Web.WebView2 1.0.3800.47 的原始 NuGet 包。获取命令及固定哈希见工作流。
3. `package-source.ps1 -NativePreview -RequireCleanCheckout` 归档对应提交。`test-offline-rebuild.ps1` 在空 Cargo 缓存及独立目标目录使用源码包离线构建，并检查主程序依赖、字体、图标、解码器和独立授权 DLL。此处的 `NativePreview` 是普通原生构建目标，未启用任何测试功能。
4. `package_native_msix.py` 核对来源，收集 EXE、授权 DLL、FFmpeg、资源和许可。MakeAppx 做语义验证，重新生成文件清单，逐项比对包内文件并拒绝多余内容。完整材料见 [RELEASE-LICENSE-AUDIT.md](RELEASE-LICENSE-AUDIT.md)。
5. 正式提交前校验 `submission.json`、`SHA256SUMS.txt`、包身份及版本递增。发布版本标签 `store-v<包版本>` 和唯一下载附件 `DanmakuVoice-source.zip`，核对公开附件的 SHA-256 与包内 `SOURCE-AVAILABILITY.txt`。未签名 MSIX 和 EXE 不作为公开安装包。
6. 向现有条目 `9P4DFD8HGN03` 提交 `DanmakuVoice-store-submission.msix`，保留定价、市场和原应用身份。本次直接申请全量更新。分别记录已提交、审核中、已发布及实际安装验收状态。

在已准备好锁定材料的 Windows 环境中运行以下 PowerShell 7 命令。`C:\dv\materials` 包含 `ffmpeg-9.0.2.tar.xz`、`COPYING.LGPLv2.1`、`LICENSE.md` 和上面的 SDK 原包。输出与工作目录必须尚不存在。

```powershell
$version = python -c "import tomllib; print(tomllib.load(open('Cargo.toml','rb'))['workspace']['package']['version'])"
./scripts/package-native-msix.ps1 -Commit (git rev-parse HEAD) -Version $version -FfmpegDirectory C:\dv\materials -WebView2Sdk C:\dv\materials\webview2-sdk.nupkg -WorkDirectory C:\dv\work -OutputDirectory C:\dv\out
```

旧版同版本号的修复验证必须加 `-ValidationOnly`。这只会生成 `DanmakuVoice-validation-only.msix`，不可提交。商店版不接受便携档案或测试命令行参数。

## 安装后的行为

通过 Windows API 获取真实包身份，直接调用包根目录的 `ffmpeg.exe`。缺失／损坏报 `DV-C09`，不回退到 AppData 解包版本。MSIX 的包信任不应扩展解释为任意缓存中的独立 EXE 也已签名。

商店版由 Microsoft Store 管理更新。开机启动复用 `DanmakuVoiceStartup`，新安装默认关闭，旧安装按系统状态显示。商店版核对应用包族并打开原档案，不导入其他副本的凭据。主窗和透明窗不加载 WebView2。按需打开官方网页登录窗口才使用独立授权 DLL。

默认逻辑数据目录由系统 Known Folder API 定位至当前用户的 `AppData\Local\DanmakuVoice`；商店版沿用已通过 1.3.0.0 的 Windows 默认文件和注册表虚拟化，不声明 `unvirtualizedResources` 或任何虚拟化排除。商店版与便携版不承诺共用物理数据库，卸载后配置可能被系统删除；普通配置导出不是完整备份。升级保持产品身份不变，不自动覆盖旧副本或导入凭据。发布前核对实际 MSIX 清单，并区分隔离数据回归与真实签名商店升级验收。依据 [Microsoft 的文件虚拟化说明](https://learn.microsoft.com/en-us/windows/msix/desktop/flexible-virtualization)，Known Folder 返回逻辑路径不等于关闭 I/O 虚拟化。

## 商店资料与提交前验收

- 免费应用，类别建议“实用工具与工具”；无应用内购买、无广告。
- 隐私说明使用本仓库 `docs/PRIVACY.md`，在 Partner Center 可直接填写完整文本；若使用公开链接，发布前确认链接确实可访问。
- 年龄评级按实际功能填写：显示第三方直播用户内容，不能仅因工具本身无预置成人内容就忽略用户内容。
- `runFullTrust` 用于桌面窗口、系统音频播放、本地文件选择及用户指定的本地 TTS 子进程；不要求管理员权限。
- 商店截图必须来自真实应用，不包含账号、Cookie、私人目录等资料。
- 上架前检查公开发布者、支持联系方式及法律信息字段，遵守“不公开真实姓名”的用户要求；需要公开私人身份时停止确认。
- 必须验证实际商店签名包在 SAC 开启的 Windows 上安装、启动、FFmpeg 播放、更新和开机启动。MakeAppx 成功、自签测试或离线单元测试不代表这些验收已完成。

参考：Microsoft 的 MSIX 手动打包、MakeAppx、StartupTask 和商店发布文档。

## 截图维护

截图应反映待提交构建的水月主界面、设置抽屉、初次设置及晨雾／夜幕两套主题；旧控制坞、旧设置页或旧引导图片不能代表新版本。商店截图与说明文字不出现豆包、哔哩哔哩（含 B站、Bilibili、Doubao），见 [STORE-LISTING.md](STORE-LISTING.md)。来源、构建及脱敏范围记在唯一的 [PROGRESS.md](../PROGRESS.md)，不把生成目录下的旧素材当成持续有效的证据。

`node scripts/render-store-screenshots.cjs`（需要时设置 `NODE_PATH` 指向全局 Playwright）生成商店图和 README 图片，并检查每张图里没有上述名称。`node scripts/test-ui-emotes-alias.cjs --capture-store --output <临时目录>` 可生成另一组离线页面对照。该模式使用虚构用户名、房间及聊天，不登录、不合成、不上传，连接状态为未连接；它不能证明原生 WebView2、真实直播或商店签名包。实际商店截图与动画验收仍需对应构建运行时留存，不能由静态页面图替代。
