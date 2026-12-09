# Local, isolated preview only. Never creates an MSIX, signs, installs, or publishes.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$OutputDirectory,
    [switch]$UseDynamicCrt,
    [switch]$QaFixtures,
    [switch]$NativeLoginTrial,
    [switch]$NativeReceiveTrial
)
$ErrorActionPreference = 'Stop'
if ($NativeReceiveTrial -and ($QaFixtures -or $NativeLoginTrial)) {
    throw '-NativeReceiveTrial must use a separate build from -QaFixtures or -NativeLoginTrial.'
}
if ($QaFixtures -and $NativeLoginTrial) {
    throw '-QaFixtures and -NativeLoginTrial must use separate preview builds.'
}
if (-not $IsWindows) { throw 'This build entry point is for Windows PowerShell 7 and MSVC.' }
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$output = [IO.Path]::GetFullPath($OutputDirectory)
if (Test-Path -LiteralPath $output) { throw 'Choose a new output directory; previous evidence is never overwritten.' }

function Get-CleanCommit {
    $status = @(git -C $root status --porcelain=v1 --untracked-files=normal)
    if ($LASTEXITCODE -ne 0) { throw 'Cannot read local Git status.' }
    if ($status.Count) { throw 'Commit or separate the checkout changes before building a source-identifiable preview.' }
    $gitId = git -C $root rev-parse --verify HEAD
    if ($LASTEXITCODE -ne 0 -or $gitId -notmatch '^[a-f0-9]{40,64}$') { throw 'Cannot identify local source commit.' }
    return $gitId
}

$commit = Get-CleanCommit
$target = 'x86_64-pc-windows-msvc'
$targetDir = Join-Path $root 'target/native-preview-release'
$variables = 'CARGO_TARGET_DIR', 'CARGO_NET_OFFLINE', 'CARGO_ENCODED_RUSTFLAGS', 'RUSTFLAGS'
$saved = @{}
foreach ($name in $variables) { $saved[$name] = [Environment]::GetEnvironmentVariable($name, 'Process') }
try {
    $env:CARGO_TARGET_DIR = $targetDir
    $env:CARGO_NET_OFFLINE = 'true'
    # Cargo prefers CARGO_ENCODED_RUSTFLAGS even when present but empty.
    # Set the effective source explicitly instead of relying on .NET's
    # handling of a null environment value to remove an override.
    Remove-Item Env:RUSTFLAGS -ErrorAction SilentlyContinue
    $env:CARGO_ENCODED_RUSTFLAGS = if ($UseDynamicCrt) { '' } else { @('-C', 'target-feature=+crt-static') -join [char]0x1f }
    $flags = @('build', '--release', '--offline', '--locked', '-p', 'danmakuvoice-native', '-p', 'danmakuvoice-doubao-auth-window', '--target', $target)
    if ($QaFixtures) { $flags += @('--features', 'qa-fixtures') }
    elseif ($NativeLoginTrial) { $flags += @('--no-default-features', '--features', 'native-login-trial') }
    elseif ($NativeReceiveTrial) { $flags += @('--no-default-features', '--features', 'native-receive-trial') }
    Push-Location -LiteralPath $root
    try {
        cargo @flags
        if ($LASTEXITCODE -ne 0) { throw "Native preview build failed ($LASTEXITCODE)." }
        $rustVersion = rustc --version
        if ($LASTEXITCODE -ne 0) { throw 'Cannot identify Rust toolchain.' }
    } finally { Pop-Location }
    if ((Get-CleanCommit) -cne $commit) { throw 'The build source changed while Cargo ran.' }
    $exe = Join-Path (Join-Path (Join-Path $targetDir $target) 'release') 'danmakuvoice-native.exe'
    if (-not (Test-Path -LiteralPath $exe -PathType Leaf)) { throw 'Expected Windows preview binary is missing.' }
    $authName = 'danmakuvoice_doubao_auth_window.dll'
    $authDll = Join-Path (Split-Path -Parent $exe) $authName
    if (-not (Test-Path -LiteralPath $authDll -PathType Leaf)) { throw 'Expected official sign-in component is missing.' }
    New-Item -ItemType Directory -Path $output | Out-Null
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
        @('@echo off', 'start "" "%~dp0DanmakuVoice-native-preview.exe" --account-profile') |
            Set-Content -LiteralPath (Join-Path $output $normalLauncher) -Encoding ascii
        $stamp['normalLauncher'] = $normalLauncher
        $launcher = '使用独立配置.cmd'
        @('@echo off', 'start "" "%~dp0DanmakuVoice-native-preview.exe" --local-profile') |
            Set-Content -LiteralPath (Join-Path $output $launcher) -Encoding ascii
        $accountLauncher = '打开账号引导.cmd'
        @('@echo off', 'start "" "%~dp0DanmakuVoice-native-preview.exe" --account-profile --setup') |
            Set-Content -LiteralPath (Join-Path $output $accountLauncher) -Encoding ascii
        $stamp['accountProfileLauncher'] = $accountLauncher
        $stamp['localProfileLauncher'] = $launcher
        $stamp['localProfileSetupRun'] = 'DanmakuVoice-native-preview.exe --local-profile --setup'
    }
    $stamp | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $output 'preview.json') -Encoding utf8NoBOM
    [PSCustomObject]$stamp
} finally {
    foreach ($name in $variables) {
        if ($null -eq $saved[$name]) { Remove-Item -LiteralPath ("Env:$name") -ErrorAction SilentlyContinue }
        else { [Environment]::SetEnvironmentVariable($name, $saved[$name], 'Process') }
    }
}
