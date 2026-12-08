[CmdletBinding()]
param([switch]$Release)
$ErrorActionPreference = 'Stop'
$top = (& git -C $PSScriptRoot rev-parse --show-toplevel).Trim()
if ($LASTEXITCODE) { throw 'Local checkout required' }
$baseline = '3a1ce8694c082070a54bb03d40725c03e2c2af08'
$tmp = Join-Path ([IO.Path]::GetTempPath()) ('danmaku-pipe-copy-' + [guid]::NewGuid().ToString('N'))
& git clone --quiet --local --no-hardlinks --no-checkout -- $top $tmp
if ($LASTEXITCODE) { throw 'Local clone failed' }
& git -C $tmp checkout --quiet --detach $baseline
if ($LASTEXITCODE) { throw 'Baseline commit unavailable' }
$src = Join-Path $tmp 'crates/engine/src'
$original = [IO.File]::ReadAllText((Join-Path $src 'ffmpeg.rs'))
$old = $original.Replace('async fn read_pcm<R: AsyncRead + Unpin>(', 'pub(crate) async fn read_pcm<R: AsyncRead + Unpin>(')
if ($old -ceq $original) { throw 'Baseline read_pcm signature not found' }
[IO.File]::WriteAllText((Join-Path $src 'baseline_ffmpeg.rs'), $old)
[IO.File]::AppendAllText((Join-Path $src 'lib.rs'), ([Environment]::NewLine+'#[cfg(test)] #[allow(dead_code)] mod baseline_ffmpeg;'+[Environment]::NewLine))
Copy-Item -LiteralPath (Join-Path $top 'crates/engine/src/ffmpeg.rs') -Destination $src
$now = Join-Path $src 'ffmpeg.rs'
Write-Output "Baseline: $baseline; candidate ffmpeg.rs SHA-256: $((Get-FileHash -LiteralPath $now).Hash)"
[IO.File]::AppendAllText($now, ([Environment]::NewLine+'#[cfg(test)] mod pipe_copy_probe;'+[Environment]::NewLine))
$module = Join-Path $src 'ffmpeg'
New-Item -ItemType Directory -Path $module | Out-Null
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'pipe_copy_probe.rs') -Destination $module
Write-Output "Isolated fixture directory (retained): $tmp"
$build = @('test', '--offline', '--locked', '-p', 'danmakuvoice-engine', '--lib')
if ($Release) { $build += '--release' }
$build += @('ffmpeg::pipe_copy_probe::paired_pipe_buffering', '--', '--exact', '--nocapture')
Push-Location $tmp
try {
    & cargo @build
    if ($LASTEXITCODE) { throw 'Benchmark failed' }
} finally {
    Pop-Location
}
