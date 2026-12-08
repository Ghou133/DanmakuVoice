<#
.SYNOPSIS
Measures real scheduler and loopback TTS through the test-only memory callback.
No application windows, physical playback, provider accounts, or public network.
#>
[CmdletBinding()]
param([switch]$Release)
$ErrorActionPreference = 'Stop'

$top = (& git -C $PSScriptRoot rev-parse --show-toplevel).Trim()
if ($LASTEXITCODE) { throw 'Local repository required' }
$head = (& git -C $top rev-parse HEAD).Trim()
if ($LASTEXITCODE -or $head -notmatch '^[a-f0-9]{40}$') { throw 'Missing local HEAD' }
$tmp = Join-Path ([IO.Path]::GetTempPath()) ('danmaku-pipeline-probe-' + [guid]::NewGuid().ToString('N'))
& git clone --local --quiet --no-checkout --no-hardlinks -- $top $tmp
if ($LASTEXITCODE) { throw 'Local clone failed' }
& git -C $tmp checkout --quiet --detach $head
if ($LASTEXITCODE) { throw 'Local HEAD checkout failed' }
Write-Output "Local HEAD: $head"
Write-Output "Isolated test tree (retains instrumented source): $tmp"

$src = Join-Path $tmp 'crates/engine/src'
$fixture = Join-Path $PSScriptRoot 'queue_latency_probe.rs'
Write-Output "Fixture SHA-256: $((Get-FileHash -LiteralPath $fixture).Hash)"
Copy-Item -LiteralPath $fixture -Destination $src
[IO.File]::AppendAllText((Join-Path $src 'lib.rs'), ([Environment]::NewLine+'#[cfg(test)] mod queue_latency_probe;'+[Environment]::NewLine))

# Instrument only this temporary clone. Fail if a refactor makes an anchor
# ambiguous or unavailable rather than report shifted/mislabeled timestamps.
function Add-Marker([string]$file, [string]$anchor, [string]$extra, [switch]$Before) {
    $path = Join-Path $src $file
    $body = [IO.File]::ReadAllText($path).Replace([Environment]::NewLine, [string][char]10)
    if ([regex]::Matches($body, [regex]::Escape($anchor)).Count -ne 1) {
        throw "Expected one instrumentation anchor in $file"
    }
    $nl = [string][char]10
    $replacement = if ($Before) { $extra + $nl + $anchor } else { $anchor + $nl + $extra }
    [IO.File]::WriteAllText($path, $body.Replace($anchor, $replacement))
}
Add-Marker 'scheduler.rs' '                                    self.pending.push_back(SpeechJob { id, origin, preview: *preview, prepared });' '                                    #[cfg(test)] crate::queue_latency_probe::mark(crate::queue_latency_probe::Boundary::Enqueued);'
Add-Marker 'tts/mod.rs' '        let packet = packet.map_err(|error| network_error(service, &error, emitted))?;' '        #[cfg(test)] if !packet.is_empty() { crate::queue_latency_probe::mark(crate::queue_latency_probe::Boundary::FirstBody); }'
Add-Marker 'audio.rs' '                    if !marked_progress {' '                        #[cfg(test)] if progress.is_some() { crate::queue_latency_probe::mark(crate::queue_latency_probe::Boundary::FirstPcm); }'
Add-Marker 'ffmpeg.rs' '    if playback.speed == 1.0' '    #[cfg(test)] let allow_native = crate::queue_latency_probe::allow_native();' -Before
Add-Marker 'ffmpeg.rs' '    if playback.speed == 1.0' '    #[cfg(not(test))] let allow_native = true;' -Before
$decode = Join-Path $src 'ffmpeg.rs'
[IO.File]::WriteAllText($decode, [IO.File]::ReadAllText($decode).Replace('    if playback.speed == 1.0', '    if allow_native && playback.speed == 1.0'))
Add-Marker 'ffmpeg.rs' '        return play_matching_pcm16(' '        #[cfg(test)] crate::queue_latency_probe::selected(crate::queue_latency_probe::PathUsed::Native);' -Before
Add-Marker 'ffmpeg.rs' '    let mut child = spawn_decoder(&mut command, true).map_err(DecodeError::Start)?;' '    #[cfg(test)] crate::queue_latency_probe::selected(crate::queue_latency_probe::PathUsed::Child);'

$ffmpeg = Join-Path $tmp 'crates/desktop/embedded/ffmpeg.exe'
$hash = (Get-FileHash -LiteralPath $ffmpeg -Algorithm SHA256).Hash
if ($hash -ne '8fb7ecc11f4f7a441ae7075a81c984289250b166e78dedf51900bbeb1a96ef4d') {
    throw 'Unexpected tracked audio component'
}
Write-Output "FFmpeg SHA-256: $hash"
$argsCargo = @('test', '--offline', '--locked', '-j', '2', '-p', 'danmakuvoice-engine', '--lib')
if ($Release) { $argsCargo += '--release' }
$argsCargo += @('queue_latency_probe::bounded_queue_to_memory_latency', '--', '--exact', '--test-threads=1', '--nocapture')
$prior = [Environment]::GetEnvironmentVariable('DANMAKUVOICE_TEST_FFMPEG', 'Process')
Push-Location $tmp
try {
    $env:DANMAKUVOICE_TEST_FFMPEG = $ffmpeg
    # Only the explicit isolated test, not application, integration or ignored tests.
    $log = @(& cargo @argsCargo)
    $status = $LASTEXITCODE
    $log | Write-Output
    if ($status -or !($log | Select-String -SimpleMatch 'test result: ok. 1 passed; 0 failed; 0 ignored')) {
        throw 'Queue-to-memory probe did not complete exactly one test'
    }
} finally {
    Pop-Location
    if ($null -eq $prior) { Remove-Item Env:DANMAKUVOICE_TEST_FFMPEG -ErrorAction SilentlyContinue }
    else { [Environment]::SetEnvironmentVariable('DANMAKUVOICE_TEST_FFMPEG', $prior, 'Process') }
}
