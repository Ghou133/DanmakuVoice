# FFmpeg 回压取消与下一条恢复

本地 Windows、已缓存锁定 Cargo 依赖时，后台执行：

```powershell
./crates/engine/tests/fixtures/native_pcm/check-cancel-recovery.ps1
# 可选：同一精确用例，以 release 优化配置重新验证。
./crates/engine/tests/fixtures/native_pcm/check-cancel-recovery.ps1 -Release
```

脚本从本机 Git HEAD 建立临时副本，只在该副本中注入测试观察点；检查历史上随包的 FFmpeg SHA-256。编译采用 Cargo 锁定/离线、最多两个并行作业，只运行一条精确测试。Windows 子进程走产品已有的受管 Job 与 `CREATE_NO_WINDOW`，不运行桌面程序，不打开声卡，不接触线上服务、真实授权或生产数据。

同一 512 帧内存环连续执行 12 次：合成 24 kHz PCM→48 kHz 触发实际 FFmpeg。不消费设备环，直到有界 transport 确实进入回压且内存环满。确认本次真实解码器仍运行，取消真实 token，验证播放返回取消、响应生产者释放、本次子进程已停止。使用从启动时取得的本进程子进程的 Win32 同步权限句柄，不按 PID 重查或扫描其他进程。旧 job 残帧渲染必须全静音，正常取消不能将 writer 标为断开。

每次取消后复用同一个环运行下一条 50 ms 合成片段，轮流走原生 PCM（48→48 kHz）或随包 FFmpeg（24→48 kHz）。验证输出正好 2,400 个帧，每个值符合恢复音频且不混入旧任务样本，进度记录为新 job 的 50 ms，外部恢复进程正常结束。每个等待有 1–2 秒上限，整条异步测试有 15 秒预算。

这里只验证固定 12 轮回压/取消的回归与恢复，不是长达数小时的连续直播或物理音频测试，也不测整个应用的句柄、内存稳定性。

## 已验收

Windows Debug，固定本地 HEAD `d27bc440d1fd75559f81bbfbc9b43536b5c94b7d`；注入用例 SHA-256 `96d07e6501f7b6105eb8c928ddda38a3c130b0b6c23a1a8b0c292d92f1842234`，随包 FFmpeg SHA-256 `8fb7ecc11f4f7a441ae7075a81c984289250b166e78dedf51900bbeb1a96ef4d`。

同一已构建的测试二进制执行 3 次，三次均 1/1 通过（0.90 / 0.96 / 0.94 秒，不含编译）。合计 **36 次**满环后取消真实 FFmpeg，回放恢复的 36 条中原生/FFmpeg 各 18 条。每一轮都确认 FFmpeg 已退出、响应生产者已释放，随后旧数据不再输出，新任务表现与预期一致。取消令牌触发至子进程停止及生产者释放的三次各自最长值为 13.504 / 14.787 / 14.239 ms。这些是这次合成内存场景的观测值，不是延迟承诺。未运行 Release、物理输出、真实服务或长时间实播。
