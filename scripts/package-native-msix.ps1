#requires -Version 7
<#
.SYNOPSIS
Build the original Store application as an unsigned native submission from a
clean Git commit. Requires the pinned SDK license input, verified decoder source
materials and the locked Cargo archives. Does not install, sign or publish.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-f]{40}$')][string]$Commit,
    [Parameter(Mandatory)][ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version,
    [Parameter(Mandatory)][string]$FfmpegDirectory,
    [Parameter(Mandatory)][string]$WebView2Sdk,
    [Parameter(Mandatory)][string]$WorkDirectory,
    [Parameter(Mandatory)][string]$OutputDirectory,
    [switch]$ValidationOnly
)

$ErrorActionPreference = 'Stop'
$repo = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
function Assert-NativeStoreCheckout {
    $head = & git -C $repo rev-parse HEAD
    if ($LASTEXITCODE -or $head -cne $Commit) { throw 'Select the current Git commit by full ID.' }
    $changes = @(& git -C $repo status --porcelain --untracked-files=normal)
    if ($LASTEXITCODE -or $changes.Count) { throw 'Use a clean checkout for Store builds.' }
}
Assert-NativeStoreCheckout
$work = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($WorkDirectory)
$output = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDirectory)
foreach ($path in @($work, $output)) {
    if (Test-Path -LiteralPath $path) { throw "Choose an unused directory: $path" }
}
if ($work -eq $output) { throw 'Keep build and submission directories separate.' }
$ffmpeg = (Resolve-Path -LiteralPath $FfmpegDirectory).ProviderPath
$webSdk = (Resolve-Path -LiteralPath $WebView2Sdk).ProviderPath
if ((Get-FileHash -LiteralPath $webSdk).Hash -ne '56C9F26BDD07916A2D1949FB58A5C7E434DFA1173577DCA879206050C4E718DB') {
    throw 'The Microsoft.Web.WebView2 1.0.3800.47 SDK input does not match the pinned notice source.'
}
$sdkRoot = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits/10/bin'
$sdk = Get-ChildItem -LiteralPath $sdkRoot -Directory |
    Where-Object { $_.Name -match '^10\.0\.\d+\.0$' -and (Test-Path (Join-Path $_.FullName 'x64/makeappx.exe')) } |
    Sort-Object { [version]$_.Name } -Descending | Select-Object -First 1
