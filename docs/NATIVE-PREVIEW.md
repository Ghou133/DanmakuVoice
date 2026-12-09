# Windows 原生开发预览

这是并行开发件，不是 Microsoft Store RC，不是既有产品的升级。普通预览和模拟 QA 不访问日常档案、不启动真实平台登录、直播或 TTS，也不会导入凭据。另有下文的非默认联网登录试用，必须单独构建、由用户主动开始。原版程序、Store 安装和本地 `main` 保持原样。

## 运行本地预览

在 PowerShell 7 中：

```powershell
& '.../DanmakuVoice-native-preview.exe' --offline-engine
```

这会打开一个独立、禁网且正常关闭后清理的临时档案，在原生窗口体验已经接入的设置、声音状态、引导、历史读取及词典编辑。关闭后，预览中的设置不留到下一次，也不影响原版。可用 `--day` / `--night` 比较主题，`--deep` 进入历史视图；`--tray` 是仅限预览的临时托盘，不写 Windows 开机启动。一次性窗口测试用 `--offline-engine --smoke`。虚构朗读截图专用 fixture 仅在另外编译的 QA 功能中存在，不是实际账号或音频。

预览有局部实现，尤其不把“界面按钮出现”当作功能验收。普通预览尚未接入真实扫码、自动连房间、服务提供商管理、现场开播/下播/发弹幕/管理、完整 OBS 与原版全部交互。详见 [功能矩阵](native-feature-matrix.md)。

## 首版试用：单独的 QA 验证

普通预览不识别 QA 参数。只有元数据中 `qaFixtures: true` 且有 `qaCoreFlowRun` 的本机测试件才使用以下入口；不要把它当作可上架的产品包：

```powershell
& '.../DanmakuVoice-native-preview.exe' --qa-core-flow
```

1. 从没有历史记录的模拟身份开始，按向导依次确认；扫码图只用于走界面流程，不用手机扫码，不输入账户资料。
2. 核验通过后，检查模拟直播间显示一条合成弹幕及对应的内存 PCM 完成状态。它证明这条消息经过规则和调度后生成了经核对的数字音频，不代表真实语音合成或扬声器播放。独立 `--synthetic-feed` 仍只用于弹幕与历史，不走播报。
3. 退出模拟账号，确认旧弹幕和内存音频状态立即撤下；重新确认后只能看到新一轮的状态。延迟响应与旧会话隔离以离屏回归为准，不用靠手速验证。
4. 日夜、最小窗体和缩放以窗口实测为准。记录可用的布局或退出问题，不把 QA 通过算成真实登录、语音服务、声卡、升级或商店安装验收。

### 单独验证主窗的扫码控制器接线

只有包含 `qaControllerLoginRun` 的 QA 构建支持独立入口 `--qa-controller-login`。在同一个原生主窗中，先开始模拟登录，再点击模拟扫码，然后选择确认并取得测试房间，或确认但不取得房间。没有可扫二维码，不使用真实账号，也不连直播间；普通离线预览启动行为不变。重开模拟登录并取消时，不能继续显示上次验证的房间。

当前开发分支中，只有本轮模拟确认拿到测试房间才会启动一条合成弹幕，归档后检查与该条弹幕精确匹配的内存 PCM 回执。仅确认账号（无房）、取消、撤销房间授权和关窗都不得沿用旧历史或音频状态；重新确认同一个模拟房间也会建立全新的合成会话。不会打开声卡，也不会调用真实账号、在线播放、直播间或 OBS。原有 `--qa-core-flow` 保留为独立引擎验证入口，不能与此入口或普通引擎、托盘、截图混用。

### 本机模拟登录与离线接收（仅 QA）

这是单独的 `--qa-controller-receive` 入口。只在本机 QA 测试件的 `preview.json` 明示 `qaFixtures: true` 和 `qaControllerReceiveRun` 时使用。若需从源码准备测试件，在有本地依赖缓存的干净提交上运行 `scripts/build-native-preview.ps1 -QaFixtures -OutputDirectory <新目录>`。可在运行程序之前，从仓库根目录静态核对暂存目录：

