# 本地原生预览 QA 交付检查（不启动窗口）

用于核对第二波及其后续的两种离线开发产物。**常规预览**不是已安装的旧版，也不是正式版；
**QA 预览**仅供明确选择的合成夹具。两者都不安装、不提权、不签名、不发布、不调用真实账号。
本页所有验收操作是静态检查或无窗口测试取证。不要双击 EXE，不要用 `--smoke`、`--capture`、
`--tray` 或浏览器/OBS 辅助程序做本轮验收；这些入口即使最后自行退出也可能创建窗口。
以下旗标表是**源码审计清单**，不是执行命令。

## 1. 工件身份与编译证据

- 按模式分别留档：预览 EXE、`preview.json`、包目录、对应源码 ZIP（若交付）以及该次 Cargo
  构建日志/指纹。不同模式不得共用会被下一次编译覆盖的 `target` 记录；使用不同的干净构建
  目录，或在下一次构建前冻结对应链接输出与指纹。文件名、目录名、时间戳均不足以识别产物。
- `preview.json` 的 `sourceCommit` 必须等于预期的完整本地 Git 提交，`target` 是
  `x86_64-pc-windows-msvc`，`profile` 是 `release`。`qaFixtures` 在常规包为 false、QA 包为
  true。独立算 `Get-FileHash -Algorithm SHA256 -LiteralPath <EXE>` 及 EXE 长度，分别和
  manifest 的 `sha256` / `bytes` 比；保存 descriptor 自身的 SHA。构建机器能取得链接副本时，
  再比对同次 Cargo 的 `release/danmakuvoice-native.exe` 和 `release/deps/danmakuvoice_native*.exe`。
- 以同次 Cargo 输出的 `.fingerprint/danmakuvoice-native-*/bin-danmakuvoice-native.json`
  交叉验证实际参数。该路径属 Cargo 实现细节；不能只选第一个或最新文件，也不能把模式推断自
  旁边另一个包的指纹。报告冻结指纹 SHA、实际 `features` 与 `rustflags`。常规/QA 的实际
  原生 bin features 期望分别是 `[]` / `["qa-fixtures"]`（指纹中可能是 JSON 字符串）。
  `crtModeRequested` 不是通过证明；静态构建的实际 rustflags 必须含
  `-C target-feature=+crt-static`，再做下方的成品导入核对。不得用 `/NODEFAULTLIB` 隐藏导入。
- 如有对应源码 ZIP，计算其独立 SHA-256，并在不运行 EXE 的情况下读取唯一根目录的
  `SOURCE-COMMIT.txt`，其中 `DanmakuVoice source commit: <完整 SHA>` 必须与预览匹配。配对
  还应校验 ZIP 中的 `Cargo.lock` 哈希及固定路径源码清单；仅凭标记文件不证明每个字节匹配。
  `scripts/build-from-source.ps1 -VerifyOnly -NativePreview` 可用于已解包的限定目录，
  但“仅查 ZIP”和“空 Cargo 缓存实际重新编译”必须分开记，不使用后者的绿灯替代静态审计。

先在两种模式的**同一冻结源**检查锁定 Windows 解析图。以下只调用 Cargo 解析，不构建也不运行预览：

```powershell
foreach ($mode in 'Normal','QA') {
    $argv = @('metadata','--offline','--locked','--format-version','1',
        '--filter-platform','x86_64-pc-windows-msvc','--manifest-path','crates/native-shell/Cargo.toml')
    if ($mode -eq 'QA') { $argv += @('--features','qa-fixtures') }
    $raw = & cargo @argv
    if ($LASTEXITCODE -ne 0) { throw "Cargo metadata failed for $mode" }
    $m = $raw | ConvertFrom-Json
    $p = @($m.packages | Where-Object { $_.name -eq 'danmakuvoice-native' -and !$_.source })
    if ($p.Count -ne 1) { throw "Wrong package for $mode" }
    $b = @($p[0].targets | Where-Object { $_.kind -contains 'bin' })
    if ($b.Count -ne 1 -or $b[0].name -cne 'danmakuvoice-native') { throw "Wrong binary for $mode" }
    $n = @($m.resolve.nodes | Where-Object id -CEQ $p[0].id)
    $want = if ($mode -eq 'QA') { 'qa-fixtures' } else { '' }
    if ($n.Count -ne 1 -or (($n[0].features -join ',') -cne $want)) { throw "Wrong features for $mode" }
    [pscustomobject]@{ Mode=$mode; Package=$p[0].name; Features=$want }
}
python -B scripts/qa_native_graph.py --package danmakuvoice-native --bin danmakuvoice-native
if ($LASTEXITCODE -ne 0) { throw 'Normal dependency gate failed' }
python -B scripts/qa_native_graph.py --package danmakuvoice-native --bin danmakuvoice-native --features qa-fixtures
if ($LASTEXITCODE -ne 0) { throw 'QA dependency gate failed' }
```

解析图仅说明源端选包/特性；工件上的指纹及 PE 才能确认实际验的是这枚 EXE。

## 2. 成品 PE：两种模式分别检查

在本机 MSVC/Windows SDK 环境，从两个冻结文件各自运行 `dumpbin /HEADERS <EXE>`、
`dumpbin /DEPENDENTS <EXE>`、`dumpbin /IMPORTS <EXE>`，保存原始结果和工具版本，
每条命令核实退出码。开始、结束两次算同一路径 EXE 的 SHA，核对期间没有更换产物。

