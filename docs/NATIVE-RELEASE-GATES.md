# 原生候选的本地验收门槛

本页只适用于独立开发分支。旧程序仍可对照使用；未验证的候选不能替换已安装程序。
这里的命令不推送、不发布、不需要账号。测试台使用新建的空目录和合成数据。

## 空白截图和动画帧检查

在本机曾遇到 PrintWindow 返回成功且主窗可操作，但系统采集的硬件加速窗口只有空白像素。便携验收脚本会在每个测试程序退出后核对本次产生的可见主窗截图和动画序列。保留原 PNG、窗口状态和操作。独立透明窗的 WGC 颜色、透明度与内容验收另算。

- `actionsOk` 表示窗口动作、进程退出和普通入口隔离检查通过。此时仍可能有无效图片。
- `images` 和 `frames` 是检查过的主窗页面和连续帧数量。`blank` 会逐个列出没有可辨内容的文件。可见图片缺失、序列编号缺失或画面只有边框等情况都会使对应项目失败。结果中的 `full` 只在全部项目均通过时为真。
- `scripts/native-window/test-image-evidence.ps1 -OutputDirectory <新的临时目录>` 只生成测试图，覆盖纯黑、只有边框、缺帧、隐藏窗口和有效内容。像素抽查只是拦截空图，仍要人工或用逐页图像对照复核布局与动效。

## Windows x64 内部试用包 0.3.8 · 78301ba

源码提交为 `78301bacf3aa7247743390bef016981b7ef9e7e3`。产物及本节所引日志均在 `E:/AITTS/DanmakuVoice-next-evidence/resume-20261210-022916/x64-78301ba`。解压 Windows ZIP 后运行 `启动弹幕语音.cmd` 可进入普通主窗，运行 `使用独立配置.cmd` 可离线试用。交付物为本地、未签名的便携包。后续进度及验收文档提交与该源码提交分开记录。

| 文件 | SHA-256 |
| --- | --- |
| DanmakuVoice-native-78301ba-win-x64.zip | `eebb5d32ff50bf7960e27cf782c68e5b16d748ccb78c0b7df7ea86e874314c11` |
| DanmakuVoice-78301ba-source.zip | `ab50595cd2d33959493c5fa0e8f88c3266ade726635c760c6efd2bd29c29e9e7` |
| preview/DanmakuVoice-native-preview.exe | `0335b6dcdf4257e5d8d857de0ec30a5f919f6e6e994310ad9fb8dcb8fe675a72` |
| preview/danmakuvoice_doubao_auth_window.dll | `a5357d4471293951fd4999049dc31f74baefdcc62b1b449d41ba8f67d1bcd5b6` |
| rebuilt-preview/DanmakuVoice-native-preview.exe | `af7ba168030df33b668a00ce651493035b66ad44b8f4e69567eeb6da195cea11` |
| rebuilt-preview/danmakuvoice_doubao_auth_window.dll | `c1cba29d5f2e43682a5d41f246a498605992f5161262d64e8219c4cd477bb624` |

源码 ZIP 已逐项核对 440 个 Git 文件、680 个锁定 crate 归档、3 份 FFmpeg 源码材料及 17 份固定许可补件。Windows 包解压出的全部六个文件与原试用目录相符。完整摘要见 `SHA256SUMS.txt`、`zip-contents.json` 和 `package/source.log`。

在配置了 Windows MSVC 和相应 Rust 工具链的机器上，解压源码 ZIP，进入解出的项目根目录，在 PowerShell 7 运行下列命令，输出目录应当尚未创建。本次使用空 Cargo 缓存和独立构建目录完成了离线重建。两套 EXE 和 DLL 的字节哈希不同，均通过 x64 PE、嵌入素材及 DLL 导出检查。

```powershell
.\scripts\build-from-source.ps1 -NativePreview -OutputDirectory .\preview
```

| 在该提交实际运行的范围 | 通过 | 失败 | 忽略 |
| --- | ---: | ---: | ---: |
| 17 组安全隔离回归，含普通原生窗口混合套件 | 524 | 0 | 5 |
| Cargo 工作区统一功能配置 | 991 | 0 | 14 |
| 七个 Cargo 包各自的功能配置 | 982 | 0 | 14 |
| Release TTS、实际 FFmpeg 解码和内存音频 | 30 | 0 | 0 |
| 桌面 JavaScript 回归 | 208 | 0 | 0 |
| 八个 Python 交付检查模块，各自独立进程 | 63 | 0 | 0 |

各行覆盖范围有重叠。原生混合套件的 274 项通过、2 项忽略已计入第一行。格式检查、工作区及原生混合配置的严格 Clippy 均通过。以前报 Win32 1314 的四项路径测试在本次完整工作区日志中均为 `ok`，此前的失败日志仍保留。可从 `verification.json`、`regression/safe/result.json`、`regression/workspace.log`、`regression/per-package/manifest.json` 核对用例和配置。

另一次把八个 Python 模块放在单进程执行时，后序临时 Git 仓库缺少 `GIT_CONFIG_VALUE_0`，63 项中有 19 项设置错误。原日志在 `static/contracts-final.log`；表中独立进程的八份完整日志在 `static/contracts-isolated/`。更早的一次模拟开播台检查在设置代理前中止，未使用真实凭据，该次无网络流量记录可供核验。

原包、重建包各用两个空档案，从取消引导、首次进入、重开到再次打开引导，共 16 次隔离启动，逐次检查窗口、进程退出和 SQLite。普通湖面两次采样分别加载 85、84 个模块，均未看到 WebView2、豆包授权 DLL 或直接子进程。豆包官方网页登录保留按需加载的授权组件。启动和采样记录见 `launch/isolated.log` 与 `load-audit/ordinary/`。

OBS 浏览器源的生产 HTML 和五份字体与旧版相同。1920×1080 透明帧的八个采样点中，本次与旧版七对逐像素相同，普通动态落地帧相差 163 个像素。本版重复采样五对完全相同，其余三对各差 2 个像素。详见 `capture-QWB7Bt/pixels.json`。OBS CEF 中的画质、整机内存和 GPU 占用需使用实际 OBS 配置与显卡测量。事件去重的同机合成 Release 对照另见[性能记录](NATIVE-PERFORMANCE.md)。

主窗 Windows 普通依赖图的 223 项通过检查。发行材料门槛仍有缺口：主窗 254 项材料中 15 项需补相应版本的许可原文，授权 DLL 的 191 项材料中还有微软 WebView2 Loader SDK 分发依据待核。两项审计均如实记录为 `blocked`，见 `static/main-materials.json` 与 `static/auth-materials.json`。真实账号、直播、TTS、声卡、系统输入法候选窗、跨屏 DPI、读屏和安装身份需另行验收。分工与前置条件见[开发队列](NATIVE-REFACTOR.md)。

## 空配置 Windows x64 内部试用包 4ecd56c

源码提交为 `4ecd56cfab8566a7670d0ed617cd1202ddfdca63`。以下文件均位于 `E:/AITTS/DanmakuVoice-next-evidence/roll-20261210-010922/trial-x64`。解压 Windows 包后运行 `启动弹幕语音.cmd`。普通主窗使用 Rust/GPU，豆包网页登录由用户主动打开时才加载独立组件。

