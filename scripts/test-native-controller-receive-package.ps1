# Static audit of a staged preview; the audited EXE is never loaded or run.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$PackageDirectory,
    [ValidateSet('Receive','Plain','Trial','PrivateReceive')][string]$ExpectedMode = 'Receive',
    [string]$OutputJson
)
$ErrorActionPreference = 'Stop'
if ($PSVersionTable.PSVersion.Major -lt 7) { throw 'PowerShell 7 or later is required.' }
if (-not ('DanmakuPreviewPeImports' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.IO;
using System.Text;

public sealed class DanmakuPreviewPeImports {
    private readonly byte[] image;
    private readonly List<Section> sections = new List<Section>();
    private readonly int directories;
    private readonly uint count, headers;
    private readonly ulong imageBase;
    private struct Section { public uint Rva, File, Size; }
    private struct Range { public int First, Limit; }

    private DanmakuPreviewPeImports(byte[] image) {
        this.image = image;
        if (U16(0) != 0x5a4d) throw new InvalidDataException("Expected a DOS/PE image.");
        uint pe = U32(0x3c);
        if (pe < 0x40 || U32(pe) != 0x4550 || U16((long)pe + 4) != 0x8664)
            throw new InvalidDataException("Expected a Windows x64 PE image.");
        int optionalLen = U16((long)pe + 20), n = U16((long)pe + 6);
        long optional = (long)pe + 24;
        Check(optional, optionalLen);
        if (optionalLen < 112 || U16(optional) != 0x20b || U16(optional + 68) != 2 || n < 1 || n > 96)
            throw new InvalidDataException("Expected a Windows GUI PE32+ image.");
        imageBase = BitConverter.ToUInt64(image, (int)optional + 24);
        count = U32(optional + 108);
        if (count > (uint)((optionalLen - 112) / 8)) throw new InvalidDataException("Invalid PE directory count.");
        directories = (int)optional + 112;
        headers = U32(optional + 60);
        long table = optional + optionalLen;
        Check(table, n * 40);
        if (headers < table + n * 40 || headers > image.Length) throw new InvalidDataException("Invalid PE headers.");
        for (int i = 0; i < n; ++i) {
            long s = table + i * 40;
            var section = new Section { Rva = U32(s + 12), Size = U32(s + 16), File = U32(s + 20) };
            if (section.Size == 0) continue;
            Check(section.File, section.Size);
            sections.Add(section);
        }
    }
    private void Check(long at, long size) {
        if (at < 0 || size < 0 || at > image.Length || size > image.Length - at)
            throw new InvalidDataException("PE field exceeds the image.");
    }
    private ushort U16(long at) { Check(at, 2); return BitConverter.ToUInt16(image, (int)at); }
    private uint U32(long at) { Check(at, 4); return BitConverter.ToUInt32(image, (int)at); }
    private Range Map(uint rva, uint len) {
        if (rva != 0 && rva < headers && len <= headers - rva)
            return new Range { First = (int)rva, Limit = (int)headers };
        foreach (Section s in sections) {
            if (rva < s.Rva || rva - s.Rva >= s.Size || len > s.Size - (rva - s.Rva)) continue;
            return new Range { First = (int)(s.File + (rva - s.Rva)), Limit = (int)(s.File + s.Size) };
        }
        throw new InvalidDataException("PE import points outside file-backed data.");
    }
    private string Name(uint rva) {
        Range r = Map(rva, 1);
        int max = Math.Min(r.Limit, r.First + 256);
        for (int i = r.First; i < max; ++i) {
            byte c = image[i];
            if (c == 0 && i > r.First) {
                string name = Encoding.ASCII.GetString(image, r.First, i - r.First);
                if (!name.EndsWith(".dll", StringComparison.OrdinalIgnoreCase) &&
                    !name.EndsWith(".drv", StringComparison.OrdinalIgnoreCase))
                    throw new InvalidDataException("Unexpected PE dependency name.");
                return name.ToLowerInvariant();
            }
            if (!((c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') ||
                  (c >= '0' && c <= '9') || c == '-' || c == '_' || c == '.'))
                throw new InvalidDataException("Invalid PE dependency name.");
        }
        throw new InvalidDataException("Unterminated PE dependency name.");
    }
    private string[] Table(uint index, int stride, bool delay) {
        if (index >= count) return new string[0];
        int directory = directories + (int)index * 8;
        uint rva = U32(directory), size = U32(directory + 4);
        if (rva == 0 && size == 0) return new string[0];
        if (rva == 0 || size < stride || size > stride * 4096)
            throw new InvalidDataException("Invalid PE import directory.");
        int at = Map(rva, size).First;
        var names = new SortedSet<string>(StringComparer.Ordinal);
        for (int p = at; p - at <= (long)size - stride; p += stride) {
            bool end = true;
            for (int n = 0; n < stride; ++n) end &= image[p + n] == 0;
            if (end) {
                var result = new string[names.Count];
                names.CopyTo(result);
                return result;
            }
            uint name = U32(p + (delay ? 4 : 12));
            if (delay) {
                uint attr = U32(p);
                if (attr > 1) throw new InvalidDataException("Unknown PE delay-import attributes.");
                if (attr == 0) {
                    if (name < imageBase) throw new InvalidDataException("Invalid PE delay-import address.");
                    name = (uint)(name - imageBase);
                }
            }
            names.Add(Name(name));
        }
        throw new InvalidDataException("Unterminated PE import directory.");
    }
    public static string[][] Read(byte[] image) {
        var pe = new DanmakuPreviewPeImports(image);
        return new string[][] { pe.Table(1, 20, false), pe.Table(13, 32, true) };
    }
    public static bool HasAscii(byte[] bytes, string text) {
        byte[] token = Encoding.ASCII.GetBytes(text);
        int last = bytes.Length - token.Length;
        for (int i = 0; i <= last; ++i) {
            i = Array.IndexOf(bytes, token[0], i, last - i + 1);
            if (i < 0) return false;
            int j = 1;
            while (j < token.Length && bytes[i + j] == token[j]) ++j;
            if (j == token.Length) return true;
        }
        return false;
    }
}
'@
}

$staged = (Get-Item -LiteralPath $PackageDirectory).FullName
$manifestPath = Join-Path $staged 'preview.json'
$exeName = 'DanmakuVoice-native-preview.exe'
$exePath = Join-Path $staged $exeName
$manifestSize = (Get-Item -LiteralPath $manifestPath).Length
if ($manifestSize -lt 1 -or $manifestSize -gt 1MB) { throw 'Missing or oversized preview.json.' }
$info = Get-Content -LiteralPath $manifestPath -Raw | ConvertFrom-Json -AsHashtable
if ($info -isnot [Collections.IDictionary] -or
    $info.sourceCommit -cnotmatch '^(?:[0-9a-f]{40}|[0-9a-f]{64})$' -or
    $info.target -cne 'x86_64-pc-windows-msvc' -or $info.profile -cne 'release' -or
    $info.qaFixtures -isnot [bool] -or $info.importAuditRequired -isnot [bool] -or !$info.importAuditRequired -or
    $info.sha256 -cnotmatch '^[0-9a-f]{64}$' -or
    ($info.bytes -isnot [int] -and $info.bytes -isnot [long])) {
    throw 'preview.json is not valid x64 Release preview metadata.'
}
$flag = '--qa-controller-receive'
$receive = $ExpectedMode -eq 'Receive'
$trial = $ExpectedMode -eq 'Trial'
$privateReceive = $ExpectedMode -eq 'PrivateReceive'
if (!$privateReceive -and @($info.Keys | Where-Object { $_ -match '^nativeReceiveTrial(?:Run|Boundary)$' }).Count -gt 0) {
    throw 'Only PrivateReceive mode may advertise the native room receive command or boundary.'
}
if (!$trial -and @($info.Keys | Where-Object { $_ -match '^nativeLoginTrial(?:Run|Boundary)$' }).Count -gt 0) {
    throw 'Only Trial mode may advertise the native sign-in command or boundary.'
}
$trialFlag = '--native-login-trial'
# The conflict message alone is not exclusive to the real sign-in build.
$trialParserMarker = '--native-login-trial is a separate temporary sign-in mode'
# This prefix identifies the isolated profile implementation, not a usage message.
$trialImplementationMarker = 'danmakuvoice-native-login-trial-'
$privateReceiveFlag = '--native-receive-trial'
$privateReceiveMarker = '--native-receive-trial is a separate private room receive mode'
$qaMetadata = @($info.Keys | Where-Object { $_ -match '^qa' -and $_ -cne 'qaFixtures' })
if ($privateReceive) {
    if ($info.qaFixtures -or $qaMetadata.Count -gt 0) {
        throw 'Native room receive trial must not advertise QA features or commands.'
    }
    if ($info.nativeReceiveTrialRun -cne "$exeName $privateReceiveFlag" -or
        $info.nativeReceiveTrialBoundary -isnot [string] -or
        [string]::IsNullOrWhiteSpace($info.nativeReceiveTrialBoundary)) {
        throw 'Expected trial metadata for the exact native room receive command.'
    }
} elseif ($trial) {
    if ($info.qaFixtures -or $qaMetadata.Count -gt 0) {
        throw 'Native sign-in trial must not advertise QA features or commands.'
    }
    if ($info.nativeLoginTrialRun -cne "$exeName $trialFlag" -or
        $info.nativeLoginTrialBoundary -isnot [string] -or
        [string]::IsNullOrWhiteSpace($info.nativeLoginTrialBoundary)) {
        throw 'Expected trial metadata for the exact native sign-in command.'
    }
} elseif ($receive) {
    if (!$info.qaFixtures -or $info.qaControllerReceiveRun -cne "$exeName $flag" -or
        $info.qaControllerReceiveBoundary -isnot [string] -or
        [string]::IsNullOrWhiteSpace($info.qaControllerReceiveBoundary)) {
        throw 'Expected QA metadata for the exact controller receive command.'
    }
} elseif ($info.qaFixtures -or $qaMetadata.Count -gt 0) {
    throw 'Ordinary preview must not advertise QA features or commands.'
}

$exeSize = (Get-Item -LiteralPath $exePath).Length
if ($exeSize -lt 1 -or $exeSize -gt 128MB -or $exeSize -ne $info.bytes) {
    throw 'Preview length is unsupported or does not match preview.json.'
}
$image = [IO.File]::ReadAllBytes($exePath)
$digest = [Security.Cryptography.SHA256]::Create()
try {
    $sha = [BitConverter]::ToString($digest.ComputeHash($image)).Replace('-', '').ToLowerInvariant()
} finally {
    $digest.Dispose()
}
if ($image.Length -ne $info.bytes -or $sha -cne $info.sha256) { throw 'Preview SHA-256/size does not match preview.json.' }
$marker = [DanmakuPreviewPeImports]::HasAscii($image, $flag)
if ($receive -and !$marker) { throw 'Expected controller receive flag marker in the QA image.' }
if (!$receive) {
    # Known QA argv branches are compiled together. Check the other distinctive
    # markers as well, rather than treating the controller receive flag alone
    # as the only way to spot a mislabeled QA image.
    if ($marker) { throw "QA flag marker is not allowed in $ExpectedMode mode: $flag" }
    $otherQaMarkers = @(
        '--qa-controller-login', '--qa-core-flow', '--synthetic-feed', '--voice-editor-fixture',
        '--overlay-preview-fixture', '--scene-time-ms', '--fixture-seconds'
    )
    foreach ($qaFlag in $otherQaMarkers) {
        if ([DanmakuPreviewPeImports]::HasAscii($image, $qaFlag)) {
            throw "QA flag marker is not allowed in $ExpectedMode mode: $qaFlag"
        }
    }
}
$privateReceiveMarkerPresent = [DanmakuPreviewPeImports]::HasAscii($image, $privateReceiveMarker)
if ($privateReceive -and !$privateReceiveMarkerPresent) {
    throw 'Expected the feature-specific native room receive trial parser marker in the image.'
}
if (!$privateReceive -and $privateReceiveMarkerPresent) {
    throw 'Only PrivateReceive mode may contain the native room receive trial parser marker.'
}
$trialMarker = [DanmakuPreviewPeImports]::HasAscii($image, $trialParserMarker)
if (($trial -or $privateReceive) -and !$trialMarker) {
    throw 'Expected the native sign-in trial parser marker in the image.'
}
# Frozen Receive builds can carry this generic conflict message even though
# sign-in trial is disabled. Keep their separate QA qualification unchanged.
if (!$receive -and !$trial -and !$privateReceive -and $trialMarker) {
    throw 'Ordinary preview must not contain the native sign-in trial parser marker.'
}
$trialImplementationPresent = [DanmakuPreviewPeImports]::HasAscii($image, $trialImplementationMarker)
if ($trial -or $privateReceive) {
    if (!$trialImplementationPresent) { throw 'Expected the native sign-in trial implementation marker in the image.' }
} elseif ($trialImplementationPresent) {
    throw "Native sign-in trial implementation marker is not allowed in $ExpectedMode mode."
}

$tables = [DanmakuPreviewPeImports]::Read($image)
$direct = $tables[0]
$delayed = $tables[1]
if ($direct.Count -eq 0) { throw 'No ordinary PE imports were found.' }
$blocked = @(@($direct) + @($delayed) | Where-Object {
    $_ -match 'webview|msedge|edgehtml|tauri|(^|[-_.])(?:lib)?wry([-_.0-9]|$)|^(?:lib)?(ffmpeg|avcodec|avdevice|avfilter|avformat|avutil|swresample|swscale|postproc)([-_.0-9]|$)'
} | Sort-Object -Unique)
if ($blocked.Count -gt 0) { throw "Forbidden named PE imports: $($blocked -join ', ')." }

$result = [pscustomobject][ordered]@{
    passed = $true
    expectedMode = $ExpectedMode
    sourceCommit = $info.sourceCommit
    sha256 = $sha
    bytes = $image.Length
    target = $info.target
    qaFixtures = $info.qaFixtures
    qaControllerReceiveRun = $info.qaControllerReceiveRun
    receiveFlagMarkerPresent = $marker
    nativeLoginTrialImplementationMarkerPresent = $trialImplementationPresent
    directImports = @($direct)
    delayImports = @($delayed)
    evidenceBoundary = 'Static metadata, byte marker and PE names only; does not establish argument behavior, runtime loading, or operator/platform acceptance.'
}
if ($trial) {
    $result | Add-Member -NotePropertyName nativeLoginTrialRun -NotePropertyValue $info.nativeLoginTrialRun
    $result | Add-Member -NotePropertyName nativeLoginTrialParserMarkerPresent -NotePropertyValue $trialMarker
}
if ($privateReceive) {
    $result | Add-Member -NotePropertyName nativeReceiveTrialRun -NotePropertyValue $info.nativeReceiveTrialRun
    $result | Add-Member -NotePropertyName nativeReceiveTrialParserMarkerPresent -NotePropertyValue $privateReceiveMarkerPresent
}
if ($OutputJson) {
    $path = [IO.Path]::GetFullPath($OutputJson)
    $json = $result | ConvertTo-Json -Depth 4
    $file = [IO.File]::Open($path, [IO.FileMode]::CreateNew, [IO.FileAccess]::Write)
    try {
        $bytes = [Text.Encoding]::UTF8.GetBytes($json + [Environment]::NewLine)
        $file.Write($bytes, 0, $bytes.Length)
    } finally {
        $file.Dispose()
    }
}
$result