if (-not $sdk) { throw 'A Windows SDK with x64 MakeAppx is required.' }
$makeAppx = Join-Path $sdk.FullName 'x64/makeappx.exe'
$build = Join-Path $work 'b'
$stage = Join-Path $work 'p'
$source = Join-Path $work 'DanmakuVoice-source.zip'
$app = Join-Path $work 'app-licenses.json'
$auth = Join-Path $work 'auth-licenses.json'
[void](New-Item -ItemType Directory -Path $work)
$priorOffline = $env:CARGO_NET_OFFLINE
$priorPy = $env:PYTHONDONTWRITEBYTECODE
$env:CARGO_NET_OFFLINE = 'true'
$env:PYTHONDONTWRITEBYTECODE = '1'
Push-Location -LiteralPath $repo
try {
    $inputs = @{
        Commit = $Commit
        OutputZip = $source
        FfmpegSourceArchive = Join-Path $ffmpeg 'ffmpeg-9.0.2.tar.xz'
        FfmpegCopying = Join-Path $ffmpeg 'COPYING.LGPLv2.1'
        FfmpegLicenseDescription = Join-Path $ffmpeg 'LICENSE.md'
        RequireCleanCheckout = $true
        NativePreview = $true
    }
    & ./scripts/package-source.ps1 @inputs
    $pin = (Get-FileHash -LiteralPath $source).Hash
    & python -B -X utf8 scripts/qa_native_licenses.py --output $app
    if ($LASTEXITCODE) { throw 'Main application notice inventory failed.' }
    & python -B -X utf8 scripts/qa_native_licenses.py --auth-dll --webview2-sdk $webSdk --output $auth
    if ($LASTEXITCODE) { throw 'Sign-in component notice inventory failed.' }
    # The source ZIP is the sole build input, including the empty-home test.
    $cold = @{ SourceZip = $source; Commit = $Commit; OutputDirectory = $build; SourceSha256 = $pin }
    & ./scripts/native-window/test-offline-rebuild.ps1 @cold
    $proof = Get-Content -Raw -LiteralPath (Join-Path $build 'offline-rebuild.json') | ConvertFrom-Json
    if ($proof.result -ne 'offline-rebuild-verified' -or $proof.commit -cne $Commit -or
        $proof.git_verification.result -ne 'exact-source-inputs-verified' -or
        $proof.source_zip_sha256 -ne $pin -or !$proof.build.empty_home_at_start -or
        !$proof.build.empty_target_at_start -or !$proof.build.locked -or !$proof.build.offline) {
        throw 'The selected commit was not verified in a new, offline build.'
    }
    Assert-NativeStoreCheckout
    $argsForAudit = @('-B', '-X', 'utf8', 'scripts/package_native_msix.py', '--commit', $Commit,
        '--version', $Version, '--source', $source, '--app-licenses', $app, '--auth-licenses', $auth,
        '--sdk', $webSdk, '--package', $proof.package_directory, '--fonts', $proof.sfnt_directory)
    & python @argsForAudit --stage $stage
    if ($LASTEXITCODE) { throw 'Native Store staging failed.' }
    $name = if ($ValidationOnly) { 'DanmakuVoice-validation-only.msix' } else { 'DanmakuVoice-store-submission.msix' }
    $msix = Join-Path $work $name
    $makeLog = Join-Path $work 'makeappx.log'
    & $makeAppx pack /d $stage /p $msix /no *> $makeLog
    if ($LASTEXITCODE) { Get-Content -LiteralPath $makeLog -Tail 25; throw 'MakeAppx validation failed.' }
    $json = (& python @argsForAudit --verify $msix) -join [Environment]::NewLine
    if ($LASTEXITCODE) { throw 'MSIX payload verification failed.' }
    $report = $json | ConvertFrom-Json -AsHashtable
    if ($report.source_sha256 -ne $pin -or $report.commit -ne $Commit -or
        $report.application -ne $Version -or $report.msix_sha256 -ne (Get-FileHash -LiteralPath $msix).Hash) {
        throw 'Provenance mismatch after packaging.'
    }
    if (!$ValidationOnly -and $report.version_order -ne 'newer') { throw 'A submission must increment the Store version.' }
    $report.validation_only = $ValidationOnly.IsPresent
    $report.build_from_verified_zip = $true
    $report.empty_cargo_home = $true
    $report.makeappx_sdk = $sdk.Name
    Assert-NativeStoreCheckout
    [void](New-Item -ItemType Directory -Path $output)
    foreach ($item in @($source, $msix)) {
        $copy = Join-Path $output ([IO.Path]::GetFileName($item))
        [IO.File]::Copy($item, $copy, $false)
        $expected = if ($item -eq $source) { $pin } else { $report.msix_sha256 }
        if ((Get-FileHash -LiteralPath $copy).Hash -ne $expected) { throw 'Output bytes differ from verified inputs.' }
    }
    $report | ConvertTo-Json -Depth 10 | Set-Content -LiteralPath (Join-Path $output 'submission.json') -Encoding utf8NoBOM
    Get-ChildItem -LiteralPath $output -File | Sort-Object Name | ForEach-Object {
        '{0}  {1}' -f (Get-FileHash -LiteralPath $_.FullName).Hash.ToLowerInvariant(), $_.Name
    } | Set-Content -LiteralPath (Join-Path $output 'SHA256SUMS.txt') -Encoding ascii
    Write-Host "Verified native $($report.msix_version) package for $($report.product). Unsigned. No submission performed."
} finally {
    Pop-Location
    $env:CARGO_NET_OFFLINE = $priorOffline
    $env:PYTHONDONTWRITEBYTECODE = $priorPy
}