| 文件 | SHA-256 |
| --- | --- |
| DanmakuVoice-native-4ecd56c-win-x64.zip | cde20de58c3026a173566328b2d682c190b8a0b282d4913a107fb58d822f3df3 |
| preview/DanmakuVoice-native-preview.exe | f74b97210aeaacd618463f8e0b11cf108febef567489805b17e59bf2125ba2fb |
| preview/danmakuvoice_doubao_auth_window.dll | 1ca37a92e5135337ca35843f3d6ef4071d5b3c099d3632baee0b6a9f68a885ef |
| DanmakuVoice-4ecd56c-source.zip | f367d38d0c5b64fe5cc4ec11c0a68f343cf8c8c91ee9bcdb0fb41deacc0f810a |

源码核查覆盖 429 个 Git 文件、680 份锁定依赖归档、3 份 FFmpeg 材料及 17 份固定许可补充件。空 Cargo 缓存离线重建得到的 EXE 和授权 DLL 均通过 x64 PE 检查。重建的二进制哈希与原构建有差异，完整摘要和导入、导出信息保存在 `pe.json`。两套程序分别通过素材核查及四次临时档案启动，见 `delivery.json`。

| 实际运行范围 | 通过 | 失败 | 忽略 |
| --- | ---: | ---: | ---: |
| 17 组安全隔离回归 | 490 | 0 | 5 |
| 全工作区统一 Cargo 回归 | 971 | 0 | 14 |
| 逐包 Cargo 回归 | 962 | 0 | 14 |
| Release TTS 解码和内存音频回归 | 30 | 0 | 0 |
| 桌面 JavaScript 回归 | 208 | 0 | 0 |

统一回归和逐包回归包含重复用例，分别计数。`fmt`、全工作区及混合功能严格 Clippy 均通过。主窗普通依赖图核对了 222 项。发行许可门槛仍有缺项：主窗材料清单的 253 个包中，15 个缺少已核实版本的上游许可原文；独立授权 DLL 清单的 191 个包中，WebView2 Loader SDK 缺少分发材料。原始结果见 `main-materials.json` 和 `auth-materials.json`。

外部验收需要本人提供对应环境：真实账号与直播间用于平台权限、收发及重连；授权音源和声卡用于听感与设备切换；OBS 浏览器源用于合成画面与性能；Windows 中文输入法、混合 DPI 显示器和实际安装身份用于系统交互验收。

## 702d2a4 整合回归与发行材料

证据根目录为 E:/AITTS/DanmakuVoice-next-evidence/roll-20261210-010922。union8/safe/result.json 验证干净源码、17 个离线套件、486 项通过、0 项失败和 5 项忽略；union8/mixed2.log 的严格 Clippy 通过。union7/workspace/manifest.json 和各包日志归属于 f75e686，955 项通过、0 项失败、14 项忽略。原先出现 Win32 1314 的用例仍保留原断言和旧日志。

7981ee8 将按需加载的豆包授权组件单独列入发行材料审计。c7228a7 一代主窗的材料核验仍缺 15 份确切版本的上游许可原文；授权 DLL 的 WebView2 Loader SDK 分发材料另缺 1 份。请在最终源码的依赖集上重跑清单。实机授权、真实安装身份、系统 IME、真实音频与 OBS 场景各自保留单独验收记录。

## 豆包独立授权组件内部构建 c7228a7

证据根目录为 `E:/AITTS/DanmakuVoice-next-evidence/roll-20261210-010922/package`。两次本地构建都来自干净提交 `c7228a701c03394ec9acb034622abb9267931ca7`。普通主窗只在用户主动选择网页登录时加载同目录的授权 DLL。此构建早于观众卡 @ 接线。

| 文件 | SHA-256 |
| --- | --- |
| preview/DanmakuVoice-native-preview.exe | 3521112b2838dba1a423d1e8ff045788c443fd69a184bac2ba5f98fafabe528a |
| preview/danmakuvoice_doubao_auth_window.dll | 7a36dd7cb4c4e9e827020dfc1b570f03e6920c63368b48662cf46d4206fc3d8b |
| DanmakuVoice-c7228a7-source.zip | 2898e20516c2707e93eb05274e10958a8f080e1a31c4409c67a6cb5d6a3f0a29 |
| 空 Cargo 缓存重建 EXE | d1e31d7fddcd064776157663b8b30d5c0af88eefa6c4443056eec46ab9dbacb9 |
| 空 Cargo 缓存重建授权 DLL | 6d3627bc7e69dcf6a9092d837a2558c0fa048726070643b9e61be3fe6d13dfe3 |

源码核查覆盖 420 个 Git 文件、677 份锁定的依赖归档、3 份 FFmpeg 材料及 17 份固定许可补充件。两次构建退出码均为 0。可从源码重建，二进制哈希有所不同。PE、隔离启动和授权窗外部验收分别取证。

## 账号退出和开播台内部构建 203b3d1

证据根目录为 `E:/AITTS/DanmakuVoice-next-evidence/native-console-integration-1ef7f4f`。两次构建均使用干净提交 `203b3d141f018892de84a19da22b30544af5a859` 的源码。

| 产物 | 证据根目录下的路径 | SHA-256 |
| --- | --- | --- |
| Windows x64 内部 Release | `preview/DanmakuVoice-native-preview.exe` | `254cbb23366cad61aa47fb36caff20040cda1a576e701c40184a1d5ae1a49380` |
| 对应源码 | `DanmakuVoice-native-203b3d1-source.zip` | `517468084eb539ccdf6bfc394c1b839c2de55f30cae00b875ec831cdfc3e0db5` |
| 空 Cargo 缓存离线重建 | `rebuild/target/x86_64-pc-windows-msvc/release/danmakuvoice-native.exe` | `b939690f9424757bfef854d47c560e0b32f932c4d6b065362bdf7a97f0f7e680` |

普通件 PE 检查通过。两份 EXE 均已核对嵌入素材、无参数首帧及引擎就绪，分别以 7 种账号档案和 5 种离线档案启动，均正常退出。Windows 普通依赖图 217 项，许可库存 248 项，15 项缺材料。fmt、全仓严格 Clippy 和组合特性严格 Clippy 通过。隔离脚本 409 通过、0 失败、5 忽略；模拟开播台控制器另测 3 通过。全仓 924 通过、4 失败、14 忽略，四项失败均为 Win32 1314。真实平台验证、OBS、推流、TTS 与声卡另行授权。

## 原生观众列表内部构建 6f7c553

同一干净提交 `6f7c5537e7f241cfce393420746dd22e564c288c` 的证据根目录为 `E:/AITTS/DanmakuVoice-next-evidence/native-audience-gate`。

| 产物 | 证据根目录下的路径 | SHA-256 |
| --- | --- | --- |
| Windows x64 内部 Release | `preview/DanmakuVoice-native-preview.exe` | `2171fcd902258c4170082d1b1dba1d136ec692cbfb08c3dc60f6b3ad519d8d40` |
| 对应源码 | `DanmakuVoice-native-6f7c553-source.zip` | `def12ac6bc266f439e646647e20b6c0c98fc4dfc3b8fe0cc100f62a9eb1e8d0a` |
| 从源码包离线重建 | `rebuild/target/x86_64-pc-windows-msvc/release/danmakuvoice-native.exe` | `1c882e017f626559dc2c7503580479326b2f4677904e574a74116af2eb4ee10f` |

PE 检查通过，Windows 普通依赖图核对 217 个包版本，两份 EXE 均已核对嵌入素材。源码包核对 397 个 Git 文件、677 份 crate 归档和 3 份解码器材料。两份程序各完成 12 次窗口自动化启动、一次无参数启动及一次引擎冒烟测试，均正常退出。许可库存有 248 项，15 项仍缺可核验材料。真实观众榜、Explorer 托盘、双屏混合 DPI、系统剪贴板争用与真实音频输出需单独授权验收。

