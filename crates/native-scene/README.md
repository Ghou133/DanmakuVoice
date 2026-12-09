# 原生湖面绘制（候选，不是完整产品验收）

本 crate 只消费显示数据；不取 Cookie/密钥，不打开用户数据库、不拉头像、不调用直播、OBS 或 TTS。业务状态与“这条字幕要不要第一次入场”属于窗口控制器。OBS HTML 不在迁移范围内。项目工程基线为本地 main `ff2747b5bf40dc2666fde36343b77f6155193dc6`。

## 交给宿主的接口

* `paint(painter, full_window, Scene)` 返回 `Layout`。所有坐标均为完整客户区的逻辑 dp；窗口自绘 40dp 标题栏时不要再扣一次。surface/deep 地平线分别为 476/740 与 96/740。白天/夜间使用原 CSS 渐变色标、山脊多边形、8 颗定点星、同一组 148 根状态波形；波形不代表 PCM。装饰层合成一张 indexed mesh。雾、倒影、云、鸟、流星和水纹由外部提供的展示时钟驱动。没有常驻线程、计时器或渲染轮询。减少动画时忽略 elapsed_secs。
* `paint_theme_transition` 在 950ms 内从天体点击位置圆形展开。超过时段直接绘制目标主题；只为越过边缘的三角形做多边形裁剪。转场帧调度由窗口负责。
* 真正的消息用 `layout_caption` 指定项目的 **Bold** 字体族，复用 egui 的布局/字体 atlas；自动按可见区域分 1 到 3 行。然后调用 `paint_caption` 两次投影同一个 galley，实现实际阅读高亮、逐字浮现、0.78 倍的镜像、横纹、渐隐和水面扰动。未匹配的播放时钟一律传 `None`，不要用界面时间推算已读比例；`matched_progress` 检查工作 ID 和已入队时长。`entrance_age=None` 表示已展示过，不能在切换窗口后重播。文字缩放、布局、样式和中英文/emoji 必须在两侧一起更新。白名单表情图片、文字高斯模糊和所有字面细节尚未完成综合验收。
* `GlassBackdrop` 用 native OpenGL 的当前应用 framebuffer 做纹理内复制、mipmap 和定数 25-tap 的 24dp 模糊，不做 CPU 读回。绘制顺序是湖面→遮罩→模糊→圆角 tint/border→控件；输入阻拦由宿主负责。每个 GL 上下文持有单独实例并在 on_exit 里 release。超出预算（8,388,608 像素、8192px 边或设备实际 MAX_TEXTURE_SIZE）、MSAA 或 GL 不支持时，保持玻璃色和内容可读。不要把这种回退报告成模糊成功。blur_available 报告最近一次实际绘制结果；没有绘制则为 None。
* `history_entry` / `history_list_rect` 直接消费一条借用的记录，点击返回 Response 而不是执行平台操作。传递已验证的头像 TextureId 或本地笑脸，不自造观众、计数、历史和权限。独立稳定 event key、游标分页、新消息锚点和弹层由控制器维护。

## Windows 可重复验证

离线场景和单测不需要账户。开发用旧版参照抓取脚本需要现有 Edge、Node + Playwright；差异工具只需 Python + Pillow。这些均不是原生主程序的运行时依赖。

```powershell
cargo test --offline --locked -p danmaku-native-scene
cargo clippy --offline --locked -p danmaku-native-scene --all-targets -- -D warnings
$env:NODE_PATH = (npm root -g)
node crates/native-scene/qa/reference.cjs target/native-qa/visual/reference-200 2
node crates/native-scene/qa/legacy-app.cjs target/native-qa/visual/actual-app
cargo run --offline --release -p danmakuvoice-native -- --night --scene-only --capture target/native-qa/visual/night-new.png
python crates/native-scene/qa/compare.py target/native-qa/visual/reference-200/dark-surface-1040x740.png target/native-qa/visual/night-new.png target/native-qa/visual/compared --dpr 2
```

