# 主播不可见的采集窗

## 兼容已有网页场景

「OBS 叠加层」的主操作为「打开透明窗」和「一键添加到 OBS」。要管理已有网页来源，点「兼容与高级」，默认关闭。无需启用网页来源就能使用透明窗。先保存更改，再用同页的「预览弹幕」试播。启用网页来源是显式操作。OBS 的浏览器来源自行加载网页，不要求在本程序的日常主窗中运行 WebView。网页账号授权仍按需加载独立组件。

普通入口在设置里的 OBS 页。每次启动默认关闭。主播在应用内看布局预览，观众画面由独立的 DanmakuVoice · Overlay 窗口提供。可以不登录、不打开 OBS、不启用网页来源直接试。网页来源和 OBS 连接各自独立，保留已有的设置与操作。

## 一键添加到 OBS

普通启动后跳过登录，打开「设置 → OBS 叠加层」。预览、透明窗和 OBS 连接分别有自己的状态。

- 只看播出画面时，打开透明窗即可。主播在设置里预览，桌面上无须摆放采集窗。
- 要把画面加到 OBS，先在本机 OBS 的工具菜单中启用 WebSocket 服务器，在应用中保存本机的端口和连接信息。选好要用的节目场景，点「一键添加到 OBS」。应用会打开透明窗，等待 Windows 收到画面，再通过本机接口把来源加到当前节目场景。工作室模式下请留意节目与预览的区别。
- 同名、同目标的原生来源可以在另一个场景中复用，已在本场景内的会保留原来的位置与大小。再次点击可能会把已隐藏的相同来源重新显示。同名异源、正在显示的同一采集窗或已有的可见标准网页来源会中止操作。若已新建但检查失败，可能留下一个隐藏的来源供检查。不会替用户删除已有来源。
- 关闭透明窗只停止本次输出，保留 OBS 场景。下次启动重新开启透明窗。原有网页配置可通过高级选项里的「添加网页来源」继续使用。两个来源显示同一内容时只保留一个可见。
- 使用 [obs-websocket 的创建来源请求](https://github.com/obsproject/obs-websocket/blob/master/docs/generated/protocol.md#createinput) 以及 [Windows 窗口采集](https://obsproject.com/kb/window-capture-sources)，按[完整标题匹配](https://github.com/obsproject/obs-studio/blob/33.0.3/libobs/util/windows/window-helpers.c#L436-L459)。窗口设置页不启动内嵌浏览器。独立的网页授权窗口仍按需加载。

## 更新画面与核对帧时间

画面按原尺寸绘制。程序保留上一帧绘制指令，逐个比较颜色、字形、形状和裁剪框。先合并旧位置与新位置，再留出字形取整和边缘抗锯齿的余量，只把变化区域的预乘像素读回原有位图，按 [Windows 分层窗口的更新区域](https://learn.microsoft.com/en-us/windows/win32/api/winuser/ns-winuser-updatelayeredwindowinfo) 提交。淡出与删除也包含旧位置。初次显示、尺寸或比例改变、图层变换不明时更新整幅。静止时不重复传输。透明窗和预览继续共用布局。

动画读取 [桌面合成时序](https://learn.microsoft.com/en-us/windows/win32/api/dwmapi/nf-dwmapi-dwmgetcompositiontiminginfo)，不可用时查询[当前显示模式](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-enumdisplaysettingsw)。只有动画进行时才复核刷新周期。消息唤醒、淡出到期和时钟跨分钟独立调度。避免在事件线程中循环等待上一次合成。若两处都未给出有效值，则保留原有绘制请求。

程序回调、Windows 捕获到不同画面、OBS 实际播出是三种观测。一份单独的 Windows 捕获探针只记录项目窗口的像素和系统帧时间戳，另跑性能样本，避免录制开销。不能把桌面标称刷新率或回调次数当作直播输出帧率。

实窗脚本 `test-overlay-motion.ps1` 同时检查第一条采集流的末帧和同一 HWND 重新开始采集的首屏。两条流都必须恢复等待状态。探针在读取像素后立即归还捕获帧，每次会话保存逐帧统计及最多 80 个原始文件。若变化超过 80 帧，保存前 79 与最后一个，编号沿用统计表。连续帧时序另走不录制模式。

## Windows 实现

- 第一次绘制时才显示已定位的采集窗。它在整个虚拟桌面的右沿之外，显示器变化后重算。禁止激活、鼠标穿透、无边框。独立隐藏的所有者不跟主窗最小化。使用所属弹窗样式，让根所有者和活动弹窗查询都指向独立所有者。隐藏所有者使用工具窗样式，采集目标自身保留为可见顶层窗口。
- 预览与输出复用 `paint_artwork`。首帧显示时确认 HWND、生成线程和窗口可见性。使用整个客户区，消除无边框阴影留下的顶边。原生绘制在交换前把预乘 BGRA 画面交给 [Windows 分层窗口](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-updatelayeredwindow)，首次提交成功后才通知放置操作。仅设置分层透明属性的旧实现曾在切换显示环境后出现全透明白色帧。
- 依据 [OBS 桌面窗口筛选](https://github.com/obsproject/obs-studio/blob/master/libobs/util/windows/window-helpers.c#L276-L295)、[扩展窗口样式](https://learn.microsoft.com/en-us/windows/win32/winmsg/extended-window-styles) 和 [任务栏窗口规则](https://learn.microsoft.com/en-us/windows/win32/shell/taskbar)。具体版本、显卡和采集方式仍需用真实 OBS 试。
- 失败原件在本轮证据根目录 overlay1。owner1、owner2 显示只有 GW_OWNER 仍会返回自身作为根所有者。owner3、owner4 和 rel-no-print1 记录先做 PrintWindow 会掩盖 Windows Graphics Capture 空白的现象。dwm1 另记录有可见子窗时 Win32 最小化会交给设置页一个不足标题栏高度的客户区，在调试构建触发负高度断言。dwm2 在独立测试档案启用重定向后依次采集标题、弹幕和醒目留言。owner6 使用了没有新增两列的旧探针，因此不能判为通过。owner7 使用新版探针。
- 测试只看项目窗口。检查所属关系、扩展样式和实际前台 HWND，不读取桌面其他任务或用系统级 Alt+Tab 枚举。验证这些前提与真实 Windows 采集，不推断所有桌面工具或所有 OBS 版本一定可用。

## 复跑

使用带 Windows 10/11 SDK 的 x64 MSVC、PowerShell 7。每次用新的输出目录，下面的变量分别指向干净交付 EXE 和本项目隔离证据目录。

~~~powershell
& .\scripts\native-window\build-capture.ps1 -OutputDirectory "$out\probe"
foreach ($mode in 'Direct','Account','Offline','Temporary') {
    pwsh -NoProfile -File .\scripts\native-window\test-overlay.ps1 -Exe $exe -Mode $mode -OutputDirectory "$out\$mode" -Probe "$out\probe\capture-overlay.exe"
    if ($LASTEXITCODE) { throw "采集失败 $mode" }
}
foreach ($form in 'wide', 'narrow') {
    & .\scripts\native-window\test-add-window.ps1 -Exe $exe -OutputDirectory "$out\place-$form" -Probe "$out\probe\capture-overlay.exe" -Narrow:($form -eq 'narrow')
}
& .\scripts\native-window\test-overlay-motion.ps1 -Exe $exe -OutputDirectory "$out\motion" -Probe "$out\probe\capture-overlay.exe"
~~~

探针仅接受目标 PID 的指定标题窗口。采集前不对透明窗调用 PrintWindow。记录分辨率、透明度分布、异常预乘像素、空角杂色和不同帧。界面标签、命中边界、主窗和子窗状态在每个 run 目录的 actions.jsonl 中。

## 本人用 OBS 试用

1. 在 OBS 创建空白测试场景，不推流。解压程序后启动，跳过登录。在设置里的「OBS 叠加层」按上面步骤一键添加。核对本次开启状态、来源与节目场景名。再点一次，同一场景应只有一个来源。
2. 也可以不用 WebSocket，单独打开透明窗。在另一个空白场景手动添加「窗口采集」，选择 DanmakuVoice · Overlay，采集方式选 Windows 10（1903 及以上），匹配优先级设为标题必须匹配，关闭捕获光标和音频。该采集方式[直接混合透明度](https://github.com/obsproject/obs-studio/blob/33.0.3/libobs-winrt/winrt-capture.cpp#L483-L519)，无需寻找额外的透明选项。放一块纯色背景在下方，检查边缘。
3. 在设置预览发一条测试弹幕和一条醒目留言，观察透明处、阴影、位置和读字。在无真实账号条件下可验证图层，不需要推流。最小化、收进托盘后分别观察，检查任务切换和任务栏。
4. 回到设置关闭透明窗。若 OBS 找不到窗口、画面不更新或背景不透明，请记录 Windows 与 OBS 版本、采集方式、显示器缩放和是否跨显卡。可另行使用原有网页来源。