## 湖面朗读和 OBS 设置内部构建 a4e80b8

证据根目录为 `E:/AITTS/DanmakuVoice-next-evidence/native-room-obs-gate`，源提交为 `a4e80b89e51bafa3e17788b8d478886076c5fd3c`。程序、源码包及空 Cargo 缓存离线重建分别核对 SHA-256。

| 产物 | 证据目录下的位置 | SHA-256 |
| --- | --- | --- |
| Windows x64 内部 Release | `preview/DanmakuVoice-native-preview.exe` | `01db1e816c9747d0ea9d07f71c28426a6451c79298696b154f660569d33acf43` |
| 对应源码 | `DanmakuVoice-native-a4e80b8-source.zip` | `c72218dbce7eaf85f35e4c8a662d99def4c398713274a4f95502fd4f98511ec1` |
| 源码包离线重建 | `rebuild/target/x86_64-pc-windows-msvc/release/danmakuvoice-native.exe` | `ce5781a7805721a2ebb987028127ddbb60b9714e7d13b0d7571403a8db82b264` |

- 源码包核对 396 个 Git 文件、677 个锁定 crate 归档及 3 份 FFmpeg 材料。交付件普通 PE 门槛、217 个 Windows 运行依赖及两份 EXE 的嵌入素材核对通过。许可清单核查 248 包，仍有 15 项材料缺口。
- 交付件和重建件各按离线档案、账号档案运行五个 UI Automation 案例，覆盖空配置、房主不符、只看、已有声音及显式重开引导。20 次正常退出，独立 TEMP 均无残留。两份 EXE 的无参数启动和 offline-engine smoke 均通过，读到修订 1。
- fmt、工作区严格 Clippy、原生组合特性严格 Clippy 通过。15 组隔离 386/0/5，全仓 911/4/14（通过/失败/忽略）。四个失败为 FFmpeg 缓存、本地服务日志、诊断日志及音色库符号链接创建时的 Win32 1314。保留原始日志和权限条件。真实平台收发、声音输出、OBS 联动、系统浏览器和安装包体验均待授权验收。

## 普通主窗账号入口 7bfe392

证据目录 `E:/AITTS/DanmakuVoice-next-evidence/saved-login-49f0a82`。构建、对应源码、离线重建来自干净提交 `7bfe392fe45363b16c17601438d2e8393d8e1571`。

| 产物 | 相对路径 | SHA-256 |
| --- | --- | --- |
| x64 Release | `preview/DanmakuVoice-native-preview.exe` | `62ba6523a0d90cf1d5069e83c74c6a646c357988e6b51da7685505d3fa045bda` |
| 对应源码 | `DanmakuVoice-native-7bfe392-source.zip` | `35843398892f14e7c821513131724eb941b3178a25c72d32d2eeda2ebe3e8d6c` |
| 空 Cargo 缓存离线重建 | `rebuild/target/x86_64-pc-windows-msvc/release/danmakuvoice-native.exe` | `503698f6dee57a8b3f68647401532f7411f6f35612e33a48cd53413edfa1fdde` |

- 同目录的“打开账号引导.cmd”使用持久档案；仅在点击登录后开始扫码。两份 EXE 各用两种模式、每种五次启动，核对空档案、异账号房间、只看、有声音和强制引导。账号模式中实际点击“开始”，确认页面等待单独的登录动作。20 次均正常退出且 TEMP 零残留。无参数启动另验两份 EXE 的首帧及引擎就绪。原 UIA 脚本串用同一个 PowerShell 时类型名冲突，最终按独立进程执行。真实账号和直播未连接。
- 已核对普通件 PE、217 项 normal 依赖、两份 EXE 的嵌入素材。源码包包含 390 个 Git 文件、677 份 crate 归档和 3 份 FFmpeg 材料。许可库存 248 项、15 个材料缺口。隔离回归 371/0/5，全仓 903/4/14（通过/失败/忽略）。四项失败均为测试符号链接所需权限 Win32 1314。
- 普通账号配置目前覆盖扫码到本人房间。摘要页启动普通接收、主窗跟随该会话持续显示弹幕与分页、账号登出及完整播报仍在开发队列。

## 本人房间与引导恢复的内部构建 2c2ef30

证据目录为 `E:/AITTS/DanmakuVoice-next-evidence/native-room-gate-2c2ef30`。交付、源码及空缓存离线重建均来自干净提交 `2c2ef30c7b29b68defe84d82d597342238a4d80e`。

| 产物 | 相对证据目录的位置 | SHA-256 |
| --- | --- | --- |
| Windows x64 普通 Release | `preview/DanmakuVoice-native-preview.exe` | `52cf71570ce7d01052fa924b6a9de831a37e3e8e8aaef6bae17c9a04586cb629` |
| 对应源码 | `DanmakuVoice-native-2c2ef30-source.zip` | `1ad060b4db9fcd496779e4acacf2adfe123d6fd9fae47e1bad163facff0662e0` |
| 空缓存离线重建 | `rebuild/target/x86_64-pc-windows-msvc/release/danmakuvoice-native.exe` | `d0c112f761745d313f0376d5e212f992e17ef2b1a51183d5ef7f6846b829a30b` |

- 交付件与重建件分别通过三次启动页保存与恢复、五种引导状态的 UI Automation 检查。空档案、异账号、只看、已选声音和显式重开均用独立父目录。选择只看可进入房间摘要，已选声音显示真实存储的合成音色名和房间号；各进程退出 0，五种场景均未写入完成标志。结果在 `uia-delivered`、`uia-rebuilt`、`uia-setup-final` 和 `uia-setup-rebuilt`。
- 两份 EXE 的无参数启动均就绪并正常退出。最初 PowerShell 启动的 smoke 探针未可靠等待 GUI 子进程，复用该目录时发现临时档案。改用 subprocess 等待进程并各取全新目录，`smoke-isolated-0` 和 `smoke-isolated-1` 各三次实际退出 0、修订 1、TEMP 零残留。
- 普通件 PE 和 217 项 normal 依赖图通过，两份 EXE 均核对嵌入素材。源码包核对 390 个 Git 文件、677 份 crate 归档和 3 份 FFmpeg 材料。哈希分别列出，未证明逐字节可重现。许可核查 248 项，15 项出版所需材料仍缺。
- fmt、工作区和组合特性严格 Clippy 通过。15 组隔离回归 364 通过、0 失败、5 忽略。全仓 886 通过、4 失败、14 忽略，四项为 FFmpeg 缓存、本地服务日志、诊断日志和音色库创建测试符号链接时遇到的 Win32 1314。

## 独立配置、字幕分行与观众末页的内部构建 279175e

证据目录 `E:/AITTS/DanmakuVoice-next-evidence/lake-audience-09e7e46`，构建提交 `279175ea2b4f7304bb8ddace6616b0ade3329730`。

| 产物 | 证据目录内的位置 | SHA-256 |
| --- | --- | --- |
| Windows x64 普通 Release | `preview/DanmakuVoice-native-preview.exe` | `337f07af6ce4bd57415fae695b73f1882fd292b60a39691951df393257aaacbc` |
| 对应源码 | `DanmakuVoice-native-279175e-source.zip` | `81664d211c9bbf603084928bc48e428153f2bd5e7ec43381606929cd7b40715a` |
| 空 Cargo 缓存离线重建 | `rebuild/target/x86_64-pc-windows-msvc/release/danmakuvoice-native.exe` | `0e0e3b5f3cc070d25c79da6d9dec03c1dd7a0c0cf10f42dce58afebb7fc059d4` |

