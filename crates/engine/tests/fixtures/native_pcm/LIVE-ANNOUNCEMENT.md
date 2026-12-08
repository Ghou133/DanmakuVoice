# 合成弹幕到播报：真实规则与内存音频验收

运行（不会打开应用窗口或物理声卡）：

```powershell
cargo test --offline --locked -p danmakuvoice-engine --lib live::synthetic::announcement_tests::tagged_synthetic_events_use_readiness_and_whole_announcement_path -- --exact
```

这条链路从现有合成 feed 送入带 `synthetic-1`、`synthetic-2` 的两个规范化弹幕，而非直接把预制任务插进队列。只有测试构建能让此 feed 使用自己创建并持有的临时配置目录和真实调度器；不接受旧版用户数据目录，不建 B 站房间连接，不接触实际账户。真实 dots.tts 适配器按其既有 `no_proxy` 设置，仅使用测试进程自己监听的 IPv4 回环随机端口。服务器只返回本测试生成的 WAV。

- 第一条绑定音色经过实际 `GET /health` 就绪判定，按播报模板发出指定内容；第二条使用默认音色，不多请求一次健康检查。两次 TTS 请求的全文和音色逐一比较。
- 同一个原始事件的标识、全部规范化字段、`Enqueued { job_id }`、实际执行器收到的任务、队列完成记录和内存播放样本都必须一致。两条消息各生成 480 帧不同振幅的 PCM，可发现对调或串音；没有实际音频设备或外部解码器。
- 第三条是按规则禁用的进场事件，必须保留在归档并标记过滤，但不能生成任务、音频或任何额外的传输请求。
- 测试通过不代表线上 TTS 账号、合成音质、真正的 B 站弹幕连接或物理声卡通过验收。发布功能仍按既有真机验收记录判断。

Windows Debug 本机精确执行：**1/1 通过**，0 失败、0 忽略，用时 0.07 秒（不含编译）。没有运行桌面程序或输出声音。

## QA 原生窗口的合成核心链路

显式编译 `qa-fixtures` 后，`--qa-core-flow` 使用同一个归档事件、队列任务和内存 PCM 核验。独立 `--synthetic-feed` 仍不接播报。普通预览不会编译这些命令入口。

以下是完整控件/引擎组合的**无窗口**复现：

```powershell
cargo test --offline --locked -p danmakuvoice-native --features qa-fixtures core_flow_host::tests::
cargo test --offline --locked -p danmakuvoice-engine --lib --features qa-fixtures live::synthetic::announcement_preview::tests::
```

- 原生控件离屏实际点击确认；恰好一个归档事件 `synthetic-1`，关联当前会话、实际 job ID 和 480 帧经过逐样本核对的非静音 PCM；调度器本身须记录同一 job 已完成。成功回执和弹幕一起发布，失败不会显示完成。
- 单独测试故意扣住本机假提供商的回复，在未收到 PCM 时停止旧工作；重开后即使复用了同一合成事件编号和队列任务编号，也拒绝旧会话标签。GUI 回归另在旧工作提交后暂停取回回执，确认退出会立即清掉旧状态。
- 这些是隔离夹具证据，不是实际登录、合成质量、首声设备时延或可听播放。视窗清晰度、朗读和物理设备另验。