```powershell
pwsh -NoProfile -File scripts/test-native-controller-receive-package.ps1 -PackageDirectory 'E:\path\to\staged-preview'
& 'E:\path\to\staged-preview\DanmakuVoice-native-preview.exe' --qa-controller-receive
```

第一条命令只读取 `preview.json` 和对应 EXE，核对入口元数据、长度、SHA-256、x64 GUI PE 和普通/延迟导入表中的依赖名，不启动程序；如需保存报告，添加 `-OutputJson <新文件>`。常规预览用 `-ExpectedMode Plain` 核对。结果不证明 Windows 实际加载行为、窗口行为、平台接入或 Store 验收。第二条只在需要亲自操作窗口时运行，不与其他 QA、真实登录、设置、托盘、截图或普通引擎模式混用。

1. 开始模拟登录、模拟扫码，再确认并取得测试房间。连接后本轮归档应为空；选择确认但不取得房间，应始终没有接收和历史。
2. 点「注入一组测试弹幕」，这一组固定包含弹幕、礼物、醒目留言、上舰和入场各一条。预期归档 5 条。
3. 点「模拟断开」，预期原有 5 条保留，无新条目，也不会自动连接真实平台。点「模拟重连」，同一会话新增一条，预期归档共 6 条，不重放旧消息。
4. 撤销测试房间授权，或开始下一轮测试登录，旧归档应立即消失；即使本次再次得到相同模拟房号，也应从空的归档开始。

这个入口只验证合成传输、真实引擎的展示路径及内存归档。没有可扫描二维码、真实账号、平台连接、播报、声卡或 OBS；不会读取旧用户资料。与验证内存 PCM 的 `--qa-controller-login` 和 `--qa-core-flow` 分开记录结果。

### 单独的联网登录试用（非默认、待人工核验）

这是本机临时测试件，不是升级或发行包。它使用非默认 `native-login-trial` 特性，与普通离线预览和 `-QaFixtures` 模拟 QA 分开构建、分目录存放，不得组合。保留已有测试包。在有本地依赖缓存的 Windows 干净提交上，从仓库根目录准备：

```powershell
$trial = 'E:\path\to\new-login-trial'
pwsh -NoProfile -File scripts/build-native-preview.ps1 -NativeLoginTrial -OutputDirectory $trial
pwsh -NoProfile -File scripts/test-native-controller-receive-package.ps1 -PackageDirectory $trial -ExpectedMode Trial
```

启动前核对 `preview.json`：`qaFixtures: false`，`nativeLoginTrialRun` 为 `DanmakuVoice-native-preview.exe --native-login-trial`，存在 `nativeLoginTrialBoundary`，没有 QA 入口或对应的边界元数据。静态检查只读这些包文件并核对二进制，不启动程序，不联网，也不证明扫码、系统加载或房间核验已经通过。普通离线预览与模拟 QA 不使用这个指令，入口及边界不变。

**仅由本人操作以下联网步骤**，不自动运行：

```powershell
& (Join-Path $trial 'DanmakuVoice-native-preview.exe') --native-login-trial
```

1. 初始状态为「准备就绪，尚未开始。」没有二维码。入口自身在点击「开始哔哩哔哩登录」前不发起网络请求，也不创建本次登录档案。若只验启动或不打算连接，直接关窗即可。
2. 本人明确要测试时，点击「开始哔哩哔哩登录」。第一次开始才会创建此窗口的临时档案、请求 B 站登录二维码。同一窗口重试会换一张新票据，但不会清除此档案中已保存的账号；要从空档案重试，先关窗再打开。只用哔哩哔哩官方手机应用扫描，由本人在手机上确认；不向协作者提供凭据。可先按「取消本次登录」检查二维码撤下，再重新开始；若提示二维码已隐藏而结果未决，可等待本次状态，或先取消再试。若界面提示二维码显示不完整，扩大窗口，不截屏传给手机。
3. 「账号已保存到本次试用档案，正在核验本人房间。」只是账号已经保存，不表示找到房间。此时「取消房间核验」只停止查找，不撤销已保存的账号。若显示「账号已保留在试用档案中，房间未核验。」，按提示记下未找到、查找失败、超时或取消，不当作登录失效。只有「已核验本人房间，尚未接入直播弹幕。」才算房间核验成功；它也不代表已连接接收。
4. 正常关窗结束。程序清理此轮本机临时档案；若有清理报错，只记录脱敏状态。关闭和本机清理不等于服务端注销。不打开、复制或上传临时档案。