- 普通试用首次和日常都双击“启动弹幕语音.cmd”：首次显示欢迎页，完成引导或选择“进入湖面，下次直接打开”后，再开即回到同一账号档案的湖面。“打开账号引导.cmd”强制重开引导；只想离线试用则选“使用独立配置.cmd”。直接打开 EXE 仍使用临时空档案。
- 交付件与重建件分别接受 UI Automation 操作，首次保存、重开到湖面、显式重开欢迎页均退出 0，SQLite 的启动页标志为 true、账号引导完成为 false。两份 EXE 的无参数启动均读到隔离引擎快照，smoke 修订 1，临时目录零残留。交付件还验证了同目录双开会显示占用原因，以及一次已入队保存遇写锁、关窗后释放写锁仍能保留选择。
- 普通件 PE、运行依赖图、两份 EXE 的嵌入素材均已核对。源码核对 390 个 Git 文件、677 个锁定归档及 3 份 FFmpeg 材料。重建哈希单列。许可核查 248 包，15 项材料仍缺。
- fmt、工作区严格 Clippy、原生组合特性严格 Clippy 通过。15 组隔离回归 359 通过、0 失败、5 忽略；全仓 882 通过、4 失败、14 忽略。FFmpeg 缓存、本地服务日志、诊断日志、音色库四项均在建立符号链接时遇到 Win32 1314。
- 先前 UI Automation 探针首次选错进程窗口，另一次未读到重开后的控件；最终脚本按 PID 和标题定位，等待首帧并读取实际控件。原始日志在相邻的 `saved-profile-gate-09e7e46`。独立配置只记本地启动页，真实登录、普通接收至朗读以及真实设备和 OBS 验收仍在队列。

## 同房间切换朗读内部构建 5fe35f2

证据目录 `E:/AITTS/DanmakuVoice-next-evidence/speech-preference-1796823041837`。普通 Windows x64 内部件 `preview/DanmakuVoice-native-preview.exe` SHA-256 为 `03c0a23319d9467fa5eafdb9dab11743e8d3289090a534185f5ea31a2f0c7a10`，对应源码包 `DanmakuVoice-native-5fe35f2-source.zip` 为 `df9ca81103b6d7ad12f68ad51b4ecbdfd5be26d688ffa1054b09c9b74b66aec0`，空 Cargo 缓存离线重建 EXE 为 `08fc8883e63c8bef648ef2d259f9821da4785cde42702f544136f6cc1ab1eeed`。普通件通过 PE、导入和依赖图检查。两个 EXE 均核对嵌入素材，无参数启动读到隔离引擎，退出码 0；另跑空配置 smoke，修订 1、TEMP 零残留。源码核对 389 个 Git 文件、677 个锁定归档、3 份 FFmpeg 材料。许可清单 248 包，15 项材料待补。

## 词典音色选择与接收边界内部构建 9dbcbc5

证据目录 `E:/AITTS/DanmakuVoice-next-evidence/dictionary-integration-1796822930951`。普通 Windows x64 内部件 `preview/DanmakuVoice-native-preview.exe` SHA-256 为 `ff238b080c54ba720ec871a73f8f2d19b2260488ab8b46392eac90ba59893bef`，对应源码包 `DanmakuVoice-native-9dbcbc5-source.zip` 为 `33363208bc4f61811f0b6947c8b33879dd127388797f71d87c890aee6c052eb6`，空 Cargo 缓存离线重建 EXE 为 `eac99fd4dd0f3f64f5f503e09318382e50199890d1f6bd7f3cb6278a1bc551b5`。普通件通过 PE、导入和依赖图检查。两个 EXE 均核对嵌入素材，无参数启动读到隔离引擎，退出码 0；另跑空配置 smoke，修订 1、TEMP 零残留。源码核对 389 个 Git 文件、677 个锁定归档、3 份 FFmpeg 材料。许可清单 248 包，15 项材料待补。

## 读法搜索内部构建 08e521f

证据目录 `E:/AITTS/DanmakuVoice-next-evidence/reading-search-1796821607944`。普通 x64 GUI `preview/DanmakuVoice-native-preview.exe` 的 SHA-256 为 `74e77ce8be52a7b0e7ad0535a88d0156ecb6015ed948596a22c1fed272aa60cb`，源码包 `DanmakuVoice-native-08e521f-source.zip` 为 `bf3b231297f7a573e5a2e11c15a61cb4fc03e048b5ef6a1593a9dd167dba5c69`，空 Cargo 缓存离线重建 EXE 为 `5ff2d1759a3e2543ac40d01c36892bea0dfcedf91454f33813938e5497fe8e86`。核对 389 个 Git 文件、677 个锁定依赖归档和 3 份 FFmpeg 材料。普通 EXE 通过 PE 和依赖图检查，两份 EXE 的嵌入素材、隔离 smoke、退出码及 TEMP 清理通过。许可清单 248 包，15 项材料待补。

## 空配置欢迎内部构建 0bd4fa8

证据目录 `E:/AITTS/DanmakuVoice-next-evidence/plain-start-1796821851845`。普通 x64 GUI `preview/DanmakuVoice-native-preview.exe` 的 SHA-256 为 `7d6db500b209be10b35dfb20005466760ba1ad942cf167d395147d2bea23b6e1`，源码包 `DanmakuVoice-native-0bd4fa8-source.zip` 为 `ac6b6950396d693806564c68328646a932b1d26d3031f664881c72309b879606`，空 Cargo 缓存离线重建 EXE 为 `acab3a44356360cb87cf21598be7269d9d4e4e4559fbff73d4fb67e81c45cee9`。核对 389 个 Git 文件、677 个锁定依赖归档和 3 份 FFmpeg 材料。普通 EXE 通过 PE 和依赖图检查，两份 EXE 的嵌入素材、隔离 smoke、退出码及 TEMP 清理通过。许可清单 248 包，15 项材料待补。

## 原生移除声音内部构建 7062585

证据目录 `E:/AITTS/DanmakuVoice-next-evidence/preset-remove-1796821239791`。普通 x64 GUI 位于 `preview/DanmakuVoice-native-preview.exe`，SHA-256 为 `82f10130ebb3e4dc23e5039b9fd36397503b2c80c1a70abf579ef3ee8f6edbaf`。源码包 `DanmakuVoice-native-7062585-source.zip` 的 SHA-256 为 `feb49e24966e35ef32abab85e3d31f8e3100f4681b99fb70787c81ebdd998d79`，核对了 389 个 Git 文件、677 个锁定依赖归档及 3 份 FFmpeg 材料。空 Cargo 缓存离线重建 EXE 的 SHA-256 为 `2d7c8c47cd861cb7e6d02e7671fd1463d3eea4932326457debcccf2cbd4a7dee`。普通版 PE、导入表和依赖图通过；两份 EXE 均核对嵌入资产，分别在独立 TEMP 运行 `--offline-engine --smoke`，读取修订 1、退出 0、零残留。许可扫描 248 包，15 项材料待补。

## 已保存模型参考录音内部构建 6d496bf

