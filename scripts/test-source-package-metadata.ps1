# Synthetic workspace only. cargo metadata --locked --offline, no build or app.
[CmdletBinding()]
param([string]$CargoPath = (Get-Command cargo.exe -ErrorAction Stop).Source)

$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'source-package-metadata.ps1')
$scratch = [IO.Directory]::CreateTempSubdirectory('DV source metadata ').FullName
$savedConsoleEncoding = [Console]::OutputEncoding
$savedOffline = $env:CARGO_NET_OFFLINE
$description = '超绝可爱弹幕姬 · 直播弹幕与语音播报'
$manifest = Join-Path $scratch 'Cargo.toml'
try {
    [IO.Directory]::CreateDirectory((Join-Path $scratch 'src')) | Out-Null
    [IO.File]::WriteAllText($manifest, "[package]`nname='source-meta-fixture'`nversion='0.0.0'`nedition='2021'`ndescription='$description'`n")
    [IO.File]::WriteAllText((Join-Path $scratch 'Cargo.lock'), "version = 4`n`n[[package]]`nname = 'source-meta-fixture'`nversion = '0.0.0'`n")
    [IO.File]::WriteAllText((Join-Path $scratch 'src/lib.rs'), '// fixture, never compiled')
    $env:CARGO_NET_OFFLINE = 'true'
    foreach ($codepage in @(936, 65001)) {
        [Console]::OutputEncoding = [Text.Encoding]::GetEncoding($codepage)
        if ($codepage -eq 936) {
            # Positive control: the former invocation's code-page-dependent
            # decode must actually fail or alter this known UTF-8 description.
            $naive = & $CargoPath metadata --locked --format-version=1 --manifest-path $manifest
            if ($LASTEXITCODE -ne 0) { throw 'Synthetic Cargo fixture could not be resolved offline.' }
            $naiveDescription = try { ($naive | ConvertFrom-Json).packages[0].description } catch { $null }
            if ($naiveDescription -ceq $description) { throw 'Legacy code-page negative control was not exercised.' }
        }
        foreach ($target in @('', 'x86_64-pc-windows-msvc')) {
            $result = Read-SourcePackageMetadata -CargoPath $CargoPath -ManifestPath $manifest -Target $target
            if ($result.packages.Count -ne 1 -or $result.packages[0].name -cne 'source-meta-fixture' -or
                $result.packages[0].description -cne $description -or [Console]::OutputEncoding.CodePage -ne $codepage) {
                throw "Wrong UTF-8 metadata or changed code page (console=$codepage; target=$target)."
            }
        }
        $failure = ''
        try {
            $null = Read-SourcePackageMetadata -CargoPath $CargoPath -ManifestPath (Join-Path $scratch 'absent.toml')
        } catch { $failure = $_.Exception.Message }
        if (!$failure.StartsWith('Cargo metadata for archived source failed (', [StringComparison]::Ordinal) -or
            [Console]::OutputEncoding.CodePage -ne $codepage) {
            throw "Expected Cargo failure without changing the code page ($codepage)."
        }
        [pscustomobject]@{ codePage = $codepage; windowsFiltered = 'pass'; complete = 'pass'; childFailure = 'pass' }
    }
} finally {
    [Console]::OutputEncoding = $savedConsoleEncoding
    if ($null -eq $savedOffline) { Remove-Item Env:CARGO_NET_OFFLINE -ErrorAction SilentlyContinue }
    else { $env:CARGO_NET_OFFLINE = $savedOffline }
    # Only remove paths created by this test; unexpected files fail cleanup.
    foreach ($name in @('src/lib.rs', 'Cargo.lock', 'Cargo.toml')) {
        [IO.File]::Delete((Join-Path $scratch $name))
    }
    if ([IO.Directory]::Exists((Join-Path $scratch 'src'))) { [IO.Directory]::Delete((Join-Path $scratch 'src'), $false) }
    [IO.Directory]::Delete($scratch, $false)
}
