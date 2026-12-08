# PCM16 快速路径、设备环与可重复验证

本目录只放隔离测试工具，不运行服务、真实账号、声卡或麦克风。比较基线固定为本地 Git 对象 `ff2747b5bf40dc2666fde36343b77f6155193dc6`，不是查询线上 main。脚本从本地版本库创建临时克隆，将旧路径与候选实现编入**同一个测试二进制**，交替次序测量，全程 Cargo `--locked --offline`。保留并打印临时目录供检查。在 Windows PowerShell 7、已预装项目工具链与 Cargo 依赖缓存的本地克隆中运行：

```powershell
./crates/engine/tests/fixtures/native_pcm/measure.ps1 -Release
./crates/engine/tests/fixtures/native_pcm/measure-ring.ps1 -Release
$env:DANMAKUVOICE_TEST_FFMPEG = (Resolve-Path crates/desktop/embedded/ffmpeg.exe).Path
cargo test --locked --offline -p danmakuvoice-engine --lib ffmpeg::tests::
cargo test --locked --offline -p danmakuvoice-engine --lib wav::tests::
cargo test --locked --offline -p danmakuvoice-engine --lib audio::tests::
```

## 上线边界

| 来源或格式 | 进入新路径的必要条件 | 其他情况 |
|---|---|---|
| Fish Audio 的裸 PCM16；dots.tts、GPT-SoVITS 的受支持流式 PCM16 WAV | 1.0×；设备采样率与流一致；声道映射是 1→1、1→2、2→2 之一 | FFmpeg 仍负责重采样、其他声道映射和保调变速 |
| 豆包 AAC/ADTS、用户音效文件、校准音效 | 不走此路径 | 仍调用随包 FFmpeg |
| 未就绪的输出、取消、损坏的随包组件 | 不绕过现有设备、组件和生命周期检查 | 不改动 MSIX 组件安装、校验、许可以及对应源码义务 |

* 1→2 不是简单复制：两侧按 `1/√2` 等功率分配，之后才应用预设音量、削波；响度未用主观听感替代验证。
* 随包二进制对照：逐一覆盖全部 65,536 种 int16 输入，直接比较 f32 位模式（1→1、2→2 各 65,536 个输出，1→2 为 131,072 个）。覆盖分包、首包同时包含 WAV 头及数据、正负峰值和 >1 声音增益。测试用可读非 EXE 证明直通路径没有启动解码进程，用同类无效 EXE 证明其余映射、非 1×、AAC、不同采样率仍试图启动原解码器。流式出声发生在 EOF 前，回压/取消及首帧前后服务错误都有回归。
* 有限长度的 WAV `data` 块必须包含完整交错帧。基线用同一测试、同一合法 PCM16 格式头，仅声明奇数单声道字节或非四倍数双声道字节，旧版返回 `Ok([])`；修复后立即返回 `Truncated`。0 和 0xffffffff 两种服务端未知长度标记继续兼容。
* 音频环仍以完整帧进行原子入队、出队；1/2 声道用两样本帧，3–16 声道仍用原 16 样本帧。生产路径每个输入块、输出回调各分派一次，未给设备回调添加锁、分配或 I/O。原有 job ID、回压、取消、进度和空回调填静音语义保留。

## 测量定义

首包实验用 44.1 kHz 单声道、100 ms 合成测试数据，计时从调用真实 `play_tts` 到测试消费者首次观测到设备环的入队标记；消费者会核验全部 4,410 个样本。为单独测解码改动，两条路径均使用基线设备环。3 组预热后按顺序交替进行 31 对实验，P50 为排序第 16、P95 为第 30 个。**这是内存消费者首次观察时间，不是扬声器发声、真实 TTS 首声或整机应用启动耗时。**

设备环实验以全局分配器委托系统分配、仅在线程局部计数。每种声道用 96,000 帧（48 kHz × 2 秒），实测构造 test_writer 分配及释放；没有打开物理设备，数字也不是整个进程 RSS。单样本容量的对照扣除固定控制结构开销，逐帧断言窄帧堆增长少 56 字节、宽帧不变。最初基准错误地将固定控制结构也计入逐帧收益，断言失败；现有断言使用一帧/96,000 帧之差逐字节验证，并保留+128 B 的固定成本。在每种宽度另外做 99 对 480 帧入队+内存回调读取，对比全部 PCM 值；这不是驱动回调 deadline 或整机 CPU 占用率。

未验收：其他物理声卡/采样率组合、WASAPI 设备切换和断开、真实四服务端到端时延与听感、小时级连续实播。不凭一种格式移除 FFmpeg。