证据目录 `E:/AITTS/DanmakuVoice-next-evidence/sovits-reference-1796820993035`。普通 x64 GUI 位于 `preview/DanmakuVoice-native-preview.exe`，SHA-256 为 `838122b9091cb588dc0303ea7cb16b05853da0588c4ef2ab01c60bf9728076d8`。源码包 `DanmakuVoice-native-6d496bf-source.zip` 的 SHA-256 为 `52b1cfdd035de797eb50b9654a311f2eb4428459ed467ec95486ddfdd887bdec`，核对了 389 个 Git 文件、677 个锁定依赖归档及 3 份 FFmpeg 材料。空 Cargo 缓存离线重建 EXE 的 SHA-256 为 `0fa4fed4b033fdfa59f378439ede40e790c0c213ba6917030e7b0868ec2586f5`。普通版 PE、导入表和依赖图通过；两份 EXE 均核对嵌入资产，分别在独立 TEMP 运行 `--offline-engine --smoke`，读取修订 1、退出 0、零残留。许可扫描 248 包，15 项材料待补。

## GPT-SoVITS 模型音色内部构建 826522e

证据目录 `E:/AITTS/DanmakuVoice-next-evidence/sovits-voice-1796820587043`。普通 EXE、源码 ZIP 和源码重建件的 SHA-256 依次为 `e5b5b43b6bc5142083e7f04c22cdc446e0dba75a42d2f0a476e9556db4323297`、`f18aef5ea41366baa6fdca8032a08d64e8ccc276701cc5a3cb8f2d742b34465e`、`d456df87b42264e4edf975d0b1181d9d8f314f65ad78146b09ae932f7dfbe85d`。普通版 PE、导入表及依赖图通过，两个 EXE 的嵌入素材与空配置 smoke 通过。源码核对 389 个 Git 文件、677 个锁定依赖归档及 3 份 FFmpeg 材料。许可仍有 15 项缺口。

## GPT-SoVITS 模型扫描内部构建 7b1f540

证据目录 `E:/AITTS/DanmakuVoice-next-evidence/sovits-catalog-1796820378269`。普通版 EXE、源码 ZIP、离线重建 EXE 的 SHA-256 依次为 `af94c467fffd8248dde109754c7aab2d4f200f9cace4aabdf89dc7fbfb56fa49`、`09dcb3f940df0fea42f2fa55996656333cb474719193f3c3268b5473219b3176`、`333f0690cd62123ec43a98b9a032148f0b1775747d26857763bc090daadecee9`。普通版通过 x64 GUI PE、导入表及依赖图检查。两份 EXE 核对嵌入资产后独立运行 `--offline-engine --smoke`，均取得修订 1、退出 0、TEMP 零残留。已核对源码包中的 388 个 Git 文件、677 个依赖归档、3 份 FFmpeg 材料。许可扫描 248 包、15 项材料缺口。

## 本地服务目录内部构建 0985f88

证据目录 `E:/AITTS/DanmakuVoice-next-evidence/service-directory-1796820195679`。普通 x64 GUI、源码 ZIP 和离线重建 EXE 的 SHA-256 依次为 `7602780a5671340eb90dffb85d120c0965c35ddae9c541413617b1ba96334f98`、`1811fd6aa0488f2b3e10202bf865c893e5cd35be7d26281c1fc4963591d7eb5f`、`e1ee54bdb0d9a70ba61c71763a3ee1da9f7df7240970362ec10fa97ff2385359`。普通版通过 PE、导入表与依赖图检查，两份 EXE 的嵌入素材均已核对。两者在独立 TEMP 运行 `--offline-engine --smoke` 均读取修订 1、退出 0、零残留。源码包含 386 个 Git 文件、677 个锁定依赖归档和 3 份 FFmpeg 材料。许可扫描 248 包，15 项材料待补。

## dots.tts 参考录音内部构建 20c9546

证据目录 `E:/AITTS/DanmakuVoice-next-evidence/dots-reference-1796819641246`。普通 `preview/DanmakuVoice-native-preview.exe` 的 SHA-256 为 `38bc81f14fa01186a3dc7ea07ef975567494187df3baa892a6ac2bedcda07826`。x64 Windows GUI PE、导入表、依赖图和嵌入素材已核对。此次只构建普通版。

`DanmakuVoice-native-20c9546-source.zip` 的 SHA-256 为 `bad402becb7fb6833ecb0f51360e2d56748966771bb582375ffd827867b48400`，核过 386 个 Git 文件、677 个锁定依赖归档及 3 份 FFmpeg 材料。离线重建 EXE 的 SHA-256 为 `93f62bfbae810f5704d68c9b077b8dc68b03443e79b1528b54b2a683828430f2`。两份 EXE 各自在独立 TEMP 运行 `--offline-engine --smoke`，取得修订 1、退出 0、零残留。许可扫描 248 包，仍有 15 项材料缺口。

## 观众卡读音内部试用 c4cc3ea

证据目录 `E:/AITTS/DanmakuVoice-next-evidence/viewer-alias-1796819047568`。普通 x64 GUI 位于 `preview/`，SHA-256 为 `2bb341da79919016d701e1ee81f0ac802fbc43bafa997f7b30adab3b2a9a7200`。同提交 QA 版位于 `voice-qa/`，SHA-256 为 `082137a97fa16642a0c454ca40c1c89222a9084e568e7fae4e34a7050b2cb72a`。用参数 `--offline-engine --voice-editor-fixture` 打开 QA 版，关闭设置后从湖底的合成消息进入观众卡即可编辑读音。两配置的 PE、嵌入资产和依赖图检查通过，各有 15 项许可材料缺口。

源码 ZIP 核对 385 个 Git 文件、677 个锁定归档及 3 份 FFmpeg 材料，SHA-256 为 `c5b1fa79c45f018d3c2a43e6492d77c7946020a96ebd609dbc099dbe5ee85a84`。普通配置从空 Cargo 缓存离线重建，重建件 SHA-256 为 `3649533486b479850ac4475c2f831d9cb23ed7c993f357d161668db3d1bc1eb0`。普通交付件、重建件和 QA 交付件的隔离启动均读到配置修订 1，退出 0，TEMP 零残留。

## 观众绑定内部试用 10b7473

产物与报告在 `E:/AITTS/DanmakuVoice-next-evidence/viewer-binding-1796818414207`。普通 x64 GUI（`preview/`）SHA-256 为 `1ce74ad2f7d9bada51282914eb6f3ca3ee4de20eb2d41aa1e3fbd6291476410f`。同提交 QA 版（`voice-qa/`）为 `3015a201bf526e793c36d7172d24459a4edd849dc702a8906157f3bb7cf4118d`。用后者加 `--offline-engine --voice-editor-fixture`，关闭设置，下潜至本场历史，点击合成消息即可试用。两个产物的 PE、普通依赖图与嵌入素材检查通过。各自的许可扫描均报告 248 包中有 15 项材料缺口。

源码 ZIP SHA-256 为 `11c9c0900a251c320c31ead732f8e1250c5b22bfcc75da76d3115479b9131eb8`，核对 384 个 Git 文件、677 个锁定归档及 3 份 FFmpeg 材料。普通配置从空 Cargo 缓存离线重建成功，重建 EXE SHA-256 为 `2a1437fb6cc4c3c2d307b4305680e788f6c42244eb91c0b082cdef3ca00edb27`。普通交付件、重建件和带合成档案的 QA 件隔离启动均读到修订 1，退出 0 且 TEMP 零残留。本次 ZIP 重建覆盖普通配置。

## 普通预览 ae053aa

