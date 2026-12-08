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
