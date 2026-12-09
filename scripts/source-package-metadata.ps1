# Cargo emits UTF-8 JSON. Capture the child pipes independently of PowerShell's
# console code page and leave that setting untouched, even on failure.
function Read-SourcePackageMetadata {
    param(
        [Parameter(Mandatory)][string]$CargoPath,
        [Parameter(Mandatory)][string]$ManifestPath,
        [string]$Target
    )
    $start = [Diagnostics.ProcessStartInfo]::new()
    $start.FileName = $CargoPath
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $start.StandardErrorEncoding = [Text.UTF8Encoding]::new($false)
    foreach ($arg in @('metadata', '--locked', '--format-version=1', '--manifest-path', $ManifestPath)) {
        $start.ArgumentList.Add($arg)
    }
    if ($Target) {
        $start.ArgumentList.Add('--filter-platform')
        $start.ArgumentList.Add($Target)
    }
    $stdout = [IO.MemoryStream]::new()
    $process = [Diagnostics.Process]::new()
    $process.StartInfo = $start
    try {
        if (!$process.Start()) { throw 'Could not start Cargo metadata for source packaging.' }
        # Consume both pipes concurrently before waiting. The raw stdout copy
        # also permits strict UTF-8 validation after EOF without risking a full
        # pipe if the producer emits invalid bytes.
        $outputTask = $process.StandardOutput.BaseStream.CopyToAsync($stdout)
        $errorTask = $process.StandardError.ReadToEndAsync()
        $process.WaitForExit()
        $null = $outputTask.GetAwaiter().GetResult()
        $stderr = $errorTask.GetAwaiter().GetResult()
        if ($process.ExitCode -ne 0) {
            throw "Cargo metadata for archived source failed ($($process.ExitCode)): $($stderr.Trim())"
        }
        $utf8 = [Text.UTF8Encoding]::new($false, $true)
        return ConvertFrom-Json -InputObject ($utf8.GetString($stdout.GetBuffer(), 0, [int]$stdout.Length)) -ErrorAction Stop
    } finally {
        $process.Dispose()
        $stdout.Dispose()
    }
}