capture 目标必须是新文件。reference 初始 1040×740 和最小 780×580，各自输出两个主题×两个深度。参数 2 表示 200% DPI 实际像素，其他环境改成实际比例。同一帧的两张 PNG 尺寸不一致时 compare 会失败，**不会重采样**。输出左参考右候选、6 倍放大差异图、分区域 MAE/RMSE 和通道阈值统计。不同渲染器的初次对照默认只报告指标，不擅自定通过线。稳定的同设备金样可以显式设置 `--max-mae`。QA 夹具的 HTTP 全部被拦截；模拟状态只进入测试。没有桌面全屏抓图。

## 这次实际看到的差别

在 Windows 200% DPI，Edge 158.0.4370.61 与原生 OpenGL framebuffer 都为 2080×1480，只有湖面、时钟零、无 UI。夜间首版图的月晕过宽，场景 MAE 5.153/255；按照 CSS 月晕采样修复后为 **0.736/255**。日间对应 **1.449 → 0.606/255**。这是静态场景，不是“99% 全产品一致”。原图和差异位于本地 target/native-qa/visual/{day-v2,night-v2}/。

真实旧 app.js + 离线虚构消息和队列：9 个字、55% 进度，对照 DOM 上下各 5 个已读、4 个未读，原文 x=94/y=329.47dp，两行，倒影 y=476dp。第一次夹具未模拟 Tauri 平铺字体 URL，旧 target/native-qa/visual/actual-app/ 不作为字体验收依据。修复 HTTP 映射后明确断言原版 DanmakuVoice Serif SC 的 700 字重加载成功，同时记录所有已加载字体；有效的原图、差图和分区数据见 target/native-qa/visual/actual-app-font-correct/。

v2 整窗 MAE 4.657/255，v3 4.036/255。v3 在真机解决同句错误单行、湖底标题盖住历史行的问题，但主刊头、署名、操作栏和底部状态尚未完整复刻。仅选名为 Bold 的原生字体仍不足以复现字重：上游三个 WOFF2 数据相同，Web 使用 wght 轴。修正后 layout_caption 显式提供 700 的变量轴，有专门测试；不能用低平均像素误差代替逐项验收。单帧不证明连续动画、焦点恢复或读音和真实音频同步。部分样式（SVG 湍流/高斯模糊、云与鸟、光晕轨迹、玻璃滤波）是原生近似，而非浏览器 CSS 的二进制等价实现。

## 动画相位对照（N74）

水上光带保留原 3s / 18dp 位移及两块背景在 262dp 高度的接缝，用有界网格近似 1dp 模糊和椭圆遮罩，同一批次绘制，不读回 GPU。默认 262dp 高度的光带网格最多 1,841 顶点，采样上限 512 行；相较之前增加顶点，未测得 GPU 性能收益。3 个涟漪按 9s 周期、原负延时及 CSS ease-out 生长，按实际 1dp 边框绘制。流星只在 17s 周期的 86%–95% 可见，按原位置绕中心旋转，补齐之前反向错置的轨迹。动态场景仍由宿主负责调度；静止与减少动态效果的模式仍冻结时间，不添加唤醒或定时器。后者还按原 CSS 保持涟漪完全透明；这与普通动效的 0ms 帧不同。

先前的 Windows Edge 158 (DPI 200%) 隔离 CSS timeline 记录：14.960s 流星不透明度 .9、左上角约 (257.87,73.89)dp；15.640s 不透明度 .385714、左上角约 (408.98,117.45)dp；1.8s 第一涟漪原缩放 1.93471、不透明度 .401583。测试锁定这些量与光带接缝。实现的模糊为近似值，正常动画不应以此前 0s 的旧静态 PNG 作为动态测试结果。

实际 OpenGL 逐帧截图须等待桌面窗口可使用时再做。硬件、毫秒相位、窗口 1040×740dp 与采样 DPI 均须一致。QA (非发行版本) 支持下列复跑路径；不要重用已冻结的截图：