这个入口只做登录及本人房间核验，不读取旧用户资料、不接收直播弹幕、不调用 TTS 或音频设备、不使用 OBS。没有应用内截图和复制二维码功能；也不要用系统截图、录屏或剪贴板留存二维码。验收只记构建/哈希、状态与取消或清理结果，不把二维码、票据 URL、账号或房间标识、Cookie、凭据、会话文件或原始私密日志放进证据。测试件只供本机使用，不发布、不签名、不上传或提交商店审核。

当前证据仅覆盖框架、离屏控件、后台状态和清理边界，不能替代真实扫码、手机验码或 Windows 窗口验收。

### 只看接收的独立试用（非默认，真实手验待本人）

这个模式允许由本人登录后、再明确开始接收。Windows 构建用 `scripts/build-native-preview.ps1 -NativeReceiveTrial -OutputDirectory <新目录>`；静态检查用 `scripts/test-native-controller-receive-package.ps1 -ExpectedMode PrivateReceive -PackageDirectory <该目录>`。仅在元数据列出 `nativeReceiveTrialRun` 的配套包中使用。启动命令只有一个参数，不能与其他模式混用：

```powershell
& '<测试件目录>\DanmakuVoice-native-preview.exe' --native-receive-trial
```

打开空白窗口不会联网，不碰现有资料。只有本人主动开始才能发起扫码；用官方手机端完成确认。核验本人房间后仍不会自动接收；只有再点「开始接收」才连接本人直播间。只看最近历史，停止时清除界面结果并结束后台任务；新核验不能沿用旧归档。当前试用最多保留 4096 条本次有效事件，达到上限停止接收。退出后清理独立临时资料，不表示服务端注销。

不会发弹幕、播报、启用声卡或 OBS。自动验收只用合成授权、注入接收和离屏控件，不把它当成已完成真实平台验收。不要回传二维码、会话、账号和房间标识；只需反馈停在哪个阶段。

接收试用使用湖面主窗。本人核验房间并主动开始接收后，水面显示最近一条，点击“查看湖底历史”可按每页 64 条查看更早消息，或返回最新页。翻页时，水面仍跟随当前消息。列表获得键盘焦点后可用 Home、End、Page Up 和 Page Down。停止或重新核验房间会撤下旧会话内容。

## 重建与回退

- 有本地仓库和锁定版本生态缓存时，从干净的预览提交运行 `pwsh -File scripts/build-native-preview.ps1 -OutputDirectory <新的目录>`。脚本仅本地构建，输出同源码提交与二进制哈希；独立 [发行验收](NATIVE-RELEASE-GATES.md) 仍然适用。
- 如只有配对的本地源码 ZIP，先 `pwsh -File scripts/build-from-source.ps1 -VerifyOnly`，然后用 `-NativePreview` 选择原生目标。`-NativeReceiveTrial` 重建带接收试用入口的配置；省略这两个开关时编译旧宿主。
- 回退开发预览只需关闭它，原有产品继续运行，绝不在生产配置路径上切换。正式升级计划必须在包身份不变、用户确认、备份可恢复、旧凭据不会被明文写出、数据兼容和真实 Store 签名升级全部确认后才启用。没有获准前不做签名、发布、安装覆盖或远程 PR。
- 实测和不能外推的边界见 [性能证据](NATIVE-PERFORMANCE.md)；不能把原型的资源数字许诺给未验收的全功能版本。
