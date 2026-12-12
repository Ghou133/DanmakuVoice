# Cargo emits UTF-8. Capture the child pipes independently of PowerShell's
# console code page and leave that setting untouched, even on failure.
function Invoke-SourcePackageCargo {
    param(
        [Parameter(Mandatory)][string]$CargoPath,
        [Parameter(Mandatory)][string]$ManifestPath,
        [Parameter(Mandatory)][ValidateSet('metadata','tree')][string]$Command,
        [string[]]$Options,
        [switch]$Offline
    )
    $start = [Diagnostics.ProcessStartInfo]::new()
    $start.FileName = $CargoPath
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $start.StandardErrorEncoding = [Text.UTF8Encoding]::new($false)
    foreach ($arg in @($Command, '--locked', '--manifest-path', $ManifestPath) + $Options) {
        $start.ArgumentList.Add($arg)
    }
    if ($Offline) {
        $start.WorkingDirectory = Split-Path -Parent $ManifestPath
        $start.ArgumentList.Add('--offline')
        $start.Environment['CARGO_NET_OFFLINE'] = 'true'
        $start.Environment['RUSTUP_AUTO_INSTALL'] = '0'
        # Match the native build's target feature selection, independent of
        # any flags supplied by the caller's development shell.
        [void]$start.Environment.Remove('RUSTFLAGS')
        $start.Environment['CARGO_ENCODED_RUSTFLAGS'] = @('-C', 'target-feature=+crt-static') -join [char]0x1f
    }
    $stdout = [IO.MemoryStream]::new()
    $process = [Diagnostics.Process]::new()
    $process.StartInfo = $start
    try {
        if (!$process.Start()) { throw "Could not start Cargo $Command for source packaging." }
        # Consume both pipes concurrently before waiting. The raw stdout copy
        # also permits strict UTF-8 validation after EOF without risking a full
        # pipe if the producer emits invalid bytes.
        $outputTask = $process.StandardOutput.BaseStream.CopyToAsync($stdout)
        $errorTask = $process.StandardError.ReadToEndAsync()
        $process.WaitForExit()
        $null = $outputTask.GetAwaiter().GetResult()
        $stderr = $errorTask.GetAwaiter().GetResult()
        if ($process.ExitCode -ne 0) {
            throw "Cargo $Command for archived source failed ($($process.ExitCode)): $($stderr.Trim())"
        }
        $utf8 = [Text.UTF8Encoding]::new($false, $true)
        return $utf8.GetString($stdout.GetBuffer(), 0, [int]$stdout.Length)
    } finally {
        $process.Dispose()
        $stdout.Dispose()
    }
}

function Read-SourcePackageMetadata {
    param(
        [Parameter(Mandatory)][string]$CargoPath,
        [Parameter(Mandatory)][string]$ManifestPath,
        [string]$Target,
        [switch]$Offline
    )
    $options = @('--format-version=1')
    if ($Target) { $options += @('--filter-platform', $Target) }
    $json = Invoke-SourcePackageCargo -CargoPath $CargoPath -ManifestPath $ManifestPath `
        -Command metadata -Options $options -Offline:$Offline
    return ConvertFrom-Json -InputObject $json -ErrorAction Stop
}

# A workspace-wide metadata walk can unify features with the legacy host
# and dev dependencies. Resolve the same two production roots together.
function Read-NativeSourceBuildKeys {
    param(
        [Parameter(Mandatory)][string]$CargoPath,
        [Parameter(Mandatory)][string]$ManifestPath,
        [Parameter(Mandatory)][string[]]$Roots
    )
    $options = @('--target', 'x86_64-pc-windows-msvc', '--edges', 'normal,build',
        '--prefix', 'none', '--color', 'never', '--format', '{p}|{f}')
    foreach ($name in $Roots) { $options += @('--package', $name) }
    $tree = Invoke-SourcePackageCargo -CargoPath $CargoPath -ManifestPath $ManifestPath `
        -Command tree -Options $options -Offline
    $keys = [Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
    $seen = [Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
    foreach ($row in ($tree -split '\r?\n')) {
        if (!$row) { continue } # Cargo separates multiple package trees with an empty line.
        if ($row -cnotmatch '^([A-Za-z0-9_-]+) v([0-9][0-9A-Za-z.+-]*)(?: [^|]*)?\|([^|]*)$') {
            throw 'Unrecognized Cargo tree row for native source packaging.'
        }
        $name, $version, $features = $Matches[1], $Matches[2], ($Matches[3] -replace ' \(\*\)$', '')
        if ($name -eq 'danmakuvoice' -or $name -match '^tauri(?:-|$)' -or
            ($name -match '^danmaku(?:voice|-)' -and $features -match '(?:^|,)(?:qa-|native-(?:login|receive)-trial)')) {
            throw "Unexpected legacy or test configuration in native production tree: $name"
        }
        [void]$keys.Add("$name $version")
        [void]$seen.Add($name)
    }
    foreach ($name in $Roots) {
        if (!$seen.Contains($name)) { throw "Missing native build root: $name" }
    }
    return ,$keys
}