证据目录 `E:/AITTS/DanmakuVoice-next-evidence/dots-voice-1796817812676`。从该干净提交构建的 x64 GUI EXE SHA-256 为 `41c89ec8437d47fba3213924152905653c1f5da4ad8c76bc846e731a4fbe91c6`，嵌入素材、普通依赖图与 PE 导入检查通过。许可扫描仍有 15 项材料缺口（248 包）。

源码 ZIP 核对 383 个 Git 文件、677 个锁定归档、3 份 FFmpeg 材料，SHA-256 为 `13f40005d4e0e2548aec5206e0257efbc947ca066bdb4580219bcab4959ff2a8`。从空 Cargo 缓存离线重建的 EXE SHA-256 为 `7f202f3b9f9e031af5410e49386b9e260e9297074ce1e22976e7f481c3d72de0`。两份 EXE 用 `--offline-engine --smoke` 从空档案读到修订 1，退出 0，临时目录零残留。

## 普通预览 dcfa705

在 `E:/AITTS/DanmakuVoice-next-evidence/local-connection-1796817321288` 查阅本次报告。普通 EXE SHA-256 为 `7ed26f3fc5a6b2ef3ff8d37e354c4aa46fed1c70aa39389a5d7dd14883157884`。PE 为 Windows x64 GUI，导入表核对通过；217 项普通依赖图与嵌入素材核验通过。248 包的许可扫描仍报告 15 项缺口。

同提交源 ZIP 的 SHA-256 为 `7237934c6e57377be044f40dc43f3c00721b553494fb2ac824b83c22a2662ac9`，已核对 382 个 Git 文件、677 个锁定归档和 3 份 FFmpeg 材料。从空 Cargo 缓存离线重建的 EXE 哈希为 `3c9f8a4754e5bca8dd2d1ed59d8d989a07074e6c8ad9d676befb6c6de618e985`。两份 EXE 的隔离启动均读取配置修订 1，退出 0 且临时目录零残留。

## 内部构建 5377650

证据在 `E:/AITTS/DanmakuVoice-next-evidence/sound-control-1796815468855/final-5377650`。普通与接收试用两份 x64 GUI 的 SHA-256 分别为 `5777b4208d8eca9bc465d14c5696caa8827c585fe8373f2d279674c3c14f2074`、`5ce96db18ef3836a4aaafed9bec8a2ca076c075dc52ef613f9ff75bfce9f305d`。PE 导入检查未发现 WebView2 或动态 MSVC 运行库。两份依赖图和嵌入资产检查通过。

对应源 ZIP 的 SHA-256 为 `cb6ef919dabfd4107f09192def4028064fc2e7c5469be005f99d753522968d5b`。两种配置均已从 ZIP 离线重建并读取隔离引擎快照。重建 EXE 的独立哈希见 `rebuilt-NativePreview.json` 与 `rebuilt-NativeReceiveTrial.json`，与交付件并非逐字节一致。尚有 15 项许可材料缺口、4 项全仓 Win32 1314 失败和外部验收项。

## 先证明测的是正确二进制

旧包的 Cargo 包名和二进制名都是 `danmakuvoice`。只看仓库中是否还有 WebView2，
会把保留的旧版误算入新版；只查直接依赖，又会漏掉间接依赖。以下门只分析所选
工作区包的 Windows x64 normal 边，不含仅开发、构建和过程宏依赖。默认特性和额外
特性必须与构建命令相同。报告列出唯一包名/版本的数量（不是 DLL 数量）。

```powershell
# 新门的合成 Windows 目标夹具（仅 path 依赖，Cargo 离线）。
python -B -m unittest discover -v -s scripts -p test_qa_native_graph.py
# 旧版阴性对照：必须退出 1。若返回 0 或 2，都不能证明门生效。
python -B scripts/qa_native_graph.py --package danmakuvoice --bin danmakuvoice
# 候选：换为实际包名/二进制和构建特性。若候选是独立 workspace，提供其 Cargo.toml。
# python -B scripts/qa_native_graph.py --manifest-path <manifest> --package <pkg> --bin <bin>
```

退出 0 仅代表在指定 Cargo 图中未发现已知旧壳包，1 表示命中，2 表示无法判定。
验证器不启动程序，不读取用户配置，不输出依赖路径，不会安装新的工具链依赖来补全 Cargo 图。
不是对手动 FFI、动态加载、桌面实际显示或 GPU 渲染的证明。OBS 浏览器源是外部消费者，
无需也不应为了让图变绿而删除。另查确切 Release PE 的导入、随包副本、首次启动
以及只属于该实例的进程树；在没有 WebView2 的干净 Windows 镜像上仍应可用。
没有该镜像时，标注“未验证”，不要卸载用户正在使用的 Runtime。

## 旧版与原生版不可共用的假设

- `scripts/package-portable.ps1` 明确编译 `-p danmakuvoice` 并选取
  `release/danmakuvoice.exe`；`scripts/build-from-source.ps1` 的离线重建也指定旧包。
  在候选包与这两个入口对齐前，不能把原工作流的绿灯当成原生 EXE 的构建证明。
- `scripts/smoke-portable.ps1` 的成功条件包含 WebView2 profile 和经哈希校验的 FFmpeg；
  保留旧断言作对照。不要删除断言以让新候选通过；应分别测试新原生首帧和格式覆盖。
  `scripts/test-native-window-lifecycle.ps1` 查的是旧“Tauri Window”类，且提供
  `-FixtureDirectory` 会省略 `--disable-network`，不能把这条路径充当通用离线保证。
- 只对明确支持隔离参数的 EXE 使用全新 `--data-dir <new> --disable-network`；
  先核实参数由候选解析并且不落回生产配置。不要传不受支持的参数然后假定隔离成功。
  未实现这些参数的原型应从构造上没有账号、服务调用和用户数据入口，使用纯内存模拟。
- 基线必须记录源码提交或工作树快照和可执行文件 SHA-256，区分冷启动与文件缓存仍热的重复启动。
  同机、同尺寸、同 DPI、同主题、同夹具、同采样和电源状态；CPU 明确单核百分比或整机归一；
  GPU 用已知 PID/创建时间的计数器，错误/无计数器记缺测而非 0。记录首次可交互帧而非进程出现。
  长时间比较记录资源趋势、句数、设备重连和取消恢复，不把短采样外推为整晚稳定。
- 不切换本机真实自启动（其便携配置使用共享 HKCU Run），不更改 OBS 场景，不发直播、聊天或管理写入。
  真机测试仅在有独立设备/系统用户、隔离数据且用户允许时做。模拟不证明物理首声、SAC 或签名升级。

## 数据、发行与回滚