| 项目 | 正确证据 / 如何判读 |
| --- | --- |
| 机器与子系统 | `8664 machine (x64)` 与 `2 subsystem (Windows GUI)`。开发阶段的 Windows CUI 产物既非此模式，也可能创建控制台。 |
| 普通 / 延迟导入 | 记两部分 DLL 原名及大小写归并后的数量，并核对 PE 的 `Delay Import Directory`。非空目录必须解析，不得只查普通导入列表。不能仅用 `strings` 或源代码 crate graph 替换 PE 审计。 |
| WebView 主窗 | 两种模式都不应有名含 WebView2、Tauri、wry 的导入；与上述 Windows normal 依赖图交叉检查。直接导入为空不等于运行期没动态加载，也不等于没有 WebView2 的干净 Windows 镜像已能启动。单独的 OBS HTML 保留不等于主窗依赖 WebView2。 |
| MSVC CRT | 静态 CRT 设计下，EXE 的普通和延迟导入都不应出现 `VCRUNTIME*.dll`、`MSVCP*.dll`、`MSVCR*.dll`、`CONCRT*.dll`、`ucrtbase.dll` 或 `api-ms-win-crt-*.dll`。出现则记录实际 DLL/符号及偏离原因，不写“自包含/净机已通过”。Windows 图形、音频、辅助功能等系统 DLL 仍是正常依赖。 |

## 3. 夹具权限与凭据：从每枚对应提交审源码

| 模式 / 入口 | 要证实的边界 |
| --- | --- |
| 常规预览 | 原生 bin 不启用 `qa-fixtures`，不编译其命令解析分支和专用控件；不要运行未知旗标来找反例。默认只绘制；使用 `--offline-engine` 才打开内部新建的临时控制器，不允许输入应用数据路径、连真实房间、调用凭据或打开外部授权窗口。 |
| 合成聊天 `--fixture` | 仅 QA 构建。与 `--offline-engine` 互斥；`--fixture-seconds` 必须依赖 `--fixture`，限 1–1800 秒。明确记为合成场景，不是直播、音频或账号测试。 |
| 场景相位 `--scene-time-ms` | 仅 QA；需 `--scene-only --capture`，不得与离线控制器或聊天夹具混用，限 0–60000 毫秒。这是相位夹具，不是当前允许的无窗口操作。 |
| `--voice-editor-fixture` | 仅 QA；需离线控制器，不能与场景/聊天夹具混用。只创建或编辑固定合成预设，实际写入专用临时库；无凭据、不可改 provider/voice 身份、默认音色或拨号；过期 revision 拒绝。 |
| `--overlay-preview-fixture` | 仅 QA；需离线控制器，不混用 capture/smoke/tray 或其它夹具。进入界面不监听；明确点击启动才绑定随机 `127.0.0.1` 端口，有连接上限、超时与停止回收。不可接 OBS 客户端、读取旧配置或把短期能力网址写入日志。不得在本轮打开浏览器、OBS 或触发控件。 |
| `--synthetic-feed` | 独立 QA 弹幕与归档，不使用调度器或音频，不与下面的核心流程混用。 |
| `--qa-core-flow` | 独立 QA 核心流程。仅同一模拟登录确认后启动独占临时档案、单条合成弹幕和只绑定 IPv4 回环的假提供商，真实调度器完成后逐样本核对内存 PCM；不使用实际账户、扬声器或用户配置。退出后撤下旧会话，等待清理再启动已确认的新会话。无网络代理、重定向或用户指定地址。 |
| 临时控制器 / 配置备份 | 顺着 `bridge.rs` → `OfflinePreview::open` → `Application::new_isolated_preview` 验证只能从内部 TempDir 创建、固定禁网、跳过全局诊断/设备/OBS 探测及 HKCU 自启动查询。普通 v4 导出如已在该提交存在，仅取该离线库、无凭据、目标由短命临时目录控制；不把引擎新增 API 等同于新窗口已接入导入/迁移。 |
| 首次引导 | 当前窗口仅产生 Offline 回执；合成 ticket/UID/房间状态用 headless 控件测试验证；不消费旧快照二维码图/凭据。不声称完成线上 B 站或豆包授权。 |

不能只因 PE 没有某个凭据库就说没有真实凭据访问：共用 core 也支持旧宿主，应检查新壳的
实际可达构造和类型化命令。确认测试/日志没有真实 SQLite、DPAPI 密文、Cookie、API key、
账号导出或正在使用的 OBS/托盘。只接受合成测试提供的状态和已审的回环夹具。
代理变量只是网络提示，不是系统防火墙；旧版实际连接、音频设备、人机交互、IME/DPI 等
均不因本页通过而验收。

## 4. 判断“通过”的适用范围

- `scripts/test-native-workspace-local.ps1`（核对版本 `532e2f4`）固定已核验 FFmpeg，
  从干净快照保存起止 commit、lock 和 6 包独立退出码。它**不是**
  feature-unified `--workspace` 的结果，而且没有启用 QA features。QA 专项须另外提供
  已链接且确认含 `qa-fixtures` 的纯测试证据，不把普通包日志用于 feature-on 分支。
  只从隐藏的命令宿主执行获准的回归；现有两个 libtest 自重启子夹具没有单设
  `CREATE_NO_WINDOW`，不应由无控制台宿主随意启动。手工 Explorer 托盘、物理音频、
  线上登录用例保留忽略，不传 `--include-ignored`。
- 四项 Windows symlink 原测试若仍报 1314，要保留失败、退出码和创建夹具位置；
  目录 junction 补测不能代替符号链接。并发修改或无法确认构建工具链/工件身份时记为
  不确定，不能通过。
- 若工件符合本页，只能称“静态审计的本机离线开发预览”；仍须记录净机、真实硬件、
  完整产品迁移、新旧升级回滚、许可和 MSIX 未验项目。已知 15 项上游材料缺口见
  [发布门](NATIVE-RELEASE-GATES.md)及[逐包材料](native-license-materials.json)。不生成、签名、
  安装或提交 Microsoft Store 包。
