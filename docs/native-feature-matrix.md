# Windows 原生功能对照与验收

## 2026-12-14 · 0.4.0 / 1.4.0.0

[独立修复验证](https://github.com/Ghou133/DanmakuVoice/actions/runs/49138937433) 通过。成品仍需核对正式包、对应源码和原商店提交状态。未把模拟接收、打包或旧版窗口证据视作真实账号和签名升级验收。

## 2026-12-14 · 更新入口

商店版保持系统更新，便携版可识别商店源码标签，源码包不会作为程序下载。模拟旧版、本版、跨主版本的合法标签和畸形标签，核对英文状态控件和操作行为。外部便携版下载未执行。

## 2026-12-14 · 启动接收

| 路径 | 证据 | 限制 |
|---|---|---|
| 商店入口恢复接收 | `ordinary_lake::installed_profile_resumes_once_without_closing_settings_or_undoing_stop` 从临时档案恢复至内存 PCM，点击设置中的停止接收，连续刷新无第二次拨号 | 模拟传输，真实授权有效期及签名包待验 |
| 未完成引导、缺失或不匹配账号和房间 | `saved_room_requires_completed_setup_and_current_account_binding` 验证跳过欢迎页不等于完成，核对静音开关 | 便携版仍需主动连接 |

## 2026-12-14 · 原商店应用升级准备

| 路径 | 已验证 | 待确认 |
|---|---|---|
| 同应用更新 | 模拟 v6 档案直接重开，保留已配置的房间、OBS 选项及网页来源完整地址，不自动开直播。重复占用、损坏库和开机状态变化均有拒绝用例 | 微软签名包原地更新、原有登录状态及开机启动实际运行 |
| 原生商店打包 | `74594a0` 已从源码独立离线重建。包头、文件集合、应用标识及声明与原条目兼容 | 验证包不能提交。仍需更高版本及独立 CI |
| 旧版来源 | 原浏览器来源继续可用，窗口采集按会话启用。按需的一键添加通过注入传输验证 | 真实场景、直播及设备未操作 |

## 2026-12-14 · `05a2f85` 内部包

| 范围 | 已核对 | 未解决 |
|---|---|---|
| 直播间 | 合成档案、两个尺寸、快速离窗，三组 9 个片段通过，`art/package41` | 独立初测发生一次未最小化。现场原触发因素未证实 |
| 其他窗口 | 选定 18 组中 15 组通过，含切窗、布局、换房重试、授权 DLL 和三种启动入口的透明窗 | 音量预览、临时模式失焦、托盘返回后的预览按钮，详见进度 |
| 便携和商店 | 6 文件离线重建逐字节一致。便携包只自动沿用非敏感设置 | 不代表同身份 MSIX 原地升级、登录续用、原场景重连或回退已验收。未推送 |

## 2026-12-13 · 指针快速离开窗口

| 操作 | 修复前 | 修复后定向验证 |
|---|---|---|
| 点击齿轮后经过声音控件立即离窗 | 可能打开声音面板，见 `room40/click41-pre` | 打开设置首页，`click41-post`、`click41-narrow` |
| 点击直播间后移过其他入口并离窗 | `room40/click40-room` 误进通用 | 同一轮继续看到未登录页，湖面持续更新，最小化还原与再次打开通过 |
| 按下和松开落在同一个控件 | 原断言保留输入队列中的悬停，无法证明点击归属 | 直接断言命中第一个按钮、第二个未触发、离窗后无残留悬停。保留原始位移、拖动和孤立松手检查 |

## 2026-12-13 · 直播间换页出画

| 项目 | 已验证 | 范围 |
|---|---|---|
| 旧窗口 | 仍可响应，页面控件类型变化，前台连续 96 帧两侧均无变化 | 经授权只计数，未存画面。原触发条件待确认 |
| 隔离故障对照 | 旧代码在一次错误渲染目标后停在设置首页，修复版在同一注入条件下能显示直播间并持续绘制 | `room40/route2-before-*`、`room40/route3-after-*`，两种尺寸的合成档案。普通包不含注入代码 |
| 自动回归 | 实际点击后同时核对未登录状态、房间号、可见按钮像素、持续变化的湖面、最小化还原及返回重进 | `scripts/native-window/test-room-presentation.ps1` 与 `verify-room-presentation.py`，另有 4 项反例及正例检查 |

## 2026-12-13 · 当前交付 `d82bee7`

下表相对 `E:\AITTS\DanmakuVoice-next-evidence\msvc-20261212`。历史性能和全量页面记录仍见 `2e66958`。

| 项目 | 结果 | 证据 |
|---|---|---|
| 旧 WebView 非空 WAL | 上个交付报 DV-M01 的相同三份合成文件，修复版读取已提交设置，第二次打开未重复沿用 | `art/migration-replay39.png`、`followup20/same-input39` |
| 桌面和商店来源 | 普通及冷重建各 11 次启动，覆盖索引存在与缺失、被占用、重试计数、改选、重开、跳过。24 份合成来源 34 个文件没有被改写。个人设置内容与商店升级待验 | `migrate-ship39-zip-evidence.json`、`migrate-ship39-cold-evidence.json` |
| 焦点、叠加层、编辑与授权 | 10 组普通实窗和 4 组重建实窗通过。含 4 种入口的透明窗开关、20 次图形采集、23 次键盘目标核对、选中草稿切换、读取失败重试、礼物与音量回读、授权窗按需打开与关闭。真实 OBS、登录和中文候选未测 | `art/package39`、`art/rebuilt39` |
| 回归与重建 | 首轮并行 3 项失败，定向与原参数完整复测通过，原因未定。离线重建 6 个文件一致 | `safe-d82bee7.log`、`safe-idle-d82bee7.log`、`validated-d82bee7.json`、`r-recovery/offline-rebuild.json` |

## 2026-12-13 · 首次建档修订

| 场景 | 验证结果 | 证据 |
|---|---|---|
| 已退出 WebView，留下有效的 WAL | `2e66958` 在普通窗口显示 DV-M01，重试仍然失败。原验收使用已写回主库的样本，漏测这一种状态 | `followup20/before38-full`、`followup20/before38-full2` |
| 非凭据设置迁移与恢复 | `de473bf`、`6af21c6` 开发版实窗验证有效 WAL、缺失索引、合成写锁、连续重试、双来源改选。主库与各日志散列和修改时间不变 | `followup20/m38-debug-windows2` |
| 托盘恢复与首次点击 | `23b2b9c` 复现前台主窗无键盘焦点，修订 `20fc53c` 在空焦点时恢复，开发版切窗、首次点击和选区回查通过 | `followup20/focus39-before-1`、`focus39-after-1`、`focus39-after-transfer` |
| 真实用户档案 | 经授权只读核对文件状态和版本。未读个人配置、账号或凭据。真实迁移与签名商店升级待验 | [内部试用说明](NATIVE-INTERNAL.md) |

## 2026-12-13 · 交付包 `2e66958` 验收

下表相对 `E:\AITTS\DanmakuVoice-next-evidence\msvc-20261212`。普通 EXE 和冷重建副本用相同源码与独立临时档案。验收中提到的账号、房间和观众均为合成数据或空档案。

| 功能 | 实测结论 | 证据 |
|---|---|---|
| 普通启动、设置与小控件 | 38 组实窗通过。中文和英文、晨雾和夜幕、1040 × 740 和 780 × 580，系统缩放 200%。与旧版按页面并排，字体与时钟差异分列 | `review-win64/desktop.html`、`review-win64/details.html` |
| 实际点击与交互 | 619 次点击均落在热区，124 次按键和 33 次滚轮核验。重建版另计 28 次点击。快速移回后音量保持，重启读回 34% | `review-win64/targets.html`、`review-win64/fixes.html` |
| 草稿与门槛 | 真实拒写后 77 保持，重试后 88 重启读回。礼物门槛在折叠摘要下展开，输入 10 后无需回车，重开 10 元且免费关闭 | `art/package37/room-change`、`art/package37/gift-threshold` |
| 窗口和授权 | 两种构建共 44 个切窗检查点、6 次授权开关。启动时未加载授权 DLL。未登录。真实中文候选探针失败，只收到了直接键入的 5 个字符 | `review-win64/focus.html`、`art/ime-ship37-zip` |
| 旧版设置 | 合成桌面与商店目录、自动迁移、改选、重试、跳过、重开和指定新档案共 16 次启动。旧库散列一致，无账号密钥继承。真实商店升级待验 | `followup20/migrate-ship37-zip`、`followup20/migrate-ship37-cold` |
| 可见动效 | 120 Hz 屏幕。三段设置操作共 1,077 个变化帧，未捕获整窗空白。鼠标不动的失焦窗口仍出画。合成字幕测量副本主窗此时约 58 次/秒 | `review-win64/frames.html`、`review-win64/motion.html` |
| 透明输出 | 普通、独立、临时、仅本地均可开关，最小化及托盘时仍收到透明像素。16 份 WGC 记录、5 项位置核对与 9 个动效片段。添加到当前场景使用本机模拟端，真实 OBS 待验 | `review-win64/capture.html` |
| 常驻与语音 | 18 轮旧版配对、8 轮普通版测量。每边 24 条计量段合成消息，逐条核对历史、队列及 PCM。实际直播和声卡待验 | `review-win64/original.html`、`review-win64/idle.html` |

## 2026-12-13 · 常驻修订差异

以下路径相对 `E:\AITTS\DanmakuVoice-next-evidence\msvc-20261212\followup20`，均为本批打包前证据。Windows 实窗使用合成档案、程序自身的临时测试窗口和受控输入。

| 功能 | 结果与边界 | 可复核证据 |
|---|---|---|
| 旁边窗口获得焦点，鼠标不动 | 可见湖面继续，合成字幕变化。完全覆盖停绘，移开遮挡自动恢复 | `eye-b1`，`motion35-beside` |
| 设置开合、切页、来回滚动 | 120 Hz 实窗，1040×740、780×580 和开输出三种条件，主窗每秒约 59 次重绘 | `eye-b0`，`motion35-pages`、`motion35-narrow`、`motion35-obs` |
| 采集开关与一键添加 | 透明窗开关整行可点。模拟场景验证复用、冲突、已关闭图层、重试。真实 OBS 待验 | `obs34edge-*`、`en34` |
| 画面编辑与兼容来源 | 「调整画面」打开预览编辑。「画面与网页来源」直接进入完整设置。左右边缘、拖拽、键盘与窗口采集读回均测 | `layout34-0`、`layout34-1` |
| 旧档案首次迁移 | 仅普通启动、新建便携档案。支持仓库旧版 v6 数据库。测试中桌面及商店数据均为合成数据。自动迁移避开凭据、登录态和自动控制 OBS | `migration35/{normal,store,choice,reselect,retry,skip,explicit}` |

## 2026-12-13 · Windows x64 内部试用版 `cff9dad`

证据根 `E:\AITTS\DanmakuVoice-next-evidence\msvc-20261212`。成品 `art/package19/result.json`，离线重建 `art/rebuilt19/result.json`。以下按任务与证据区分，较早候选结果留在原处。

| 任务 | 本次结果 | 范围和证据 |
| --- | --- | --- |
| 空档案、授权与切窗 | 实窗通过。两档尺寸选中姓名，四次切走再切回，最小化还原，键入替换选区，Tab 和 Esc 后回到湖面。仅主动授权时加载独立 DLL | 便携包和重建版共 44 条前台交接记录，6 次开关授权窗。`review/focus.html`。实际候选窗未出现，真实登录未测 |
| 主题与设置细节 | 成品中英文、晨雾和夜幕、1040 × 740 和 780 × 580 八组，实机 200%。保留湖面首页美术，设置有意改版 | `review/{desktop,details,coverage,design,density}.html`。100% 和 150% 是应用级缩放。21 组页面中合成账号、音频和传输另标 |
| 点击与键盘 | 617 次用同名命中框，2 次用「调整画面」可见按钮范围。共 619 次点击、124 次按键核对前台，33 次滚动核对客户区。重建抽查另有 28 次点击 | `review/targets.html` 和 `review/targets.csv`。按键数只含单列的 key 事件。操作成本见[任务分解](NATIVE-SETTINGS-TASKS.md)。未组织真人试用 |
| 动效 | 主包连续帧 455 张。相同时间和弹幕下另比字幕、倒影、下潜、快速反向和减少动态效果 | `review/lake.html`、`review/motion.html`。后者共 24 段 1,089 帧，区分打包实测与开发输入 |
| 规则、声音、房间与恢复 | 普通路径核对阈值折叠、免回车保存与失败留稿、模板撤回、换房、音量拖动、档案重开和确认。合成输入核对 9.9 / 10 / 10.1 元与免费礼物、目标观众、取消试听和旧房隔离 | `review/{tasks,details,repairs,coverage}.html`。18 条熟练路径单列点框、按键、滚动和返回。无实际播音和在线服务 |
| 原生叠加层 | 普通、账号、仅本地和临时四种实窗入口。16 份系统捕获回执，含最小化与进托盘。窗口在屏幕外，非激活，检查隐藏所有者。程序内预览与采集用同一布局 | `review/capture.html`。一键添加、重复使用和冲突提示使用模拟端。未打开真实 OBS 或个人任务切换器。兼容网页默认关闭 |
| 便携与自建 | 38/38 组实窗，53 次启动，程序和授权 DLL 均来自解压目录。空缓存重建六件散列一致，另启动 4 组 | `delivery-release/验收报告.html`。仅内部使用，真实账号、硬件和发布仍待验 |

## 2026-12-13 · 按便携版文件名核对

| 任务 | 实窗与离线结果 | 边界 |
| --- | --- | --- |
| 通用页查看开机设置 | `art/accept/options` 旧候选件出现不支持当前文件名和版本行边距不足。修复后 `art/option19-check` 看到可用开关，原边距与热区断言通过 | 实窗只读。写入、清理、拒绝其他程序和其他档案用内存数据验证 |
| 音量和透明窗缩放 | `art/gain19-alone` 和 `art/resize19-alone` 用同一候选程序，移动本项目窗使鼠标位于客户区内，检查拖动中确实捕获和松手后释放。音量 71 → 34 → 取消回到 71 → 34，缩放 100% → 78% → 83%，捕获图横向 82.71%、纵向 83.47% | 没有移动系统鼠标，未使用全局按键。完整便携包重验单列 |

## 2026-12-13 · 小直播间与异常复测

| 场景 | 已核对 | 证据与边界 |
| --- | --- | --- |
| 一场约 100 条 | 取一小时为例，最小化空闲、最小化零星、失焦可见六条连发、托盘开窗空闲和连续出画。每组 3 对 72 秒，实窗配合合成输入 | `perf/daily16` 和 `review/performance.html`。同功能测量版各 279 条，实际接收端、游戏与声卡待验 |
| 反复进设置、切房和开关输出 | 诊断版六个有效房次，60,000 条历史和内存 PCM 通过，24 段后台主窗无绘制 | `perf/soak17diag` 与 `review/stability.html`。高压故障复现用，不代替日常负载。清理后末三次工作集为 137 至 139 MiB |
| 失败与不确定性 | 首次长测异常退出未定位。第二次为已修复的测试文件锁问题，第三次完整走完。两次失败分别保留 | `perf/soak16`、`perf/soak16trace`、`reply17a.log`、`review/memory.html` |
| 前台窗口归还 | 原测试窗隐藏后仍可占前台，现由测试窗把焦点交还指定主窗。两种尺寸各十次往返并最小化还原，选区和焦点保存 | 重建演练普通程序 `art/check16-fix4-wide`、`art/check16-fix4-small`。真实中文候选窗仍待验 |

## 2026-12-13 · 原生输出与取消输入

| 项目 | 当前状态 | 证据 |
| --- | --- | --- |
| OBS 入口 | 有意改版。一键添加窗口采集为主，旧网页在兼容与高级中。两种尺寸的展开热区及回读通过。真实 OBS 待验 | `art/compat16a`、`art/compat-16.png`、`obs-compat16a.log` |
| 原生透明窗 | 重复打开关闭时实际销毁采集 HWND。PDH 与 DXGI 分列 | `perf/cycle16-proof` |
| 编辑与 Esc | 合成预编辑通过原生 IMM 进入窗口和取消，保留原有草稿、焦点，长按未误退。真实中文候选列表未出现 | `art/tsf16b` 失败，`art/ime16-ui2`、`art/ime16-prefix2` 通过 |
| 分发 | 同一源码独立目录生成的 EXE、DLL 各自相同。交付 ZIP 与空缓存结论另列 | `t-trialrepro2`、`t-trialrepro3` |

## 2026-12-13 · 复拍与晨雾主题

| 功能 | 证据 | 结果 |
| --- | --- | --- |
| 引导、湖面、设置和 OBS 页 | `art/main-after1` | 同一个项目窗口中 PrintWindow 与 WGC 都取得内容。先前失败仍保留 |
| 透明窗和一键添加 | `review/capture-recovered.html` | 专用版 4 种启动方式、共 8 项实窗、60 张主窗截图。添加、重用、冲突用本地回环。真实 OBS 待验 |
| 湖面、倒影、下潜、上浮、历史、观众卡 | `review/lake.html`、`sync/same15-images.csv` | `ff2747b` 对 `d9e7d91` 专用副本，固定消息内容与时钟。双语、两尺寸、两主题 64 张实窗，另有 317 帧连续画面。字体源文件相同。动画相位与光栅化有差别 |
| 晨雾下的历史入口、悬停预览、输入提示 | `art/mist-lettering.png`、`mist-ink-red.log`、`mist-ink-1.log` | 历史和输入提示恢复浅色，保留水面画面及节奏。悬停文字同用水下配色，交互有测试 |
| 主显示模式 | `perf/i15t1`、`perf/soak15q` | 用短测核对窗口与主屏分辨率、刷新率。耗时和资源结果不作为实际常驻结论 |

## 2026-12-13 · 采集方式和画面复核

| 部分 | Windows 测量版 | 结果与边界 |
| --- | --- | --- |
| 普通启动、账号、离线、临时档案 | `art/cap-pilot1/overlay-*` 的正常、最小化、托盘与重开 16 组 HWND 和 WGC | 真实透明窗置于虚拟桌面之外，透明与内容通过，未验证系统任务切换器外观 |
| 一键添加、重用、冲突、不可用 | `art/cap-pilot1/add-window*`，含全屏预览，普通与窄窗各七次 | 普通点击和 1280×720 采集实测，场景为回环模拟，真实 OBS 待验 |
| 位置、暗角、缩放、动效 | `review/capture-early.html` 内 5 组位置和 9 段字幕 | 透明窗 WGC 通过，保留原始帧表、PNG 和 BGRA |
| 主界面和设置页图片 | `qa/audit-cap-pilot1.json` 60 张空图，`art/main-back3` 复现于早期实窗二进制 | 此批主窗图片未通过，`72a6d87` 起逐帧拦截。入口与 UIA 操作结果仍单列 |

## 2026-12-13 · 空白采集复现与 OBS 一键添加

| 路径 | 已核对 | 边界 |
| --- | --- | --- |
| OBS 叠加层 → 一键添加到 OBS | `art/layer2-accept/add-window`、`add-window-small`，每种各 5 个模拟会话，1 次创建、2 次显示。保存回读临时回环端口、覆盖重用、来源冲突和不支持采集的错误 | 真 HWND 和 WGC，远端协议为本项目回环实现。真实 OBS 的识别与最终合成待验 |
| 设置预览、透明窗、网页来源 | `1b7a73a` 之前在本机复现 GL 有画面但 WGC 空白。修正后 `art/layer-first-rel` 的四个状态均有画面，`art/layer2-accept/overlay-motion` 检查逐帧透明度、阴影与到期 | 真实 OBS、跨显卡与系统任务切换器外观仍待验。独立网页授权与兼容网页来源均保留 |
| 湖底、输入与返回草稿 | `art/deep-tone-2*`、`art/art-block1*`、`art/focus-green1`，水下输入恢复，草稿可直接编辑 | 合成收发，真实系统中文候选按键待验 |

## 2026-12-12 · 设置走查与渲染密度

| 范围 | 证据 | 判断 |
| --- | --- | --- |
| 18 组双端走查 | `review/tasks.html`，`tasks/steps.csv`，`tasks/counts.csv`。`afcc1c7` 与 `00c409e` 使用独立 MSVC Release 比较副本 | 同起点实窗点击，合成声音、文件路径和内存 PCM。不能代表真人反馈、官方登录、系统文件选择器或声卡 |
| 直播间号和连送秒数 | `art/number3`、`art/number3-en`、`art/timing-number1`，`number-check5.log` | 无参数程序实窗通过。错误重试按钮位置稳定，未改动真实房间。正在接收时换房和临时输入法候选按模拟通过计 |
| 16 组渲染密度走查 | `density13/index.csv`、`review/density.html`。每点 1 或 1.5 像素，中英文、晨雾夜幕、780 × 580 与 1040 × 740。`qa/check-density13.py` 核对 176 张目标窗口图的客户区尺寸、前台和每步命中 | 192 DPI 物理显示器，调整测试副本的渲染密度。欢迎图在切换语言和主题之前。原生系统 100%、150% 与跨屏仍待验，200% 普通包另核 |

## 2026-12-12 · 设置子页实窗

| 项目 | 本轮判断 | 证据与尚未覆盖的范围 |
| --- | --- | --- |
| 设置入口、声音与直播间 | 有意改版。主窗天空贯穿所有设置页。空房间不重复状态。两种本地服务保存后仍有标识图 | `art/g2-zh-sheet.png`、`art/g2-en-sheet.png`、`art/svc-jump1*`。开发窗口，未启动服务 |
| 草稿与输入 | 模板离屏可定位，错误处直接给修正方法。金额停输保存。五种文案可单句恢复 | `art/draft6`、`art/templates-locate2`、`art/gift1`。系统中文候选仍需确认 |
| 关键词 | 长名不挤操作区。取消试听、保存与撤销、禁止删除在用素材、替换后重开通过 | `art/kw2b`、`art/kw3-s`。真实控件、合成 WAV、隔离选择器和内存 PCM，未连声卡 |
| OBS | 预览编辑入口移出画面，启停使用本次会话状态 | `art/obs-style2`、`art/obs-turn1`。目标窗口采集，非 OBS 联测 |
| 旧版窗口 | 隔离 ff2747b，已补两种主题、两种尺寸、两种语言首页和设置，以及展开规则与服务 | `legacy-ui/start2`、`narrow1`、`compare-rules2`、`compare-sound2`、`guide1`。见 `legacy-only-audio.patch`，操作使用辅助功能，时钟未同步 |

## 2026-12-12 · 设置排版和桌面恢复

| 入口 | 当前状态 | 证据 | 边界 |
| --- | --- | --- | --- |
| 湖面左上与长字幕 | 统一房名基线，正常状态用光点，异常仍显示信息。行首不留逗号 | `bench/header-mid3`、`art/poem-type1.png`、`typo2.log` | 模拟数据，真实窗口 |
| 设置首页、规则、声音 | 有意改版。低频金额默认收起，输入自动保存，等待参数按需展开。试听与默认分开 | `art/type6-rule`、`art/type-v2-sound`、`art/option-t7` | 规则为普通入口。声音为合成配置，未在线试听 |
| 通用、关于、备份 | 有意改版。统一返回、导出恢复等宽、清空另行确认、版本行完整 | `art/general-t7.png`、`art/general-type7..8`、`art/backup-type3` | 清空确认只点离线临时档案。导出与恢复使用隔离选择器 |
| 数据首读与托盘 | 损坏临时库可重试。没有通知区时留任务栏入口 | `art/load2`、`bench/hidden-check3`、`bench/tray-shell-real1` | 无通知区为隔离桌面，未重启真实 Explorer |
| 历史、字幕和透明窗绘制 | 十万条全量读回、切房隔离，定帧对照与绘制批次核对 | [性能记录](NATIVE-PERFORMANCE.md) | 专用测量，真实游戏与 OBS 待验 |

## 2026-12-12 追加的实窗证据

| 项目 | 证据 | 仍待核对 |
| --- | --- | --- |
| 房名、接收与计时 | `bench/root-seen1` 和 `quiet1.log`。模拟连房、真实主窗、三档字体密度的离屏检查 | 真实房间与真实时长 |
| 观众榜、发言人 UID | `bench/rank-ui7`、`bench/rank-ui7-small`、`bench/speaker-card2`。合成榜单与内存 PCM | 真实榜单权限和房管操作 |
| 开播、下播、上一场 | `bench/owner-cycle1`、`bench/owner-console1`。合成标题、分区和错误，前台与失焦切换 | 真实开播及后台接口 |
| 备份、诊断、清档 | `art/backup-v1`、`art/leaf-general3`。临时 SQLite、固定目录文件选择、取消与恢复 | 系统文件对话框及真实迁移 |
| 预设试听与恢复服务 | `art/voices-v6`、`art/wake-win8`、`wake5.log`。实际操作按钮、双回环服务、模拟授权 | 真实设备、线上声音及真实授权 |
| 透明窗编辑 | `art/polish-overlay1`。预览位置、拖动、撤销、保存范围 | OBS 实际捕获 |
| 离线重建 | `r2/offline-rebuild.json`、`art/rehearsal2-rules` 演练版本 | 最终提交须复验 |

## 2026-12-12 的变更与验收边界

| 功能 | 当前实现和证据 | 验证性质 |
| --- | --- | --- |
| 湖面、湖底、设置导航 | 固定时钟的四对湖面和湖底图见 `art/font-byte-match.json`。设置首页、播报规则和声音有意改版，旧功能去向见 [设置走查](NATIVE-SETTINGS-TASKS.md) | MSVC 构建与 Windows 目标窗口 |
| 音量、规则、读法、词典、声音 | 临时 SQLite 重开、失败重试、取消、撤销、只绑定目标 UID、语速和默认声音回读 | 实窗与注入测试分列。无真实在线试听 |
| 开播台、房间、授权 | 未登录可返回账号页，`test-console.ps1` 合成账号标题和分区、拒绝写入，`test-auth.ps1` 按需加载独立授权模块 | 本机回环或隔离窗。未登录、未开播 |
| 采集与隐私 | `test-overlay.ps1` 验证开关与模式，`test-overlay-motion.ps1` 检查实际窗口采集与透明像素，`test-tray-animation.ps1` 混合最小化、恢复与采集 | Windows Graphics Capture。OBS 选窗、合成和真实推流另验 |
| 常驻 | `measure-resident.ps1`、`soak-resident.ps1`、`measure-competition.ps1` | 原生窗口和实际进程计数，测试构建注入消息与内存 PCM，独立合成渲染负载 |
| 下潜、历史、观众详情 | `test-dive.ps1`、`test-viewer.ps1`、`test-viewer-options.ps1`。视角可逆，读音与声音同一保存点，房管默认收起 | 合成用户、临时 SQLite 拒写与回读、实窗切换目标和 Esc |
| 声音浮层与队列 | `test-queue.ps1`。未在首页新增控件，浮层内可查看当前及待播消息，原调度语义不变 | 隔离房间 77 与 78，真实滚轮和 UIA 命中，顺序内存 PCM |
| 发送与表情 | `test-chat.ps1`。发送文字、合成表情、刷新错误与锁定项，按键切包 | Windows 实窗和回环请求计数，中文输入法事件另由模拟测试覆盖 |

## 早期窗口和行为对照

旧版功能基线为本地 main 的 `ff2747b5bf40dc2666fde36343b77f6155193dc6`，较早的内部试用包为 `78301ba`。每行记录实际覆盖的原生入口、控制器、持久化或输出。合成平台、内存音频和离屏窗口的结果分别标注；真实账号、OBS、声卡及操作系统交互的前置条件见[开发队列](NATIVE-REFACTOR.md)。

普通 Release `b54a610` 从空档案经设置、读法、快速切窗、最小化与还原回到湖面；`release-focus-observe-b54a610/focus-summary.json` 记录各步 HWND 与草稿选区。通用、关于和语言切换另有普通 Release 窗口记录。后续合入预设内联保存、OBS 编辑器画面、换房恢复和观众面板动效，逐工单结论以[开发队列](NATIVE-REFACTOR.md)为准。

组合至 `5bef212` 已接入扫码与切房、引导转场、湖底与观众面板、表情包、词典内联音色编辑、服务页和托盘草稿确认。逐项验证入口与剩余差异见[开发队列](NATIVE-REFACTOR.md)。

在 `95950ed` 上，C01/D01 的引导退出与转场冲突已修，C10/C15 的声音页已接同一抽屉，C17/C18 在高级页内编辑五模板及关键词音效。C19/C21/C22/C28 的通用页提供备份、恢复、诊断和版本入口，C23–26 的预览宽度及开播台位置仍在修。C20 的实窗快速切换一次出现草稿截短。组合证据与各页面待验条件见[当前开发队列](NATIVE-REFACTOR.md)。

17 组定向隔离测试在 `78301ba` 上取得 524 项通过、0 项失败、5 项忽略，其中普通原生窗口混合功能套件为 274 通过、2 忽略。声音、样本及档案均为临时测试输入。逐套用例名及提交、FFmpeg 哈希见 `resume-20261210-022916/x64-78301ba/regression/safe/result.json`。源码和发布材料另见[发行门槛](NATIVE-RELEASE-GATES.md)。

存在冲突时采用该版本可执行代码与回归测试，而非恢复下线页面。特别是：发消息独立于开播台；当前有 `60043` 含 voucher 的验证分支；官方豆包网页是独立授权窗口，并非主界面；静音徽章与脱敏诊断均已存在。

表中旧 UI 符号默认位于 `crates/desktop/ui/app.js`；引擎在 `crates/engine/src`，桌面控制器在 `crates/desktop/src`。相同文件名注明 (desktop+engine)。命令只分配一次；不同页面可能复用同一命令（如 preferences.save、rules.save）。无额外命令的行仍是不可跳过的体验门槛。

| ID | 用户能力 | 旧 UI / 符号 | Rust / 辅助代码 | 旧命令（一个命令一个反引号） | 原生对照与失败路径 | 原生状态 |
| --- | --- | --- | --- | --- | --- | --- |
| C01 | 首次欢迎、引导汇总与重开 | renderStep/onboarding.finish | app.rs; bilibili.rs | `onboarding.finish`、`onboarding.reset`、`onboarding.anonymous` | 空目录不请求二维码；只看模式不打开音频或 TTS；--setup 不删除账号；旧匿名入口继续拒绝。 | `09e7e46` 的原版与重建版都从新档案完成首次进入、重开湖面和显式重开欢迎页。`70432eb` 用合成账号验证摘要页完成后启动普通接收。`89b1c1e` 覆盖中英文普通引导及无声音时继续接收。真人扫码见 C02。 |
| C02 | B站扫码、换号与房间 | startQr/poll/commitLakeRoomNumber | app.rs; bilibili.rs | `bili.qr.begin`、`bili.qr.poll`、`bili.qr.cancel`、`bili.use_account`、`bili.logout`、`live.save` | 用户发起才展示 QR；等待、过期、取消、无房间、登出均有反馈；换号/换房使旧请求失效，不使用旧身份。 | `874cfec` 接通扫码及同票本人房间核验；`c8e1cfd` 将接收试用接入湖面。注入测试覆盖取消、换票和迟到回复。 `f87a00f` 两阶段 SQLite 故障与重开已验；`ba221cd` 拦截异账号房间摘要。`7bfe392` 的普通主窗已接持久档案扫码；离屏点击验证显式发起与返回，注入回执后 SQLite 重开确认账号及本人房间，真实扫码待验。 56e4637 接入设置内换号及重新核验，离屏点击和旧票据迟到已有独立回归。 085e52c 从账号设置取消或确认退出，临时 SQLite 重开、接收停收与旧历史失效已验。 |
| C03 | 接收、断开、重连与单独关闭朗读 | updateLive/renderRoomSettings | app.rs; live.rs; event_pipeline.rs | `live.connect`、`live.disconnect` | 模拟网络中断和同房重连；收听开关不等于断开；同一条消息只显示一次，排队语音固定当时路由。 | `5fe35f2`、`32400e4` 验证独立朗读开关、取消及旧事件不补读。`349fef0`、`279ff93` 验证普通窗口进入本人房间及拒绝旧停收。`f901993` 从普通窗口核对 129 条合成消息、停读后的静音、同房第 130 条、旧页锚点及切房后的迟到分页。`22bb376` 通过普通连接按钮和工作线程订阅验证退避、自动重拨、旧连接迟到事件及退避中停收；临时传输保持同一历史锚点。实际平台断线另验。 |
| C04 | 湖面/倒影、主题、后台恢复 | syncLakeReadingProgress/updateLakePeek/revealTheme | app.rs; playback.rs; scheduler.rs | — | 两主题、长中英文、表情、静音、逐字进度/悬停三条；失焦和最小化停界面不停后台；恢复不重播已展示动画。连续帧另验。 | `562db3a` 用内存输出修正字幕和倒影的分母。90 ms 九字样例在 30/60 ms 为 3/9、6/9。`6b7f952`、`9935141` 核对悬停最近三条、同名身份、静止指针与输入焦点。`f62d0cd`、`27b5b14` 接入 Windows 减少动态效果及查询失败退路。`05908bf` 恢复大斜体星期、随主题变化的时段和按分钟更新的日期。离屏时钟覆盖跨午夜。两种主题各有八张普通水面画笔截图，用模拟的前后台切换、说话人和内存播放进度核对字幕恢复。 |
| C05 | 下潜、游标与本场历史 | loadLakeHistory/renderLakeTranscript | app.rs; live_history.rs | `live.history` | 多于100条并有新事件时游标不重不漏、维持滚动锚点；UID与同名区别；换号/房间/场次轮转，晚到表情刷新不重排。 | 64 条分页、旧页接收新消息与迟到分页隔离均有合成回归。`e5a253b` 验证显式返回恢复焦点，等待时 Tab 放弃延迟聚焦。`ce16fc8` 验证全场计数与时长，`ad6c6d1` 验证下潜与返回的焦点边界。晨雾/夜幕普通归档绘制在 780×580、1040×740 各有 Glow 截图，使用三条注入输入。`e066535` 一组改动还原短列表底部留白并加深晨雾统计小字。相同三条合成消息的首行在旧版和修后普通页均约为 y=440。旧图和新图见 resume-20261210-022916/deep-layout。 |
| C06 | 观众列表/搜索与脱敏 | openAudience/maybeLoadMoreAudience | app.rs; audience.rs | `live.audience.refresh`、`live.audience.more` | 离线/未播/不可确定数量分别显示；只按 UID 排除自己、匿名用户不猜身份；分页错误不吞已有列表。 | `6f7c553` 已接通当前会话榜单、搜索和分页。`e6b49d1` 验证 Esc 后鼠标停在入口不会令面板重开。`82c22ed` 验证翻页失败保留行和搜索词、首页刷新后仍可重试，以及换房拒绝旧回执。真实平台榜单另验。 |
| C07 | 观众卡片与专属声音 | renderViewerDrawer/flushViewerAlias/saveViewerVoice | app.rs; rules.rs; storage.rs | `bindings.save`、`bindings.delete` | 从任意消息进入；最近三句及计数取完整历史；UID优先、同名可选、跟随默认不留旧绑定；@ 预填不拆 Unicode。 | `10b7473` 湖底观众卡离屏点选专属声音与跟随默认，核对完整 UID、同名隔离、按名字绑定、过期及切房拒写、SQLite 重开与规则路由。`c4cc3ea` 按名字保存读音，覆盖输入法合成、延迟保存、离开提交、旧修订重试与切房拒写。 1f95d4b、a8fabef 已从原生观众卡验证 @、别名落盘前的提交顺序、UTF-16 截断与键盘输入；实房另验。 197246b 接入观众称呼试听和管理声音的入口；账户与房间范围变化会退役试听。 `92a18c2` 验证键盘打开同名不同 UID 的观众卡、返回动作和原行焦点。 |
| C08 | 本房管理权限与撤销 | refreshViewerModeration/moderateViewer/undoLakeMute | moderation.rs (desktop+engine) | `bili.moderation.refresh`、`bili.moderation.mute`、`bili.moderation.unmute`、`bili.moderation.blacklist`、`bili.moderation.unblacklist`、`bili.moderation.appoint`、`bili.moderation.dismiss` | 假权限矩阵含房主/房管/高管/未知；仅自选接收房间；10分钟禁用；拉黑二次点选；拒绝自身和过期账号，失败不重试。 | b93a39f 已接入普通观众卡与房间作用域控制器，a8fabef 的组合回归包含合成平台管理测试，真实权限待验。 |
| C09 | 发文字、表情包与输入法 | sendChatMessage/chatResponseGuard/renderChatEmoticons | chat_send.rs (desktop+engine); received_emotes.rs | `bili.chat.send`、`bili.chat.emoticons.refresh`、`bili.chat.emoticon.send` | 自有房间而非观看房间；中文组词回车不发送、UTF-16 长度、拒绝过期回应；表情独立发送不动草稿，失败保留，无伪造回显。 | 1dd1f39、08b20e7 接通原生文字与表情，a8fabef 离屏验证中文候选、失败保留草稿、表情权限及发送回执。真实平台与系统输入法待验。 `b9bcd24`、`3849413` 覆盖首次元数据读取、表情图回退、包标签键盘循环、受限项及换房后只发送一次。 |
| C10 | 声音面板、静音与试听 | renderVoicePanel/adjustLakeVolume/updateVolumeControls | app.rs; scheduler.rs; playback.rs | `audition`、`preferences.save`、`audio.test` | 试听共享 FIFO 而不改默认；滚轮/音量水线/静音徽章；零音量有可见提示，无预设可播纯测试音；切换失败保留原声。 | e6a3d48 合入音量、静音与可取消试听队列；984b956 修复键盘事件死锁。真实设备待验。 54f06a4 复现并修复已有 32 个连接时 Fish 按钮不可达，最小及常规面板尺寸离屏点击通过。 `47ccb24` 验证音量归零、恢复及关闭声音面板后键盘重新打开。 |
| C11 | 豆包连接、限流与回退授权 | renderVoiceAddDoubao/finishDoubaoWebLogin | app.rs; doubao_web_login.rs; tts/dobao_auth.rs; tts/dobao.rs | `doubao.qr.begin`、`doubao.qr.poll`、`doubao.qr.cancel`、`doubao.web.begin`、`doubao.web.cancel`、`doubao.resume` | 模拟登录过期、取消和限流；离线禁止外联；恢复不绕过失效登录。独立可选官方授权窗生命周期不能随主窗迁移删除，真人授权只由用户验收。 | 6c0e211 接入按需加载的独立网页授权组件；合成确认、关闭、重试及策略测试已验，c7228a7 的两个构建均生成 EXE 和授权 DLL。真人授权待验。 |
| C12 | Fish 账户、目录与自定义声音 | renderVoiceAddFish/scheduleFishLookup | app.rs; tts/fish.rs | `fish.connect`、`fish.voice.lookup`、`fish.voice.save`、`fish.settings.get`、`fish.settings.save`、`fish.voices.restore_builtin` | 假服务加载内建/自定义/不存在的音色，换词时拒绝旧搜索；目录试听不加预设；当前代理配置适用，不导出凭据。 | 890590d 的临时账号、HTTP、内存 PCM 和 SQLite 验证涵盖密钥拒绝、查找、取消、手动命名、保存和参数生效；真实 Fish 服务另验。生成参数表单在 ff2747b 普通界面没有入口。 |
| C13 | 本地服务路径、起停与所有权 | renderVoiceConnect/refreshLocalServices | local_service.rs; owned_process.rs | `local_services.save`、`local_services.check`、`local_services.start`、`local_services.stop` | 假服务未启动→手动启动→就绪再选；请求取消/超时/退出仅终止本应用拥有的进程，不停止用户自行启动的服务。 | `0985f88` 已验选择、清除、过期拒写、保存失败回滚及档案重开。`1542657` 接入主动检查、启动和停止。临时进程验证已有外部服务及本程序所启进程的不同退出行为。真实服务冷启动待验。 |
| C14 | dots 与 GPT-SoVITS 模型、参考音频 | renderVoiceAddDots/renderVoiceAddSovits/saveVoiceReference | app.rs; tts/dots.rs; tts/sovits.rs; voice_library.rs | `dots.voice.save`、`models.scan`、`references.list`、`references.save` | 本地测试夹具校验配对、语言、目录、参考文本；外部引用不移动；缺模型不选错文件，草稿失败可修复。 | `ae053aa` 离屏按钮到控制器、SQLite 独立重开已核对 dots.tts 新建、参考文本、首选保留、撤销选档及过期拒写。`20c9546` 已验证已有 dots.tts 音色的录音替换、文本修改、缺旧资料补录、过期拒写、失败后重试与 SQLite 重开。`7b1f540` 已验 GPT-SoVITS 模型扫描、诊断和刷新。`826522e` 已验按模型对加载资料、语言选择、添加音色、事务失败回滚与 SQLite 重开。`6d496bf` 已验按已存预设修改参考资料、旧数据补录和失败重试。Windows 系统选档、真实模型推理及听音待手验。 |
| C15 | 通用连接、预设编辑与目录试听 | renderVoiceManagement/renderVoiceInlineEdit/finishVoiceAdd | app.rs; voice_library.rs; storage.rs | `connections.save`、`connections.delete`、`connections.clear_credential`、`connections.probe`、`presets.save`、`presets.delete`、`presets.remove`、`presets.default`、`audition.catalog` | 默认声音、删除被引用预设的事务回滚、编辑语速/音量/名称；试听和添加相互独立，删除最后一项不偷偷换声。 | `5377650`、`7062585` 已验按稳定 ID 编辑、删除、取消、旧修订拒写及绑定回滚。`dcfa705`、`6615ca3` 已验新建和编辑连接及豆包目录。`00e77c2` 的普通目录按钮可以试听已保存和未保存声音，临时 SQLite 重开确认默认声音、连接及预设未被更改。使用注入合成与内存 PCM。 |
| C16 | 名字/正文词/表情词的读法 | renderLakeReadings/commitLakeReadingRow | app.rs; rules.rs; storage.rs | — | 三组平级、各有搜索/增改删；原地回车/离项保存，Esc 放弃，未完成草稿不阻止离页；未配置官方表情不朗读。 | 离屏已验回车、离项、Esc、失败保留、旧回执和 IME 候选；控制器已验分组隔离与排序。`08e521f` 离屏已验三组跨列搜索和观众按绑定音色名搜索。`1e56dbf`、`de13c38` 已验证仅绑定行显示、独立 UID 搜索、从词典选择或解除声音、旧修订拒写及 SQLite 重开。系统 IME 和读音实听待验。 |
| C17 | 消息筛选、门槛、入场及模板 | renderRulesSettings/syncLakeTemplate | app.rs; rules.rs; event_pipeline.rs; bilibili/entry.rs | `rules.save`、`rules.preview` | 弹幕/礼物/醒目留言/上舰/进场：边界金额、等级/门槛、连续礼物合并时间、变量/混排、测试预览不写直播队列；保留原始展示文本。 | `6d496bf` 隔离回归已复验五种模板、只恢复当前项、长多行按钮可达、IME 与过期拒写、礼物合并时间及模拟预览不写队列。真实直播与出声待验。 `d6f2377` 对无 UID 同名观众的不同礼物交易分开计数，可靠交易标识仍可去重；换房可以再次使用相同标识。 |
| C18 | 关键词音效与素材 | renderAssetsSettings/handleLakeSettingsAction | app.rs; rules.rs; playback.rs; storage.rs | `assets.import`、`assets.replace`、`assets.delete`、`assets.audition` | 原文先匹配音效；纯音效无需语音服务，整条计划一个 FIFO 位；替换/删登记后队列、备份对旧托管工件仍有效。 | 素材及关键词显式试听经现有解码器逐样本验证；系统选档与声卡手验待办。 `721b976` 将普通规则设置中的关键词音效按钮接到内存输出夹具。 |
| C19 | 语言、草稿、保存重试 | changeLanguage/mountAutosaves/flushExitEdits | app.rs; ui/autosave.mjs; ui/i18n.mjs | — | 简中/英语即时切换但不改用户内容；刷新保持焦点、滚动、光标；保存失败有重试/丢弃，退出按 request_id 等待，旧请求不退出。 | a616e17 合入离屏退出、重试与放弃、过期保存回执检查，系统 IME 和完整界面中英对照待验。 37ec8ad、e4a00a5 覆盖发言与开播台输入法保护及按当前语言显示结果；全界面读屏与系统 IME 待验。 `d873df4` 用合成事件核对两种语言来回切换后的中文候选、草稿和选区。`4d2ce8c` 从普通设置抽屉验证英语写入临时 SQLite、输入草稿和归档滚动位置保留，以及离开观众卡时保存别名。`267bf8f` 和 `9c88b87` 覆盖从齿轮进入设置前保存别名、SQLite 写入失败后的重试与放弃，以及换房后旧操作失效。 |
| C20 | 托盘、标题栏、DPI、前后台 | titlebar.js/refreshVisibility/boot | main.rs; resources.rs; startup.rs | — | 最小/最大化/还原/关闭、托盘显示/退出、状态保留；中文菜单更新；双屏混合 DPI、不同焦点、锁屏/休眠待真机。 | a616e17 合入托盘、标题栏及 DPI 的离屏检查，含语言切换和焦点。Explorer、双屏和休眠待实机。 |
| C21 | 自启动、配置导出/恢复、旧版导入 | renderLakeGeneral/handleLakeSettingsAction | app.rs; startup.rs; storage.rs; migration.rs; legacy.rs | `startup.set`、`configuration.export`、`configuration.import`、`migration.preview`、`migration.apply`、`migration.cancel` | 先备份后事务恢复；自家配置与显式旧版导入分开、未勾选均不迁移；不扫描旧凭据，素材哈希变化回滚；商店和非商店启动语义分开。 | `45919ba` 的原生导出/恢复已在 `6d496bf` 离屏复验选择与确认分步、旧确认拒绝及恢复失败回滚。`bbd0075` 验证显式导入旧格式，`2d079c2` 用注入的 Windows 后端验证便携自启动。普通账号启动脚本可恢复设置。系统对话框、真实注册表及安装身份待验。 |
| C22 | 隐私、清除与诊断 | handleLakeSettingsAction/renderAbout | app.rs; diagnostics.rs; app_data.rs | `data.clear`、`diagnostics.report` | 仅测试新 --data-dir；清除前确认并检查合规浏览状态，不碰未知/外部文件；诊断音频状态/最近失败含码不含测试用户名、消息、密钥。 | `6d496bf` 已复验原生诊断入口、隔离状态码投影及敏感内容排除。`8614b16` 覆盖清除失败的回滚与重试，`8ff8737` 核对用户确认及自启动项的所有权。真实环境诊断及系统注册表另验。 |
| C23 | 开播、下播、标题/分区和状态 | startBroadcast/stopBroadcast/saveBroadcastForm | broadcast.rs (desktop+engine); broadcast_sessions.rs | `bili.broadcast.refresh`、`bili.broadcast.start`、`bili.broadcast.stop`、`bili.broadcast.update` | 假房间仅自己的；待播标题原地变更，失败不清草稿；下播不停止接收；摘要未知时不虚构人数/时长，不自动重放写请求。 | 203b3d1 已合入本人开播台，离屏修改标题与分区后开播，模拟回执核对下播后仍接收。真实平台待验。 `b3f4a12`、`88f03fd` 验证普通设置入口、40 字限制、读取模拟本人房间时平台写入次数为零。 |
| C24 | 人脸验证与推流信息临时显示 | beginLakeFaceWait/scheduleLakeFaceWait | broadcast.rs (desktop+engine); broadcast/risk.rs | `bili.broadcast.face.check`、`bili.broadcast.credentials`、`bili.broadcast.forget` | 60024、60043带/不带 voucher 对应不同状态机；超时/换号/换房取消，最多一次自动续开；模拟字符串仅在明确操作临时展示，关面板/换号清理。 | 203b3d1 合入可查询验证的限时展示、仅一次续开及不可查询时的手动处理；真实手机验证待验。 |
| C25 | OBS 配置、连接、码率、联动 | testObs/launchObs/renderObsLinkSection | app.rs; broadcast.rs; obs.rs; obs_process.rs | `obs.save`、`obs.password`、`obs.refresh`、`obs.test`、`obs.launch`、`obs.bitrate.get`、`obs.bitrate.set` | 只读探测和显式写分离；Simple 读写后回读，Advanced 不冒充可写；已在推流不覆盖输出；本地进程检测和远端 host 区分；失败不回滚 B站结果。 | `95d6723` 的 OBS 设置在 `6d496bf` 离屏复验单字段修改保留其他字段、过期拒写和 SQLite 重开。 a4e80b8 已合入原生连接测试、Simple 码率写后回读、Advanced 限制、过期回执和活动输出保护。真实 OBS 与进程联动待验。 203b3d1 合入显式启动、密码保存、联动回执和活动输出保护，模拟平台及 OBS 已验。真实 OBS 待验。 |
| C26 | OBS 叠加层、同步、预览 | addOverlayToObs/lakeOverlayApply/saveOverlayTitleForm | overlay.rs; obs.rs; broadcast.rs | `overlay.save`、`overlay.title.save`、`overlay.token.reset`、`overlay.test`、`obs.overlay.add`、`obs.overlay.sync` | 未启用不监听；回环白名单内资源，最小 SSE 数据；手工添加与自动只修复已有来源区分，不能启用隐藏源；拖动、缩放、双击、预览、暗角和历史清晰度分别比对。 | 203b3d1 合入叠加设置、拖动缩放、托管来源同步与关闭时清理。合成回环及注入 OBS 测试已有证据，真实 CEF 画面待验。 `564eef3`、`714ae0d` 验证暗角、历史行清晰度以及只改副标题后重开档案。`137b571` 接入画布内改字、取消、失焦提交及拖动节流保存，测试覆盖旧回执。旧页面的宽屏、竖屏和超宽屏离屏回归通过。生产叠加页和字体与旧版逐字节相同，合成浏览器帧与真实 OBS 分开验收。 |
| C27 | 队列与旧命令的兼容边界 | pendingLiveJobs/handleAction | app.rs; scheduler.rs; audio.rs | `queue.stop`、`queue.jump`、`queue.skip`、`queue.clear`、`devices.refresh` | 保留调度语义、设备切换和状态；不是把已从湖面去掉的队列/跳过按钮重新放回。旧后端控制面不等于当前 UI 必须新增入口。 | 0377a4c 验证取消试听后的再次播放。调度器、旧命令和原生入口共 13 项定向检查通过，实际声卡切换待验。 |
| C28 | 版本/官方地址与系统对话框 | renderAbout/lakeVersionState/handleAction | main.rs; updates.rs; package.rs | `external.open` | 仅允许既有白名单目的地；商店版本由 Store 更新，不下载运行未验证二进制；Windows 原生文件选择、剪贴板、托盘及退出握手不由 engine 替代。 |  fc97332 已合入简中/英文关于页与官方地址白名单；离屏覆盖 Store 和 GitHub 渠道，系统实际打开及其他系统交互另验。 d5215bc 和 a616e17 覆盖注入的文件对话框、剪贴板成功/失败与退出保存；实际系统集成待验。 |

C16/C20 普通入口补证：ff2747b（旧版离线引导完成标记使用临时夹具）和 78301ba（普通空档案）实际进入词典，UIA 选区及草稿在两次窗口切换与最小化还原后均保留。前台 HWND 和实际窗口截图见开发队列的 F01 检查点。C16 的空态说明及三组示例于 8e30793 接入；4cf1bd6 另覆盖异步写入期间的草稿，排版验收仍在进行。
普通入口的后续证据（详细路径见开发队列）：C01 全窗引导 ca57b6b，C04 场景 12 个相位 dfbd1d4，C09 输入框和按钮系统坐标 7f59608，C10/C15 声音管理/添加/目录试听 78120f7，C16 两语言实窗 2cdc082，C20 窗口标题 415d388。7739034 的 17 组安全隔离回归 529 通过、5 忽略。系统 IME、跨屏及真实设备另验。

## 验收方式

1. 用 `python scripts/native_parity.py` 按上述固定提交抽取 Rust 分派命令并检查分类是否漏项或重复。这个检查不执行动作，只证明表的静态覆盖。辅助壳层 IPC 包括 `snapshot`、`dispatch`、`check_update`、`ui_activity`、`finish_exit`；需验证安全快照的增量修订、异步排序和退出握手，而非照搬 Tauri。
2. 旧行为证据：`crates/desktop/ui/*.test.mjs`，`crates/desktop/src/app_tests.rs`，`scripts/test-ui-{chat-send,moderation,broadcast,broadcast-focus,audience,lake-redesign,lake-redesign-obs,lake-settings,lake-voices,localization}.cjs`，`scripts/test-overlay-{reconnect,retention}.cjs`。浏览器夹具是旧 UI 对照，不是原生实机通过。
3. C09/C23 已有无外部动作的 `crates/native-interaction` 状态机单元测试。原生控件、系统 IME、焦点/选区、控制器接线和模拟 I/O 的集成测试仍需单独证据。对每一行登记测试名、基/候选提交、环境、原生屏幕/动作和结果，再改状态；仅通过状态机不能勾选整行。
4. 视觉跑晨雾/夜幕、780×580/1040×740、至少两档 DPI、中英文与长文本；动画需完整连续帧，静帧不证明过渡。涉及实机的双屏、运行中设备/休眠与用户可听反馈必须标注机型和限制。
5. 身份和数据测试用合成 SQLite/素材目录、测试服务、临时键值/替身。真实 B 站/豆包 QR、真实发言/封禁/开播、已签名 Store 升级只留用户验证；不将账号、登录材料、弹幕、诊断原件或真实配置纳入证据包。

## 首版范围

首个可试用版本从空配置启动，旧配置自动接手不作准入条件。优先验 C01–C03、C05、C10 与相关取消边界的端到端链路；测试夹具、真实账号和最终安装仍区分记录。

## 历史分项验收记录

- C04/C10/C19：原生控件从安全快照读取、以受限命令写入独立临时配置；切换晨雾/夜幕、中文/English、播报开关、静音、主音量。无头 egui 测试用实际布局和指针事件操作五类控件，也验证等待时不发新意图；不是 Windows 视觉/IME 全流程结果。
- C19 普通设置入口（`ordinary_settings_alias_failure_*`）：在观众卡输入读法后点主窗齿轮，真实后台写临时 SQLite 被触发器拒绝；卡片关闭、设置显示未保存提示。同一会话重开原卡仍可看到草稿，放弃后重开数据库无该读法，解除故障并重试则仅保存原姓名的读法。测试另将真实失败回执延迟到切房并打开同序号、不同姓名的卡片后投递；旧草稿未出现，也未写入数据库。读法按姓名而非 UID 保存；未验证跨重启恢复草稿或系统 IME。
- C10/C11–15：原生声音面板读取完整快照的真实预设、默认 ID 和连接状态；未配置、授权失效、暂停、服务端点变更与本地就绪分别显示。空目录不造声音；不执行在线试听、启动本地服务或切换预设，仍不能算服务迁移完成。
- C05/C07：原生湖底按需要在同一离线控制器读取强类型页；按序号定位、四页上限（每页 64）、收到新消息保持锚点；点用户名显示三句及总数。自动化覆盖首末页、元数据刷新、迟到回复、同一名字不同 UID、独立临时控制器真空档案；观众声音绑定的后续验证见 C07；真实直播及表情图形/长句排版待验。
- C09/C23：无网络输入 reducer 已验证 UTF-16、输入法消费键、过期回执、标题/分区、字数和控制字符、语音表情 token 限制与草稿保护；未把该 reducer 的测试等同于主窗实际交互。
- C01/C02/C11：离线原生向导展示欢迎、房间、语音选择、豆包扫码状态及摘要；无账号/房间时不放行。按钮测试使用合成回执验过期、取消和旧代次，实际空档案不显示伪造二维码，不写完成标志，不开始接收。未执行真实 B站或豆包授权。
- C16 的三组读法已接入独立临时配置：搜索、增加、行内编辑、删除；通过原有 rules.save 执行合法性验证，陈旧修订或旧值不吻合拒绝保存，失败保留草稿。已验证重名替换与原 JS 同顺序、超长规则拒绝后原数据不变、输入法提交/回车/Esc。未覆盖观众声音绑定编辑及真实用户数据迁移。

### 第二轮离线验收补充

- C01/C02/C11：带票据与单调时限的原生引导离屏回归 7/7；账号及房间变化会退休旧请求，确认与同一票据快照须原子交付。默认入口仍返回离线，不承诺真实扫码、账号写入或完整首次启动迁移。
- C15：专用原生 QA 音色抽屉以固定虚构预设测试名称、语速和单音色音量；实际 SQLite 写入与回读、版本冲突和重复提交均有离屏测试。常规预览不预置测试音色，不拨号、不做试听或更改默认。
- C21：隔离配置的 v4 JSON 导出已接入原生设置。核心字节回读与临时文件回收 3/3；实际控件离屏验证显式导出、位置默认隐藏、不调用系统打开或剪贴板。旧用户目录、生产备份、自启动、文件选择、导入恢复未迁移。
- C26：原生 QA 抽屉可手动开启仅本机的空 OBS 预览；实际 HTTP/SSE 测试确认端口、令牌、时限、连接上限与关闭。默认构建不接收 QA 参数，夹具不会启动或连接真实 OBS，也不会读取配置；没有实际浏览器或 OBS 窗口验收。
- C04/C20：四项湖面时间轴校准加一项减少动态效果回归已过，离屏节拍验证切换焦点、最小化和动画结束后不续约。窗口 GPU 连续逐帧效果、不同 DPI 与 IME 实操仍待验。
- C17：六个播报开关与礼物、醒目留言门槛已接入原生离线设置，通过临时 SQLite 回读。礼物合并设置见开发队列 N72-G。
- C17：`25525f9` 逐类核对礼物、醒目留言、上舰和进场的旧版默认值，离屏保存与单项恢复后回读临时 SQLite。模拟中文候选加 CR/LF、旧版本按钮和旧写入请求均有验证。`6a63cae` 从原生规则页手动检查五种固定样例，复用保存后的规则规划器并维持队列与档案；平台输入与实际听音仍待验。
- C15：`928d418` 原生声音列表可通过当前版本切换已保存的首选音色。离屏同名预设按 ID 选择，控制器回执决定默认标记，SQLite 重开确认按服务记忆。连接创建、声音服务唤醒、试听和真实账号仍待验。
- C18：原生关键词音效页已接入导入、替换、移除和规则编辑。绑定保留稳定素材 ID，移除规则保留素材，仍有引用的素材无法移除。临时档案与离屏验证覆盖取消选档、过期版本、输入法候选和配置回读。`32a7aba` 对纯音效与已准备计划逐帧验证内存 PCM。系统文件对话框、原生试听入口和实际声卡另验。
- C01–C03/C05/C10：`0a0f295` 在 `--qa-core-flow` 的原生控件离屏联测中，验证模拟确认后同一条合成消息入档、实际队列任务完成以及 480 帧逐样本核对的非静音内存 PCM。退出撤下旧界面结果；引擎另卡住回环回复并验证停止/重登不接受旧标签。独立 `--synthetic-feed` 仍只看弹幕；实际 B 站账号、语音服务、可听输出与安装待验。
- C01/C02：原生扫码的控制器接口接受实例所属的不透明票据，只返回二维码像素和安全阶段；账号已保存与本人房间已确认分别报告。独立临时配置和假传输回归覆盖新旧票、取消、查房超时、同代改房及宿主任务中止后的清理。原生主窗未接实际平台；独立非默认 `native-login-trial` 只允许主动开始扫码并使用空白临时资料，尚未人工验真；普通离线预览不允许联网。
- C01–C03/C05/C10：当前 `--qa-controller-login` 把原生主窗的真实扫码控制器（假传输）接上合成弹幕、归档和同事件的 480 帧内存 PCM。无房不接收；撤销或同房重试不复用房号显示、归档和回执；关窗先收回授权再清理。不算通过实际 B 站接收、重连、TTS 或声卡验收，普通入口不包含此 QA 链路。
- C02/C03/C05（N71-E）：`0c6663f` 的 Windows x64 本机 `--qa-controller-receive` 模拟包已静态核验，Windows 离屏联测通过。模拟核验后用真实引擎接收五类固定合成事件并归档；断开保留这 5 条，手动重连在同一会话只追加 1 条；撤销或重新核验相同测试房间后不显示旧档。此件只看弹幕，不使用真实账号或平台接收，不执行 TTS、不生成 PCM、不打开声卡、不使用 OBS。这与上面的内存 PCM 夹具分开，不代表 Windows 窗口手验、真实接收或声音验收已通过。

- C21：`45919ba` 普通配置恢复使用用户选定的文件，保留确认、凭据排除和事务回滚。临时数据库及离屏测试覆盖修订冲突、取消、重复确认保护和已审文件更换。旧数据迁移、自启动与系统选档手验待续。
- C22：`5dec42e` 接入脱敏报告与显式复制，`8bb88ed` 在默认内部预览和组合特性中均可编译。隔离回归包含报告生成及原生桥接；实际剪贴板手验待续。
- C25：`95d6723` 原生保存联动开关、自动启动、主机、端口和程序路径，离屏部分编辑及 SQLite 重开已验证。OBS 探测、启动、码率、联动执行仍待实现或验收。

### 真实扫码与后续接收：待本人验收

- C02：`41d1eb0` 在源码中为非默认 `--native-login-trial` 提供独立本机打包和静态核验入口。只在对应本机包完成构建及静态核验后交付试用；真实扫码与本人房间核验仍待本人操作。普通预览和模拟 QA 不接入此路径；该扫码试用本身不接收弹幕、不播报，不是 Store 发行。
- 未来真实端到端验收顺序：本人从空白临时档案主动扫码，先区分「账号已保存」和「本人房间已核验」，再在具备真实接收入口的后续试用件里显式连接同一已核验房间，核对一条实际平台弹幕的水面与湖底记录。随后核对重连不重放、取消不再接收、换房／重登不混用历史。合成注入不能作为实际平台证据；本人另行明确选择测试声音前，不启用播报、TTS 或音频设备。