| 门 | 合格证据 | 不能替代 |
|---|---|---|
| 合成旧库升级 | 引擎 `storage::tests::upgrade_backup_keeps_the_previous_schema_for_manual_recovery`；另测升级后设置、素材引用、待播语义 | 不能要求直接打开用户的 DB/WAL、导出真实凭据或清理旧素材 |
| 配置导入 | `configuration_restore_is_atomic_and_does_not_import_credentials`、`apply_failure_restores_database_and_never_reads_credentials`，新壳保留预览确认；仅合成输入 | 不能从备份推导账号会话可跨用户恢复 |
| 凭据边界 | 临时目录的 `credential_is_protected_and_excluded_from_export`、`qr_session_uses_dpapi_and_logout_clears_it`；快照/日志/备份不含凭据 | 不复制真实 DPAPI 密文，不以导出 JSON 充当凭据备份 |
| 生命周期 | 新旧壳分别测关闭至托盘、从托盘退出、反复最小化恢复、休眠、设备变化、取消与退出清理 | 仅程序没有崩溃不算交互验收 |
| 包身份 | 从成品 MSIX 解读 Name、Publisher、架构、版本与应用/StartupTask 标识；跟既有身份逐项比对；四段版本递增；虚拟化政策不变 | MakeAppx 过不等于微软签名、真实安装或升级成功 |
| 对应源码/许可证 | 同一精确提交或已校验开发快照、同一 Cargo.lock，重新计算原生目标依赖许可及完整归档，用空缓存离线重建该**原生** bin；同时核对字体、图标，仍随包的 FFmpeg 及其对应源码 | 不能复用旧版依赖计数、源码资产或公开审计结论，也不要为未发布候选生成虚假的公开下载地址 |
| 产物/回滚 | 新候选单独目录记录哈希；旧版保留独立对照；用合成数据演练退出新版后重新启动旧版；变更 schema 时先验跨版本兼容或恢复所需的事务一致备份 | 不覆盖已安装版，不静默还原旧库，不承诺降级安装同一 Store 包；不签名、不上架 |

**开发快照的范围**：`scripts/source_inventory.py` 只收明确允许的源码目录。
新运行时代码、验收脚本及必需素材须落在可收录路径或经过审查后扩展清单；
不得通过宽泛打包用户目录补漏。候选功能清单、屏幕视觉比对、真实听音和
长期资源曲线需各自留证。本门既不推定它们已通过，也不改变现有生产打包流程。

### 本轮可复核的旧版对照

基线 `ff2747b5bf40dc2666fde36343b77f6155193dc6`；Windows 10.0.26300、Cargo
1.98.1、Python 3.14.0、Node v24.12.0。旧版 218 组 normal 包名/版本、命中 9 组；
包括 Tauri 2.12.0、wry 0.57.0、webview2-com 0.39.1，预期拒收退出 1。
原有 Python 28/28、Node 208/208；新增 Cargo 图夹具 5/5。这些结果不是
整个工作区、原生 Release、签名商店升级或长期性能的验收结论。

### 原生候选专项实测与待办

- 同一台 Windows 的临时目录中，旧库升级保留旧 schema 备份、配置恢复不导入凭据、
  旧版导入失败回滚、合成 DPAPI 凭据不进导出、合成扫码会话退出清除，五项精确名称测试通过。
- 新增两个独立 NTFS directory junction 测试，分别检查 FFmpeg 缓存和本地服务日志目录拒绝重定向，
  并验证目标目录无写入。运行 `cargo test --locked --offline -p danmakuvoice --lib ntfs_junction_`，
  Windows 实测 2/2。它们不取代原有的 directory/file symlink 测试；目录 junction 不是文件
  symlink，也没有用“创建失败就返回成功”掩盖 Windows 1314。
- `python -B scripts/qa_windows_symlink_preflight.py` 在当前 Windows 进程权限和临时目录所处卷上
  独立检查文件和目录两种符号链接。Yan-PC 的两类检查均在创建链接时报 Win32 1314，命令退出 1；
  其他错误或不支持的系统退出 2。即使退出 0，也只说明当前环境能建测试夹具，仍要执行原始测试。
  预检不提权、不改系统设置、不跳过测试，使用同一权限和临时目录配置才能与 Cargo 结果对读。
- 实际锁定版本 `epaint_default_fonts 0.36.2` 声明
  `(MIT OR Apache-2.0) AND OFL-1.1 AND Ubuntu-font-1.0`。其归档还含
  `fonts/Hack-Regular.txt`、`fonts/OFL.txt`、`fonts/UFL.txt`、
  `fonts/emoji-icon-font-mit-license.txt`，不能只复制包元数据里的 SPDX 字符串。
  旧打包器按包名 `danmakuvoice` 获取许可证根，不会证明新包 `danmakuvoice-native` 的完整性。
- 独立图门之外，以同一份原生 EXE 的 SHA256 / 大小匹配 `dumpbin /HEADERS`、
  `/DEPENDENTS` 和 `/IMPORTS` 的结果，检查 x64、普通及延迟加载 DLL。若有
  VC runtime、可选 GPU 组件等依赖，必须有支持范围和分发证据；不能仅因本机装有 SDK
  就报告干净系统可启动。动态发现的组件不一定出现在 PE 导入表。

### 对应源码的本地缓存（已解除缓存阻塞）

锁 `9741ab69149eee1008823fde5699d1773ef03afedad8e92888f57672a47d898e` 上，
独立执行未加 `--filter-platform` 的 `cargo metadata --offline --locked --format-version 1`
退出 0（683 包、683 解析节点）。重新读取 Cargo 缓存中的原始 `.crate`，
Cargo.lock 内全部 **677/677** registry 归档的 SHA-256 相符，包括此前缺少的
`accesskit_atspi_common 0.18.1`、`accesskit_consumer 0.36.0/0.38.0`、
`accesskit_macos 0.26.3`、`accesskit_unix 0.21.1`。该独立核验的逐包证据在
`target/native-qa/all-platform-lock-archive-check-9741ab69.json`。这只证明本机
缓存可作为原始档案输入，不证明已生成交付源码 ZIP、空缓存重建或其他平台编译；
旧版打包脚本仍不证明原生目标。Windows 原生依赖的 **15 项上游许可材料缺口仍未解除**。

### 许可输入检查命令

在有该项目锁定 Cargo 缓存的本机，使用全新的报告路径（目录须已存在）：

```powershell
python -B scripts/qa_native_licenses.py --output target/native-qa/verified-materials.json
python -B -m unittest discover -s scripts -p test_qa_native_licenses.py
```

前者只检查本地输入，不提取、联网或打包应用。退出 1 表示需要补证，2 表示检查未能完成。
运行时选包和特性图、包含构建脚本与过程宏在内的 Windows 全依赖图分别解析，不拿整个
workspace 的旧 WebView 包冒充新版依赖。运行时图不是目标 PE 的精确导入表。仓库保留的
[逐包材料缺口](native-license-materials.json) 是注明 lock 哈希的历史快照，Cargo.lock、
原生功能开关或依赖发生变化后须重跑。输入全齐也不是法律认可、MSIX 可发布或对应源码
已随二进制交付的声明；还要从真正的交付源码归档离线重建同一目标。

### Windows 首个开发探针 PE（不是后续重建或发行结论）

精确 SHA256 `87ad3787a746f0f358b17b76892cd5bf132ec83ac570f119b8c1fed7f4a1f4fa`，
19,214,336 bytes；本机 Visual Studio 的 dumpbin 对冻结副本/同哈希 PE 验证：
`8664 machine (x64)`、`3 subsystem (Windows CUI)`，并导入 `VCRUNTIME140.dll`。
没有以 WebView / Tauri / wry 命名的直接导入。前两项分别是额外控制台窗口和
干净系统 VC 运行库依赖的实际风险；后续图形子系统/CRT 修正要以新哈希复测，
不能把这个输出用于新构建。OpenGL32、DWrite、UIAutomationCore 确实出现在旧探针的导入表。

第二次快照 `013aaea39d70bb4ea0c4492126238789012d8b6947566b11d260f2531785fbe8`
（19,347,968 bytes）已是 x64 / **Windows GUI**，多余控制台问题已在该确切产物修正。
32 个唯一导入 DLL 中仍有 VCRUNTIME140.dll；没有 WebView/Tauri/wry 名字的直接导入。
这不是 static-CRT 构建或缺 WebView2 系统上的启动证据。目标 PE 单独以
`cargo build --offline --locked --release -p danmakuvoice-native` 选包；workspace
整体构建会统一其他成员的默认特性，不能借用单包图冒充 workspace 构建证明。