```powershell
$env:NODE_PATH = (npm root -g)
$dest = 'target/native-qa/visual/n74-motion'
node crates/native-scene/qa/motion-reference.cjs "$dest/legacy" 2
# 旧候选可用本地 `40bd9f5`（确定性 QA 时钟已接好、早于 N74 渲染修改）。发行版没有此开关。
# 前后两个带确定性时钟的 qa-fixtures 可执行文件分别输出到 before/after。
New-Item -ItemType Directory -Force "$dest/before", "$dest/after" | Out-Null
$phases = 0,1800,14960,15640
foreach ($t in $phases) {
    & $candidate --night --scene-only --scene-time-ms $t --capture "$dest/after/native-night-$t.png"
}
python crates/native-scene/qa/compare-motion.py "$dest/legacy" "$dest/before" "$dest/after" "$dest/diffs"
```

对照脚本不对图像重采样，按固定原始坐标分别报告流星经过区、水面光带与两组涟漪的 MAE，并输出左旧版、中旧候选、右新候选的局部原始像素对照。当前 Rust 测试不启动窗口；这一轮尚未获得新候选逐帧的真机 GPU 对照，不能声称动态图像或整套 UI 验收通过。普通无事件前台停帧降低闲置绘制；旧版的湖景装饰仍连续播放。日常动效连续性的产品取舍和前台空闲 GPU 实测是两项独立验收，固定相位 QA 都不能代替。

## 主题揭幕网格开销

950ms 日夜切换仍在原有底图上按原顺序叠加目标场景。完全位于圆形遮罩内部的三角形复用顶点索引，边缘仍按 48 边形裁切和插值。只有当整个客户区位于该多边形的内切圆中，才跳过裁切，直接提交目标场景网格；窗口外仍由原来的 scissor 裁掉。

同一 1040×740 dp 离屏场景，点击 (850, 123)，由日转夜：237.5ms 目标图层从 12,818 个顶点降至 3,442 个；800ms 从 25,032 个降至原始夜景的 6,409 个。数据来自 Windows 上的 `theme_storyboard`，只统计目标图层的网格顶点，不代表实机 GPU 耗时或显存。没有引入定时器或跨帧缓存。用 `cargo test --offline --locked -p danmaku-native-scene --test theme_storyboard -- --nocapture` 可复核现有统计。

## 减少动态效果与普通 0ms 截图

减少动态效果遵循旧版 CSS 的 `animation:none`，不是将带负延时的动画停于 0ms。Windows 的独立无头 Edge 158.0.4370.61，1040×740 dp：三朵云中心 x 为 220/570/940，晨雾为 200/820，三只飞鸟均停在客户区外。第 74 根波形在闲置和播报时保持 42dp 原高，关闭播报时才为 1.68dp。原生端按这些基准构网，不新增重绘；普通截图冻结在指定相位但不隐式开启减少动态效果。既有正常 0ms 截图不应作为减少动态效果的基线。

`node crates/native-scene/qa/reduced-reference.cjs` 可复核以上 CSS 数值（与其他参考脚本共用本机 Playwright + Edge，临时空配置、离屏静态 DOM、请求全部阻断）。Rust 场景测试断言对应顶点，并对普通截图和减少动态效果分别走无窗口原生宿主。它们验证布局/绘制状态，不是新一轮 GPU 像素截图。

## 桥接历史的固定行模式

离线控制器桥接页也使用湖底的笑脸、字体、字号、底色和特殊事件金色文字。大量历史仍按索引虚拟化，不跨页排版：这一入口把正文限制为一行，固定行高 67dp，省略的原文可悬停查看；元信息保留原有归档序号（不是虚构的播放进度或本地时间）。整行可按同一个会话里的实际观众身份打开卡片，其礼物或上舰记录不再因为聊天正文字段为空而显示空白。QA 的有界页仍使用原多行正文布局。此变更没有接触静音私有接收窗口、网络头像、存储、登录或平台操作。
