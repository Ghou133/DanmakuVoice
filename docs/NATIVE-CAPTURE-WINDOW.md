# 主播不可见的采集窗

普通入口在设置里的 OBS 页。每次启动默认关闭。主播在应用内看布局预览，观众画面由独立的 DanmakuVoice · Overlay 窗口提供。可以不登录、不打开 OBS、不启用网页来源直接试。网页来源和 OBS 连接各自独立，保留已有的设置与操作。

## Windows 实现

- 第一次绘制时才显示已定位的采集窗。它在整个虚拟桌面的右沿之外，显示器变化后重算。禁止激活、鼠标穿透、无边框。独立隐藏的所有者不跟主窗最小化。使用所属弹窗样式，让根所有者和活动弹窗查询都指向独立所有者。隐藏所有者使用工具窗样式，采集目标自身保留为可见顶层窗口。
- 明确启用 Windows 分层重定向，保留源画面的逐像素透明度。使用整个客户区，消除无边框阴影留下的顶边。预览和输出复用 paint_artwork。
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
~~~

探针仅接受目标 PID 的指定标题窗口。采集前不对透明窗调用 PrintWindow。记录分辨率、透明度分布、异常预乘像素、空角杂色和不同帧。界面标签、命中边界、主窗和子窗状态在每个 run 目录的 actions.jsonl 中。

## 本人用 OBS 试用

1. 解压到可写目录后启动，跳过登录。在 OBS 设置页打开透明窗，确认本次已开启。
2. 在 OBS 的测试场景里手动添加「窗口采集」，选择 DanmakuVoice · Overlay，采集方式选 Windows 10（1903 及以上），开启允许透明，关闭捕获光标。不要把兼容网页来源重复叠在它上面。
3. 在设置预览发一条测试弹幕和一条醒目留言，观察透明处、阴影、位置和读字。在无真实账号条件下可验证图层，不需要推流。最小化、收进托盘后分别观察，检查任务切换和任务栏。
4. 回到设置关闭透明窗。若 OBS 找不到窗口、画面不更新或背景不透明，请记录 Windows 与 OBS 版本、采集方式、显示器缩放和是否跨显卡。可另行使用原有网页来源。
