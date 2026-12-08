# Windows 原生开发预览

这是并行开发件，不是 Microsoft Store RC，不是既有产品的升级。它不访问日常档案，不启动在线登录/直播/TTS，也不会导入凭据。原版程序、Store 安装和本地 `main` 保持原样。

## 运行本地预览

在 PowerShell 7 中：

```powershell
& '.../DanmakuVoice-native-preview.exe' --offline-engine
```

这会打开一个独立、禁网且正常关闭后清理的临时档案，在原生窗口体验已经接入的设置、声音状态、引导、历史读取及词典编辑。关闭后，预览中的设置不留到下一次，也不影响原版。可用 `--day` / `--night` 比较主题，`--deep` 进入历史视图；`--tray` 是仅限预览的临时托盘，不写 Windows 开机启动。一次性窗口测试用 `--offline-engine --smoke`。虚构朗读截图专用 fixture 仅在另外编译的 QA 功能中存在，不是实际账号或音频。

预览有局部实现，尤其不把“界面按钮出现”当作功能验收。尚未切换原生版的真实扫码、自动连房间、服务提供商管理、现场开播/下播/发弹幕/管理、完整 OBS 与原版全部交互。详见 [功能矩阵](native-feature-matrix.md)。

## 重建与回退

- 有本地仓库和锁定版本生态缓存时，从干净的预览提交运行 `pwsh -File scripts/build-native-preview.ps1 -OutputDirectory <新的目录>`。脚本仅本地构建，输出同源码提交与二进制哈希；独立 [发行验收](NATIVE-RELEASE-GATES.md) 仍然适用。
- 如只有配对的本地源码 ZIP，先 `pwsh -File scripts/build-from-source.ps1 -VerifyOnly`，然后用 `-NativePreview` 选择原生目标。未指定 `-NativePreview` 仍编译旧宿主。
- 回退开发预览只需关闭它，原有产品继续运行，绝不在生产配置路径上切换。正式升级计划必须在包身份不变、用户确认、备份可恢复、旧凭据不会被明文写出、数据兼容和真实 Store 签名升级全部确认后才启用。没有获准前不做签名、发布、安装覆盖或远程 PR。
- 实测和不能外推的边界见 [性能证据](NATIVE-PERFORMANCE.md)；不能把原型的资源数字许诺给未验收的全功能版本。
