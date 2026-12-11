param([string]$BinaryDirectory, [string]$OutputDirectory, [string]$Commit, [string]$RustVersion,
    [switch]$UseDynamicCrt, [switch]$QaFixtures, [switch]$NativeLoginTrial, [switch]$NativeReceiveTrial)
$ErrorActionPreference = 'Stop'
$target = 'x86_64-pc-windows-msvc'
$output = $OutputDirectory
if ((Test-Path -LiteralPath $output) -and (-not (Test-Path -LiteralPath $output -PathType Container) -or @(Get-ChildItem -LiteralPath $output -Force).Count)) { throw 'Output directory must be empty.' }
$exe = Join-Path $BinaryDirectory 'danmakuvoice-native.exe'
if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) { throw 'Expected Windows preview binary is missing.' }
$authName = 'danmakuvoice_doubao_auth_window.dll'
$authDll = Join-Path (Split-Path -Parent $exe) $authName
if (-not (Test-Path -LiteralPath $authDll -PathType Leaf)) { throw 'Expected official sign-in component is missing.' }
[IO.Directory]::CreateDirectory($output) | Out-Null
$deliveredExe = Join-Path $output 'DanmakuVoice-native-preview.exe'
[IO.File]::Copy($exe, $deliveredExe, $false)
$deliveredAuth = Join-Path $output $authName
[IO.File]::Copy($authDll, $deliveredAuth, $false)
$stamp = [ordered]@{
    officialSignInWindow = [ordered]@{
        file = $authName
        sha256 = (Get-FileHash -LiteralPath $deliveredAuth -Algorithm SHA256).Hash.ToLowerInvariant()
        bytes = (Get-Item -LiteralPath $deliveredAuth).Length
    }
    kind = if ($QaFixtures) {
        'Internal synthetic QA build, not a Store release candidate or upgrade'
    } elseif ($NativeLoginTrial) {
        'Opt-in local sign-in trial, not a Store release candidate or upgrade'
    } elseif ($NativeReceiveTrial) {
        'Opt-in private room receive trial, not a Store release candidate or upgrade'
    } else {
        'Isolated development preview, not a Store release candidate or upgrade'
    }
    sourceCommit = $commit
    target = $target
    rust = $rustVersion
    profile = 'release'
    crtModeRequested = $(if ($UseDynamicCrt) { 'dynamic MSVC CRT' } else { 'Rust +crt-static' })
    importAuditRequired = $true
    qaFixtures = $QaFixtures.IsPresent
    sha256 = (Get-FileHash -LiteralPath $deliveredExe -Algorithm SHA256).Hash.ToLowerInvariant()
    bytes = (Get-Item -LiteralPath $deliveredExe).Length
    offlineRun = 'DanmakuVoice-native-preview.exe --offline-engine'
    distribution = 'Local development use only. License/source and Store gates audited separately.'
}
if ($QaFixtures) {
    $stamp['qaCoreFlowRun'] = 'DanmakuVoice-native-preview.exe --qa-core-flow'
    $stamp['qaCoreFlowBoundary'] = 'Synthetic account and messages; no real service or speaker output.'
    $stamp['qaControllerLoginRun'] = 'DanmakuVoice-native-preview.exe --qa-controller-login'
    $stamp['qaControllerLoginBoundary'] = 'Internal simulated login with a fresh profile; no QR, real account, or live-room connection.'
    $stamp['qaControllerReceiveRun'] = 'DanmakuVoice-native-preview.exe --qa-controller-receive'
    $stamp['qaControllerReceiveBoundary'] = 'Local simulated sign-in and room reception; synthetic messages and in-memory history. No real account, live-room connection, speaker output, or OBS.'
} elseif ($NativeLoginTrial) {
    $stamp['nativeLoginTrialRun'] = 'DanmakuVoice-native-preview.exe --native-login-trial'
    $stamp['nativeLoginTrialBoundary'] = 'Fresh temporary local profile. Contacts Bilibili for QR sign-in and own-room lookup only after the user starts sign-in. No existing profile, live-room reception, TTS, audio output, or OBS. Local cleanup is not service logout.'
} elseif ($NativeReceiveTrial) {
    $stamp['nativeReceiveTrialRun'] = 'DanmakuVoice-native-preview.exe --native-receive-trial'
    $stamp['nativeReceiveTrialBoundary'] = 'Fresh temporary profile. Explicit sign-in contacts Bilibili for QR sign-in and own-room verification. A separate Start Receive action enables read-only reception only in that verified room. No existing profile, TTS, audio output, OBS, chat sending, moderation, or broadcast controls. Local cleanup is not service logout.'
} else {
    $normalLauncher = '启动弹幕语音.cmd'
    @('@echo off', 'start "" "%~dp0DanmakuVoice-native-preview.exe"') |
        Set-Content -LiteralPath (Join-Path $output $normalLauncher) -Encoding ascii
    $stamp['normalLauncher'] = $normalLauncher
    $launcher = '使用独立配置.cmd'
    @('@echo off', 'if not exist "%~dp0Offline\" mkdir "%~dp0Offline" || exit /b 1', 'start "" "%~dp0DanmakuVoice-native-preview.exe" --local-profile "%~dp0Offline"') |
        Set-Content -LiteralPath (Join-Path $output $launcher) -Encoding ascii
    $accountLauncher = '打开账号引导.cmd'
    @('@echo off', 'start "" "%~dp0DanmakuVoice-native-preview.exe" --account-profile "%~dp0." --setup') |
        Set-Content -LiteralPath (Join-Path $output $accountLauncher) -Encoding ascii
    $stamp['accountProfileLauncher'] = $accountLauncher
    $stamp['localProfileLauncher'] = $launcher
    $stamp['portableProfile'] = 'DanmakuVoice-native-internal'
    $stamp['offlineProfile'] = 'Offline\DanmakuVoice-native-internal'
    $stamp['portableRun'] = 'DanmakuVoice-native-preview.exe'
}
$stamp | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $output 'preview.json') -Encoding utf8NoBOM
[PSCustomObject]$stamp
