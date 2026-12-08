# Isolated Win64 comparison, using only the local checkout and locked cache.
# Default is the test profile. Pass -Release for release optimizations.
param([switch]$Release)
$ErrorActionPreference='Stop'
$root=(& git -C $PSScriptRoot rev-parse --show-toplevel).Trim()
if ($LASTEXITCODE -or !(Test-Path "$root/crates/engine/src/ffmpeg.rs")) {throw 'missing repository'}
$base='ff2747b5bf40dc2666fde36343b77f6155193dc6'
$work=Join-Path ([IO.Path]::GetTempPath()) ("danmaku-pcm-probe-" + [guid]::NewGuid().ToString('N'))
& git clone --local --quiet --no-checkout --no-hardlinks -- $root $work
if ($LASTEXITCODE) {throw 'local clone failed'}
& git -C $work checkout --quiet --detach $base
if ($LASTEXITCODE) {throw 'baseline checkout failed'}
$src=Join-Path $work 'crates/engine/src'
Copy-Item "$src/ffmpeg.rs" "$src/legacy_ffmpeg.rs"
Copy-Item "$root/crates/engine/src/ffmpeg.rs","$root/crates/engine/src/wav.rs" -Destination $src
Copy-Item "$PSScriptRoot/first_pcm_probe.rs" -Destination $src
[IO.File]::AppendAllText("$src/lib.rs",([Environment]::NewLine+"#[cfg(test)] #[allow(dead_code)] mod legacy_ffmpeg;"+[Environment]::NewLine+"#[cfg(test)] mod first_pcm_probe;"+[Environment]::NewLine))
$ffmpeg=Join-Path $work 'crates/desktop/embedded/ffmpeg.exe'
if ((Get-FileHash -Algorithm SHA256 -LiteralPath $ffmpeg).Hash -ne '8fb7ecc11f4f7a441ae7075a81c984289250b166e78dedf51900bbeb1a96ef4d') {throw 'unexpected decoder'}
$opts=@('test','--offline','--locked','-p','danmakuvoice-engine','--lib')
if ($Release) {$opts+='--release'}
$opts+=@('first_pcm_probe::paired_first_pcm','--','--exact','--nocapture')
$envCopy=$env:DANMAKUVOICE_TEST_FFMPEG
Push-Location $work
try {
    $env:DANMAKUVOICE_TEST_FFMPEG=$ffmpeg
    Write-Output "Fixture worktree (retained for inspection): $work"
    & cargo @opts
    if ($LASTEXITCODE) {throw 'benchmark failed'}
} finally {
    Pop-Location
    $env:DANMAKUVOICE_TEST_FFMPEG=$envCopy
}
