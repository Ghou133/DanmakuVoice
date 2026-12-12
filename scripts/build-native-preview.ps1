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
    $env:CARGO_ENCODED_RUSTFLAGS = ''
    if (!$UseDynamicCrt) {
        . (Join-Path $PSScriptRoot 'native-release-flags.ps1')
        $env:CARGO_ENCODED_RUSTFLAGS = Get-NativeReleaseFlags -Root $root -TargetDirectory $targetDir
    }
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
    & (Join-Path $PSScriptRoot 'write-native-preview.ps1') -BinaryDirectory (Join-Path $targetDir "$target/release") -OutputDirectory $output -Commit $commit -RustVersion $rustVersion -UseDynamicCrt:$UseDynamicCrt -QaFixtures:$QaFixtures -NativeLoginTrial:$NativeLoginTrial -NativeReceiveTrial:$NativeReceiveTrial
} finally {
    foreach ($name in $variables) {
        if ($null -eq $saved[$name]) { Remove-Item -LiteralPath ("Env:$name") -ErrorAction SilentlyContinue }
        else { [Environment]::SetEnvironmentVariable($name, $saved[$name], 'Process') }
    }
}
