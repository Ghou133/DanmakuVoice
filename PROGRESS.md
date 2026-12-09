# 唯一进度记录

## 账号退出、开播台与 OBS 叠加层

- `c1b5439`、`085e52c` 让账号设置显示退出确认。离屏实测取消、确认、关闭再打开 SQLite；合成控制器实测旧账号及旧修订被拒绝、凭据和偏好写入故障回滚、停止当前接收并撤下其历史。修前离屏断言与修后 5 项控制器、1 项窗口测试在 `native-account-logout-56e4637`。
- `203b3d1` 整合开播台和 OBS 窗口交回的 13 笔提交（至 `1ef7f4f`），并保留原生账号的会话识别、退出握手、诊断回执和登出确认。独立窗口用模拟端核对平台成功、OBS 联动失败时的显示与现有输出保护。叠加层网页与 ff2747b 的 Git 差异为空。
- 新内部包、源码和重建见发行门槛。组合回归 409/0/5，全仓 924/4/14（通过/失败/忽略）。真实扫码、直播、OBS 联动、系统输入法候选窗、真实音频仍需本人验收。

## 原生观众列表、系统集成与账号设置

- `0f2bf38`、`f53c772` 和整合提交 `6f7c553` 将公开观众榜接入正在接收的湖面。两份 Windows x64 Release 均用临时档案核对无参数启动、引擎就绪、7 种账号窗口和 5 种离线窗口启动场景。隔离回归 391 通过、0 失败、5 忽略。全仓 914 通过、4 失败、14 忽略。构建与源码路径见发行门槛。
- `a616e17` 合入原生托盘、窗口控制、退出保存握手和系统对话框处理。`279ff93` 将停收请求限定到发起时的连接；即使在同一房间重连，旧按钮也不能停止后来建立的连接。`03e1df2` 组合验证格式和两组严格 Clippy 通过，隔离回归 398 通过、0 失败、5 忽略，全仓 920 通过、4 失败、14 忽略。两次全仓失败均为创建符号链接时的 Win32 1314。原始日志分别在 `native-audience-gate` 和 `native-system-room-merged`。
- `56e4637` 从设置打开换号或重新核验。进入页面时等待用户点击登录；返回设置会撤下旧票据。离屏设置点击与迟到回执测试 2 项通过，组合特性严格 Clippy 通过。该干净提交的独立目标目录隔离回归 399 通过、0 失败、5 忽略。修前缺少入口、测试编译修正及修后证据均在 `native-account-settings-03e1df2`。

## 湖面播报、重新连接和 OBS 设置

- `3453885` 修正先到弹幕仍在朗读时，后到进场消息抢占湖面的问题。初始朗读和只看转朗读各跑一遍，核对同一合成事件、队列任务、480 帧内存 PCM 和两条历史。证据在 `room-speech-01f21b3`。
- `a4e80b8` 已整合原生 OBS 连接、Simple 码率写后回读、Advanced 限制及旧修订拒收。C25 独立测试 14 项通过。关于页已随 `fc97332` 合入，合并时复跑关于页和设置 11 项通过。真实 OBS、Store 身份和系统打开效果待人工验收。
- `a4e80b8` 内部 Release、对应源码和离线重建见发行门槛。15 组隔离测试 386 通过、0 失败、5 忽略。全仓 911 通过、4 失败、14 忽略；四项在创建 Windows 符号链接时返回 1314。两份程序均已完成普通启动和模拟配置的 UI Automation 检查。
- `349fef0` 在账号窗口设置中恢复本人已完成引导房间的连接按钮。修前在已完成的合成档案上离屏找不到控件；修后从实际点击验至控制器，过期修订被拒绝。覆盖房主不符、未完成引导及离线模式。三组隔离回归 201 通过、0 失败、2 忽略，组合特性严格 Clippy 通过。证据在 `room-reconnect-a4e80b8`。当前打包件对应前一提交 `a4e80b8`。

## 普通账号进房、停收和归档隔离

从 e0bb890 复现已核验房间仍收到离线窗口拒绝。1c6b7ae 和 70432eb 接入普通控制器和原生摘要页；离屏点击传递当前 UID、房间、修订和朗读选择，过期选择拒写。合成接收端验证消息入档、取消、停收和重试。70432eb 的 fmt 与两组严格 Clippy 通过，隔离回归 372 通过、0 失败、5 忽略；全仓 904 通过、4 失败、14 忽略，仍是四项符号链接 Win32 1314。证据在 room-entry-e0bb890/gate-70432eb。

b816d7f 验证切房后旧接收句柄保留自己的归档标识，普通分页拒绝旧游标。首次共享 target 的筛选命中零项，独立 target 实跑通过。首次精确名单漏列九项，a220d13 补齐后 12 项通过，零失败、零忽略，证据在 room-isolation-70432eb/safe-confirmed。真实服务与声卡尚未验收。当前内部构建仍对应 7bfe392。

## 2026-12-09 普通主窗在独立持久档案内扫码

- 基线 `49f0a82` 的普通已保存档案拒绝本地预留二维码票据。`0af6bff` 新增显式账号入口，复用既有票据、取消和账号保存，只持有同一档案的一把排他锁。普通离线模式依旧离线。
- `7bfe392` 将该入口接入普通湖面引导，内部包附“打开账号引导.cmd”。打开窗口或点击欢迎页的“开始”只显示下一步。点击“开始哔哩哔哩登录”才触发平台请求。测试以离屏按钮和未启动的传输核对发起与撤销，另向真实控制器注入合成确认，验证关闭后重开保留本人 UID、房间号且旧票据失效。
- 证据目录 `E:/AITTS/DanmakuVoice-next-evidence/saved-login-49f0a82`。定向控制器 24 通过；隔离脚本 371 通过、0 失败、5 忽略。全仓 903 通过、4 失败、14 忽略，四项均为 Win32 1314。fmt 和两组严格 Clippy 通过。原始失败测试、首次测试构建错误和两次 Clippy 报错均保留在证据目录。正式扫码、普通接收接入摘要页以及从接收到可听输出仍待验。两份 Release 均完成账号/离线两种模式各五次启动、无参数启动、素材核对；哈希及源码包见发行门槛。

## 2026-12-09 引导恢复、本人房间和活跃会话朗读

- `06fd97a` 让引导选择和完成状态等待 SQLite 成功，`f87a00f` 分别原子保存已确认账号和已核验房间。合成档案的 SQLite 触发器复现了失败后的内存或数据库半写入；已用失败、重开、重试和成功路径回归。
- `ba221cd` 拒用上一账号的房间；`c8dd8b2` 重开引导时显示当前房间和声音。归档 `native-onboarding-8d6058e` 内保留修前失败与修后日志。`2c2ef30` 修正 QA 枚举体积，发行门槛记录该提交的交付和重建结果。普通及重建 EXE 都验证了从保存配置实际进入对应引导步骤。
- `32400e4` 修正已接收房间完成引导时的朗读切换。旧控制器返回完成后，下一条合成消息仍为仅显示。修复后同一接收器依次得到实际入队及仅显示结果，断开优先时不写完成。证据 `native-active-onboarding-2c2ef30/before.log` 和 `final.log`，定向 5 通过。此提交晚于上述内部包。

- `a9e9fce` 把一般引导的连接和完成写入绑定到原账号、房间、接收代次和停止请求。旧版本可把同房接班会话认成自己的启动成功；已用持锁的内存接收器复现，并验证迟到请求不会写入完成。定向 8 通过。
- `3fec2e5` 修复普通窗口空闲时控制器线程阻塞在同步收件的问题。原实现即使有已经就绪的后台任务，也要等下一次 GUI 操作才能执行。保留单线程、容量为 1 的命令队列，等待用户输入期间继续调度 Tokio。桥接模块 21 项通过，其中含关窗时已接纳的配置写入和无需 GUI 操作的后台唤醒。独立证据在 `native-bridge-idle-a9e9fce`。
- `32400e4` 和 `a9e9fce` 的隔离回归分别为 365 和 367 通过，各 0 失败、5 忽略。前者全仓命令误配回环代理和 FFmpeg 路径，中止卡住的测试；后者全仓重链接撞到仍占用的测试二进制，报 LNK1104。保留两次原日志。整合提交 `3fec2e5` 单独复跑，两组严格 Clippy 和 fmt 均通过，隔离回归 368 通过、0 失败、5 忽略。同提交全仓 890 通过、4 失败、14 忽略，四项均为测试符号链接的 Win32 1314。日志在 `native-bridge-idle-a9e9fce/gate-3fec2e5`，该轮 TEMP 零残留。

## 2026-12-09 独立配置、湖面分行与观众分页

- `3a9bf10` 引入独立配置目录、单写者和跨启动恢复确认隔离；`46d626f` 修复欢迎页保存已入队时立即关窗导致的丢失，`74fd9e7` 补齐旧偏好及 SQLite 回读测试。严格 Clippy 首轮发现引擎测试夹具漏填字段，修正后工作区及组合特性均通过。
- `09e7e46` 普通内部包附“使用独立配置.cmd”。UI Automation 在隔离父目录分别操控交付和源码重建 EXE，点击保存、重开湖面、显式重开引导三次启动均成功。SQLite 启动页选择为 true，账号引导完成仍为 false。另用 SQLite 写锁挡住一次已接受的保存，点击后观察到控件禁用，再向该进程发送关窗消息；180 ms 后释放锁，实际退出并重开验证值保留。测试没有使用默认用户目录。
- `09e7e46` 的 14 组隔离回归为 350 通过、0 失败、4 忽略；工作区 880 通过、4 失败、14 忽略。四项失败全部是已有 Win32 1314。
- `b10be91` 修复湖面字幕折断连续下划线、开头空格分行不一致。两种语言均用 `ff2747b` 的 lakeLettersHtml 直接取基线。离屏场景包全部通过。
- `279175e` 修复已取完观众名单时迟到的“更多”重抓第一页。模拟时钟验证 50+1 行保留、原定 30 秒刷新，观众模块 8 通过、1 项真实平台测试忽略。
- 最终冻结 `279175e` 通过 fmt、两组严格 Clippy；15 组隔离回归 359 通过、0 失败、5 忽略，全仓 882 通过、4 失败、14 忽略。四项仍为 Win32 1314。交付件实际测试双开提示与 SQLite 写锁期间关窗；交付和源码重建两份 EXE 各验三次独立配置启动、无参数临时启动及 smoke。哈希和路径见发行门槛。

## 2026-12-09 词典声音与只看切换朗读

- `1e56dbf` 补回有专属音色但没有读音的观众行。离屏在旧逻辑下按音色搜索找不到同名 UID 行，修复后 11 项读法测试通过，包括历史名字及无昵称的 UID。`de13c38` 复用观众卡的声音选择器，通过原生词典修改或解除指定绑定，临时 SQLite 重开验证保留读音、同名身份、失败回滚和过期拒写。
- `213668b` 的 14 组隔离回归 340 通过、0 失败、4 忽略，全仓 872 通过、4 失败、14 忽略。`9dbcbc5` 补上最后一页和状态通知关闭交错的复现，接收宿主 12/12；整合隔离回归 343 通过、0 失败、4 忽略，全仓 873 通过、4 失败、14 忽略。两次全仓各有四项原始 Win32 1314。词典整合内部件和源码见发行门槛。
- `5fe35f2` 普通已启动的只看会话可显式挂接播放队列。旧路径会停收再重连；修复后开启、关闭、再开启朗读保持同一控制器与历史游标，只看期间已接收的事件重放不触发补读。注入存储失败后继续只看，原有独立只看试用拒绝挂接。引擎直播组 55 通过、2 忽略，控制器定向通过。干净提交通过 fmt、工作区严格 Clippy 及原生组合特性严格 Clippy。14 组隔离回归 345 通过、0 失败、4 忽略，全仓 875 通过、4 失败、14 忽略。四项符号链接夹具均报 Win32 1314，TEMP 零残留。两份 EXE 均通过无参数启动及独立 smoke；完整 SHA-256 和路径见发行门槛。真实设备和真实房间待验。

## 2026-12-09 空配置启动与接收中断

- `08e521f` 干净提交的隔离回归 339 通过、0 失败、4 忽略。全仓 871 通过、4 失败、14 忽略。
- `0bd4fa8` 的普通内部版无参数启动会打开首次欢迎和隔离控制器。旧 EXE 无参数启动时只出现首帧。新 EXE 无参数、显式 `--setup` 和源码包重建 EXE 无参数均读到引擎快照、正常退出，TEMP 零残留。隔离回归 340 通过、0 失败、4 忽略，全仓 872 通过、4 失败、14 忽略。两次全仓的 4 项失败均为 Windows 创建符号链接时报 1314，涉及 FFmpeg 缓存、本地服务日志、诊断日志和音色库。构建摘要见发行门槛。
- `213668b` 修复接收状态通知中断后在后台停止期间仍显示上一页的问题。临时授权、注入传输与受控停止重现旧行为。修复后接收宿主定向 11/11，含中断与显式停止交错、迟到页和同房重启。

## 2026-12-09 原生移除音色与读法搜索

- `7062585` 在已保存音色的编辑器提供二次确认，取消、离开编辑器或修订变化会使确认失效。复用旧版移除事务；已绑定时恢复原默认和音色，移除最后一个默认后保留明确清空状态。合成 SQLite 重开与离屏按钮均已验证。最初新增测试夹具漏填历史用户名字段，补齐后定向复测通过。
- `7062585` 干净提交通过 fmt、工作区和组合特性严格 Clippy。14 组隔离回归 338 通过、0 失败、4 忽略。全仓 870 通过、4 失败、14 忽略，四项符号链接夹具均报 Win32 1314；两轮 TEMP 零残留。
- `08e521f` 修复读法搜索中已绑定音色名和跨列文本不匹配。原生离屏在旧逻辑下复现输入音色名后观众消失；修复后 11 项读法测试通过。按名字绑定的声音与同名 UID 绑定分别核对。

## 2026-12-09 GPT-SoVITS 参考资料

- `826522e` 的干净提交通过 fmt、工作区及组合特性严格 Clippy。14 组隔离回归 335 通过、0 失败、4 忽略。全仓 868 通过、4 失败、14 忽略，四项符号链接夹具均报 Win32 1314；两轮 TEMP 零残留。普通版与源码重建件均从空档案读取修订 1、退出 0。
- `6d496bf` 把已有模型预设的参考录音、文本及语言接到原生声音列表。缺资料的旧预设可从已存文本补录，原文件路径、名字与调音由临时档案重开核对。修改前复核稳定预设 ID、连接、模型对、原参考资料和配置修订；取消选档无写入，缺文件可重试。下一项核对原生移除音色的确认与引用回滚。

- `6d496bf` 的独立目标目录通过 fmt 与严格 Clippy。14 组隔离回归 336 通过、0 失败、4 忽略。全仓 869 通过、4 失败、14 忽略，四项符号链接夹具均报 Win32 1314；两轮 TEMP 零残留。

## 2026-12-09 本地服务安装目录与模型目录

- `0985f88` 接入声音页的 dots.tts 和 GPT-SoVITS 安装目录选择与清除。复用旧版安装结构校验和 `desktop-paths.json` 原子保存。隔离控制器覆盖无效目录、重命名失败回滚、重开、旧修订拒写。离屏按钮覆盖取消、失败重试和清除。系统对话框和真实服务起停待验。
- 14 组隔离回归 332 通过、0 失败、4 忽略，各组 TEMP 零残留。逐包独立回归 856 通过、4 失败、14 忽略，四个符号链接夹具报告 Win32 1314。fmt、工作区及组合特性严格 Clippy 通过。
- `7b1f540` 接入 GPT-SoVITS 模型目录、重新查找与缺失或歧义提示。从保存的安装目录复用引擎扫描，离屏点击验证模型删除后刷新、过期修订和错误连接。首次跨工作树共用调试目标导致 Clippy 找不到新接口，已用独立目标目录重跑工作区及组合特性严格 Clippy 与离屏用例，均通过。原始日志保留在各提交证据目录。

- `7b1f540` 独立目标目录的 14 组隔离回归 333 通过、0 失败、4 忽略，全仓 866 通过、4 失败、14 忽略。四项符号链接测试返回 Win32 1314；两轮 TEMP 零残留。
- `826522e` 已从原生模型列表接通选择、载入该模型对原有参考资料、选择或取消录音、编辑语言与文本、添加首个默认声音。SQLite 重开核对同名不同版本模型、原文件路径和语言；缺录音、模型消失、无效语言与旧修订均拒写。离屏测试覆盖中文 IME 确认及点击添加。下一项补已有 GPT-SoVITS 音色的参考录音编辑。

## 2026-12-09 已保存 dots.tts 音色的参考录音

- `20c9546` 在声音列表接通参考录音与文本编辑。离屏操作和隔离控制器覆盖取消选档、缺文件重试、旧记录补录、修订冲突、同名音色隔离和 SQLite 重开。
- fmt、工作区与组合特性严格 Clippy 通过。14 组隔离回归 330 通过、0 失败、4 忽略。全仓 863 通过、4 失败、14 忽略。四项失败分别在 FFmpeg 缓存、本地服务日志、引擎诊断日志、音色库目录的符号链接夹具创建时报 Win32 1314。两轮临时目录零残留。
- 普通内部构建和对应源码离线重建件均通过空配置启动，读取修订 1 后退出 0，临时目录零残留。证据及文件摘要见发行门槛。系统选档、真实 IME 和出声待手验。

## 2026-12-09 观众卡读音别名

- `c4cc3ea` 接通本场消息观众卡的“读作”。沿用 `ff2747b` 的名字匹配、600 毫秒延迟、40 个 UTF-16 单元上限及词表顺序。清空或填回原名会删除对应读法，同名的不同 UID 共用读法；专属声音继续按原绑定选择。
- 离屏测试验证中文候选超时不保存、确认后等待、离开时提交已确认输入、旧修订拒写后重新打开并显式重试。后台回执与导出核对实际保存值。控制器测试验证旧会话拒写、重复名字词条更新顺序、非 BMP 长度边界、其他规则和声音绑定保留及 SQLite 重开。
- 干净提交 fmt、全仓及组合特性严格 Clippy 通过。14 组隔离回归 328 通过、0 失败、4 忽略；全仓 861 通过、4 失败、14 忽略，四个符号链接测试均报 Win32 1314。两轮 TEMP 均零残留。证据目录 `E:/AITTS/DanmakuVoice-next-evidence/viewer-alias-1796819047568`。
- 下一项 C14 对照旧版已有 dots.tts 音色的参考录音与文本更换。引擎记录原路径并拒绝缺失文件的定向基线 1/1。系统中文 IME、真实账号、物理声音及 OBS 仍待外部验收。

## 2026-12-09 本场历史的观众声音绑定

- `10b7473` 在湖底观众卡上接入专属声音选择和跟随默认。点击时传递档案修订、本场会话、所选事件序号和预设 ID。控制器从原事件取身份，核对会话后完成 SQLite 事务。原有名称绑定可在确认 UID 后转为 UID 绑定；同名的其他 UID 保留独立选择。
- 离屏测试从点开合成消息走到声音菜单和后台回执，导出确认记录创建、恢复跟随默认后删除。独立 SQLite 重开核对完整 u64 UID、同名隔离和真实规则预览的选声。缺失预设、越界事件、过期修订、换房后的旧卡片均拒写。初次离屏夹具缺少湖面衬线字体映射，补齐测试字体后通过。
- 干净提交的格式、全仓及混合特性严格 Clippy 通过。14 组隔离回归 326 通过、0 失败、4 忽略；全仓 860 通过、4 失败、14 忽略。四项失败全部是符号链接夹具的 Win32 1314，隔离回归和全仓 TEMP 零残留。证据目录 `E:/AITTS/DanmakuVoice-next-evidence/viewer-binding-1796818414207`。
- 下一项观众卡读音别名已对照旧版的按名字生效、清空及失败草稿行为。现有读法设置的隔离控制器基线 3/3 通过，观众卡内编辑、离开与输入法仍待接入。真实接收试用继续保持只读。

## 2026-12-09 从原生声音页添加 dots.tts 音色

- `ae053aa` 复用旧版 dots 音色保存事务和首选选择逻辑。选录音后从文件名预填名字与中文参考文本，保留已填文字。原生声音页离屏点击到后台控制器覆盖取消选档、保存成功和重复／过期提交；单独验证中文候选回车留在草稿。SQLite 独立重开核对了原录音路径、参考文本、速度及音量 1。缺失录音写入回滚，第二条音色保留原首选。
- 干净提交的 fmt、全仓和原生组合特性严格 Clippy 通过。14 组隔离回归 324 通过、0 失败、4 忽略。全仓 850 通过、4 失败、14 忽略，四项创建符号链接的夹具均报 Win32 1314。首次离屏测试因测试帧未清理纹理增量而中断，遗留两个临时目录；修正测试帧后全部定向测试通过。全仓另用全新 TEMP 复测，结果相同且 TEMP 零残留，见 `workspace-clean.json`。
- 内部普通预览、对应源 ZIP、空缓存重建和哈希在 `E:/AITTS/DanmakuVoice-next-evidence/dots-voice-1796817812676`。两件均隔离启动成功。未连接 TTS 或声卡；Windows 系统选档仍待人工验收。
- 下一项 C07 已对照旧版观众卡，UID 优先、同名精确匹配和旧版待确认绑定的现有引擎与控制器基线 3/3 通过。原生卡片绑定和切房拒写尚待接线。

## 2026-12-09 从空档案建立本地语音服务连接

- `dcfa705` 参照 `ff2747b` 的服务名称、端口和超时，从原生声音页登记 dots.tts（127.0.0.1:9881）与 GPT-SoVITS（127.0.0.1:9880），超时均为 30 秒。通过现有控制器和 SQLite 保存，未启动或探测服务。离屏点击两种连接、旧修订拒写、重复拒写、SQLite 重开及队列未变均通过。
- 证据目录 `E:/AITTS/DanmakuVoice-next-evidence/local-connection-1796817321288`。在该提交的独立工作树运行 fmt、全仓及混合特性严格 Clippy。14 组隔离回归 321 通过、0 失败、4 忽略；全仓 847 通过、4 失败、14 忽略。四个符号链接夹具均报 Win32 1314，两轮 TEMP 零残留。
- 普通 x64 Release 位于证据目录的 `preview/DanmakuVoice-native-preview.exe`，以 `--offline-engine` 试用；完整哈希和重建结果见发行门槛。同提交源码 ZIP 已核对，空缓存离线重建成功，两份 EXE 均从空档案读到修订 1 后退出。此前接收试用包仍对应 `5377650`。
- 后续从原生页面选取参考录音并添加第一条普通音色。旧版 dots.tts 要求非空名称和录音，参考文本可空，速度和音量默认 1。既有引擎对音色和参考资料一并保存及失败回滚的定向基线 1/1。真实服务合成和物理输出尚待授权。

## 2026-12-09 湖面接收、音效试听与普通声音预设

- `0db757d` 从原生素材、关键词行及编辑框发起试听，经现有播放执行器与 FFmpeg 解码。离屏按钮到内存输出逐样本核对 480 帧，覆盖过期修订、错误素材和背压取消。自动测试未打开物理声卡。
- `c8e1cfd` 将限权接收试用接入湖面，最新消息与 64 条一页的历史独立更新。以 130 条注入数据检查翻页、看旧页时收新消息、键盘焦点、停止及迟到回执。达到 4096 上限的停止归档受原会话约束。`64d69f2` 加入接收配置源码重建及控制器隔离回归。
- `5377650` 普通声音页按稳定 ID 编辑已保存预设的名称、速度、音量。以同名预设、旧修订和独立 SQLite 重开验证保存。空配置新建连接、添加普通声音、观众绑定仍待补。
- 干净 `5377650` 的 fmt、全仓与原生组合特性严格 Clippy 通过。14 组隔离回归 319 通过、0 失败、4 忽略。全仓 845 通过、4 失败、14 忽略，四项在 FFmpeg 缓存、本地服务日志、诊断日志及声音库的符号链接夹具遇到 Win32 1314。保留原始日志和断言。
- 证据目录 `E:/AITTS/DanmakuVoice-next-evidence/sound-control-1796815468855/final-5377650`。普通及接收试用 EXE 均为 x64 GUI，依赖图和嵌入素材核验通过。对应源码 ZIP 核对 382 个 Git 文件、677 个归档及 3 份解码器材料。从两套空 Cargo 缓存分别离线重建成功，重建件与交付件哈希不同；四份 EXE 用空档案运行 `--offline-engine --smoke` 均取得配置修订 1、退出 0，TEMP 零残留。两配置各扫描 248 包，15 项许可材料缺口保留在报告中。

## 2026-12-09 原生配置恢复、OBS 设置与诊断

- `45919ba` 在临时档案中加入选取 JSON、预览摘要、显式确认及恢复结果。确认绑定所审查的字节、档案与配置修订。SQLite 验证旧确认被拒、确认后更换文件不影响所审内容、缺失音效时写入回滚，以及凭据排除。
- `95d6723` 加入原生 OBS 非敏感设置，复用旧控制器的标准化及保存逻辑。离屏操作核对仅改变一项开关、过期草稿拒写及重新载入。临时 SQLite 回读覆盖主机、端口、联动、自动启动及程序路径；隔离保存路径未调用安装探测或 OBS 传输。
- `aab2330` 将配置、脱敏诊断与 7 个 PCM 回退／取消场景纳入隔离脚本。默认构建发现 `5dec42e` 将 QA 条件误加到诊断面板；`8bb88ed` 恢复正确的条件范围。在干净 `8bb88ed` 上 13 组隔离回归 307 通过、0 失败、4 忽略，各组 TEMP 零残留。全仓 840 通过、4 失败、14 忽略，四项均在创建 symlink 时返回 Win32 1314。fmt、全工作区及原生组合特性严格 Clippy 通过。
- 同提交内部 x64 Release 的 SHA-256 为 `3fcb4ce85f8e5f0de7d6c6821782c789996ef8ce2408cb1071052b39762b4d78`，静态核对 PE、嵌入资产及依赖图。用 `--offline-engine --smoke` 从空档案读到配置修订 1，正常退出，临时目录零残留。对应源 ZIP 含 382 个 Git 文件、677 个锁定归档及 3 份 FFmpeg 材料。空 Cargo 缓存从 ZIP 成功离线重建，重建 EXE SHA-256 为 `bed6e2a0dd6407ff0054fd39150be9ee33a5dd3b8f8fc53d62ecd6b4550d2914`。许可扫描 248 包，15 项材料待补。证据目录 `E:/AITTS/DanmakuVoice-next-evidence/restore-integration-1796814657027`。

## 2026-12-09 原生关键词音效

- `73705a1`、`ce4d86a` 接通原生关键词音效页。用户选取音频后导入本次独立档案，关键词按素材 ID 保存。替换保留 ID，移除关键词保留素材，被引用素材不可移除，已冻结计划继续持有旧文件。离屏验证模拟选档成功与取消、版本冲突和输入法候选，SQLite 重开确认规则及其规划结果。
- `32a7aba` 将素材与解码检查纳入隔离回归。固定 FFmpeg 将替换前后两个冻结计划分别解码出 480 帧预期 PCM，纯音效无需语音服务。该测试使用内存输出。系统文件对话框原生手验和原生试听入口仍待接续。
- `7534e82` 修正 PCM 测试的固定宽度分片后，全工作区严格 Clippy 和格式检查通过。原生组合特性严格 Clippy 也已验证。首次全仓在解码器夹具以码 37 提前退出。`f025209` 修复 PowerShell 把原本缺失的探针变量恢复为空字符串的问题，同一进程运行隔离回归后确认探针变量确实缺失，再执行全仓。
- 干净 `f025209` 的 11 组隔离回归 292 通过、0 失败、4 忽略。全工作区 833 通过、4 失败、14 忽略，四项均在创建符号链接夹具时报 Win32 1314。两轮 TEMP 均零残留。
- 产物与日志在 `E:\AITTS\DanmakuVoice-next-evidence\keyword-native-03f6a1f`。`32a7aba` 的 Windows x64 预览在 `preview/DanmakuVoice-native-preview.exe`，SHA-256 `06188e31d4fe183e2644f8675be1c96762392b46527409fbab2a62451d4feaa7`。PE 共 24 项具名导入，新增系统 `comdlg32.dll`，延迟导入为空。嵌入资产核对通过，隔离启动取得引擎快照，退出 0、TEMP 零残留。之后两提交仅修改测试源码及回归脚本。
- 同提交源码 ZIP 验证 379 个 Git 文件、677 份锁定依赖归档和三份 FFmpeg 材料，SHA-256 `2883ac5d45fa43d488a3815947e317ae39d422ab1013af776a0ddbc97118a54b`。许可审计仍有 15 项材料缺口。下一批 OBS 设置已采集旧版保存字段和验证契约，隔离 SQLite 基线 1/1。

## 2026-12-09 原生规则、历史和首选声音

- `9959aed` 和 `cf8eb3c` 已接入四类模板，`25525f9` 补齐独立验收。对照 `ff2747b` 的字段和标点，离屏验证礼物、醒目留言、上舰、进场各自保存、恢复默认、中文候选加 CR/LF、旧版本保存和恢复拦截。从临时 SQLite 回读，其他定制模板与门槛完整保留。
- `6a63cae` 在原生规则页接入五类已保存规则样例。合成事件经过实际规则规划器，结果按事件和配置版本匹配。临时档案、正在编辑的草稿和播报队列均有回归。
- `3a8871d` 将原生历史页生成移出控制器状态锁，返回前核对归档对象和会话。两项竞态测试在最后一次核对前暂停，分别覆盖同房换账号、换房再返回、同房重连和同房换场，并走列表和观众两条查询。
- `928d418` 从原生声音面板选择已保存预设，共用旧版首选规则。离屏测试用同名预设验证按 ID 选择和等待回执。SQLite 重开确认首选及服务记忆，队列和服务状态未改变。普通空档案的音色创建和试听仍待迁移。
- Windows 首次逐包回归发现进程夹具可能读到尚未写完的 PID 文件。`4d7b53a` 写完后再用同目录重命名发布，保留进程退出断言。修复后单测与逐包回归中的该项通过。
- 干净 `928d418` 的九组隔离回归 287 通过、0 失败、4 忽略，各组 TEMP 零残留。独立目标目录的默认原生测试 86 通过、0 失败、2 忽略。全工作区格式检查、全目标严格 Clippy 和原生组合特性的严格 Clippy 均通过。
- 在同一干净提交使用独立目标目录跑 `cargo test --locked --offline --workspace --no-fail-fast`，合计 829 通过、4 失败、14 忽略，隔离 TEMP 零残留。四项原用例均在创建符号链接夹具时报 Win32 1314。较早逐包运行时共享构建目录出现的默认原生编译错误，在独立目标目录的默认原生和全工作区运行均未复现。
- 内部 Windows x64 Release 位于 `E:\AITTS\DanmakuVoice-next-evidence\goal-rules-and-history-d3a83bf\preview-928d418\DanmakuVoice-native-preview.exe`，SHA-256 `273c22c3f55d0986703729e8ecf5a2f86c9aad0705949dd07ef536bc00b96d3d`。具名导入 23 项、空延迟导入目录，嵌入资产与 Git 核对相符。后台隔离冒烟读到控制器快照，退出 0，TEMP 零残留。
- 同一目录内的源码 ZIP 核对了 376 个 Git 文件、677 份锁定 crate 和三份解码器材料。新解包目录与空 Cargo 缓存实现独立离线重建，重建 EXE SHA-256 `72dd253a571f161cb07971c7d3f77b09c5ab2664e828db1e4b38f60c4ff866ec`。两个构建的哈希不同。许可扫描仍有 15 项材料缺口，真实平台、物理声卡、OBS、系统中文输入法及安装升级另验。

## 2026-12-09 原生分支收尾

- 从 `b3e16d6` 开始，逐文件复核三项在途改动。基线代码加新断言后，1 帧 24 kHz WAV 经捆绑 FFmpeg 重采样为 48 kHz、正常退出却输出零帧，两个用例均复现误报成功。离屏 680×520 复现长模板保存按钮中心 y=1270，以及从历史第二行打开观众卡后返回按钮未获焦点。
- `7025c25` 识别零帧合成失败，按现有绑定规则仅在尚未排入 PCM 且未取消时允许回退。前置音效进入队列后也阻止切换默认服务。内存回调验证 48,000 帧静音语音和前置音效两种边界，音效后的失败没有向默认服务发起连接。
- `83a0a28` 限制模板编辑区高度，窄设置面板可滚动。在 300 点宽的离屏编辑器中粘贴 80 次换行，完整保存、恢复和弃改按钮均在视口内，逐个点击并检查结果。模拟 IME 候选和版本冲突保护通过。`54b11f6` 用会话和行序号恢复键盘焦点。离屏验证新消息抵达后回到原行、跨房清除焦点，并覆盖首末页、缓存淘汰和迟到回复。
- `97d9e9d` 的去重集合和过期队列共用 ID 分配。Release 基准将旧、新模块编入同一程序，对相同 100,000 条合成弹幕交替测量，预热一对后取八对中位数。64 个 ID 重复时 15.78 → 4.57 ms，全唯一时 19.65 → 11.33 ms。计时范围仅为去重循环。
- 干净 `97d9e9d`，Rust 1.98.1，七组 `test-native-safe-local.ps1` 共 245 通过、0 失败、3 忽略，所有分组 TEMP 零残留。另以固定 FFmpeg 跑 `playback::` 30/30 和 `event_pipeline::` 12/12。全仓 fmt 检查、engine/desktop-core/native 三包 all-targets 严格 Clippy（原生组合特性）通过。当前文件和目录符号链接预检均返回 1314，未调整权限。此次没有运行全仓测试。
- 新证据目录 `E:\AITTS\DanmakuVoice-next-evidence\closeout-20261209-1796809638269` 包含红灯、定向测试、七组 JSON、基准源码及 CSV。内部默认特性 Release 在其 `preview/DanmakuVoice-native-preview.exe`，SHA-256 `621c65aebf3d077467b72a0aa58c9ef89b26707243c05bcdb518527844e0fc3d`。静态核验为 x64 GUI、23 种具名直接 DLL、空延迟导入目录，项目嵌入资产与源码提交相符。系统中文 IME、DPI、真机视觉与听音、真实直播和 OBS、安装升级及发行仍待验收。

## 2026-12-09 原生扫码与只看接收试用

- `874cfec` 已在本机冻结为独立 Windows x64 Release 试用包：扫码由本人主动开始，验证本人房间后必须再同意接收。不会发弹幕、播报、调用 OBS 或读旧配置。混合特性 95 通过／2 忽略；静态核对 23 项普通 PE 导入、无延迟导入，无已知旧桌面壳依赖。真实账号及房间尚未测试。
- 同一份完整工作区测试 730 通过／4 失败／13 忽略；4 个原有失败仍在建立符号链接夹具时报告 Win32 1314，保留原测试和门槛。所有结果只来自本地，不改 `main`、不签名、安装或发布。

## 2026-12-08 原生 Windows 重构：本地基线（未发行）

- 本地 `next/native-rust` 自 `ff2747b5bf40dc2666fde36343b77f6155193dc6` 分出。所有修改在独立 Windows 工作树，未改 main、未推送、未发布。详见 [开发队列](docs/NATIVE-REFACTOR.md) 和 [功能对照](docs/native-feature-matrix.md)。
- 旧版基线：Windows x64 MSVC / Rust 1.98.1，锁定离线 Release 构建通过；Node 208/208、Python 28/28。Rust 原始桌面 226 过 / 2 败 / 4 忽略；单跑原始 engine 366 过 / 2 败 / 3 忽略。四个失败都发生在 Windows 测试创建 NTFS 文件/目录符号链接时（OS 1314），不是声称通过。候选增加可在本机运行的目录 junction 回归，原符号链接验证仍保留。
- 旧版在唯一新测试目录、`--disable-network` 下的启动探针通过，窗口关停退出 0。可见 HWND 是近似就绪，不等于首帧或可交互；单样本只确认测量脚本工作，不报告为性能对比。
- 实际变更：本次运行的弹幕档案建立按观众索引，保留消息顺序、切房隔离和游标语义；单 Windows 定向测试 3/3，已交叉检查同房/换场及边界。原生候选、音频兼容快路径和后续基准的正式结果另记。
- 原生里程碑：Windows x64 Release 真机打开原生 GPU 主窗并捕获画面。旧宿主与原生宿主复用独立 `danmakuvoice-desktop-core`，解决全工作区特性统一将 Tauri 生成的旧链接输入传到新程序导致 LNK1120。复测所有目标均可链接，不掩盖原基线四个 1314。原生 Graph 检查与 PE 具名导入不见 Tauri/WebView2；尚未在没有 WebView2 的干净 Windows 验证。
- Windows 当代短测、10 万条历史 A/B、24,000 条真实引擎 worker 合成事件、进程内音频与原始边界收在 [NATIVE-PERFORMANCE.md](docs/NATIVE-PERFORMANCE.md)。含账户/在线服务的全部产品功能、完整视觉和 Store 尚未过关。
- 第一轮引擎优化已经分别提交；正式发行触发器和版本未改。新原生开发件必须自带同一提交身份，绝不当作 Microsoft Store 发行候选。
- 本机已留原生 Windows 预览及配对源码（`2126472`）。静态 CRT 构建及实际 PE 导入已独审，隔离临时档案启动/退出通过。详情参见 [运行说明](docs/NATIVE-PREVIEW.md) 和 [已审证据及未验](docs/NATIVE-RELEASE-GATES.md)。后续继续在本地分支，不改变旧版默认启动。

### 后续本地成果（尚未进入冻结预览）

- OBS 浏览器叠加层的固定字体可直接从 Rust 控制器提供（`5c3fc80`），Windows 两项回环测试通过；这不代表已联通 OBS 实例。
- 隔离音色编辑调用真实 SQLite、与旧宿主共用字段校验（`7fcaf12`）。Windows 核心回归 2/2，包含重开数据库和同一版本冲突；不创建生产账号、连接或默认音色。
- FFmpeg 输出保留兼容路径，用一个缓冲吸收跨读块残帧（`e14f64d`）。13 项随包 FFmpeg 定向用例、30 项四服务合成与回退用例通过；Release 512 KiB 内存环微基准 101 对，P50 1.4806→1.4762 ms（近乎持平），对齐样本少 512 KiB 中转复制。未测真实声卡或线上首声。

- 第二轮 Windows 无窗口验证：音色编辑、取消与迟到扫码回执、OBS 空回环预览、临时 v4 JSON 备份及减少动效。合并到 `21a0fd5` 时，原生 QA 定向组 40 过、0 败、2 个需单独前台/字体条件的忽略测试；严格 Clippy 也通过。扫码与 OBS 实际账号/客户端均未接通，不宣称产品全量迁移。
- `703e225` 的内部 Windows x64 QA Release 成功输出，冻结产物 SHA-256 `5836c416023a9c46d52c71898d890efa9d09efdba4f1586f45ca1bea44e7a4c8`。独审指纹确认 `qa-fixtures` 与静态 CRT；实际 PE 无具名 WebView2/Tauri/wry 或 VC/UCRT 导入。此件未实际打开窗口，也未配对源码包，不替代旧冻结预览或充当发行候选。
- 已保留许可及系统权限的发行阻断：15 项缺失的上游根许可未用嵌入声明代替；原四个符号链接夹具本机复跑仍返回 1314，不降级断言或改变系统权限。

- 本地 `ed87532`：只在 QA 的明确参数下，132 条固定测试事件经过真实引擎工作器；同一会话归档最近 64 条同时驱动字幕、倒影、历史和总数，未伪造语音状态。Windows 原生 QA 离屏 44 通过、2 条需实机条件的测试保留忽略，严格 Clippy / 依赖图通过。真实直播、滚动分页到更旧历史及连续 GPU 帧另验。
- 本地 `c5b06ca`：Windows 的真实 v2/WAL SQLite + 新合成 DPAPI 值经引擎升级重开后可解密，旧版回滚快照保有非密配置但不含凭据；同组对照 5/5。尚无新的已签名原生 MSIX，不声称软件包升级或真正用户凭据安全迁移已验收。
- 标准正常构建冻结在 `9513428`；对应源码 ZIP 精确匹配该提交，677 份锁定依赖和三份随包 FFmpeg 源/条款已做离线完整性验证，属于源码校验，不等于出包成功或已从该 ZIP 重建。普通 x64 Release 与配套 ZIP 现已放入 `E:\AITTS\DanmakuVoice-next-preview-9513428`。EXE SHA-256 `e0ed8d9fe8022f6a66266255074d2358683d7f9c5bbcb9ceac0487ad2207f30a`，核实无 QA 动作、静态 CRT、无 WebView/Tauri 或 VC/UCRT 具名导入；后来按用户许可补做一次本机隔离窗口冒烟：精确 EXE 的 HWND 已观察、257 ms 到真实引擎快照标记，进程退出 0，隔离 TEMP/TMP 无残留。单次观察不是启动基准；没有测试账号、真实 TTS、设备或安装。

- 冻结 `703e225` 的 Windows 整仓 `cargo test --workspace --no-fail-fast` 后台实际结果：682 通过、4 失败、13 忽略。4 败仍均为创建测试符号链接时的 Windows 1314；feature-unified 严格 Clippy 通过。不能称整仓全绿，也没有改系统权限。
- 后续本地 `ee7857b`：隔离设置新增五项播报开关，延用原规则验证与 SQLite，并用 revision 防止覆盖较新的改动。核心 3/3、原生 QA 45 过 / 2 条前台或字体条件忽略、严格 Clippy 通过；旧规则其他字段保留。不连直播、不播放。
- `9b100ad`：同一 Windows Debug 二进制三轮，36 次真实 FFmpeg 在内存环背压下取消并确认进程退出，紧接着 36 次复用同一环恢复；非真实硬件或线上时延。重现实验见 [音频夹具](crates/engine/tests/fixtures/native_pcm/CANCEL-RECOVERY.md)。
- `5abb78e`：本地只读 MSIX 元数据预检，15 个合成用例和 Python 全套 53 项通过。旧 1.3.5.0 包可读取，尚无可比较的新原生 MSIX；不是签名或真实升级验证。

- 首版范围已收紧：以空配置接通核心流程，保留旧版及旧用户数据，不把自动迁移当成准入。只在需要时做本项目的窗口验证，不改日用环境。
- `165686a`：QA 构建独有 `--qa-core-flow`，模拟登录经过本次票据及房间核验才能真正启动合成弹幕和历史；取消、超时、退出、重复/迟到票据不能启动或恢复旧会话。Windows 原生 QA 离屏 49 通过、2 条需实机条件忽略，严格 Clippy 通过。此 QA 画面明确不播放声音，也不接受真实账号。
- `dcc1399`：Windows 引擎定向 32 通过、1 条原长跑忽略。独立测试通过真实引擎、旧规则和实际调度器，将两条合成弹幕的 ID 逐个绑定到两个真实任务 ID 和各自 480 帧准确内存 PCM。绑定音色/默认音色使用只在本地回环的假 dots 服务；关闭播报的进场仍进历史，未排队、发请求或输出音频。真实登录、物理声卡和把播报状态接回可试用窗口仍未验。参见 [复现](crates/engine/tests/fixtures/native_pcm/LIVE-ANNOUNCEMENT.md)。
- `a71673d` 修复模拟登录按住 Enter 时“开始”焦点串到“取消”；真实持久 egui 上下文离屏复现与修复，向导 4/4。
- `0a0f295` 原生 QA 控件确认→同一归档中的一条合成弹幕→真实调度任务 `Played`→480 帧逐样本核验的非静音内存 PCM→同当前会话 UI 状态。引擎故意延迟本机假提供商后取消重来；即使重用事件和任务编号也拒绝旧回执。专测双语内置字体/286pt；原生 QA **54 通过、2 忽略**，普通 **41 通过、2 忽略**，引擎 QA 接收 **36 通过、1 忽略**，严格 Clippy 和 fmt 通过。只有 QA 构建可进入；未打开本版窗口或使用实际账号、TTS、扬声器。
- 从 `b5914d5`（相比 `0a0f295` 仅文档更新）完整 Windows `--workspace --no-fail-fast` 实跑：**704 通过、4 失败、13 忽略**。四项与旧基线相同，都是 fixture 创建文件或目录符号链接时报 Win32 1314；未提权、删除测试或改断言。原始日志与锁定提交留在本机核心流程证据目录。
- Windows x64 MSVC 两个本机 Release 都从独立冻结的 `0a0f295` 构建并静态独审：普通 `e92b5e30…` 19,658,240 B，QA `f5ea3e92…` 19,997,184 B。实际指纹分别无特性／`qa-fixtures` 且都为静态 CRT；两个 x64 GUI PE 都是 23 个普通命名系统 DLL、无延迟导入、无 WebView2/Tauri/wry/VC/UCRT 命名导入。冻结哈希、指纹和原始导入在本机 `windows-core-flow-0a0f295`；没有用本版 EXE 实际开窗、配对源码包或发布。
- 开始接入产品登录前补上两个既有边界：首次有效扫码状态在本地 180 秒期限到达后才读取完成时，不接受确认或兑换票据；及时确认后既有兑换仍只允许一次，不因它稍后结束而回滚确认。离线引擎 B 站组 35/35。旧控制器合成查房挂起回归 1/1：账号已保存时取消只停查房，迟来的旧房间不会提交，原房间不作为这次核验。桌面核心和引擎严格 Clippy、fmt 均通过；原生正式登录接口尚未接通。
- N71-C 控制器层：实现绑定本 Application 的不透明尝试、受限二维码像素、独立查房期限和同票确认房间。中止宿主任务时，已开始的停止清理仍会完成并释放配置锁，不会补写房号；已确认账号不被注销，也不把既有房间标记为本次结果。Windows typed 控制器 **7/7**、二维码像素 **3/3**、原生 QA **54 通过、2 忽略**、普通 **41 通过、2 忽略**，严检与格式通过。仅临时档案和假传输；原生主窗尚未接通，未测试真实账号、扬声器、窗口或安装。
- `--qa-controller-login` 已接进实际原生主窗代码，只供显式 QA 构建。离屏控件实际点击跑过开始、模拟扫码、确认、取得/未取得测试房间及取消，走同一套已接好的控制器与新的临时档案。不生成可扫二维码、不请求线上服务、不启动播报。修正排队开始被取消时可能回显上次房间、票据过期与旧动作同时到达、将另一个开关误当截图文件名等边界；退出待工作线程核实清理。核心夹具 **3/3**、控制器 **7/7**、原生 QA **58 通过、2 忽略**、普通 **41 通过、2 忽略**，严检/格式通过；不是本版实开窗、实际账号或发行验收。

- 本机 `abdbecc` QA-only Windows x64 Release 已构建并静态独审，SHA-256 `e631047c13edc0c65f0e9b892929aa4ec480b4d347a307a3a53a20d3c682a942`，实际静态 CRT；23 个普通系统导入且无延迟导入、无 WebView2/Tauri/wry/VC/UCRT 命名导入。已留下模拟扫码的测试说明；此版 EXE 未开窗，不是发布件。
- 原生独立登录试用源码（非默认 `native-login-trial`）已接入独立窗口入口：新建临时资料、等待主动开始、同票二维码绘制/到期/取消清除、明确区分账号保存与本人房间核验；不接收弹幕、不接触旧资料/OBS/声卡。合并特性的 Windows 离屏 **67 通过、2 忽略**，普通 **41 通过、2 忽略**，核心试用与 QA **5/5**，严格 Clippy、fmt 通过；首次 egui 测试夹具未消费纹理差量触发中止，保存原日志并修正夹具，最终完整复跑通过。未执行真实扫码、未开试用窗口及未编译对外发行包。

### 模拟扫码到合成接收（N71-D）

- `--qa-controller-login` 在本轮模拟房间核验后才启动合成接收。一次授权只产生一条归档，历史和同事件的 480 帧非静音内存 PCM 回执一起发布；取消、撤销或重试立即撤下旧结果，同号房间也要新会话。关闭先撤销再在窗口循环之外检查清理；普通和联网试用入口不接通这条夹具链。
- 本轮另修正两处帧间一致性：撤销或重试当帧不再画旧测试房号；滚轮和主题按钮改变状态时，湖景与正文统一读取同一帧快照，下一帧一起切换。
- Windows 精确联测：原生合并特性 76 通过／2 忽略，普通 43 通过／2 忽略；控制器 QA-only 11/11，引擎合成输入 10/10，桌面类型化扫码 4/4；严格 Clippy、fmt 通过，专用临时目录无新残留。日志位于 `E:\AITTS\DanmakuVoice-next-evidence\windows-controller-receive-18d9901\exact`。
- Windows 默认全工作区复跑：719 通过、4 失败、13 忽略。失败仍均为既有符号链接夹具缺 Windows 权限（1314）；保留测试和日志，未改系统权限。
- 本轮只验证 Windows 离屏原生控件、测试调度与隔离临时资料。真实账号、直播接收、扬声器、OBS、最小化窗口在实际合成器下的表现和新 Release 产物均未验；此前已冻结的预览未替换。

### 接收引擎任务隔离（N71-E 的引擎部分）

- 接收引擎生命周期：停止或启动调用在等待时被取消，清理仍持有任务句柄；下次停止确认任务退出后才清场。退避等待取消后跨过原重试时刻不再重连；关闭事件接收端会终止尚在等待的发现请求。A→B→A 回归覆盖旧发送端和旧历史游标，即使再次使用 A 的房号与平台事件 ID，也只显示本轮实际接收的数据。这轮未更改原生主窗连接入口，A→B→A 验证为仅接收、无音频。
- Windows 本机测试：B 站接收 38/38，实时引擎 39 通过／1 忽略，原生双特性 76 通过／2 忽略，严格 Clippy 与 fmt 通过，测试专用临时目录无残留。证据位于 `E:\AITTS\DanmakuVoice-next-evidence\windows-native-receive-ownership-6c6fe15\exact`。仅使用内存夹具及本机回环，未登录、开窗、接触 OBS 或扬声器。

### 原生接收试用件（N71-E 原生部分）

- QA 专用 `--qa-controller-receive` 复用原生窗口的模拟登录和真实引擎事件工作器。合成五类事件经过接收和历史；断开不丢本轮归档，手动重连在同一会话追加一条；撤销或同房重新授权必须清除旧展示并创建新的归档。收信源只知道固定事件，不启用真实 B 站传输、OBS、账号凭据、TTS、声音设备或 PCM。
- 渲染使用同帧一致的阶段和归档快照，停收保留旧工作器直到确认退出；关闭等待超时不假称清理成功。常规预览、原有内存音频 QA 和联网登录试用均独立，不改变日用版和主分支。
- 操作见 [原生预览和复测说明](docs/NATIVE-PREVIEW.md)。当前验证是 Windows 离屏控件、真实引擎工作器和本地静态包检查，不代表真实直播或桌面环境验收完成。

### 真实接收只看试用的基础（N71-G，尚未挂载窗口）

- 非默认 `native-receive-trial` 单独依赖登录试用，不改变默认、离线 QA 和两个冻结试用包。用当前独立试用档案及完成本人房间核验的精确扫码代次授权；显式接收前不会启动传输。启动前再次核对票据，换票、结束或未核验不放行。
- 复用既有接收、解析、重连和事件处理。只看入口不构建播报或音频设备、没有磁盘历史、无观众轮询和个人表情预取；到 4096 条有效归档后关停接收，不假称在线。归档向界面只投影有界纯文本和事件种类，不交付 CDN 地址或会话。撤销／停止先隐去页，再等待任务真正退出。
- Windows 注入回归核对票据、独立同意、过期、启动被放弃、归档和关闭；未接实际账号／房间，未启动窗口、扬声器或 OBS。实际主窗接线和用户验收仍待做。

### 挂载独立只看接收窗口（N71-H）

- 明确使用 `--native-receive-trial` 才打开独立试用窗。核验房间并不自动连接接收；须本人另选开始。停收、关闭或重新扫码让当次历史立即不可见，后台确认退出前不启动下一次。终止不误报已连接，上限保留本轮只读历史，并要求重新核验。
- 独立 Release 构建参数 `-NativeReceiveTrial` 不混普通包、模拟 QA 或纯扫码模式；旧冻结包不替换。仅离屏与静态审查，真实平台和本人体验仍待验，不接语音、声卡或 OBS。

## 2026-12-02：首页静音标识与诊断报告增强

- **背景**：用户反馈豆包已登录但无声音且无报错，实查为误触主界面底部水线静音（旧样式仅表现为 1.5px 虚线与文字淡化，极易忽略）；同时排查中发现 `0.3.8` 诊断报告缺少音量/静音、队列失败记录与 `PlaybackFailed` 日志埋点，且被 `ui_activity` / `ui_memory_target` 刷满。
- **修改**：
  - **首页显眼静音标识**（`crates/desktop/ui/app.js`、`crates/desktop/ui/lake-redesign-main.css`）：
    - 在首页左下角声音切换按钮旁新增 `#lake-muted-badge`（带静音喇叭图标与「已静音 / Muted」文案，`data-action="audio.mute"`）；仅在静音状态（`muted` 或主音量为 0）显示，滚轮调节音量时自动让位给音量数字提示，点击即可一键取消静音。
  - **播报失败埋点与脱敏诊断报告增强**（`crates/engine/src/scheduler.rs`、`crates/desktop/src/app.rs`）：
    - `scheduler.rs` 在播报任务失败或异常时正式写入 `DiagnosticCode::PlaybackFailed` 结构化事件。
    - `diagnostics.report` 新增 `Audio:` 汇总行（主音量、是否静音、实际有效音量、默认/自定义输出模式、默认音色音量与语速）、新增 `Recent Playback` 最近 10 条队列成败及提取出的 `[DV-...]` / 纯数字错误码（并同步合入 `Active Error Codes`），且 `Recent Diagnostic Events` 过滤高频刷屏的 `ui_activity` 与 `ui_memory_target` 事件，仅保留最近 30 条有效诊断事件。仍严格不含 Cookie、凭据、用户名、房间号、设备名或弹幕文本。
- **证据（本机实测）**：
  - `cargo fmt --all -- --check` 通过；`cargo clippy --offline --locked --workspace --all-targets -- -D warnings` 零警告通过。
  - `cargo test --offline --locked --workspace`（按名跳过 4 项已知需 Windows `SeCreateSymbolicLinkPrivilege` 1314 的符号链接测试）：引擎 366 通过 / 0 失败 / 3 忽略；桌面 226 通过 / 0 失败 / 4 忽略；`fish_system_proxy` 1 通过 / 2 忽略；`account_emote_endpoint` 0 通过 / 1 忽略。
  - `node --check crates/desktop/ui/app.js` 与 `node --test crates/desktop/ui/*.test.mjs`：208/208 通过；`python -m unittest discover -s scripts -p 'test_*.py'`：28/28 通过。
- **未验证与保留项**：
  - 均为离线单测与静态检查，尚未在真实桌面窗口里目视验收首页静音徽章的日/夜间视觉效果；已按用户要求提交并同步至 GitHub `main`（应用版本保持 `0.3.8`）。

## 2026-11-30 Store 1.3.8.0 发版准备

- 应用版本 0.3.8、商店包版本 1.3.8.0，版本提交 `08d71d2391361f1389785c92bb89ef79eb485006`；修复提交的 [Windows CI 46428476094](https://github.com/Ghou133/DanmakuVoice/actions/runs/46428476094) 和发版提交的 [Windows CI 46451749756](https://github.com/Ghou133/DanmakuVoice/actions/runs/46451749756) 均成功。源码包已发布于 [store-v1.3.8.0](https://github.com/Ghou133/DanmakuVoice/releases/tag/store-v1.3.8.0)，SHA-256 为 `03cf672404161286fda2b9bd5578ef6726503b7b059531a608b9a3fbc3da77a3`。
- Partner Center Submission 9 已识别并验证 1.3.8.0 X64 包，提交审核后显示 Update in certification，当前处于 Pre-processing；设置为通过认证后发布。审核通过和商店上线尚待微软处理。
- 真实网页登录窗口、扫码或安全验证、Cookie 回传和在线语音仍未实际验收；离线 CI 不替代这些验证。

## 2026-11-30：豆包官方网页登录窗口、扫码错误码细化与一键复制诊断信息

- **背景**：用户反馈在豆包登录失效后重新扫码报 `豆包扫码登录响应无效：二维码登录状态暂时不可用[DV-TQ08]`，且无 GitHub 账号反馈困难。本机实测 `get_qrcode` 与 `check_qrconnect` 接口在常规网络下正常，确认纯无头扫码接口遇到风控滑块/安全验证时无法自行完成验证，且此前吞掉了上游 `error_code` 与 `captcha` 字段。
- **修改**：
  - **豆包官方网页登录窗口**（`crates/desktop/src/doubao_web_login.rs`、`crates/desktop/src/app.rs`、`crates/desktop/src/main.rs`、`crates/desktop/ui/app.js`）：
    - 新增独立无痕 WebView2 登录窗口（标签 `doubao-login`，`capabilities/main.json` 仅授予 `main` 窗口 IPC 权限，外站零 IPC 权限，导航严格限制在 `https://` 豆包/字节官方登录域名与 `about:blank`）。
    - 用户可在初次设置豆包页及「设置 → 声音 → 连接豆包 / 扫码中」点击「官方网页登录 / 改用官方网页登录」，亲手在官方网页完成扫码、短信或滑块等官方验证；检测到有效 `sessionid`/`sessionid_ss` 后等待伴随 Cookie 落齐，经 `validate_cookie_header` 校验并走现有 DPAPI 加密入库、自动恢复豆包播报、清空并关闭临时窗口、通过 `doubao-web-login-changed` 事件通知主界面更新。
    - 取消扫码、切换设置、清除应用数据及退出程序时均自动取消并关闭该临时窗口；`--disable-network` 离线测试模式下拒绝打开。
  - **豆包扫码错误码细化与结构化记录**（`crates/engine/src/tts/dobao_auth.rs`、`crates/engine/src/diagnostics.rs`）：
    - 新增 `DiagnosticCode::DoubaoQrFailed` / `DoubaoWebLoginStarted` / `DoubaoWebLoginCompleted` / `DoubaoWebLoginFailed`，将 `check_qrconnect` / `get_qrcode` 的纯数字 `error_code` 记入结构化诊断日志（不记远端明文）。
    - 细化 `poll_qr_login` / `start_qr_login` 提示：区分安全验证/验证码（`captcha` 非空或 `1102/1104/1105/2026/2027`）、CSRF 校验失败（`2035`）、二维码失效（`2046/2047`）、请求受限（`7/1004/2001`）与手机端取消扫码（`status: refused/canceled`），并在合适场景引导改用官方网页登录。
  - **一键复制脱敏诊断信息**（`crates/engine/src/diagnostics.rs`、`crates/desktop/src/app.rs`、`crates/desktop/ui/app.js`、`i18n-en.mjs`、`i18n-diagnostics.mjs`）：
    - 引擎新增 `diagnostics::recent_records()`（复用路径重定向防护，仅读取固定字段的最近记录）；桌面新增只读命令 `diagnostics.report`，汇总应用版本、系统架构、安装形态、运行状态开关、提取出的 `[DV-...]` / 纯数字错误码以及最近 30 条结构化事件（不含 Cookie、凭据、用户名、房间号或弹幕文本）。
    - 「设置 → 通用」新增「故障排查 · 复制诊断信息」按钮，并补全对应中英文文案与诊断翻译。
- **证据（本机实测）**：
  - `cargo fmt --all -- --check` 通过；`cargo clippy --offline --locked --workspace --all-targets -- -D warnings` 零警告通过。
  - `cargo test --offline --locked --workspace`（按名跳过 4 项已知需 Windows `SeCreateSymbolicLinkPrivilege` 1314 的符号链接测试）：引擎 366 通过 / 0 失败 / 3 忽略；桌面 226 通过 / 0 失败 / 4 忽略；`fish_system_proxy` 1 通过 / 2 忽略；`account_emote_endpoint` 0 通过 / 1 忽略。
  - `node --check crates/desktop/ui/app.js` 与 `node --test crates/desktop/ui/*.test.mjs`：207/207 通过；`python -m unittest discover -s scripts -p 'test_*.py'`：28/28 通过。
- **未验证与保留项**：
  - 以上均为离线单测、静态检查与纯函数验证；**尚未在真实桌面窗口中交互验收 `doubao-login` WebView2 弹出窗口内完成真实豆包账号登录/滑块验证及 Cookie 回传**；当前版本保持 `0.3.7`，已按用户要求同步至 GitHub `main`，待后续微软商店发版流程递增版本号并复核独立 Windows CI。

## 2026-11-25：登录掉线排查与全仓审查修复

- **背景**：用户私聊反馈豆包/账号登录异常且电脑弹提醒（无截图，已确认在最新版）。核对本程序不含 Windows 桌面通知插件，运行期不弹系统通知（仅启动致命失败弹 `MessageBoxW`），外部系统弹窗应来自豆包/B站客户端或系统安全软件；同时对引擎、桌面后端、前端与叠加层做了四路只读全仓审查，集中修复已确认的高置信度缺陷。
- **豆包登录与播报修复**：
  - `crates/engine/src/tts/dobao.rs`：统一 TTS WebSocket UA 为 `Chrome/144.0.0.0`（与扫码登录一致）；新增 `DoubaoClient::process_pause_reason()` 与 `DoubaoClient::resume_recoverable_pause()`（仅解除 `RateLimited`/`AccountBlocked`，`Authentication` 仍须重新扫码），按暂停原因返回准确错误文案；修复首段音频超时被 20 秒 `idle_timeout` 提前截断的缺陷（`awaiting_first_audio = !adts.has_audio`）。
  - `crates/engine/src/tts/dobao_auth.rs`：`merge_set_cookies` 忽略空值与 `Max-Age<=0` 删除头且不覆盖已取得的 `sessionid`/`sessionid_ss`；扫码确认后如有豆包同源 `redirect_url`，持续跟完 3xx 跳转收集伴随 Cookie（已有登录 Cookie 时跳转网络失败不阻断登录）。
  - `crates/desktop/src/app.rs`、`crates/desktop/ui/app.js`、`i18n-en.mjs`、`i18n-diagnostics.mjs`：快照新增 `doubao_pause_reason` 与 `doubao.resume` 命令；设置首页与服务状态区分豆包限流/受限暂停并提供“恢复播报”入口；清除数据、清除/删除豆包凭据、手动保存新豆包 Cookie 时一并清除进程内暂停态。
- **B站登录、凭据存储与接口健壮性修复**：
  - `crates/engine/src/bilibili.rs`：`collect_pair` 不再将有效 `DedeUserID` 覆盖为 `None`；`Set-Cookie` 已齐备时不再因 `data.url` 失败；`exchange_ticket` 后续同源跳转携带已收集 Cookie。
  - `crates/desktop/src/app.rs`：启动读取 `load_bili_session()` 失败时不再静默吞错，写入带原错误码（如 `DV-K04`）的启动状态；`poll_bili`/`apply_bili_poll` 在凭证交换失败后过期二维码避免无限 `DV-B06` 轮询，换号登录时立即停掉旧账号的运行中直播会话并清掉 `overlay_broadcast_observation`，`commit_room_resolution` 后复核 `qr_generation`。
  - `crates/engine/src/storage.rs`：退出登录与清除凭据/密码/连接时先删除当前库内凭据再执行 `maintain_backups()`，避免损坏或被占用的备份阻断登出；`dobao_device`/`livehime_device` 遇 Windows DPAPI 解密失败（`SecretError::Unprotect`）时自动重新生成本机随机设备标识（保留明文内容损坏报 `DV-S27`/`DV-S49`）。
  - `crates/engine/src/audience.rs`、`crates/engine/src/moderation.rs`：兼容 B站空列表返回 `null`（`OnlineRankItem: null` 与首页空房管 `data.data: null`）。
- **播报管线、音频与桌面生命周期修复**：
  - `crates/engine/src/audio.rs`：CPAL 环形队列改为按完整交错音频帧（`TaggedFrame`）原子入队/出队，消除并发欠载后的左右声道/多声道永久错位。
  - `crates/engine/src/playback.rs`、`crates/engine/src/live.rs`、`crates/engine/src/tts/dots.rs`、`crates/engine/src/tts/mod.rs`：回退重激活输出设备保留断开错误（不再误报“播放已取消”）；`LiveController::start` 拉取表情后复核调度器接收状态；绑定豆包设备缺失时允许回退默认声音；`dots` 能力探测不再把网络/503/超时误报为不兼容服务；`confirmed_loopback_offline` 先做短 TCP 连接探测，避免 Windows 上 `0.0.0.0` 监听被误判离线。
  - `crates/desktop/src/app.rs`、`crates/desktop/src/local_service.rs`、`crates/desktop/src/overlay.rs`：`preferences.save` 不改动输出设备时不再因音频断开要求确认；开启播报前先校验默认声音再断开仅接收会话；`reconcile_default_output` 锁内复核状态；`check_local_service` 保留已退出崩溃态；`ensure_local_service_running` 不打断同端口启动中的自有进程；`Endpoint::parse` 将 `localhost` 规范化为 `127.0.0.1` 避免 Windows IPv6 探测超时误判端口占用；连接变更/删除/导入后清理旧端口自有进程；串行化 `apply_overlay()` 并在停服时等待监听任务退出防止端口漂移。
- **前端界面、国际化与 OBS 叠加层修复**：
  - `crates/desktop/ui/app.js`、`helpers.mjs`、`i18n-en.mjs`、`i18n-diagnostics.mjs`：修复 B站设置内重新扫码后未自动重连且无可用连接按钮的死路（扫码后自动尝试 `live.connect`，直播间设置断开时提供“连接直播间”按钮）；修复 `acceptSnapshot` 绕过 `startingStep` 登录门禁的问题；修复“记住的读法”仅绑声观众无法重置为“跟随默认”；修复房管禁言撤销 toast 错误校验 `broadcast.room`；补全 `liveRenderSignature` 缺失字段、`startQr`/`scheduleQrPoll` 世代校验、`refreshBroadcast`/`refreshObsStatus` 序列定界、`viewer.at` 禁用发送按钮、OBS 标题编辑 `Escape` 冒泡、退出/关闭设置保存 OBS 密码与取消扫码异常捕获、切服务取消 Fish 查找、本地连接页状态刷新与本地化、缺失英文诊断文案。
  - `crates/desktop/overlay/overlay.html`：醒目留言语音失败/跳过/关闭后超时自动点亮并折叠；重连 `hello` 回放按醒目留言时长保留而非 14 秒丢弃。
- **证据（本机实测）**：
  - `cargo fmt --all -- --check` 通过；`cargo clippy --offline --locked --workspace --all-targets -- -D warnings` 零警告通过。
  - `cargo test --offline --locked --workspace`（按名跳过 4 项已知需 Windows `SeCreateSymbolicLinkPrivilege` 1314 的符号链接测试：`redirected_log_file_is_rejected_before_open_or_clear`、`linked_version_roots_are_not_scanned`、`cache_directory_redirection_is_rejected`、`service_log_redirection_is_rejected_and_rotation_preserves_link_targets`）：引擎 364 通过 / 0 失败 / 3 忽略；桌面 222 通过 / 0 失败 / 4 忽略；`fish_system_proxy` 1 通过 / 2 忽略；`account_emote_endpoint` 0 通过 / 1 忽略。
  - `node --check crates/desktop/ui/app.js` 与 `node --test crates/desktop/ui/*.test.mjs`：205/205 通过；`python -m unittest discover -s scripts -p 'test_*.py'`：28/28 通过。
- **未验证与保留项**：
  - 均为离线单测与本地夹具验证，**未做真实账号线上豆包扫码/429/710012001、真实 B站直播开播、真实 OBS 渲染或物理扬声器验收**；已按用户指令同步至 GitHub `main`（应用版本保持 0.3.6，未构建新 Release 或提交微软商店，待后续商店更新流程递增版本号并复核独立 CI）。
  - 架构层两项已知限制未在本轮盲改（需线上实测验收）：B站 `refresh_token` 自动刷新 Cookie 流程、以及 B站弹幕 WebSocket 走 Windows 系统 HTTP CONNECT 代理隧道。

## 2026-11-04：豆包登录失效后找不到重新扫码入口

- **用户反馈**：豆包登录过期后，花了约两分钟才找到重新扫码的入口。
- **原因**：豆包拒绝登录（710012001）后，进程内会暂停豆包请求，但这一状态没有进快照。设置里仍显示“已登录”，唯一入口是 设置 → 声音 → 添加声音 → 豆包 → “连接设置”；主界面点当前默认的豆包声音也直接返回，不会引导登录。
- **修改**：
  - 引擎新增只读的 `DoubaoClient::login_rejected()`；快照新增动态字段 `doubao_login_expired`，重新扫码确认后随暂停一起清除。
  - 设置首页在豆包登录失效时显示与 B站失效同款的提示条“豆包登录已失效 · 重新扫码”，点击直接进入豆包扫码页。修正 `guideDoubaoLogin`：从声音页以外的页面调用时先切到声音页（此前在首页调用时界面没有变化）。
  - 豆包服务状态显示“登录已失效”。添加声音的豆包页在失效时直接给扫码页（标题“豆包登录已失效”，按钮“重新扫码”），不再列出无法使用的声音目录。正常登录时，豆包页右上原“连接设置”改为“重新扫码登录”（豆包的连接设置只有扫码登录）。
  - 主界面声音面板中，失效的豆包声音按未就绪显示；点击（包括当前默认声音）引导扫码。主界面没有新增控件。
  - 新增英文文案 5 条。
- **证据**：前端新增 2 项测试（未失效/失效两种状态下的服务状态、首页提示条、添加页内容、点击默认豆包声音引导扫码；从设置首页调用扫码时切到声音页），`node --test` 201/201；桌面快照测试断言默认 `doubao_login_expired=false`；`cargo fmt --check`、`cargo clippy --workspace --all-targets -D warnings` 通过，引擎 361、桌面 222 通过。
- **仍未验证**：没有在真实窗口中查看提示条和页面（提示条沿用 B站失效提示的样式类）；没有用真实过期的豆包登录触发 710012001。失效标记是进程内状态，程序重启后要等下一次播报被拒才会再次出现。

## 2026-11-04：豆包扫码登录反复换码、扫了进不去

- **用户反馈**：豆包登录二维码一直更换，扫码确认后仍无法登录又刷新二维码；另报开播人脸验证显示“接口已更换”。
- **根因（已对线上接口实测）**：`get_qrcode` 会下发 `passport_csrf_token` Cookie，此后 `check_qrconnect` 要求请求头 `x-tt-passport-csrf-token` 与该 Cookie 相同；本程序一直发自己随机生成的值，于是每次查询状态都返回 `error_code 2035`（非法请求），程序报“二维码登录状态暂时不可用”并停止轮询，用户只能换码重来。用与 Cookie 一致的请求头重试，同一接口返回 `status: "new"`。实测还发现 `qrcode` 字段现为 `data:image/png;base64,` 前缀，旧代码因此总是退回本地生成矩阵（不影响扫码）。
- **修改**（`crates/engine/src/tts/dobao_auth.rs`）：服务端下发 `passport_csrf_token` 后请求头改用该值；接受带 data URL 前缀的服务端 PNG；扫码确认时若响应未带 `sessionid`，沿 `redirect_url` 在豆包站点内最多跟随 4 跳收集 Set-Cookie（非 https 豆包域名、带端口或用户信息的地址一律不发送 Cookie）。
- **证据**：更新 1 项、新增 3 项离线测试（状态查询必须带服务端 CSRF；确认后跟随重定向取得登录 Cookie；拒绝把 Cookie 发往非豆包站点；data URL PNG），`dobao_auth` 5/5 通过；引擎全库 356 通过、3 忽略；`cargo fmt --check`、引擎 `clippy -D warnings` 通过。一次性线上探测（临时测试，已删除）：真实接口取码得到服务端 PNG，两次状态查询均为 `Waiting`，修复前同样请求为 2035。
- **仍未验证**：没有真实扫码确认登录。确认那一步豆包是直接在状态响应里下发 `sessionid`，还是需要跟随 `redirect_url`，未经实测；两条路径都已处理，但需用户实际扫码验收。桌面 crate 未改动，未重新打包。
- **人脸验证“接口已更换”**：本程序没有这段文案。用户随后补充当时报错为 `DV-B05`，即 60043 带 `v_voucher` 时程序自己报的“B站新版人脸验证暂不支持，请使用官方直播姬开播”（此前推测是写死的 `face-auth-middle.html` 页面，已被这条证据推翻）。该流程见下一节。

## 2026-11-04：实现开播新版人脸验证（60043 + v_voucher）

- **参考**：Radekyspec/StartLive（GPL-3.0，与本项目 AGPL-3.0-only 兼容）当前源码的 `core/sign/captcha_codec.py`、`gen_dm_track.py`、`core/workers/face_auth/`。按其协议独立用 Rust 实现，未链接其代码。
- **流程**（`crates/engine/src/broadcast.rs`、新增 `crates/engine/src/broadcast/risk.rs`）：startLive 返回 60043 且带 `v_voucher` 时，以直播姬内嵌页面身份（Chrome UA + `pc_app/livehime build/<build>`、Origin/Referer `live.bilibili.com`、`buvid` 头与 `buvid3=<设备>` Cookie）向 `api.bilibili.com/x/gaia-vgate/v2/register` 提交 voucher；解出 `data.content`（base64 `时间戳|salt|secretIndex|密文`，密钥为 SHA-256(voucher 去前 8 位后按 secretIndex 两个最低置位截取的片段 + 时间戳) 前 16 字节，XOR 解密），只接受 `type: realname`；生成 `https://www.bilibili.com/h5/risk-control/realname?t=<混淆 token，两次百分号编码>` 作为二维码；随后轮询 `x/gaia-vgate/v2/validatePreCheck`（混淆 token、`dm_track`、csrf）：status 1 通过、≥2 过期/失败报错、其他继续等；负数返回码报错，正数视为仍在等待，-101 为登录失效。WebGL 指纹字符串由明文现场编码，不内嵌参考实现的常量。
- **未改动**：60024 流程不变；不带 voucher 的 60043 仍是原写死链接并手动“继续开播”。未实现参考实现的 `ReportFaceRecognition` 上报（参考实现中与轮询并行、结果不参与流程）。
- **桌面/界面**：`face_kind` 改由 `FaceChallenge` 推出，新增快照字段 `face_waits`（可查询结果的挑战为 true）；混淆 token 只留在 Rust，不进快照。界面自动等待改为看 `face_waits`，因此新版验证与 60024 一样扫码通过后自动重新开播；`face.check` 只接受可查询的挑战。
- **证据**：引擎新增 5 项测试（register 内容解密及错误 voucher/非 realname/损坏数据拒绝、token 混淆可还原且每次不同、realname 链接主机与双重编码、指纹结构、完整 60043 流程：仅一次 startLive、注册参数、内嵌身份头、每次轮询同一 token、状态 0/正码/1/2/负码的处理），桌面测试改为覆盖 Manual/Risk 挑战与快照不泄露 token，前端新增 1 项（60024 与带 voucher 的 60043 自动等待，无 voucher 的 60043 不等待）。`cargo fmt --check`、`cargo clippy --workspace --all-targets -D warnings` 通过；引擎 361、桌面 222 通过；前端 `node --test` 199/199。三个 headless 浏览器脚本（`test-ui-broadcast.cjs`、`test-ui-lake*.cjs`）的夹具已补 `face_waits`，但本机未安装 Playwright（`MODULE_NOT_FOUND`），未运行。
- **仍未验证**：没有用真实账号触发 60043、扫码完成实名人脸、或确认通过后 startLive 返回推流地址；解密格式只与参考实现及自造夹具对照，未见过真实 register 响应。没有重新打包。

## 2026-10-27：开播反复人脸验证调查

- 复核当前 `crates/engine/src/broadcast.rs`：开播使用 `pc_link`、动态获取直播姬版本与签名，调用 `room/v1/Room/startLive`；只有服务端返回 60024/60043 时进入人脸验证处理。该实现原本参考 Zarosmm/obs-bilibili-stream；上游目前同样调用此接口并处理人脸验证，不能据此声称其解决了重复验证。上游用户也曾报告插件要求验证而手机开播不要求：https://github.com/Zarosmm/obs-bilibili-stream/issues/12 。
- 当前界面等待验证时最多两分钟、每五秒重新发起开播请求，返回新的验证信息会替换当前二维码；是否影响验证有效期或后续场次风控尚无服务端证据。此前 2026-10-03 的手动重试描述不代表现行界面行为。（**更正**：本轮重读 `crates/desktop/src/broadcast.rs` 与 `ui/app.js`，等待期间界面调用的是 `bili.broadcast.face.check`，即只轮询 `IsUserIdentifiedByFaceAuth`，不会每五秒重新调用 `startLive`；上述“每五秒重新发起开播请求”的说法不成立，保留原文以记录该更正。）
- B站开放平台提供直播 OAuth 接入，但直播能力须单独申请报备：https://bilibili.apifox.cn/doc-7499516 。公开文档未证明它免除人脸验证。本次未修改开播协议或验证流程，也未使用真实账号开播、关播或验证；原因尚未确认，需相同账号、分区和环境下对比实际返回码及验证结果，避免收集 Cookie、推流码或验证链接。
- 同轮补查发现 `Radekyspec/StartLive` 曾发布降低频繁扫脸的临时方案（请求参数、buvid、重新登录；作者仅报告两个账号短期改善），并在 1.1.0 发布说明列出新版 `v_voucher` 人脸识别支持：https://github.com/Radekyspec/StartLive/releases/tag/1.1.0 。这提供了继续对照开源实现的方向，不能概括为其他项目均无处理方案，也不能认定必须分析直播姬。具体源码差异和对本项目的实际效果仍待核实。

### 2026-10-27 续二：审计后重做设备标识（取代下一节的实现部分）

审计结论：下一节记录的实现有三个问题。一是它把 `finger/spi` 取到的**网页** buvid3（`…infoc`）配上直播姬 UA 发出去，而 StartLive 0.8.4 用的是应用形态 buvid，并且每个请求都加 `buvid` 请求头，这个头它没有发。二是它把标识存在账号会话里，登出、会话过期后重新扫码就会换成新设备。三是网络偶发失败会把回退值永久固定下来。另外，下一节说“调用序列与官方一致、只差客户端身份”，这个前提并不成立：`bililive_secret.dll` 里有 `passport.bilibili.com/api/v2/oauth2/access_token`、`data.token_info.access_token`，它的 Cookie 模板 `buvid3={0}; DedeUserID={1}` 里没有 SESSDATA，说明官方用 OAuth access_token 认证，本项目用的是网页扫码得到的 SESSDATA 加空 `access_key`。

本轮修改：

- 已撤回上一轮的会话级设备逻辑：`finger/spi` 请求、`BiliSession.buvid4`、`has/set_device_buvid`、`generated_device_buvid`、`ensure_bili_device`（启动、登录、开播前三处调用）及其测试。`bilibili.rs`、`app.rs`、`app_tests.rs` 只剩本会话之前就有的入场发言改动。
- `crates/engine/src/broadcast.rs` 新增 `LivehimeDevice`：每个数据目录在本地生成一次，形态为 `<大写带连字符 UUID><PID>user`（即 `%s%duser`，与 StartLive `gen_buvid` 相同），不发任何注册请求。解析时严格校验格式，`Debug` 输出脱敏。
- `crates/engine/src/storage.rs` 新增 `load_or_create_livehime_device()`：以 DPAPI 保护存入 `protected_secrets('livehime_device')`，与 B 站会话分开保存。登出（`clear_bili_session`）不会删除它；只有“清除全部数据”才会重置。存储值损坏时报 `DV-S49`，不会悄悄换成新值。配置导出与备份不包含它，沿用 `protected_secrets` 的既有规则。
- 以直播姬身份发出的请求（startLive、人脸状态查询）现在带：`User-Agent: LiveHime/<版本> … build/<build> osVer/10.0_x86_64`、`buvid: <设备标识>` 请求头，以及 `Cookie: SESSDATA; bili_jct; DedeUserID; buvid3=<设备标识>`，不带 Origin/Referer，也不带扫码得到的网页 buvid3。网页身份的请求（房间信息、分区、改标题、下播、版本查询）和弹幕 WebSocket 不变。
- 进程内还没有版本号时（例如重启后直接查人脸状态），会先查一次版本，因此直播姬身份的请求不会再落回 Chrome UA。版本缓存改成可注入：生产环境共用进程级缓存，每个测试夹具有自己的槽位，测试之间不再互相影响。
- startLive 参数补上 StartLive 所带的 `type=2`，签名参数集合与其 `START_LIVE_AUTH_CSRF=True` 路径一致。

验证（均在本机实际运行）：

- `cargo fmt --all -- --check` 和 `cargo clippy --offline --locked --workspace --all-targets -- -D warnings` 均通过。
- `cargo test --offline --locked --workspace`：桌面 220 通过 / 4 忽略，引擎 349 通过 / 3 忽略，代理集成 1 通过，0 失败。照例按名称跳过 4 个需要创建符号链接的测试（本机进程缺少 `SeCreateSymbolicLinkPrivilege`）。桌面比上一轮少 3 个，是撤回的会话级设备测试。
- 新增或改写的测试：
  - `broadcast::tests::desktop_identity_reaches_the_face_check_with_the_announced_version_and_device`：startLive 和人脸查询逐字带 `buvid` 头、`buvid3=<设备>` Cookie 和 LiveHime UA，不带 Origin/Referer，也不泄出网页 buvid3；网页身份请求不带设备标识；人脸查询复用开播时取得的版本，不重复查询。
  - `broadcast::tests::device_identity_is_the_desktop_clients_generated_shape`：生成值的形态，以及小写、无连字符、缺 PID、PID 过长、分号、全角数字等非法值都被拒绝。
  - `broadcast::tests::face_status_uses_existing_room_and_never_starts_or_creates_a_challenge`：冷启动时先查一次版本，之后 4 次查询都用 LiveHime UA。
  - `broadcast::tests::signed_start_fetches_current_version_and_returns_redacted_secrets`：增加对 `type=2` 和 `platform=pc_link` 的断言。
  - `storage::tests::livehime_device_is_created_once_and_outlives_the_bili_session`：设备标识只生成一次，重开数据库和登出后不变，存储值损坏时报 `DV-S49`。
- 没有用真实账号做任何验证，也没有重新构建 release。

仍未解决：没有用真实账号开播。如果实播后仍每次返回 60024，可以基本排除设备标识这个原因；下一步应评估改用直播姬式的 OAuth access_token 登录。那是另一项较大的改动（登录流程、令牌刷新和存储都要变），本轮没有做。

### 2026-10-27 续三：合并前审查与进场播报设置

- 进场播报（2026-10-20 的后端改动）改为**默认关闭**：`events.entry_on` 默认值、以及旧配置缺少该字段时的默认值都改为 `false`；默认文案改为 `{user_name}进入了直播间`。设置 → 高级 → “播报哪些消息”新增“观众进场”开关，“播报模板”新增“观众进场”一行，可以自由编辑，并能一键恢复默认；“恢复默认”也会把这个开关关掉。英文文案为 “Viewer entries”。
- 审查了今天上午其他 Agent 写的 60024 人脸状态轮询（`face.check`、`face_kind`、界面等待/重试、60043 改为手动继续）。Rust 端只在存在当前 60024 挑战且二维码还在时才查询，查询结果不改动房间状态，登出时会清空，未发现问题。界面端：重新渲染、切换面板、换分区都会取消旧的自动续播，查询通过后才重新开播，查询失败时清掉旧二维码并显示错误。`scripts/test-ui-broadcast.cjs` 在上午的改动后一直没跑通：其中“人脸面板打开时改分区”这一步需要点击被人脸面板遮住的标题，界面上做不到这个操作，因此删除了这一步，代码中对应的分区保护保留不动。上午那一节（“开播反复人脸验证调查”）写的“本次未修改开播协议或验证流程”，与这批实际代码不符，以本条为准。
- 验证：`cargo fmt --all -- --check`、clippy `-D warnings`、`git diff --check` 均通过。Rust 全量测试（照例跳过 4 个符号链接测试）桌面 220、引擎 349、代理 1 通过，0 失败；`node --test` 198/198 通过。浏览器 UI 测试 `test-ui-broadcast` 15/15、`test-ui-lake-settings`（新增进场开关与模板断言）、`test-ui-lake-redesign` 13、`test-ui-lake` 21 全部通过。没有真实直播间、真实账号或物理出声的验证。

### 2026-10-27 续：设备标识差异与本轮修改

> 本节的实现部分已被上一节“续二”取代并撤回，这里只保留证据和当时的记录。

**证据（静态与对照，均为本机实际取得）**

- 直播姬 7.30.0.9821（`C:\Program Files\bililive\livehime`，以下为只读字符串/偏移证据）：`bililive_secret.dll` 中存在 `LiveHime/{0} os/Windows pc_app/livehime build/{1} osVer/{2}_{3}`（0xA8B250）作为其 HTTP User-Agent；`buvid3={0}; DedeUserID={1}`（0xAC94C8）、`Failed to read buvid from file`（0xAC93C8）、`Making a user-generated buvid`（0xAC94E8）、`%s%duser`（0xAC9508）表明它把 buvid **持久化到文件**、读不到时才用“UUID+PID+user”格式生成一次，并在 API Cookie 中带上 `buvid3`。同一 DLL 还含 `getHomePageLiveVersion`、`room/v1/Room/startLive`、`prelive/IsUserIdentifiedByFaceAuth`、`prelive/ReportFaceRecognition`、`prelive/PreCheck`、`set-area-tags`、`open-live-room`（解析 `data.need_face_auth`、`data.qr`）等，说明官方客户端的开播、验证流程与我们的调用序列一致，差异在**客户端身份**而非接口。
- StartLive 0.8.4 的发布说明与 diff（`https://api.github.com/repos/Radekyspec/StartLive/compare/0.8.3...0.8.4`）：新增持久化 `app_settings.app_buvid = gen_buvid()`（`uuid4().upper()+pid+"user"`），每个请求加 `buvid` 头，并把 User-Agent 换成 `LiveHime/<版本> os/Windows pc_app/livehime build/<build> osVer/...`；发布说明称这是“降低频繁扫脸”的临时方案，并给出“扫脸→开播→立即下播→等 1–5 分钟→重复”的步骤，作者仅报告两个账号短期改善。
- Zarosmm/obs-bilibili-stream（`src/bilibili_api.cpp`）与我们改动前一致：`Origin/Referer: link.bilibili.com` + Chrome UA、无 `buvid`、参数集为 room_id/area_v2/platform/backup_stream/csrf/csrf_token/build/version/ts；三参数对照说明本项目与之同源同缺口。
- 实测匿名设备标识接口可用：`GET https://api.bilibili.com/x/frontend/finger/spi` 返回 `data.b_3`/`data.b_4`；本轮新增的在线只读探针 `bilibili::tests::device_buvid_online_probe` 通过，实际取得 buvid3 46 字符、buvid4 76 字符（只打印长度，不打印标识值）。

**推断（未证实）**：B站把“已人脸核验”的豁免与账号+设备标识关联。本项目此前只从扫码响应的 Set-Cookie 偶然取 `buvid3`，多数情况下一个都没有，于是每次开播都被当作新设备；官方直播姬与 StartLive 都长期复用同一个 buvid，所以不会每次要求验证。该推断无法在离线环境证伪，需要真实账号实播验证。

**本轮实际修改（离线可验证部分）**

- `crates/engine/src/bilibili.rs`：`BiliSession` 增加 `buvid4`；新增 `has_device_buvid`/`set_device_buvid`（写入 Cookie 前重新校验长度与字符）、`QrLoginClient::device_buvid` 读取 `finger/spi`、`parse_device_buvid`、以及官方同形的 `generated_device_buvid()`（`<UUID 大写><PID>user`）；`cookie_header` 现在带 `buvid3` 与 `buvid4`；扫码 Set-Cookie 也会收集 `buvid4`。设备标识随会话进入既有 DPAPI 密文，不新增明文文件、不导出。
- `crates/desktop/src/app.rs`：新增 `ensure_bili_device()`，在启动与登录后的 `refresh_bili_profile()` 中调用；会话已有标识时立即返回，缺失时优先取 `finger/spi`，该请求失败（离线/5 秒超时）时改用本地生成格式并照常持久化，因此不会停留在“每次都是新设备”。
- `crates/desktop/src/broadcast.rs`：开播前再兜底调用一次 `ensure_bili_device()`，覆盖启动时离线、之后联网开播的情况。
- `crates/engine/src/broadcast.rs`：`startLive` 与人脸状态查询改以 `ClientIdentity::Desktop` 发送 `LiveHime/<动态版本> os/Windows pc_app/livehime build/<动态 build> osVer/10.0_x86_64`，并且不再带浏览器的 `Origin/Referer`；`room/v1` 的房间信息、分区、改标题、下播与版本查询仍用原有网页身份。版本/构建立即缓存，供同一次开播流程的人脸轮询复用。签名参数补上官方签名器始终携带的空 `access_key` 字段。

**验证（实际执行）**

- `cargo fmt --all -- --check` 通过；`cargo clippy --offline --locked --workspace --all-targets -- -D warnings` 通过。
- `cargo test --offline --locked --workspace`：桌面 223 通过、引擎 350 通过、代理集成 1 通过，0 失败；另有 4 个依赖创建符号链接的测试因当前进程缺少 `SeCreateSymbolicLinkPrivilege`（Win32 1314）在准备阶段失败，与本次改动无关，已按名称跳过并单独记录，不能用它们的状态推断产品行为。
- 新增回归：`broadcast::tests::desktop_identity_header_reaches_the_face_check_with_the_announced_version`（断言 startLive 与人脸轮询都带动态 LiveHime UA、不带 Origin/Referer、仍带 Cookie；版本查询保持网页身份）、`broadcast::tests::announced_version_reaches_a_client_created_for_a_later_command`（每个开播命令各自新建客户端，人脸轮询仍使用启动时公布的版本）、`bilibili::tests::device_identity_is_validated_persisted_and_sent_as_cookies`、`bilibili::tests::fetched_and_generated_device_identities_stay_bounded`、`app::tests::stored_device_identity_is_reused_instead_of_registered_again`（已有标识时不再注册、不覆盖）、`app::tests::unreachable_device_endpoint_still_stores_one_stable_identity`（接口不可用时仍只保存一个生成标识，第二次不再改写）、`app::tests::late_device_reply_cannot_identify_a_logged_out_account`（登出后迟到的设备回复不会写回会话）。
- 与本次改动同时保留的既有失败/受限记录：`app::broadcast` 的 OBS 夹具在整机并行测试时曾出现一次固定端口绑定失败，单独重跑 3 次均通过，属于测试夹具端口竞争，未改产品代码。
- 本机 `cargo build --offline --locked --release -p danmakuvoice` 成功（2 分 23 秒），产物 `target/release/danmakuvoice.exe`，19,779,584 字节，SHA-256 `6812259B8C755EA271572590068E6955D8AD82E302CB736C03FA3C63BC14A074`。只是本机自测构建，未签名、未打包、未发布。

**仍未完成（不能声称已解决）**

- 没有用真实账号开播/关播，也没有验证服务端是否因此停止返回 60024。预期是升级后第一次开播仍可能需要扫脸一次（新设备标识首次出现），此后不应每次再要求；这只是待验证的预期。
- 若实播仍每次返回 60024，下一步需要同一账号下的对照证据：开播前后端返回码、是否 60024/60043、是否带 `v_voucher`，以及直播姬同一时段是否也被要求验证。不要在 Issue 或日志中贴 Cookie、推流码或验证链接。
- 60043（`v_voucher`，`/x/gaia-vgate/v2/validatePreCheck` + `dm_track`）仍未实现，遇到时仍提示改用官方直播姬；这与“每次都要验证”的问题不同，未在本轮处理。

最新：2026-10-14 仓库维护与全面审查，见文末同名章节（含 Git 基线对齐、本轮修复与待办清单）。

更新：2026-10-07（北京时间；UTC 2026-10-06）。本轮以本机最新未提交工作树为基线，在隔离副本完成审查、修复和测试，随后按用户要求安全合回 `E:\AITTS\DanmakuVoice`。用户既有修改和 Git index 保留，未覆盖既有发行包或个人配置，未提交、推送或发布。当前结果不是正式发行或实播验收。

## 追加：已合入代码的 30 分钟隔离长测（2026-10-07）

- 实际计时 `2026-10-06T18:53:27.425Z` 至 `2026-10-06T19:23:27.430Z`，主窗口持续 **1800.005 秒**。10 轮，每轮 60 秒受控负载、60 秒前台空闲、60 秒最小化空闲；9 次轮间恢复及最后恢复后点击实际标题栏 X。不是把准备、编译或预演时间计入 30 分钟。
- 开始前再次备份当前 242 个源码文件及 index，位于 `target/soak-20261007/pre-soak-source.zip` 和 `baseline.json`。没有新的产品代码修改；33 个 UI 文件与已合入版本逐字节一致，原有布局、字体、动画保留。原测试包 EXE 哈希仍为 `8f1c4ecafdc8b03b2164f9a70f0a65bed860176b351341dd4336ec87a35e2a54`。本次只新增测试目录中的夹具/脚本，并更新本进度和报告。
- 执行边界：原生 release 窗口使用新数据目录、关闭应用联网、注入虚构界面快照；独立 Rust 测试进程使用真实事件流水线、规则、队列、TTS/FFmpeg 解码和 OBS 客户端，服务只绑定回环，音频只写内存。它们是两层并行测试，不能称为单一 UI→真实 TTS 的端到端实播验收。专用副本仅增加 CDP 参数和 cfg(test) 模块，不随生产包交付。
- 计时区间内的引擎结果：**6000 条模拟弹幕**（并逐条验证去重），**420 个任务：240 完成、180 预期取消、0 失败**；360 次模拟 TTS 流请求，130 个模拟 OBS 请求。140 组控制操作最大耗时 6 ms（包含启停/状态探测，非纯 UI 延迟）。历史上限 100、待播上限 64 持续断言；稳定空闲的 1150 条秒级记录均为队列空、活动模拟连接为 0。实际非零 PCM 内存样本 6220432 个，没有打开真实声卡。
- 必须保留的夹具异常：原计时循环在 await tick 之前检查截止时间，导致 1800.015 秒又处理 1 条事件、提交 3 个任务；原始最终计数因此为 6001 事件/423 提交，而逐秒终态统计仍是 240 完成/180 取消。随后 stop_all 和队列 actor 关闭完成，不能把尾部 3 个未单独记录终态的任务伪装成已逐条验证。最终取消还触发模拟 HTTP helper 的一次“尚未收到 headers 就断开”断言；主测试虽报告通过，原日志不是零异常。该异常发生在测试夹具，不是生产服务代码。已保留原夹具于 `frozen-run/`，在测试副本修复截止检查、正常早断连和 JoinError/终态核对；针对断连的回归（空请求、半截 headers 两种）通过，修正夹具的 15 秒原生回归通过且无 panic、计数闭合。没有把短回归冒称为再次重跑 30 分钟。
- 原生结果：30/30 阶段完成，页面异常 0；前台各阶段帧间隔 P99 8.70–8.70 ms，最大单帧 75.30 ms，Long Task 最大 0.00 ms。9 次恢复至两帧中位数 21 ms、最大 62 ms，含自动化开销。最小化帧时序单独保留，不混入前台统计。
- 收尾：实际 X 退出 **82 ms**，启动方句柄确认退出码 0；PID＋创建时间检查无已记录受管进程存活，两个服务端口和 CDP 端口全部重新绑定成功，队列 actor 关闭。最终结果见 `run-1800/results.json`、`engine-result.json`、`native-exit.json`、`cleanup.json`。
- 采样：205 组进程/CPU/GPU/TCP 数据，采样间隔中位数 8.78 秒，GPU 读取错误 0、TCP 读取错误 0。CPU 原始值按单逻辑核心计，本机 32 逻辑处理器，换算整机容量需除以 32。Node 驱动和采集器与产品进程分开；短寿命 FFmpeg 峰值可能落在采样间隙。进程级观察到 WebView 运行时后台外连，未据此假称所有系统流量都被阻断；应用页面外部资源请求由测试驱动阻断，没有真实账号或服务调用。

| 进程范围 | 同阶段比较 | 私有内存 MiB，早 → 晚 | 变化 MiB | 拟合 MiB/分钟 | 句柄，早 → 晚 |
| --- | --- | --- | --- | --- | --- |
| 原生窗口（主进程 + WebView2） | 负载 | 429.80 → 435.86 | +6.06 | +0.420 | 4072.5 → 4054.5 |
| 原生窗口（主进程 + WebView2） | 前台空闲 | 427.71 → 429.74 | +2.03 | +0.384 | 4070.0 → 4062.5 |
| 原生窗口（主进程 + WebView2） | 最小化空闲 | 409.76 → 414.47 | +4.71 | +0.261 | 4051.0 → 4043.5 |
| 独立引擎 fixture + FFmpeg | 负载 | 7.22 → 7.34 | +0.12 | +0.004 | 152.0 → 152.0 |
| 独立引擎 fixture + FFmpeg | 前台空闲 | 6.96 → 7.31 | +0.35 | +0.015 | 150.0 → 150.0 |
| 独立引擎 fixture + FFmpeg | 最小化空闲 | 6.92 → 7.31 | +0.39 | +0.017 | 150.0 → 150.0 |
| 上述测试进程合计 | 负载 | 437.02 → 443.17 | +6.15 | +0.422 | 4226.0 → 4206.5 |
| 上述测试进程合计 | 前台空闲 | 434.67 → 437.05 | +2.38 | +0.400 | 4220.0 → 4212.5 |
| 上述测试进程合计 | 最小化空闲 | 416.68 → 421.78 | +5.10 | +0.278 | 4201.0 → 4193.5 |

表中比较取第 3–4 轮与第 9–10 轮各阶段末尾 3 个样本的中位数；拟合使用第 3–10 轮同阶段末尾数据，剔除首次缓存预热。工作集会因最小化被 Windows 回收，不能用工作集下降替代私有内存或泄漏结论。

| 阶段（第 3–10 轮） | CPU 单核中位数 / P95 | 折算本机整机中位数 | GPU 3D 中位数 / 最大 | 专用显存 MiB 中位数 / 最大 |
| --- | --- | --- | --- | --- |
| 负载 | 45.52% / 45.89% | 1.422% | 2.48% / 3.42% | 125.40 / 133.39 |
| 前台空闲 | 34.10% / 45.55% | 1.066% | 2.08% / 3.09% | 122.79 / 207.22 |
| 最小化空闲 | 0.00% / 22.49% | 0.000% | 0.00% / 0.00% | 119.68 / 120.52 |


CPU 为采样到的原生窗口和独立引擎进程合计；相邻采样的 CPU 差值区间可能跨阶段边界。GPU 为 Windows 暴露的 3D 引擎计数器之和，不是通用整卡利用率。收尾退出后的样本仅保留在原始日志，不计入阶段趋势。

- 结论：本轮没有复现需要改动产品代码的新故障。10 轮负载中的队列、历史和连接保持有界，句柄不随轮次累积，退出后记录到的受管进程及端口均释放。面板操作的私有内存峰值会回落；预热后前台空闲原生进程树的早/晚中位数为 427.71/429.74 MiB，增加 2.03 MiB，句柄中位数从 4070.0 到 4062.5。网页堆与 DOM 数量也保持相近范围。小幅 WebView 私有内存漂移与运行时缓存/分配器保留相容，但仅凭本次采样不能确认归因，更不能据此证明长期绝无泄漏。新发现并修正的是测试工具的时间、身份与断连边界问题；原始失败和正式运行末尾的夹具异常均保留。
- 限制：这是 Ryzen 9 9950X3D / RTX 5090 D / Windows 11 本机、带 CDP 与采样开销的一轮 30 分钟观察，没有真实直播账号、网络弹幕重连、实际 GPT-SoVITS 模型、声卡播放、麦克风、真实 OBS 推流或低配置机器验收。模拟弹幕在事件/界面层注入，HTTP TTS 和 OBS WebSocket 是本地模拟端点；原生 UI 与真实引擎以两个测试进程分别执行。没有发布或推送。 本轮未修改产品代码，原来的 fmt、clippy、481 项 Rust、172 项 Node、31 项 Python 和原生 8 组结果仍是上一轮实际执行的结果，没有冒称此次重跑全量回归。
- 预演日志完整保留，出现的问题均为新测试脚本的进程时间精度、UIAutomation 就绪等待、退出码归属和 PowerShell 数组读取。运行中正向自检还发现 ISO/UTC 与 CIM/本地时间直接比较会漏报存活进程，现统一 UTC；修正后匹配 9 个实际存活进程，时间改变 1 ms 的负向对照被拒绝。早期预演的“无残留”不能单独当作进程清理证据，以正式 1800 秒的修正后结果为准。未改动产品代码来使指标通过。可重复步骤在 `target/soak-20261007/REPRODUCE.txt`，原始数据、趋势图、源夹具和失败预演均归入证据包。

## 合回原项目（本轮最终状态）

- 合入前完整复核 30 文件差异和实际测试/性能证据，确认不含个人配置、缓存、测试数据或构建产物；235 个基线文件、Git index 和 Git status 在复核前后均一致，可见同项目其他任务为空闲或未加载。
- 已用防覆盖工具合入 25 个修改文件及 5 个新增源码/测试文件。所有目标写入前核对旧哈希，写入后与隔离副本逐字节一致；210 个未涉及基线文件完全保留。没有 reset/checkout 或索引写入。
- 原文件备份：`target/audit-apply-backup-20261006T181513Z-93760/`；完整原始源码 ZIP、原始已暂存/未暂存差异及 index 备份仍在 `target/audit-20261007/`，合入过程和逐文件核验见 `target/audit-20261007/integration/`。
- 原项目目录再次通过 fmt、clippy（零警告）、Rust **481 通过 / 0 失败 / 10 忽略**、Node **172/172**、Python **28+3**；原目录发送 UI **45**、历史恢复 **16**、布局一致性 **2802/2802** 检查通过。日志位于 `target/audit-20261007/integration/`。Python shim 首次误填测试目录，修正为 `crates/desktop/python` 后 3 项通过；初次命令错误保留。
- 从原项目重新构建 release 成功，新 EXE SHA-256 为 `8f1c4ecafdc8b03b2164f9a70f0a65bed860176b351341dd4336ec87a35e2a54`，与隔离路径构建的旧 EXE 分开记录。新 EXE 原生退出/受管服务测试最终 **8/8**，见 `integration/native-owned-identity/results.json`；无真实账号、TTS 模型、音频采集或 OBS 操作。
- 合入后原生测试初轮最后一组误报残留：编译器辅助进程 VCTIP 在 18:16:43 UTC 已启动，测试服务在 18:19:57 UTC 才创建，其旧父 PID 被测试 conhost 复用。测试脚本已按 PID＋创建时间识别进程，补 4 项确定性回归并复测全部 8 组通过；未停止该无关进程。资源采样脚本复用同一身份过滤，并通过隔离采样冒烟。新增的两个测试辅助文件使本轮最终变更为 **32 文件（25 修改、7 新增）**；生产 Rust/前端代码与原先已验证版本一致。
- 旧性能样本没有 VCTIP/other 分组记录，但未保存进程创建时间，不能追溯排除所有 PID 复用；资源结果仅作探索性比较。前台 P99 不变不是性能提升证据；没有重新宣称整机 CPU/GPU 改善。
- 最终合入交付位于 `target/audit-20261007/integration/deliverables/`，包含合入报告、32 文件审阅补丁、242 文件当前源码快照、原项目重建的隔离测试包以及 SHA-256 清单。上一阶段 `target/audit-20261007/deliverables/` 保留为隔离阶段历史快照，不混用两次构建的 EXE 哈希。

全量 Rust 输出中的 10 个 ignored 项逐项如下（最后一项由父集成测试单独执行）：

| 用例 | 未默认执行的原因 |
| --- | --- |
| `app::tests::local_output_test_reaches_physical_device_without_cloud_login` | 会向真实默认声卡播放 600 ms 音调，本轮不操作真实播放设备。 |
| `local_service::tests::live_dots_shim_absolute_reference_and_owned_cleanup` | 需明确选择实际 dots 安装和参考 WAV。 |
| `local_service::tests::live_gpt_sovits_atomic_pair_reference_and_owned_cleanup` | 需实际 GPT-SoVITS 模型对及参考音频。 |
| `updates::tests::published_release_is_current` | 需发布后的 GitHub 正式版本；本轮未发布。 |
| `audience::tests::public_audience_endpoint_acceptance` | 需真实 B 站网络和指定测试房间。 |
| `broadcast::tests::public_broadcast_metadata_online_probe` | 对真实公共分区/版本接口的只读在线探测，本轮未执行。 |
| `tts::fish::tests::live_free_model_short_synthesis` | 需明确选择本地 Fish Audio 账号并真实合成。 |
| `selected_saved_account_returns_personal_packages_and_original_texts` | 需明确选择真实应用数据库和账号表情包预期值。 |
| `online_proxy_reaches_fish_credit_endpoint` | 需明确选择实际 HTTP 代理并访问 Fish 接口。 |
| `proxy_child` | 隔离集成辅助用例，不独立默认运行；父测试启动此 helper 的本地路径已通过。 |

## 本轮基线与证据

- 基线提交 `8568e13d310a3312254e054a40934ffdf4a8b1eb`；开始前保留已暂存/未暂存 diff、index 备份和 235 个源码/文档/资源文件的 ZIP 与 SHA-256 清单。最新本地修改均包含在副本中，未用远端覆盖。
- 审查与修复仅涉及本项目；其它 TTS 项目和正在运行的用户应用未改动。测试只结束本次创建的进程；真实音频、麦克风、账号、付费 TTS、开播/停播、真实 OBS 配置均未操作。
- 原始证据位于 `target/audit-20261007/`（相对于原项目），包括失败复现、修复后日志、原生窗口和性能原始数据。成功结果以下表所列最终日志为准，早期失败日志保留。
- 架构为 Rust engine + Tauri/WebView2，前端编译时嵌入；保留现有产品名称、布局、美术、字体、CSS 和动画。测试模拟服务位于测试脚本/fixture，未添加生产模拟适配器或隐式服务回退。

## 本轮模块结论与修复

| 模块 | 审查结论与实际修复 | 针对性证据 |
| --- | --- | --- |
| Windows 本地服务、FFmpeg 及进程树 | 原来的“先启动再加入 Job”允许立即派生的子进程逃逸。改为 CreateProcess 的 Job 属性在创建时归属私有 kill-on-close Job，限制继承句柄，等待实际进程句柄结束；启动失败与主进程被强制结束也释放整棵受管进程树。 | 无延迟立即派生子进程、重复停止/端口复用、主进程强制结束、失败启动和重复失败句柄计数回归；真实 FFmpeg 解码回归。 |
| 外部 OBS 生命周期 | 独立 OBS 不归属 TTS Job；启动时禁止继承任何父进程句柄，避免与并行创建的解码/日志管道竞争而阻塞 EOF。启动前在锁内复核取消与请求代次。 | 独立测试进程仍存活时，刻意暴露的管道写端未被继承、读端及时 EOF；未启动或停止真实 OBS。 |
| 窗口退出与异步任务 | 退出变为不可逆终止状态：取消调度、连接、二维码、试听、服务启动和叠加层；拒绝迟到命令、音频设备恢复和状态回写。前端退出超时后转入原生退出，重复关闭/页面重载不清除退出期限。 | 终止后设备不得重建、服务代次不变、重复退出安全、页面重载及迟到回执回归；最终 EXE 的 8 组原生生命周期测试。 |
| 叠加层连接 | 原来未发完 HTTP 请求头的客户端可越过 SSE 取消范围。现在整个已接受连接都绑定服务器生命周期，关闭时读写一起取消。 | 修复前超时复现；修复后半请求及时 EOF，监听端口可重新绑定；重连 10 项、内容保留 16 项检查。 |
| 弹幕连接、重连与会话 | 保留已有背压、帧大小、重连及取消约束；修复短房间号和真实房间号混用导致的会话计数、叠加层和发送表情状态失配。停止后保留解析出的房间号。 | 短号 2 / 真实号 800 的连接、停止和计数回归；弹幕/会话/表情浏览器回归。未进行真实账号联网验收。 |
| TTS 队列、取消、音色及服务状态 | 审查 scheduler/playback、四种适配器和本地服务状态；去除与当前连接无关的豆包设备标识预创建；停止期间不得由晚到设备检查恢复播放。空队列音频回调批量填静音，真实 PCM 与取消代次语义不变。 | PCM 样本格式、部分填充、取消代次及下一回调取新数据回归；纯内存基准通过 204 格式/音量组合和 3 个回调边界。 |
| 配置保存与迁移 | 故障注入证明部分命令报保存失败后实体已经提交，重试会重复创建。预设、连接、音色、参考音频及默认规则修复使用同一 savepoint；导入的默认规则修复纳入已有事务及资源回滚。 | SQLite 拒绝默认规则写入时连续失败均保留零新增实体，解除故障后仅创建一次；预设、dots 音色及迁移回归。 |
| UI 保存、重复点击和关闭 | 修复失败保存 Promise 阻塞后续关闭、旧元数据覆盖当前编辑器、保存中再次编辑丢失以及创建重复音色。按表单串行保存并补存最新版本，失败保留草稿，迟到结果按编辑器及配置代次校验。 | Node 新增竞态/拒绝/重试回归；设置稳定性、音色、别名、输入法和关闭路径浏览器检查。 |
| 直播管理、OBS 通信与状态 | 开播相关动作前复核内存账号与保存账号一致；设置或密码变化取消旧 OBS 请求，迟到结果不能覆盖新配置。请求等待采用绝对期限，无关帧不能无限续期。 | 仅回环 WebSocket：错误 request ID/无关消息洪泛、改设置时取消码率请求和 busy 恢复；直播/OBS UI 使用虚构 fixture。 |
| 观众、房管、发送、界面与资源 | 审查异步 owner/epoch、重复操作、编辑草稿、缓存及边界。关闭的历史弹窗延迟生成 DOM；舞台只计算实际展示的最后 5 条；相同主题图标/时钟不重复写入。保留影响结束状态按钮的第二次更新。 | 观众 14、房管 31、卡片 46、发送 45、OBS 恢复 16 项；隐藏历史百条刷新无 DOM 改写，打开后内容完整；外观一致性检查见下表。 |

## 本轮最终验证

| 检查 | 结果 | 最终证据（审查根目录内） |
| --- | --- | --- |
| Rust 全 workspace，指定仓库内真实 FFmpeg | **481 通过，0 失败，10 忽略**；含 desktop 196、engine 284、proxy 本地集成 1。忽略项含独立调用 helper 及需明确环境/账号的验收，不能视为通过。 | `rust-full-final2.log` |
| 格式与静态检查 | `cargo fmt --all -- --check`、`cargo clippy --offline --locked --workspace --all-targets -- -D warnings` 通过。 | `fmt-final3.log`、`clippy-final5.log` |
| Node 单元回归 | **172/172**，无跳过。 | `node-full-final2.log` |
| Python 构建/打包脚本与 dots shim | **28 + 3 通过**。 | `python-full-final.log`、`python-shim-final.log` |
| 浏览器功能 | 17 组脚本最终通过；历史弹窗追加回归为 16 项。失败的初轮记录保留，不作为最终结果。 | `verification-summary.json` 对应最终日志 |
| 美术/布局/字体与预览 | **2802/2802** 源布局一致性、**17/17** 字体检查、**137/137** 预览检查，38 状态/76 张 PNG。曾发现结束按钮 6 px 偏移，恢复必要更新后复测通过。 | `lake-parity-final2.log`、`serif-font-final3.log`、`lake-parity-review-final.log`、`lake-parity-final2/review.html` |
| 原生窗口及受管服务 | 最终无调试口 EXE **8/8**：正常 X、启动中关闭、重复关闭、启动失败、强制结束、外部服务保留、连续两次重启。正常退出 29–73 ms，强制结束 14 ms；无残留受管 PID/应用 HWND/Shell proxy，端口可复用。 | `native-owned-final/results.json` |
| 本地优化构建 | `cargo build --offline --locked --release -p danmakuvoice` 通过；常规 release profile，未做本轮正式发行/static CRT/商店签名打包验收。 | `release-final-build2.log` |

本轮早期失败分别涉及实际竞态复现、故障注入、clippy 修正、首次进程创建的系统初始化句柄、缺少被忽略的参考字体缓存、旧测试读取关闭历史弹窗，以及上述按钮偏移。相关修复或测试前提修正后均以表中最终日志复核；没有删除失败记录或把在线跳过项改为成功。

## 本轮性能与交付

- 在 Ryzen 9 9950X3D / 32 逻辑处理器、RTX 5090 D、WebView2 154.0.4258.53 上，对基线与修复版各执行一轮短测试、一轮约 5.5 分钟的加长测试。均是实际 release 原生窗口；仅专用性能副本开启回环 CDP，页面注入相同虚构 IPC 快照，保留生产 800 ms 轮询和原有动画。交付 EXE 不含该调试口。
- 采样记录完整可见子进程树，并区分主进程/WebView/TTS 的 CPU、工作集、私有内存、句柄；GPU Engine 与 GPU Process Memory 记录 GPU 活跃度、专用/共享显存。没有实际 TTS 模型负载，TTS 分组为空，不能据此推断真实模型资源消耗。CPU 百分比是单逻辑核心占比，下表 44.26% 约等于本机总逻辑容量 1.38%。

| 加长测试，相同负载 | 基线 | 修复版 |
| --- | ---: | ---: |
| 前台空闲帧间隔 P99 / 最大值 | 8.7 / 9.0 ms | 8.7 / 16.5 ms |
| 持续弹幕 120 秒，帧间隔 P99 / 最大值 | 8.7 / 9.1 ms | 8.7 / 17.0 ms |
| 设置两轮切换，帧间隔 P99 / 最大值 | 8.7 / 91.4 ms | 8.7 / 75.3 ms |
| 设置 Event Timing 最大事件耗时 / 最大输入延迟 | 56 / 37.3 ms | 64 / 38.4 ms |
| 最小化后恢复至两帧（含自动化开销） | 52 ms | 51 ms |
| 前台空闲：单核 CPU / 私有内存均值 | 29.86% / 446.79 MiB | 31.53% / 439.93 MiB |
| 持续弹幕：单核 CPU / 私有内存均值 | 42.60% / 563.90 MiB | 44.26% / 563.60 MiB |
| 持续弹幕：最忙 GPU 引擎均值 / 专用显存均值 | 3.08% / 231.50 MiB | 2.76% / 225.23 MiB |
| 持续弹幕：私有内存首/末四分之一均值 | 567.51 / 562.39 MiB | 564.88 / 562.69 MiB |
| 负载停止后空闲末四分之一私有内存均值 | 441.74 MiB | 441.77 MiB |
| 关闭的历史列表，120 秒内 DOM 改写次数 | 149 | 0 |

- 加长测试各前台阶段 P99 均约 8.7 ms；修复版另有单次 41.8 ms 的短弹幕阶段帧间隔，不能隐去。设置打开后的首次分类点击至两帧（含 Playwright 等待元素可操作/动画）为 291 → 410 ms，其余分类为 41–75 ms；这不是纯事件处理耗时。两版本均未记录到 Long Task API 的 ≥50 ms 任务，但帧间隔仍有上述尖峰。最小化约 1008 ms 的帧间隔是有意降频，不能混入前台卡顿统计。
- 短/长两轮 CPU、GPU 与内存指标有波动，**未证明整体 CPU/GPU 占用下降或所有尾延迟改善**。确定的局部收益是关闭历史弹窗少约 700 个 DOM 节点、弹幕刷新零隐藏 DOM 改写。两分钟负载内未见持续私有内存增长，负载结束后回落；这不构成小时级内存泄漏或低配置机器验收。
- 纯内存音频填充基准（9 轮交替测量）中，960 样本空队列回调中位数 3680 → 25 ns；25%/75%/完整 PCM 为 3751 → 998、3866 → 2943、3918 → 3902 ns。只测填充循环，按 48 kHz 双声道 10 ms 回调估算空队列节省约 0.0366% 单核，不能称整个音频/TTS 快 146 倍。没有访问真实声卡。
- 原始数据和指标定义见 `performance-summary.json`、四个 `native-perf-*/results.json` / `resources.json`；同时保留失败的仪器搭建尝试。GPU 指标不是 CPU 私有内存替代值；工作集合计可能重复计入共享页，自动化与采样开销对两版本均存在。
- 交付目录为 `target/audit-20261007/deliverables/`：`DanmakuVoice-audit-source.zip` 是包含最新脏改动和本轮修复的完整项目源码快照；`DanmakuVoice-reviewed-changes.zip` 含易读 patch、精确字节 payload、旧/新文件哈希及默认只读的合入工具；`DanmakuVoice-isolated-test.zip` 含无调试口 EXE 和固定独立数据目录/禁网启动脚本；`DanmakuVoice-audit-evidence.zip` 含最终日志、截图与原始性能记录。对应哈希见 `delivery-manifest.json` / `source-manifest.json`，不是仅用 HEAD 推断的源码配对。
- 实测 EXE SHA-256：`b0f29ff8a6c8b46e1017d337624a1d64918bf401d988bd6d43de65b875c2ceb1`。编译器为 Rust 1.98.1，目标 `x86_64-pc-windows-msvc`，`opt-level=s / fat LTO / codegen-units=1 / strip`。源包不含忽略的 vendor/私人数据，不能声称空白机器可离线重建。

## 本轮未完成的验收与最小人工步骤

- 未运行：真实 B 站登录/弹幕连接重连、发送与房管权限、开播/停播、真实 OBS WebSocket/推流配置、GPT-SoVITS 实际模型加载/合成、付费云 TTS、真实音频设备切换/播放/麦克风、低配置机器或小时级持续运行。离线 fixture、原生窗口与真实 FFmpeg 解码不能代替这些验收。
- Windows 受管进程新路径已在本机验证；未覆盖其它 Windows 版本、受限企业 Job 策略或非 Windows 构建。系统明确拒绝创建时保持报错，不降级成失去归属的子进程。
- 修复已经合回，无需用户手动套补丁。离线回归和窗口退出由本轮自动完成；只有需要真实设备和账号验收时，才需单独选择临时配置、服务目录、音色和允许的操作，不直接把普通测试包切到实播。
- 本轮未发布。正式发行仍需按原有许可、对应源码、干净提交、构建配对及平台验收流程执行。

## 历史记录（2026-10-03）

以下是此前工作的原始结论和证据，仅描述当时产物；其中真实音频、发行预检与重建结果不代表本轮已执行。

更新：2026-10-03。本轮全面审查、可执行修复与回归已完成，完整本地开发发行流程预检通过。最终冻结产物位于 `dist/review-20261003-development/`，包级日志与 SHA-256 清单保留实际交付状态。长期设计、构建及许可说明分别见 [架构](ARCHITECTURE.md)、[UI 设计](docs/UI-DESIGN.md)、[FFmpeg 与构建](docs/FFMPEG.md) 和 [发行核验](docs/RELEASE-LICENSE-AUDIT.md)。

## 工作树与证据边界

- 基线为 `main` / `bb9e565a7554dee52495724fe89d766f3a5135ff`，开始时已有大量未提交修改。初始状态、原始差异、139 个文件的逐文件工作树快照、失败日志和原始构建保存在忽略提交的 `target/review-20261003/`。本轮仅增量修改本仓库，不切分支、不重置、不提交、不推送、不发布。
- 实际架构为 Rust engine + Tauri 2 / WebView2 desktop；当前 HTML/CSS/JavaScript 编译时嵌入。保留现有布局、字体、图标、图片、阴影及动画时长/曲线，没有第三次 UI 重做、依赖升级、压壳或运行时下载。
- 测试使用临时目录、回环服务、虚构界面数据和显式指定的随包 FFmpeg。本轮不读写用户真实配置或凭据，不修改其他项目，不调用付费 TTS。离线协议测试、真实设备静音输出和真实账号联网验收分别记述。
- 未提交工作树只能形成明确标识的 **development snapshot**：基准提交不是源码配对证明，源码清单逐文件 SHA-256 与 snapshot SHA-256 才是当前工作树依据。正式发行的干净提交、源码配对与许可门禁继续保留。

## 检查覆盖与实际修复

| 调用链 / 模块 | 本轮检查与处理 |
| --- | --- |
| 启动、资源、包身份、托盘、退出 | 检查 main/startup/resources/package、真实 FFmpeg 提取/修复及关闭路径；隔离 Windows 启动、最小化与窗口关闭冒烟。缓存文件仍逐次校验，内嵌固定字节只计算一次哈希，文件校验使用 64 KiB 缓冲。 |
| 配置、迁移、凭据与导入/导出 | 检查 storage/secrets/migration/legacy 与桌面配置命令；重配置门控提前保护偏好合并；Fish 异步验证在清除/停止之后不得重新写回旧凭据。保留旧配置迁移、DPAPI 和导出排除凭据等既有约束。 |
| 连接、消息、礼物与重连 | 检查 B 站扫码/WBI/WebSocket、事件流水线和 live；在 WebSocket 分配前限制帧/消息为 2 MiB；修正匿名 UID 0 合并及礼物总价有限值边界；无待合并礼物时停止 250 ms SQLite 配置轮询，有待合并礼物时仍响应配置更新。 |
| 规则、声音绑定及 TTS | 检查 rules/model、四个真实服务适配器、流 producer、声音库扫描和超时/取消；producer 异常不能在已经输出部分音频后被当作正常 EOF；扫描版本目录拒绝 symlink/junction/reparse 并限制分配。既有显式回退策略与不重播部分语音的语义保留。 |
| 队列、播放、设备与 FFmpeg | 检查 scheduler/playback/audio/ffmpeg/wav；修复取消后旧任务迟到激活会清空新任务 PCM 的竞态，控制操作以短锁保护，音频回调和逐样本路径仍无锁；停止代次保护重连，旧服务检查结果不得覆盖新配置/手动停止。 |
| 本地服务、错误诊断与更新 | 检查 local_service、diagnostics/error_codes/updates；本程序管理的服务日志各保留最近 5 个、每个 128 KiB，保留未知文件和链接目标；运行态/只读命令不再无故丢弃配置缓存。保留进程归属、错误代码和现有更新入口。 |
| 当前界面与交互 | 检查六个设置分类、引导、弹窗、自动保存、键盘、语言、声音/观众面板和弹幕动画；观众读音改用现有串行自动保存队列，失败保留草稿并可重试，关闭/退出等待保存，输入法组合期间不提前保存；丢弃迟到的旧配置快照；无关运行态更新保留控件 DOM 和焦点。 |
| 构建、包装及文档 | 检查 release/feature 图、依赖、资源清单、构建脚本与 GitHub workflow；选择有实测收益的 Fat LTO；源码 ZIP 使用无损 Deflate；修正进程树 CPU 累计、工作树源码配对、Unicode 路径和 MSIX 从配对源码取材料的边界。 |

## 清理依据

- 删除当前 DOM 不存在的 `renderAvatar`、旧头像/观众菜单/声音菜单 CSS、未使用的 feedNodes 与旧 header portrait 更新路径。核查当前 HTML、前端调用、Tauri 嵌入白名单及测试后删除；实际观众卡片、voice-panel、字体和动画保留。
- 旧别名浏览器测试在 `.avatar-button` 处超时，失败日志保留；按当前弹幕 → 观众卡片路径重写测试，仍覆盖保存失败、重试、快速输入、IME、退出等待、分组与语言，不弱化有效断言。
- 排除生成目录与上游第三方文档后逐份核对 16 份 Markdown。删除已执行完且重复的 `docs/UI-REDESIGN-HANDOFF.md`、`docs/STORE-SCREENSHOTS.md`；有效设计决策集中在 `docs/UI-DESIGN.md`，截图方法合并到商店发布说明。修复链接、嵌入/包装清单和实际设置路径。
- 本文件由约 141 KB 流水账凝练为当前结果与必要历史节点，原始记录仍在初始工作树 ZIP；不另外复制成 archive。LICENSE、NOTICE、法律材料、迁移字段和仍有效约束保留。
- 未删编解码能力、代理支持、音效、字体覆盖或诊断。商店包安装目录 FFmpeg 与普通 EXE 内嵌组件服务不同启动路径，保留现有兼容设计，不把移出必需文件作为瘦身收益。

## 验证结果

- **基线**：Rust 272 通过 / 7 忽略；界面 121/121；包装 Python 10/10、dots shim 3/3；fmt 通过。设置稳定性、语言 8 场景、聚光动画 10 场景通过。旧别名脚本超时已保留并修复。
- **集成**：`cargo fmt --all -- --check`、`cargo clippy --locked --offline --workspace --all-targets -- -D warnings` 通过。指定真实内嵌 FFmpeg 的全 workspace 回归 **292 通过 / 7 忽略**；忽略项为需明确在线条件的测试或被父测试调用的隔离 helper。未以改弱断言或删除有效测试凑通过。
- **Fat release**：engine 单元 185 通过 / 1 忽略，代理集成 1 通过 / 2 忽略；真实 FFmpeg、分段播放、流错误和取消路径均执行。
- **界面**：Node **122/122**；Edge 离线浏览器设置稳定性、语言 8 场景、聚光连续动画 10 场景、当前别名/表情 11 项检查通过。动画测试跟踪连续帧与结束时序，不只检查截图。声音面板/观众面板 1040×740 前后截图各 0 像素差异；`ui-animation-before/after` 各保留 10 场景连续帧结果与关键帧截图。CSS 仅删除废弃选择器，字体/关键帧逐行不变，所有原图、图标、FFmpeg 和锁文件逐字节不变。这不等于所有页面和原生 WebView2 动画完全一致。
- **包装脚本**：Python **26/26**、dots shim **3/3**，6 个 PowerShell 脚本语法检查通过；当前本地 Markdown/HTML 图片引用无坏链。
- **真实设备静音**：release `silent_clip_soak` 运行 30 秒 / 1 秒音效，共 29 条经真实调度器、随包 FFmpeg 和 CPAL 默认设备完成；停止后 current/pending/ring 为空，隔离临时目录清理成功。记录 106 次缓冲空读（包含任务间空闲），未据此声称听感无中断。此探针无 TTS/直播/GUI，也不输出可听声音。
- **原生窗口**：基线、修复后 Thin、Fat 均使用空白独立数据目录和禁网模式启动、最小化后通过窗口关闭，退出码 0，所观察到的本次进程树全部退出。首次探针因最小化后 MainWindowHandle 指向线程事件窗口而超时，保存初始真实窗口句柄后复测通过，未误判为程序缺陷。
- **完整开发包预检通过**：源码逐字节及 snapshot 配对、325 个 Windows 构建 / 504 个完整锁定 Rust 归档、原始许可文本、源码 `-VerifyOnly`、禁网/限制 PATH/无 FFmpeg sidecar 的单 EXE 8 秒启动、MakeAppx 语义验证和全部 stage 字节核验。未签名 MSIX 不作为普通用户安装包，也未安装或上传。
- **包内源码实际离线重建通过**：预检源码解压后，以空白 `CARGO_HOME` 调用包内 `build-from-source.ps1`，504 个归档展开为临时 vendor，Cargo `--offline --locked` 完成 Windows x64 静态 CRT release 构建，全流程 145.05 秒。此后仅整理本记录与浏览器对照输出参数，产品代码/锁文件/资源未再变化。
- 最终冻结重新运行同一完整流程 `target/review-20261003/run-development-package.ps1`；日志为 `target/review-20261003/package-final.log`，目录内清单识别准确源码与 EXE。体积 JSON 使用实际最终包，避免把下方预检字节数冒充最终源码 ZIP。

## 性能与体积证据

所有数字有对应日志/JSON；轻量单次样本的时间变化不冒充长期或整机性能收益。

| 相同负载 | 基线 → 修复后 | 解释 |
| --- | --- | --- |
| 200 次运行态 queue.skip（隔离桌面控制器） | 58,117 → 14,566 µs | 避免每次清空配置缓存，约减少 75%；不等于真实播放延迟下降 75%。 |
| 96,000 PCM 样本入队（debug，4 次预热、31 次采样中位数） | 6,708 → 4,557 µs | 只有队列满时才读取等待计时器，减少 32.1%；保留相同样本与回压行为。 |
| 100 次无关状态更新、100 待播/20 预设 | 声音/观众控件各 100 → 0 次子节点替换 | 保留控件身份、焦点和外观；单次脚本耗时分别 160.1 → 99.9 ms、101.3 → 77.4 ms。 |
| 无待合并礼物的空闲直播 1.1 秒 | 创建/读取配置数据库 → 不创建、不读取 | 回归同时验证有待合并礼物仍读取最新配置，不牺牲配置即时生效。 |
| FFmpeg 文件 SHA-256 | 整个 2,065,920 字节分配 → 64 KiB 缓冲 | 长度不符先拒绝，匹配文件仍完整读取；嵌入字节哈希每进程一次。 |

| 主程序 / 相同 Windows x64 默认 features、默认 CRT、release opt=s、codegen=1、strip | 字节 |
| --- | ---: |
| 原始工作树 Thin LTO | 15,357,952 |
| 修复后 Thin LTO（同构建选项） | 15,293,440 |
| 修复后 Fat LTO（仅 LTO 改变） | 14,801,920 |

代码调整同条件减少 64,512 字节（0.42%）；Fat 相比修复后 Thin 再减少 491,520 字节（3.21%），相比基线合计减少 3.62%。链接配置保留 unwind，不减弱错误诊断；没有无关依赖或 feature 删减。包装使用静态 CRT，另从初始逐文件快照构建同 features/profile/CRT 的 Thin 基线：EXE **15,357,440 → 14,801,920 字节（-3.617%）**；同单文件名、时间戳、Deflate level 9 的应用 ZIP **6,004,114 → 5,810,939 字节（-3.217%）**。显式列出 LTO 差异，不能和默认 CRT 混比。Fat 的本机链接实验约 127 秒，Thin 约 78 秒，构建时间增加；没有据此宣称启动更快。

完整预检开发包（最终冻结文档会改变源码 ZIP，最终精确数值见 `target/review-20261003/package-sizes-*.json`）：

| 真实交付口径 | 字节 |
| --- | ---: |
| 单 EXE / 应用 ZIP | 14,801,920 / 5,810,939 |
| 完整源码 ZIP / 同载荷 ZIP_STORED | 119,774,124 / 123,440,584 |
| 完整 portable 发行目录（含 EXE、应用 ZIP、源码、许可、清单） | 141,688,538 |
| 审计 ZIP（内部核验材料） | 19,491,747 |
| 未签名 MSIX / 必需 stage 目录 | 8,362,658 / 20,270,217 |
| MSIX 完整交付目录（含完整源码及清单） | 128,137,517 |

源码 645 个 entry 的名字、顺序、metadata、解压长度与 SHA-256 逐项相同；仅 Deflate 无损压缩减少 **3,666,460 字节（2.970%）**。完整目录仍计入全部随附内容及兼容 EXE/ZIP 重复格式，不靠挪出文件减少口径。WebView2 Runtime、本地 TTS 服务与模型仍是外部先决条件。

原生短采样 Fat 候选：前台空闲私有提交中位数 200,286,208 字节 / 工作集合计 376,590,336；最小化分别 198,012,928 / 376,782,848。基线与候选采样期间系统负载/缓存不完全一致，不能归因其内存差值；采样 CPU 增量为 0 也不是宣称零 CPU。未获得稳定的整机 CPU/RAM 降幅或启动速度结论。日志和 CSV 保留，不虚构收益。

## 2026-10-03 CPU / 内存复测

用户追加要求测量占用后，对上述冻结 EXE（SHA-256 `f5b071e47fc4a7903717e2d24b7350d98831f50432b1398a2017a3fc365cff5d`）完成隔离实测。原生窗口移出屏幕且不抢前台；15 秒预热后，每阶段采样 60 秒，统计程序和 WebView2 子进程。CPU 的 100% 表示占满一个逻辑处理器；本机 32 个逻辑处理器，全机占比近似除以 32。MiB = 1,048,576 字节；私有提交不是驻留 RAM，工作集合计可能重复计算共享页。

| 原生 EXE 场景 | 平均 CPU：单核 / 全机近似 | 平均工作集合计 | 平均私有提交 |
| --- | ---: | ---: | ---: |
| 后台空闲 | 0.31% / 0.0097% | 168.1 MiB | 198.9 MiB |
| 最小化 | 0.21% / 0.0066% | 145.2 MiB | 201.9 MiB |
| 恢复后仍在后台 | 0.05% / 0.0016% | 150.7 MiB | 201.7 MiB |

- 三阶段首/末四分之一平均私有提交分别为 199.89 → 196.35、202.11 → 201.69、201.62 → 201.67 MiB，没有持续增长。另一次短复测拆分进程：主程序 7.6 MiB，WebView2 GPU 91.9 MiB、浏览器 45.1 MiB、渲染器 33.3 MiB，其余为辅助进程。主要固定开销来自 WebView2。两次通过窗口关闭都退出码 0，观察到的自有子进程全部退出。
- **实际声音管线**：release `silent_clip_soak` 运行 60 秒，15 个 4 秒静音片段经过真实调度器、随包 FFmpeg 和默认 CPAL 设备；平均单核 CPU 1.46%（全机近似 0.0456%）、私有提交 13.0 MiB、工作集合计 38.0 MiB。停止后 current/pending/ring 清空，临时目录清理成功。57 次缓冲空读包含任务之间的空闲，不作听感结论；此探针不含 GUI、真实 TTS 合成或模型开销。
- **界面负载另列**：当前产品 UI 在 headless Edge 中使用虚构快照、800 ms 更新及最近 100 条消息，禁用外网。50 条/秒持续 60 秒平均单核 CPU 29.45%（全机近似 0.9203%），私有提交 301.0 MiB；连续播报动画 30 秒为 26.73% / 370.7 MiB。30 秒每秒切一次设置分类时，私有提交短暂达到 789.3 MiB；停止后最后四分之一采样回落到约 349.6 MiB。此为浏览器进程树，不能冒充原生 WebView2 前台占用。
- **峰值追查**：再执行三轮“每秒切页 30 秒 → 关闭设置静置 20 秒”。每轮私有提交最大值为 653.1 / 620.1 / 637.5 MiB，恢复阶段最后四分之一平均为 307.1 / 324.2 / 318.7 MiB，未见逐轮累积。第一轮结束快照中的 GPU 私有提交 413.0 → 147.5 MiB，主渲染进程 126.0 → 62.7 MiB，显示临时增长主要位于浏览器绘制相关进程；这些数值不是独立显存测量。两次浏览器测试都无页面错误，关闭后观察到的自有进程全部退出。
- **处理结论**：本次负载和时长内没有定位到需要修复的持续高 CPU 或内存泄漏，因此未修改产品代码、UI 或动画，也不宣称新增优化收益。仅更新本记录；产品文件与此前冻结源码包逐字节核对。发布包仍对应此前冻结快照，无需为测量记录重新构建。
- 原始 CSV、汇总 JSON、隔离脚本和日志保存在忽略提交的 `target/resource-check-20261003/`。约 1 秒间隔加进程枚举开销形成约 1.3 秒实际采样；完全在两次采样之间生灭的短子进程可能遗漏。短测试不能证明长期无泄漏，也未测真实直播账号、云 TTS、本地模型和原生前台负载。

## 2026-10-03 GitHub 源码同步

- 用户授权将本地长期开发改动合并到 GitHub。目标为 `Ghou133/DanmakuVoice` 的 `main`，同步前远端提交为 `7544a841d242dd847bae805ab60cf9ca074fc5c7`。开发仓库与公开仓库历史独立：本地保存增量开发提交，公开提交沿用 GitHub 既有历史，不强推或上传未审查的本地旧历史。
- 明确清单包含 133 个源码、测试、文档、构建与必要资源文件；保留上游许可和既有商店配置。`AGENTS.md` 为本地工作规则，继续保留在开发仓库；`Claude outputs/`、测试数据、测量日志、缓存和 `dist/` 不进入公开提交。所用 FFmpeg 是仓库现有固定构建资源，不上传应用发行 EXE。
- 同步前再次运行 fmt、严格 clippy、Rust 全 workspace 回归（292 通过 / 7 忽略）、界面 122/122 和打包 Python 26/26；133 个清单文件未命中 GitHub Token、私钥、AWS Key 或长字符串字面凭据扫描。扫描与离线测试不能代替真实账号联网验收。
- 首次纳入 Git 的英文词表存在 18 处有意义的行尾空格；改用显式 `\u0020`，没有删掉拼接标签需要的空格。修改前后 704 条翻译映射逐项相同，相关语言回归通过。
- 本次同步源码，不创建版本标签或 GitHub Release，不提交微软商店审核。GitHub 提交会触发仓库现有构建与 MSIX 验证流程；远端提交及运行状态以实际 GitHub 结果为准。此前本地开发发行包仍对应当时冻结快照。

## 尚未完成的外部验收

- 本轮未使用真实 B 站/豆包/Fish 账号或本地 TTS 模型执行联网连续合成、断网恢复和主观听音；测试回环服务不是生产 mock。
- 未现场拔插音频设备、验证其他声卡、系统代理/认证代理组合或长时间实际弹幕密集播报；边界和取消仅按代码、隔离回归和本机静音输出证明。
- 浏览器覆盖主要设置、观众卡片、声音面板、语言、焦点、键盘及连续聚光动画；本轮原生窗口仅启动/最小化/退出冒烟，托盘点击、Windows 原生 IME、不同 DPI、全部弹窗和所有动画的前后录制未完成。
- 未安装、签名、上传未签名 MSIX，没有认证或 Smart App Control 分发验收；商店状态以商店页面为准。源码构建需要已安装 Rust 工具链、C++ 构建工具与 Windows SDK。
- 接口和硬件兼容性仍需实际环境复测，不承诺不存在其他 bug。没有已知可自主修复问题被留作“只报告”；包级验证失败继续按复现→修复→回归处理。

## 必要历史节点

- 2026-09-28：Tauri/WebView2 路线、独立配置、单 EXE 嵌入 FFmpeg、引导与六类设置、当前用户 DPAPI、运行态/配置态分离和统一队列已经形成；当日存在经授权账号联网/听音记录，不能升格为本轮构建验收。此前默认设备 3/5 分钟静音探针也是当日版本证据。
- 2026-09-29：曾记录商店送审状态；这是历史观察，不表示当前认证或发布已完成。当前分发规则、签名和配套源码以商店发布文档及现场状态为准。
- 2026-09-30：中英文界面与既有内容不翻译边界；2026-10-02/03：第二轮控制坞/观众卡片/声音面板及聚光退场方案。有效视觉约束集中在 UI-DESIGN；本轮仅打磨，不恢复旧版页面或第三次重做。

## 2026-10-04 README、商店文案与预览图（离线渲染，未上传）

- 重写 `README.md`：中文为主、附英文节；首屏横幅、亮点表、四张功能预览、安装、三步上手、语音服务表、使用小贴士、隐私与数据、问题反馈、源码构建、许可与致谢。保留原 README 的数据目录、`--data-dir`、构建命令、源码包核验与许可说明。外部徽章使用 shields.io 静态徽章，本环境无法访问该域名，未实际验证显示。
- 更新 `docs/STORE-LISTING.md`：zh-CN 与 en-US 两套“商店一览”字段（简短介绍、描述、产品功能、搜索词、版本新增内容、截图说明、版权与商标、其他许可条款）；原“审核说明（英文）”与“提交状态”原样保留。字数按已知字段上限控制，未在 Partner Center 实测。
- 预览图：用当前 `crates/desktop/ui` 源码在 headless Chromium 中离线渲染（2× 像素，虚构用户名/直播间/弹幕，不登录、不合成；衬线字体为 Noto Serif CJK），再排版成 1920×1080 商店图各 7 张（中/英）放在 `Claude outputs/store-screenshots/`，README 横幅（2400×1200，中/英）与四张功能图放在 `docs/images/`。这些不是原生 WebView2 窗口截图，上传商店前需在待提交构建上对照确认；Windows 上实际衬线字体可能为宋体，观感会略有不同。

## 2026-10-03 0.2.3 / Microsoft Store 1.2.3.0 发布准备

- 用户授权更新 GitHub README、发布新版本，并同步商店包、中文/英文说明及各 7 张截图。沿用既有 Store ID 与包身份；应用版本更新到 0.2.3，MSIX 版本为 1.2.3.0。商店截图仅用于上传，不进入公开 Git 提交。
- 修复 GitHub Actions 37099253670 的实际失败：Windows TEMP 的 8.3 短路径在 resolve 后变为长路径，源码清单把同一目录误判为越界。先取得词法相对路径再规范化根目录，保留逐级链接/reparse point 拒绝检查；新增真实 Windows 短路径回归。
- 已通过 fmt、严格 clippy、Rust workspace 292 通过/7 忽略（使用固定真实 FFmpeg）、前端 122/122、Python 打包 27/27。未进行账号联网合成或主观听音，不将离线检查描述为在线验收。
- 已核对 README 六张图片与商店十四张截图的 PNG 实际格式及尺寸；商店图均为 1920×1080。素材由当前产品 UI 离线渲染后排版，包含虚构示例数据；不作为原生运行或服务登录证明。
- GitHub Release、正式 MSIX 上传、微软认证及新版商店发布状态待本次实际操作后记录。旧版商店状态已在 Partner Center 现场确认为 In the Microsoft Store。

## 2026-10-03 内置宋体子集（离线检查，未构建原生程序）

- 用户要求把常用字宋体打包进程序，主界面和后续 OBS 叠加层共用。新增 `crates/desktop/ui/fonts/DanmakuVoiceSerifSC-{Medium,Bold,Black}.woff2`：由 Noto Serif CJK SC 2.002 取 SC 字面，子集为 GB2312 全部 6763 个汉字 + `crates/desktop/ui` 中出现的全部汉字 + 拉丁与中文标点，并改名为 DanmakuVoice Serif SC（OFL 修改版，不使用保留名“Source”）。三档合计约 7.1 MB，会直接增加程序体积。
- `styles.css` 顶部加入三条 `@font-face`（Medium 覆盖 100–599，Bold 600–849，Black 850–1000；原 400 字重改由 Medium 显示），`--serif` 首位改为 DanmakuVoice Serif SC，原有字体列表保留为逐字回退。`tauri.conf.json` 的 `frontendDist` 加入三个字体文件与 `fonts/OFL.txt`；CSP 的 `font-src 'self'` 无需改动。
- `embedded-files.test.mjs` 现在也检查 CSS 中 `url(./…)` 引用的文件是否被嵌入，并要求 OFL 许可随附；临时删掉一个字体条目时测试按预期失败。该测试在容器中通过；未运行完整前端回归、Rust 构建、clippy 或原生 WebView2 窗口检查。
- 在 headless Chromium 中确认刊头（900）、聚光（500）与醒目留言正文（400）实际使用内置字体；子集外的罕见字（如“龘”）逐字回退。`scripts/build-serif-subset.py` 可从 Noto Serif CJK 的 `.ttc` 重新生成字体。
- 只选 GB2312 一级字时每档约 1.3 MB，但会漏掉“喵、哒、柚、橘”等直播常见字，因此采用 GB2312 全集。
- 更正（同日）：Tauri 2 的 `frontendDist` 文件列表按文件名嵌入资源（以每个文件的父目录为前缀，见 tauri-codegen 2.7.0 `RawEmbeddedAssets::new`），`ui/fonts/X.woff2` 在程序里位于 `./X.woff2`。上面 `styles.css` 的 `./fonts/…` 引用在原生程序中会找不到字体（浏览器夹具里能找到，所以没发现）。已改为 `./DanmakuVoiceSerifSC-*.woff2`；`embedded-files.test.mjs` 现在按文件名映射、要求文件名唯一并禁止带目录的引用。浏览器回归脚本的本地服务器同样按文件名回退到 `ui/fonts/`。

## 2026-10-03 OBS 叠加层（实验性，离线检查，未构建原生程序、未在 OBS 中验收）

- 用户在 Claude Design 画板中确认设计后要求“直接部署落地”。设计约束写入 `docs/UI-DESIGN.md`“OBS 叠加层”节：光脊（默认）／一体卡两种样式、四角位置、大小与暗角、M2 常驻刊头（英文 kicker、可自定义标题与冷场副标题、按真实状态切换的英文副标题）、朗读同步聚光、读完降级小行、醒目留言金券按价位分四档、名字默认只在礼物／醒目留言／大航海旁显示、按画布大小缩放支持 1080p／2560×1600／4K／3840×1728。
- 引擎：`audio.rs` 新增 `AudioWriter::progress()`，在输出回调里只累计当前任务真正被设备取走的样本（`played_ms`）和已推入未播放的样本（`queued_ms`）；`storage.rs` 新增 `OverlaySettings`（键 `overlay`，校验范围，`DV-S37`），不进入配置导出；`error_codes.rs` 新增 `overlay` 命令兜底 `DV-X17`（`DV-X13` 已被“程序启动失败”占用，未复用）。
- 桌面：新增 `crates/desktop/src/overlay.rs`，只在用户启用后监听 `127.0.0.1`（默认 47823，占用时连续尝试 10 个端口并记住实际端口，全部失败为 `DV-O01`）。只接受 GET；Host 必须是本机地址加端口，带 Origin 时必须同源；32 位随机令牌常数时间比较，可重新生成，旧页面收到 `reset`；页面 CSP 只允许本机连接与 B 站头像 CDN；最多 8 个连接；字体只从白名单经 Tauri 资源读取，并只返回真正的 WOFF2（Tauri 对缺失资源回退 `index.html`，已防住）。页面 `crates/desktop/overlay/overlay.html` 编译进程序，不在 `frontendDist` 内。`app.rs` 每 150 ms（无连接时不工作）把新的直播结果按开关和名字策略发给叠加层，并发送当前直播朗读任务的进度；刚连接时只补最近仍未过期的至多 3 条。新增命令 `overlay.save`／`overlay.token.reset`／`overlay.test`，快照新增 `overlay`，见 `docs/UI-IPC.md`。
- 朗读同步的真实程度：开始、暂停和结束来自设备实际消耗的样本，准确；朗读中的“点亮到第几个字”按已听时长 ÷ max(260 ms × 字数, 已听 + 剩余排队音频) 估算，流式合成时随后续音频到达修正，不是逐字时间戳。
- 设置：新增“OBS 叠加层（实验）”分类，含启用开关、抽象背景预览（深色／亮色／透明，比例跟随 OBS 报告的画布或 16:9／16:10／21:9，不使用任何真实游戏画面）、测试弹幕／测试醒目留言、打码显示的地址与复制／重新生成、连接状态、样式卡片、位置、大小、暗角、标题（≤12 字）、副标题（≤48 字）、显示项目、名字策略、合并重复和停留时间；全部自动保存并有中英文案。新增 Instrument Serif 拉丁子集（约 55 KB，OFL，见 `NOTICE.md`）。
- 已运行：容器中 `cargo fmt --check` 通过；clippy 在本次改动文件中无告警（Linux 上另有 `diagnostics.rs`、`local_service.rs` 中仅 Windows 使用的变量/函数告警，非本次引入，Windows 严格 clippy 未运行）；Rust 全 workspace 在 Linux 上新增 9 项叠加层/进度测试全部通过，其余失败 14 项（桌面 10、引擎 4）的报错均为 Linux 上 `Secret(UnsupportedPlatform)` 或 Windows 路径断言，不涉及本次改动；前端 `node --test` 128/128；`test-ui-localization`（含新分类英文无横向溢出）和 `test-ui-settings-stability`、`test-ui-spotlight-transition`、`test-ui-emotes-alias` 改用 Playwright 自带 Chromium 运行通过（脚本原设 Edge 渠道）。叠加层页面用本地 SSE 夹具在 headless Chromium 渲染 1920×1080、2560×1600、3840×1728 各样式与四角，检查了安静、朗读、读完、醒目留言和关闭播报状态；设置页在深浅主题、中英文、560 px 窄窗下截图检查。修复了检查中发现的右侧角落文字从末尾点亮的问题，以及设置页隐藏单选框让整个弹窗可滚动的问题。
- 未验证：没有构建 Windows 原生程序，没有在 WebView2 中打开设置页，没有在真实 OBS（其 CEF 版本）中加载叠加层，没有真实直播弹幕与真实 TTS 下的朗读同步观感，没有测试 Windows 防火墙或安全软件对本机端口的提示，没有测量 4K 浏览器来源的 GPU/CPU 占用。这些需在 Windows 上实际验收后再作为功能完成记录。
- 同日按用户确认精简预览：去掉预览上方的比例按钮（只影响预览、连上 OBS 后多余），比例改为自动跟随 OBS 画布、未连接时按 1920×1080；背景切换缩成预览下方三个小色点，与画布尺寸说明、测试按钮同一行，预览上方不再有按钮。前端 128/128、本地化与设置稳定性浏览器回归通过；仍未在 WebView2 原生窗口中查看。

## 2026-10-03：Rust 原生 B站开播管理

- 按用户提供的 `Zarosmm/obs-bilibili-stream` 核对 README、菜单与 HTTP 实现，参照提交为 `051cf769d63a9b7111382f3f6cf7baaed0257b05`。新增独立 Rust 实现 `crates/engine/src/broadcast.rs`，未复制或链接上游 C++、Qt、OBS SDK 代码；不新增运行时 Python/Node 服务，不读取其他 TTS 项目或 OBS 凭据。
- 入口为“设置 → 直播间 → 开播管理”：复用既有扫码账号，显式加载自己的房间、当前标题/分区/开播状态，支持打开自己的直播网页、修改标题与大分区/子分区、签名开播并获取 RTMP 地址/推流码、60024/60043 人脸验证二维码及手动重试、关闭 B站直播间。编辑草稿保留到明确提交，开播前先提交修改；失败不自动重放请求。
- 每次账号操作均通过登录 UID 解析房间，并复核房间所有者，不能把正在接收弹幕的另一个房间当作管理目标。开播/关播与 live/TTS 的启动停止路径分开，退出弹幕姬不自动关播。媒体采集、编码与 RTMP 输出仍由 OBS 执行，用户在 OBS 的自定义直播服务中粘贴地址与推流码。
- 推流信息只保存在 Rust 当前进程内存中；普通快照只给出 `has_stream_key`，手动显示/复制才通过临时命令返回明文，界面在接受快照前移除该临时结果。关闭设置清除明文输入；清除推流信息、扫码换号、退出账号、清空数据、退出程序取消等待并清除保留值。未写入数据库、配置导出、日志或迁移材料；手动复制写入 Windows 剪贴板。Debug 与错误信息不输出密钥、Cookie、服务端原始响应或验证地址。异步结果受账号 epoch 校验保护。
- 本地协议测试 6 项、桌面状态/凭据/房间链接测试 4 项通过。覆盖真实回环 HTTP 的表单编码、签名、CSRF、账号房间约束、客户端版本参数、开播/关播路由、人脸验证地址限制、错误脱敏、离线/未登录/并发请求拦截、普通快照与配置导出排除推流码、注销取消及旧请求不得释放新请求的 busy 状态。
- 显式联网只读探测通过：实际 Rust 客户端获得 12 个大分区，签名版本接口返回 `build=11148` / `curr_version=8.9.0.11148`。该探测未登录、未读取用户凭据、未更新标题或分区、未开播或关播。动态版本以接口实时返回为准，不硬编码本次结果。
- Windows 全量验证通过：`cargo fmt --all --check`、严格 `cargo clippy --workspace --all-targets --locked -- -D warnings`、`cargo test --workspace --locked`（311 通过 / 8 ignored；测试指定内嵌 FFmpeg）、JS 语法检查、前端单元测试 128/128、Python 回归 27/27、`git diff --check`。最终 Rust/Clippy 日志在 `target/broadcast-20261003/`；顺带修正既有英文叠加层词条行尾空格为等价的 `\u0020`，保留显示语义。
- `scripts/test-ui-broadcast.cjs` 在 headless Edge 中通过 14 项场景，外网请求全部拦截：主动加载、管理自己的房间与观看目标分离、打开自己的房间命令、分区联动、中文标题、焦点/失败后草稿保留、更新后开播、遮蔽/显示/隐藏/复制、设置关闭清除（包含退出动画副本）、关播保留弹幕接收、人脸验证与重试、清除推流信息、英文 560 px 窄窗布局。结果与截图在 `dist/broadcast-tests/`。测试夹具为虚构账号、房间与推流密钥，仅在测试脚本内存在，不进入生产适配器。初次测试中修正了测试自身的下拉菜单滚动等待、退出动画副本选择器和中文服务端分区名断言；旧诊断截图保留。
- 现有 headless 本地化（8 场景）、设置稳定性（4 次焦点切换）、表情/别名及聚光收回（10 场景）回归均通过；没有启动或占用用户前台窗口。
- `cargo build --locked --release -p danmakuvoice` 最终构建成功。本地开发构建为 `dist/broadcast-20261003/DanmakuVoice.exe`（0.2.3，22,685,696 字节，SHA-256 `a110610da52b2f3db0ae89adb903e6ce814800792f2a7a49a0b83e8b84eda498`）；`build-info.json` 标明包含开始时已有未提交修改。未改动之前冻结的交付目录，未提交、推送或发布。新增使用说明 `docs/BROADCAST.md`，更新 IPC、隐私、错误码、README 与功能参照归属。
- **仍未验证**：没有使用真实账号修改房间、获取真实 RTMP 推流码、开播/关播或完成人脸验证，没有通过真实 OBS 推送音视频，也没有在实际 Tauri/WebView2 窗口点击此新增页面。源码、协议夹具、公开只读接口和 headless UI 通过不能升级为真实账号开播验收；本次产物是本地开发构建，不是正式发布包。

## 2026-10-03：开播台重新设计（实验性，离线检查，未构建 Windows 原生程序）

- 按用户要求不保留上一版“设置 → 直播间 → 开播管理”的按钮组，重新设计界面与操控。开播与 OBS 叠加层定位为同一批主播使用的实验功能：设置新增“开播”分类（标“实验”），紧挨“OBS 叠加层”；页头沿用叠加层的标题＋“实验性”＋启用开关。直播间页的开播区块、对应样式和失效的英文词条已删除。
- 新增偏好 `broadcast_console`（默认 false，旧配置缺省为关闭，`DesktopPreferences` 往返测试覆盖）。关闭时设置页只显示抽象预览和用途说明，不读取账号或房间；主界面不显示开播台。
- 启用并扫码登录后，主界面右上角出现与刊头对称的开播台：`OFF AIR`／`ON AIR`＋计时／`REPLAY`，可点击的直播标题与分区，钥匙按钮和“开播／下播”主按钮。点标题在玻璃面板中改标题（40 字计数）和两级分区，“保存到 B站”才提交；开播成功后自动打开“推流到 OBS”面板（服务器、推流码遮住，复制／显示／清除，三步 OBS 指引）；人脸验证在同一面板显示二维码并“继续开播”；下播需确认，只关闭 B站房间，弹幕接收与播报不变。未登录时显示“扫码登录”。
- 设置 → 开播提供完整版：状态卡（状态、计时、房间号与分区、刷新、浏览器打开、开播／下播）、直播信息、人脸验证、推流到 OBS。开播时如有未保存的标题／分区修改，先提交再开播（沿用上一版语义）。
- 引擎：`BroadcastRoom` 新增 `live_since`，由 B站 `get_info` 的 `live_time`（UTC+8 字符串）解析为 Unix 秒，仅在 `live_status=1` 时有值，非法或 `0000-00-00 00:00:00` 时为空；开播成功缺少时记为当前时间，下播清空。只用于计时显示。
- 刷新策略：启用后，主界面或开播设置页在前台可见时，每个账号读取一次，之后最多每 60 秒一次（只读 `bili.broadcast.refresh`）；后台、离线测试窗口、请求进行中不读。标题／分区／开播／下播只在点击后提交，失败不重放。推流明文仍只经 `bili.broadcast.credentials` 临时返回，关闭面板或设置即清空；关闭的设置窗口不再在后台重绘开播页。
- 已运行（容器，Linux，Rust 1.97 stable，因无法下载 1.98.1 使用 `--ignore-rust-version`）：`cargo fmt --all --check` 通过；引擎 clippy 无新增告警（仅既有 `diagnostics.rs` Linux 未用 `mut`）；引擎 broadcast 8 项（新增开播时间解析测试）与偏好 2 项通过，引擎全库 182 通过、4 项因 Linux 无 DPAPI（`Secret(UnsupportedPlatform)`）失败，与既有情况一致。桌面 crate 在 Linux 下需临时补 `startup` 桩和 RGBA 图标才能编译（未写回仓库），编译与 clippy 通过且无新增告警；桌面 4 项开播测试在 Linux 因 DPAPI 无法运行，需在 Windows 复跑。前端 `node --test` 134/134（新增 5 项：计时与分区、只读刷新的开关／离线／节流／换号、先保存后开播、人脸验证面板、下播确认）。
- `scripts/test-ui-broadcast.cjs` 重写为 12 个场景（默认 Edge，`DV_BROWSER_CHANNEL=chromium` 可用 Playwright Chromium），本次用 Chromium 通过：禁用时不显示不读取、预览页、启用后只读一次、标题草稿在焦点变化与失败后保留、主界面改标题与分区（下拉菜单不误关面板）、开播后推流面板及显示／隐藏／复制／关闭清空、下播确认与取消、人脸验证与继续、设置页直播状态与打开房间、英文 560 px 设置和 780 px 主界面不重叠不横向滚动、关闭开关移除开播台；外网请求全部拦截，无页面错误。既有本地化（8 场景）、设置稳定性、聚光收回（10 场景）、表情／别名回归改用 Chromium 后通过。深浅主题、中英文、780／1040 px 截图已人工检查。
- **仍未验证**：没有构建 Windows 原生程序，没有在 WebView2 窗口中操作开播台；没有用真实账号读取 `live_time`、改标题、开播／下播、人脸验证或通过 OBS 推流；Windows 上的严格 clippy 与桌面开播测试未运行。上一节列出的真实账号验收项仍全部待做。


## 2026-10-03 0.2.3 / Store 1.2.3.0 发布与送审结果

- GitHub `Ghou133/DanmakuVoice` 已更新 README、六张公开预览图与发布改动；公开发布标签 `v0.2.3` 和 `store-v1.2.3.0` 均冻结于 `328eb0803336c81743be05c2cd11a6ae19573628`。GitHub 正式 Release https://github.com/Ghou133/DanmakuVoice/releases/tag/v0.2.3 已发布并设为 latest；专用配套源码页 https://github.com/Ghou133/DanmakuVoice/releases/tag/store-v1.2.3.0 已公开。
- 两个 Release 的附件均为完整源码及其 SHA256SUMS，源码 `DanmakuVoice-source.zip` 为 122,145,356 字节，SHA-256 `2729809d505662a718ed6137c0a7e5659ca40e4091ca921f05d74956c3e1669c`；GitHub 返回的附件 digest 与本地一致。保留旧版 Release 与源码，不公开新的内部 EXE、审计 ZIP 或未签名 MSIX。
- 正式 MSIX 为 `1.2.3.0 / X64 / Windows.Desktop / min 10.0.19041.0`，8,353,307 字节，SHA-256 `6dcd7e15de5e4746032f85eab41b0b7608cc8012e07f972e4aab4573c172d6a6`；应用 EXE SHA-256 `cfcfa2bedb341b62a343f104a68a06e183104f077e9bf2f4a9b1044ca4d014a5`。MakeAppx 语义验证和包内内容核验通过；含 325 个 Windows 依赖包的原许可，完整锁定集合为 504 个包。
- 完整源码在空 Cargo 缓存下离线重建通过；隔离启动实际 EXE，WebView2 与嵌入 FFmpeg 初始化通过。README 图片遗漏曾使首次打包失败，修复审计 stage 后重新打包、源码配对与空缓存构建通过。保留失败日志，不将启动冒烟升格为云服务/主观听音验收。
- 同一冻结提交的 GitHub Actions https://github.com/Ghou133/DanmakuVoice/actions/runs/37101576088 已 success，包含严格检查、真实 FFmpeg、Windows 构建、配套源码核验/离线重建与商店包检查。此前新增短路径测试的第二个断言混用短/长路径导致失败，修正为一致路径后本地 27/27 与远端回归均通过。
- Microsoft Partner Center 已上传并保存新包；平台自动将相同客户范围的旧 1.2.2.0 包移出本次草稿。中文、英文一览均显示 Complete；描述、12 项功能、7 个搜索词、版本说明和各 7 张 1920×1080 截图及对应 caption 已保存。英文仍使用现有已保留的中文产品名，描述包含 DanmakuVoice。截图为用户提供的当前 UI 离线渲染营销素材，无私人账号数据，不作为真实账号联网或原生运行证明。
- 现场发现英文版权栏上限 200 字；将原 216 字文案缩为 161 字，已同步修正 `docs/STORE-LISTING.md`。权限说明栏上限 500 字，将继承的 967 字说明缩为 473 字；保留 runFullTrust 的实际用途与标准用户权限边界。审核操作说明更新中英文切换、六类设置的本地测试声音路径及精确 1.2.3.0 源码链接，未提供凭据。
- 已点击 Submit for certification：Submission 2，ID `1152921505702033559`，现场状态为 **Update in certification / Product update: In certification**；Submission Complete、Pre-processing In progress、Certification / Publishing Not started。已设置通过认证后自动发布。此前 Submission 1 当前仍在商店，不能把旧版已上架标志当作新版发布完成。
- 送审截图保留在忽略提交的 `dist/store-proof/submitted-1.2.3.0-20261003.jpg`；构建/测试/离线源码日志在 `target/publish-0.2.3/`，正式本地材料在公开 checkout 的 `dist/store-1.2.3.0-final/`。十四张上传素材保留在 `Claude outputs/store-screenshots/`，未加入公开提交。
- **仍待外部结果**：微软认证、新版公开商店页面与客户端更新；商店签名包的安装、Smart App Control、实际播放和启动项验收未在本轮完成。未进行真实云账号连续合成或主观听音。本记录与版权字段修订是发布后的文档维护，不改已冻结的版本标签或安装包。

## 2026-10-04 0.3.0 / Store 1.3.0.0 发布准备

- 用户明确授权推送当前版本并同步微软商店，版本改为 0.3.0；沿用 Store ID 9P4DFD8HGN03 和已有包身份，对应 MSIX 1.3.0.0。保留之前发布历史，商店截图目录不进入公开源码。
- 当前已有开播台、OBS 叠加层、中文/英文字体及设置/聚光/本地服务修复全部进入本版。开播台与叠加层继续标为实验并默认关闭；真实账号开播、人脸验证、真实 OBS 推流与朗读同步验收仍待完成。
- 本轮 Windows fmt、严格 Clippy 与完整 Rust 回归通过；前端 134/134，Python 打包 27/27；headless Edge 的开播 12 场景、本地化、设置稳定性、聚光收回、表情/别名回归通过。测试不使用真实账号、不执行真实开播，不能视作在线合成或主观听音验收。
- 发布检查补充开播说明到审计包，复制两套字体版权与 OFL 许可到 third-party/Fonts 并保留到 MSIX/许可包；既有打包测试增加实际保留这些材料的断言。
- 正式构建、源码配对、GitHub 发布和 Partner Center 提交结果待实际完成后追加。浏览器当前需要登录，不导入或导出账号凭据。


## 2026-10-04 0.3.0 / Store 1.3.0.0 已推送、GitHub 已发布，商店登录待完成

- 公开 main 和标签 `v0.3.0`、`store-v1.3.0.0` 均已指向冻结提交 `51404fd68c87dedda15e884f46204376c4031ebc`。正式 Release https://github.com/Ghou133/DanmakuVoice/releases/tag/v0.3.0 已公开并设为 latest；配套源码页 https://github.com/Ghou133/DanmakuVoice/releases/tag/store-v1.3.0.0 已公开。附件仅为完整源码与 SHA256SUMS.txt，GitHub 返回 digest 与本地完全一致；未公开内部 EXE、审计 ZIP 或未签名 MSIX。
- 完整源码 `DanmakuVoice-source.zip`：129,746,285 字节；SHA-256 `adf36e326c93cb63c4c42eb322af2da6a6cde6e6ca0e4788e98726ab5ed5aa83`。精确匹配 153 个公开源码文件，包含 325 个 Windows 构建依赖与全部 504 个锁定依赖的源码归档；提取后 VerifyOnly 验证归档与 Cargo.lock 通过。本地本轮未在空 Cargo 缓存下完整重编译源码，远端 CI 包含该门禁。
- EXE 的 FileVersion/ProductVersion 均为 0.3.0；SHA-256 `b28a00b292314583e7f53f2a95cd0426af2b9768d2cd53800794b33f9841a158`。源码配对、325 包许可核验、受限 PATH/隔离数据/禁网络 8 秒启动通过，实际初始化 WebView2 并释放哈希校验的内嵌 FFmpeg；不作为在线合成、主观听音或实验性功能在线验收。
- 正式 MSIX 位于 `dist/store-1.3.0.0/submission/DanmakuVoice-store-submission.msix`：16,025,115 字节，SHA-256 `3f3461670969d38c1f357db844713f8752adc4b0ab49ff66b264c57d7e2aa53e`。MakeAppx 语义验证与全部 staged bytes 校验通过；保持相同包身份与 x64 架构，确认 1.3.0.0、两套字体版权/OFL 许可与实际 EXE 哈希均正确。
- 本轮 Windows fmt、严格 Clippy、Rust 312 通过/8 忽略、前端 134/134、Python 27/27，以及开播台 12 场景和既有浏览器回归通过。日志在源码 checkout 的 `target/publish-0.3.0/`，正式打包/核验/上传证据在公开 checkout 同名目录。
- 同冻结提交的远端 CI https://github.com/Ghou133/DanmakuVoice/actions/runs/37135528079 当前运行中；已通过 fmt/UI/Python/严格 Clippy/真实 FFmpeg/Rust 回归，正在进行正式构建、源码配对与空缓存离线重建。不得将运行中记录为成功。
- Partner Center 当前停在微软登录页，已向用户请求本人完成登录。1.3.0.0 尚未上传或送审，不能把本地包验证与 GitHub Release 当作商店提交/认证/上架完成。待填的中英版本说明、审核步骤与 500 字以内 runFullTrust 说明已保存在忽略提交的 `target/publish-0.3.0/store-update-fields.json`，不含账号凭据。旧版 1.2.3.0 的后续认证状态本轮尚未读取。
- **仍待完成**：用户登录后上传 1.3.0.0、保存商店版本说明和审核说明并送审；微软认证与公开商店更新、商店签名包/SAC/实际播放/启动项验收，以及真实账号开播与真实 OBS 推流验收仍须分别确认。本条为发布后文档维护，不改变已冻结的标签、源码 ZIP 或 MSIX。

## 2026-10-04 0.3.0 / Store 1.3.0.0 送审完成

- 用户完成微软登录后，现场确认旧版 1.2.3.0 的 Submission 2 仍在认证；已取消该次认证并恢复同一提交草稿，保留已上架的 Submission 1 与历史发布材料。随后上传、保存 1.3.0.0，平台自动移除本次草稿中覆盖相同客户范围的旧 1.2.3.0。重新打开程序包页，确认只剩 `v1.3.0.0 / X64 / Windows.Desktop / min 10.0.19041.0`。
- 上传包为 `dist/store-1.3.0.0/submission/DanmakuVoice-store-submission.msix`，16,025,115 字节，SHA-256 `3f3461670969d38c1f357db844713f8752adc4b0ab49ff66b264c57d7e2aa53e`。保留相同产品/包身份；runFullTrust 限制能力提示通过实际用途说明提交审核，不将其描述为已获本版审批。
- 中英文 0.3.0 版本说明、其他测试信息与 runFullTrust 说明均已保存并通过重新进入页面核对；审核说明指向冻结提交 `51404fd68c87dedda15e884f46204376c4031ebc` 和 `store-v1.3.0.0` 完整配套源码。实验性开播台/OBS 叠加层默认关闭，注明需用户自己的账号或 OBS；未提供开发者凭据。其余商店描述、现有各 7 张截图、年龄分级和可用性沿用本次草稿。
- 已点击“提交进行认证”，Partner Center 现场显示 **正在认证更新 / 产品更新: 正在认证**。仍为 Submission 2，ID `1152921505702033559`；提交 Complete，预处理 In progress，认证与发布 Not started。发布选项已核对为通过认证后立即发布。旧版“在 Microsoft Store 中”不代表 1.3.0.0 已完成认证或上架。
- 送审截图保存在公开 checkout 忽略提交的 `dist/store-proof/submitted-1.3.0.0-20261004.jpg`；不含凭据的最终审核文案与现场状态记录在 `target/publish-0.3.0/store-submitted-1.3.0.0.json`。未修改已经冻结的 0.3.0 标签、源码 ZIP 或 MSIX。
- 同一冻结提交的两次 GitHub Actions 均已 **success**：https://github.com/Ghou133/DanmakuVoice/actions/runs/37135528079 和 https://github.com/Ghou133/DanmakuVoice/actions/runs/37135824736 。包含 Windows fmt、严格 Clippy、UI/Python/Rust 回归、真实 FFmpeg 构建、Windows 正式构建、源码配对、空 Cargo 缓存离线重建与 MSIX 检查。最终 CI 状态 JSON 已保留在 `target/publish-0.3.0/`。
- **仍待外部结果或独立验收**：微软认证与公开商店/客户端更新；商店签名包安装、Smart App Control、实际播放和启动项；真实云账号合成/主观听音；实验功能的真实账号开播、人脸验证及真实 OBS 推流/朗读同步。本轮送审和离线/启动证据不替代这些验收。

## 2026-10-04 Store 1.3.0.0 搜索词拒审修正并重新送审

- 用户提供拒审截图后，现场读取完整报告 `7210d7cf-406f-4430-90d6-d0a0b61a27f4`；报告完成日期显示 `10/03/2026`，唯一列出的拒审项为 `10.1.3 Search Terms`。英文问题词在报告中写作 `Bilibilid`，实际英文一览保存的是 `Bilibili`；报告说明搜索词不得使用其他发布者的产品名称。该报告不等于本版程序/签名安装已通过完整验收。
- 按用户明确要求，商店公开文字改用通用直播弹幕/语音服务措辞，不再提及 Bilibili、哔哩哔哩、B 站、豆包或 Doubao。简短介绍、长描述、相关功能项、版权/商标措辞及第二张截图说明均已更新；说明本应用由独立第三方开发，实际兼容范围、前提和设置步骤见 GitHub 文档，不宣称支持所有直播平台。审核人员可见的测试说明继续如实保留实际支持范围。
- 英文搜索词已保存为 `danmaku; live chat; text to speech; TTS; streaming; stream tool; DanmakuVoice`。中文现场读取原搜索词为空，本次保存为 `DanmakuVoice；超绝可爱弹幕姬；弹幕；弹幕姬；语音播报；直播助手；文字转语音`。每种语言均为 7 个不重复的自有应用名/相关通用功能词，第三方品牌不进入搜索词。
- 用户随后明确要求图片原样保留；每种语言的 7 张原图片均保留，共 14 张，不修改图片像素、不移除欢迎/规则图片。仅第二张图的附属文字说明改为通用语音服务表述。两种语言重新进入页面后，简短介绍、完整描述、12 项功能、7 个搜索词、版本说明及版权字段均与本地准备文案完全匹配，且图片数仍为各 7 张。
- 只修改商店资料与文档，应用继续为 0.3.0，MSIX 继续为 1.3.0.0；现场确认程序包页仅有已验证的 `v1.3.0.0 / X64`。原包 16,025,115 字节、SHA-256 `3f3461670969d38c1f357db844713f8752adc4b0ab49ff66b264c57d7e2aa53e` 核对不变。未重建、替换已冻结的源码 ZIP/MSIX 或移动 `v0.3.0`、`store-v1.3.0.0` 标签。
- 已补充本次仅修改资料、针对 10.1.3 的审核备注并重新加载确认保存；未提供账号凭据。点击 `Resubmit for certification` 后，现场显示 **Update in certification / Product update: In certification**，仍为 Submission 2，ID `1152921505702033559`；提交 Complete，预处理 In progress，认证/发布 Not started。通过认证后自动发布仍启用，本轮不能宣称审核通过或新版已上架。
- 证据保留在公开 checkout 忽略提交的 `target/store-keywords-0.3.0/`（拒审报告、准备文案、重新打开后保存字段、审核备注与送审状态）；截图为 `dist/store-proof/rejected-1.3.0.0-search-terms-20261004.jpg` 与 `dist/store-proof/resubmitted-1.3.0.0-search-terms-20261004.jpg`。本轮完成文案禁用名称检查、搜索词唯一性/数量、保存字段匹配、图片数量和包哈希核对；应用代码未改，不重复编译测试，此前冻结版本的两次 CI success 记录保持原证据边界。
- **仍待结果**：本次重新认证、公开商店/客户端更新，以及此前列出的商店签名包/SAC/实际播放/启动项和真实账号开播/OBS/云语音验收。

## 2026-10-04 设置页全屏适配、下播一键、OBS 联动（实验性；云端 Linux 离线检查，未构建 Windows 原生程序、未在真实 OBS 和 B站账号上验收）

- **设置页全屏**：`styles.css` 内容列在最大化/全屏时随窗口从 700 px 加宽到最多 960 px，并在导航右侧区域居中；用 `cqi` 计算，默认 1040×740 窗口不变。Chromium 无头截图对照 8 个设置分类在 1040 宽度与改动前逐像素一致（仅叠加层预览的实时时钟和“数据与关于”导航指示动画帧不同，两次运行原版本身也不同）；1600 宽度下开播页内容列 960 px，左右留白差 ≤16 px。
- **下播不再确认**：按用户要求删除确认框；IPC 仍要求 `confirmed:true`。`app-flow.test.mjs` 与 `test-ui-broadcast.cjs` 的对应用例改为一键下播。
- **OBS 联动**：新增 `engine/src/obs.rs`（obs-websocket 5.x 客户端，复用现有依赖，无新增 crate），桌面 `obs.save` / `obs.password` / `obs.test` 命令，开播后写入自定义 RTMP 推流设置并开始推流、下播前先停止推流；OBS 失败不影响 B站侧操作，界面退回手动复制。密码 DPAPI 保存于 `protected_secrets('obs_websocket')`，主机/端口/开关在 `settings('obs')`，均不进入导出。新增错误码 `DV-OB01`–`DV-OB07`、`DV-S38`、`DV-X18`，英文诊断已补。
- **实际执行的检查**（云端 Linux，Rust 1.97 stable + `--ignore-rust-version`，因 1.98.1 工具链无法下载）：engine 单元 190 通过 / 4 失败 / 1 忽略——4 个失败与改动前同一环境完全相同（Windows 路径/DPAPI 相关）；新增 8 项（OBS 协议鉴权向量、本机假 obs-websocket 的开播/已推流/下播等待/密码缺失与错误/拒绝/不可达，存储往返与导出排除）全部通过；Windows 专属的密码 DPAPI 存储测试只在 Windows 运行，**未执行**。desktop 在仅限临时副本的 Linux 垫片（启动项桩、XOR 代替 DPAPI、RGBA 图标）下 109 通过 / 4 忽略，含新增 2 项；该垫片不属于提交内容。`cargo fmt --check` 通过；clippy 在同一 Linux 环境无新增告警（仅既有的非 Windows 死代码/`unused_mut`），未执行 Windows `clippy -D warnings`。Node 134/134；Chromium 无头：开播 15 场景（含全屏列宽、OBS 联动设置、联动开播/下播、失败退回推流面板、英文无中文残留）、设置稳定性、语言 8 场景通过。
- **未验证**：Windows 构建与 WebView2 原生窗口、真实 OBS（28+/31）中的 `SetStreamServiceSettings` 对“B站”服务预设的覆盖行为、真实推流开始/停止时序、局域网第二台电脑上的 OBS、真实账号开播。请在 Windows 上运行完整 `cargo test`/`clippy -D warnings` 并在 OBS 中实际开播一次后再记为验收。

## 2026-10-04 自动启动 OBS、叠加层一键添加、设置合并为“OBS 与开播”（实验性；云端 Linux 离线检查，未构建 Windows 原生程序、未在真实 OBS 上验收）

- **自动启动 OBS**：新增 `engine/src/obs_process.rs`。开播时（开播台 OBS 联动开启、“OBS 没开时自动启动”开启、OBS 地址为本机）若 ToolHelp 快照中没有 `obs64.exe`，按注册表 `HKLM/HKCU\SOFTWARE\OBS Studio`、`Program Files\obs-studio`、Steam 默认库或用户手选路径（必须为绝对路径且文件名为 `obs64.exe`）启动 OBS，工作目录为其程序目录、不随本程序退出；B站开播请求与 OBS 启动同时进行，拿到推流码后 `wait_until_ready` 最多 45 秒（连接拒绝/超时/207 重试，密码错误立即失败）再推流。设置页 OBS 连接卡另有“启动 OBS”。新增错误码 `DV-OB08`–`DV-OB10`。engine `windows-sys` 增加 `Win32_System_Diagnostics_ToolHelp` feature（不改 Cargo.lock）。
- **叠加层一键添加**：`obs.overlay.add` 读取基础画布与当前节目场景，新建或更新浏览器来源“弹幕姬叠加层”（宽高=画布），不在当前场景时补加；重新生成叠加层地址后若 OBS 已有该来源，自动改为新地址（`update_only`）。
- **设置合并**：“开播”“OBS 叠加层”合并为一个实验分类“OBS 与开播”：共用 OBS 连接卡（状态、启动/测试、可折叠连接设置含程序位置与密码），下方两张功能卡切换“开播台／叠加层”面板，各自保留启用开关；旧分类 ID 映射到新页并打开对应面板。`obs.save` 改为按字段合并，两个 OBS 表单各自只提交自己的字段。
- **实际执行的检查**（同上一节的环境与 Linux 临时垫片）：engine 新增 OBS 相关测试共 17 项通过（含假 obs-websocket 的来源创建/更新/补加、仅更新模式、启动后等待就绪与超时、程序路径校验）；engine 全库除既有 Linux 环境失败外通过；desktop 111 通过 / 4 忽略（新增启动/叠加层命令的拒绝条件、自动启动跳过条件）；`cargo fmt --check` 通过，clippy 无新增告警。Windows 专属的注册表查找与 ToolHelp 进程检测只在临时副本中把 ToolHelp 分支当作非 Windows 代码做了类型检查（注册表常量在 Linux 不存在，未能检查），**未在 Windows 编译或运行**。Node 135/135；Chromium 无头：开播/OBS 页 16 场景（含合并页、连接卡、启动 OBS、叠加层一键添加、宽屏居中、英文无中文残留）、设置稳定性、语言 8 场景通过；深浅主题、1040/1600/560 截图已检查。
- **未验证**：Windows 构建；真实 OBS 的注册表位置、Steam/便携版路径、从本程序启动 OBS 后的工作目录与插件加载、安全模式提示、`CreateInput` 浏览器来源在 OBS 30/31 的默认 CSS 与尺寸；MSIX 包内启动外部 OBS 的行为。

## 2026-10-05 精简重复说明文案（云端 Linux 离线检查，未构建 Windows 原生程序）

- 按用户要求删改“复述标题／指向旁边按钮／同屏重复”的说明：OBS 未连接状态去掉“点‘测试连接’确认”；删去合并礼物开关说明、“OBS 没开时自动启动”本机说明（远程 OBS 的限制提示保留）、添加音色／收藏 Fish 音色／参考音频／dots 音色／指定观众声音的页头说明、关键词音效页说明；空音色列表改为“还没有音色。”；引导页 UID 输入框和观众 UID 输入框去掉占位符；导出提示改为“不包含登录凭据、音效文件和聊天记录。”、按钮改为“导出配置”，页底删去重复的“导出不包含凭据”；“OBS 与开播”删去页头导语和两个面板的用途说明（用途只留在功能卡）；叠加层“观众名字”删去设计理由；“添加到 OBS”说明由四句压为两句。
- 同步删除 `i18n-en.mjs` 中 19 条不再使用的条目，新增 4 条对应译文；删除 `styles.css` 中随之无用的 `.s-ovl-lede`、`.s-live-head-text p`。`docs/UI-DESIGN.md` 增加“界面文案”一节。
- **实际执行的检查**：`node --test`（crates/desktop/ui）135/135 通过；改动行在英文下逐行检查无中文残留。
- **未验证**：未做截图对照与 Windows 原生构建；删去说明后的页头间距仅由现有 flex/gap 规则推断。

## 2026-10-05 OBS 同名捕获条目诊断（Windows 现场只读检查）

- 用户截图中的重复项前缀均为 `[explorer.exe]`。现场按 OBS 的桌面子窗口遍历方式（`FindWindowEx(GetDesktopWindow(), ...)`）复查，发现 30 个 `Windows.Internal.Shell.TabProxyWindow`：23 个标题为“超绝可爱弹幕姬”，7 个为“DanmakuVoice”；全部属于同一个 Explorer PID 12312。这些是 Shell 标签代理窗口，不能计作 30 个 DanmakuVoice 进程。普通 `EnumWindows` 未返回这些代理窗口，初次普通枚举不能代表 OBS 的完整列表。
- 02:59:33–02:59:59（UTC+08:00）共 6 次进程/主进程窗口采样：DanmakuVoice 主进程始终为 1 个（PID 38628），其 WebView2 辅助进程始终为 6 个；主进程中符合 OBS 可见窗口样式筛选的窗口始终为 1 个。该短时样本没有进程数量增长，不替代长期泄漏验收。
- 脱敏证据保存在忽略提交的 `target/process-audit-20261005/`：`process-window-samples.json`、`named-windows.json`、`obs-desktop-windows.json`；不记录命令行、凭据或 OBS 推流参数。OBS 官方 `libobs/util/windows/window-helpers.c` 核对了列表按窗口显示 `[exe]: title` 的行为及其桌面窗口遍历方式。
- **尚未确定**：Shell 代理窗口累积的具体触发与生命周期；尚未验证重新启动 Explorer 后的清理及再次出现情况。源码当前未限制重复启动，但本次重复项的所有者为 Explorer，没有证据把这次刷屏归因于程序多开。
- 本轮未改应用实现、未停止程序/OBS、未重启 Explorer、未构建或发布；仅完成现场诊断并追加本记录。

## 2026-10-05 直播间持续重连诊断（Windows 现场只读检查）

- 当前主进程 PID 38628，运行路径为 `target/release/danmakuvoice.exe`，启动于 02:54:17（UTC+08:00）；03:00:14 从本机叠加层 SSE 读到 `connection=reconnecting`、`tts=true`、`words=0`。程序运行与直播间连接成功是不同状态。
- 初次常规路径读取命中了 `Packages/OpenAI.Codex_2p2nqsd0c76g0/LocalCache/Local/DanmakuVoice` 下的旧文件，不能据其 9 月 28 日时间判断当前日志停止写入。改用本机 UNC 路径只读访问实际数据后，确认真实 `logs/current.jsonl` 持续更新；03:04–03:07 多次记录 `room_failed=4294967298`（源码编码为获取弹幕服务器信息阶段），另有一次 `4294967297`（房间解析阶段），随后继续重试。未修改日志实现。
- 03:07:28 按实际 SQLite 配置与其 DPAPI 保存的当前账号进行只读请求复查：直播间解析 HTTP 200 / `code=0`；登录检查 HTTP 200 / `code=0` / `isLogin=true`；按当前源码生成 WBI 查询的 `getDanmuInfo` 返回 HTTP 200 / `code=-352`，无服务器列表和弹幕鉴权令牌。该接口失败与现场日志所示阶段一致，不把独立请求复查表述为抓取了正在运行进程的原始 HTTP 响应。
- 脱敏证据保存在忽略提交的 `target/live-room-diagnosis-20261005/result.json`；仅含状态、错误码、房间编号和结构化诊断记录，不含 Cookie、令牌、账号姓名或推流参数。未写入用户配置、导入或导出凭据、停止/重启程序、建立额外弹幕 WebSocket 或调用 TTS。
- **尚未确定**：接口返回 `-352` 的具体触发原因；没有证据归因于代理、账号封禁、登录过期或 WBI 算法错误。本轮未改应用代码、未编译应用或宣称修复；仅确认持续重连的失败阶段与当前接口拒绝结果。

## 2026-10-05 Windows 标签代理窗口修复（本机实现、构建与清理）

- WebView2 启动参数显式关闭 `msWindowTabManagerPublic`，阻止界面被作为浏览器标签注册到 Windows Shell；覆盖 Wry 参数时保留原有默认功能排除项和自动播放策略。所有 Edge/Playwright UI 回归脚本也关闭同一功能，避免测试浏览器注册应用同名标签。`applyLanguage` 与原生标题同步只在标题真正变化时写入；增加实际轮询快照与双向语言切换的标题写入回归。
- **真实浏览器对照**：安装的 Edge 创建三个带诊断标题的页面，默认产生三个 `Windows.Internal.Shell.TabProxyWindow`，正常关闭后移除；同样流程关闭标签注册后产生零个。运行时二进制也包含该功能名。原先原生程序的一次隔离启动/强制退出与原先无头本地化测试均未新增代理，故仍未证明历史 30 个残留的具体产生者或触发时机，不能把浏览器对照当成原生程序历史泄漏复现。
- **实现验证**：`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、`cargo test --workspace --locked` 全部通过；需真实账户/指定本地服务/物理音频/公开发布的忽略测试未执行。Node UI 全集 136/136 通过；Edge 无头本地化、设置稳定性、聚光过渡、表情/别名与开播 UI 回归全部通过。这些检查不代表真实云 TTS、音频播放或开播验收。
- **构建与替换**：用 `RUSTFLAGS=-C target-feature=+crt-static` 独立构建 `target/shell-proxy-fix/release/danmakuvoice.exe`。隔离离线运行确认实际 WebView2 浏览器进程启用该排除项、默认排除项和自动播放策略仍在；正常退出未新增代理。将原运行 EXE 备份至 `target/process-audit-20261005/before-shell-tab-fix.exe`，通过原生窗口正常退出旧程序后替换 `target/release/danmakuvoice.exe`；新文件 SHA-256 为 `757c279fd9649342474d38e0d6a7912876ad3d1402b3d069f4dac4e3f51054a5`。仅替换本地运行程序，未发布或推送。
- **积压清理与现场结果**：核实 30 个旧代理的唯一所有者为 Windows Explorer PID 12312 后重启该 Shell 进程，代理数由 30 降为 0。修复版从原路径重新启动（PID 56436），确认使用原 `AppData/Local/DanmakuVoice/webview` 配置、非 Codex 虚拟配置，并确认实际浏览器参数生效；恢复原先的 `target/release` 与 Temp 文件夹窗口。随后三次独立离线启动/强制退出，共九次运行中及退出后采样（03:30:28–03:30:55，UTC+08:00），代理数全部为 0；日常主程序继续运行。
- 脱敏现场证据、对照脚本和旧程序备份保留在忽略提交的 `target/process-audit-20261005/`：`browser-baseline-samples.json`、`browser-disabled-samples.json`、`fixed-native-effective-flags.json`、`fixed-native-after-normal-exit.json`、`before-shell-restart.json`、`after-shell-restart.json`、`fixed-live-process.json`、`fixed-force-cycles.json`、`ui-test-results.txt`。本次证明当前积压已清除、当前运行时开关有效和短时生命周期未复发；长期运行与后续 Edge/WebView2 更新仍需重新验证。
- 03:32:13 最终现场枚举仍为零代理、一个主进程及一个可见应用窗口，保存在 `final-windows.json`。本次修改文件的 `git diff --check` 通过；整库检查另报既有 README 行尾空白，未改动该无关文件。

## 2026-10-05 主界面观众人数与用户列表

- 主界面新增可点击的观众人数入口，分别显示本场累计「看过」人数与 B 站「高能观众」人数。`WATCHED_CHANGE.data.num` 只用于累计看过；高能榜接口 `onlineNumText` 原样保留 `9999+` 等上限文本。未收到数据、断开连接或获取失败时显示「—」，不将心跳人气、弹幕数量、名单长度或不可用状态转换成实时在线人数或零人。
- 用户面板提供高能榜与最近互动两种来源、姓名／UID 搜索、50 人一页的加载更多、UID／粉丝牌／大航海／贡献值资料。点击用户复用现有声音与别名设置，关闭后返回列表；神秘人不暴露 UID、不开放绑定入口。最近互动仅从最近 100 条已收到消息去重，不推断仍在观看。名单有明确覆盖范围说明，最多保留 1,000 位高能榜用户。
- Rust 端接入独立的公开榜单请求，随接收会话启动、约 30 秒更新第一页、手动刷新限流；断开与更换房间取消旧请求并清空新会话数据。榜单错误保留已获取的名单并标明「上次获取」，不影响弹幕连接或 TTS 队列；离线测试模式禁止请求。仅使用无账号凭据的公开接口，名单只在内存中保留，头像继续限定 B 站图片 CDN。
- **在线请求证据**：显式执行 `public_audience_endpoint_acceptance`，Rust 端通过公开短房间号 `6` 解析真实房间与主播 UID 后请求高能榜，成功解析 50 位用户，人数为 `9999+`，有下一页。输出仅含聚合计数，不记录用户姓名／UID／Cookie；该证据仅证明本次公开 HTTP 请求与解析通过，不等同于当前用户房间或真实 WebView2 会话验收。
- **本机验证**：Rust 全集 335 通过、9 忽略（真实账户、服务、音频等条件及默认忽略的网络测试）；网络榜单测试另外显式运行并通过。`cargo fmt --all -- --check`、严格 Clippy、Node UI 全集 137/137、JavaScript 语法与本轮修改文件的 `git diff --check` 通过。新增 `scripts/test-ui-audience.cjs` 11 项 Edge 无头检查通过，覆盖人数语义／上限、资料与转义、搜索及轮询保留焦点、翻页、别名保存与返回、键盘切换、失败后旧名单提示、确认零值、断线与 Escape、中英与紧凑布局；既有无头本地化及表情／别名回归通过。截图与界面结果保存在忽略提交的 `target/audience-ui-tests/`，这些 UI 检查使用明确虚构 IPC，并禁止外部网络。
- **关联回归**：既有开播界面 16 项无头场景、设置稳定性回归、聚光缩回 10 项场景全部通过；原有前台程序与 TTS 服务未操作。
- **仍待现场验收**：累计看过人数依赖真实弹幕连接成功；未验证用户实际房间的 `WATCHED_CHANGE`、当前原生窗口完整交互或完整实时在线名单。当前实现通过公开高能榜和最近互动展示可取得的部分用户。未构建发布包、替换正在运行的程序、推送或发布。

## 2026-10-05 在看的观众：界面重做

- 按用户要求重做上一轮的观众人数入口与名单（设计记录见 [UI-DESIGN.md](docs/UI-DESIGN.md)「在看的观众」）：去掉「最近互动」标签页、「高能榜／高能观众」字样和刷新按钮；入口从刊头 kicker 的胶囊改为刊头短线后的署名行（头像叠放＋「N 人在看」＋「看过」缩写），名单从居中弹窗改为从署名下方展开的玻璃面板（大号渐变人数、胶囊搜索、名次／大航海／粉丝牌／贡献值行）。「加载更多」改为滚动到末尾自动翻页，每页只请求一次，搜索时不翻页。决定不把观众信息加入 OBS 叠加层（录播里人数过时、B站播放器已显示人数）。
- 只改前端与文档：`app.js`、`helpers.mjs`（`audienceUsers` 去掉最近互动来源，新增 `audienceCount` 缩写）、`styles.css`、`i18n-en.mjs`，以及 `helpers.test.mjs`、`scripts/test-ui-audience.cjs`。Rust 端未改，`live.audience.refresh` 命令保留但界面不再调用。
- **验证（云端 Linux Chromium，非 Edge/WebView2）**：Node UI 全集 138/138 通过；`node --check app.js` 通过；改写后的 `scripts/test-ui-audience.cjs` 11 项通过（署名与缩写、无标签页／刷新／高能字样、面板锚定在署名下方、资料与转义、神秘人无 UID、搜索保留焦点、滚动自动翻页一次、观众卡片往返、失败保留旧名单、确认零值、Esc 焦点与断线隐藏、英文浅色、640×560 紧凑）；既有开播 16 项、表情／别名、无头本地化 8 项、设置稳定性、聚光缩回 10 项回归全部通过。另以关闭减少动态效果的浏览器确认关闭淡出后焦点回到署名、转到观众卡片时焦点落在「读作」输入框。均使用虚构 IPC，未在本机 Edge、原生窗口或真实直播间验收；未运行 Rust 测试（未改 Rust）。未构建、替换运行中的程序、推送或发布。
- **追加（同日）**：按用户要求去掉「看过」累计人数的显示：刊头署名只剩头像与「N 人在看」，面板去掉「本场看过」一行，删除仅为此使用的 `audienceCount` 缩写函数及其测试和英文词条。Rust 快照仍保留 `watched_count`，界面不读取。Node UI 全集 137/137、`scripts/test-ui-audience.cjs` 11 项（新增断言主界面与面板不出现「看过」）及既有五套无头回归通过，仍为云端 Chromium 虚构 IPC 证据。

## 2026-10-05 未开播观众人数与自身排除修复

- 用户截图显示尚未开播却有「1 人在看」，且公开名单为空。源码确认此前仅以接收会话 `active/running` 判断是否可显示人数，没有读取房间实际开播状态；该「1」不能据截图归因为自身账号或真实观众。
- Rust 榜单请求先读取 `room_init.live_status`，并在快照中保留 `live_status`。明确未开播（0）或轮播（2）时，人数设为 0、清空名单并跳过榜单请求；未知状态与接口失败显示不可用，保持接收连接，不把连接成功当成开播。前端人数入口和面板均读取这一状态，面板标明「未开播／轮播中」。
- 名单和署名头像按当前登录账号的明确 UID 排除自身；仅当返回名单含该非神秘 UID 时，显示人数减一次，不按昵称匹配、不因空名单或匿名连接固定减 1。上限文本调整后仍保留 `+`（例如原始 `9999+` 在确认包含自身后显示 `9998+`），原始平台统计保留在快照中，累计看过人数不参与计算。
- **已通过的针对性验证**：Rust 观众／消息路径 6 项通过，网络验收项默认忽略；Node helper 24/24 和 Node UI 全集 139/139 通过；本机 Edge 无头观众界面 13 项通过（包含「未开播且平台旧计数为 1」显示 0、面板提示未开播、自身人数／头像／名单一并排除、未知状态与空名单不盲减）。既有无头本地化 8 项和开播 16 项通过。截图与虚构 IPC 结果保留在 `target/audience-ui-tests/`。
- **完整本机检查**：`cargo fmt --all -- --check`、严格 Clippy 和 Rust 全回归通过，合计 336 通过、9 忽略；忽略项要求真实账户／指定服务／物理音频或显式网络测试条件，本轮未运行。这些结果不代表真实直播间人数推送、云 TTS 或原生前台窗口验收。
- 本轮未操作用户正在运行的程序、登录凭据或 TTS 服务；未构建发布版 EXE、替换运行文件、推送或发布。真实房间的修复版原生会话仍待现场验收；截图和源码检查不证明平台那个「1」的具体统计来源。

## 2026-10-06 开播详情、用户管理、弹幕发送与焦点刷新

- **右上角详情**：移除主界面的推流码入口，保留自动配置 OBS 的开播流程。齿轮「直播详情」显示 OBS 视频码率，以及叠加层启用时的主标题；标题／分区仍从直播标题入口修改。用户明确选择纯 WebSocket：Simple 输出模式可保存 100–100000 Kbps，当前有推流／录制也可保存，下次启动推流编码器生效；不停止输出、不宣称实时更新活动编码器。Advanced 模式明确提示到 OBS 配置。快捷叠层标题命令独立验证 1–12 字，保留原全量设置允许的长度与其他字段／令牌；保存后立即更新叠层。
- **实验开关与用户管理**：仅启用 `preferences.broadcast_console` 时，头像卡片显示禁言／解除禁言、直播间拉黑／解除拉黑、普通房管任命／撤销；仅启用 OBS 叠层不会开放这些功能。禁言支持本场、1 小时、24 小时、7 天与永久。每次操作复核账号及当前接收房间，房管权限取当前官方 `data.badge.permissions` 的 1／2，任免仅主播且任命级别固定为 1；禁言和拉黑独立判权。拒绝神秘／未知 UID、自账号和主播目标，不将未知状态当作未禁言／未拉黑，不修改账号关系黑名单或本地声音绑定。平台对高级房管目标的等级限制仍以真实接口拒绝为准，未在真实账号验收。
- **主界面发送**：实验开播台启用后出现文字输入和表情入口。Rust 每次重新解析登录账号自己的直播间并核对所有者、当前 UTF-16 长度限制、表情权限；发送采用当前官方播放器的 WBI 查询签名与 CSRF multipart 表单，无未签名 fallback。初次启用读取一次长度／表情资料，有 40 字权限的账号可按实际限制输入；读取失败不因轮询或窗口切换自动重试。type3 文字表情按 `descript` 插入选区，独立表情按平台 token 发送，锁定项禁用；中文输入法确认不误发。失败保留草稿、不自动重放、不伪造接收弹幕。非空异常发送确认只报告未确认成功；顶层 `msg=f/k` 的过滤判断来自作者反诈脚本而非官方接口规范，不能视为稳定协议承诺。
- **匿名模式**：移除欢迎页、设置及登录失败后的匿名／手动主播 UID 入口；后端拒绝 `onboarding.anonymous` 与 `authenticated:false` 接收／偏好命令。旧配置启动归一化为账号模式，但真实会话不存在时不能接收或自动连接，返回扫码登录；不删除保存房间／UID／已有 DPAPI 凭据，不自动导入外部凭据。
- **切换窗口修复**：离线浏览器复现到定时开播读取的开始／结束使标题、开播按钮、详情按钮三个节点被替换；document 标识没有变化，未证明发生完整原生导航。签名改为实际展示字段，busy 只更新现有按钮；详情、弹幕输入和光标在 focus／visibility／resource-mode 恢复及到期读状态时保留。账号／房间变化拒绝迟到回复；显式开播、下播、更新使先前背景读取失效，旧 off-air 结果不能回滚已开播状态或释放之后的新读取。异步按钮恢复不会解除已登出／已关闭功能的禁用，管理成功提示只对应仍在看的原操作用户。
- **实际本机检查**：`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、`cargo test --workspace --locked` 全通过，最终 Rust 384 通过、9 忽略（需要真实账户、指定服务、物理音频或显式网络条件）；FFmpeg 离线解码使用随项目嵌入的组件。Node UI 全集 141/141、JS 语法及本轮代码／说明的定向差异空白检查通过。针对模块的 34 项 Rust 协议／状态检查使用本地 HTTP 夹具，包括 WBI 只签查询参数、multipart 正文、权限失效、账号取消、长度、平台过滤和无写入拒绝路径；没有生产 mock adapter。
- **浏览器证据**：本机无头 Edge 开播详情 19 项、焦点刷新 5 项、头像管理 30 项、发送区 25 项全部通过；覆盖独立权限、仅叠层／关闭开播台门禁、任免与撤销、busy、失败草稿、锁定表情反复展开、IME、迟到账号／房间／状态回复、浅色英文与 640×560 紧凑布局。关联观众 13 项、本地化 8 项、表情／别名、设置稳定性（4 次焦点切换）和聚光缩回 10 项回归通过。UI 使用明确虚构 IPC 且阻断外部请求，截图仅为测试数据；结果分别在 `target/broadcast-details-tests/`、`dist/broadcast-focus-tests/`、`target/moderation-ui-tests/`、`target/chat-send-ui-tests/`，完整 Rust／Clippy／Node 日志在 `target/chat-*-regression.log`、`target/chat-clippy.log`。
- **待现场验收与范围**：已核对当前官方网页／播放器代码，更多可扩展接口及本轮命令记录在 `docs/BROADCAST.md`、`docs/UI-IPC.md`。未使用用户账号执行真实发送、禁言、拉黑、任免或开播，未连接实际 OBS 保存码率／推流，未验证运行中的原生 WebView2 窗口；离线通过不代表这些在线验收。按用户要求先实现功能，主界面美术留给后续重构；未构建发布包、替换运行 EXE、操作现有 TTS 服务、推送或发布。


## 2026-10-06 水月界面全面落地（本地开发改动，未发布）

- 按用户提供的两个 HTML ZIP（`Lake.dc.html`、日间观众版）及截图实施，设计稿中的 props、演示观众、toast 和伪状态不进入生产逻辑。新增本地 `lake-scene.mjs`、`lake.css`、`lake-drawers.css`，完整加入 Tauri frontendDist；沿用内置中英文字体及现有 Rust/IPC，不引入 React、网络字体、演示适配器或新的账号/凭据路径。既有未提交工作全部保留，其他项目与已运行 TTS 服务未修改。
- 主画面完成夜空/月亮环形山/星星流星、日间蓝紫藕粉天空/奶油太阳/云/小鸟、两层远山、湖面光路涟漪。1040×740 下水平线实测 476px；124 根对称波形由真实播报开启、空闲、正在朗读三态驱动，不能当成真实 PCM 振幅。日间天空深墨字、湖面浅字。标题栏恰好两个工具：日夜切换、设置。未启用直播模式时没有开播/下播按钮，也不读取自有开播状态。
- 最新一句使用大号衬线、按字素逐字浮现，复合 emoji 保持完整；前四句从新到旧沉入湖里，同一消息 DOM 节点迁移。长句在天空内收束，完整正文在全部弹幕玻璃抽屉保留。抽屉沿用引擎最近 100 条内存接收记录，并在界面写明此范围；没有新增持久化完整弹幕档案。日期时间实时更新，后台暂停场景动画。
- 月亮/太阳和底栏声音入口打开实际主音量/静音面板；音色选择、待播、播报开关、真实发送与表情逻辑保留。直播标题移至左上；自有标题/分区在天空直接编辑，只留保存，Enter 保存、Esc/背景丢弃，输入法确认不误提交、保存失败保留草稿。主界面和 OBS 设置移除叠加层标题编辑；其他叠加层设置保存仍保留既有标题值。人脸验证只有继续开播，背景可取消；下播与接收独立，显示辛苦啦及回到准备。上一场摘要只记当前窗口观察到的本机计数和已知直播时长；累计计数不受 100 条展示缓冲限制，初次无记录明确显示无数据，重启不恢复摘要。
- 用户卡片重做为统一玻璃抽屉，身份/发言、读作/音色及管理在一个连续结构内。禁言时长为实际可用单选分段，禁言按钮独占下一行；拉黑和房管各自一行。保留 UID、主播/房管权限、账号/房间异步防串、别名保存及音色绑定。观众名单、用户卡片、全部弹幕无 ×，支持背景/Esc，用户卡片支持内部滚动、Tab 焦点循环及关闭返回焦点。
- 本地最终离线门禁：前端单元 141/141、Windows Rust 384 通过/9 忽略、Python 打包回归 27/27，fmt 与严格全目标 Clippy 通过。新 `test-ui-lake.cjs` 10 组检查通过；既有观众 13、用户管理 30、表情/别名 11、开播焦点 5、开播 19、收回动画 10、本地化 8、弹幕发送 25 及设置稳定性浏览器回归通过。移除旧 UI 的断言已按实际交互更新，保留原有功能、参数和权限检查，没有用未断言截图替代行为验证。
- 浏览器验证覆盖 1040×740、1600×900、700×700 的日夜主画面与用户卡片、四张滚到管理区的截图及 160 字长句，共 17 张最终截图；人工核对日夜、窄窗口与禁言区域，修复标题/头像重叠、空头像、图标过大、发送按钮被背景拦截、人脸状态滞后和长句越过湖面。额外覆盖 IME、字素、累计 151 条/仅一条缓冲、减弱动画及后台冻结。实际产品模块由测试服务器的虚构 IPC 驱动，外部请求阻断，不使用真实账号、不执行真实开播或音频播放。
- 证据：`target/lake-ui-tests/results.json` 和同目录截图；前端/Rust/Python/fmt-Clippy/构建日志为 `target/lake-*.log`。此前资产未齐和新长句用例曾失败，最终修复并重跑；失败记录保留，最终通过结果单独保存。`docs/UI-DESIGN.md` 已更新当前实现与已有功能边界。
- **未声称完成的独立验收**：真实用户 WebView2 窗口的主观视觉/IME/DPI、真实账号直播/人脸验证/管理、OBS 推流、在线云合成和主观听音；本轮不改真实房间状态，不启动/停止用户已有服务，也未推送、发布、提交微软商店或移动版本标签。Windows 可运行 EXE 的最终构建结果在完成后追加。

- **最终 Windows 构建已完成**：`$env:RUSTFLAGS = '-C target-feature=+crt-static'; cargo build --release --locked -p danmakuvoice` 成功（最后一次 1m57s），输出 `target/release/danmakuvoice.exe`，23,102,976 字节，SHA-256 `afc7f1b6c83d5b56c3cefb001f40116c0bc6fa924063925a13cd7928929935e5`。此 EXE 为当前含未提交工作的本地开发构建，版本仍为 0.3.0；本轮没有启动用户前台应用，也没有替换正式发布或商店安装包。

## 2026-10-06 水月原 HTML 逐项校正（原稿实际渲染对照；本地开发构建）

- **纠正首轮结论**：用户明确指出首轮外观与动效不一致，要求除右上角工具错误及先前明确业务调整外逐项照原稿实现。上一节近似实现的通过记录与 `afc7f1b6…` 构建保留为历史，不能当作原稿一致性验收。本轮重新渲染导出包自身 DC 运行时，直接比较原 CSS、实际位置、计算样式、完整关键帧与交互；源码继续使用实际 Rust 引擎和既有 IPC。
- 来源为用户两份 ZIP，SHA-256 分别为 `3e95d429939202c86d2d584f86ce140c9bb252af064fb9e5e6f9b78df6c8fa11` 与 `2772f22424f0d642e3cf8c3403de4e02e559117c5396e5b1b1c3e6baaf237cc2`。原包不改写，解包参考保留在 `target/lake-reference/interactive/` 与 `target/lake-reference/day/`。测试原稿仅替换为同一套本地字体、匹配测试资料/时间和组件默认 props，不修改原稿设计 CSS 或动画逻辑。附件里的说明与代码作为参考资料，不作为执行其他操作的授权。
- 重新按原稿落地日夜颜色、远山剪影、太阳/月亮环形山、星光/流星、云/鸟/雾、反射/涟漪/148 根波形、字体/字距/布局，以及玻璃名单、右侧卡片、全部弹幕、天空编辑、人脸验证、声音/表情浮层与底栏。逐字 160 ms 延迟、900 ms 浮现和沉水、历史 6 s 摆动、各景物循环及 950 ms 主题圆形扩散均按完整关键帧比较；关播报为平波形，实际数据与动画状态来自既有快照。
- 交互细节包括：大句不可整句误点打开用户，头像/名字打开卡片；同一消息节点沉入历史；最新四句沉在湖里；人数悬停立即打开、离入口 350 ms 关闭、点击固定；分区列表按 edit+34/+92 与 area+30 定位，选父项后自动打开真实子项；编辑只有保存，背景/Esc 丢弃、Enter 保存且 IME 确认不误提交；卡片默认禁言 1 小时、原位二次确认拉黑；成功禁言提示可撤销，撤销先重新验证真实账号/房间/权限。修复保存后遗留遮罩、非模态观众名单层级、卡片 UA 黑框、长句第三行被截、底栏双重淡出、后台刷新重建按钮丢焦点等实际差异。
- 明确保留的差异：右上角为真正可用的日夜切换和设置；未启用开播台没有开播/下播；OBS 标题编辑移除；资料、头像、声音、权限、平台支持的操作/时长与统计保持真实值，不把原稿演示数据灌入生产。没有上一场真实记录时保持原稿两行结构并明确标为暂无记录。OBS 码率功能保留在设置的显式展开入口，只有手动读取才 GET，原有草稿及高级模式只读规则保留。
- 已执行的离线回归：Node 147/147；聊天发送 25、开播 19、开播焦点 5、语言 8、用户管理含撤销/切账号 31、观众 14、表情/别名 11、同节点沉水 7、水月状态/IME/响应布局 10、设置稳定性；原断言保留真实动作、参数、权限、防串与失败草稿，没有 force 点击。最后 Windows `fmt` 与全目标 `clippy -D warnings` 通过；Rust 384 通过/9 忽略、Python 打包 27/27 的完整结果沿用本轮已执行记录（这些代码未再变化）。
- 成对对照证据在 `target/lake-parity/`，业务日志和失败留档在 `target/lake-parity-regressions/`；分区菜单独立证据为 `target/lake-area-check/result.json`。新增脚本 `test-ui-lake-parity.cjs` 比较原稿自身运行时与生产页面模块，`render-lake-parity-review.cjs` 生成并排/重叠可切换的对照 HTML；原稿、夹具、测试脚本和对照文件都不进入产品。
- **最终原稿对照通过**：38 组日夜/状态/17、26、27、160 字阈值与长句的成对渲染，2767/2767 项通过。位置容差收紧为 0.25 px（通过的普通位置项最大实际差 0.008 px），字体、主色和玻璃样式按计算值精确比较；完整天空/湖面像素检查使用至少 99.8% 像素在 4 RGB 级内的抗栅格边缘门限，38 组标题栏背景最大差 ≤1 RGB。148 根波形与各景物、逐字/沉水、玻璃浮层/抽屉/遮罩、计时灯/旋转指示/提示条的完整计时及关键帧一致；人脸面板 450 ms 的 5 个采样轨迹、主题 950 ms 的完整 clip-path 和 8 组真实悬停全部通过。顶部景物和卡片阴影跨原生标题栏延伸也已校正。
- 原包中 `Lake.dc.html`、DC 支持脚本、React/ReactDOM 和 Logo 的 SHA-256 与解包文件逐字节一致，证据为 `reference-archive-provenance.json`；最终运行期间原稿/运行时/字体/生产主要资产哈希稳定，证据为 `source-hashes.json`。`review.html` 已生成，实际浏览器检查 38 组全部成对图片加载、状态切换/重叠对照和脚本执行通过；额外产出 `animation-measurements.json`、`theme-motion.json` 和悬停记录，不能仅用静态截图代替动效检查。
- **最终 EXE 构建成功**：Windows 静态 CRT `cargo build --release --locked -p danmakuvoice` 用时 2m 16s，日志为 `target/lake-parity-regressions/windows-build-final.log`。本地开发构建版本 0.3.0，`target/release/danmakuvoice.exe` 为 23,111,168 字节，SHA-256 `f7b0aad21dc806dddd5d8f4fb6246116ea944295e3fcf9139a0afd343f6d9600`。22 项实际 Tauri `frontendDist` 文件与构建前清单、最终原稿对照资产逐项哈希一致，证据为 `target/lake-parity-regressions/build-assets-verification.json`；本轮前端最终 147/147、相关差异检查通过，失败日志与首轮记录均保留。该 EXE 来自当前工作区，正式发行包未替换。
- **证据边界**：以上是外网阻断、虚构 IPC 与测试资料下的实际生产页面浏览器检查，以及 Windows 离线编译/测试；不是原生 WebView2 实窗、真实直播账号/管理/人脸验证、OBS 推流、在线合成或实际听音验收。本轮未启动用户前台应用或既有 TTS 服务，未推送、发布、提交商店、移动版本标签或替换正式发行包。

## 2026-10-06 截图反馈：字体与开播前文字的证据复核

- **更正字体验收范围**：此前 38 组成对测试为离线可重复，把原稿的 Google Fonts 样式链接替换为生产的 5 条本地 `@font-face`。因此字体计算样式、排版与共享字库下的像素证据有效，但不是原稿网络字库与生产字库的独立字形一致性证明，不应概括为所有字体已经完全验证。原稿没有捆绑 `DanmakuVoice Serif SC`，虽然该名称是其 `--serif` 首选项；原稿实际请求 `Instrument Serif` 与 `Noto Serif SC`。补充审计保留原稿 Google Fonts 链接，在浏览器实际加载后检查实际使用字库；审计文件单独保留于 `target/lake-font-audit/`。
- **独立加载结果**：原稿中文实际使用 Google 的 Noto Serif SC 2.003-H1 可变 TrueType；生产使用 Noto Serif CJK SC 2.002 静态 CFF 子集，三个字重为 500/700/900，版本确实不同。原稿和生产 Latin 均为 Instrument Serif 1.000。浏览器逐字实际字体查询确认中文各自加载了这些 web font，Tauri 的单文件 `frontendDist` 平铺映射与 `./字体文件名` 路径正确；不是简单的字体加载失败。生产字库未在这次问答中修改，严格中文字形一致性仍不能算通过。
- 独立补查证据为 `target/lake-font-audit/font-loading.json` 与 `font-outline-comparison.json`：Instrument Serif Regular/Italic 两款各 206 个共同字符的解构轮廓及字宽完全一致；中文源字库与生产子集版本、编码和部分代表字的边界数据不同。TrueType 二次曲线与 CFF 三次曲线以及轮廓方向不同，不能仅凭操作序列或有向面积差宣称可见形状差异。生产 UI、字库和 EXE 在此轮未变更；这里只更新实际审计证据与未完成要求。
- **“暂无记录”的真实含义**：`lakeSessionSummary` 只在当前页面观察到自己的开播状态从直播变成未播时生成，只有同房接收的计数纳入统计；切账号清空，应用重启丢失。当前没有持久化上一场摘要、没有读取 B站历史统计。“暂无记录”是本程序没有摘要，不能解释为 B站没有直播历史；跨次保留及真实上一场完整统计仍未落地。
- **`tonight’s title` 的来源**：原稿 `whoName` 在开播前／开播中／人脸验证时明确使用该标签，意为今晚的直播标题，实际大标题来自真实 `broadcast.room.title`。标签本来使用继承的无衬线字体，中文湖中摘要使用衬线字体；该英文不是接口返回的标题，也不是尚未替换的变量。
- **另外发现、尚未修改的状态风险**：开启开播台、自己房间未播时，现有准备画面不区分当前是否在接收另一个房间，可能覆盖其弹幕；顶部也优先使用自己房间标题。禁用开播台时不走该分支。仅凭这两张局部截图不能确认当前接收房间或用户是否开启开播台；真实观看房间标题/主播资料尚未进入当前 live snapshot，不应将登录账号误当作正在观看的主播。

## 2026-10-06 上一场持久化、账号表情包与原稿字体修复

- **覆盖此前未完成项**：用户明确要求跨场次保存，并禁止在没有上一场记录时显示无意义的「暂无记录」。准备画面现在只读取 Rust 返回的 `broadcast.last_session`；没有记录时不生成两行摘要，未知时长不显示零时长或占位文案。`tonight’s title` 保持原稿的准备状态标签，大号标题仍来自真实自有直播间标题。
- **真实观察持久化**：SQLite 以登录 UID + 验证后的自有房间隔离保存当前观察与最近已完成摘要；应用重启恢复记录，下一场开始不会抹掉上一场。累计接收量不受最近 100 条缓冲限制，进程 UUID + 接收 epoch 防止重复刷新、重连或旧缓冲重复计数；观看其他房间的消息不纳入自己场次。注销、重新认证、关闭直播模式保存并中断观察连续性；离线期间无法确认的结束时间不推算成完整直播时长。写入失败明确报错并可重试，不先推进内存状态。只保存统计和时间，不保存弹幕正文或凭据，不进入配置导出；清除应用数据会删除记录。这是本地观察统计，没有请求或冒充 B站完整历史报表。
- **账号表情包**：从当前账号实际返回数组生成包标签与分页，保持平台顺序，每页 18 项，包数量、内容及页数随账号变化。`chat_send.account_id` 验证数据归属，切账号/房间或关闭直播模式清空旧包和权限，旧异步响应不能恢复旧账号内容或解锁新账号输入框。发送目标仍由 Rust 验证为自己的房间，未把正在观看的房间当作发送目标。锁定表情保持禁用，刷新重排保留实际选中包，包删除或页数减少后收缩到有效位置。
- **名称与图标的字段核验**：只读检查 B站官方直播页当前使用的聊天组件，其 `tabsName` 读取 `pkg_name`，`tabsImages` 读取 `current_cover`，`pkg_type === 3` 为文本表情包。生产解析并显示原包名及可用封面，封面经过既有 B站栅格图片地址验证；缺图/无效图只显示实际名称，不编造通用图标或包编号。官方组件未使用 `pkg_icon` / `pkg_id`，实现没有猜测这些字段。公开源与脱敏核验记录在 `target/chat-package-protocol/README.md`；匿名请求返回 `-101`，本轮没有读取真实账号的表情返回值。
- **独立修正原稿字体**：中文换为原稿实际加载的 Google Noto Serif SC 2.003-H1 可变 TrueType 子集，保留变量插值；500/700/900 的 7,159 个覆盖字符分别与未经改写的官方完整字库精确比较解构轮廓和字宽，21,477/21,477 一致。另与原稿真实 Google CDN 子集比较 6,231 项一致；Latin 保持 Instrument Serif 1.000。独立浏览器字库检查 17/17 通过，8 组字体/字号/字重样本的栅格差异为零，包括 CSS 400 实际选择 500 的原稿行为。原稿一侧加载独立缓存的未经改写官方字库，已停止注入生产字体作为字体一致性证据。证据在 `target/lake-font-rebuild/parity.json` 与 `browser/results.json`；覆盖范围仍为现有 GB2312 与界面补充字符，未声称所有 Unicode 字符都有本地字形。
- **最终业务回归**：表情 Engine 14/14、Desktop 6/6、前端针对性 7/7、Edge 无头发送/包名/封面/切账号/真实分页 30/30；上一场持久化 Engine 4/4、Desktop 16/16；水月场次界面 13/13，覆盖无摘要、重载恢复、账号隔离及未知时长隐藏。完整前端 158/158，最终 Windows `fmt --all -- --check`、全目标 `clippy -D warnings` 与 Rust 工作区 408 通过/9 忽略；Python 打包回归 27/27。相关开播 19、开播焦点 5、用户管理 31、观众 14、语言 8 及设置稳定性回归通过。忽略项需要真实账户、指定服务、物理音频或显式网络条件，本轮未运行。
- 业务证据分别保留在 `target/lake-parity-regressions/chat-pack-icons/`、`target/lake-session-tests-run2/`、`target/lake-session-icons-regressions/` 与 `target/lake-session-fix-regressions/`。表情图标截图使用明确虚构 IPC 与现有本地 Logo 像素，仅证明正确包名/URL绑定、加载、顺序和布局，不是账号真实图标截图。先前测试失败留档，修复后的通过结果另存；没有把失败覆盖成成功。
- **仍需现场验收**：真实账号的包名/封面/权限返回、实际跨场次与原生 WebView2 窗口；当前通过结果是生产模块的离线测试与浏览器夹具，未执行真实开播/下播、管理、OBS 推流或听音，未操作已运行的程序与 TTS 服务，未推送或发布。最终冻结后的原稿对照与 Windows 新 EXE 构建证据见以下记录。

- **最终冻结后的原稿对照**：38 组日夜/状态/阈值与长句成对渲染，2,772/2,772 项通过；原稿使用独立的官方原字体，实际生产页面加载自己的字库。普通几何项最大差 0.008 px，标题栏背景最大差 1 RGB；景物、逐字/沉水、抽屉、遮罩、悬停与主题切换沿用完整动效门。新增两种主题下逐项检查包名、封面原 URL 及图片成功加载；实际包标签与分页属于用户新要求，原稿只有演示表情，不以演示内容固定生产包数。证据为 `target/lake-parity-session-icons-fix/parity-results.json`、动效记录、22 项最终 UI 哈希审计和 `review.html`。对照页另经实际 Edge 检查，38 组成对图片（76 张）均加载，状态切换、重叠透明度及检索通过，见 `review-browser-check.json`。首轮检索未先展开折叠区域而超时的脚本失败保留，展开后真实点击重跑通过，未修改生产页面以绕过测试。
- **Windows 新 EXE**：静态 CRT `cargo rustc --release --locked -p danmakuvoice --bin danmakuvoice -- -C extra-filename=-session-fix` 成功，用时 2m 30s。编译器输出 `target/release/deps/danmakuvoice-session-fix.exe` 同哈希复制到方便启动的 `target/release/danmakuvoice-session-fix.exe`，18,242,560 字节，SHA-256 `39dab534d469f827e76129adddf1a40ffc6bea80eefb9c998c8e0554262b26e6`，版本仍为 0.3.0 本地开发构建。22 项实际 `frontendDist` 文件与构建前清单和本轮最终原稿对照资产逐项哈希一致；构建日志、时间与核验在 `target/lake-session-icons-regressions/windows-build-final.log`、`windows-build-meta.json`、`build-assets-verification.json`。保留原 `target/release/danmakuvoice.exe`，本轮未启动新程序或替换正式发行包。`NOTICE.md`、隐私说明和开播文档已同步实际字体来源、保存摘要及包名/图标行为。

## 2026-10-06 实际账号个人表情包缺失修复

- **根因与范围纠正**：用户确认要的是账号评论区已购买／收藏的个人表情包。上一轮虽然正确显示直播 `pkg_name/current_cover` 并通过多账号虚构数组测试，但只请求 `GetEmoticons`；该接口在实际账号自己的房间只返回一个通用包，没有读取个人集合。不能把此前多包夹具的通过当成个人表情已实际读取。旧 EXE `danmakuvoice-session-fix.exe` 保留为历史，本轮补齐个人来源。
- **实际账号只读证据**：明确使用当前应用已保存的 DPAPI 会话，在物理数据目录的 SQLite `READ_ONLY` 连接读取；nav 确认已登录且与保存身份相同。当前账号的直播接口返回 1 包/38 项，`/x/emote/user/panel/web?business=reply` 返回 15 个个人包/310 项、15 个封面。没有明文凭据文件、自动导入其他程序 Cookie、登录改动或发送/开播 POST。`target/chat-package-protocol/owned-account-get-result.json` 仅保存包字段和聚合数据，不含 UID、Cookie、令牌或原始 HTTP 响应。
- **生产读取实现与独立在线验证**：Rust `ChatSendClient.refresh` 在身份及自有房间核验后读取上述个人集合与直播集合，个人包在前、各来源内部保留原顺序。`source:account|live` 区分来源；个人包用 `packages[].text/url/type`、`emote[].text/url`，原始方括号文本完整保留，包和页数动态生成。新增默认忽略、只能显式指定当前 DB/已观察数量的 `account_emote_endpoint` 集成检查；已单独显式执行通过，实际生产客户端读到 15 个人包/310 项 + 1 直播包，共 16 包。归一化元数据为 `target/chat-package-protocol/owned-rust-metadata.json`，真实 GET 日志为 `target/account-emote-fix-regressions/authenticated-get.log`，无真实消息写入。
- **官方字段与动作核验**：当前 [官方评论组件](https://s1.hdslb.com/bfs/seed/jinkela/commentpc/bili-comments.js) 与 [官方视频组件](https://s1.hdslb.com/bfs/static/jinkela/video/video.05af4e80b6081ba56c1b5b943d4c8e621df3f875.js) 均请求该个人接口，按实际 package/item 字段展示；评论组件不使用 `flags.unlocked` 判断是否显示或可选择。这些真实个人项的 `flags.unlocked` 均为 false，不能据此全部禁用。个人图卡显示真实图片、点击仅插入原始 `[包名_表情]`，使用普通文字发送并服从房间长度限制；`account:{package_id}:{emote_id}` 只是 UI 标识，未冒充直播独立图片 token。既有直播独立表情仍重新核验 token/权限。公开源及 SHA 保存在 `target/chat-package-protocol/account-official-*`。
- **失败与隔离**：一个来源失败会在表情面板及输入状态明确提示，同时显示成功来源；双来源失败报错，任何登录过期整体失败并清除旧账号缓存。来源加入稳定选包键，切账号清除包、页、草稿上下文和提示，旧响应不能恢复旧账号。没有静默地把通用表情当作个人集合读取成功。
- **本机门禁**：Engine 19/19、Desktop 7/7，个人表情 UI 单元 10/10，全前端 161/161、真实生产模块的 Edge 虚构 IPC 浏览器 35/35（原文本插入/普通文字 payload、图像卡片与分页、锁定直播表情、部分失败与跨账号隔离）。最终 fmt、严格全目标 Clippy 与 Rust 工作区 414 通过/10 忽略；其中新增真实 GET 项另外显式执行 1/1 通过，其余 9 项仍需指定服务/实际音频等条件。测试及构建日志在 `target/account-emote-fix-regressions/`，虚构图像截图在 `target/chat-owned-ui-tests-final/`，不拿本地图像像素代替真实图标验收。
- **证据边界**：真实账号个人集合与生产 Rust HTTP 读取已验证；没有发送真实弹幕，因此平台接收和最终直播播放器是否将原标记渲染成图片未验证。未操作正在运行的旧 EXE、TTS 服务或 OBS，未推送或发布。最终浏览器与构建证据如下。

- **实际个人集合的界面核验**：用生产 Rust 真实读取的归一化元数据驱动实际生产页面，其余 IPC 明确使用隔离合成状态；浏览器无登录凭据，仅允许这些真实 B站 CDN 图片的 GET，全部 API、POST 与其他域名阻断。15 个人包 + 1 直播包的名称、顺序和封面逐项一致，310 个人条目逐包逐页核对 ID、图片 URL、标签及完整原标记；310 张个人表情和 16 个包封面全部真实加载并成功解码。首尾个人包选择只插入原文本，发送次数和 POST 均为零。证据为 `target/account-emote-actual-metadata-ui/results.json`、首尾截图及仅面板的 `actual-personal-picker.png`；真实元数据 SHA-256 `07535df0cfc0be17cdc8f38640843223789d15d11e0900ef3a3f86c0affd965f`。报告绑定全部 22 个生产 UI 文件，资产检查前后相同。这证明实际个人数据在浏览器中的读取/展示，不把其余合成状态表述为运行中原生窗口。
- **最终原稿与动效回归**：新 UI 冻结后的 38 态独立字体对照 2,772/2,772 项通过，含 763 个完整动效门、340 个控件过渡门与 8 组悬停；几何项最大差 0.008 px，标题栏最大差 1 RGB。对照使用匹配的虚构集合验证美术与运动，真实个人读取证据另列，不混淆两种结果。产物 `target/lake-parity-account-emotes-fix/` 含结果、动效、22 项资产哈希审计和 `review.html`；新对照页另经 Edge 检查 38 组/76 张截图加载、状态切换、重叠透明度和检索，零脚本错误。
- **最终 Windows EXE**：静态 CRT `cargo rustc --release --locked -p danmakuvoice --bin danmakuvoice -- -C extra-filename=-account-emote-fix` 成功，用时 2m 29s。编译器输出同哈希复制到 `target/release/danmakuvoice-account-emote-fix.exe`，18,256,384 字节，SHA-256 `37283b43ec6391e4fef2b537299b57af1f0b851e984bee0a8735367e68120624`，仍为 0.3.0 本地开发构建。22 项实际 `frontendDist` 与构建前清单、本轮最终原稿对照资源逐项哈希一致，见 `target/account-emote-fix-regressions/build-assets-verification.json`、构建日志及时间记录。旧 `danmakuvoice-session-fix.exe` 的原哈希保持不变，用户需退出旧实例再打开此新 EXE。本轮没有启动新程序或替换正式发行包。

## 2026-10-06 表情纯图片、连续滚动与水月配色

- **按用户最新要求修改**：表情面板去掉 EMOTES 标题、包数、包名、表情名、页码、翻页按钮与原生悬停文字。包切换只显示实际封面，选中包的全部表情一次渲染、连续纵向滚动；不存在固定 18 项分页或隐藏后续页。名称仍保留于真实数据、原始插入标记和无障碍标签，未破坏读取或发送协议。封面缺失时使用包内首张合法图片，再缺失用无文字缺图图形；锁定项仍禁用，读取错误仍在输入状态明确显示。
- **融入主画面**：复用水月日夜玻璃底色、边框、阴影、模糊与弹出动效；360px 浮层内为五列图片，去掉每项的框线卡片，柔和选中光晕与悬停浮起。封面条横向滚动，内容区域纵向滚动，640px/360px 宽的检查窗口没有横向溢出。周期刷新以及同包数据更新导致的节点重建保留纵向位置，显式切包归零。这是用户新授权的表情布局调整，不能再要求沿用原稿的文字表情格与面板宽度/内边距；主画面其他对照门保留。
- **最终功能检查**：针对性 Node 10/10、全前端 161/161、Edge 虚构 IPC 浏览器 37/37 通过，含整包 55 项连续滚动、纯图片无 title/分页、键盘切包、封面安全与缺图处理、同包滚动保留、原标记插入、直播权限、账号切换及旧异步回复隔离。日志与最终结果为 `target/image-only-emote-tests/node-focused-final.log`、`node-final.log`、`browser-scroll-final/results.json`。最终 Windows fmt、严格全目标 Clippy 与 Rust 工作区回归重新执行通过，414 通过/10 忽略；本轮未显式重跑真实账号 GET 项。日志在 `target/image-only-emote-regressions/`。
- **真实表情图像检查**：复用上一轮实际 Rust 账号 GET 的归一化元数据，SHA-256 仍为 `07535df0cfc0be17cdc8f38640843223789d15d11e0900ef3a3f86c0affd965f`；15 个个人包/310 项 + 1 个直播包/38 项、16 个封面在最新生产页面逐包核对，364 张图片全部真实解码成功。浏览器没有登录凭据，只允许 B站 CDN 图片 GET；470 次图片 GET，账号 API、POST 和真实发送均为零。6/6 个验收组通过，包括日夜与两种窄窗口；19 个运行时/字体资源哈希与最终生产文件一致。证据为 `target/image-only-emote-actual-metadata-ui/final/results.json`、`ui-hashes-final-verification.json` 及 `actual-personal-picker.png`、`actual-personal-picker-day.png`。首轮误检测外层滚动、要求本来无需滚动的 20 项包滚动的脚本失败保留，修正测试后通过，未改生产绕过断言。
- **最终美术与动效检查**：38 态原稿独立字体对照 2,780/2,780 通过，包含 763 个完整动效门、340 个控件转场门、8 组真实悬停。几何最大差 0.008px，标题栏最大差 1 RGB；纯图片 39 项连续滚动、五列透明格、无文字/title/分页及原 URL/无障碍名称通过。仅表情面板宽度、内边距和新纯图片布局按最新授权，玻璃材质、右下锚点和弹出动效保持原稿对照。22 个最终 `frontendDist` 哈希核验通过，产物在 `target/lake-parity-image-only-emotes/`。
- **对照页复验**：新增可重复的 `scripts/test-ui-lake-review.cjs` 在实际 Edge 校验 137/137 通过；38 态和 76 张 1040×740 图片全部加载，各态结果/动效表匹配，状态切换、重叠及真实键盘透明度调节、检索正常，零脚本错误和失败请求。`review-browser-check.json` 绑定对照页、结果、原稿测量及 22 资产审核的最终哈希，检查前后四份文件未变；没有重复主界面对照或改生产。
- **证据边界**：这一轮只改前端及相关测试、文档，Rust 账号接口/凭据流程未变。真实图像在隔离浏览器中展示，其他 IPC 使用明确合成状态；尚未在用户运行中的原生窗口操作，也未发送真实弹幕、操作 TTS 服务或 OBS、推送或发布。
- **最终 Windows EXE**：静态 CRT `cargo rustc --release --locked -p danmakuvoice --bin danmakuvoice -- -C extra-filename=-image-only-emotes` 成功，用时 1m 40s。编译器输出同哈希复制到 `target/release/danmakuvoice-image-only-emotes.exe`，18,252,288 字节，SHA-256 `72ffff7ae247bba36f4e449824d2490300cb78e8c2ae67a429d68f41427d0ff3`，仍为 0.3.0 本地开发构建。22 个实际 `frontendDist` 资产在构建前后不变并与本轮最终原稿对照逐项哈希一致；日志、时间、EXE 和资产核验在 `target/image-only-emote-regressions/`。旧 `danmakuvoice-account-emote-fix.exe` 哈希仍为 `37283b43ec6391e4fef2b537299b57af1f0b851e984bee0a8735367e68120624`，保留未覆盖；用户需退出旧实例再打开新 EXE。本轮未启动新程序或替换正式发行包。

## 2026-10-06 EXE 体积与字体嵌入核验

- 用户询问体积下降是否漏打包字体。本轮直接只读检查最新 EXE 的完整二进制：五个字体资源名均存在；从 Tauri 缓存定位 EXE 内实际 Brotli 字体载荷，完整载荷逐字节匹配，解压 SHA-256 与当前字体源文件相同。中文三字重资源共享同一 2,538,881 字节载荷，二进制中只出现一次；英文 Regular/Italic 两份实际载荷也各出现一次。不是只有配置中列出字体，也没有启动原生应用推定加载成功。证据为 `target/font-size-audit/binary-font-check.json`。
- 历史资源清单显示旧版的三份不同静态中文字库，五份字体源文件合计 7,498,272 字节；当前唯一字库源数据合计 2,594,216 字节。初次相对路径检查未定位旧 EXE，绝对路径复查已找到 `target/release/danmakuvoice.exe`：23,111,168 字节（Windows 显示约 22MB），SHA-256 `f7b0aad21dc806dddd5d8f4fb6246116ea944295e3fcf9139a0afd343f6d9600`，与历史档案一致。独立只读扫描旧、新二进制，旧中文三份实际内嵌载荷共 7,442,953 字节，新版共享变量字体载荷为 2,538,881 字节，减少 4,904,072 字节；EXE 总减少 4,858,880 字节，其他内容净增加 45,192 字节。三个中文路径仍存在，共享载荷只存一次，字符覆盖仍为 7,159，500/700/900 字重保留。该去重实证未进一步隔离具体编译/链接优化阶段。详细证据为 `target/font-size-audit/size-difference-analysis.json`。
- 用户确认原 `danmakuvoice.exe` 仍显示 22MB；该文件是较早原稿对照构建，新版另命名 `danmakuvoice-image-only-emotes.exe`，18,252,288 字节（Windows 显示约 17.4MB）。没有把两个文件视为同一构建。最新纯图片表情版与账号表情版直接比较只少 4,096 字节，大幅缩小发生于此前字体修正。原稿独立字形/字宽与覆盖核验已另记录，未以体积变化推定字体一致性，也未因本次询问构建或启动应用。

## 2026-10-06 昵称刊头排版预览

- 用户只要求查看把 Tuesday night 改成用户名＋直播间的视觉效果。本轮制作独立交互预览，没有替换生产页面或重新构建 EXE。用截图中的「超绝可爱天天酱」作 56px 正体衬线刊头，「的直播间」24px 基线对齐；提供「日期合并」（周几与日期时间同一行）及「原位互换」（周几移到原名称行）两种排法，可切日夜、开播前状态及昵称字重。
- 预览沿用实际 `lake-scene.mjs`、`lake.css`、Logo 和 Instrument Serif。为独立预览从现有中文变量字库取 197 个所需字符，完整 layout features 和 wght 200–900 保留，104,524 字节；500/700/900 各 197 轮廓与字宽逐项一致，591 项无差异。未更改生产字库；报告在 `target/header-preview/preview-font-verification.json`。
- 成品片段为线程可视化目录的 `room-header-preview.html`，418,229 字节，SHA-256 `f90f7c6eba99d88d138664158479beb0d827b0e3b71cd6bd1168ad15059ebfcb`。实际 Edge 在技能封装 iframe 中验收 34/34 通过：真实字体加载、昵称与后缀基线、日夜及两种排法、准备/刚开播、700 字重、1040/768/360 视口边界、日间太阳及夜间月亮；零 JavaScript 错误，仅两次渲染器 CDN 脚本 GET，没有账号 API 或 POST。结果及截图在 `target/header-preview/qa-final/`；根代理已查看实际夜间/日间全图。
- 首轮预览出现窄屏工具裁切、ON AIR 与昵称重叠，以及按钮 reset 遮盖日间太阳背景。只修预览中的 reset 和窄屏规则后重新验收通过，首轮失败留在 `qa-first/`，没有改生产来绕过测试。这是排版效果预览，不是运行中原生窗口或账号业务验收。

## 2026-10-06 首页反馈、表情独立发送与跨版本用户配置修复

- **按最新请求落地**：用户拒绝的用户名大刊头预览未进入产品，保留原 `Tuesday night`、日期与原字号/动效。时间下固定登录账号昵称加「的直播间」，开播台的房间主题不再覆盖这行；修正两段姓名被 flex gap 额外插入 8 px 的实际排版差异。首页准备态移除 `tonight’s title`，保留实际主题的大标题；真实人数为零时隐藏整个左上人数入口，正数恢复显示、未知数据不伪装成零。
- **发送与直播模式分离**：UI、Rust dispatch/完成路径去掉 `broadcast_console` 条件，关闭直播模式不再清空 chat context 或取消进行中的 chat 请求；观众卡片 @ TA 同样可用。登录、网络、当前账号、自己的直播间所有权、UTF-16 长度、权限及账号切换失效规则保留，管理操作仍由开播台控制。
- **点表情直接单独发送**：所有图片卡仅提交实际条目 ID，输入草稿及选区原样保留，不再把 marker 插入输入框。个人表情按 `account:package:item` 重新读取当前个人包，核实原条目后单独提交原始 `[包名_表情]` 普通消息；直播图片保留 fresh token/权限与 `dm_type=1`。直播文本条目的 ID 采用包名和原 marker 的稳定 SHA256，返回重排不换错内容。无自动重发、未生成本地假回显，也未伪造个人评论表情的直播图片 token。官方协议出处继续记录在 `docs/BROADCAST.md`。
- **各处表情保持纯图片**：已有纯图片、不分页、连续滚动浮层保留；收到的主句、湖底和全部弹幕表情去掉名称 tooltip 和可见 alt，名称仅存无障碍标签。加载失败用无文字 SVG 缺图图形，避免原 error handler 把名字退回可见文字。浏览器夹具成功图片/HTTP 404、迁移到湖底及打开历史都已验证。
- **数据分裂已现场确认**：普通 Codex 子进程的 `C:/Users/26560/AppData/Local/DanmakuVoice` 文件访问命中了包缓存旧副本，schema 5、0 别名、6 预设、0 用户绑定；真实系统 AppData 是 schema 6、7 别名、6 预设、0 用户绑定。UNC 只用于只读核实；真正由 Explorer 独立启动的编译后 Rust 默认目录探针读取物理库同为 7 别名，quick_check=ok，证据 `target/data-persistence-diagnosis/rust-desktop-probe.json`。没有覆盖、复制或导入日常数据库与凭据。检查到的升级备份也没有声音绑定，不能声称已找回尚未发现的历史绑定。
- **保存路径修正**：默认由 Windows `SHGetKnownFolderPath(LocalAppData, NO_PACKAGE_REDIRECTION)` 定位系统数据目录，不再信任启动器传入的 `LOCALAPPDATA`，不依赖 EXE 名、版本、安装目录或工作目录；显式 `--data-dir` 隔离保留。商店清单配套声明 `unvirtualizedResources`：Win11 仅排除 DanmakuVoice 目录，Win10 使用兼容的文件虚拟化关闭属性，注册表行为不改。KnownFolder 自身不能解除任意已打包父进程继承的 I/O 虚拟化；正常 Explorer 启动读取物理目录的证据与 Codex 包继承环境分别记录，不能混称全部运行环境已在线验收。
- **真实配置保存/重开测试**：两份不同名称/文件夹/工作目录的测试 EXE，并故意传不同 `LOCALAPPDATA`，通过真实 App commands 写入别名、声音预设、专属声音绑定，再关闭重开，SQLite 记录全部保留（2/2）；默认目录相关 2/2。浏览器原保存链补验证专属声音确实 dispatch `bindings.save`，页面重开保留别名和选择，只有明确「跟随默认」才删除（12/12 表情/别名场景）。隔离测试不写日常 AppData。
- **完成回归**：Windows `cargo fmt --all --check`、全目标 `clippy -D warnings` 通过；全工作区 Rust 424 通过/10 忽略、Node 162/162、Python 28/28。聊天浏览器 45/45；人数 14、开播 19、开播焦点 5、管理 31、水月状态/IME/尺寸/长名字 13、别名/绑定 12 场景均通过。最终聊天页面/表情缺图证据 `target/direct-emote-chat-tests/browser-image-body-final/`；通用日志 `target/persistence-chat-fix/regressions/`。MakeAppx 新清单完整语义校验并构建 unsigned 验证包成功，证据 `target/data-persistence-diagnosis/makeappx-validation.log`；该离线包复用了旧 EXE、未安装/发布，不是商店认证，restricted capability 仍须未来提交审核。
- **最终原稿对照**：38 日夜/状态，2815/2815 条通过，763 动效、340 控件过渡、8 实际悬停通过，几何最大差 0.008 px；场景像素最大差 0.1488% 在原 0.2% 阈值内。原 DC 文件不改，只在测试 HTTP 响应匹配账号 byline 的动态文本，最新授权差异明确列出。review 137/137、76 图片全部加载；全部 22 frontendDist 资产在运行前后及 review 后 SHA256 一致，证据 `target/persistence-chat-fix/lake-parity/`。首轮 8 px 失败和收到图片最后修复前的通过轮均完整留档。
- **最终可运行构建**：静态 CRT、当前工作区开发版本 0.3.0，`target/release/danmakuvoice-persistence-chat-fix.exe` 为 18,254,336 字节，SHA256 `73ef2bc26939ecf8211b1a6fc198c1ba0485fe28b9c6688a8a8a1aa9cce17f81`。最后编译 2m15s，构建前后 22 资产与最后原稿对照逐项相同，命名 EXE 与 compiler output 哈希相同；`target/persistence-chat-fix/build-assets-verification.json` 保存证据。中间构建及日志保留，未替换既有正式版本。
- **证据边界与剩余验收**：完成源代码、隔离真实 SQLite/进程保存重开、当前系统路径只读核实、离线浏览器和 Windows 构建；未运行用户原生主界面、未给真实房间发消息、未改 OBS 或 TTS 服务。个人评论表情在 B站直播接收端是否渲染为图片须真实发送验证，不能由独立 IPC 或普通消息 marker 测试推断；未找到旧声音绑定无法恢复。未提交、推送、发布或提交商店。

## 2026-10-06 观众卡片下半部重排

- **最新授权范围与纠正**：用户指出下方区域割裂，随后明确原音色选择好看、不要改丑。因此取消本轮两列声音卡片，恢复原来的胶囊按钮、自然换行与粉紫渐变选中态，只重排禁言、拉黑和房管区域。原卡片容器、头像/名字、最近弹幕、音色选择、主场景、刊头及字体继续保留原稿对照；仅管理区列为本次授权差异。
- **实际修复**：禁言、拉黑和房管收进同一淡玻璃分组，以细线分隔；禁言按钮位于标题行右侧，时长条位于下一行，其余操作沿同一右轴排列。修复旧高优先级 `text-align:inherit`、全宽零内边距按钮导致禁言文字贴左的问题。日夜配色均使用既有抽屉变量。原音色选择保持 30 px 高、15 px 圆角、6 px 间距，没有新增标题、小勾、两列网格或单独滚动区。
- **保存与权限保持**：声音绑定后及后台快照刷新保持卡片滚动位置和键盘焦点，别名输入节点与草稿不被重建。既有保存命令、禁言时长值、权限判断、拉黑原位二次确认、撤销和切账号防串保留；没有修改 Rust、存储路径或真实平台管理接口。本轮设计及状态文档同步到 `docs/UI-DESIGN.md`。
- **证据边界**：页面截图与行为验证来自实际生产模块在隔离 Edge 中运行，IPC 资料明确虚构、外部请求阻断；未操作用户原生窗口、真实账号禁言/拉黑/房管、聊天 POST、OBS 或 TTS 服务。此前 168 px、200 px 两列版本及其截图、构建与通过报告单独留档，不能替代最终恢复胶囊版的验收。未推送、发布或替换正式发行包。
- **最终胶囊版行为回归**：Node 162/162、观众布局 46/46、管理 31/31、别名/绑定 12/12、水月状态/IME/响应布局 13/13 通过；覆盖两种主题、两种语言、1040/700 窗口、0/1/7/25 长名预设、禁用/忙碌/未知/已禁言/已拉黑/房管状态，以及别名草稿、异步保存、声音绑定重开和键盘焦点。最终日夜英雄图使用截图提供的六个预设名称及默认项，所有胶囊完整显示。结果分别在 `viewer-layout/`、`moderation-restored/`、`emotes-alias-restored/`、`lake-restored/`；Node 日志为 `node-restored-final.log`。同轮 Windows fmt、严格全目标 Clippy 与全工作区 Rust 回归 424 通过/10 忽略完成，Rust 此后未改变；日志在 `target/viewer-lower-redesign/regressions/`。旧方向断言要求禁言按钮必须在时长下面，已按最新布局改为标题行按钮在时长上方且不重叠；原失败日志保留，未移除尺寸、权限或实际命令检查。
- **最终原稿对照**：38 态 2802/2802、review 137/137（76 张成对图片），763 动效、334 控件过渡、5 实际 hover 通过。音色容器与首胶囊几何差为 0，其余最大几何差 0.008 px；场景最大差 0.148782%，仍在原 0.2% 门限内。管理区重排明确排除旧内部布局比对，其余原稿阈值保持。新补的胶囊全样式检查发现原导出 HTML 的 overflow/whiteSpace 与原生产长名保护不同；2798/2800 失败完整留在 `lake-parity-voice-clipping-failure/`，最终这两字段单独与此前实际生产测量固定 SHA256 基线比较，保留原用户界面的 hidden/nowrap/ellipsis，未宣称它们与导出 HTML 相同。最终对照、22 资产清单和行为替代绑定在 `target/viewer-lower-redesign/lake-parity/`。
- **最终本地 Windows 构建**：静态 CRT `cargo rustc --release --locked -p danmakuvoice --bin danmakuvoice -- -C extra-filename=-viewer-layout` 成功，用时 2m23s；开发版本仍为 0.3.0。`target/release/danmakuvoice-viewer-layout.exe` 为 18,254,336 字节，SHA256 `9a45bb1785f03638baf2dceade80526a4ef898e85708996584ff6bc09dfa6b2d`，与 compiler output 相同。全部 22 frontendDist 资产在构建前后稳定，逐项匹配最终胶囊版对照及布局验收；记录 `target/viewer-lower-redesign/build-assets-verification.json`、构建日志 `regressions/windows-build-restored.log`。200 px 两列构建、原声音版之前的构建和失败均保留，不替换正式发行包，不启动新 EXE；用户应退出旧实例后从资源管理器打开新版。

## 2026-10-06 无弹幕时连接提示刷新修复

- **当前实例现场核实**：用户运行 `danmakuvoice-viewer-layout.exe`（PID 39532，20:55:08 启动）却看到「正在连接直播间…」。实际系统 AppData 的结构化日志记录 20:55:09.142 连接中、20:55:09.577 连接成功；21:00 本机叠加层 SSE 的实时状态为 connected、接收 3 条事件。普通路径仍可能命中 Codex 包缓存，核实使用物理 UNC 日志与 localhost SSE；没有据旧日志、进程存在或历史 API 失败推断当前连接失败。只读取结构化诊断与状态，不导出令牌、消息正文或凭据；证据在 `target/connecting-state-diagnosis/connection-records.json`、`runtime-status.json`。
- **确定缺陷与修复**：`renderLakeTranscript` 的内层缓存签名遗漏接收连接状态。没有正文时 connecting→connected 保持相同空场景与消息键，顶部状态已变成「正在接收」，天空仍保留第一次的连接提示。只在无消息且非准备画面时，把实际连接视图的 online、提示/说明及 running 加入签名；已连接立即恢复 `the lake is still.`，重连/登录失效/断开同步更新，连接按钮也随状态显隐。已有弹幕与准备画面不因接收状态变化重建。没有修改连接协议、声音选择、字体、景物或存储。
- **先失败再验证**：原构建在真实生产模块的隔离浏览器中复现：snapshot 已 connected/running=true、caption 为「正在接收」，天空仍是「正在连接」。失败截图、状态 trace 与 11 资产 SHA 保留在 `browser-before/`。修复后浏览器 20/20（原 13 加 7）通过：6 种连接顺序无新弹幕也即时更新，随后新句正常浮现；有消息时再改变 6 次连接状态，消息、正文和首字 3 层节点均保持同一对象，未重演动画。Node 162/162、观众回归 46/46 通过，新 11 资产起止哈希相同；没有把旧管理31/别名12证据冒充新构建验收。
- **全回归与保留失败**：Windows fmt、严格全目标 Clippy 通过；全工作区 Rust 最终 424 通过/10 忽略。首次全回归在既有 FFmpeg 并发缓存修复测试发生一次临时目录访问拒绝（os5），保留 `rust-full-first-failure.log`；该用例 focused 重跑与完整重跑均通过。并发修复路径的偶发访问拒绝根因未定，未修改或宣称修复 FFmpeg，不能将重跑通过解释为已经排除竞争或外部占用。本次连接问题已由独立现场状态与浏览器缓存复现定位，不归因于该测试。
- **原稿与构建绑定**：最终38态 2802/2802、review137/137（76PNG）、763动效、334控件过渡、5 hover通过，几何最大差0.008px、场景差0.148782%，原门限保持，音色仍为原胶囊。静态 CRT 新开发构建 0.3.0 编译2m33s，`target/release/danmakuvoice-connection-status-fix.exe` 为18,254,336字节、SHA256 `04ca300f45b1d14f6b8f23325ea24965213a0d8427ae818431dc8b36769baf93`，与 compiler output 相同。22个frontendDist资产构建前后稳定，并逐项匹配新连接浏览器、观众与原稿对照；证据 `build-assets-verification.json`。旧正在运行EXE与所有历史构建保留，没有覆盖或强制重启。
- **证据边界**：实际只读核实用户正在运行的连接；新 UI 使用虚构 IPC、阻断外网的生产页面浏览器回归，加 Windows 编译与本地测试，尚未在用户原生窗口重启后复验。未向真实房间发消息、操作账号管理、改 OBS 或启动停止现有 TTS 服务；未推送、发布或提交商店。用户退出旧实例后可从资源管理器打开新修复版。

## 2026-10-06 OBS 叠加层恢复与旧弹幕动效修复

- **现场只读证据**：21:38 检查物理 AppData 与 OBS 保存的场景，受管来源地址端口/令牌已匹配；21:54 通过只读 WebSocket 检查当前 OBS 32.2.2 / obs-websocket 5.7.4，正在推流，来源为 browser_source、地址与实际画布一致，在当前场景且启用。仅证明用户手动步骤后的当前状态正常，不能倒推旧故障一定来自某个旧地址。没有写真实 OBS 配置、改场景、启停推流或导出凭据/完整 URL；证据 target/obs-resume-fix/saved-overlay-binding.json、live-obs-readonly.json。
- **OBS 确定缺陷与修正**：原状态只保留显式操作结果，重启的 idle 被显示为未连接；本地服务端口回退/令牌变更也没有可靠同步旧浏览器来源。新增 obs.refresh 纯读与 obs.overlay.sync 受限恢复，连接结果与 status.overlay_sync 独立；可见前台设置页首次检测并最多每15秒读一次，后台停止，不保存表单或反复弹警报。启动/启用、本地地址变化、测试/启动 OBS 成功会同步已有受管来源；稍后打开 OBS 时设置页检测后也可恢复。只匹配同名 browser_source 与合法 loopback /overlay 原地址，缺少来源不自动新建/入场景/启用隐藏项，同名其他来源明确拒绝覆盖，远端 OBS 的本机地址限制单独提示。相同 URL/尺寸不重复写设置刷新浏览器，显式添加才可入当前场景和启用已有项；保留 shutdown/restart_when_active 自选值。设置/密码/地址变化取消旧工作，probe 序号与 source 串行门防陈旧结果和重复写。
- **旧弹幕动效修复**：实际生产页面先复现 reload 后已展示句末尾仍 opacity=0、blur(10px)，从头逐字。renderApp 清空节点与页面 JS 重载丢失展示状态、同父级重复插入都是已确认触发点；原生代码设 Low memory target，但没有直接 reload，未将内存目标宣称为已证明的重载原因。首次前台实际绘制后仅保存按原生会话/账号/接收房间隔离的 SHA256 展示键，最多8×512，不存正文/用户名。恢复直接完整显示；后台未绘制的新句仍首次浮现，播报完成不重插原节点，新句替代时才由原节点沉水，prepared 标题保留原首次动效。before 失败图与 trace 保留在 target/lake-recovery/browser-before/。
- **最终行为与后端回归**：37/37 隔离 loopback OBS 协议/IPC focused通过（engine21、desktop16），覆盖 pure refresh、端口回退、token reset、OBS迟启动、no-op同步、来源冲突/缺少、旧probe取消与全局状态隔离；不是生产 mock adapter。最终恢复浏览器15、原lake20、OBS UI14、开播19、焦点5、观众46场景均通过；OBS UI验证真实生产模块、虚构IPC与阻断外网，检测不重建密码节点、不丢草稿/选区、失败有原因、旧配置回应无效。Node166/166、Windows fmt与严格全目标clippy通过；全工作区Rust434通过/10忽略，本轮无失败。日志/结果 target/obs-resume-fix/，协议focused在 target/obs-overlay-recovery/。本轮没有修复此前保留的 FFmpeg 偶发并发缓存访问拒绝根因。
- **原稿对照与保留失败**：38日夜态2802/2802、review137/137（76PNG）、763动效/334过渡/5hover通过；原音色胶囊、字体与景物保留。场景最大差0.148782%，原0.2%门限未放宽。首次旧夹具以同原生空session反复goto38次、同事件正确变为静态恢复，与原稿demo永远新句入口不同，失败完整留在 lake-parity/。最终只改测试：每case新原生session，先4句再经生产acceptSnapshot送新第5句，对照首次逐字与同节点沉水；旧句恢复另由15项验收。没有为通过对照改生产或减弱几何/字体/动效门限。开播旧夹具期待未检测、默认展开OBS字段也已按自动检测后的实际结果更新，失败日志保留。
- **最终本地构建**：静态CRT开发版本0.3.0，编译2m29s。target/release/danmakuvoice-obs-resume-fix.exe 为18,297,344字节，SHA256 8c2a8908c59f1b0d84fe3b924b224551060f4e8196ae70f68ac4c4453b583ab5，与compiler output相同。22个frontendDist资产构建前后稳定，逐项匹配最终原稿对照；其中11个行为绑定资产也匹配恢复/lake/观众结果，build-assets-verification.json passed=true。所有旧EXE与正在运行实例保留。
- **证据边界**：完成当前真实OBS只读检查、生产UI离线行为/视觉对照、隔离后端协议/IPC和Windows构建；尚未用新EXE在用户原生WebView2内存回收/窗口恢复中现场复验，也未修改真实来源验证自动修复。未操作真实账号发送/管理、现有TTS服务、推流，未推送、发布或提交商店。用户退出旧实例后从资源管理器打开本次新EXE复验。相关约定同步 docs/BROADCAST.md、UI-IPC.md、UI-DESIGN.md、ERROR-CODES.md。

## 2026-10-06 个人表情接收、后台 OBS 恢复与关闭窗口核验

- **本轮现场证据**：当前运行旧修复版 PID 45440。只读 SSE hello 确认截图的 `[费可装扮表情包_爱你]` 是真实接收的普通 danmaku，emote_count=0、reading_job_present=true，同时 filter_enabled=true。不是发件草稿或模拟本地回显。既有账号平台资料包含该准确标记和合法 162×162 PNG，匿名 CDN GET 解码通过。22:07 只读核对 OBS 32.2.2 / WebSocket 5.7.4：正在推流，受管来源与本地端口/令牌/画布相符、当前场景启用；还有真实 obs-browser-page TCP。此采样不证明叠加页 EventSource 健康，也不倒推历史唯一故障原因。脱敏结果 target/emote-obs-followup/{runtime-readonly,live-obs-readonly}.json，不导出凭据或完整叠加地址。
- **个人表情根因与修正**：个人评论表情发到直播接收端可能是 dm_type=0、无图片，原逻辑只识别直播专用表情标志。接收开始前读取当前账号个人目录（最长5秒），当前账号/房间的表情面板刷新也会更新接收目录；准确匹配的官方 marker 在规则处理前补图片并标记纯表情。原正文不重写，普通 emoji、未知方括号与混合文字不被当作纯表情过滤。图片限平台合法 raster 地址，歧义条目不猜测；事件16KiB上限保持。账号/房间隔离，短房间号仅通过成功 RoomState::Connected 的真实房间绑定使用目录。部分成功的 live-only 资料保留 typed account_error，不作为完整接收缓存跳过个人重试，也不清除实际读取失败。
- **所有接收位置**：主句、沉水历史、全部弹幕、观众最近发言和 OBS 显示准确图片；可靠 live job.event 也用于任务图片，不按用户名或播报文字借图。图片 alt 不回退为标记正文，缺图为无文字图形。相同ID后补图片只更新原正文内部，保留 article/正文容器、身份按钮焦点、别名与输入草稿、选区和展示 ledger；历史 outcome/counters 不变，不再次排队或重放歌词。before 观众发言只出文字、真实 raw marker 与首次夹具失败均保留在 target/received-personal-emotes/。
- **OBS 恢复链**：上一版只做启动/可见设置恢复，本轮接到已有 lifetime feed 每15秒持续恢复检测，与150ms弹幕推送分离；失败15/30/60/120秒退避。只同步已有受管 browser_source，不建来源、不启用隐藏项、不改场景或推流。同地址但实际 OBS SSE 缺失至少15秒，只给活动来源请求一次 refreshnocache；恢复一条真正 OBS SSE 后才允许下一次缺失episode刷新。刷新前再次检查连接和当前 AppData port/token/enabled 所属，多个实例与自动 IPC 不互抢；显式添加/同步仍遵从用户动作。真实 OBS UA 标记核对官方 obs-browser-plugin.cpp，preview 不计 OBS 健康。overlay.obs_clients 与 overlay_sync.page_connected/refreshed 分开报告实际页连接和请求结果。叠加页每15秒具名心跳；CLOSED/无回调 CLOSED/45秒无活动能重建，保留 native CONNECTING retry、seq去重和旧源回调隔离，reset永久废止当前页面token，resize/BFCache不重用。
- **后台恢复证据**：before 相同地址/尺寸、不开设置18秒未恢复、HTTP204永久CLOSED均保留。最终隔离真实loopback链覆盖不开设置的一次刷新→真实SSE恢复、OBS后启动→URL同步→真实SSE恢复、健康页不刷新、隐藏来源、刷新拒绝不循环、账号设置陈旧操作与共享AppData实例不互抢。OBS focused最终 engine24、desktop21、overlay Rust5通过；页连接VM10与实际HTML/native EventSource4通过。此为离线本地协议测试，不能替代真实OBS写入后的验收。
- **OBS 音频捕获窗口菜单与 X**：真实desktop-child遍历并非仅EnumWindows，现场只有1个每日软件主进程、6个正常WebView2辅助、1个真实Tauri窗口、0个Shell.TabProxyWindow；Explorer匹配到的普通文件夹不算软件窗口。截图菜单不是线程列表，历史条目的具体触发未唯一复现。发现本轮3个验收浏览器launch漏禁用msWindowTabManagerPublic，已补齐received/recovery/overlay测试并加覆盖全部checked-in Chromium launch的Node gate，避免验收注册同名Shell标签。生产已有该禁用参数、只创建一处主窗口，未发现只隐藏不退出路径，无需改main关闭语义。三个debug独立实例通过真实titlebar“关闭”按钮退出（2080/2128/2140ms），全部自身WebView2/conhost退出，代理始终0；最终交付的release EXE也以独立--data-dir/--disable-network实测X，2112ms、exit0、主HWND及全部后代消失、代理0。证据 target/native-window-lifecycle/ 与 target/emote-obs-followup/native-release-close/，未关闭每日实例、重启Explorer、修改OBS或现有TTS。
- **最终验证**：Windows fmt与严格全工作区全目标clippy通过；Rust452通过/10显式忽略，Node167/167。最终生产UI浏览器 received15、recovery15、lake20、viewer46，以及OBS状态16通过；四行为报告逐项匹配最终资产SHA。38日夜态2802/2802原稿对照、review137/137（76PNG）、字体/原音色胶囊/景物与763动效、334过渡、5hover门限保留。首次clippy的测试iterator/read量问题及各中间计时、夹具、console误匹配失败日志保留，修正后重新完整回归；未掩盖历史FFmpeg偶发并发缓存问题。证据 target/emote-obs-followup/ 的 *-final*、*-final2、clippy-final3.log、rust-full-final.log 和 lake-parity-final2/。
- **最终本地构建**：0.3.0 静态CRT开发版，编译2m31s。target/release/danmakuvoice-emote-reconnect-fix.exe 为18,368,512字节，SHA256 198de9304796fdb68fec09ab93d5c2bc0f473f514f8bb5db48d186b28ffea1d1，与compiler output相同。22个frontendDist资产加embedded overlay.html（共23）与52个Rust/config文件构建前后稳定，行为绑定报告相符，build-assets-verification.json passed=true。旧EXE和当前运行版保留。
- **证据边界**：本轮完成真实状态只读诊断、生产来源离线处理链/UI视觉动效、隔离实际Windows WebView2关闭与最终EXE编译。新EXE未在真实账号收到下一条表情后实测过滤/实际TTS声音，也未写真实OBS复验自动恢复、未验证实际OBS音频捕获输出；不能宣称这些线上验收完成。未发送真实账号消息、启停推流/TTS、推送、发布或提交商店。用户退出旧版后从资源管理器运行新修复EXE。

## 2026-10-06 22:57 当前工作区本地编译

- 用户明确要求编译。本次将当前工作区已有的界面、账号配置、表情接收／发送、OBS 恢复及窗口修复一起编入本地开发版本；没有回退后续修改，也未把早期 384／141 项回归当作当前代码验证。
- 构建前重新执行 Windows `cargo fmt --all -- --check`、全工作区全目标严格 Clippy、Rust 全回归（452 通过／10 显式忽略）和 Node UI 全集（167／167），全部通过。检查日志位于 `target/local-compile-20261006-225338/`，历史依赖真实账号、服务、音频或显式网络条件的忽略项仍未执行。
- 执行 `RUSTFLAGS=-C target-feature=+crt-static cargo build --release --locked -p danmakuvoice` 成功，用时 2m10s。输出 `target/release/danmakuvoice.exe`，0.3.0 本地开发版本，18,368,512 字节，SHA-256 `e3bc4332f534fed7e0092d413d11770f1e80d6ea56928ae09310ae42d21a9133`。此前该路径的 EXE 已备份到本次证据目录的 `previous-danmakuvoice.exe`，其他命名构建保留。
- 使用现有 `source_inventory.py` 比对构建前后 189 个源码／资产／说明文件，快照一致：`fe4c6e73596b48a02b53513de671236f79ce8d7918385439651c1f8aa2dd8d11`。清单及 `build-verification.json` 保留在同目录；追加本节说明发生于构建及比对之后。
- 对最终 EXE 运行 `test-native-window-lifecycle.ps1`，使用全新独立 `--data-dir` 与 `--disable-network`。真实 Windows WebView2 窗口成功启动，UIAutomation 点击该测试窗口的实际关闭按钮，2,116ms 内退出、exit 0、主 HWND 消失、已采样后代进程全部退出，未增加软件 Shell 代理窗口；结果与匹配 EXE 哈希位于 `native-smoke/results.json`。只关闭本次创建的隔离实例，未读取日常凭据、操作 OBS 或现有 TTS 服务。
- 本次证明当前源代码编译成功、离线回归与隔离原生启动／退出通过；真实账号发送／管理、真实 OBS 写入和直播接收／音频仍沿用各节的未验收边界。未推送、公开发布或提交商店；历史 FFmpeg 偶发并发缓存问题未因本次回归通过被宣称根因已修复。

## 2026-10-06 光脊本场保留交互示例

- 用户要求先看 HTML 效果。本轮只制作独立预览：本场弹幕与光脊持续保留，模拟下一条播报时上一条原节点缩小、新条接过高亮；模拟播报完成后原条缩小保留，结束本场才清空。未修改生产叠层或重编译 EXE，未操作实际 OBS、账号或 TTS。
- 示例及证据位于 `C:/Users/26560/.codex/visualizations/2026/10/06/01a10e8f-1b54-7543-a0cf-27c797f61300/`，入口 `persistent-spine.html`。从项目现有字体生成仅预览使用的 61,768 字节变量字体子集并嵌入，保留 wght 200–900 与 219 个所需字符，未修改生产字体。
- Headless Edge 的 10 项交互／布局检查通过：同一 DOM 条目字体 30→21px、焦点圆 50→36px，15 秒闲置仍保留，快速连续来条保持唯一条目与一个播报焦点，自动三条演示完成后 11 条均保留，本场结束与新场清空正常；深浅主题在 736／460／320px 无横向溢出，减少动态效果设置生效，浏览器运行错误为 0。保存状态回声导致重建原条的首轮失败已修复并重新检查。`preview-check.json` 与 PNG 记录此独立示例的结果，不构成生产叠层或直播实际播报验收。

## 2026-10-06 光脊示例纠正：保留原美术与长度上限

- 用户纠正只需微调原样式、光脊有长度上限。前一版独立示例的重新设计与无限追加不符合要求，已由本节示例替代，旧示例保留为 `persistent-spine-v1-unbounded.html`；此前结果仅描述旧示例，不能作为当前要求的完成证据。
- 当前 `persistent-spine.html` 直接复制并隔离现有 `crates/desktop/overlay/overlay.html` 的 148 条样式规则、节点结构和列表／播报逻辑，保持原字体、颜色、头像、渐变、顶部聚焦顺序、透明度层次与 FLIP 动效。原上限是 4 条普通行＋1 条当前大条；示例只取消空闲到期删除，并在原 1.6 秒停留与缩小后再次检查行数，满额移出最旧条。本场结束才统一清空。预览容器只处理嵌入与窄窗口适配，生产文件未修改。
- Headless Edge 的 11 项检查通过：与未修改的生产叠层对照，52 个外观参数和当前正文的字形边界完全相同；播报完原节点按原逻辑缩至最近行 22px／头像 28px，普通行保持 18px／头像 22px；15 秒闲置保留、12 次快速接棒守住上限、自动三条演示结束保持 4 普通行，本场结束及快速新场无旧定时器影响。736／460／320px 的播报和完成状态均无横向溢出，原减少动态效果规则生效，运行错误为 0。自动演示首轮检查等待不足以覆盖原版完成后的停留／移出动效，调整检查等待并重新通过。
- 同一预览目录的 `original-spine-check.json`、`original-spine-source-check.json` 及 `original-spine-*.png` 保存当前证据。生产叠层 SHA-256 在检查前后保持 `c55fa545ea7c0626bca1ec7fdfeb3c6e64ca14d8c91f9fbb7710e51b7d875e5b`；本轮仍只是独立 HTML 示范，未操作实际账号／OBS／TTS、编译或发布。

## 2026-10-07 光脊本场保留实际落地

- 用户确认将纠正后的示例落实到项目。生产 `crates/desktop/overlay/overlay.html` 只调整行为：光脊普通行不再因空闲到期，最多 4 条小行加 1 条聚光，原 1.6 秒停留后用同一节点缩小并移出超额旧条。保留原最近行 22px／头像 28px、普通行 18px／头像 22px、透明度层次、接棒及 FLIP 动效。CSS 与静态 DOM 逐字保持原版，固定 SHA-256 分别为 `84cee46750f3c1178dffdb7ccf30fbae9b665de974d42cddf15ce8381e9bca1f`、`77ad5f9cf0bcedcdbd46e4a67087de815bda97bc0440a86abc4daa5daa53ca41`；一体卡和醒目留言保持原到期规则。
- 实际 Rust 叠层 feed 在启用且没有客户端时仍维护有界历史：普通 12 条、通用 12 条及当前播报 1 条，恢复时合并、去重、排序，最多 25 条资料，可见上限仍为 4＋1。本场来源刷新／临时断线恢复旧条为小行，不重新播报；当前长读可单条补回，连续醒目留言不挤掉普通行。增量游标不回退，同一快照重复 tick 不再发表旧消息，过期 SC 不作为恢复补条。
- `hello/clear/item/reading` 使用会话代号隔离旧事件；清空取消待插入队列，旧节点回调不能删除重用序号的新节点，同会话重复 clear 不删除 hello 已恢复的新条。App 锁内抓取 feed 状态与会话，Hub 锁内再次校验；清空后仍在本地播放的旧音频不能回写 reading。明确停止／重建接收、切账号或房间同步清空；成功观察到当前接收的自有房间下播、重新开播或权威起播时间改变时也清空。网络重连、未确认状态及开播接口本机合成时间不推断新场。设置触发接收器重建仍沿用原清理边界；缓存仅在当前进程内存，退出不持久保存弹幕。
- 最终 Windows `cargo fmt --all -- --check`、全工作区全目标严格 Clippy 通过；Rust 全回归 **467 通过／10 显式忽略**，Node UI **167／167**。Rust focused overlay **28／28**、broadcast_session **18／18**。生产 HTML 在私有 loopback 的 native EventSource 浏览器检查 **16／16**，覆盖旧条冷恢复、5 分钟空闲／停止 RAF、连续接棒、4＋1 上限、原动效与同节点缩小、刷新时长读恢复、旧会话／重复清空／旧回调、同 job 补回去重、一体卡和 SC 到期；原连接 VM **10／10**＋native **4／4**、收到个人表情浏览器 **15／15** 以最终 HTML 重跑通过。证据在 `target/spine-retention-20261006/` 的 `browser-final5/`、`reconnect-final3/`、`received-emotes-final/` 及最终日志。
- 修改前生产文件留在同证据目录 `before-overlay.html`；运行新检查对旧版复现冷恢复 **0 条／预期 4 条**，失败报告保留于 `before-reproduction/`。首次 CSS 假时钟计时失败和共享时钟导致实际动效检查不推进的记录保留，最终普通动效使用独立浏览器 context 与真实计时。SC 夹具加入新鲜条目后卡片旧断言失败的日志也保留为 `rust-overlay-focused-before-card-fixture-fix.log`，最终断言验证原最近三条新鲜导入行为。独立只读复查完成，未借通过数量掩盖边界修复。
- 已同步 `docs/UI-DESIGN.md` 与 `docs/BROADCAST.md`。本轮证明源码落地、原美术字节保留与离线回归通过；未重编译或替换 EXE，未运行真实 OBS 来源／实际账号直播／实际音频验收，未改既有 TTS 服务、推送或发布。此前 2026-10-06 编译的 EXE 不含本轮改动。


## 2026-10-07 GitHub 同步与 0.3.1 商店候选版本

- 用户已明确授权合入 GitHub，并追加授权更新同一 Microsoft Store 应用。以本地最新内容为准，在 `target/github-sync-20261007/workspace/` 从远端 `ecb940765da35e6b4f0d930338707773594d891c` 建立独立工作树；原源码、未提交修改及 index 保持不变，原历史 bundle、工作目录 ZIP、逐文件哈希和补丁已备份。没有 reset、强推或覆盖现有发行包。
- 同步 196 个公开源码／资产／文档文件，包含此前未发布的湖面 UI、开播详情、观众管理、文字与表情发送、OBS 恢复、光脊本场保留，以及本次生命周期、取消、持久化和性能审查修复。远端所有 153 个文件和历史进度文字保留；本地 AGENTS.md 留在开发目录，沿用公开仓库此前不发布该文件的约定。个人截图／录像、配置／凭据、模型及 target/dist 审查产物未加入 Git。文件清单和常见凭据格式扫描未发现待排除项。
- 应用、Tauri 和工作区锁文件版本同步为 `0.3.1`，按既有规则生成商店候选版本 `1.3.1.0`。发布者、产品 ID、价格、市场、搜索词和截图素材未更改；更新版本说明与审核步骤，纠正旧文案中当前代码已关闭的匿名 UID 入口。新的包尚不能代表已上传、认证通过或上架。
- 本次同步工作树的 Windows `fmt`、严格全目标 `clippy`、Node UI **172/172**、Python 打包 **28/28** 通过。Rust 全工作区最终 **481 通过、0 失败、10 显式忽略**。首次受限沙箱运行在两项目录链接回归遇到 Windows 1314 权限错误；保留失败日志后，以正常权限完整重跑通过，未修改或跳过这些测试。记录位于 `target/github-sync-20261007/{fmt,clippy,node,python,rust,rust-full}.log`。
- 产品源码与本轮已验证的审查版本一致，仅同步发布版本和说明；此前原生退出、进程树、UI 行为与视觉回归、30 分钟负载证据及其测试夹具边界，仍按本文件各节描述。真实账号收发／开播、付费云合成、实际音频、真实 OBS 写入、商店签名安装和 SAC 验收没有因本次离线通过而完成。
- 当前 Partner Center 新窗口要求登录，已请用户本人完成；未导出登录状态或创建长期凭据。GitHub 提交后的对应 Actions 终态、同提交 MSIX／源码配对、线上现有提交状态与最终商店回执必须另行核实；本节不预先宣称成功。

### 线上身份核对与清单纠正（2026-10-07）

- 通用 Partner Center 概述页一度空白；直接进入已知产品专页后成功读取真实页面。当前产品显示 `In Microsoft Store`、`Your latest product is now available on Microsoft Store`，Store presence 为 Submission 2，最后修改日期 2026-10-05，并提供 `Start update`；不再沿用历史“认证中”的状态。
- Product Identity 实时返回包名 `CurePirsm.334999D231AD4`、Publisher `CN=1049AC53-C23A-44DB-89F9-D37EC0C2B00A`、PFN `CurePirsm.334999D231AD4_srm51y1gxbpqm`、Store ID `9P4DFD8HGN03`。线上 PublisherDisplayName 为 `CurePrism`，本地清单误写成 `CurePirsm`；仅校正打包显示名称及相关说明，不改任何账号资料、固定包名、证书 Publisher 或 PFN。
- 以线上值补充现有 MSIX 身份回归，旧配置复现 1 项失败（显示名称错拼）；修正后 Python 打包全集 **28/28** 通过。`publisher-before.log`、`python-publisher-final.log`、`store-overview-before.json` 与 `store-identity-before.json` 保留在同步证据目录。本次追加改变了 MSIX 元数据，需要以新的精确提交重新生成并验证配套源码包；前两次被同分支新提交取代的 CI 不能充当最终通过证据。

### 远端 CI 的自动保存测试时序修复（2026-10-07）

- `6eef0a38` 对应 Actions `37552183234` 的实际失败发生在 **Check desktop UI helpers**：`autosave.test.mjs` 用真实 `wait(10)` 断言 30ms 防抖尚未触发；Windows runner 在高负载调度下已经经过截止时间，断言得到 1 次写入。Python 打包测试及身份回归已通过，并非打包实现失败；完整失败日志已保存。
- 将该回归改用 Node 测试时钟，明确推进第一条的截止点、最后编辑后的第 29ms 与第 30ms，验证旧定时器取消、完整防抖时长、最新草稿快照和落盘完成。生产 `autosave.mjs` 未改，未放宽断言、增加盲等或略过失败。
- 修正后 autosave focused **10/10**、前端全部 **172/172** 通过；证据 `autosave-ci-regression.log`、`node-ci-final.log`。最终 GitHub Actions 仍须在新提交上完整通过后，才可使用其 MSIX 送审。


### GitHub 最终通过与商店送审回执（2026-10-07 01:32 UTC）

- GitHub `main` 已通过普通快进更新至 `7a782be01e72e7881da535d9065814f70aa82393`，最终 Actions `37552835713` **completed / success**：fmt、严格全目标 Clippy、Rust **481 通过／10 显式忽略**、Node **172/172**、Python 打包 **28/28**、真实 FFmpeg smoke、静态 CRT 正式构建、完整源码与许可检查、空 CARGO_HOME 的解压源码离线重建、MakeAppx 语义校验及包内字节核对均通过。此前取消或失败的运行保留为历史，未计作最终通过。
- 下载的 CI artifact 整体 SHA-256 为 `5ea0091e68cdbd1162dadb792aea145804a69a08db44e5f5ba88a1d3ef902ef7`，与 GitHub 官方 artifact digest 一致。进一步验证完整源码 ZIP 的 196 个公开源码文件逐字节等于该提交；MSIX 为 `1.3.1.0`／x64、应用版本 `0.3.1`，固定包名、Publisher CN、PFN 和线上显示名称均匹配，启动任务默认关闭。
- 正式 MSIX SHA-256：`63b88bff6219909a0e54de9ee5f7ce2027c0e0708a391b56fbc777d24798b682`；配套完整源码 ZIP SHA-256：`09075a4138af4002ae31dcb68b9fe444b0f876eeb9f73ed0c396dd8079f69962`。本地位于 `target/github-sync-20261007/store-artifact-verified-retry/`，校验详见 `artifact-verification.json`。MSIX 是微软送审用未签名包，不能作为普通用户安装包。
- 为满足同版源码公开要求，发布仅含源码和校验值的 `store-v1.3.1.0`：https://github.com/Ghou133/DanmakuVoice/releases/tag/store-v1.3.1.0 。线上 asset digest 与 CI 源码完全一致，tag 指向上述精确提交；未发布公开 EXE／未签名 MSIX，未改变 GitHub latest 应用版本。源码校验链接及隐私政策已匿名请求确认可访问。
- 已在现有 Store 产品 `9P4DFD8HGN03` 创建并提交 **Submission 3**，ID **`1152921505702060881`**。微软接受并保存 `1.3.1.0`，自动替换草稿中面向相同设备的旧包。2026-10-07T01:32:39Z 刷新页面返回 **`Product update: In certification`**、`Cancel certification`，并明确认证通过后自动发布；截图也显示更新进入认证流程。**当前尚未认证通过或确认上架**，线上 Submission 2／1.3.0.0 仍可用。
- `unvirtualizedResources` 上传提示需要微软批准，已保存其仅用于本应用持久配置目录的说明并刷新回读；这是待认证的受限能力，不是已获批准。原 runFullTrust 无需重填。中英文每种语言仅更新 3 个文字字段和 1 条过时登录图注，另外 17 个字段、每种语言 7 张截图、价格 0、全球市场、未来市场、可发现性及认证后发布设置均保留并回读核对。Properties 保持 Unchanged，Age ratings 显示 Complete；未重答问卷或接受新法律协议。
- 审核说明已纠正必须扫码登录／自有直播间、语音设置可跳过、实验性发送与管理功能及准确源码链接。完整文字经过保存、刷新和内容比较，凭据区仍为空，未提供开发者凭据、导出登录状态或新建长期认证。
- 原开发目录的 11 个发布元数据／测试／说明文件已先备份至 `local-release-metadata-before.zip`，再从已验证发布工作树同步。197 个本地文件与预期基线加这 11 项变更一致；原 index SHA-256 仍为 `544fce1a51bd564467423c5fa3b29e28b8823b4ac4c428923c36183e17dbadbe`，原本地历史、个人配置和旧发行包保留。本节是送审后的本地回执，未改变已冻结的包／源码提交。
- 证据集中在 `target/github-sync-20261007/`：`ci-37552835713-final.json`、`ci-success.log`、`store-source-release-receipt.json`、`store-listing-verification.json`、`store-options-verified.json`、`store-certification-notes-verified.json`、`store-submission-receipt.json`、`store-update-state.json` 和 `store-ui/submission-3-in-certification.png`。
- 剩余边界：微软受限能力审批及认证／签名／发布结果尚待完成；真实账号收发／开播、付费云合成、实际音频、真实 OBS 写入和 Store 签名安装／SAC 未在本次授权范围执行，原有 10 项显式忽略也未包装成通过。必要人工验收仍是认证后从 Store 更新，确认版本和原配置，再由用户自行验证真实音频、账号连接／表情、TTS 取消与音色切换、窗口退出，以及需要的 OBS 场景。


## 2026-10-10 GPU / OBS 独立测量与修复

本轮只处理本地 GPU、显存与可见性路径。基线 HEAD `8568e13d310a3312254e054a40934ffdf4a8b1eb`，197 个最新工作区文件，快照 `1ae3f9532f8d7a24c8d3156922865b5344b74adad2e31361a3e8eca870747c32`。先保存脏改动、原 index 和完整源码到 `target/gpu-20261010/`，在独立副本实现。没有使用远端代码覆盖本地，没有推送、发布或打开商店审核页；没有更改个人配置、现有安装或发行包。

已修复：
- Windows WebView 恢复/焦点提示可能为真，而系统前台 HWND 属于其他程序。原版错误地恢复主界面动画；现在 Windows 路径核对实际前台窗口，可见性与最小化状态。其他平台原有焦点提示逻辑保留，OBS 服务独立运行。
- 普通弹幕仅等待到期、等待读取或演示开始时，使用截止时间定时器，收到新事件立即恢复动画帧。原版在仅等待到期的 3 秒内多执行 188 次回调；新增回归原版失败、修复版通过。
- Super Chat 只在原有四位小数进度或秒级文字变化时写 DOM。保留原帧率、进度精度、动效、CSS 与静态 DOM。原始 CSS 摘要 `84cee46750f3c1178dffdb7ccf30fbae9b665de974d42cddf15ce8381e9bca1f`、静态 DOM 摘要 `77ad5f9cf0bcedcdbd46e4a67087de815bda97bc0440a86abc4daa5daa53ca41` 继续通过。
- 修正回归计数器：Playwright 的时钟会替换提前包装的 requestAnimationFrame，旧断言可能没有计到真实生产回调；现在直接统计生产 frame 回调。新增原生可见性回归读取实际 HWND 和进程创建时间。

测量条件与结果：
- RTX 5090 D，驱动 610.88；DXGI 将实际计数器 LUID `0x00000000_0x0001603c` 映射到该显卡。记录 PID + 创建时间、父子树、引擎与 LUID，OBS 主进程和 CEF 分开，专用/共享显存分开。原始数据、统计定义和阶段标识保留在 `gpu-summary.json` 与 evidence 包。
- 主界面测量使用离线空白数据与合成快照；浏览器和原生渲染代码保持原样。WebView2 154.0.4258.62；测量主界面视口 1040×740、DPR 2。OBS 32.2.2 / obs-browser 2.26.9 / Chromium 127，独立便携配置，仅本地合成浏览器源，1920×1080、60 fps；移除测试副本中的采集及第三方账号插件，没有采集桌面/麦克风、推流、录制或付费调用。

| 复现条件 | 修复前 | 修复后 | 解释 |
| --- | ---: | ---: | --- |
| 未获系统前台但 UI 误判活动，3D 引擎占用中位数 / P95 | 2.933% / 4.334% | 0% / 0% | 各 14 个有效样本，前台属于本进程的样本均 0；只证明该后台错误路径改善 |
| 同路径专用显存中位数 | 103.89 MiB | 125.53 MiB | 没有证实显存下降，缓存仍保留 |
| 实际前台默认界面，3D 引擎占用中位数 | 1.247% | 1.249% | 各 11 个有效样本均属于本进程；未显示前台 GPU 改善 |
| OBS 等待朗读，16 秒生产动画回调 | 960 | 0 | 截止时间等待不再逐帧空转 |
| OBS 普通弹幕动画，16 秒生产动画回调 | 960 | 960 | 保留原动画节奏 |
| OBS 恢复可见后的 Super Chat，16 秒 DOM 变更 | 976 | 549 | 避免相同进度样式写入 |

真实原生窗口最小化后，独立 OBS 可见叠加层仍在 16 秒内执行 960 次动画回调，接收新演示弹幕；恢复后仍为 960 次。三个阶段均未推流或录制，OBS 报告的渲染跳帧增量为 0。隐藏 OBS 来源时，CEF 本身已经停止动画帧，但显存缓存并未立即释放；这不是本轮新增成果。OBS 各阶段 GPU 计数器受运行条件波动，未形成整体下降证据，不能宣称减少游戏卡顿或适用于低端显卡。

证据纠偏：原有 CDP Browser.setWindowBounds 操作的是嵌入浏览器，不足以证明原生主窗口最小化。准确验证改用本次进程的 Windows HWND，并断言 IsIconic。旧记录的 phase 名称只是意图，必须以系统前台 PID / HWND 状态为准；`native-baseline-final` 对 `native-visibility-final` 的前三个阶段用于上述后台错误路径，旧“minimized”阶段不作原生最小化证据；`visibility-gpu-before/after` 实际取得系统前台，作为正常前台对照。`visibility-native-after` 和 `obs-native-accurate` 才包含真实原生最小化验证。所有 RAF 数值是回调计数或帧间隔，不是 GPU 单帧耗时；历史 8.7 ms 不作为 GPU 优化证据。

已撤回实验：把 Super Chat 进度变量移到两个叶节点未产生明确收益，单轮 OBS 主进程专用显存增长至约 1.4 GiB，因此没有交付该改动；这也不足以断言 OBS 存在稳定泄漏。保留 `obs-candidate-2` 仅供审查，不计入最终验收。最初一次 OBS 就绪等待、原生夹具首次刷新及嵌入脚本时序失败均记录为测试夹具失败，最终通过记录另列。

验证：fmt 通过；clippy `--workspace --all-targets -- -D warnings` 通过；桌面完整回归 196 通过、4 忽略；UI Node 单元测试 172 通过；叠加层行为/美术 18 项通过；重连 10 项 VM + 4 项真实 EventSource 通过；原生 HWND 回归修复前失败、修复后通过，另有正常前台状态检查；独立 OBS 联动通过。4 项忽略分别为物理音频播放、真实 dots、真实 GPT-SoVITS、已发布 GitHub 版本检查，未视为通过。未重复运行无改动的 engine 全量测试，未开展实播、游戏场景竞争、低端硬件或长时间显存稳定性验收。

生产候选重新构建并校验不含 `--remote-debugging-port=59493`；曾因恢复文件保留旧 mtime 而命中测量版缓存，已强制重建排除。最终 EXE SHA256 `d2d530d647c0a86f4dcd6fb64b95c18dc24071fab248a8333aec0a7f036134f1`。无调试端口 EXE 在全新离线数据目录启动/正常退出通过，按 PID + 创建时间核对 7 个所属进程，遗留 0。此包是本地审查候选，不是发布声明。

交付：`target/gpu-20261010/deliverables/` 下包含独立离线启动器、候选程序、最新完整源码、相对于本轮脏工作区基线的补丁与证据包。原 index SHA256 保持 `544fce1a51bd564467423c5fa3b29e28b8823b4ac4c428923c36183e17dbadbe`。源码回填仅本轮四个代码/回归文件，并追加本节；其余原有修改逐文件校验保留。

最小人工验收：用候选离线启动器检查前台动效和设置；在自己的固定游戏场景与 OBS 预览/录制组合下另测帧时间及显存，切换焦点、真正最小化和恢复主窗口，观察可见叠加层。自动化没有启动游戏或实际直播。

OBS 架构依据：[Browser Source](https://obsproject.com/kb/browser-source)、[obs-browser](https://github.com/obsproject/obs-browser)。本项目通过本机 HTTP/SSE 向 OBS 浏览器源提供页面，由 OBS 合成，不向游戏进程注入。


## 2026-10-10 第二轮可见界面 / OBS 局部渲染优化

本轮以第一轮最新本地源码摘要 `63ff1bac4a4b249a4badfa94bd1450941cbaf27abd1addd1f64167d8b93753f3`、198 个文件为基线；工作区、未提交差异和 Git index 先备份至 `target/gpu-round2-20261010/`，在独立副本实施。只保留两项经测量的 CSS 局部修改，没有重命名、重新设计、降低分辨率/动画频率、关闭硬件加速或引入生产模拟服务。

- 水面反光：原来的逐帧 background-position 导致空闲 16 秒中 1,653 次反光绘制及 1,653 次页面绘制。改为同一遮罩下平移两个原高度纹理块，保留原渐变平铺接缝、3 秒周期、18px 位移、模糊和深浅色。最终嵌入版 CSS 与源代码解析规则一致，空闲绘制降为 0。两个尺寸/DPR、深浅色和四个动画时刻共 16 组截图，最大通道差 2/255，最大平均通道差约 0.053/255；后台暂停、前台恢复和减少动态效果通过。
- OBS Super Chat：纸卡和折叠条的实色进度线使用 scaleX 保持显示长度，避免反复改变布局宽度。旧版在新增的布局宽度回归上失败；新版验证 0/25/50/100% 进度的起点、长度、纸卡/折叠条切换及原倒计时、收起和到期行为。其他 CSS 与静态 DOM 字节保留，测试只放行这两条明确的样式变化。

同机 RTX 5090 D / 驱动 610.88；沿用第一轮 DXGI/PDH LUID 映射 `0x00000000_0x0001603c` 的物理 0、3D 引擎 0。原生 WebView2 154：1040×740、DPR 2、系统显示刷新率 120Hz；普通输入 2 条/秒、密集输入 20 条/秒，合成快照保持 100 条，生产轮询机制不变。每阶段 2.5 秒预热 + 16 秒采样，剔除计数器首 2 秒/末 1 秒，每组 10–11 个有效样本；所有有效主界面样本均由 OS 确認测试进程在前台，页面活动状态一致。

| 主界面场景 | 第一轮 3D 占用中位数 | 第二轮 | 备注 |
| --- | ---: | ---: | --- |
| 可见前台空闲 | 1.376% | 1.008% | 原绘制 3,306 次→0，均保留动画 |
| 普通合成弹幕 | 2.515% | 2.159% | 16 秒渲染线程 TaskDuration 1,460→1,361 ms |
| 密集合成弹幕 | 1.815% | 1.386% | 16 秒 TaskDuration 1,463→1,341 ms |
| 密集短复核 | 1.770% | 1.410% | 逆序运行，8 秒预热 + 16 秒采样 |

主界面短样本专用显存分别为 97.41→86.35、115.18→105.93、115.47→102.78 MiB；这是本机短测分配状态，不是长期显存承诺。进程树 CPU 用“单个逻辑核百分比”单独记录；密集首轮为 26.37→30.34，逆序复核为 32.85→30.85，未形成稳定的整体 CPU 降幅。3D 计数器是引擎忙碌占比，TaskDuration 是渲染线程时间，均不是 GPU 单帧耗时或游戏 FPS。

OBS 32.2.2 / CEF Chromium 127：独立便携副本、1920×1080、60 fps，仅合成本地 SSE 预览。空闲/普通/密集/SC 各 16 秒，隐藏/恢复各 8 秒，均有 2.5 秒预热。SC 可见阶段布局 539→7 次、布局时间 32.3→2.4 ms，恢复阶段布局 271→8 次；可见回调保持约 60 fps，所有阶段 OBS 渲染丢帧增量为 0。SC CEF 3D 中位数 1.122→1.107%，OBS 主进程约 0.65%，差值很小，不宣称整体 OBS GPU 明显下降。原生主窗口真实最小化与恢复使用同一 Tauri HWND，IsIconic true→false；独立 OBS 三个 16 秒阶段均为 960 次回调，最小化期间新弹幕到达并显示，没有推流或录制。

测量纠偏：Process.MainWindowHandle 在最小化后可能变为隐藏的 Tao Thread Event Target；SetForegroundWindow 也不一定把输入焦点交给实际主窗口。测试现在枚举本次进程的 Tauri Window，保存/比较 HWND 与进程出生时间，并验证输入焦点。此前 UI inactive=true 的低 GPU 数据及早期窗口探针不作为性能/冻结缺陷证据。没有因此修改生产焦点代码；第一轮的原生恢复证据由本轮稳定 HWND 检查补充。最初反光试验使用无限延伸条纹，边缘与原图不一致，已撤销，最终采用两块原高度纹理；`reflection-trial-rejected.css` 和 `native-reflection-trial` 不是最终版本。

最终检查：fmt、clippy workspace/all-targets/-D warnings、桌面 Rust 196 通过/4 忽略、UI Node 172 通过、湖面 UI 20 通过、叠加层 18 通过、真实 HWND 五阶段和原生→OBS 生命周期通过。4 项忽略仍为物理音频、真实 dots、真实 GPT-SoVITS、已发布 GitHub 版本检查；没有把它们算作通过。本轮未重跑无修改的 engine 全套或未受改动的重连专项。生产候选已去掉调试参数，独立数据目录启动/WM_CLOSE 退出通过，拥有的子进程全部退出。没有运行游戏、实播/录制、麦克风、真实付费服务、低端硬件或长期显存浸泡，没有改动用户 OBS 配置或现有安装/发行包。

候选 EXE SHA256 `2353dbe5403faf773fb844108cd865f41f8289c25e2357c0dd1f6be7cf4d457c`；ZIP SHA256 `5c3a7b91667ef3c203a688e54563cf38ba2636b433dfafa9b36d01f558c23704`。候选、完整源码、相对本轮基线补丁、统计和证据在 `target/gpu-round2-20261010/deliverables/`。Git index 原始摘要 `544fce1a51bd564467423c5fa3b29e28b8823b4ac4c428923c36183e17dbadbe` 保持；回填前再次核对完整工作区基线，保护其他未提交修改。

Library 上传阻塞：已按 Library 技能为第一轮 ZIP 与 HTML 报告做同一批上传。沙箱请求在 tools/list DNS 失败；授权联网重试到达服务但辅助程序返回 `Library prepare_uploads is not available`。没有创建任何 library_file_id 或 version，也没有可保留的 Library 身份元数据。原第一轮 ZIP 和报告仍在本地，不能把本地链接说成已上传附件；第二轮交付同样明确标为本地文件。

最小人工验收：从候选包使用独立离线启动器查看深浅色、水面运动、前后台/最小化恢复；由用户在自己的固定游戏场景中比较 OBS 预览/帧时间与显存，检查 SC 进度与主窗口隐藏时独立叠加层。真实服务、硬件和直播操作仍需按用户选择实际验收。


## 2026-10-10 0.3.2 渲染与商店权限小更新

- 用户明确授权修复后发布 GitHub 与 Microsoft Store。在远端 `7a782be01e72e7881da535d9065814f70aa82393` 的独立副本工作，只移入两轮渲染修复、必要测试和版本/权限说明；原工作区 198 个文件及 Git index 先备份，未 reset 或覆盖其他未提交内容。
- 官方报告 `7b667596-99b5-4b4e-ad00-61168ed4db28` 于 2026-10-09 拒绝 Submission 3 的 `unvirtualizedResources`（10.6.3）。直接读取旧 CI 1.3.0.0 的实际 MSIX 清单并校验条目 CRC，仅有 `runFullTrust`；1.3.1.0 包新增能力及虚拟化排除，源于 10 月 6 日配置持久化修复，并非本次 GPU 优化。现已移除该能力、Win10 全局关闭声明和 Win11 排除声明，保留产品身份、CurePrism 显示名和 runFullTrust。不再申请该受限能力，不再承诺商店/便携版共用物理数据或卸载后保留配置；此前相关说明以本节为准。
- 运行时仍使用稳定的 Windows Known Folder 逻辑路径，未加入自动迁移、旧数据库覆盖或凭据导入。新增禁止虚拟化 opt-out 的清单回归在旧代码上失败，修复后通过。增强跨进程持久化回归，另从 `51404fd68c87dedda15e884f46204376c4031ebc` 的 0.3.0 源码构建仅带测试探针的历史版本：旧生产 IPC 写入独立测试库，新生产 IPC 连续重开，别名、预设、用户绑定、托管素材字节、GPT-SoVITS/dots 原始参考路径及 dots 缓存标记保留。未触碰日常数据、账号或真实外部服务。
- 原生后台活动依据真实前台窗口；叠加层等待到期/队列切换期间以 deadline timer 代替持续 RAF，并跳过未改变的 SC 进度写入。水面反光改为原高度纹理块平移，SC 实色进度使用 scaleX，保持美术、布局、动画节奏、分辨率和硬件加速。两轮隔离原生/OBS 预览和视觉对照证据留在本地 target/gpu-20261010 与 target/gpu-round2-20261010；短测不代表游戏 FPS、低配硬件或长期显存保证。没有实播或录制。
- 本发布副本已通过 fmt、clippy workspace/all-targets/-D warnings、Rust 全工作区 481 通过/10 显式忽略、Node 172、Python 28、湖面浏览器 20、叠加层浏览器 18；跨 0.3.0→0.3.2 隔离数据探针通过。日志位于 target/release-20261010。
- 尚未验收：同 PFN 的真实签名 MSIX 升级/卸载/重装、商店签名安装与 SAC、真实服务和物理音频。本机开发者模式关闭、Windows Sandbox 不可用、查询未找到产品测试实例；没有为测试启用安全例外、安装证书、卸载应用或自动搬导凭据。隔离 --data-dir 测试不能冒充默认路径的 OS 虚拟化验收。
- 应用版本 0.3.2 对应商店包 1.3.2.0。对应提交的 CI、干净二进制/完整源码配对、实际 MSIX 清单与提交回执在发布流程中分别核实；本记录不预先宣称已上架，提交后不定期轮询认证。

Library 状态纠正：第二轮 ZIP 与 HTML 已经成功保存至 Library，版本均为 0；Windows xattr 辅助程序不受支持，完整身份保存在本地回执及 sidecar。此前的上传阻塞描述是历史状态，不再代表当前结果。


### 2026-10-10 0.3.2 发布门槛与自动审批阻塞

- 独立发布提交 `1ae27e52e62978acbf5438786a227ec4660e9d09` 已推送至远端 main；精确提交 CI [38049650293](https://github.com/Ghou133/DanmakuVoice/actions/runs/38049650293) 全部成功，包含 FFmpeg 源码校验、fmt、Clippy、完整离线回归、发行包/源码配对、空 Cargo 缓存离线重建和 MSIX 打包。实际结果保存在 `target/release-20261010/ci-final.json`。
- 本地实际 MSIX 1.3.2.0 只有 `runFullTrust`，无文件系统/注册表虚拟化退出声明；应用身份保持，CurePrism 显示名保持。MakeAppx 验证、包内 EXE 与便携 EXE 配对、源码匹配和 CRC 均通过；不是 Store 签名后的 OS 升级验收。
- GitHub `v0.3.2`（发行 ID 408919600）和 `store-v1.3.2.0`（408920153）附件已逐项验证哈希，仍为草稿。公开发行调用被自动审批在执行前拒绝，理由是当前可信上下文只有最初的禁止发布指令、未看到后续发布授权。上下文摘要记录了后续授权，但 Personal Context 检索不可用；已请求将授权补入当前上下文，没有绕过拒绝。
- Store 草稿 `1152921505702060881` 仍为旧 1.3.1.0：本轮尚未上传 1.3.2.0、保存新说明或重新提交。新包、两种语言更新说明、认证备注、带精确提交/版本/哈希门槛的发布脚本均已准备在 `target/release-20261010/`。正式提交后应记录回执并停止轮询认证。
- 原工作区的 Git HEAD 与 index 未改；全部发布修复回填后仅追加本记录。真实签名包同 PFN 升级/卸载重装、SAC、实播、真实付费云服务与音频硬件仍未验收。


### 2026-10-10 GitHub 0.3.2 已正式发行

- 主对话逐字授权及当前用户“继续公开发行并提交商店”已补入上下文。仅重试一次先前被拒的同一公开发行调用，本次成功；此前自动审批阻塞现已解除。
- 已公开 [v0.3.2](https://github.com/Ghou133/DanmakuVoice/releases/tag/v0.3.2) 并设为 Latest；[store-v1.3.2.0 对应完整源码](https://github.com/Ghou133/DanmakuVoice/releases/tag/store-v1.3.2.0) 保持非 Latest。两个标签均为 `1ae27e52e62978acbf5438786a227ec4660e9d09`，远端附件大小与 SHA256 对齐本地产物。
- 商店新包已通过本地实际清单复核（仅 runFullTrust，无被拒能力和虚拟化退出声明），已上传草稿并由页面识别为 1.3.2.0；此时仍在服务端包分析阶段，尚未保存替换或提交审核。后续提交回执另行追加。


### 2026-10-10 Microsoft Store 1.3.2.0 重新提交已受理

- Microsoft Store 产品 `9P4DFD8HGN03` 的 Submission 3（`1152921505702060881`）已重新提交一次。直接回执时间 `2026-10-10T12:51:07.9706909Z`，页面显示 **Update in certification / Product update: In certification**。这表示已进入认证，不代表认证通过或新版本已上架。取得回执后停止查看认证状态，未创建周期性监测，等待微软邮件。
- 新包上传完成后，原标签的“Analyzing package”显示停滞；保留原上传并在独立标签重新加载草稿，服务器返回新包验证完成、Save 可用。正常保存后再次加载，确认仅保留 `1.3.2.0`、旧 `1.3.1.0` 已移除、被拒权限警告消失；提交选项中的 `unvirtualizedResources` 申请也消失。没有取消任何认证或其他提交。
- 中英文商店页各仅更新 `releaseNotes`，服务器读回确认各 19 个其他文本字段保持原值、7 张截图保留。认证备注完整读回匹配，包含移除能力及配套退出声明、版本/精确提交和已公开对应源码；没有提供凭据。原“认证通过后自动发布”选项保持选中，价格、市场、属性与年龄分级未变更。
- 正式发行 [v0.3.2](https://github.com/Ghou133/DanmakuVoice/releases/tag/v0.3.2) 为 Latest；[商店 1.3.2.0 完整源码](https://github.com/Ghou133/DanmakuVoice/releases/tag/store-v1.3.2.0) 已公开。两者对应 `1ae27e52e62978acbf5438786a227ec4660e9d09`，精确提交 [CI 38049650293](https://github.com/Ghou133/DanmakuVoice/actions/runs/38049650293) 成功。上传 MSIX SHA256：`9c980053205dda59f53e8f493c36a8fec316ea9ac8058982038d7f080b7f63cd`。
- 完整回执、字段保护验证、包清单/源码配对和本地测试证据位于 `target/release-20261010/`；主回执是 `store-submitted-receipt.json`。原 Git index SHA256 `544fce1a51bd564467423c5fa3b29e28b8823b4ac4c428923c36183e17dbadbe` 保持，根工作区原 HEAD 不变，未 reset/checkout 覆盖用户内容，既有发行包与个人配置未改。
- 未做真实同 PFN 签名商店包升级/卸载重装、SAC、实播、付费云服务和音频硬件验收。当前执行环境没有可用的同身份测试安装，开发者模式关闭且 Windows Sandbox 不可用；没有安装证书、调整安全设置或卸载用户应用来绕过这些限制。0.3.0→0.3.2 的隔离真实 IPC 数据兼容回归仅验证应用读写，不能代替 OS 虚拟化路径下的签名升级验收。
- 最小后续人工验收：收到微软通过并可更新的通知后，在既有商店安装上正常更新，核对预设/用户绑定、已管理素材与外部参考音频路径；本轮不建议用卸载重装代替升级验收。


## 2026-10-14 仓库维护与全面审查

用户要求审查并维护项目，为后续开发做准备。本轮未提交、推送或发布；未操作真实账号、OBS、TTS 服务或音频设备。日志位于 `target/maintenance-20261014/`（基线）与 `target/maintenance-20261014/after-fixes/`（修复后）。

### Git 基线对齐

- 发现本地 `main`（`8568e13`，0.2.3 旧历史）与 `origin/main`（`1ae27e5`，已发布 0.3.2）**没有共同祖先**。此前各轮均在隔离副本中发布，本地分支从未跟进，导致 `git status` 显示 102 个“改动”，实际不可 pull/push。
- 用临时 index 比较确认：工作区内容等于 `origin/main`，仅多出本地 `AGENTS.md`（按约定不公开）和本文件的 6 个本地追加章节（0.3.1/0.3.2 回执与两轮 GPU 记录）。原 index 与旧 HEAD 一致，无已暂存内容。
- 已建备份分支 `backup/local-main-pre-realign-20261014` → `8568e13`，随后 `git reset --mixed origin/main` 并设置上游；工作区文件未改动。现在 `git status` 仅为 `M PROGRESS.md`、`?? AGENTS.md`。如需撤销：`git reset --mixed backup/local-main-pre-realign-20261014`。
- 未清理、留待用户决定：分支 `codex/github-sync-20261003`（`a407b78`，已含于 origin/main）、无对应远端配置的陈旧引用 `refs/remotes/github/main`、工作树 `target/github-sync-20261007/workspace`（分支 `codex/review-sync-20261007`，`7a782be` 为 origin/main 祖先，无未提交改动）。约 20 个工作区文件仍为 CRLF，按 `.gitattributes` 提交时会转为 LF，不影响内容。
- 磁盘：`target/` 约 119 GB（`debug` 72 GB、`audit-20261007` 17 GB、`release` 14 GB、`gpu-20261010` 12 GB），`dist/` 约 20 GB；均为本地证据或构建缓存，未删除。

### 基线回归（修复前）

fmt、clippy（`--offline --locked --workspace --all-targets -D warnings`）通过；Rust **481 通过／0 失败／10 忽略**（与此前记录一致）；Node **172/172**；Python **28 项，3 项跳过**（本机未安装 PowerShell 7，CI 上执行）。

### 审查方式

按模块并行只读审查约 6 万行：直播接收与协议、音频/TTS 管线、存储与迁移、开播台/OBS/发送/房管、桌面宿主与叠加层、前端。每条结论由审查方读取完整调用链；下列“已修复”项由本轮亲自复核并补回归，其余为代码阅读结论，**未在线复现**。

### 本轮已修复（均有新增或扩展回归）

| 问题 | 修复 | 证据 |
| --- | --- | --- |
| 直播接收：事件通道满时（逐条准备慢于弹幕速率）读循环停在发送等待中，30 s 心跳不再发出，B 站约 70 s 后断开并丢消息 | 事件解析与投递拆分；投递等待期间继续按时发送心跳；本地等待时间不计入对端静默超时 | `bilibili::tests::heartbeat_continues_while_events_wait_for_channel_capacity`（暂停时钟）；临时去掉修复时该测试失败，恢复后通过。engine 仅为测试启用 tokio `test-util`，`Cargo.lock` 不变 |
| “清除全部数据”后叠加层令牌为空：界面地址带空令牌无法连接，旧 OBS 地址的令牌仍被服务端接受 | 清除后立即签发并保存新令牌、通知旧页面 reset | `clear_data_issues_new_overlay_token_and_revokes_previous_address` |
| “清除全部数据”遗留 `logs/{dots,gpt-sovits}-stderr-<uuid>.log`；中断的 FFmpeg 解出临时文件（带连字符 UUID）使 `cache/ffmpeg` 被保留 | 复用本地服务日志命名规则；临时文件匹配接受带/不带连字符的 UUID；近似名称仍保留 | 扩展 `clear_data_requires_confirmation_and_preserves_unrelated_files` |
| 一次音量保存失败后，静音按钮每次点击都重抛旧错误 | 失败时滑块已回退到已保存值，静音前丢弃该失败草稿 | `a failed volume save does not block later mute clicks` |
| GPT-SoVITS 模型文件名含 `$` 加反引号、`$&` 等时，`String.replace` 替换模式把表单前缀插入下拉选项，表单结构损坏 | 改用函数替换 | `GPT-SoVITS model names with replacement patterns stay literal in the editor` |

修复后：fmt、clippy 零警告；Rust **483 通过／0 失败／10 忽略**（desktop 197、engine 285、proxy 1）；Node **174/174**；Python 28（3 跳过同上）。10 项忽略与上文表格相同，仍未执行。

### 审查时的待办清单（当前状态见文末接续记录）

**P1**
1. **TTS 总超时截断长语音**：`playback.rs` 把连接超时封顶为 30 s（344/413/432/551），并作为 reqwest 总超时（`fish.rs:273`、`dots.rs:107`、`sovits.rs:171`）或豆包整体 `timeout`（`dobao.rs:341`）。响应体按播放速度被背压读取，约 30 s 以上的语音（长醒目留言、低语速、长试听）会中途失败；用户设置的 5–600 s 被静默封顶。建议：连接/首包截止 + 每次读取空闲超时。
2. **输出设备已断开仍发起付费合成**：`playback.rs` `execute` 不检查 `writer.disconnected()`；非默认设备不会自动恢复，排队与新事件持续消耗 Fish/豆包额度。现有测试 `output_device_failure_does_not_retry_at_default` 反而要求发出请求。
3. **命令进行中主界面停止刷新**：`helpers.mjs:250` 在有命令未完成时暂停快照轮询；开播等待 OBS 最长 45 s、发送/房管最长 30 s 期间弹幕与队列冻结。建议轮询带序号、丢弃早于命令完成的回复。
4. **登出后凭据残留在备份中**：`backups/*.sqlite3` 是整库副本（含 DPAPI 保护的 Cookie 与 API Key），登出/清除凭据只删活动库行，备份无保留上限（`storage.rs:544`、`767`）。
5. **发送/房管的 30 s 总时限包含最终 POST**：`desktop/src/chat_send.rs:186`、`moderation.rs:202`。慢网下 POST 已送达却判超时，用户重试造成重复发送或重复操作。
6. **永久性房间错误无限重连**：房间不存在等 API 错误被当作网络中断（`bilibili.rs:956`、`862`），界面一直显示“正在重连”。

**P2**
7. 切换音频输出设备无确认即停止并清空队列：确认分支在自动保存路径下不可达（`app.js:2135`、`4729`、`4879`），对应测试覆盖的是不可达路径。
8. 本程序发起开播时以本地时钟作为本场开始，首次刷新取得 B 站 `live_time` 后本场统计被重置（`broadcast_sessions.rs:113`、`276`）。
9. 只有本次点击启动 OBS 时才等待就绪；人脸验证后“继续开播”或刚手动打开 OBS 时推流配置失败（`desktop/src/broadcast.rs:301`、`416`）。
10. 房管状态检查全有或全无，单次打开卡片最多约 300 个顺序请求（`engine/src/moderation.rs:188`、`217`）。
11. 豆包：用旧 Cookie 排队的任务在重新登录后再次触发进程级暂停（`dobao.rs:237`、`540`）。
12. 观众列表“加载更多”的页在约 28 s 后定时刷新时被清空（`audience.rs:264`）。
13. 旧配置预览直接访问 UNC/设备路径（`legacy.rs:700`），预览他人分享的 config.json 可能发起 SMB 连接。
14. 扫码登录的若干错误返回未复位 `qr_busy`，扫码卡片停住（`app.rs` 2085 起）。
15. 停止本地 TTS 服务时在全局 `Controller` 锁内同步等待进程树退出（最长约 4 s），其间所有命令与叠加层 tick 阻塞（`local_service.rs:125`、`154`）。
16. 叠加层令牌重置后，已建立的 SSE 流在订阅竞态或 `Lagged` 跳过 reset 帧时不断开（`overlay.rs:608`、`768`）。
17. 诊断日志轮转失败后日志保持关闭，且每次重试挤掉一份旧日志（`diagnostics.rs:106`）。

**P3／需确认产品意图**
- 上舰 `GUARD_BUY` 价格固定为 0，模板 `{price}` 恒为 0（`bilibili.rs:1603`）；修复会让历史列表显示上舰金额。
- 纯表情弹幕：直播路径的过滤结果与解析器测试断言不一致（`received_emotes.rs:100` 对 `bilibili.rs` 中 dm_type 0 测试）。
- 下播无条件停止 OBS 任意推流，且先于 B 站会话校验（BROADCAST.md 记为现行设计，与开播时“不打扰已有推流”不对称）。
- 远程 OBS 未设密码时推流码经明文 WebSocket 发送，与 BROADCAST.md“只经本机”描述不符。
- WSS 不走系统代理而 HTTP 走；未获取 buvid3、鉴权包使用随机 buvid，可能与 2026-10-05 记录的 `-352` 相关（未在线验证）。
- `capabilities/main.json` 的 `core:default` 范围大于界面所需（纵深防御）。
- 四声道设备上语音可能只从左后声道输出（FFmpeg 默认 4.0 布局，未实测）。
- 存储：`save_rules` 不校验音效素材存在；手写 SAVEPOINT 失败路径可能残留事务；两实例同时启动时 schema 升级可能失败；预览未应用规则长度上限导致导入整体失败；单个音效不可读使整个预览失败；Fish `Voices` 无数量上限且导入为二次方；替换素材后的旧文件永不回收。
- 桌面：WebView 数据先于应用层预检清除（`main.rs:279`）；叠加层重放边界用墙钟时间；下播 `obs::stop` 无总时限；OBS 启动非单飞且部分在全局锁内；后端未强制开播台开关；`LiveController::stop` 与已在途提交的窄窗口竞态。
- 前端：别名保存持续失败时抽屉无法关闭；发送后输入框失焦；音色芯片快速双击丢失第二次选择；过期轮询短暂回退运行状态；历史弹窗阅读位置漂移；聊天长度 UTF-16 与码点混用；湖面时钟定时器在非主界面继续运行。
- 文档：`UI-IPC.md` 缺 `external.open` 的 `bili_broadcast_room`、`live.save` 的 `gift_merge`、`bili.use_account`。

### 可维护性热点（后续开发参考）

- 超大文件：`app.js` 5.1k 行（约 150 个模块级可变状态，`handleAction` 约 550 行）、`app.rs` 4.0k、`storage.rs` 3.6k、`playback.rs` 2.7k、`bilibili.rs` 2.7k、`desktop/src/broadcast.rs` 2.1k。
- 单个 `std::Mutex<Controller>`（约 60 字段）同时守护 SQLite、进程、文件与 WinRT 调用，任一慢操作拖住全部命令。
- 约十个手写代次计数器；busy 标志部分用 Drop guard、部分手动复位（P2-14 的根源）。字符串动作名需在 `main.rs`、`app.rs` 多处、`error_codes`、`UI-IPC.md` 手工同步。
- 每条直播事件新开 SQLite 连接并解密凭据，每个任务新建 reqwest Client（无连接复用）；控制流依赖显示文案（`classify_readiness_error` 匹配“无法连接服务”）。
- 四种事务写法并存；三份 B 站请求构造与 `id()`／`api_ok` 重复实现；两套 OBS 测试假服务。
- 前端不可达代码：旧 feed 渲染器（`app.js` 约 1110–1390）、多个未渲染的动作、`handleForm` 中自动保存类型的分支、`styles.css` 旧选择器。`SpeechJob.generation` 未被读取，注释与实际的 job id 标记机制不符。

### 本轮边界

- 新修复均为离线单元/集成回归，未在真实直播间、真实 OBS、真实 TTS 或音频设备上验收；未重跑浏览器脚本、原生窗口与性能测试（本轮改动未触及布局、CSS 和叠加层页面）。
- 待办项来自代码阅读，未逐一复现；P1-1、P1-2 建议先补失败测试再修。

## 2026-10-14 旧分支与历史产物清理

- 按用户指出的 Claude `scratchpad/delete-old.sh` 及 `target-delete-list.txt` 执行相同删除范围。为核对绝对路径、禁止跨目录链接、阻止删除受 Git 跟踪的源码、检查运行进程和可靠保留固定输入，实际使用原生 PowerShell 等效脚本；原脚本与清单副本、删除计划、逐项结果和回执保存在 `.git/cleanup-20261014/`。
- **347 个删除目标成功，0 失败**；包含历史 `target/` 证据与交付目录、`dist/` 内容、改名的候选 EXE、`Claude outputs/`、已废弃的许可探针和两个 Python 缓存目录。清理前清单中的这些范围包含 1,742 个 EXE、1,770 个 PDB、82 个 ZIP 和 8 个 MSIX；数字包含历史测试及构建辅助程序，并非应用版本数量。磁盘可用空间在删除阶段增加 **52.712 GiB**，清单逻辑文件大小与实际释放空间因硬链接等因素不同。
- 原有历史章节保留，但其中本次删除的旧证据、候选包及源码快照路径不再可用；原先记录的通过/失败及验收边界没有被改写为新的验证结果。`target/debug`、Cargo `target/release` 输出、`target/tmp`、今天的 `target/maintenance-20261014` 日志保留。
- `target/persistence-chat-fix/lake-parity/actual-measurements.json` 已按原路径恢复，SHA-256 不变；其余同目录旧内容删除。`E:\AITTS\DanmakuVoice-release\danmakuvoice.exe`（文件版本 0.3.2，SHA-256 `f3b39a62a744b18e06432f6bd6517cb58432e1be072c09a6bada25741df1b052`）及根目录 ZIP 保留；共 **19 个受保护文件**逐项核对 SHA-256 通过。未清理独立的 `DanmakuVoice-release` 仓库内部产物。
- 旧主线备份分支 `backup/local-main-pre-realign-20261014` 转存为 `refs/archive/local-main-pre-realign-20261014`，仍指向 `8568e13d310a3312254e054a40934ffdf4a8b1eb`；完整恢复包 `.git/cleanup-20261014/local-main-pre-realign.bundle` 经 `git bundle verify` 和 bundle 引用核对通过后，才移除普通分支。此前回滚命令现在使用 `git reset --mixed refs/archive/local-main-pre-realign-20261014`。
- 6 个 Claude 工作树均含未合并提交，其中 3 个还有未提交修改，全部保留；不存在可直接移除的已合并旧工作树或失效登记。主分支 HEAD 保持 `b3ec4e8d259f2ea8433db6215555c916a85c4ae2`，仍领先 `origin/main` 两个提交。本次不提交、不推送、不发布；除本节清理记录外，没有更改受跟踪源码。
- 本次是文件与 Git 元数据维护，没有运行 fmt、clippy、应用回归或在线验收，也没有构建或提出发布声明。证据为删除结果、Git 引用/bundle 校验、受保护文件摘要和工作区差异核对。

## 2026-10-14 接续 Claude 中断的维护工作

用户要求完成 Claude 未完成的工作。本轮整合已有代码、补齐修复、执行回归并提交到本地 main；没有推送、发布、修改既有发行包或使用真实账号、付费 TTS、OBS 推流、物理音频设备。上面的审查清单是当时状态，本节为当前状态。

### 恢复和整合

- 6 个 Claude 工作树保留了 25 个已提交修复；其中 3 个工作树另有未提交修改。先将原始 HEAD、未提交二进制补丁及完整历史保全到 `.git/maintenance-recovery-20261014/`，再将这 3 份修改各自提交、将全部 6 条分支合并到 main，保留原始提交及来源。
- 合并中发现 `Unconfirmed` 与 `RoomNotFound` 都使用 `DV-B11`，将不存在的房间独立为 `DV-B12`，同步桌面状态、测试、英文文案和错误码文档。
- 补齐音频代理中只有失败测试、没有生产修复的设备断开检查；修正叠加层测试把 HTTP CSP 头中的 `data:` 当成 SSE 正文的断言；将只用于测试的 `token_matches` 限定到测试构建，满足严格 Clippy。
- 主要补修提交为 `5d8bd349bfcc3e06a21a52488f0bef6cd9662cb0`；最后按原始快照时间保留备份的提交为 `ebc68b3b49b9990d3258f31e0e8a8e7d72785372`。应用版本仍为 0.3.2，本轮是本地开发维护，不是新的发行版本。

### P1 / P2 当前状态

| 原编号 | 完成的修复与证据 |
| --- | --- |
| 1 长语音超时 | 四种 TTS 不再对整段流式音频设置总截止；HTTP 首音频截止及后续读取空闲超时不计入播放背压，豆包分开首音频和空闲截止。保留用户配置；旧配置迁移也按各服务真实范围保留超时。慢流、背压、无首包、停滞回归通过。 |
| 2 断开设备仍合成 | 任务选择服务前、激活输出时、每个播放片段前及合成失败回退前检查设备；失效设备不探测或请求所选/默认服务。三个断开设备回归通过。 |
| 3 命令期间界面冻结 | 命令进行时继续轮询；序号丢弃命令完成前或更新快照前发起的过期响应。前端单元及页面回归通过。 |
| 4 备份残留凭据 | 新快照先在内存去掉 protected_secrets 和连接凭据、压缩后写盘；退出登录、清除凭据、删除连接时清理旧的本应用快照。原子替换保留非秘密配置及原 schema；不跟随重定向路径；只管理固定格式 UUID 文件，最多保留 5 份。新/旧备份、原库保持、非应用文件保留回归通过。 |
| 5 写操作超时误报 | 30 秒截止只包前置核对；最终写请求等待不确定或确认无法读取时报告 DV-B11“结果未知”，不自动重试或声称未发送。发送和房管本地 HTTP 回归通过。 |
| 6 永久房间错误重连 | room_init 的 60004 进入 RoomNotFound 终止状态，停止重连并保留原因；其他数值 API 拒绝仍保留代码进行有界退避重连。本地 API/直播状态回归通过。 |
| 7 输出切换无确认 | 实际自动保存路径先确认停止播放和清空队列；取消还原选择，停止失败不提交设置。前端回归通过。 |
| 8 开播后统计清零 | 区分本地暂定开始时间与平台权威开始键，首次取得真实键时沿用本场数据。场次追踪回归通过。 |
| 9 已打开 OBS 未就绪 | 每次取得推流信息后都等待 WebSocket 就绪，包括手动启动及人脸验证后继续；45 秒总截止覆盖卡住的握手。延迟就绪及卡住握手回归通过。 |
| 10 房管列表全部失败 | 三种状态分别可为未知；单列表最多 30 页、8 秒预算，部分读取失败不抹掉其他状态，登录失效仍整体失败。状态及页数/时间边界回归通过。 |
| 11 豆包旧任务再次暂停 | 登录代次与暂停原因原子保存；旧凭据任务在等待闸门后拒绝发送，在途旧错误不能暂停新登录。手动恢复速率限制保留当前登录。闸门及旧错误回归通过。 |
| 12 观众翻页被清空 | 定时刷新保留已加载分页；切换房间仍重置。本地观众分页回归通过。 |
| 13 旧配置网络/设备路径 | 在文件 I/O 前拒绝 UNC、设备命名空间、映射网络盘、DOS 保留设备、流路径与重定向组件；仅检查本机文件。语法/设备/本机文件回归通过，未访问 SMB。 |
| 14 扫码卡片停住 | 用退出守卫释放 QR 忙状态，错误/取消不占住后续扫码。桌面失败路径回归通过。 |
| 15 服务停止锁住宿主 | 从 Controller 取出拥有的进程树，在全局锁外等待退出，停止服务期间其他命令仍能取得状态锁。进程树及控制器回归通过。 |
| 16 SSE 漏掉令牌重置 | 令牌及代次一起核对，订阅前撤销返回 403，已建立流在代次变化或 lagged 时结束。撤销与满通道回归通过。 |
| 17 日志轮转失效 | 先暂存源文件再提升归档，失败回滚并重新打开 current；被锁住的 current 不移走旧日志。Windows 拒绝删除共享的真实文件回归通过。 |

其他完成项：上舰单价/数量解析；独立表情语义与真实过滤链一致；直播启动条件复用及停止/在途提交的闸门顺序；SQLite 保存点回滚和多实例建库/升级；拒绝保存不存在的音效素材；旧规则长度、音色数量及单项音效不可读预览处理；新连接的 Fish 导入不再反复扫描全部已导入预设；别名失败时允许关闭、发送后恢复焦点、音色芯片串行保存、历史阅读位置、UTF-16 长度和湖面时钟停止；移除未使用的 generation、排队音频标记、Fish 整体缓冲和应用内备份恢复；清理 WebView 前先执行应用层预检；Rust 强制开播台开关（丢弃凭据例外）；Tauri 权限只保留事件订阅和实际窗口/对话框操作；IPC 和隐私文档同步。

### 最终验证

- 日志统一在 `target/maintenance-20261014/`。`cargo fmt --all -- --check`、`cargo clippy --offline --locked --workspace --all-targets -- -D warnings` 通过；完整工作区回归通过。路径防护和宿主收尾分别跑完整 engine/desktop；最后调整备份保留顺序后，再跑完整工作区确认最终代码。
- Rust 共 **525 通过、0 失败、10 忽略**：desktop 207、engine 317、代理集成 1。最终精确代码的日志为 `final-exact-rust.log`，此前完整整合基线是 `final-rust.log`。测试明确使用本项目嵌入的真实 FFmpeg；10 个忽略仍是原来的在线/账号/音频/显式 helper 项，没有把它们算作通过。
- Node **184/184**，JavaScript 语法通过；Python **28/28**，本次没有跳过。日志是 `final-node.log`、`final-python.log`。
- headless Edge 实际页面：湖面 **20**、别名/表情 **12**、叠加层 **18** 项通过。测试专用虚构 IPC/回环源均只在测试内，外部网络阻断；不是原生窗口或真实 OBS 的在线验收。
- 别名浏览器首轮被本机 Kaspersky 注入的 3 个脚本请求干扰，失败日志保存在 `browser-emotes-alias.failed-injection.log`。确认项目源文件没有该地址后，测试匹配生产 CSP，并把该明确的宿主注入请求仍然中止、单独记在 result.json；应用自己的意外外部请求仍使测试失败，未更改安全软件设置。
- 最终源码 `cargo build --offline --locked -p danmakuvoice` 通过。新 debug EXE 使用独立离线数据目录启动真实 Tauri/WebView2，通过实际标题栏“关闭”按钮正常退出；退出码 0、原 HWND 消失、所属 WebView2 子进程全部结束。最终回执在 `native-window-final-v3/results.json`；这不验证最小化恢复、游戏 GPU、推流或真实 TTS/音频。
- 初次整合的失败结果保留，包括未同步的错误码断言、旧测试允许缺失音效/30 秒迁移上限、严格 Clippy 的未收尾项；最终通过结果没有用这些历史失败冒充在线证据。

### 合并后清理和保留边界

- 每个 Claude 工作树在移除前再次核对无改动、分支是 main 祖先、绝对路径属于 `.claude/worktrees` 且没有重定向或该路径正在运行的可执行文件。移除前的整合版本在经 `git bundle verify` 验证的 `.git/maintenance-recovery-20261014/claude-integrated.bundle`；最终维护版本及本节记录另存为同目录的 `maintenance-final.bundle` 并验证。
- **6 个已合并工作树和 6 个普通临时分支已移除，额外释放约 26.554 GiB**；原始分支 HEAD 同时保留为 `refs/archive/claude-maintenance-20261014/agent-*`，全部源码提交也仍可从 main 历史访问。原始补丁、前后 bundle、逐项清理回执在 `.git/maintenance-recovery-20261014/`。只移除这些工作树内可再生成的构建缓存及 schema，不删除主工作区缓存、今天的失败/通过证据或独立 release 仓库。
- 仍需单独决策或实测的 P3 项：下播停止既有 OBS 推流的产品策略、远程 OBS 无密码/明文 WebSocket 策略、WSS 代理与 buvid 的真实平台协议、四声道设备布局、墙钟回拨时的叠加层重放边界、OBS 启动进一步单飞/锁粒度，以及兼顾已排队任务和保留备份的素材回收。现有代码明确保留旧素材供冻结播放计划和备份使用，未将其当作可以直接删除的垃圾。
- 架构热点不是本轮验收目标：大文件拆分、控制器总体锁粒度、连接复用及代次机制统一留给后续开发。真实账号/直播间、实际 OBS 写入/推流、付费合成、物理音频、签名商店升级与长期性能仍未验收；无需凭据的离线测试不能代替这些验收。

## 2026-10-14 光脊叠加层重做与设置页美化

按用户反馈：光脊为长时间冷场保留历史弹幕的做法“不够好看”，屏上应少一条、呈现三条；主界面与设置页希望更好看。

- **光脊**（`crates/desktop/overlay/overlay.html`）：屏上最多 3 条（含聚光，聚光读完缩成第一条小行）；一体卡仍为 4 条小行，按停留时间消失。竖线改为 1.5 px 发光细线，空闲时有一束慢光沿线流下（仅 CSS transform/opacity）；新弹幕的光点落到新头像并弹出头像。小行改为衬线字、浅色光圈头像，名字后显示英文相对时间（随刊头时钟 10 秒更新，无新增帧循环）。45 秒无新弹幕且无朗读时进入“静息”，列表与竖线变淡、流光放慢，新内容立即唤醒。暗角改为偏向竖线一侧的柔和椭圆。服务端回放缓存（12 条）不变，Rust 未改。
- **设置页**（`styles.css` 末尾独立一段）：夜间深靛夜空 / 日间晨雾渐变、浅玻璃卡片与顶部高光、分区依次上浮（遵守减少动态效果）、主题色块改为小湖景；OBS 设置页预览同步为 3 条新光脊样式（`app.js` 预览多一行，`i18n-en.mjs` 补译文）。
- **主界面水月场景未改动**：离线截图确认它与用户提供的 `Lake.dc.html` 原稿一致，且受逐项一致性测试约束；是否要偏离原稿需用户决定。
- 验证（本机离线）：Node **184/184**；`cargo test -p danmakuvoice overlay` **33 通过**。新光脊、设置页通过本轮临时虚构 IPC/SSE 预览服务器加 headless Edge（CDP）截图检查，覆盖朗读进度、3 条上限、45 秒静息、右侧镜像、深/亮背景及日夜主题；截图和预览脚本在 `target/ui-polish-20261014/`。
- `scripts/test-overlay-retention.cjs` 已改为 3 条上限、相对时间、静息断言，并把 CSS/DOM 摘要重新固定为本次设计；本机没有 playwright，**这个浏览器测试和其他 playwright UI 脚本本轮都没有运行**。没有运行 fmt/clippy/全量回归（Rust 无改动），也没有在真实 OBS、原生 WebView2 窗口或真实直播间中验收。未提交、未推送。
- 追加（同日，用户反馈“看不到实际动效、希望有弹幕就往下运动”）：朗读中的一条保持在最上方，朗读期间新到的弹幕插在它下面（原来会插到它上方，把正在读的大字挤下去）；各行下移改为相隔 70 ms 的依次级联，新行从上方落入并与竖线光点同步，最旧一行向下沉出。实测相对时间与名字同行，行高 52/48/48 设计像素，原版同条件为 55/49/49，未增加占用。新增 `scripts/build-overlay-demo.cjs`（模板 `scripts/overlay-demo.template.html`）：把真实 overlay.html 原样放进 iframe，只替换事件来源为场景按钮，静息时间缩短为 10 秒，字体用 Google Fonts 的 Noto Serif SC；仅开发演示，不进产品。生成页已发布为私有 Artifact。Node 184/184、`cargo test -p danmakuvoice overlay` 33 通过；retention 浏览器测试新增“朗读中到达的弹幕在其下方”断言并重新固定摘要，仍因缺少 playwright 未运行。另修正本轮 Python 编辑把 7 个文件写成 CRLF 的问题，已全部恢复 LF。
- 再追加（同日，用户反馈“多条弹幕会混乱”，并说明想要“像进度条一样一直往前走”的线性引导）：光脊改为进度条式时间线，详见 `docs/UI-DESIGN.md`。要点：时间从上到下、新行接在线末端；暗轨道加亮填充和发光头部，朗读时头部在两位说话人的头像之间移动，排队的行变灰直到被读到；第 4 条到来时最上面一条上移淡出。混乱的原因是 0.3 秒一条的节奏下多段 FLIP、进场、退场动画互相叠加且旧动画没有取消，现改为光脊 0.7 秒一条、待显示普通弹幕最多 3 条、FLIP 先取消旧动画再按当前位置起步、离场行立即脱离文档流。排队超过 30 秒未读的行不再挡住光条（防止跳过或失败的任务卡住进度）。运行中切换样式会按目标样式重排。一体卡行为未变。验证：Node 184/184；`cargo test -p danmakuvoice overlay` 33 通过；headless Edge 对演示页逐帧截图检查三人接连发言、刷屏、右下角亮背景、一体卡和静息。retention 浏览器测试已改为时间顺序、0.7 秒节奏并重新固定摘要，仍因缺少 playwright 未运行。演示 Artifact 已更新到第 2 版。未提交、未推送。
- 第三次追加（同日，用户反馈演示页“刷屏”场景混乱不可用）：逐帧状态记录确认三处问题：单一光条头部在显示弹幕越过排队弹幕后又随朗读回退；显示弹幕排在朗读之后长期变灰、未点亮就被挤出；每条显示弹幕都抢聚光导致大小反复跳。改为分段进度条（每行拥有头像下方到下一位头像的一段，显示即亮、朗读随声音填满、排队保持暗，只会变亮不会回退，段落随行一起移动）；显示弹幕仅在无排队且聚光静止 2.5 秒后才成为聚光；超过 3 条时移走最旧行（朗读中或待读的聚光除外）；聚光行不再同时带 recent。retention 测试相应放宽刷屏期间的聚光断言并重新固定摘要（仍未运行，缺少 playwright）。Node 184/184、`cargo test -p danmakuvoice overlay` 33 通过；演示 Artifact 更新到第 3 版。未提交、未推送。
- 第四次追加（同日，用户反馈连点“来一条弹幕”时聚光仍无逻辑、刷屏仍不可用，并同意“屏上慢慢显示”）：光脊去掉全部聚光逻辑，改为三条简单规则：严格按序排队（1.2 秒一条，显示用积压上限 20），大小只由位置决定（最新大、上一条中、最早小），朗读只改变光照（光环、文字点亮、线段填满，行不移动不变大小）。朗读开始时仍在队列中的弹幕连同之前的弹幕立即上屏。一体卡恢复到本轮之前的原逻辑（撤回之前给一体卡加的“插在朗读行下方”）。验证：演示页实时不变量检查（连点 6 次“来一条弹幕”、三人接连发言、刷屏、连点 4 次“来一条并朗读”，548 次采样）——行数不超过 3、时间顺序、最大一行总是最新一行、reading 只在正在朗读的行、光脊无聚光——**0 违例**；逐帧截图确认连点时逐条落下。Node 184/184、`cargo test -p danmakuvoice overlay` 33 通过。retention 浏览器测试改写为新规则（含“刷屏 12 条全部出现过”断言）并重新固定摘要，仍因缺少 playwright 未运行。演示 Artifact 更新到第 4 版。未提交、未推送。
- 第五次追加（同日，用户反馈“三人接连发言”仍急促混乱、朗读后半段进度卡顿回退，要求“最下面一条完全显示完才显示下一条”并让进度条更精美可用）：
  - **进度回退的根因（生产问题，早于本轮重做）**：`crates/engine/src/audio.rs` 的输出环容量约 2 秒，`queued_ms` 在播放中基本恒定；旧的 `readingFraction` 每次 150 ms 上报都重算总长，当实际时长超过按字数的估算后，进度在每次上报时向后跳。改为：合成进行中把待播量当作稳定提前量、以字数估算为下限；环开始排空（待播量比峰值少 250 ms 以上且峰值不小于 1.2 秒）后剩余时间精确；显示值按 140 ms 时间常数平滑趋近且不回退。Rust 未改。
  - **严格轮流**：光脊最新一行在台上时其余排队；朗读行在朗读结束后下台，显示行停留 1.8–3.6 秒；10 秒未开始朗读的行放弃轮次；重复显示弹幕在入队时合并。仅当软件已开始朗读一条仍在排队的弹幕时它立即上台，其前面的显示弹幕被跳过，以保持声音与画面一致。
  - **进度条视觉**：最新一行的线更亮更宽并延伸到线末端的空心圆环（下一位头像落点），排队时圆环点亮并显示 +N；已完成线段柔和；等待朗读时线段为空、头部呼吸。
  - 演示页的模拟朗读改为与软件一致的上报方式（150 ms、合成快于实时、约 2 秒输出环）。
  - 验证：演示页实时检查 1638 次采样（连点 6 次“来一条弹幕”、三人接连发言、刷屏、连点 3 次“来一条并朗读”、重复弹幕）——不超过 3 行、时间顺序、最大一行为最新、同时最多一行在台上且为最新、reading 只在正在朗读的行、光脊无聚光——0 违例；朗读进度回退 **0 次**（修正前每次上报都会回退）。仅有的 2 次“台上未完就出现新行”都是声音已开始朗读排队弹幕的设计情形。Node 184/184、`cargo test -p danmakuvoice overlay` 33 通过。retention 浏览器测试改写为严格轮流并重新固定摘要，仍因缺少 playwright 未运行。演示 Artifact 更新到第 5 版。未提交、未推送。
- 实装与完整回归（同日，用户确认演示效果并要求实装）：演示页本身就由 `crates/desktop/overlay/overlay.html` 生成，叠加层改动已在项目源码中；本步补上设置页预览并完成全量检查和 release 构建。
  - 设置页 OBS 叠加层预览改为新光脊：旧在上、最新一行大且在末端、光条延伸到点亮的圆环并显示 +1；右侧位置镜像正确；一体卡预览不变。
  - 日志在 `target/ui-polish-20261014/`：`cargo fmt --all -- --check` 通过；`cargo clippy --offline --locked --workspace --all-targets -- -D warnings` 通过（零警告）。
  - Rust 全量：desktop **207 通过 / 0 失败 / 4 忽略**；engine 首次全量运行 **316 通过 / 1 失败**（`diagnostics::tests::rotation_is_bounded_and_only_uses_fixed_fields`，`files <= ROTATED_FILES + 1` 断言，见 `rust.log`）。engine 代码与 HEAD 一致、本轮未改；该用例单独运行 6/6 通过，engine 全量重跑 **317 通过 / 0 失败 / 3 忽略**（`engine-rerun.log`），代理集成 1 通过。判定为并行运行下的间歇失败，未在本轮修改 engine，已另行列为待办（查明轮转是否会残留临时文件）。合计 525 通过、10 忽略，首次运行的 1 次失败如实保留。
  - Node **184/184**；全部 scripts 及 UI 的 JS 语法检查通过。Python scripts **28 项运行、25 通过、3 跳过**（`test_measure_runtime` 需要 PowerShell 7，本机未安装 pwsh，与本轮改动无关），dots shim **3/3**。
  - `cargo build --release --offline --locked -p danmakuvoice` 成功（2 分 15 秒）；新 `target/release/danmakuvoice.exe` SHA-256 `3457481eab52731defd2cb66be1f52d6d143bfdfe847a6dc4427e02ca0badb95`，已确认内含新叠加层代码（替换了 10 月 6 日的旧构建 `e3bc4332…`）。
  - 未做：playwright 浏览器测试（本机未安装）、原生窗口启动、真实 OBS 浏览器来源、真实账号与真实 TTS 朗读下的验收；未打包发行版；未提交、未推送。


## 2026-10-14 太阳/月亮切换日夜与底栏声音控制条

用户反馈主界面点太阳/月亮和底栏声音入口打开的是同一个面板（声音列表、朗读开关、音量），功能重复；在四个方案中选择“点太阳/月亮切换日夜”，并要求优化底栏。原稿 README 写的是“右上角切换日夜 · 点月亮调声音”，这是用户授权的偏离。

- **太阳/月亮**（`lake-scene.mjs`、`app.js`、`lake.css`）：点击执行 `theme.toggle`，悬停提示 `入夜 · nightfall`／`黄昏 · dusk`（英文界面只显示英文词）。新主题仍按原稿 0.95 s 圆形扩散，圆心改为太阳/月亮；旧的那颗 0.5 s 下沉淡出，另一颗 0.42 s 后 0.8 s 升起。为此只在由太阳/月亮触发的那次过渡里给它设 `view-transition-name`，结束即清除，所以从设置页切换主题时它不会盖到设置弹窗上。主界面标题栏只保留设置；其他步骤（引导页）和设置页的日夜按钮保留。日间刊头改为“星期 evening”，夜间仍为“night”。减少动态效果时直接切换。
- **修正原有竞态**：`revealTheme` 原来立即返回，`preferences.save` 的快照可能在过渡截取旧画面之前就把主题改掉，扩散动画被跳过（标题栏按钮同样存在）。现在先等 `updateCallbackDone`（最多 300 ms）再保存。本轮预览中曾稳定复现，修正后逐帧确认扩散和日落月升可见。
- **底栏**：第一行改为声音控制条：声音名（朗读时均衡条跳动、关闭朗读时变暗）→ 打开只列声音预设的浮层；右侧朗读开关、静音按钮、0–100 主音量滑条（780 px 宽时隐藏数字）。控制条保持原稿声音行的位置和高度。浮层移到控制条上方、右边与底栏对齐，标题右侧加“管理声音”（进入设置），不再包含开关和音量。删除已无入口的 `volume.toggle`、`closeLakeSound`、`from-orb` 和残留的 `#lake-sound-panel` 样式。新增英文词条“朗读 → Read”。
- **测试**：`test-ui-lake.cjs` 改为断言标题栏只有设置、太阳/月亮的属性与提示、真实过渡（`::view-transition-old(lake-orb)` 出现且结束后名称清空）、设置页切换不命名太阳/月亮、控制条上的音量/静音/朗读开关、浮层里没有这些控件。`test-ui-lake-parity.cjs` 把这次的差异登记为批准例外：声音行只比较 x/y/高度，日间刊头只比较 x/y/高度且文字为 evening，主题扩散比较时序和关键帧（圆心归一化），另加太阳/月亮扩散与日落月升、浮层位于控制条上方两项门。
- **验证（本机离线）**：本机全局装有 Playwright（`npm root -g`，带 Chromium 1248），用 `NODE_PATH` 指向它、`DV_BROWSER_CHANNEL=chromium` 运行；没有 `pngjs`，用 scratchpad 里的转发模块复用 Playwright 自带的 PNG 编解码，没有往仓库或全局安装任何包。
  - Node **184/184**；`test-ui-lake` **20/20**（改动后两次）。
  - `test-ui-lake-parity` **2727/2765**：失败的 38 项全是各场景的 `path motion`。原因是 1ae27e5（0.3.2）把湖面光路动画移到 `.lake-reflection::before`，而比较器跳过伪元素；HEAD 上同样如此，与本轮无关，已另列待办。本轮相关门（声音行几何、主题扩散、太阳/月亮门、浮层位置、场景像素）全部通过。
  - 通过：chat-send 45、localization 8、broadcast 19、broadcast-focus 5、audience 14、lake-recovery 16、moderation 31、emotes-alias、spotlight-transition 7、settings-stability、obs-recovery 16。
  - 未通过且与本轮无关：`test-ui-viewer-layout`、`test-ui-serif-fonts`（16/17）只因 Kaspersky 向本地测试页注入 `*.kis.v2.scr.kaspersky-labs.com` 脚本而触发“禁止外部请求/请求错误”断言。`test-ui-received-personal-emotes` 在工作区失败于“overlay standalone sticker changed surrounding text”；在 HEAD 的临时 worktree 中这一项通过（只在末尾被 Kaspersky 请求拦下），所以是上一节未提交的光脊叠加层改动引入的回归，**当时尚未修复**（后续定位与修正见文末“光脊时间线下的个人表情测试回归”一节）。
  - 截图检查（临时虚构 IPC 预览服务器 + headless Chromium）：日夜各 1040×740、780×580、1600×900，声音浮层、关闭朗读、静音状态；日→夜、夜→日过渡逐帧冻结检查。
- 未做：Rust 无改动，未运行 fmt/clippy/Rust 全量；未在原生 WebView2 窗口、真实账号和真实朗读下验收；未提交、未推送。

## 2026-10-14 光脊时间线下的个人表情测试回归

- 现象：`scripts/test-ui-received-personal-emotes.cjs` 在工作区失败于 `overlay standalone sticker changed surrounding text`（实际 `直播普通[待办]`，期望空串），HEAD 上这一项通过。
- 定位：用同一组虚构事件（先一条混合行，再一条单独贴纸，`merge:false`）分别探测工作区和 HEAD 的 `overlay.html`（探测脚本 `target/spine-emotes-20261014/probe.cjs`）。两版贴纸行完全相同：`.lit` 文本为空，只有一个 `.sticker`；混合行在两版里也都保持 `直播普通[待办]`。**贴纸的渲染和保留没有回归**。唯一的差别是 DOM 顺序：HEAD 把新行 `prepend` 到第一行，重做后的光脊是时间线，新行 `append` 到末尾并成为 `.tip`；另外由于严格轮流，贴纸要等混合行停留约 3.6 秒才上屏（HEAD 约 0.6 秒）。测试用 `.item .lit` 的 `.first()` 和 `.item:first-child` 取“最新一行”，所以取到了更早的混合行。
- 没有改 `overlay.html`：`test-overlay-retention.cjs` 明确固定了时间顺序（`['观众2','观众3','观众4']`、最新行为 `.last()`/`pop()`），也固定了 CSS/DOM 摘要。把最新行改回 DOM 第一行，无论用 `prepend` 还是 `column-reverse`，都会破坏这次评审过的设计和这个测试。`overlay.html` 与本节开始前逐字节一致（SHA-256 `b6b70a89…6a05`）。
- 修正（只改测试）：overlay 部分改为把 `#list .item:not(.out)` 的最后一行当作最新行，覆盖混合行、贴纸、最长标记三处断言；新增断言：贴纸上屏后两行 `.lit` 依次为 `['直播普通[待办]', '']`，即贴纸自成最新一行，前一行未被改动。
- 验证（本机离线，全局 Playwright + Chromium，`NODE_PATH="$(npm root -g)"`、`DV_BROWSER_CHANNEL=chromium`；证据在 `target/spine-emotes-20261014/`）：
  - `test-overlay-retention.cjs` **18/18 通过**，CSS 摘要 `194a61b4…25ce` 与固定值一致。这是这个测试第一次实际运行（前几轮都因缺少 playwright 没有运行）。
  - `test-ui-received-personal-emotes.cjs` 修正前：12 项 check 通过，第 13 项失败（`emotes-before/`）。修正后：**15/15 项 check 全部通过**（含 3 项 overlay），页面 JS 错误为 0；随后的“unexpected external request”断言失败，原因是只有 Kaspersky 注入的 `gc.kis.v2.scr.kaspersky-labs.com/.../main.js`（`emotes-after/failure.json`），HEAD 上同样如此，属环境问题。
  - 诊断运行（`run-no-kaspersky.cjs` 在内存中把外部请求断言改为只忽略 `*.kis.v2.scr.kaspersky-labs.com`，仓库文件未改）：全部断言通过，包括夹具调用与生产资产摘要检查，并写出 `results.json`（`emotes-after-nokis/`）。这不能替代在没有 Kaspersky 注入的机器上的正式运行。
- 未做：Rust 无改动，未运行 fmt/clippy/Rust 全量和 Node 全量；未在原生 WebView2 窗口、真实 OBS 或真实直播间验收；未提交、未推送。
- 追加（同日，用户问还有哪些可以优化）：用临时预览服务器检查了排队、空房间、重连、登录失效、停止接收、无声音预设、英文和 780 px 长声音名等状态，发现两处实际缺口：画面上已有弹幕时，重连和停止接收在主界面完全看不出来（连接状态点在水月模式被设成 `display:none`，停止后也没有重新连接入口）；待读条数和跳过没有任何入口，尽管后端已有 `queue.skip/jump/clear`。另有左侧装饰涟漪正好套住 “earlier tonight →”，看起来像按钮边框。用户选择实施这三项，未选全局快捷键。
  - **连接状态**：天空已有弹幕且未连上（非登录失效）时，房间名后显示小圆点和 `liveConnectionView` 的状态文字，重连时金点闪烁；未运行时附“重新连接”（`live.toggle`），湖面波形降到 .12 不透明度。登录失效仍由原错误条提示。
  - **跳过与待读**：正在朗读时声音名旁显示“跳过”（780 px 宽只留图标）；有待读时显示金色“+N”，点开待读列表（与声音浮层同位置、同遮罩；最多 8 条，点一条立即朗读，标题右侧“清空”经确认）。清空确认按钮原来写着“确认停止”，改为“清空”。原来隐藏的 sr-only 待读按钮和 `#queue-sep` 移除。修正了按 Esc 关闭待读列表后遮罩残留挡住点击的问题（`closeQueuePanel` 现在会更新遮罩）。新增英文词条：跳过、清空、重新连接。
  - **涟漪**：ripple-one 从原稿 (300, 620) 移到 (470, 560)。“earlier tonight →”的纵向位置随历史条数在约 612–740 px 之间浮动，只往下挪不够（第一次挪到 y=700 时被测试抓到仍会套住）；改为横向离开，最大 240 px 宽的涟漪在 1040、780、1600 宽下都不覆盖它。
  - 验证：Node **184/184**；`test-ui-lake` **22/22**（新增待读/跳过/清空/Esc 焦点与遮罩，连接状态与重新连接，涟漪位置三种窗口宽度）；localization 8、chat-send 45、lake-recovery 16、audience 14、broadcast 19、broadcast-focus 5、spotlight 7、emotes-alias、moderation 31、obs-recovery 16、settings-stability 通过。`test-ui-lake-parity` **2727/2765**：失败的 38 项仍然只有原有的 `path motion`。场景像素比对时两边都隐藏被移动的那圈涟漪，阈值 0.2% 未放宽，四个场景为 0.1345%–0.1476%。三项改动已写入批准例外。未提交、未推送。
- **撤回（同日）**：用户看了效果后觉得“太乱了，页面一下子多了好多选项”，并说明主界面是有意做简的，跳过和断线提示都是有意不放的。已撤回本节中加到主界面的全部控件：底栏控制条（朗读开关、静音、音量）、跳过、+N 待读列表、已有弹幕时的断线/重连提示，以及随之加的“管理声音”和清空确认文案。底栏恢复原稿的单行声音署名，声音浮层恢复原内容（朗读开关、声音列表、音量），只能从声音署名打开，并从署名上方弹出。保留的有：太阳/月亮切换日夜（含日落月升、日间 evening、主题保存竞态修正）、左侧涟漪移位。`docs/UI-DESIGN.md` 写明主界面有意不显示跳过、待读、清空和已有弹幕时的断线提示，以免以后被当作缺失补回。
  - 验证：Node **184/184**；`test-ui-lake` **21/21**（声音浮层从底栏打开且位于其上方、底栏只有一行；太阳/月亮与涟漪检查保留）；localization 8、chat-send 45、lake-recovery 16、audience 14、broadcast 19、spotlight 7 通过；`test-ui-lake-parity` **2727/2765**：失败的仍只有原有的 38 项 `path motion`。声音行几何重新与原稿完全一致；场景像素 0.1345%–0.1476%，阈值 0.2% 未放宽。未提交、未推送。

## 2026-10-17 OBS 位置微调、恢复主标题与纯 emoji 过滤

按用户反馈修复三项；基于当前工作区已有未提交的光脊、湖面和设置页改动增量实现，没有回退已有设计。本轮未提交、推送或发布，也未修改独立 release 仓库及其他 TTS 项目。

- **位置微调**：设置 → OBS 与开播 → 叠加层新增横向/纵向数值输入，步进 1 px，范围 -8192 至 8192。正数始终向右/向下，与四角选择及“大小”缩放无关；偏移整个叠加层（刊头、弹幕与醒目留言）。旧配置默认为 0；自动保存、重启保留，非法值不覆盖旧设置。配置经真实应用接口传到 overlay 页面，预览按来源画布等比例缩小，修正原先大窗口/竖屏预览受 max-height 限制而失真的情况。现有 OBS 同步本来就不写场景变换，本轮未增加 OBS 变换写入。
- **主标题**：在叠加层“刊头文字”恢复编辑，读取原保存值、自动保存、即时安全文本预览；支持 1–24 个 Unicode 字符，空白/控制字符/超长值拒绝。单独的 title.save 接口与存储层统一为 24 字。主界面仍保持简洁，没有增设标题编辑。中英文文案及使用/IPC 文档同步。
- **纯 emoji / 空白播报**：先检查经过读音词典及音效规则处理的消息，再拼接用户名和播报模板，避免只念“某某说”。单个/多个 emoji、肤色、ZWJ 家庭、旗帜、键帽、圈字 emoji 和纯空白/标点在无可播放内容时不入 TTS 队列，原消息继续显示。带文字的弹幕、普通数字、明确设置的 emoji 读音替换/音效，以及礼物/上舰/醒目留言播报保持原语义。规则规划和实际播放共享 Unicode 判断；使用锁文件里已有的 regex 依赖，未联网下载新版本。

### 验证与边界

- `cargo fmt --all -- --check`、严格离线 `cargo clippy --offline --locked --workspace --all-targets -- -D warnings`、`git diff --check` 通过。
- Rust 全工作区 **532 通过、0 失败、10 忽略**（desktop 208、engine 323、代理集成 1），使用本项目嵌入的真实 FFmpeg。日志 `target/overlay-feedback-20261017/rust.log`；忽略项仍为原有在线/账号/helper 项。
- Node 全量 **187/187**，最终日志 `target/overlay-feedback-20261017/node-final2.log`；首轮 `node-final.log` 因调整说明文字后旧断言匹配短语不一致失败 1 项，恢复原有同义短语后通过，失败日志保留。
- Headless Chromium：开播/OBS 设置 **21/21**，包含主标题保存/预览/转义、像素偏移自动保存与键盘步进、切页保留，以及 1600×900 / 780×580 下常规/竖屏/超宽来源的比例和位置换算；OBS 恢复 **16/16**，中英文 **8/8**。日志和截图在 `target/overlay-feedback-20261017/`。
- 真实 overlay HTML 的保留/时序/位移回归 **19/19**，证据在 `target/overlay-position-20261017/browser2/results.json`；新增位移覆盖四角 × 三档缩放 × 两种画布、1 px 增量、醒目留言同步及重置。首次测试共用上下文，resize 触发 SSE 重连干扰原有 idle RAF 断言；改为独立定位测试上下文后通过，原失败保存在 `target/overlay-position-20261017/browser/failed.json`。生产 CSS/DOM 美术摘要未因新定位逻辑改变。
- 页面测试使用离线虚构 IPC/回环源，不是实际 OBS、原生 WebView2、真实直播间或付费 TTS/物理音频验收。这些在线/设备验收仍待完成。
- 本地最终 EXE 已构建：`cargo build --release --offline --locked -p danmakuvoice`，静态 CRT；产物 `target/release/danmakuvoice.exe`，仍为 0.3.2，SHA-256 `1d127b5325a309182b10f0c21a504f176d84257ea6e21a4073d9ba69dd0aecca`。最终日志/回执为 `build-final.log`、`build-artifact.json`；构建期间最后加宽位置数值框后再次构建，保证 EXE 包含最终 UI。未替换独立 release 目录的发行包，没有提出线上验收或发布声明。

## 2026-10-17 光脊历史弹幕清晰度与“由线引出”的新弹幕

按用户反馈两项：其用户觉得光脊的历史弹幕“太模糊”（不行就加可选项）；用户本人认为新弹幕直接出现没有利用好线和光，希望用动画从线上引出，并要求做一个与 `光脊动效演示.html` 相同的网页查看效果。基于工作区已有未提交改动增量实现；未提交、推送或发布，未重新构建 EXE。

- **模糊的根因**：光脊弹幕文字用背景裁剪做朗读点亮（`.lit` 透明字色＋`background-clip:text`），继承的 `text-shadow: 0 1px 8px rgba(0,0,0,.85)` 在 Chromium 中画在裁剪背景之上，把白字压成灰并晕开；连最新一行也偏灰，而刊头标题（普通字色）是清晰的白色。离线截图并排对比（去掉阴影即恢复清晰）确认。一体卡本来就关掉了这个阴影，不受影响。
- **修正（默认生效，未加选项）**：光脊 `.text` 改用相同参数的 `filter: drop-shadow` 画在字形后面，仍能在亮背景上分离文字；单独贴纸行（`.text.solo`）保留原有阴影，不叠加第二层。历史行不透明度 `.46/.72` 提到 `.72/.88`，静息时列表 `.8` 提到 `.9`，保持“最新最大最亮”的层次。设置页 OBS 预览同步。是否仍需要“历史弹幕清晰度”可选项留给用户看效果后决定。
- **由线引出的新弹幕**（仅光脊，有动态效果时）：线末端的空心圆环隐藏，新头像在圆环处以 0.3 倍白亮光珠出现并弹开成头像，放出一圈扩散光环；0.24 s 起一道光从头像向文字方向展开（`--reveal` 驱动），名字和弹幕跟着光头部的柔和边缘显现，光线随后淡出；显示行的线段计时延后到 0.6 s 开始，光沿线继续向下，圆环 0.7 s 后在新位置重新出现；1.6 s 后移除遮罩和临时类。右侧角落方向镜像；底部角落整列上移时头像从圆环处随之上升。原来的模糊淡入（`item-arrive` 含 `blur(5px)`）去掉。每条停留时长（1.8–3.6 s）和轮流节奏不变；恢复、减少动态效果和一体卡不播放。
- **检查方法**：临时虚构 SSE 回环服务器＋headless Chromium，Playwright 时钟控制 JS 计时器、逐个暂停并步进所有 CSS/WAAPI 动画，0–2200 ms 共 16 帧；覆盖左上 2 行、左上 3 行（最旧一行离场）、右下 3 行亮背景。截图和脚本在 scratchpad（会话临时目录），未进仓库。
- **验证（本机离线，全局 Playwright＋Chromium）**：`test-overlay-retention` **19/19**（CSS 摘要重新固定为 `c83078ea…6029`；新增断言：光脊 `.lit` 无 `text-shadow`、`.text` 为 `drop-shadow`、历史行不透明度 `0.72/0.88/1`；正常动态下新弹幕带 `arrive`、圆环隐藏、遮罩存在，1.8 s 后遮罩/内边距/光线全部清除且字号 28 px；减少动态效果下无到场动画）。`test-ui-received-personal-emotes` **15/15**，`test-ui-broadcast` **21/21**，`test-ui-localization` **8/8**，Node **187/187**，`cargo test -p danmakuvoice overlay` **34 通过**。证据在 `target/spine-legibility-20261017/`。
- `test-ui-settings-overview`（未跟踪、带 DEBUG 输出的脚本）失败于音效触发词输入的 `waitForFunction` 超时；临时撤回本次 `styles.css` 改动后同样失败（`test-ui-settings-overview-baseline.log`），与本次无关。
- **演示页**：`node scripts/build-overlay-demo.cjs "target/overlay-demo/光脊动效演示.html"`（模板补充“新弹幕”说明）；在内置浏览器中点“来一条弹幕”确认到场动画运行并清理、保持 3 行、无控制台错误。
- 未做：fmt/clippy/Rust 全量（Rust 未改）、原生 WebView2 窗口、真实 OBS 浏览器来源（CEF 版本差异）、真实直播间与朗读下的验收；未重新构建 EXE。
- 追加（同日，用户看演示后认为效果不错，但希望“线流下去才显示下一个”、衔接更流畅）：
  - **流光引出下一条**：有动态效果时，光脊轮与轮之间原来的 0.35 秒空档改为一段流光：光头沿线流到末端圆环，身后的线随之点亮（尾迹与光头同一缓动，顶端固定在起点），落进圆环时闪一下，下一条才在此处长出。起点：上一条刚轮完时从它自己的光头位置接着流（显示行计时走完的末端、朗读行读完后保留在末端的光头）；冷场后从最新头像下方；空线从 LIVE 点。时长按距离 0.22–0.56 秒。原来轮次结束时光头一边淡出一边跳回线段顶端的残影去掉，交接处不再闪回。软件已开始朗读一条仍在排队的弹幕时仍立即上台以保持音画同步（流光取消）。减少动态效果时不变（0.35 秒间隔）。
  - **离场不再重叠**：屏上已满时，最早一条在光流动期间淡出让位，落地后整列滑入空位。另修两个早已存在的离场问题：底部角落里离场行保留了追加时的滑动动画，会瞬间落到第二行上；离场行冻结宽度时把含内边距的宽度写进内容宽度（右侧角落横移约 20 px），且整数取整会让文字瞬间换行。现在按看到的位置、未取整的边框盒宽度离场。
  - 清理：`pulse()` 中不可达的旧光脊“落光”分支及其 `drop` 动画删除；新类名/动画（`pour`、`land`、`fading`）不与已有的待机流光 `.flow` 冲突（实现中曾误用 `flow` 同名，导致光头被裁剪且覆盖待机流光动画，已改名并检查 25 个关键帧无重名）。
  - 验证：逐帧（Playwright 时钟＋暂停步进动画）检查冷场到场、轮次交接（50 ms 步长）、空线首条、左上/右下三行离场；演示页实时采样（25 ms，连点 3 次“来一条弹幕”和“三人接连发言”）：5 次流光、新行全部在流光落地后出现（0 违例）、可见行文字重叠 0 px、无控制台错误。`test-overlay-retention` **19/19**（CSS 摘要重新固定为 `8f84faad…3758`；新增：新行出现前光头先流、满屏时最早一行淡出、+1 仍显示、落地闪光），`test-ui-received-personal-emotes` **15/15**，Node **187/187**，`cargo test -p danmakuvoice overlay` **34 通过**。演示页已按新版重新生成。仍未重新构建 EXE，未在真实 OBS 中验收。
- 再追加（同日，用户要求出现弹幕时的光线更快）：流光时长由 0.22–0.56 秒改为 0.15–0.32 秒（轮次交接 0.15 秒，冷场后约 0.19 秒，空线从 LIVE 点 0.32 秒），最早一条的让位淡出由 0.22 秒改为 0.15 秒；写字的横向光线和头像绽开未改。演示页实时采样（20 ms，含清空后空线首条）：8 次流光、新行全部在落地后出现（0 违例）、可见行文字重叠 0 px。`test-overlay-retention` **19/19**（CSS 摘要重新固定为 `046b9dc3…0e1e`），`test-ui-received-personal-emotes` **15/15**，`cargo test -p danmakuvoice overlay` **34 通过**。演示页已重新生成；仍未重新构建 EXE。
- 再追加（同日，用户问最上面那段线上的光是什么）：那是 10-14 加的装饰性待机流光（每 9 秒、静息时每 15 秒沿整条线流下，过半淡出，所以只在上段看到），和弹幕无关；新的流光引出后它容易被误读。按用户选择改为**只在静息时出现**（15 秒一次），有弹幕时不显示，新弹幕唤醒时立即停止。原来静息只由活动触发，空叠加层永不静息；现在连接（hello）时若未计时则开始计时、清空本场时重新计时，空线 45 秒后同样静息。演示页实测（静息 10 秒）：来弹幕时与 4 秒后无流光、安静 12 秒后流光运行、静息中来弹幕立即停止、清空后空线 12 秒后静息并运行。`test-overlay-retention` **19/19**（新增：有弹幕未静息时流光动画为 none，五分钟空闲静息后为 flow；CSS 摘要重新固定为 `c15c0d09…7785`），`test-ui-received-personal-emotes` **15/15**，Node **187/187**，`cargo test -p danmakuvoice overlay` **34 通过**。
- 顺带发现（未改）：减少动态效果的全局规则 `*{animation:none!important}` 不匹配伪元素，待机流光、刊头短线的高光（`.rule::after`）、一体卡描边扫光、醒目留言纸面高光在减少动态效果下仍会动。本次新增的伪元素动画都只在有动态效果时触发，不受影响。用户认为没有意义，不改。
- **构建（同日，用户确认演示后要求构建 EXE）**：
  - 检查（本机离线，日志在 `target/spine-legibility-20261017/`）：`cargo fmt --all -- --check` 通过；`cargo clippy --offline --locked --workspace --all-targets -- -D warnings` 通过；Rust 全工作区 **532 通过、0 失败、10 忽略**（desktop 208、engine 323、代理集成 1；`rust.log`）；Node **187/187**（`node.log`）。
  - `RUSTFLAGS="-C target-feature=+crt-static" cargo build --release --offline --locked -p danmakuvoice` 成功（2m18s，`build.log`）。产物 `target/release/danmakuvoice.exe`，仍为 0.3.2，19,520,000 字节，SHA-256 `22e6c5f5ba30376fe6a99a59cccc32abd9bdf9aa77515ee59b21e382dcfe67f9`，回执 `build-artifact.json`；已在二进制中确认含本轮叠加层代码（`spineVictim`、`pour-trail`、静息才运行的待机流光规则）。构建前应用未在运行；旧 EXE（`1d127b53…ecca`）备份为同目录 `previous-danmakuvoice.exe`。
  - 未做：原生 WebView2 窗口、真实 OBS 浏览器来源、真实直播间与朗读下的验收；未打包发行版，未替换独立 release 目录；未提交、未推送。
- 再追加（同日，用户觉得标题下的短线和竖线“完全不搭边”，只有待机流光时才有一点整体感）：原因是短线从文字列开始，和竖线隔着约 31 px，而且自己每 9 秒闪一次高光，和线上的光无关。改为让短线成为竖线的第一条分支：从竖线以 14 px 圆角弯出（左右角镜像），向左延长 18 px，颜色和光晕与上段点亮的线一致，静息时和竖线一起降到 .72。光脊样式下去掉独立高光；静息时待机流光经过分叉，转角一亮，一部分光沿短线滑出并淡去。分支光的起始时刻由 `traceThread` 按分叉高度、线长和流光的缓动曲线算出，写在短线的 `--fork-at` 上（首版误写在竖线上，短线不继承，测试抓出后改正）。设置页预览画出同样的分叉；一体卡的短线不变。分支光同样是伪元素动画，和待机流光一样不受减少动态效果规则影响（见上条，用户已决定不改）。
  - 验证（本机离线，全局 Playwright＋Chromium，日志在 `target/spine-fork-20261017/`）：截图逐帧检查左上三行、左下一行、右上、右下：分叉与竖线对齐，光在分叉处一分为二。`test-overlay-retention` **19/19**（CSS 摘要重新固定为 `fa32c10d…e327`，DOM 不变；新增：短线起点距竖线 0 px、圆角 14 px、有弹幕时分支光和转角闪亮动画为 none、静息时为 fork-glint/fork-light；按 `--fork-at` 定位待机流光，光头与分叉相差小于 1.5 px，分支光延迟等于 `--fork-at`）。`test-ui-broadcast` **21/21**（预览截图确认分叉），`test-ui-received-personal-emotes` **15/15**，`test-ui-localization` **8/8**，Node **187/187**，`cargo test -p danmakuvoice overlay` **34 通过**。演示页已重新生成（`target/overlay-demo/光脊动效演示.html`）：有弹幕时短线不亮，冷场后分支光运行，无控制台错误。
  - 未重新构建 EXE：`target/release/danmakuvoice.exe`（`22e6c5f5…67f9`）还不含这次的分叉。未在真实 OBS 中验收；未提交、未推送。

## 2026-10-17 撤回 10-14 设置总览草稿；水月重设计交接文档

按用户要求删掉 10-14 未提交的设置改版草稿（总览加六个专题页、右侧滑入编辑面板），并保留同一工作区里其他未提交改动。这份草稿此前没有记进本文件。

- **撤回方式**：草稿当时由 `settings_step1.py`、`settings_step2.py` 和约 30 条脚本编辑完成，按会话记录逐条反向撤回：字面替换换回原文；整段重写的函数从 HEAD 恢复。草稿删掉的规则、调用和 i18n 条目放回原位。
  - 10-14 设置页美化里被草稿删掉的两条侧栏规则，按那次会话的原文放回。
  - 纯 emoji 说明是 10-17 改的，位于被恢复的函数里，撤回后重新补上。
  - 删掉未跟踪的 `scripts/test-ui-settings-overview.cjs`。
- **结果**：
  - `test-ui-settings-stability`、`test-ui-localization`、`test-ui-moderation`、`test-ui-emotes-alias`、`test-native-performance` 与 HEAD 内容一致。
  - `app.js`、`styles.css`、`i18n-en.mjs`、`app-flow.test.mjs`、`test-ui-broadcast.cjs` 只剩其他改动：太阳/月亮切日夜、光脊预览、OBS 位置微调与主标题、纯 emoji 不播报、10-14 设置页美化。
  - 撤回前的文件、撤回脚本和草稿操作记录在 `target/settings-draft-backup-20261017/`。
- **验证（本机离线，全局 Playwright 加 Chromium）**：
  - Node **184/184**（草稿的 3 个总览测试随草稿移除）。
  - `test-ui-settings-stability` 通过；`test-ui-localization` 8 个场景通过；`test-ui-moderation` 31 项通过；`test-ui-emotes-alias` 全部 PASS；`test-ui-broadcast` 21 个场景通过；`test-ui-lake` 21 项通过。
  - `test-native-performance` 需要原生 exe、UI 目录和输出目录三个参数以及调试端口，本轮未运行（文件已与 HEAD 一致）。
- **交接**：新增 `docs/LAKE-REDESIGN-HANDOFF.md`，内容是夜间定稿的水月主界面和设置抽屉重设计，供后续实装。画板本地副本在 `target/design-reference/lake-redesign-2026-10/`。尚未实装。
- 未做：Rust 无改动，未运行 fmt/clippy/Rust 全量；未在原生窗口验收；未提交、未推送。


## 2026-10-17 水月重设计实装

依据用户指定的 `docs/LAKE-REDESIGN-HANDOFF.md` 和 `C:/Users/26560/Downloads/design.html` 实装。直接设计文件已解出 45 张画板，前 37 张为采用方案、后 8 张为放弃方案；结合本地 DC 副本逐项读取数值。保留此前未提交的日夜切换、光脊流光/分叉、表情处理与其他工作；没有提交、推送或发布。

- **主画面**：当前字幕/标题倒影共享实际音频播放比例；水面悬停最近三条，下滚进入完整历史；音量水线、声音面板与本地服务唤醒；观众近三句/完整计数及即时管理；标题/分区原地编辑、扫码验证在本次明确开播内有界续开、空场/下播/准备状态。
- **完整历史**：当前运行期归档与最近100条快照分离，分页游标在新消息到达时稳定；同房重连/切换音频模式保留，换房/账号/退出清空。后补表情使用版本号刷新已加载历史和观众卡片，保持顺序、焦点和滚动锚点。正文不持久化到数据库或导出；上一场摘要的未知人数/时长不补零。
- **设置**：380px湖面抽屉、首页/直播间/统一读法/通用/高级；OBS已连接908px画布。关键词音效使用真实已有音频管线。表情独立读法 `emote_words`；未设读法的官方表情不当普通文字念，保留原始显示。模板支持token、多行、输入法组字与失败草稿；恢复配置先备份再事务导入，不导入/导出凭据，缺失音效资源拒绝恢复。
- **声音与引导**：默认试听、所有声音统一列表、原位名称/语速/音量编辑、四服务添加/目录预览；目录试听使用临时预设不改默认。明确删除默认声音不会静默选替代，引用失败事务恢复。已连接服务可修改连接；本地声音可保留ID更换模型/参考音频；试听等待编辑保存成功。欢迎湖景加三步右侧抽屉，`--setup`是隐藏重做入口，缩放/输出跟随Windows。
- **OBS**：真实preview feed/画布尺寸；拖动、四角吸附、缩放、方向键、双击刊头（用户明确确认）实时同步。保留高级消息/名字/重复/联动和重置凭据。固定光脊/暗角0.6/停留14，迁移保留位置/标题/令牌。移除地址复制、测试、更新、坐标输入及实验标签。密码失焦与连接共用在途保存，避免重复写入。
- **独立审核修复**：旧账号没有已移除实验开关也能进入开播/管理（仅迁移可达性，不发开播写请求）；目录搜索清空恢复全部行；本地目录保存后连接按钮可用；切默认保持试听DOM/文字/选区/滚动；迟到表情更新保留焦点和动画状态；OBS竖屏/超宽画布比例不压缩。
- **平台限制**：10分钟禁言保留为禁用项并给出原因，当前B站API仅整小时。1小时/1天调用真实后端；没有用1小时或本机计时器伪装10分钟。白天除三张样例外按配色规范推导，待用户确认观感。
- **最终离线门禁**：最终源码的 `cargo fmt --all -- --check`、`cargo clippy --offline --locked --workspace --all-targets --all-features -- -D warnings`、`git diff --check` 通过；Rust全工作区 **544通过、0失败、10忽略**（desktop216、engine327、代理集成1，忽略项为既有在线/账号/helper项目），Node **185/185**，Python **28/28**。日志 `target/lake-redesign/{fmt-final,clippy-final,rust-final,node-final,python-tests}.log`。
- **浏览器验证**：当前设计对照35项（选定几何/样式与成对截图，并非全图逐像素结论）、主流程21项、新主界面10组（含355条历史、105条新增时保持阅读锚点、后补表情和700×700长文字）、文字恢复16项、观众管理31项；声音/引导10组、OBS交互（含6组画布/窗口比例）、设置/模板IME、settings-stability、别名13组、收到个人表情15组、localization10组、chat-send45组、audience14组、OBS恢复16组、广播焦点5组、overlay-retention19组、overlay-reconnect通过。脚本使用测试专用IPC或回环协议fixture；个人表情图片用既有允许的公开CDN，不是在线账户/TTS/OBS验收。日志主要在 `target/lake-redesign/`，截图/JSON在各脚本报告的target或dist目录。排查过程中的失败记录保留，最终PASS以各目录最新 `results.json`/`result.json`和最终日志为准。
- **最终构建**：`RUSTFLAGS="-C target-feature=+crt-static" cargo build --release --offline --locked -p danmakuvoice` 成功（2m08s）。产物 `target/release/danmakuvoice.exe`，版本仍为0.3.2，19,743,744字节，SHA-256 `f307b0b83f36702ef119c4b9fff378cf5ac56f4339ecaa3385203f4e03d7c603`。26个嵌入前端文件的摘要、最终构建回执分别在 `target/lake-redesign/final-frontend-assets.json`、`build-artifact-final.json`，构建日志为 `build-final.log`。构建所用app.js与最终设计对照报告摘要一致；四个新增样式表均已登记Tauri打包清单。本轮前的EXE保留在 `target/lake-redesign/pre-redesign-danmakuvoice.exe`，已有 `previous-danmakuvoice.exe` 未覆盖；未替换独立release目录或打包发布。
- **原生离线启动/关闭**：使用最终EXE、独立临时数据目录和 `--disable-network` 启动真实Tauri/WebView2，通过UIAutomation点击实际标题栏“关闭”；73ms正常退出（exit code 0），主窗口消失，所属WebView2后代无残留，Shell代理窗为0。回执 `target/lake-redesign/native-close-final/results.json` 的EXE摘要与最终构建一致。此项只证明隔离原生启动/关闭，不是页面视觉或在线业务验收。
- **尚未验收**：真实B站登录/开播/人脸验证/管理、四家实际合成与物理音频、真实OBS/CEF推流；原生性能脚本只按新结构适配，不将浏览器数据作为原生性能结论。完整历史不是B站平台全历史或跨重启正文档案。

## 2026-10-18 实装版首轮反馈修正：提示、设置首页、OBS 未开、更新、图标、衔接动效

用户实际运行 2026-10-17 实装版后的反馈逐条处理。没有提交、推送或发布。

- **多余提示**：主画面 kicker 去掉「点标题可以改」，只留 `TONIGHT’S TITLE — 分区`；标题按钮悬停给「改标题」提示。交接文档同步。
- **设置首页**：去掉悬停白色底块（用户称“白色遮罩”），改为行底分隔线亮成 lilac→pink 水线、小图形发光、箭头右移；OBS 小图标改成线框。四行按抽屉高度平分（76–116px），通用 / 高级和版本号贴底，不再留下半截空白。抽屉玻璃对背后月亮的透光压暗（`brightness(.7)`）。
- **版本更新**：上一轮实装把旧「关于」里的检查更新整页删掉、未接回。现按用户说明：微软商店版由商店自动更新，版本号一行只显示版本、悬停提示「由 Microsoft Store 自动更新」、不可点；GitHub 压缩包版保留整行「检查更新」，结果留在该行（正在检查 / 已是最新 / 发现新版本 · 下载新版 / 没查到，再试一次）。
- **OBS 已配置但没开**：连上过（本机记录）、叠加层已添加或开了开播联动时，OBS 未运行不再显示连接表单，而是正常宽画布：断开连线小图形 +「OBS 还没打开 · 打开后会自动连上」+「打开 OBS」（远程 OBS 为「重新连接」）；首次检测前显示「正在检测 OBS…」；密码错误 / 版本过旧（DV-OB02/03/04）仍回连接表单。首页 OBS 行同样显示「OBS 还没打开」。未配置时连接被拒只显示一行原因，完整错误与代码放在悬停提示。
- **OBS 拖动吸附**：原实现只有同时靠近某个角的 18px 方块内才吸附，且松手后粉色参考线不消失。改为左右、上下分别吸附到边距线（12px），只显示贴住那条边的参考线，松手隐藏；上下锚点跟随所在半边（下半屏叠加层从下往上长），左右只在贴到边时切换（右侧会镜像内容，避免拖过中线时左右跳）。设置内容容器去掉被聚焦后出现的白色焦点框。
- **白字按钮**：初次设置「开始」「进入直播间」白底白字。根因是旧样式 `:root[data-theme="dark"] .button.primary{color:#fff}` 优先级高于新规则，已提高新规则优先级。
- **滚动条**：抽屉等水月区域的系统滚动条（带箭头、占宽）换成 4px 细线，放进抽屉右侧留白，不再挤占内容宽度；试听句去掉缩放拖柄。
- **任务栏图标模糊**：用独立数据目录离线启动实测，主窗口 `WM_GETICON` 大图标为空、小图标 32×32，任务栏在 200% 缩放下只能放大小图标。改为启动及 DPI 变化时从 EXE 内嵌的多尺寸 ICO 资源按系统尺寸加载大、小图标（`WM_SETICON`）；重建后实测大图标 64×64、小图标 32×32。新增 windows-sys 特性 `Win32_System_LibraryLoader`、`Win32_UI_HiDpi`（仅启用已有依赖的模块，Cargo.lock 无变化）。未截到任务栏实际画面（本机任务栏不在主屏底部截取区域），视觉效果待用户确认。
- **状态衔接**（按独立只读审查结果，只补跳变明显处）：设置抽屉关闭滑出、遮罩淡入淡出；子页按层级左右推入，OBS 连上等状态变化原地淡入；同页重渲染保持滚动位置（此前声音原位编辑、高级手风琴会跳回顶部）；打开设置时主界面动画改为暂停而非清除（云、鸟、水波不再跳回起点，字照常出现）；潜入 / 浮出历史改为同步切换 + 新层滑入；倒影跟随文字逐字出现；改标题时标题、kicker、倒影一起淡出入；人脸验证卡修正斜飞入场；开播状态与上一场摘要淡入；声音面板、观众卡片、在看的观众、提示条按来路退出；初次设置换步只替换抽屉内容，场景继续动，抽屉首次滑入、之后卡片原地淡入。未做：声音行唤醒到就绪的原地过渡、手风琴高度动画、旧句离场淡出、设置错误条高度动画。
- **测试更新**（行为按用户要求变化）：`app-flow` 的 OBS 视图测试覆盖未配置→连接表单、配置过且 DV-OB01→画布、DV-OB03→连接表单；吸附测试加单边吸附与上下跟随；`test-ui-lake-redesign-obs` 改为拖动中两条参考线可见、松手后为 0；`test-ui-obs-recovery` 改为配置过的用户打开时在画布上显示「正在检测」、断开后为「OBS 还没打开」+「打开 OBS」，DV-OB01 原文在悬停提示中。
- **验证**：Node 185/185；浏览器 17 套全部通过（lake-settings、lake-redesign、lake-redesign-obs、lake-voices、lake、lake-parity、lake-recovery、settings-stability、localization、broadcast、chat-send、moderation、emotes-alias、received-personal-emotes、obs-recovery、audience、broadcast-focus）。`test-ui-spotlight-transition` 依赖已被 10-17 重设计移除的 `#lake-history`、`test-ui-viewer-layout` 断言旧声音胶囊宽度，二者属重设计前的旧画面测试，本轮未改。`cargo fmt --check`、`cargo clippy --offline --locked -p danmakuvoice --all-targets -- -D warnings` 通过。release 重建成功：`target/release/danmakuvoice.exe` 19,752,448 字节，SHA-256 `85cffbefb1a63d6043be994f7b75adceec2b0fc05c8a00425486dbcbf8cb81f4`；独立数据目录 `--disable-network` 启动实测窗口大图标 64×64、小图标 32×32。全工作区 Rust 回归本轮未重跑（仅改 desktop 的 main.rs 窗口图标）。
- **尚未验收**：真实 OBS 未开 / 打开流程、商店版版本行、任务栏图标实际观感、白天模式下的新悬停与版本行，均需用户在实际环境确认。

## 2026-10-18 全面审查与重做（声音、设置控件、主界面审查项）

用户要求「严肃重做并审查所有内容」，并要求核算交互点击次数。审查文档 `docs/LAKE-AUDIT-2026-10-18.md`（根因、逐页问题、点击次数对照、主界面代码审查结论与状态）；交接文档同步更新声音、读法、直播间、声音面板段落。没有提交、推送或发布。

- **审查方法**：离线假数据渲染真实界面，1000×712 下 44 个页面/状态截图（含白天）；一个只读代理完成主界面与初次设置代码审查（另两个代理因账号用量上限中途停止，其范围改为重做时逐段核对）。
- **根因修复**：`--sans` 字体变量从未定义导致 4 条字体规则整条失效（OBS 高级页大灰标题）；后端保存 OBS 设置时任何字段变化都重置连接状态，造成开关闪烁——改为只有地址或端口变化才重置，开播联动开关只取消在途动作，自动启动与程序路径不影响连接（新增 Rust 测试 `obs_switches_keep_the_connection_status_until_the_address_changes`）；观众卡片按名字的绑定在观众有 UID 时被忽略——改为与播报规则一致（先 UID 后名字）。
- **控件规范**：小标题、细线开关（无回弹）、单选（下划渐变线）、多选（亮点/空心圈）、次要操作改为带下划线的文字、每页一个主按钮、禁用主按钮为描边、水线滑条（圆点仅指针下出现）、列表悬停亮水线不铺色块、细滚动条不占宽度。
- **声音重做**：默认声音名单行按长度缩字号不截断、去底色框和页脚操作提示；行内编辑去卡片框，本地声音的参考音频（选完即保存）和参考文本在最前，语速音量降为次要水线，「设为默认 / 删除」为文字操作，默认切换原地更新保留焦点/选区/滚动；添加声音合成一页，顶部四家服务切换，未连接的服务原地连接后原地继续添加：豆包整行试听、右侧一下添加，超过 8 个才有搜索；Fish 贴链接自动查名、可试听；GPT-SoVITS 选模型后原地选参考音频，参考文本从文件名带出，已添加的模型跳到编辑；dots 选录音即可。声音面板底部加「添加声音」，当前声音去掉描边框。
- **其他设置页**：OBS 高级去掉重复的「返回预览」、「重新生成连接凭据」改为淡色文字；读法原地添加/编辑（单选种类、原文→读法一行、不要 UID 输入）；直播间已登录显示「换一个账号」，失效时金色「重新扫码」；高级页关键词音效一行对齐。
- **主界面与初次设置**：在看观众卡片关闭计时与悬停计时分开（上一轮关闭动画引入的卡死）；人脸验证中外部点击不再取消；没有弹幕不潜入；浮上的近 3 句不再压住「N 句沉在湖里」；潜入后不画焦点框、历史行悬停不铺色块；发送诊断改为表情按钮金点；夜间错误提示可读、可换行、位于声音行上方；倒影字号与正文一致；声音行名字衬线；初次设置已登录时返回显示「继续 / 换一个账号」、换一张不再沿用设置残留状态、二维码生成提示不重复；「朗读」统一为「播报」。表情面板空状态保持之前约定的纯图形。
- **点击次数（从主界面）**：添加豆包 6+滚动→3；Fish 6+滚动+粘贴→4+粘贴；GPT-SoVITS 9+两次滚动+打字且同模型走不通→7（含系统对话框 2 下）；dots 约 8→6；更换本地参考音频 7+滚动→5；添加读法 6+2 输入→3+2 输入。
- **验证**：Node 187/187（新增添加流程与名字绑定 2 条）；浏览器 17 套全部通过（lake-settings、lake-redesign、lake-redesign-obs、lake-voices、lake、lake-parity、lake-recovery、settings-stability、localization、broadcast、chat-send、moderation、emotes-alias、received-personal-emotes、obs-recovery、audience、broadcast-focus），其中多处测试按新界面更新（已登录「换一个账号」、去掉「返回预览」、读法种类改单选、新添加页、默认原地切换）；desktop crate Rust 217 通过 4 忽略；`cargo fmt --check`、`cargo clippy -p danmakuvoice --all-targets -D warnings` 通过。release 重建：`target/release/danmakuvoice.exe` 19,761,152 字节，SHA-256 `60ec1bc47a7304f224b69cdbaf16de3a53e26a689ccdc7ce167329efb5adbcac`。全工作区 Rust 回归本轮未重跑（仅改 desktop crate）。
- **尚未做 / 待确认**：改标题的下划线与「好了」样式、窄窗口倒影、下播后月光变暗、白天模式若干对比度、键盘调音量、读取开播失败原因显示等审查项（见审查文档第五节）；真实 B站/四家声音/OBS 的在线验收；「重新生成连接凭据」是否保留待用户决定。
- **交接**：剩余审查项（A8–A22 未完成部分、两个过时的旧画面浏览器测试、全工作区 Rust 回归）整理为任务书 `docs/LAKE-REMAINING-2026-10-18.md`，由用户交给其他代理实现，Claude 对照任务书审查。


## 2026-10-18 水月剩余修正第三轮（T1–T11）

按用户指定任务书执行，以开始时约 60 个未提交文件为基线。未 stash/reset/checkout/restore/clean，未提交、推送或发布；其他 TTS 项目仅作只读参考，没有新增依赖、生产 mock、服务回退或凭据迁移。app.js 保持 CRLF（裸 LF 为 0）。本轮前文件及状态保存在 target/lake-round3/baseline/、baseline-status.txt；原 EXE 为 pre-round3-danmakuvoice.exe。

### 逐项状态

| 任务 | 状态 | 实现、理由与证据 |
|---|---|---|
| T1 | 已做 | 标题输入下划线/光标为 lilac，「好了」为白色主按钮、白天反色；网格固定 16px 间隔，780/900/1040 日夜六图无重叠。 |
| T2 | 已做 | 正文/倒影共用 normal/medium/small 三档字号与窄屏缩放；普通与 large 图片表情同为 1.15em、同基线。780×580、1040×740 逐字和图片坐标、换行均一致。 |
| T3 | 已做 | 准备→下播→准备时夜间月亮和水面月光透明度 1→0.6→1，渐变 0.8s，减少动态时为 0。直接核对设计稿未找到白天下播态，太阳保持原样。 |
| T4 | 已做 | 白天跳动条、完成勾、已连接绿点、选项波形采用可辨识颜色；夜间配色不变。截图取背景样本并按实际透明度合成后，最低对比度 3.623:1。 |
| T5 | 已做 | 第一次真实点击输入框即关闭表情面板、获得焦点并可输入，不发送消息。只响应点击，保留原有程序聚焦/填值流程。 |
| T6 | 已做 | OFF AIR 同行显示「没读到开播状态」，title 保留完整错误，沿用现有重试按钮；中文断言及 780px 英文截图/溢出检查通过。 |
| T7 | 已做 | 近三句给右下角整区留空；错误条避开主题球；扫码紧凑布局覆盖到 720px 高。三种指定尺寸及 641/680/700/720/721 高度边界的换一张均零滚动完整可见、真实可点击。 |
| T8 | 已做 | 欢迎及每个设置步骤的主题球可见可点击；细 lilac 焦点、无底齿轮悬停、水月状态点；移除重复二维码按钮。失败只在二维码状态区显示一次，唯一「换一张」失败/恢复时位置不动。 |
| T9 | 已做 | 滚轮/键盘共用保存逻辑；方向键 ±5、Home/End 0/100，Enter/Space 静音；slider ARIA；浮回水面聚焦可见元素；空的新消息按钮 hidden。实际 fixture preferences.save 已验证。 |
| T10 | 已做（按 F3 收窄） | 四处头像取消旧 filter；补充审查后恢复历史/近三句整行随层次变淡，昼夜同层次一致，不再强制头像祖先 opacity 为 1。最终合成像素证据见本节末 F3；历史次要链接使用现有变量与下划线，页面底部整体渐隐保留。 |
| T11 | 已做 | 删操作提示、改禁言原因、统一只看弹幕/OBS 路径/播报；afternoon/evening；设计稿中找到 just now 并按作者旁时间位置显示，新消息 60 秒内使用它。收起可翻译、英文冒号为 ASCII、默认试听随界面语言；明确自定义文字保留，清空后恢复默认。要求待定的三项英文点缀不改。 |
| T12 | 没做（可选） | 两个旧画面测试未迁移，也未删除/放宽：test-ui-spotlight-transition.cjs 仍依赖旧 #lake-history，test-ui-viewer-layout.cjs 仍断言旧声音胶囊。它们不属于本轮规定的 17 套。 |
| T13 | 没做（可选） | 本轮未扩展声音行唤醒就绪、手风琴高度、旧句离场、设置错误条高度这四处动效；保留上一轮状态，不把未专门实测的动效写成已验收。 |

### 本轮文件与每处测试改动

生产文件仅 4 个：crates/desktop/ui/app.js（交互、QR 状态、可访问性与文案）、i18n-en.mjs（对应英文和标点）、lake-redesign-main.css（标题/倒影/月光/窄窗/头像/焦点/历史链接）、lake-redesign-voices.css（白天图形、引导主题球/焦点/QR/高度断点）。未修改旧 styles.css、lake-scene.mjs、设置/OBS 样式或 Rust 代码。保留默认声音标题原断言，调整 h2 的属性排列，style/title 内容及显示不变。记录文件为本 PROGRESS.md 与 docs/LAKE-AUDIT-2026-10-18.md 第五节。

| 测试文件 | 修改理由与精确范围 |
|---|---|
| crates/desktop/ui/app-flow.test.mjs | T9：原音量断言改为 slider 的数值/静音 aria-valuetext，并保留历史大于 100% 音量的可访问值检查。T11：语言切换仅更新未编辑默认样句，明确自定义稿不改；新增四服务中英试听请求/自定义及空稿、GPT-SoVITS 有效参考配置语言覆盖、just now 的 60 秒与未来/零时间边界三条测试。总数 187→190。 |
| crates/desktop/ui/i18n.test.mjs | T11：保留英文非空/无汉字检查，额外禁止全角冒号；未删原断言。 |
| scripts/test-ui-chat-send.cjs | T5：新增真实首击关闭、焦点、输入、无发送断言，再打开面板继续原有测试。T11：精确日间词预期 night 改为 evening；其他原有表情/账号/草稿断言保留。 |
| scripts/test-ui-lake.cjs | T11：精确预期改为夜间 evening、白天 afternoon；主题球提示也限于 afternoon/evening，保留主题保存与切换断言。 |
| scripts/test-ui-lake-redesign.cjs | T6：通过真实 refreshBroadcast 路径注入一次读取失败，检查可见短原因、完整 title、单个重试。T9：检查新消息按钮 hidden 的三态、历史清空后浮出的可见焦点，以及全部键盘键、保存 payload、0/100 边界和 Enter/Space。T11：观众卡操作提示消失及 10 分钟禁用原因。测试暴露函数仅在 fixture HTTP 响应中追加，未入生产。 |
| scripts/test-ui-broadcast.cjs | T11：在已有 OBS 自动推流失败场景增加新路径「设置 → OBS」及旧路径不再出现的断言。 |
| scripts/test-ui-localization.cjs | T11：增加遮罩 aria-label 为 Dismiss、准备摘要为 View messages for now；原英文扫描保留。 |
| scripts/test-ui-lake-round3.cjs（新增） | T1–T4/T6–T8/T10/T11：离线 Edge 实际生产资源、独立测试 IPC，46 张图；逐字/图片倒影、主题/字号/几何/点击命中/实际背景对比度、整条祖先透明度与头像像素、月光渐变及减少动态、真实二维码失败和原位恢复、五个高度断点、英文试听与错误状态；冻结资产摘要断言。没有生产 mock。 |

### 最终验证与构建

- Node：在 crates/desktop/ui 运行 node --test，190 通过、0 失败、0 跳过，node-final.log。
- Rust 全工作区：cargo test --offline --locked --workspace，545 通过、0 失败、10 忽略（desktop 217、engine 327、代理集成 1；忽略项沿用既有在线/账号/helper 检查），rust.log。本轮没有 Rust 代码变更。
- cargo fmt --all -- --check、cargo clippy --offline --locked --workspace --all-targets --all-features -- -D warnings、git diff --check 通过；日志 fmt.log、clippy.log、git-diff-check.log。
- 必须的 17 套 Playwright + 本机 Edge 浏览器回归全部通过：lake-settings、lake-redesign、lake-redesign-obs、lake-voices、lake、lake-parity、lake-recovery、settings-stability、localization、broadcast、chat-send、moderation、emotes-alias、received-personal-emotes、obs-recovery、audience、broadcast-focus。逐套退出码/耗时在 browser-run.json；日志 browser-*.log，截图/JSON 汇集在 browser/<套件名>/。
- 新增 round3：12 组通过、46 张截图，results.json/round3.log。截图前冻结动画到最终状态；动效时长和减少动态另做计算样式断言。最终测试资源摘要与源码一致；26 个嵌入资源另记 final-frontend-assets.json。
- T7 另验证 780×641、900×680、900×700、1040×720、780×721：换一张在 scrollTop=0 时完整位于抽屉与视口内，真实命中且 scrollHeight=clientHeight。720 使用 160px QR，721 恢复 184px QR。
- 构建命令：RUSTFLAGS="-C target-feature=+crt-static" cargo build --release --offline --locked -p danmakuvoice。成功（build.log）；target/release/danmakuvoice.exe 为 19,765,248 字节，SHA-256 f246e031a8296e63592ee2f3078e4cd08e6fa0e6fde62d15c3e492b423cc907e，回执 build-artifact.json。独立 release 目录未替换。
- 失败证据保留：node.log 的早期断言差异、browser-first-pass.json/旧 daypart 日志、browser-second-pass.json/browser-chat-send-focus-regression.log（发现程序聚焦不应关面板，最终仅响应点击）、二维码重复错误条导致 footer 上移的 failure-*.json/png，以及 boundary-probe/ 的 641–680 高度失败测量。均已修复后重跑；最终结论只取上述最终日志。

### 白天图形对比度

按截图五处实际背景、计算颜色与祖先透明度合成测量，非仅比较 CSS 色值；详细样本与方法在 results.json。

| 图形 | 最低实测对比度 |
|---|---|
| voice-panel current voice bars | 3.754:1 |
| viewer current voice bars | 3.623:1 |
| add voice connected service dot | 4.741:1 |
| setup scanned QR status dot | 4.888:1 |
| setup completed-step tick | 5.020:1 |
| setup read-aloud waveform | 5.288:1 |
| setup receive-only flat waveform | 4.325:1 |
| setup ready-step tick | 5.020:1 |

### 逐张截图对应（target/lake-round3/）

下面 46 张为最终验收图；每张 SHA-256、尺寸、主题、任务号在 results.json。T5/T9 由既有浏览器套件的真实交互/保存断言验收，没有额外截图要求。

| 文件 | 验收项 | 尺寸、主题与内容 |
|---|---|---|
| [T1-title-edit-dark-780.png](target/lake-round3/T1-title-edit-dark-780.png) | T1 | 780×580 / 夜间 / 标题原地编辑 |
| [T1-title-edit-dark-900.png](target/lake-round3/T1-title-edit-dark-900.png) | T1 | 900×640 / 夜间 / 标题原地编辑 |
| [T1-title-edit-dark-1040.png](target/lake-round3/T1-title-edit-dark-1040.png) | T1 | 1040×740 / 夜间 / 标题原地编辑 |
| [T1-title-edit-light-780.png](target/lake-round3/T1-title-edit-light-780.png) | T1 | 780×580 / 白天 / 标题原地编辑 |
| [T1-title-edit-light-900.png](target/lake-round3/T1-title-edit-light-900.png) | T1 | 900×640 / 白天 / 标题原地编辑 |
| [T1-title-edit-light-1040.png](target/lake-round3/T1-title-edit-light-1040.png) | T1 | 1040×740 / 白天 / 标题原地编辑 |
| [T2-reflection-short-780x580.png](target/lake-round3/T2-reflection-short-780x580.png) | T2 | 780×580 / 夜间 / 短句倒影 |
| [T2-reflection-three-line-medium-780x580.png](target/lake-round3/T2-reflection-three-line-medium-780x580.png) | T2 | 780×580 / 夜间 / 中号三行倒影 |
| [T2-reflection-three-line-long-780x580.png](target/lake-round3/T2-reflection-three-line-long-780x580.png) | T2 | 780×580 / 夜间 / 小号三行倒影 |
| [T2-reflection-normal-emote-780x580.png](target/lake-round3/T2-reflection-normal-emote-780x580.png) | T2 | 780×580 / 夜间 / 普通图片表情混排倒影 |
| [T2-reflection-large-emote-780x580.png](target/lake-round3/T2-reflection-large-emote-780x580.png) | T2 | 780×580 / 夜间 / large 图片表情混排倒影 |
| [T2-reflection-short-1040x740.png](target/lake-round3/T2-reflection-short-1040x740.png) | T2 | 1040×740 / 夜间 / 短句倒影 |
| [T2-reflection-three-line-medium-1040x740.png](target/lake-round3/T2-reflection-three-line-medium-1040x740.png) | T2 | 1040×740 / 夜间 / 中号三行倒影 |
| [T2-reflection-three-line-long-1040x740.png](target/lake-round3/T2-reflection-three-line-long-1040x740.png) | T2 | 1040×740 / 夜间 / 小号三行倒影 |
| [T2-reflection-normal-emote-1040x740.png](target/lake-round3/T2-reflection-normal-emote-1040x740.png) | T2 | 1040×740 / 夜间 / 普通图片表情混排倒影 |
| [T2-reflection-large-emote-1040x740.png](target/lake-round3/T2-reflection-large-emote-1040x740.png) | T2 | 1040×740 / 夜间 / large 图片表情混排倒影 |
| [T3-night-01-ready.png](target/lake-round3/T3-night-01-ready.png) | T3 | 1040×740 / 夜间 / 准备月光 |
| [T3-night-02-ended.png](target/lake-round3/T3-night-02-ended.png) | T3 | 1040×740 / 夜间 / 下播月光降至六成 |
| [T3-night-03-ready-again.png](target/lake-round3/T3-night-03-ready-again.png) | T3 | 1040×740 / 夜间 / 回到准备恢复月光 |
| [T4-voice-panel-day.png](target/lake-round3/T4-voice-panel-day.png) | T4 | 1040×740 / 白天 / 声音面板白天对比度 |
| [T4-viewer-day.png](target/lake-round3/T4-viewer-day.png) | T4 | 1040×740 / 白天 / 观众卡白天对比度 |
| [T4-add-voice-day.png](target/lake-round3/T4-add-voice-day.png) | T4 | 1040×740 / 白天 / 添加声音白天状态点 |
| [T7-main-780x580.png](target/lake-round3/T7-main-780x580.png) | T7 | 780×580 / 夜间 / 近三句/右下控件、错误条/主题球分离 |
| [T7-main-900x640.png](target/lake-round3/T7-main-900x640.png) | T7 | 900×640 / 夜间 / 近三句/右下控件、错误条/主题球分离 |
| [T7-main-1040x740.png](target/lake-round3/T7-main-1040x740.png) | T7 | 1040×740 / 夜间 / 近三句/右下控件、错误条/主题球分离 |
| [T10-avatar-surface-night.png](target/lake-round3/T10-avatar-surface-night.png) | T10 | 1040×740 / 夜间 / 水面当前句头像 |
| [T10-avatar-peek-night.png](target/lake-round3/T10-avatar-peek-night.png) | T10 | 1040×740 / 夜间 / 浮起近三句头像 |
| [T10-avatar-history-night.png](target/lake-round3/T10-avatar-history-night.png) | T10 | 1040×740 / 夜间 / 水下历史头像 |
| [T10-avatar-viewer-night.png](target/lake-round3/T10-avatar-viewer-night.png) | T10 | 1040×740 / 夜间 / 观众卡片头像 |
| [T8-setup-welcome-night.png](target/lake-round3/T8-setup-welcome-night.png) | T8 | 1040×740 / 夜间 / 欢迎主题球 |
| [T8-setup-welcome-day.png](target/lake-round3/T8-setup-welcome-day.png) | T8 | 1040×740 / 白天 / 欢迎主题球 |
| [T8-setup-01-login-night.png](target/lake-round3/T8-setup-01-login-night.png) | T4、T8 | 1040×740 / 夜间 / 连接直播间、二维码状态点与主题球 |
| [T8-setup-01-login-day.png](target/lake-round3/T8-setup-01-login-day.png) | T4、T8 | 1040×740 / 白天 / 连接直播间、二维码状态点与主题球 |
| [T7-qr-780x580.png](target/lake-round3/T7-qr-780x580.png) | T7 | 780×580 / 白天 / 扫码换一张零滚动可见 |
| [T7-qr-900x640.png](target/lake-round3/T7-qr-900x640.png) | T7 | 900×640 / 白天 / 扫码换一张零滚动可见 |
| [T7-qr-1040x740.png](target/lake-round3/T7-qr-1040x740.png) | T7 | 1040×740 / 白天 / 扫码换一张零滚动可见 |
| [T8-qr-failure-780x580.png](target/lake-round3/T8-qr-failure-780x580.png) | T7、T8 | 780×580 / 白天 / 二维码失败后同位置唯一重试 |
| [T8-setup-02-voices-night.png](target/lake-round3/T8-setup-02-voices-night.png) | T4、T8 | 1040×740 / 夜间 / 语音选择、完成勾/波形与主题球 |
| [T8-setup-02-voices-day.png](target/lake-round3/T8-setup-02-voices-day.png) | T4、T8 | 1040×740 / 白天 / 语音选择、完成勾/波形与主题球 |
| [T8-setup-02-doubao-qr-night.png](target/lake-round3/T8-setup-02-doubao-qr-night.png) | T8 | 1040×740 / 夜间 / 豆包扫码与主题球 |
| [T8-setup-02-doubao-qr-day.png](target/lake-round3/T8-setup-02-doubao-qr-day.png) | T8 | 1040×740 / 白天 / 豆包扫码与主题球 |
| [T8-setup-03-ready-night.png](target/lake-round3/T8-setup-03-ready-night.png) | T4、T8 | 1040×740 / 夜间 / 准备好了、完成勾与主题球 |
| [T8-setup-03-ready-day.png](target/lake-round3/T8-setup-03-ready-day.png) | T4、T8 | 1040×740 / 白天 / 准备好了、完成勾与主题球 |
| [T8-keyboard-focus-day.png](target/lake-round3/T8-keyboard-focus-day.png) | T8 | 1040×740 / 白天 / Tab 键 lilac 细线焦点 |
| [T11-english-interface.png](target/lake-round3/T11-english-interface.png) | T11 | 1040×740 / 白天 / 英文界面与英文默认试听 |
| [T6-broadcast-failure-english-780x580.png](target/lake-round3/T6-broadcast-failure-english-780x580.png) | T6、T11 | 780×580 / 白天 / 英文读取失败短原因、完整 title 与原重试 |

### 待用户决定与证据边界

- 按 F6 用户决定，声音面板底部「＋ 添加声音」和直播间已登录的「换一个账号」保留；OBS 高级的「重新生成连接凭据」已移除。
- 英文点缀 REPLAY、WATCHING NOW、初次设置 ready 按补充审查结论保留。just now 在设计稿作者旁找到并采用；未找到白天下播方案，因此未改变太阳。
- 英文默认试听已覆盖豆包/Fish/dots/GPT-SoVITS 的命令文本。GPT-SoVITS 使用模型及匹配参考条目的有效 text_language：auto/en 发英文；强制非英文配置继续中文，不改模型配置。自定义文字原样保留。这里验证的是请求选择，未实测各服务/音色能否正确合成英语；真实声音能力及强制非英文模型是否改配置仍待用户实际选择/验收。
- 所有新截图均为隔离测试数据与 IPC；既有表情回归可能读取公开图片 CDN。不是原生 WebView2 页面视觉、真实 B站登录/开播/管理、四服务实际合成/物理音频或真实 OBS/CEF 推流验收。本轮未宣称这些在线能力已通过。

**2026-10-18 审查补充 F1–F5：五项均已做。** F1 按词保留拉丁单词、按字素保留中日韩断行，空格实测宽度为 7.984375/10.640625px；逐字延迟、播放高亮与倒影对齐均通过，证据为 `followup/F1-text-{english,mixed-spaces,cjk}-{780x580,1040x740}.png` 六图。F2 月亮与月光跟随抽屉以 700ms 移动，原 opacity/filter 过渡保留；`F2-setup-enter-{start,middle,end}.png` 取真实 CSS 过渡 0/350/700ms，`F2-setup-return-welcome.png` 验证反向返回，中心误差不超过 0.016px；正常运行及暂停取帧两种缩放路径都立即到位，减少动态也直接到位。测试实际发现移除移动类后月光仍沿用旧 left 过渡，已用设置页专属基础 `transition:none` 修复并重验。F3 保留头像 `filter:none`，恢复整行深度透明度，昼夜近三句均为 .62/.44/.29，历史第 1/4/7 条均为 1/.82/.65；16 个样本按实际透明度与背景合成后的最大 RGB 误差 0.86（严格阈值仍为 2），四张 `T10-avatar-*-night.png` 已重拍；第 7 条采样正常滚至既有底部渐隐遮罩的不透明区，遮罩未改。F4 已同步 `docs/UI-DESIGN.md` 的 afternoon/evening，并原位更正上表四张 T10 与一张 T11 的说明。F5 返回按钮与内容同为 46px、焦点框贴合（`F5-back-focus-780x580.png`）；英文 1/2/回1 的单复数及中文标签均实际可见，完整文字、非零尺寸和透明度断言通过（`T11-english-interface.png`）。目视复核发现新增标签被旧 span 隐藏规则命中，已限定恢复标签显示并重验。本次补充仅改三个生产文件 `app.js`、`lake-redesign-main.css`、`lake-redesign-voices.css`，两个测试文件与三份文档（本文件、UI-DESIGN、LAKE-AUDIT），未改 Rust 或依赖；app.js 仍为 CRLF、裸 LF 为 0。测试改动理由：`app-flow.test.mjs` 新增四项覆盖 F1 字素/完整单词/表情/阅读进度及 F5 动态单复数，原断言保留；`test-ui-lake-round3.cjs` 按 F1/F2/F5 增加几何、实际运动和可见性断言，按 F3 明确收窄要求替换旧“祖先 opacity 全为 1”的断言，保留 filter 与严格像素比较、昼夜同深度及逐层递减检查。最终 Node 194/194、Rust 全工作区 545 通过/10 忽略、规定 17 套浏览器回归及 round3 16 组/57 图全部通过，fmt、严格离线 Clippy 与 git diff --check 通过；所有日志、逐张图映射/摘要、逐套退出码在 `target/lake-round3/followup/` 的 `results.json`、`browser-run.json` 及对应日志，26 个嵌入资源摘要见 `final-frontend-assets.json`，其中 12 个截图测试资源与最终源码一致。本轮要求的静态 CRT 构建成功：`target/release/danmakuvoice.exe` 为 19,765,248 字节，SHA-256 `ce9b8bc7e3006a454db11615a7cb59b96134db61dd9cadfecfea9bf6efe32739`（`build-artifact.json`）；独立 release 目录未替换。失败日志/截图、缩放诊断、标签修复前 57 图及中间构建均保留，最终结论只取最终回执。未 stash/reset/checkout、提交或推送；上述均为离线 UI 与本地构建证据，不扩展为原生 WebView2、真实账号、音频或 OBS 在线验收。

**2026-10-18 审查补充 F6–F7：两项均已做。** F6 已删除 OBS 高级页整个 `.lake-obs-advanced-foot`、`overlay.token.reset` 前端处理及确认弹窗，清理两份 CSS 中的三条专属规则和六条无引用英文词条；页面直接结束于开播联动设置，没有空页脚或尾部留白条。后端命令及 Rust 测试保留，启动、启用叠加层、端口回退的原同步路径和断言未改；UI-IPC 已注明“界面不再提供入口（2026-10-18 用户决定）”，BROADCAST 和 UI-DESIGN 同步，另两个入口按决定保留。F7 将所有不含汉字/平假名/片假名/谚文的整词整体保留，涵盖数字、AWSL2333 及其他文字；行数、平衡和字号改用 100/55 整数表示 1/0.55 视觉宽度单位，原 8/16 行数与 16/26 字号阈值不变，CJK、全角标点、表情图片计 1。最终复核补齐“”‘’…—六种中文常用标点为 1，ASCII 引号/点/短横仍为 0.55，无语言推断。英文准确为“Good evening / by the lake”，混排准确为“主播 晚上好 / Hello lake”，两条 10/16 位数字串不拆开；纯中文和标点与本次修改前函数精确比较 804 对、0 差异（`f6-f7/cjk-parity-with-punctuation.json`）。原字素节点顺序、160ms 逐字延迟、阅读进度及倒影逐字对齐保留，两尺寸逐字出现和 25%/75% 阅读位置通过。新增五图在 `target/lake-round3/followup/`：`F6-obs-advanced-night.png` 对应 F6 夜间高级页；`F7-text-english-780x580.png`、`F7-text-english-1040x740.png` 对应 F7 英文两尺寸；`F7-text-mixed-780x580.png`、`F7-text-mixed-1040x740.png` 对应 F7 混排两尺寸。测试改动理由：`app-flow.test.mjs` 仅按 F6 删除已移除的重置处理断言并把入口存在改为入口/页脚不存在，复制和测试弹幕断言保留；按 F7 新增六项覆盖精确两行、非 CJK 整词、宽度阈值、图片、纯中文和中文标点旧输出。`test-ui-obs-recovery.cjs` 将重置点击/确认/提示那一步及专属假数据分支替换为入口/页脚不存在和零重置调用，其他恢复断言保留。`test-ui-lake-round3.cjs` 按 F7 将旧按字数的预期改为宽度预期，增加数字/混合词/其他文字、精确断行与字号检查，并新增 F6 末尾几何与五图；原空格、动画、阅读和倒影断言保留。最终 Node 200/200、Rust 全工作区 545 通过/10 忽略、规定 17 套浏览器及 round3 18 组/62 图通过，fmt、严格离线 Clippy 与 git diff --check 通过；完整回执在 `target/lake-round3/followup/f6-f7/` 的 `node.log`、`rust-gates.json`、`rust.log`、`browser-run.json`、`results.json`、`final-verification.json`。62 张最终图、根目录五张副本的摘要一致，原 followup 根目录 57 张图保留且摘要未变；12 个截图测试资源与最终源码一致，`frontendDist` 的 26 项摘要在 `final-frontend-assets.json`。相对本次 62 文件保护基线，仅改四个生产文件（app.js、i18n-en.mjs、lake-redesign-obs.css、lake-redesign-settings.css）、上述三个测试文件及五份文档（本文件、UI-IPC、BROADCAST、UI-DESIGN、LAKE-AUDIT），详见 `own-changes.json`；14 个既有改动 Rust 文件及 Cargo 文件摘要未变，app.js 保持 CRLF、裸 LF/CR 均为 0。静态 CRT 构建成功：`target/release/danmakuvoice.exe` 为 19,765,248 字节，SHA-256 `2b61092d3554fb434aca383f57e49f94ce32eb8080966c105ccb9f9e286e1693`；独立 release 目录未替换。首次 focused 的旧入口断言失败日志、标点补齐前的完整通过证据和中间构建均保留，最终结论以标点修正后的复跑为准。未 stash/reset/checkout、提交或推送；这些是离线 UI 与本地构建证据，不扩展为原生 WebView2、真实账号、合成音频或真实 OBS 在线验收。

**2026-10-18 审查补充 F8：已做。** 生产修改仅为 `lake-redesign-main.css` 的 `.lake-word` 一行：保持 inline-block，改为 `white-space:normal` 并增加 `max-width:100%`，整词放得下时保持整体，超出正文框时才在内部按原字素换行；JavaScript、分词/字号算法、节点顺序、逐字延迟和阅读逻辑均未改。`docs/UI-IPC.md` 的 `overlay.token.reset` 备注已改为英文，明确界面入口已移除、后端命令保留。先以未修复 CSS 测完两尺寸八例，20 位数字适宽且不拆，另六例真实溢出；例如 40 位数字在 780/1040 宽时原右界为 782.375/1042.75px，超过正文框 535.5/714px，失败日志、截图、几何 JSON 和 focused runner 均保留于 `target/lake-round3/followup/f8/before-fix/`。修复后两尺寸的 20/30/40 位数字与 31 个 h 分别为 [20]、[26,4]、[26,14]、[22,9]；40 位最右字素为 533.21875/710.6875px，全部字素及可见行都在框内。原普通英文、混排、数字及纯中文断行断言继续通过；正文与倒影逐字几何差值不超过原有 0.25px，640ms 动画帧和 25%/75% 阅读进度通过。新增两图 `target/lake-round3/followup/F8-text-digits40-780x580.png`、`F8-text-digits40-1040x740.png` 分别对应两尺寸的 40 位数字换行。唯一测试文件改动是 `scripts/test-ui-lake-round3.cjs`：按 F8 新增八例实际字素盒/逐行左右边界、适宽词完整性、倒影、动画和阅读检查，并给原 F1/F7 适宽词增加真实宽度断言；不靠块边界或裁切判断通过，原断言未删除或放宽，单元测试无需改动。最终 Node 200/200、Rust 全工作区 545 通过/10 忽略、规定 17 套浏览器回归和 round3 19 组/64 图通过，fmt、严格离线 Clippy、git diff --check 通过。最终回执、八例几何、每套退出码与资源摘要见 `target/lake-round3/followup/f8/` 的 `results.json`、`f8-measurements.json`、`browser-run.json`、`final-frontend-assets.json`、`final-verification.json` 及各日志；64 张最终图和根目录两张副本摘要匹配，旧 followup 根目录 62 张图摘要未变，12 个截图测试资源与最终源码一致，26 项 frontendDist 资源均记录摘要。相对 62 文件保护基线，只改上述 CSS、验收脚本、UI-IPC 及本文件和 LAKE-AUDIT 共五文件，详见 `own-changes.json`；app.js、14 个既有改动 Rust 文件和 3 个 Cargo 文件摘要未变，CSS 保持 235 个 CRLF、裸 LF/CR 为 0。静态 CRT 构建成功：`target/release/danmakuvoice.exe` 为 19,765,248 字节，SHA-256 `0ae3259d211ce6680818a0480b419ce02497bd0f8ec9ae4d260c8c71d6ad54d6`；独立 release 目录未替换。未 stash/reset/checkout、提交或推送；上述为离线 UI 与本地构建证据，不表示原生 WebView2、真实账号、合成音频或真实 OBS 在线验收。

## 2026-10-18 商店文案、商店截图与 README 按水月界面更新

用户要求更新微软商店文案和展示图以及 GitHub 说明，并要求微软商店不要提到“豆包”和“哔哩哔哩”。

- **商店文案**：`docs/STORE-LISTING.md` 按水月重设计重写中英文简短介绍、描述、产品功能、版本新增内容和 9 条截图说明，删去已不存在的待读列表、控制坞、输出设备选择和平铺设置页。公开字段（截图前各节）检查无豆包、哔哩哔哩、B站、Bilibili、Doubao；搜索词沿用 10.1.3 处理后的通用词。审核说明只交给认证人员，用户确认保留 Bilibili，以便审核人员登录。审核说明删除了已失效的“通用 → 音频输出 → 播放测试音”路径，改写开播台默认状态和 OBS 段落；包版本和源码链接留占位符，打包时填写。`docs/STORE-PUBLISHING.md` 截图维护一节同步更新。
- **商店截图**：新增 `scripts/render-store-screenshots.cjs`。用全局 Playwright 1.64 与本机 Edge 离线加载实际 `crates/desktop/ui` 页面，脚本内虚构 IPC 提供观众、弹幕和声音（只有 Fish Audio、GPT-SoVITS、dots.tts 三种服务标签），固定时钟为周五 21:36／周六 15:20，阻断外部网络。每种语言截取 10 个状态，按 1040×740、2 倍像素；排版生成 `Claude outputs/store-screenshots/store-{zh-CN,en}-01…09.png`（1920×1080）。每张原始截图的可见文字、排版说明文字都断言不含上述五个名称，英文截图断言界面无中文；页面无脚本错误。完整运行结果：20 个截图、24 张排版图通过。
- **README**：`README.md` 中英文按水月界面重写亮点、三步上手、主界面、设置抽屉、小贴士；修正“商店包也使用该目录”为商店版使用应用数据虚拟化（与 `docs/PRIVACY.md` 一致），删去英文段已移除的主播 UID 入口和“名字旁显示音色标签”。`docs/images/` 换成同一脚本生成的 `hero-zh-CN.png`、`hero-en.png`（2400×1200）和 `feature-{reflection,voices,viewer,obs}.png`（1440×810），删除 `feature-spotlight.png`、`feature-rules.png`。README 可以写豆包和哔哩哔哩。
- **截图时发现的产品问题**（下面三项随后按用户要求修复，见本节末）：
  - 英文时长写成 “1 hours 24 minutes”（`lakeDuration` 不分单复数），截图改用 2 小时 14 分避开。
  - 观众卡片的 “@ TA” 在英文界面未翻译。
  - 水月界面不再调用 `renderAudioSettings()`，“播放测试音”入口已不可达；没有云端账号的审核人员听不到声音。
  - 版权行原写 “CurePirsm”。用户确认是拼写错误，正确为 “CurePrism”，中英文版权行已改。Partner Center 分配的包名和 PFN 里的 `CurePirsm` 是固定身份，不改。
- **证据边界**：截图是浏览器中的生产页面加虚构数据，不是原生 WebView2 窗口，也不是真实账号、语音服务或 OBS 的在线验收。商店提交前仍需在待提交构建上核对界面与截图一致。
- **随后修复（用户要求）**：
  - 英文时长：`lakeDuration` 在英文下区分 hour/hours、minute/minutes，中文不变；`app-flow.test.mjs` 新增单复数用例。
  - “@ TA” 改走 `t()`，英文为 “@ Mention”（`i18n-en.mjs`）。
  - 测试音：用户问审核是否真的需要。Microsoft Store Policies 10.3 要求产品可测试，需要登录的要在认证说明里提供可用账号；本应用的朗读要靠审核人员自己的语音账号，所以加回测试音作为保险。只放在“设置 → 声音”的空状态：一个声音都没有时，底部说明右侧出现安静的“播放测试音”，调用原有 `audio.test`（本地测试音，经真实解码器和 Windows 默认输出）；有声音后不显示。`test-ui-lake-voices.cjs` 新增点击断言。审核说明改为指向这里。
  - 顺带修复：后端静音时的报错“请先取消静音并调高主音量，再测试声音”与英文诊断表措辞不一致，英文界面会显示中文；`i18n-diagnostics.mjs` 补上原句。
  - 记录：`docs/UI-DESIGN.md` 声音一条补充空状态测试音。商店截图重新生成，英文截图检查新增 “@ TA”、“1 hours”、“1 minutes” 不得出现。
  - 验证（本机离线，全局 Playwright + 本机 Edge）：Node UI 单元测试 201/201；浏览器 `test-ui-lake-voices`（11 组）、`test-ui-localization`（10 个场景）、`test-ui-lake-redesign`（13）、`test-ui-moderation`（31）、`test-ui-lake`（21）、`test-ui-lake-settings` 通过。`test-ui-lake-round3` 首次在第 673 行失败：初次设置月亮滑动中途改窗口大小，`moving` 仍为 true，是动画时序检查，与本次改动无关；单独重跑 19/19 通过，记为时序不稳定。商店截图重新生成：20 张截图、24 张排版图通过。未运行 Rust、fmt、clippy 或完整回归；没有原生窗口或真实声卡验收。


## 2026-10-18 0.3.3 / Store 1.3.3.0 发布准备

用户明确授权将当前新版提交 Microsoft Store 并同步 GitHub，同时采用 Claude 已完成的中英文说明和展示图片。保留既有产品身份、公开资料与凭据边界，不改动其他项目。

- 同步 Cargo、Tauri 与两个工作区包锁版本为 0.3.3，MSIX 映射为 1.3.3.0。GitHub 当前公开 main 是本分支祖先，发布使用现有历史，不重建或强推。独立 release 目录中的旧 EXE/ZIP 保留。
- 采用 Claude 的中英文 README、6 张公开展示图和中英文各 9 张私有商店 PNG；公开商店字段继续不包含豆包、哔哩哔哩、B站、Bilibili、Doubao。英文短介绍缩为 166 字符；将逐字高亮准确描述为随播放进度亮起；审核源码链接填写 store-v1.3.3.0。重新生成 20 张原始图、24 张排版图，格式、尺寸、语言、禁用名称、页面错误和公开副本摘要检查通过。素材使用虚构资料与隔离浏览器 IPC，不代表真实账号、TTS 或 OBS 验收。
- fmt、严格离线 Clippy、Node 201/201、Python 打包 28/28、桌面 Python shim 3/3 通过。Rust 原始桌面及引擎全量回归遇到 4 项 Windows Os 1314：创建符号链接夹具时当前令牌缺少 SeCreateSymbolicLinkPrivilege；未更改测试或系统权限，原始失败保留。仅筛除这 4 个确切测试的工作区回归为 541 通过、10 忽略、4 筛除。正式发布前仍须 GitHub Windows CI 原始不筛选测试通过。
- 18 套浏览器原始回归中 17 套通过，包括 round3 的 19 组/64 图；received-personal-emotes 的 15 个功能检查已通过，但隔离网络断言检测到 Kaspersky 注入的 3 个被阻断 GET 而失败。原始日志和图片保留；支持的 Chromium 通道复核另行记录，不放宽断言或关闭安全软件。
- 本轮证据位于 target/release-0.3.3-20261018/validation/：各命令日志及退出码、browser-suites.json、store-metadata-validation.json、public-source-scan.json。当前源码启发式扫描命中的 12 处同一格式密钥均为测试模块中的显式虚构测试值；私有生成目录、数据库与凭据不纳入发布。
- 此记录时尚未构建正式包、推送 GitHub 或提交商店。后续必须核对干净提交的 EXE/审计包/完整源码/MSIX 配对、发布源码附件，并从 Partner Center 实际状态区分草稿、送审、认证与上架。商店签名包升级、SAC、真实声卡、账号、TTS 和 OBS 仍未完成验收。


**发布准备复核补充：** received-personal-emotes 在未修改脚本、未关闭安全软件的 Chromium 通道上也在完成全部 15 项功能检查后，因 3 个 Kaspersky 注入请求被隔离断言拦截而失败；两个环境均无页面 JavaScript 错误。维持 17/18 套浏览器门槛通过及这一环境限制，不记作全通过。原始记录与复核见 frontend-validation-summary.json 和对应失败材料。

首次正式构建已完成静态 CRT 编译、Windows 系统 DLL 导入检查、325 个 Rust 依赖许可收集且无许可阻塞；随后审计包检查发现 README 新增的 docs/STORE-LISTING.md 链接没有随审计材料复制，因而拒绝打包。已给 package-portable.ps1 增补该文档，保留首次失败日志与 staging；重新构建配对材料并运行原始 CI 后再发布。GitHub main 已同步新版源码及 README，但尚未创建 GitHub Release 或提交商店。仅本轮新建、尚未发布的版本标签将随打包修正提交更新；旧版本标签、历史源码与原始失败保留。

### 2026-10-18 发布与正式送审回执

- 冻结构建提交为 `ba89d5793b9d64ac2b387e9238998d58b148edb0`；`v0.3.3` 与 `store-v1.3.3.0` 均指向该提交。正式包、完整源码与审计材料重新构建成功，源码配对、原始依赖许可、单 EXE/FFmpeg 启动 smoke、MakeAppx 语义及 MSIX 全部 staged 字节校验通过。完整源码 ZIP SHA-256：`8bdc271bd153191a48a8a2e979aa4240eb5dff6376b0ad20e44aefa093778d68`；提交 MSIX SHA-256：`a7003da15db39250d917efdd288905ead22daa360b875c228a8f8039bfdec5f7`。
- [Windows CI 39106033309](https://github.com/Ghou133/DanmakuVoice/actions/runs/39106033309) 在上述精确提交成功：原始完整 Rust **545 通过、10 忽略、0 筛除**，本地因 Os 1314 失败的四个符号链接夹具测试在 CI 全部通过；Node 201/201、Python 打包 28/28、fmt、严格 Clippy、空 Cargo 缓存从解压源码离线重建及 MSIX 校验通过。本地浏览器仍准确记录为 17/18 套，Kaspersky 注入请求的隔离断言限制未被隐藏或放宽。
- GitHub [v0.3.3](https://github.com/Ghou133/DanmakuVoice/releases/tag/v0.3.3) 已正式发布并设为最新版；[Store 1.3.3.0 对应源码](https://github.com/Ghou133/DanmakuVoice/releases/tag/store-v1.3.3.0) 已公开，两个 release 均仅提供完整源码与 SHA256SUMS，匿名下载地址及资产摘要已核验。README、新文案与六张公开示例图已同步；内部 EXE、审计包和未签名 MSIX 未作为公开下载发布。
- Microsoft Partner Center 产品 `9P4DFD8HGN03` 的 **Submission 4 / `1152921505702161501` 已正式送审**。实际上传包为 x64 Desktop `1.3.3.0`，上传后状态 Validated；保持固定包身份与 Publisher CN。再次检查实际 MSIX：唯一权限为 `runFullTrust`，没有 `unvirtualizedResources`、文件/注册表虚拟化退出或豁免、`broadFileSystemAccess`，StartupTask 默认禁用，延续已通过 1.3.2.0 的权限修正。
- 中英文说明、短介绍、更新说明、各 12 项功能、各 9 张 1920×1080 PNG 及九条对应标题、CurePrism 版权与开发者字段已保存并重新加载逐项比对。18 张图片在页面内部计算完整 data URL 长度与 FNV-1a 校验值，按语言及 01–09 顺序全部匹配本地原文件；页面图片均加载完成。初次导出的大 data URL 被工具限长而产生的截断 PNG 保留为失败材料，未用作像素证据。两套既有七个通用搜索词、免费价格与市场保持原配置。
- 审核说明已保存并重新加载核验，含新的“设置 → 声音”空状态测试音路径、权限复核、精确源码提交/下载链接/摘要；不含开发者登录凭据。后台实际回执为 **正在认证更新：提交完成、预处理进行中，认证与发布未开始**，且显示“产品在通过认证后立即开始发布”。这不表示认证通过或 1.3.3.0 已上架；商店当前线上版本仍是先前 Submission 3。
- 本轮证据保存在 `target/release-0.3.3-20261018/`：`ci-39106033309-success.log`、`ci-39106033309-summary.json`、`packaging-results.json`、`store-permission-recheck.json`、`github-publication-result.json`、`store-upload-proof-validation.json`、`store-submission4-confirmation.txt` 与 `store-submission4-proof.jpg`。商店签名安装/升级、SAC、真实声卡、直播账号、TTS 与 OBS 在线验收仍未完成，不由构建和送审替代。


## 2026-10-18 商店版任务栏蓝框原因核查

用户要求查明任务栏标志有蓝框、应用自绘标题栏没有的原因；本轮仅调查与记录，未修改图标、打包脚本、已安装商店包或运行中的应用。

- 当前运行进程来自 WindowsApps 的商店版 1.3.3.0（CurePirsm.334999D231AD4_srm51y1gxbpqm!App）。已安装 AppxManifest 与源码 scripts/package_msix.py 一致，VisualElements 指向 Assets/Square44x44Logo.png，BackgroundColor 为 transparent；实际 Assets 仅含 StoreLogo、Square44x44Logo、Square150x150Logo 三张 PNG，没有 targetsize、altform-unplated 或 altform-lightunplated 资源。
- 用户截图蓝框为 #0078D4，共 368 像素，范围 x=26..73、y=12..59；恰好是 48×48 外框减去 44×44 内部，即四边 2px。Shell 应用属性 System.Tile.Background 实际为 4292114432（0xFFD47800，RGB #0078D4），与截图一致；System.Tile.SmallLogoPath 指向该 44px 包资源。已安装 44px PNG 与源码 SHA-256 一致。
- UI 的 logo.png、包内 44px PNG 以及 ICO 全部九种尺寸均无 #0078D4 像素。标题栏由 index.html 的 logo.png 和 lake.css 的 5px 圆角绘制；原生窗口 main.rs 的 apply_window_icons 仅加载 EXE 图标并设置 WM_SETICON，没有绘框。IShellItemImageFactory 的 ICONONLY 输出同样只有原始头像、没有蓝框；该接口不模拟任务栏的底板合成，不能作为修复验收。
- 结论：证据定位到 MSIX 图标资源缺项造成 Windows Shell 补入强调色底板，蓝色在头像周围露出；自绘标题栏使用独立的前端图片路径，因此显示正常。Microsoft 官方 app-icon-construction 文档明确说明缺少 targetsize/altform-unplated 会使任务栏和开始菜单出现额外 backplate。后续修复应补齐 Square44x44Logo.targetsize-N_altform-unplated.png 与浅色主题 lightunplated 等资源，并确保配对源码和打包路径都收录，随后在实际安装包的任务栏验证。
- 证据保存在 target/taskbar-icon-diagnostic-20261018/：installed-package.json、installed-AppxManifest.xml、shell-properties.json、diagnostic-summary.json、shell-icon-summary.json 和五种尺寸的 Shell 原图。未构建修正版、未安装或重启进程、未运行回归或作发布声明，未提交或推送。


## 2026-10-18 OBS 单表情、开播前改叠加层主标题、恢复暗角与历史弹幕清晰度

用户反馈（含主播实际直播截图）三件事：设置页 OBS 预览里表情包缩成小图；希望主界面 `TONIGHT’S TITLE — 网游 · 英雄联盟` 的分区位置改成编辑 OBS 叠加层主标题，少进设置；观众反馈“背景有点颜色就完全看不清字”，暗角（主播口中的“透明度”）被砍掉了，要求放回，并且放在预览下面、不塞进「高级」，还要考虑“历史弹幕看不清”。

- 单表情：原因是预览 CSS `.lake-obs-canvas .ovp-text .message-emote{height:1.3em}` 把 B站大表情也压回 1.3em；叠加层页面本身只在 `sticker` 标记时放大到固定 96 设计像素，单独一个小表情仍是 1.45em 行内小图。现在两边同一规则（`overlay.html` 的 `soloEmote`，设置页用 `helpers.mjs` 的 `soloEmote`）：一条弹幕只有一个可信表情时，行里只放这个表情，大小按位置——最新 88、上一条 56、最早 44 设计像素；`×N` 放在表情脚边；图片失败的占位图同尺寸。混排文字里的表情不变。单表情轮到的显示时长按最短 1.8 秒。醒目留言不受影响。
- 主标题：`renderLakeTranscript` 的 kicker 在叠加层启用时写 `TONIGHT’S TITLE — OBS · 主标题`，点击或聚焦回车原地编辑（`contenteditable="plaintext-only"`），回车或失焦保存，走已有的后端动作 `overlay.title.save`（只改标题，保留其他叠加层设置与令牌），Esc 放弃；空、超过 24 字或控制字符在本地拒绝并恢复；内容没变不写；保存失败按快照恢复。编辑期间每秒重绘不会覆盖草稿。叠加层未启用时 kicker 只写 `TONIGHT’S TITLE`。分区仍可在点大标题打开的原地编辑里看到和修改。
- 可读性：`OverlaySettings` 新增 `history_opacity`（0.3–1，默认 0.72，旧配置缺省取默认），`with_lake_design` 和保存合并不再把 `vignette` 固定为 0.6（旧版用户存过的暗角值会重新生效），两者都随 `config` 推给叠加层页面。叠加层按 `history_opacity` 设置最早一行不透明度，中间一行为 1 − (1 − 值)·3/7（默认仍是 1 / 0.88 / 0.72）。暗角超过 60% 后阴影 50%/78% 两档加深、文字加 2 设计像素贴身暗描边；60% 及以下与之前逐像素相同（亮背景探测截图除时钟外最大通道差 1）。OBS 页预览让出高度，下面两条发丝行滑条「暗角深浅」「历史弹幕清晰度」（步长 0.01，避免 0.72 被吸附成 0.70），拖动时预览同步、自动保存；`collectAutosave` 只在值存在时校验范围。「高级」页没有这两项。
- 文档：`docs/UI-DESIGN.md`、`docs/LAKE-REDESIGN-HANDOFF.md`（§3.6 kicker、OBS 页、撤回“暗角用默认值”）、`docs/UI-IPC.md`（新字段与不再固定暗角）。
- 测试改动：`helpers.test.mjs` 新增单表情判定；`app-flow.test.mjs` 两项原先固定“暗角已退役”的断言按用户新决定改为断言两条滑条在预览页、不在高级页，并新增范围校验用例；`test-overlay-retention.cjs` 新增“单表情按位置定尺寸、×N 在脚边、混排仍行内”和“暗角与历史清晰度到达页面、默认值保持原样”两项，CSS 摘要按本次美术改动重新固定为 `9911f413…d0f4`（DOM 摘要不变）；Rust `storage.rs`、`app_tests.rs` 同步新字段与不再固定暗角。
- 验证（本机离线，全局 Playwright + Chromium；证据在 `target/lone-emote-20261018/`）：Node `node --test` 202/202；`cargo fmt --all --check` 通过；`cargo clippy --offline --locked --workspace --all-targets -D warnings` 通过；`cargo test --workspace --no-fail-fast`：desktop 215 通过 / 2 失败，engine 325 通过 / 2 失败，四个失败都是测试里创建符号链接报 os error 1314（本机无创建符号链接特权），与本次无关；叠加层相关 Rust 测试 engine 7/7、desktop 35/35。浏览器：overlay-retention 21/21、overlay-reconnect、audience 14、broadcast-focus 5、broadcast 11、chat-send 46、emotes-alias、lake-recovery 16、lake-redesign-obs、lake-redesign 13、lake-round3 19 组、lake-settings、lake-voices 11、lake 21、localization 10、moderation 31、obs-recovery 16、received-personal-emotes 15、settings-stability 通过。未通过但与本次无关：lake-review 需要先跑 parity 渲染生成 `target/lake-parity/review.html`（本轮未跑 parity）；serif-fonts 缺少 `pngjs` 模块；spotlight-transition（No original 900 ms sink animation）和 viewer-layout（default voice must retain its natural pill width）用 `git archive HEAD` 导出的未改动文件运行同样失败。另用会话临时脚本（不在仓库）实测：kicker 点击编辑/回车保存/Esc/空与 25 字拒绝/失败恢复/重绘不吞草稿/键盘进入、叠加层未启用时只剩标签，深浅两色主题与 780×580 最小窗口；OBS 页两条滑条对齐、拖到 100% 时预览变量与两次 `overlay.save` 都带上新值；亮色背景下 HEAD、默认 60%、100% 三档对比截图。
- 未做：真实 OBS 浏览器来源、真实直播间与真实 B站表情 CDN 图片的在线验收；原生 WebView2 窗口里点 kicker 编辑未实测；未打包；未提交、未推送。本节之前的“商店版任务栏蓝框原因核查”一节是另一会话写入的，未改动。

## 2026-10-19 Claude 最新改动本地集成与编译

用户要求把 Claude 最新改动合并到本地并编译。本轮核对了全部分支及两个 `.claude/worktrees`：当前 `lake-redesign` 已包含两工作树的 HEAD `3f6479c`，最新生产改动实际位于主工作区原有的 16 个未提交文件中，内容为上节 OBS 单表情、主界面编辑叠加层标题、暗角与历史弹幕清晰度。完整保留原有任务栏蓝框调查记录；该调查仍没有图标修复代码。

- `trusting-lewin-72da4c` 干净；`suspicious-bassi-129026` 只有 10 月 14 日的旧 parity 测试和报告草稿。现行 parity 脚本已在 `453985e` 按新版界面整体替换，旧工作树没有独有生产代码，保留原状。集成前的完整工作差异保存在 `.git/claude-merge-20261019/pre-integration.patch`，不覆盖旧工作树。
- 本轮没有修改生产实现或依赖；整理现有改动并重新验证。`cargo fmt --all --check`、`cargo clippy --offline --locked --workspace --all-targets -- -D warnings`、JavaScript 语法检查通过；Node 全部 202/202，Python 包装测试 28/28。
- Rust 全工作区执行 `cargo test --offline --locked --workspace --no-fail-fast`，合计 541 通过、4 失败、10 忽略。四项失败均为创建测试符号链接时 Windows 返回 1314（当前令牌缺少所需特权）：`embedded_ffmpeg::tests::cache_directory_redirection_is_rejected`、`local_service::tests::service_log_redirection_is_rejected_and_rotation_preserves_link_targets`、`diagnostics::tests::redirected_log_file_is_rejected_before_open_or_clear`、`voice_library::tests::linked_version_roots_are_not_scanned`。这四个生产/测试文件不在本次改动范围，错误与上一节 Claude 记录一致；全量测试不能记为全部通过。
- 聚焦浏览器回归（headless Edge、隔离虚构 IPC）：overlay-retention 21/21、lake-recovery 16/16、lake-redesign-obs 15 项检查通过。
- 编译命令：`RUSTFLAGS=-C target-feature=+crt-static`，`cargo build --release --offline --locked -p danmakuvoice`；Release 首次编译成功用时 2m06s，合并到 main 后再次编译成功用时 2m03s，版本保持 0.3.3。可运行副本：`dist/claude-local-20261019/DanmakuVoice.exe`，19,787,776 字节，SHA-256 `eb45971cf592332a45c152f426a2d295a24e0115dea9398d0eae9dfa965a76da`；同目录保留 `SHA256SUMS.txt`。
- 对上述 EXE 运行 `scripts/smoke-portable.ps1 -ObserveSeconds 8` 通过：独立临时数据目录、禁用网络、限制 PATH、仅单 EXE 启动，SQLite/WebView2 初始化及固定哈希 FFmpeg 解压成功。测试未读取日常配置与凭据。
- 本轮日志与浏览器报告位于 `target/claude-merge-20261019/`（OBS 原始截图仍在 `dist/lake-redesign-obs-tests/`）。这是本地编译与离线/原生启动验证，不代表真实 OBS 推流、直播间操作、在线 TTS 合成、物理音频或商店验收；上述在线验收仍待完成。本轮没有推送、发布或更新已安装的商店版本。

- 本地 main 已从 3f6479c 快进到代码集成提交 eefde2a。切换分支时 Git 按仓库 .gitattributes 统一前端文件为 LF，因此又从最终 main 重新编译，并对最终 EXE 重跑相同隔离启动检查通过；最终构建与启动日志为 final-main-release-build.log、final-main-native-smoke.log。首次编译 EXE 保留为 target/claude-merge-20261019/pre-main-checkout.exe；以上公开给用户的路径和 SHA-256 已更新为 main 最终构建。


## 2026-10-19 OBS 主标题改用直播标题的原地编辑；记住的读法改成一整页、原地自动保存；去掉放弃修改提醒

用户试用 `f3d8bf5` 的构建后退回三处：kicker 里的 OBS 主标题点开是浏览器自带的可编辑文字（蓝色选区），不像点直播标题那样“原生”，保存后主界面重绘（字的动效重播）；「记住的读法」点一行会在列表中间展开挤在一起的编辑区，带「观众/词/表情」种类切换（切过去还沿用原来的观众名字）和保存/取消，看起来像进了另一页（滑入动效重播、要按两次返回），退出还弹「放弃未完成的填写？」。用户要求：这个软件不应该有放弃更改的提醒，填完就自动保存，并写进文档。

- OBS 主标题：kicker 里的主标题改成普通按钮，点开 `#onair-panel` 新的 `obs` 模式，与「改标题」共用同一套样式（`lake.css`、`lake-redesign-main.css` 中原 `[data-mode=info]` 规则改为 `:is([data-mode=info],[data-mode=obs])`，选择器权重不变，只有隐藏 kicker 的那条仍限于 info）：同一位置和光晕、其余淡出、倒影隐去、kicker 留在原处写 `TONIGHT’S TITLE — OBS`、大号衬线输入框、lilac 下划线、`n / 24`。没有取消/好了：回车或点别处保存（`overlay.title.save`），Esc 放弃，空或未改不写入也不提示，输入法候选的回车不提交。保存后只替换 kicker 上的文字：`renderLakeTranscript` 的签名只看“有没有 OBS 段”，文字在签名之外原地更新；`updateLive` 的渲染签名加入 OBS 标题，保存后立即更新而不是等 1 秒时钟。删除上一轮的 contenteditable 代码与样式。
- 记住的读法（`renderLakeReadings` 重写）：一整页，不再设置 `editor`，所以不算子页面——返回一次回首页，页面不重播滑入。三组（观众/词/表情）始终显示，各有数量和自己的「+」；点一行就在这一行原地编辑：同四列、同 44 px 行高（实测编辑行与展示行都是 44），读法变成带 lilac 线的输入框，观众在读法后面多一个声音选择，词的原文可改，观众名字与表情名不改。回车或焦点离开该行即保存（`rules.save`，观众声音走 `bindings.save/delete`，编辑保持原位置，新行插在本组最前），Esc 恢复且不关抽屉；新行没填完离开页面就放下，已有行清空读法视为没改。删除用行尾 ×，只移除该行。没有种类切换、保存/取消、`lake-reading` 表单和放弃提醒；空状态保留标题、说明和淡出示例，下面是三个空组。
- 放弃提醒：`allowLeaveSettings` 先保存正在编辑的读法行，再冲刷自动保存；未完成的手动表单直接放下，不再弹「放弃未完成的填写？」。设置页「刷新」直播信息不再问（刷新本来就是要读回 B站的标题和分区）；直播详情关闭时，填好的码率直接应用（`obs.bitrate.set`），不再问「放弃未保存的直播详情？」。规则写进 `docs/UI-DESIGN.md`（设置抽屉「填写与保存」）和 `docs/LAKE-REDESIGN-HANDOFF.md`（设计原则第 11 条、§3.6、§4.5 重写）。
- 测试改动：`app-flow.test.mjs` 中“未保存的 Fish 密钥必须明确放弃”改为“离开时不弹任何提醒、密钥仍不进入草稿”；`test-ui-lake-settings.cjs` 的读法流程改为断言没有编辑页（返回键仍是“返回设置”）、没有种类切换/保存/取消、回车保存、Esc 恢复且不弹提醒不关抽屉、离开行即保存、未完成的新行离开页面后不保存也不回来；`test-ui-emotes-alias.cjs`、`test-ui-received-personal-emotes.cjs` 改用表情组的「+」和回车。
- 验证（本机离线，全局 Playwright + Chromium；证据在 `target/readings-20261019/`）：Node `node --test` 202/202。浏览器：overlay-retention 21/21、overlay-reconnect、audience 14、broadcast-focus 5、broadcast 11、chat-send 46、emotes-alias、lake-recovery 16、lake-redesign-obs、lake-redesign 13、lake-round3 19 组、lake-settings（新读法流程）、lake-voices 11、lake 21、localization 10、moderation 31、obs-recovery 16、received-personal-emotes 15、settings-stability 通过；spotlight-transition（No original 900 ms sink animation）与 viewer-layout（default voice must retain its natural pill width）失败，信息与上一轮用未改动的 HEAD 文件运行时相同，不是本次引入；lake-parity、lake-review、serif-fonts 本轮未跑。会话临时脚本（不在仓库）实测：OBS 主标题 9 项（打开即同一编辑样式且无选区、回车保存后 `.lake-state` 与字节点仍是原来的 DOM、Esc、点别处、空/未改不写、输入法、保存失败、键盘进入、叠加层未启用只剩标签）；读法页编辑前后行高都是 44 px、点行不重建 `#settings-content` 也不触发 `data-nav` 滑入、选声音不收起行、回车保存绑定、新词插在组首；空页、浅色主题截图。Rust 本轮未改动，未重跑 fmt/clippy/cargo test。截图在 `target/readings-20261019/screens/`。
- 未做：原生 WebView2 窗口与真实直播间里的手感验收；未提交、未推送（本节改动在 `main` 工作区，基于 `f3d8bf5`）。

## 2026-10-19 设置其余流程按「不提醒放弃、填完就保存」核对：直播间号原地改、没填完的不拦导航

接上一节，按同一条规则（`docs/UI-DESIGN.md`「填写与保存」、交接 §1 第 11 条）核对 `app.js` 里其余设置流程。只改违反规则的地方，Rust 未改动。

- 直播间号：原来「换一个」设 `editor = { type: 'lake-room' }`，抽屉当成第二层（滑入重播、返回要按两次），再用「好了 / 取消」手动保存。现在原位改：「换一个」把大号数字换成同字体、同位置的输入框（lilac 下划线和光标、背后光晕，账号、状态行、「退出这个账号」淡出且点不到），回车或离开输入框即保存，Esc 放回且不关抽屉；空、没改、不是正整数或超出安全整数的号码直接放回，不写入也不提示。保存沿用原顺序（接收中先 `live.disconnect`，`live.save` 后 `live.connect`）；保存失败时也重连原来的房间（以前会停在断开状态），输入框保留草稿。保存只换这一格的数字，不重绘设置页。删掉 `lake-room` 表单、`lake.room.save`、`lake.editor.cancel` 和对应的 submit 处理；离开页面前先提交正在改的号码。
- 没填完的自动保存项不再拦导航：以前新加一行空关键词、清空声音名字、OBS 地址或端口填错时，返回、关抽屉、切换「高级」分组、切换声音行、OBS 预览与高级互切都会被挡住，只能补全或点「丢弃」。现在这些离开动作走 `flushAutosaves(true)`：填完的照常保存，没填完的直接放下（不保存、不留草稿，回来时是已保存的值）。停在本页做别的（如试听）时行为不变；后端真的保存失败仍保留草稿、重试和丢弃并挡住离开，这是文档写明的失败处理，不是放弃提醒。新加的空关键词行在输入前不算草稿，不再立刻显示「请检查未填…· 草稿已保留 / 丢弃」。
- OBS 预览里双击改主 / 副标题：不再全选（蓝色选区），光标停在末尾，沿用已有的 lilac 下划线和光标；主标题清空后直接放回，不再提示「请填写 1 到 24 字…」（与主界面 kicker 一致）。超长或含控制字符仍提示并放回（这里没有字数上限）。没有加光晕和其余淡出：改的是叠加层画面里的字，淡出其余部分就看不到它在画面里的样子；要不要做成和直播标题完全一样，待用户决定。
- 保留显式按钮、未改的（逐个核对）：`service-fish`（Fish 密钥「连接」：先联网验证再加密保存凭据，仓库规则禁止自动提交凭据；离开时不提示、密钥不进草稿已在上一节改好）；`fish-voice`（旧预设编辑器的「收藏 Fish 音色」，属于创建声音）；`broadcast-room`（主界面「改标题」写入 B站标题和分区，按交接 §3.6 保留「取消 / 好了」）；`migration-apply`（一次性导入，且 `renderDataSettings` 已无调用处）；`onair-bitrate`（写 OBS 配置，`onair.details` 与 `renderBroadcastPanel` 均无入口）。`alias`、`asset` 仍是 `editor` 子页面，但没有任何按钮能打开（`viewer.alias`、`asset.replace` 只剩处理代码和单元测试），未改，可作为死代码另行删除。其余 `editor` 子页面都不是只改一个值：添加声音及其服务连接（`voice-add` / `service` / `qr`，交接 §4.3 的单独一页）、直播间扫码（登录动作，返回即取消扫码）、OBS 高级（§4.4 子页）。删除声音、恢复高级默认、从备份恢复、退出账号的确认框是破坏性操作确认，不是放弃提醒。
- 测试改动（都为本节有意改动）：`app-flow.test.mjs` 新增 3 条——房间号没有编辑页 / 表单 / 保存取消、点「换一个」后 `editor` 仍为空且层级为 1；保存顺序（接收中断开—保存—重连，保存失败仍重连旧房间，空 / 未改 / 0 / 非数字 / 超出安全整数不写入，未接收时只保存）；离开时放下没填完的自动保存项、停在本页时仍保留。三条在改动前的 `app.js` 上都失败。`test-ui-lake-settings.cjs`：夹具的 `live.save` 按后端同步 `setup.room_id`、接收中改房间报错，补上 `live.connect`；新增房间号原地流程（返回键仍是“返回设置”、没有按钮、输入框与数字同位、其余淡出、Esc 放回不关抽屉、回车走断开—保存—重连、账号区 DOM 未重建、清空后点别处不写、改了直接返回也保存）和关键词音效（空新行没有状态提示；清空已有关键词后返回不被挡、不提示，回来是已保存的两条）。`test-ui-lake-redesign-obs.cjs`：预览主标题双击后没有选区、清空回车后放回且没有提示。
- 验证（本机离线，全局 Playwright；`NODE_PATH` 指向全局包，`DV_BROWSER_CHANNEL=chromium`；lake-settings、settings-stability、lake-voices、localization、emotes-alias、spotlight-transition 脚本自身固定用 Edge）：`node --check app.js` 通过；`node --test crates/desktop/ui/*.test.mjs` 205/205。浏览器两轮全部通过：lake-settings、lake 21、broadcast 11、settings-stability、lake-voices 11、lake-redesign-obs、obs-recovery 16、localization 10、emotes-alias、received-personal-emotes 15、lake-redesign 13、lake-round3 19 组、broadcast-focus 5、audience 14、moderation 31、lake-recovery 16、chat-send 46、overlay-retention 21、overlay-reconnect（第二轮在最终代码上重跑了前八个）。spotlight-transition（No original 900 ms sink animation）与 viewer-layout（default voice must retain its natural pill width）仍失败，信息与上一节在未改动的 HEAD 上相同；lake-parity、lake-review、serif-fonts 未跑。会话临时脚本实测：房间号输入框与数字同一位置，开 / 关编辑时该行高度都是 55 px、下面的状态行不移动，日夜两种主题外观正常；清空声音名字后切换声音行、返回首页都不被挡且不写入，同一脚本在改动前的 `app.js` 上切换声音行超时（被挡）。日志、截图和临时脚本在 `target/settings-flows-20261019/`。
- 未做：原生 WebView2 窗口与真实直播间里的切换房间验收（真实断开 / 重连）；未提交、未推送（本节改动与上一节一样在 `main` 工作区，基于 `f3d8bf5`）。

## 2026-10-19 删除设置里没有入口的旧编辑页与表单

接上一节：上一节为控制范围，把下列从任何按钮都打不开的湖面改版前编辑页留在原处。本节把它们和只为它们存在的代码一起删掉。基于 `main` 的 `d9b84c6`（已含本日前两节），在工作树分支 `claude/modest-mendel-1f3f82` 中改动；只动前端（`app.js`、`app-flow.test.mjs`、`i18n-en.mjs`、`styles.css`、`lake.css`、`lake-redesign-settings.css`），Rust 和后端命令未改。

- 复核方法：列出 `app.js` 里所有会渲染出来的动作——`data-action="…"` 字面量、`button()` / `iconButton()` / `pathField()` 的动作参数、各处 `data-action="${…}"` 的取值来源，再加上 `index.html` 和 `lake-scene.mjs`；逐一核对每处给 `editor` 赋类型的地方（`openViewerSettings`、`draft.resume`、标签页恢复 `tabEditors`、扫码完成后的跳转）。用本机 Biome 2.4.12 的 `noUnusedVariables` 只读对比改动前后：`renderBroadcastPanel`、`renderDataSettings`、`draftNotices` 都没有调用处。浏览器回归 `test-ui-broadcast.cjs` 本来就断言界面里没有 `[data-push-key]`、`onair.details`、`[data-broadcast-enable]`、`settings.bitrate`，并且从不调用 `obs.bitrate.*` 和 `bili.broadcast.credentials`。
- 删除（`app.js` 净减约 380 行）：
  - 别名编辑页：`renderAliasEditor`、`viewer.alias`、`aliasReturnContext` / `restoreAliasNavigation`，以及它们在关闭设置、`editor.cancel`、`settings.tab`、`openViewerSettings` 里的分支，`handleForm` 的 `alias`。观众卡片里原地改「读作」（`#viewer-alias`）不受影响。
  - 观众声音编辑页：`renderBindingEditor`、`viewer.voice`、`binding` 表单（`autoFormTypes`、`collectAutosave`、`mountAutosaves` 的编号处理、`handleForm`）、`binding.new/edit/delete`。通用的 `(preset|binding).(new|edit)` 处理一并删掉：它的 preset 一半永远执行不到，因为 `handleLakeVoiceAction` 先接走 `preset.new/edit`。观众卡片的声音选择（`viewer.bind`）和读法页里的观众声音不受影响。
  - 素材替换：`asset.replace`、`asset.delete`、`handleForm` 的 `asset`（本来就没有对应页面）。
  - 数据与迁移：`renderDataSettings`、`renderMigrationPreview`、`data.panel`、`migration.cancel`、`data.clear`（它唯一的按钮就在这页）、`handleForm` 的 `export` / `migration-preview` / `migration-apply`，以及 `dataPanel`、`migrationPreview` 状态。
  - 设置页开播台：`renderBroadcastPanel`、`broadcastPreview`、`updateBroadcastSettings` 的主体（它的容器 `[data-broadcast-body]` 只由 `renderBroadcastPanel` 生成；原来三处调用改为直接调 `updateObsSettings()`）、`broadcastInfoFields`、`broadcastFace`、推流码行 `broadcastPushRows` 和 `revealOrCopyCredentials`、`hidePushCredentials`、`broadcast.reveal/hide/copy.*/forget`、`#settings-obs-bitrate` 和 `settings.bitrate`、`renderSettingsBitrate`、`[data-broadcast-enable]` 开关的处理，以及 `refreshBroadcast` 里永不成立的 `settingsTab === 'live'` 条件。
  - 主界面「直播详情」：`onair.details`、`renderOnAirPanel` 的 details 分支和 `head()`、`readOnAirBitrate`、`onAirDetailsFields`、`saveOnAirForm`、`onAirBitrate*` 状态、`onair.bitrate.refresh`、`handleForm` 的 `onair-bitrate`、`onair.close` 里关闭时应用码率的逻辑、点击和输入监听里的 details 特例。`onair.close` 现在只关面板。
  - `draftNotices` 及只由它渲染的 `draft.resume` / `draft.discard`；`voice.reference.edit`。
  - `manualSaveFormTypes` 只剩 `service-fish`、`fish-voice`：去掉 `alias`、`asset`、`migration-apply`、`onair-bitrate`，以及 `broadcast-room`（设置抽屉里已没有这个表单；主界面「改标题」在抽屉外，有自己的处理）。`replacesSettings` 去掉 `asset.replace`、`migration.cancel`、`asset.delete` 和 binding；`preset.delete` 原来由正则覆盖，现在直接列出，行为不变。
- `i18n-en.mjs`：删掉 121 条只在被删代码里出现的文案。`t()` 找不到整句时会按短语替换，所以只删在剩余界面源码（`app.js`、`helpers.mjs`、`select.mjs`、`lake-scene.mjs` 等）里一处都不再出现的键；其余 1167 条逐条比对，未变。
- CSS：只有被删标记使用的 50 个类名（47 个带连字符的，加 `.editor`、`.details`、`.copied`）。`styles.css` 去掉 126 条规则或选择器（含 `@keyframes onair-copied` 和一个因此变空的 `@media`），`lake.css` 12 条，`lake-redesign-settings.css` 一个选择器；与仍在用的元素共用的规则只去掉失效的选择器，其余字节不变。
- 测试：`app-flow.test.mjs` 删除只走被删路径的 9 条（观众声音编辑页 1、`viewer.voice` 1、别名编辑页 6 条及其 `aliasContext`、设置页开播台 1）；开播人脸验证那条的断言说明改为不再提设置页自己的人脸区，断言本身未变。205 → 196。
- 保留与原因：
  - `renderPresetEditor`（含 dots、Fish、GPT-SoVITS 参考音频的旧编辑页，`preset`、`dots-preset`、`reference`、`fish-voice`、`fish-preset` 表单）同样打不开：除了已删的 `voice.reference.edit`，其余入口里 `tts.select`、`service.add_preset` 没有任何按钮，`service.prefer` 只由无调用的 `renderServiceCard` 渲染，`voice-audition.add` 只由无调用的 `renderVoiceChoices` 渲染，`preset.choose_service` 只出现在它自己的页里。但这些入口不在本次清单内，而且 `app-flow.test.mjs` 约 20 条测试用到这一族，其中几条也覆盖仍在用的默认声音和试听逻辑，需要改写而不能直接删，留待单独处理。
  - Biome 报告的其他无调用旧代码（`renderAbout`、`renderAudioSettings`、`renderAppearanceSettings`、`renderGiftMerge`、`dictionaryRows`、`previewEventForm`、`overlayMaskedUrl`、`liveTab` / `updateLiveTabs` 与 `live.panel`、只写不读的 `settingsDirty` 等）未动。
  - 后端命令 `obs.bitrate.*`、`bili.broadcast.credentials/forget`、`migration.*`、`data.clear`、`assets.replace` 未动。
- 发现、未改：`docs/PRIVACY.md` 写着可以在「设置 → 数据与关于」清除应用数据，但湖面改版后没有任何页面提供这个入口（唯一按钮在无调用的 `renderDataSettings` 里），本节又删了它的前端处理。若要保留这项功能，需要在湖面「通用」页新做入口（Rust 的 `data.clear` 仍在）。`docs/UI-DESIGN.md` 的「开播台」小节仍在描述已退役的设置页开播台。
- 验证（本机离线，全局 Playwright；`NODE_PATH` 指向全局包，`DV_BROWSER_CHANNEL=chromium`，部分脚本自身固定用 Edge）：`node --check app.js` 通过；`node --test crates/desktop/ui/*.test.mjs` 196/196。Biome 前后对比：没有新出现的未使用声明，未使用导入数不变，`noUndeclaredVariables` 没有报告（没有对已删函数的残留引用）。浏览器全部通过：lake-settings、settings-stability、lake-voices 11、lake 21、broadcast 11、localization 10、broadcast-focus 5、lake-redesign-obs、lake-redesign 13、lake-round3 19 组、lake-recovery 16、obs-recovery 16、emotes-alias、received-personal-emotes 15、audience 14、moderation 31、chat-send 46、overlay-retention 21、overlay-reconnect。spotlight-transition（No original 900 ms sink animation）和 viewer-layout（default voice must retain its natural pill width）仍失败；用 `git archive d9b84c6` 导出的未改动文件运行，失败信息完全相同。lake-parity、lake-review、serif-fonts 未跑。日志、改动前后的 Biome 报告和本节用的筛选脚本在工作树的 `target/dead-editors-20261019/`。
- 未做：原生 WebView2 窗口里的点验；未提交、未推送。

## 2026-10-20 Claude 旧设置清理、本地合并与新构建

用户明确要求清理并合并。本轮先保留 Claude 工作树原始差异 `.git/claude-cleanup-20261020/claude-original-cleanup.patch`，将 `claude/modest-mendel-1f3f82` 的原有七文件清理提交为 `f24cef5`，再快进合入本地 `main`。源工作树已干净；旧工作树和旧构建保留，未推送或发布。

- 原七文件清理（上一节的旧别名、观众声音、数据与迁移、设置开播台和直播详情页面）经独立复核：17 个已删函数在生产 JS/MJS/HTML 中没有残留引用；现行观众卡读作/声音绑定、默认声音、直播标题、OBS 连接与自动保存均保留。
- 继续清理截图中提到的不可达预设编辑器：移除 `renderPresetEditor`、`renderPresetCore`、`renderDotsPresetEditor`、`renderFishPresetEditor`、`renderReferenceEditor`、旧模型选择器及其表单/草稿/提交处理，以及只由旧页面生成的动作、`renderVoiceChoices` / `renderServiceCard`、专用 CSS 和 87 条不再使用的英文文案。实际声音新增和行内编辑仍走现行 `voice-add` / `lake-voice-edit`；`referenceRole`、`currentReference`、`loadVoiceEditorData`、参考音频读写、默认声音、试听和观众绑定共享代码保留。
- 有价值的旧业务测试改写到现行入口，包括豆包精确音色 ID、Fish 查找与收藏、dots 原子保存失败保留草稿/旧声音改名、参考文本并发、内联保存期间的新输入。迁移后 app-flow 原 113 项保留，另加两项回归，最终 115 项；全部前端 Node 测试 198/198。
- 参考音频保存沿用串行约束。独立复核发现 dots 排队保存若携带旧预设会覆盖期间已保存的新名字/语速；现改为执行时读取最新预设并校验 id/provider/connection/role。预设已删除、换连接或模型角色时停止写入。新测试实际阻塞首笔参考保存、排入第二笔、通过当前行内表单保存新名字/语速/音量，再放行确认新字段不会回退；删除/换连接/换角色也覆盖拒绝写入。
- 文档同步：`docs/UI-DESIGN.md` 明确现行新增/行内编辑入口，标明历史控件不再是当前功能，并纠正暗角和历史清晰度的现值；`docs/PRIVACY.md` 移除已不存在的“设置 → 数据与关于”清除入口和旧推流码显示/复制界面描述，改用现行通用备份、OBS 高级与开播联动路径。一键全量清除数据目前仍没有界面入口，后端命令保留；本轮未增加该功能。
- 检查通过：`node --check`、`cargo fmt --all --check`、`cargo clippy --offline --locked --workspace --all-targets -- -D warnings`、Biome `correctness/noUndeclaredVariables`、Node 198/198、Python 包装测试 28/28。
- Rust 全工作区 `cargo test --offline --locked --workspace --no-fail-fast`：541 通过、4 失败、10 忽略。失败仍为四个测试创建符号链接时返回 Windows 1314：embedded FFmpeg 缓存重定向、local_service 日志重定向、diagnostics 日志重定向、voice_library 链接目录；这些 Rust 文件没有本轮改动。未修改系统权限或跳过失败来宣称全量通过。
- 最终源码在独立副本 `target/claude-cleanup-20261020/final-source/` 上通过 19 套浏览器回归：lake-settings、settings-stability、lake-voices、localization、emotes-alias、lake、broadcast、broadcast-focus、lake-redesign-obs、obs-recovery、received-personal-emotes、lake-redesign、lake-round3、audience、moderation、lake-recovery、chat-send、overlay-retention、overlay-reconnect。脚本原生截图/报告在副本自己的 target/dist 下，支持 DV_TEST_OUTPUT 的报告及所有独立日志在本轮证据目录，避免覆盖以前的截图。`browser-group-1.json` 至 `browser-group-4.json` 记录全部 19 项退出 0。
- 另外两套仍失败：spotlight-transition 的 `No original 900 ms sink animation`；viewer-layout 的 `dark-zh-CN-1040-voices0 default voice must retain its natural pill width`。分别在清理前 `d9b84c6`、原清理 `f24cef5` 和最终源码上运行，失败信息一致，基线归档与日志全部保留。lake-parity、lake-review、serif-fonts 本轮未跑，不计为通过。
- 最终 Release 构建：`RUSTFLAGS=-C target-feature=+crt-static`、`cargo build --release --offline --locked -p danmakuvoice`，成功用时 2m02s，版本仍为 0.3.3。可运行副本 `dist/claude-local-20261020/DanmakuVoice.exe`，19,771,392 字节，SHA-256 `78361e6effc05663ee8c991b365a66e0c6533c9f919288d01fef7f6fadc9aaae`。同目录保留校验和及构建元数据。
- 对最终 EXE 运行 `smoke-portable.ps1 -ObserveSeconds 8` 通过：独立临时数据、禁用网络、限制 PATH、仅单 EXE，SQLite/WebView2 初始化与固定哈希内置 FFmpeg 解压成功。27 个生产前端/叠加层资源的哈希在验证与编译期间未变化，清单为 `production-manifest.json`。
- 证据目录为 `target/claude-cleanup-20261020/`。浏览器使用隔离虚构 IPC；原生检查仅为本地启动。真实 WebView2 手感、四服务在线合成/物理音频、直播间切换与真实 OBS 推流仍待实际验收，不能由上述构建与离线测试代替。本轮没有更新已安装商店版，没有推送或发布。

## 2026-10-20 Microsoft Store 0.3.4 / 1.3.4.0 更新准备

用户授权更新到微软商店。本次包含已合入 main 的 `eefde2a`、`d9b84c6`、`f24cef5`、`ce4dcae`：OBS 单表情与可读性、主标题原地编辑、记住的读法/房间号自动保存、旧页面清理，以及参考音频排队保存保护。

- 应用版本同步到 0.3.4（Cargo.toml、Cargo.lock 两个本地包、tauri.conf.json），映射商店 MSIX 1.3.4.0；产品身份与 runFullTrust 权限保持原样。
- 中英文“版本新增内容”和审核对应源码链接已更新到 `store-v1.3.4.0`。按原有规则，商店公开字段与图片不出现此前引起搜索词问题的第三方品牌词。
- 本地 fmt、严格 Clippy、Node 198/198、Python 28/28 通过。前一节 19 套界面回归保持为当前功能代码的证据；本轮仅改版本与商店文案。Rust 四项本机符号链接特权失败等待独立 Windows CI 复核，不能写成全量通过。
- 以当前生产页面重新生成中英文各 9 张 1920×1080 商店图，位于忽略目录 `Claude outputs/store-screenshots-0.3.4-20261020/`。生成脚本的外网阻断、品牌词与英文界面检查通过，并目视核对读法与 OBS 新界面；这些图片使用隔离虚构 IPC，不代表真实账号、在线语音或原生 WebView2 的验收。
- 正式构建与精确源码将在本次冻结提交上通过 Windows CI 验证，再发布配对源码并上传 Partner Center；此时尚未声称新版送审、认证或上架。验证与打包日志集中在 `target/release-0.3.4-20261020/`，先前所有本地构建与失败证据保留。

### 构建与商店草稿验证

- 冻结源码提交 `2f908fe9b7078e43dde8b1f1c5ffd316113c79e5` 已同步至 GitHub main。正式打包通过干净源码审计、EXE/源码配对、第三方许可证逐字节核对、独立临时目录原生启动检查与 MakeAppx 完整语义/包内容验证。构建产物位于 `dist/release-0.3.4-20261020/`，未公开上传 EXE 或未签名 MSIX。
- 待提交 MSIX 为 `store/DanmakuVoice-store-submission.msix`，11,953,997 字节，SHA-256 `684e73804516390e8a262787484f9ec336843ae4a5a27a0cdc4a5952030b6116`；配对完整源码 `DanmakuVoice-source.zip` 为 131,973,604 字节，SHA-256 `e28049bf566c2b0e755b7ea4c550f7533c7ddf6fd472757add08276a15c5cd58`。
- 从实际 MSIX 清单核对：版本 1.3.4.0，Identity `CurePirsm.334999D231AD4`、Publisher CN 保持原值；仅 `runFullTrust`，StartupTask 默认关闭，没有 `unvirtualizedResources`、文件/注册表虚拟化例外或 `broadFileSystemAccess`。
- Partner Center 实际确认此前 Submission 4 已上架；本次创建 Submission 5（`1152921505702175885`），1.3.4.0 x64 Desktop 包已上传、验证并保存，替代同设备范围的 1.3.3.0。中英文 0.3.4 更新说明、18 张新截图和认证测试说明已保存；重新打开两语言页面后，截图顺序、1920×1080 尺寸、加载状态以及完整 data URL 的长度/双校验值均与本地素材匹配。认证说明重新打开后保留新版本、源码提交及校验和，未填写任何审核凭据。
- 自动发布设置保持“认证通过后发布”。上述为已保存草稿的证据，正式送审和 CI 最终结果在后续记录；当前不能据此声称 1.3.4.0 已认证或已上架。

### 独立 CI 与对应完整源码

- [Windows 验证与 MSIX 打包 39353795931](https://github.com/Ghou133/DanmakuVoice/actions/runs/39353795931) 对冻结提交全部成功：fmt、严格 Clippy、Node 198/198、Python 28/28、Rust 545 通过/0 失败/10 忽略、真实最小 FFmpeg 解码、原生隔离启动、源码配对、第三方许可证核对，以及空 Cargo 缓存中从完整源码 ZIP 离线重新构建和 MakeAppx 完整包验证。四项本机因符号链接特权失败的测试在独立 Windows CI 通过；本机原始失败日志仍保留。日志为 `target/release-0.3.4-20261020/ci-full.log`。
- [store-v1.3.4.0 对应源码](https://github.com/Ghou133/DanmakuVoice/releases/tag/store-v1.3.4.0) 已公开，标签指向 `2f908fe9b7078e43dde8b1f1c5ffd316113c79e5`。仅提供配对完整源码 ZIP 和校验和文件，GitHub 资产摘要与本地上述源码 SHA-256 一致；未使用账号会话的源码资产 HEAD 请求返回 HTTP 200。公开源码不包含本地操作笔记、账号信息或凭据。

### 正式送审结果

- 2026-10-20 完成 Partner Center 正式提交。实际后台显示 `Update in certification` / `Product update: In certification`，对应 Submission 5（`1152921505702175885`）：Submission 完成，Pre-processing 进行中，Certification 与 Publishing 尚未开始。页面明确显示通过认证后自动发布；当前商店在售仍为此前的 Submission 4，不能将本次 1.3.4.0 写为已上架。
- 原始页面状态和截图保存在本机忽略目录 `target/release-0.3.4-20261020/store-submitted-dom.txt` 与 `store-submitted-confirmed.jpg`。本次验证覆盖构建、离线测试、原生隔离启动、素材和提交状态；真实签名商店包更新、SAC、物理音频、四服务在线合成、真实直播间及 OBS 推流仍需分别验收，不能由 CI 或送审成功代替。前述两项旧浏览器回归失败继续保留，不因 CI 成功而记成通过。

## 2026-10-20 B站普通用户进场播报后端

用户要求先实现普通用户进入直播间的播报，明确不改 OBS 叠加层 UI，并允许只读参考本机 `C:\Program Files\bililive\livehime`。本轮只改 Rust 后端、测试和现有文档，桌面与 OBS 的前端资源与本轮开始时一致；没有提交、推送、发布或替换已安装程序。

- 协议依据：只读检查官方直播姬 `7.30.0.9821/bililive.dll` 内嵌的 `entry_effect.proto`、`user_basic.proto` 描述，核对 `InteractWord` 的 uid/uname/msg_type/timestamp/trigger_time/is_mystery/uinfo 字段编号及公共用户资料结构。DLL SHA-256 为 `c2dc9d34fe888dd2526d2b5734eb5692a5aa0d170fc75bcc2a6ca21fb7a7faf9`。程序有独立的 `INTERACT_WORD_V2` 与 `ENTRY_EFFECT` 命令，以及 `voice_broadcast_enter`、attention、guard 设置名。`data.pb` 的 base64 包装和 msg_type 语义另与公开 `blive-message-listener` 源码交叉核对。简短字段、偏移、来源链接证据在 `target/entry-backend-20261020/livehime-protocol-source.txt`；未访问账号文件、凭据或运行进程内存，未修改直播姬。
- `EventKind::Entry` 独立于弹幕、礼物、醒目留言和上舰。`bilibili.rs` 接入旧 `INTERACT_WORD` 和新 `INTERACT_WORD_V2`，仅接受 `msg_type=1`；不要求勋章、大航海、消费或进场特效，关注、分享、`ENTRY_EFFECT` 等不生成进场语音。新 `bilibili/entry.rs` 只解码必要 protobuf 字段，沿用现有 base64 依赖，无新增依赖；限制为 64 KiB 解码体和固定嵌套层级，拒绝畸形长度、varint、wire type、UTF-8、控制字符和超长数据，未知字段安全跳过。直传、zlib、brotli 都进入现有收包链。
- 公共资料优先使用受控显示字段，不读取 `origin_info` 回填原始身份。匿名、风控事件清除 UID 和身份事件 ID；稀疏风控资料不回填未遮罩的姓名或头像，缺少可用匿名姓名时用“神秘观众”。只有可靠 UID 加平台 trigger_time/timestamp 才生成稳定事件 ID，不按显示名伪造身份。
- 规则新增 `events.entry_on`（默认 true，包括旧配置缺字段）和 `templates.entry`（默认 `欢迎{user_name}进入直播间`）。独立开关、模板长度/语法校验、保存和加载均已接通；欢迎语复用姓名读法、用户声音绑定和默认声音，仍受总 TTS 开关及现有调度队列控制。旧前端发送的 `rules.save` 若缺这两个字段，会保留已保存值，显式字段则正常更新；没有新增设置 UI，后续界面可通过现有 rules IPC 接入。
- 防重复：同一房间的同一可靠 UID 在 30 秒内只接受一次进场（不因重复事件滑动延长）；稳定平台事件 ID 沿用 120 秒有界去重。未知 UID 不按相同名字合并。暂停期间的进场仍登记已见身份，恢复不补播旧消息；停止会话清空队列和会话去重状态。进场不参与礼物合并，也不会触发普通弹幕的空正文过滤。
- OBS 隔离：Entry 不生成 overlay item 或 reading 状态；初次 Cards/Spine/SC 回放配额排除 Entry。内部 `recent_results` 按进场/其他事件各保留最多 100 条、总量最多 200，维持处理顺序，防止大量进场挤掉可恢复的弹幕历史。原始 `recent_events` 仍为 100 条，完整运行时历史机制不变。
- 验证：新增 **24 项测试全部通过**，涵盖新旧协议、匿名/风控、压缩帧、畸形输入、独立开关、旧配置兼容、名字/音色、UID 冷却、暂停/停止、缓存边界及 OBS 回放隔离。协议定向 40/40、规则定向 21/21、事件管线定向 7/7；最终 `cargo fmt --all --check`、`cargo clippy --offline --locked --workspace --all-targets -- -D warnings`、`git diff --check` 通过，Node **198/198**。
- 完整 `cargo test --offline --locked --workspace --no-fail-fast` 为 **565 通过、4 失败、10 忽略、0 筛除**。失败仍是 `embedded_ffmpeg::cache_directory_redirection_is_rejected`、`local_service::service_log_redirection_is_rejected_and_rotation_preserves_link_targets`、`diagnostics::redirected_log_file_is_rejected_before_open_or_clear`、`voice_library::linked_version_roots_are_not_scanned` 创建符号链接返回 Windows 1314；已核对这四个源文件与 HEAD 无差异。未跳过失败或更改权限来宣称全量通过。日志保存在 `target/entry-backend-20261020/` 的 `rust-workspace.log`、`clippy.log`、`fmt.log`、`node-tests.log` 和聚焦日志。
- 验收边界：本次为静态协议来源核对及离线夹具/队列/IPC 验证，**尚未验证真实直播间入场推送、在线 TTS 或物理出声**，也没有重新构建 Release。只能播报 B站实际推送的入场事件，不从观众计数推断入场，也不保证平台为每一个进入者完整发送事件。本次不改线上版本或商店送审状态。


## 2026-10-27 0.3.5 / Store 1.3.5.0 发布准备

用户授权同步最新主分支并更新 Microsoft Store。GitHub 远端 main 经联网核对已指向本地 `bfe086857326f84c190cec88cdbb3f1da779a45e`；该提交的 Windows CI 40493021679 已成功。准备将应用版本递增至 0.3.5、商店包版本 1.3.5.0，并更新中英文版本说明。此时尚未完成新版构建、源码发布或商店送审；Partner Center 登录和实际产品状态仍需核对。真实直播、在线 TTS、物理音频及签名商店包升级不由离线 CI 证明。

- 发布前复核：新增直播设备标识的本机 DPAPI 保护、跨登出保留、发送给平台和删除范围已补入隐私说明。商店更新说明不再声称未经实播验证的人脸验证效果。GitHub Actions 40498090308 首次运行在下载 FFmpeg 官方源码时出现 TLS 连接重置（curl 35），Windows 作业未执行；对同一提交的重跑及最终冻结提交的 CI 需分别核实，不将失败视为通过。

### 2026-10-27 本地发布材料复核

- 冻结构建提交 `306ca4e61993c8ed98b99f8e299d7fa3fa32828f`。首次本地打包因主工作树 `Cargo.lock` 为 CRLF 而 Git 源码为 LF，源码配对检查拒绝；失败材料保留在 `target/release-0.3.5-20261027/`，未降低检查标准。
- 另用干净 LF 检出，打包前后 214 个跟踪文件与冻结 Git 对象逐字节一致；审计包、源码配对、325 项 Rust 依赖许可证副本、隔离原生启动、MakeAppx 语义及 MSIX 全部 staged 文件校验通过。日志和独立核对见 `target/release-0.3.5-20261027-lf/`。
- 未签名提交包 `dist/release-0.3.5-20261027-lf/store/DanmakuVoice-store-submission.msix` SHA-256 `eb2a806bc1645ca47bef836717d031beffebe3e509ec05e6a17a987050510688`；完整配套源码 ZIP SHA-256 `1053f55bda765cfb31c9ec4e3b3596c861f4835ba1ca0b995a001c207d7428b5`。实际清单为 1.3.5.0、既有产品身份、x64、仅 runFullTrust、StartupTask 默认关闭。
- 精确提交的独立 Windows CI `40508725441` 当前仍在运行，商店后台尚未核对、没有上传或提交。离线打包不证明商店认证、签名安装升级、真实账号、在线 TTS 或物理出声。
- 补充源码可重建验证：将上述完整源码 ZIP 展开到独立目录，使用全新空 Cargo 缓存按项目脚本 `--offline --locked --release` 构建成功，校验 325 个 Windows 构建依赖和全部 504 个锁定 crate 档案；日志与退出码在 `target/source-offline-rebuild-20261027/`。初次准备检查误将源码提交标记当作裸 SHA，构建未启动即中止，原始错误同目录保留；复核标记后重建退出码 0。本机离线重建不代替独立 Windows CI 或商店验收。

### 2026-10-27 商店草稿与 CI 下载修复

- Partner Center 已确认 Submission 5 在商店上架；为本次 1.3.5.0 创建 Submission 6（1152921505702246771）草稿，并填写中英文版本说明。草稿尚未上传新包、尚未送审。
- GitHub Actions 40508725441 终态失败：交叉编译器安装最终成功，但 FFmpeg 官方源码下载再次被对端重置（curl 35），Windows 作业未运行。为可靠获取同一官方归档，脚本增加有界重试和镜像传输，保留固定源码 SHA-256、官方发布公钥指纹及分离签名校验；哈希或签名错误拒绝。模拟官方地址失败后从镜像取得的源码通过校验，完整 MinGW 构建产物的 SHA-256 与锁定值一致；错误归档和错误签名拒绝测试通过，Python 打包测试 28/28。证据位于 `target/ffmpeg-mirror-check/`。此修复改变源码提交，必须重新构建和配对商店包及源码，再取得新提交的 CI 结果。

### 2026-10-27 1.3.5.0 源码公开与商店送审

- 冻结构建提交 `48e683c0445102d93709d72abc0510e95fcd24cb`，本地干净 LF 检出的 216 个跟踪文件与 Git 对象逐字节一致，审计 EXE/ZIP、源码配对、325 项 Rust 依赖许可、隔离启动、MakeAppx 与逐文件校验通过。MSIX SHA-256 `2dadc55951293306045f4ad472eb4e8086d2d6ff5f2d5d49056a55002a0773cb`；配套完整源码 SHA-256 `b68224ea3456e7ac97f453a125c3ed467f35f5be8ddb45d5345cf826f2d105b8`；证据在 `target/release-0.3.5-48e683c-proof/`。
- [Windows CI 40528768086](https://github.com/Ghou133/DanmakuVoice/actions/runs/40528768086) 对冻结提交全部通过：Python 28、Node 198、Rust 574 通过 / 10 忽略，格式、严格 Clippy、FFmpeg 校验、原生隔离启动、源码配对与空缓存离线源码重建和 MSIX 核验通过。此前 CI 下载连接重置及本地首次换行符配对失败证据保留。
- [store-v1.3.5.0 对应完整源码](https://github.com/Ghou133/DanmakuVoice/releases/tag/store-v1.3.5.0) 已公开，标签指向冻结提交，发布资产摘要与上面源码一致，匿名 HEAD 返回 200。仅公开源码和校验文件，未公开未签名商店包。
- Partner Center Submission 6（`1152921505702246771`）的 1.3.5.0 x64 包由用户手动上传；用户确认三个重复包均来自同一文件，并授权移除两个草稿重复记录。保存后后台仅列出一个 1.3.5.0，产品概览显示 Validated；中英文版本说明及对应源码认证说明保存并复核。实际包身份、权限及启动项在本地 MSIX 清单核对，后台未提供上传文件 SHA-256，上传文件来源依据用户确认。
- 已正式提交认证，后台显示 **正在认证更新**：提交完成、预处理进行中，认证和发布尚未开始；通过认证后自动发布。此前 Submission 5 已在商店上架。新版本尚未证实认证通过、公开上架或商店签名安装及升级；真实直播、在线语音和物理出声也不由离线回归证明。
- 自动上传时浏览器授权审核拒绝了向 Partner Center 上传文件的动作，不能认定是具体扩展设置故障；用户手动上传后完成上述流程。Chrome 扩展的文件 URL 访问设置与站点授权可按 OpenAI 官方文档核查，是否修复须将来在明确授权的实际上传中验证。

## 2026-10-28 豆包登录过期误报为“服务未接受连接”

用户报告播报失败显示 `豆包 返回 HTTP 200：服务未接受连接 [DV-TD05]`。另一 Agent 核对端点：无效或过期登录在 WebSocket 握手阶段返回 HTTP 200 而非 101，响应体为 `{"code":710012001,"msg":"登录已过期，请重新登录"}`；原 `ws_error` 只看状态码，未读响应体。

- `dobao.rs`：握手被拒且状态不是 401/403/429/3xx 时，从 tungstenite 随响应头读到的响应体（兼容 chunked 分块包装）提取上游 `code`，与流内错误事件共用 `upstream_error` 映射。710012001 现报 `豆包 响应无效：登录状态无效，请重新登录（710012001） [DV-TD08]` 并置登录暂停，不再对每条弹幕继续用过期凭据请求；710022002、671000003 同理。远端 `msg` 文本不进入错误。空响应体、非 JSON 或 code 为 0 仍为原 `服务未接受连接 [DV-TD05]`。前端已识别该 710012001 文案并有中英文翻译，未改 UI。
- 验证：新增本地原始 HTTP 200 握手夹具和响应体分类两项测试；豆包定向 15/15，`cargo fmt --all -- --check`、`cargo clippy -p danmakuvoice-engine --all-targets -- -D warnings` 通过。引擎全量除已知 Windows 1314 符号链接权限的 `diagnostics::redirected_log_file_is_rejected_before_open_or_clear`、`voice_library::linked_version_roots_are_not_scanned` 外 351 通过、3 忽略，集成测试通过；这两项失败与本次改动无关，未跳过来宣称全量通过。
- 验收边界：仅离线夹具验证，**未用真实过期账号联网复现**，未重新构建 Release，未提交。用户仍需在应用内重新扫码登录豆包才能恢复播报。

## 2026-11-04 0.3.6 / Store 1.3.6.0 更新准备

用户要求检查本地最新提交，无阻断问题则同步 GitHub 并更新 Microsoft Store。检查范围是本地领先远端的 `6d43cde`、`79ec31a`、`c354a72`、`d0abc0f`：豆包过期登录诊断、扫码状态检查及确认跳转、设置页重新扫码引导、B站 `v_voucher` 开播前人脸验证。检查开始时工作区干净，`origin/main` 为 `4af3aaf`；从远端重新 fetch 后仍是该提交。

- 逐项复核新增风险验证解码、令牌处理、Cookie 跳转范围及前后端验证状态流；未发现可由现有代码与夹具确认的阻断问题。线上协议与真实账号结果仍需实测，不能把离线夹具当作成功开播或成功扫码。
- 在原 0.3.5 源码上，本机 `cargo fmt --all --check`、严格 `cargo clippy --workspace --all-targets --locked -- -D warnings`、UI 201/201、Python 28/28 均通过；`cargo test --workspace --locked --no-fail-fast` 为 584 通过、0 失败、10 项按项目条件忽略。无真实直播账号开播、豆包扫码、在线语音或物理出声验收。
- 应用版本准备升至 0.3.6、MSIX 1.3.6.0；Cargo/Tauri/锁文件和中英文更新说明已配套修改。商店公开文案仍不写第三方品牌名，审核说明指向待公开的 `store-v1.3.6.0` 对应完整源码。正式提交前须核对精确提交、独立 Windows CI、MSIX 身份与内容、配套源码公开及 Partner Center 实际状态。
- 版本递增后 fmt、严格 Clippy 再次通过。首次完整 Rust 回归在未修改的 `diagnostics::tests::rotation_is_bounded_and_only_uses_fixed_fields` 断言上偶发失败；单项重跑通过，随后完整回归为 584 通过、0 失败、10 忽略。失败没有被抹去；该测试的并发/文件系统偶发性未在本轮定位到稳定根因，独立 CI 仍需验证。

### 2026-11-04 独立 CI、配套源码与正式送审

- 冻结提交 `6af1c96ab1e6cab28c4777a319f03ffe4efd85c6` 已推送 GitHub main。[Windows CI 41853279881](https://github.com/Ghou133/DanmakuVoice/actions/runs/41853279881) 两个作业均成功：FFmpeg 官方源码与锁定哈希核验、版本与打包测试、格式、UI、严格 Clippy、Rust 全量测试、EXE/源码配对、空 Cargo 缓存离线重建、MSIX 打包与内容验证。正式构建来自该提交，未将本地首次偶发诊断测试失败抹去。
- 下载的 CI artifact ZIP 为 144,007,069 字节，CRC 正常；其 `SUBMISSION-README.txt` 标识应用 0.3.6、源码提交为上述完整 SHA、非开发快照。配套完整源码 `DanmakuVoice-source.zip` SHA-256 `3d46b37fb43fcd75a7d313431145651d6410130744d25103e8a40a27a4dc55d1`；未签名提交包 `DanmakuVoice-store-submission.msix` SHA-256 `bf3cc06cbe1d894756100026304e3ce53aaed192f0782663321af8274eaaecae`。二者与 artifact 的校验文件一致且 ZIP CRC 正常；源码内提交标记和 MSIX 内源码位置均指向同一提交。实际 MSIX 清单为 1.3.6.0、x64、既有包身份与 Publisher CN、仅 `runFullTrust`。证据文件位于 `target/release-0.3.6-20261104/`。
- [store-v1.3.6.0 配套完整源码](https://github.com/Ghou133/DanmakuVoice/releases/tag/store-v1.3.6.0) 已公开，标签指向冻结提交；GitHub 源码资产摘要与本地 SHA-256 一致，匿名 HEAD 返回 HTTP 200。仅发布配套源码和校验文件，没有把未签名 MSIX 作为普通用户安装包公开。
- Partner Center 产品 `9P4DFD8HGN03` 显示 Submission 6 已在 Microsoft Store 上架。本次创建 Submission 7（`1152921505702315166`），保存中英文 0.3.6 更新说明；沿用原有桌面截图、产品资料、年龄分级和认证通过后自动发布设置。认证说明更新为新版源码提交、公开链接及校验值，没有填写审核凭据。上传本地上述 CI MSIX 后，后台识别 1.3.6.0 x64、Windows Desktop，显示 `Validated`；保存并重新打开 Packages 时仅有该新包，旧 1.3.5.0 已从本次草稿替换。Partner Center 没有显示上传文件 SHA-256，文件来源依据本次选择的已核验本地路径与后台显示的版本/架构。
- 已点击“提交进行认证”。后台最终显示 **正在认证更新**：Submission 7 提交完成、预处理进行中，认证和发布尚未开始；页面明确“产品在通过认证后立即开始发布”。状态截图为 `target/release-0.3.6-20261104/store-submission-7-in-certification.png`。此时尚未证实微软认证通过、1.3.6.0 上架、签名商店包安装升级、真实账号人脸验证、豆包扫码登录、在线语音或物理出声；离线 CI 和送审不能替代这些验收。
# 2026-11-25 Store 1.3.7.0 准备

- 按用户要求准备应用 0.3.7 / MSIX 1.3.7.0，更新中英文版本说明与认证源码链接；商店公开更新说明使用通用措辞。修复提交 `a69141d` 的独立 Windows CI（运行 45455935366）正在进行，最终结果和新版本的配套源码、商店提交状态须以实际结果另行记录。
- 本地 `cargo fmt --all --check` 通过；未将此检查视为完整回归或真实账号、音频、OBS、商店签名安装验收。
- 冻结构建提交 `413af1dafa232b3c37fc0e8d723cf25da8e0bb36` 的 [Windows CI 45456720302](https://github.com/Ghou133/DanmakuVoice/actions/runs/45456720302) 全部通过，包括 fmt、全目标检查、离线回归、配套源码核验和 MSIX 打包。产物源码 SHA-256 `6545a562889b0006873d8137b3bf0fd5b111ff2ee7d43f7269c3e5d857d3f6e0`，MSIX SHA-256 `6ee199ed5584941d12942102df165fb33abc2aa9b6f9ccdab0ca4b02626a5c60`；[配套源码发布](https://github.com/Ghou133/DanmakuVoice/releases/tag/store-v1.3.7.0) 的附件摘要与本地清单一致。
- Partner Center 确认 Submission 7 已上架；新建 Submission 8（`1152921505702496138`），保存中英文 0.3.7 更新说明与审核测试说明。用户手动选择上述 CI MSIX 上传；后台识别 1.3.7.0、x64、Windows Desktop，保存后显示 Validated / Updated。后台未显示文件哈希，上传来源依用户确认。
- 已提交认证，后台显示 **Update in certification**：Submission 完成，Pre-processing 进行中，Certification 和 Publishing 尚未开始；通过认证后自动发布。尚未证实 1.3.7.0 认证通过或上架，也未完成商店签名安装升级、真实账号、在线语音、实际听音或 OBS 验收。