### 本地源归档里程碑

本地原型 `bad9dc82bc6a3b21728d3f2321934c4ddcfe0301` 已从独立干净工作树生成完整源 ZIP，大小 149,998,600 字节，SHA-256 `d08c265c9e14253aa794ab034276db905132cf98011dbcbdd9f81439084e4663`。解包后独立 `build-from-source.ps1 -VerifyOnly` 验证 328 个旧宿主 Windows 构建归档和完整锁中的 677 个归档。这不是新主窗的许可证配对，也不代表商店材料完成。

从带新入口的后续源包可运行 `pwsh -File scripts/build-from-source.ps1 -NativePreview`，显式选择独立原生包；不传开关保持旧构建。构建完成也不是对许可、签名、无 WebView2 系统或升级的豁免。

### 第三次冻结本地预览的 CRT 门（bad9dc8，未过）

SHA-256 `fb03de869fd04b41203f5bc3d7b062638d08376a71b281d44fdfe05a815ff293`，
19,412,480 字节；真实 PE 是 x64 / Windows GUI，延迟导入目录为空，普通导入 32 个唯一 DLL，
无以 WebView / Tauri / wry 命名的导入，**仍有 VCRUNTIME140.dll 和 8 个 api-ms-win-crt-* 契约**。
VCRUNTIME 导入含 `__CxxFrameHandler3`、`_CxxThrowException`、`__C_specific_handler`
和 `memcpy` 等。不能声称成品免 VC 运行库。用专用进程 TEMP/TMP 运行
`--offline-engine --smoke` 验到初始化和真实隔离快照标记、临时档案确实创建、退出 0 后
无残余；这不是冷启动比较或干净 Windows 镜像证据。

冻结构建的 Cargo 指纹中原生壳、引擎、SQLite 和 ring 的 `rustflags` 均为空；
两份实际原生静态档案的 linker directives 仍含 `/DEFAULTLIB:MSVCRT`。在同一 PowerShell /
Cargo 使用不含依赖的独立小程序复现：将 `CARGO_ENCODED_RUSTFLAGS` 用
`SetEnvironmentVariable(..., $null, 'Process')` “清空”后，该键实际存在但值为空，
优先级盖过 `RUSTFLAGS`，编译器 `cfg(target_feature = "crt-static")` 为假且成品导入
VCRUNTIME140.dll；使用 `Remove-Item Env:CARGO_ENCODED_RUSTFLAGS` 或明确设置非空的
encoded flags 两组，Cargo 指纹获得完整目标特性，且小程序无该导入。不要据此跳过对
后续真实预览重新测量。证据位于 `target/native-qa/pe-FB03DE869FD04B41/` 和
`target/native-qa/crt-env-b008d8a3694c436da658224083aa4b2c/result.json`。

### Windows CRT flags are an audited input, not a portability claim

The first frozen script-requested-static preview (SHA-256 `fb03de869fd04b41203f5bc3d7b062638d08376a71b281d44fdfe05a815ff293`) still imported `VCRUNTIME140.dll` and UCRT API-set names. Its Cargo fingerprint had an empty `rustflags` list: on this PowerShell host, deleting an encoded override through a null environment setter did not reliably let `RUSTFLAGS` take effect. Scripts now explicitly use a single Cargo precedence slot, `CARGO_ENCODED_RUSTFLAGS`, with the token separator required by Cargo. A compiler probe required `cfg(target_feature = "crt-static")` and succeeded with that exact form. Recheck a subsequent binary's PE imports independently; passing the compiler probe alone does not prove deployability or absence of optional runtime DLLs.

### Audited Windows preview: 2126472

The Windows offline Release preview was built from clean `2126472b62010652e22049a1c192c63262502f97` using MSVC x64 and Rust 1.98.1. It is 19,610,112 bytes, SHA-256 `222e8a728a93f3cf4f4558c5bde3b141948d4e89cb9dcbc817c0267488b2a8bf`. Actual Cargo fingerprint: `-C target-feature=+crt-static`, no QA feature. Dumpbin: x64 GUI, no delayed-import entries, 23 named DLL imports, none named for WebView2/Tauri/Wry or VC/UCRT. This verifies the observed import table and is not a test on Windows without WebView2, every version of Windows, or every GPU.

Restricted-process isolated smoke observed the new temporary profile, first UI (226 ms) and verified controller snapshot (266 ms), exit code 0, no residual files. Those are single smoke markers, not product startup percentiles. The paired source ZIP matches that frozen commit (150,016,616 bytes; SHA-256 `62660f1f2aac8a942f34d33426ea3ce56f68856da9ec56c939976af4074c3980`); independent source verification succeeded for 677 locked archives. Fifteen exact upstream license material gaps still prevent distribution; only a local development preview is provided.

On the same host, a fresh extraction and an initially empty CARGO_HOME rebuilt the native target offline using only the vendored archive and its lockfile. The rebuilt executable was SHA-256 eabde2b7ef01229382d593c505586c712bf3ccab56b7d5737c675a621238fa17, different from the separately audited local launch executable (222e8a728a93f3cf4f4558c5bde3b141948d4e89cb9dcbc817c0267488b2a8bf); this is source rebuild evidence, not bit-for-bit reproducibility. A second short run of the delivered executable captured 15 valid samples of its PID tree, no children observed. Sampling can miss transient children.

### 上游材料查证与符号链接权限复验

- 在原锁 `9741ab69…` 上查阅全部 677 个锁定归档及 18 个既有同家族缓存。
  从正式 crates.io index/static 另取得并逐一核对 17 个邻近归档，16 个确认与缺口保持
  **同一上游修订**（10 个 AccessKit、4 个 egui、2 个 gl-rs）。这些归档均未带适用的
  根 LICENSE/NOTICE。clipboard-win 5.4.2 与 5.4.3 即使同日发行，修订不同且都缺根
  文本；既有 5.4.1 补件仍不能升格为 5.4.3 证明。没有访问 GitHub。
- 离线扫描器新增逐文件核对：4 个 AccessKit 源内归属/许可引用、2 个 gl-rs Apache
  源头声明和 9 个 Khronos/ANGLE/WebGL 注册表、IDL 与源文件中的原始归属/许可引用。
  这些内容已在锁定输入中逐个验证并留 SHA-256。EGL/WebGL 保留自身的许可声明；
  AccessKit 的 `LICENSE.chromium` 与 ANGLE 的 BSD `LICENSE` 仍仅被引用，
  没有实际归档正文。不能将通用 SPDX 文本、同作者其他版本或源码头部当成缺失文件。
  扫描仍为 248 包、15 个待补材料、退出 1；逐包证据见
  [许可材料清单](native-license-materials.json)。
- 复用全仓日志所列 Windows 测试二进制，在专用 TEMP/TMP 精确独立重跑四项原断言：
  FFmpeg 缓存目录、本地服务日志、引擎诊断日志、音色库目录均在创建符号链接时返回
  1314，尚未执行后续产品断言。当前 Windows 开发者模式为关闭、当前令牌未授予
  `SeCreateSymbolicLinkPrivilege`；没有修改系统设置，也没有跳过测试。两个另行
  验证的目录 junction 夹具通过，但不是文件/目录 symlink 测试的等价替代。
